// SPDX-License-Identifier: MIT

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};

use ermya_graph::gql::{
    GqlNode, GqlPath, GqlRelationship, GqlValue, gql_value_from_property, gql_value_to_property,
};

use crate::{
    Status,
    property::{ByteView, PropertyView, read_slice, utf8},
};

pub(crate) const MAX_DEPTH: usize = 512;
const NULL: u32 = 0;
const BOOLEAN: u32 = 1;
const INTEGER: u32 = 2;
const FLOAT: u32 = 3;
const TEXT: u32 = 4;
const LIST: u32 = 5;
const MAP: u32 = 6;
const NODE: u32 = 7;
const RELATIONSHIP: u32 = 8;
const PATH: u32 = 9;

#[repr(C)]
pub struct ValueView {
    key: ByteView,
    text: ByteView,
    children: *const Self,
    count: usize,
    scalar: u64,
    tag: u32,
}

impl ValueView {
    fn new(tag: u32, scalar: u64) -> Self {
        Self {
            key: ByteView::from_bytes(&[]),
            text: ByteView::from_bytes(&[]),
            children: std::ptr::null(),
            count: 0,
            scalar,
            tag,
        }
    }

    fn text(value: &str) -> Self {
        Self {
            text: ByteView::from_bytes(value.as_bytes()),
            ..Self::new(TEXT, 0)
        }
    }

    /// The caller owns all views and their nested buffers through this borrow.
    pub(crate) unsafe fn decode(&self, depth: usize) -> Result<GqlValue, Status> {
        if depth >= MAX_DEPTH {
            return Err(Status::InvalidArgument);
        }
        // SAFETY: The export guarantees readable nested buffers and alignment.
        unsafe {
            match self.tag {
                NULL => Ok(GqlValue::Null),
                BOOLEAN if self.scalar <= 1 => Ok(GqlValue::Bool(self.scalar == 1)),
                INTEGER => Ok(GqlValue::Int(i64::from_ne_bytes(self.scalar.to_ne_bytes()))),
                FLOAT => Ok(GqlValue::Float(f64::from_bits(self.scalar))),
                TEXT => Ok(GqlValue::Str(utf8(self.text.bytes()?)?.to_owned())),
                LIST => read_slice(self.children, self.count)?
                    .iter()
                    .map(|child| child.decode(depth + 1))
                    .collect::<Result<Vec<_>, _>>()
                    .map(GqlValue::List),
                MAP => {
                    read_map(read_slice(self.children, self.count)?, depth + 1).map(GqlValue::Map)
                }
                NODE => {
                    let [labels, props] = self.fields()?;
                    let labels = as_list(labels.decode(depth + 1)?)?
                        .into_iter()
                        .map(as_text)
                        .collect::<Result<_, _>>()?;
                    Ok(GqlValue::Node(GqlNode {
                        id: i64::from_ne_bytes(self.scalar.to_ne_bytes()),
                        labels,
                        props: as_map(props.decode(depth + 1)?)?,
                    }))
                }
                RELATIONSHIP => {
                    let [start, end, props] = self.fields()?;
                    Ok(GqlValue::Relationship(GqlRelationship {
                        id: i64::from_ne_bytes(self.scalar.to_ne_bytes()),
                        start_id: as_id(start.decode(depth + 1)?)?,
                        end_id: as_id(end.decode(depth + 1)?)?,
                        rel_type: utf8(self.text.bytes()?)?.to_owned(),
                        props: as_map(props.decode(depth + 1)?)?,
                    }))
                }
                PATH => {
                    let [nodes, relationships] = self.fields()?;
                    let nodes = as_list(nodes.decode(depth + 1)?)?
                        .into_iter()
                        .map(|value| match value {
                            GqlValue::Node(node) => Ok(node),
                            _ => Err(Status::InvalidArgument),
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    let rels = as_list(relationships.decode(depth + 1)?)?
                        .into_iter()
                        .map(|value| match value {
                            GqlValue::Relationship(relationship) => Ok(relationship),
                            _ => Err(Status::InvalidArgument),
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    if nodes.len() != rels.len().saturating_add(1) {
                        return Err(Status::InvalidArgument);
                    }
                    Ok(GqlValue::Path(GqlPath { nodes, rels }))
                }
                _ => Err(Status::InvalidArgument),
            }
        }
    }

    unsafe fn fields<const N: usize>(&self) -> Result<&[Self; N], Status> {
        // SAFETY: The export guarantees readable nested buffers and alignment.
        unsafe { read_slice(self.children, self.count)? }
            .try_into()
            .map_err(|_| Status::InvalidArgument)
    }
}

fn as_list(value: GqlValue) -> Result<Vec<GqlValue>, Status> {
    match value {
        GqlValue::List(items) => Ok(items),
        _ => Err(Status::InvalidArgument),
    }
}

fn as_map(value: GqlValue) -> Result<HashMap<String, GqlValue>, Status> {
    match value {
        GqlValue::Map(fields) => Ok(fields),
        _ => Err(Status::InvalidArgument),
    }
}

fn as_id(value: GqlValue) -> Result<i64, Status> {
    match value {
        GqlValue::Int(id) => Ok(id),
        _ => Err(Status::InvalidArgument),
    }
}

fn as_text(value: GqlValue) -> Result<String, Status> {
    match value {
        GqlValue::Str(text) => Ok(text),
        _ => Err(Status::InvalidArgument),
    }
}

/// All nested views must be live, initialized, aligned and readable for this call.
pub(crate) unsafe fn read_parameters(
    parameters: *const ValueView,
    count: usize,
) -> Result<HashMap<String, GqlValue>, Status> {
    // SAFETY: The export guarantees the input lifetimes and alignment.
    unsafe { read_map(read_slice(parameters, count)?, 0) }
}

unsafe fn read_map(
    values: &[ValueView],
    depth: usize,
) -> Result<HashMap<String, GqlValue>, Status> {
    let mut result = HashMap::with_capacity(values.len());
    for view in values {
        // SAFETY: The enclosing value provides valid nested views.
        let (key, value) = unsafe { (utf8(view.key.bytes()?)?, view.decode(depth)?) };
        if result.insert(key.to_owned(), value).is_some() {
            return Err(Status::InvalidArgument);
        }
    }
    Ok(result)
}

type ValueReceiver = extern "C" fn(*const ValueView) -> u32;
type PropertyReceiver = extern "C" fn(*const PropertyView) -> u32;

/// # Safety
/// The property buffer and its nested bytes must remain readable for this call.
/// The receiver may borrow the converted value only until it returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_gql_from_property(
    property: *const PropertyView,
    receive: Option<ValueReceiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: The export guarantees readable property and nested bytes.
        let property = match unsafe { read_slice(property, 1).and_then(|views| views[0].decode()) }
        {
            Ok(property) => property,
            Err(status) => return status,
        };
        let value = gql_value_from_property(&property);
        let mut storage = RowViews::default();
        match storage.value(&value, 0) {
            Ok(view) if receive(&view) == 0 => Status::Ok,
            Ok(_) => Status::CallbackFailed,
            Err(status) => status,
        }
    }))
    .unwrap_or(Status::EnginePanicked)
}

/// # Safety
/// The input and nested buffers must remain readable during the call. The
/// receiver may borrow the returned property only until it returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_gql_to_property(
    value: *const ValueView,
    receive: Option<PropertyReceiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: The export guarantees a readable view and nested buffers.
        let value = match unsafe { read_slice(value, 1).and_then(|views| views[0].decode(0)) } {
            Ok(value) => value,
            Err(status) => return status,
        };
        match gql_value_to_property(&value) {
            Some(property) if receive(&PropertyView::borrow("", &property)) != 0 => {
                Status::CallbackFailed
            }
            _ => Status::Ok,
        }
    }))
    .unwrap_or(Status::EnginePanicked)
}

/// Owns the backing arrays until the row callback returns. Text borrows the row.
#[derive(Default)]
pub(crate) struct RowViews {
    arrays: Vec<Box<[ValueView]>>,
}

impl RowViews {
    pub(crate) fn encode(
        &mut self,
        row: &HashMap<String, GqlValue>,
    ) -> Result<Vec<ValueView>, Status> {
        self.fields(row, 0)
    }

    fn fields(
        &mut self,
        map: &HashMap<String, GqlValue>,
        depth: usize,
    ) -> Result<Vec<ValueView>, Status> {
        map.iter()
            .map(|(key, value)| {
                let mut view = self.value(value, depth)?;
                view.key = ByteView::from_bytes(key.as_bytes());
                Ok(view)
            })
            .collect()
    }

    fn children(&mut self, mut view: ValueView, items: Vec<ValueView>) -> ValueView {
        let items = items.into_boxed_slice();
        view.children = items.as_ptr();
        view.count = items.len();
        self.arrays.push(items);
        view
    }

    pub(crate) fn value(&mut self, value: &GqlValue, depth: usize) -> Result<ValueView, Status> {
        if depth >= MAX_DEPTH {
            return Err(Status::GqlCompileError);
        }
        let nested = depth + 1;
        Ok(match value {
            GqlValue::Null => ValueView::new(NULL, 0),
            GqlValue::Bool(flag) => ValueView::new(BOOLEAN, u64::from(*flag)),
            GqlValue::Int(i) => ValueView::new(INTEGER, u64::from_ne_bytes(i.to_ne_bytes())),
            GqlValue::Float(f) => ValueView::new(FLOAT, f.to_bits()),
            GqlValue::Str(s) => ValueView::text(s),
            GqlValue::List(items) => {
                let items = items
                    .iter()
                    .map(|item| self.value(item, nested))
                    .collect::<Result<_, _>>()?;
                self.children(ValueView::new(LIST, 0), items)
            }
            GqlValue::Map(items) => self.map(items, nested)?,
            GqlValue::Node(node) => self.node(node, nested)?,
            GqlValue::Relationship(relationship) => self.relationship(relationship, nested)?,
            GqlValue::Path(path) => {
                let nodes = path
                    .nodes
                    .iter()
                    .map(|node| self.node(node, nested))
                    .collect::<Result<_, _>>()?;
                let nodes = self.children(ValueView::new(LIST, 0), nodes);
                let rels = path
                    .rels
                    .iter()
                    .map(|rel| self.relationship(rel, nested))
                    .collect::<Result<_, _>>()?;
                let rels = self.children(ValueView::new(LIST, 0), rels);
                self.children(ValueView::new(PATH, 0), vec![nodes, rels])
            }
        })
    }

    fn map(&mut self, map: &HashMap<String, GqlValue>, depth: usize) -> Result<ValueView, Status> {
        let fields = self.fields(map, depth)?;
        Ok(self.children(ValueView::new(MAP, 0), fields))
    }

    fn node(&mut self, node: &GqlNode, depth: usize) -> Result<ValueView, Status> {
        let labels = self.children(
            ValueView::new(LIST, 0),
            node.labels.iter().map(|s| ValueView::text(s)).collect(),
        );
        let properties = self.map(&node.props, depth)?;
        let view = ValueView::new(NODE, u64::from_ne_bytes(node.id.to_ne_bytes()));
        Ok(self.children(view, vec![labels, properties]))
    }

    fn relationship(&mut self, rel: &GqlRelationship, depth: usize) -> Result<ValueView, Status> {
        let properties = self.map(&rel.props, depth)?;
        let view = ValueView {
            text: ByteView::from_bytes(rel.rel_type.as_bytes()),
            ..ValueView::new(RELATIONSHIP, u64::from_ne_bytes(rel.id.to_ne_bytes()))
        };
        let start = ValueView::new(INTEGER, u64::from_ne_bytes(rel.start_id.to_ne_bytes()));
        let end = ValueView::new(INTEGER, u64::from_ne_bytes(rel.end_id.to_ne_bytes()));
        Ok(self.children(view, vec![start, end, properties]))
    }
}

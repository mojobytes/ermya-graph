// SPDX-License-Identifier: MIT

use std::ffi::c_void;

use ermya_graph::{EdgeId, Error, IndexEntity, IndexEntityId, NodeId, SecondaryIndex};

use crate::{
    GraphHandle, Status,
    entities::{entity_error, receive_output},
    property::{ByteView, PropertyView, utf8},
    with_graph,
};

#[repr(C)]
struct EntityView {
    id: u64,
    source: u64,
    target: u64,
    label: ByteView,
    properties: *const PropertyView,
    count: usize,
    kind: u8,
}

struct EntityFrame<'a> {
    entity: IndexEntity<'a>,
    properties: Vec<PropertyView>,
}

impl<'a> EntityFrame<'a> {
    fn new(entity: IndexEntity<'a>) -> Self {
        let properties = match entity {
            IndexEntity::Node(node) => node.properties(),
            IndexEntity::Edge(edge) => edge.properties(),
        };
        Self {
            entity,
            properties: properties
                .iter()
                .map(|(key, value)| PropertyView::borrow(key, value))
                .collect(),
        }
    }

    fn view(&self) -> EntityView {
        let (kind, id, label, source, target) = match self.entity {
            IndexEntity::Node(node) => (0, node.id().as_u64(), node.label(), 0, 0),
            IndexEntity::Edge(edge) => (
                1,
                edge.id().as_u64(),
                edge.label(),
                edge.source().as_u64(),
                edge.target().as_u64(),
            ),
        };
        EntityView {
            id,
            source,
            target,
            label: ByteView::from_bytes(label.as_bytes()),
            properties: self.properties.as_ptr(),
            count: self.properties.len(),
            kind,
        }
    }
}

type Release = extern "C" fn(usize);
type Clear = extern "C" fn(usize) -> u32;
type Apply = extern "C" fn(usize, *const EntityView, *const EntityView) -> u32;
type EmitId = extern "C" fn(*mut c_void, u8, u64) -> u32;
type EmitKey = extern "C" fn(*mut c_void, ByteView) -> u32;
type Lookup = extern "C" fn(usize, ByteView, *mut c_void, EmitId) -> u32;
type Keys = extern "C" fn(usize, *const EntityView, *mut c_void, EmitKey) -> u32;
type IdReceiver = extern "C" fn(u8, u64) -> u32;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Callbacks {
    release: Option<Release>,
    clear: Option<Clear>,
    apply: Option<Apply>,
    lookup: Option<Lookup>,
    keys: Option<Keys>,
}

struct ManagedIndex {
    name: String,
    context: usize,
    release: Release,
    clear: Clear,
    apply: Apply,
    lookup: Lookup,
    keys: Keys,
}

impl Drop for ManagedIndex {
    fn drop(&mut self) {
        (self.release)(self.context);
    }
}

impl ManagedIndex {
    fn check(&self, status: u32, operation: &str) -> ermya_graph::Result<()> {
        if status == 0 {
            Ok(())
        } else {
            Err(Error::SecondaryIndex(format!(
                "{}: managed {operation} callback failed",
                self.name
            )))
        }
    }
}

impl SecondaryIndex for ManagedIndex {
    fn name(&self) -> &str {
        &self.name
    }

    fn clear(&mut self) -> ermya_graph::Result<()> {
        self.check((self.clear)(self.context), "clear")
    }

    fn apply(
        &mut self,
        before: Option<IndexEntity<'_>>,
        after: Option<IndexEntity<'_>>,
    ) -> ermya_graph::Result<()> {
        let before = before.map(EntityFrame::new);
        let after = after.map(EntityFrame::new);
        let before_view = before.as_ref().map(EntityFrame::view);
        let after_view = after.as_ref().map(EntityFrame::view);
        let before = before_view
            .as_ref()
            .map_or(std::ptr::null(), std::ptr::from_ref);
        let after = after_view
            .as_ref()
            .map_or(std::ptr::null(), std::ptr::from_ref);
        self.check((self.apply)(self.context, before, after), "apply")
    }

    fn lookup(&self, key: &[u8]) -> ermya_graph::Result<Vec<IndexEntityId>> {
        let mut values = Vec::<IndexEntityId>::new();
        let data = std::ptr::from_mut(&mut values).cast();
        self.check(
            (self.lookup)(self.context, ByteView::from_bytes(key), data, emit_id),
            "lookup",
        )?;
        Ok(values)
    }

    fn keys(&self, entity: IndexEntity<'_>) -> ermya_graph::Result<Vec<Vec<u8>>> {
        let frame = EntityFrame::new(entity);
        let view = frame.view();
        let mut values = Vec::<Vec<u8>>::new();
        let data = std::ptr::from_mut(&mut values).cast();
        self.check((self.keys)(self.context, &view, data, emit_key), "keys")?;
        Ok(values)
    }
}

extern "C" fn emit_id(data: *mut c_void, kind: u8, raw: u64) -> u32 {
    let value = match kind {
        0 => IndexEntityId::Node(NodeId::from_raw(raw)),
        1 => IndexEntityId::Edge(EdgeId::from_raw(raw)),
        _ => return 1,
    };
    // SAFETY: The managed callback must forward the scoped output slot without retaining it.
    unsafe { &mut *data.cast::<Vec<IndexEntityId>>() }.push(value);
    0
}

extern "C" fn emit_key(data: *mut c_void, key: ByteView) -> u32 {
    // SAFETY: The managed callback keeps the key bytes live for this sink call.
    let Ok(key) = (unsafe { key.bytes() }) else {
        return 1;
    };
    // SAFETY: The managed callback forwards the scoped output slot synchronously.
    unsafe { &mut *data.cast::<Vec<Vec<u8>>>() }.push(key.to_vec());
    0
}

/// # Safety
/// Keep the graph and name live for this call and provide an independent,
/// writable acceptance flag. Upon acceptance the callback table and context
/// stay live until the native owner calls release exactly once. Index
/// callbacks must return synchronously and avoid reentering the same graph.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_register_secondary_index(
    graph: *const GraphHandle,
    name: ByteView,
    callbacks: Callbacks,
    context: usize,
    accepted: *mut u8,
) -> Status {
    crate::error_details::clear();
    if accepted.is_null() {
        return Status::InvalidArgument;
    }
    // SAFETY: The caller guarantees a writable independent acceptance flag.
    unsafe { accepted.write(0) };
    let (Some(release), Some(clear), Some(apply), Some(lookup), Some(keys)) = (
        callbacks.release,
        callbacks.clear,
        callbacks.apply,
        callbacks.lookup,
        callbacks.keys,
    ) else {
        return Status::InvalidArgument;
    };
    // SAFETY: The export guarantees a live handle and readable name.
    unsafe {
        with_graph(graph, |graph| {
            let name = match name.bytes().and_then(utf8) {
                Ok(name) => name.to_owned(),
                Err(status) => return status,
            };
            let index = ManagedIndex {
                name,
                context,
                release,
                clear,
                apply,
                lookup,
                keys,
            };
            accepted.write(1);
            graph
                .register_secondary_index(Box::new(index))
                .map_or_else(entity_error, |()| Status::Ok)
        })
    }
}

/// # Safety
/// Keep the graph and input buffers live for this call. The receiver must
/// return synchronously.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_lookup_secondary_index(
    graph: *const GraphHandle,
    name: ByteView,
    key: ByteView,
    transaction: u64,
    has_transaction: u8,
    receive: Option<IdReceiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    // SAFETY: The export guarantees a live handle and readable name and key buffers.
    unsafe {
        receive_output(
            graph,
            |graph| {
                let name = utf8(name.bytes()?)?;
                let key = key.bytes()?;
                match has_transaction {
                    0 => graph.lookup_secondary_index(name, key),
                    1 => graph.lookup_secondary_index_in_txn(transaction, name, key),
                    _ => return Err(Status::InvalidArgument),
                }
                .map_err(entity_error)
            },
            |matches| {
                for id in matches {
                    let status = match id {
                        IndexEntityId::Node(id) => receive(0, id.as_u64()),
                        IndexEntityId::Edge(id) => receive(1, id.as_u64()),
                    };
                    if status != 0 {
                        return status;
                    }
                }
                0
            },
        )
    }
}

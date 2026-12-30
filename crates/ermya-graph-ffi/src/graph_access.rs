// SPDX-License-Identifier: MIT

use std::{cell::Cell, ffi::c_void, ptr};

use ermya_graph::{
    AdjacencyPointer, Edge, EdgeId, Error, GraphAccess, Node, NodeId, Properties, Property, Result,
    gql::ffi_ast,
};

use crate::{
    Status,
    property::{ByteView, PropertyView, read_slice, to_properties, utf8},
};

#[repr(u8)]
#[derive(Clone, Copy)]
enum Operation {
    NodeIds,
    NodesByLabel,
    Node,
    NodeLabel,
    NodeProjected,
    NodeExists,
    NodeVisible,
    NodeCount,
    EdgesByLabel,
    Edge,
    EdgeCount,
    Outgoing,
    Incoming,
    Equal,
    Range,
    Max,
    Without,
    OutgoingByLabel,
    IncomingByLabel,
}

#[repr(C)]
pub struct Request {
    id: u64,
    label: ByteView,
    key: ByteView,
    properties: *const PropertyView,
    property_count: usize,
    projection: *const ByteView,
    projection_count: usize,
    low: i64,
    high: i64,
    flags: u8,
}

impl Request {
    fn new() -> Self {
        Self {
            id: 0,
            label: ByteView::from_bytes(&[]),
            key: ByteView::from_bytes(&[]),
            properties: ptr::null(),
            property_count: 0,
            projection: ptr::null(),
            projection_count: 0,
            low: 0,
            high: 0,
            flags: 0,
        }
    }

    fn id(id: u64) -> Self {
        Self { id, ..Self::new() }
    }

    fn label(label: &str) -> Self {
        Self {
            label: ByteView::from_bytes(label.as_bytes()),
            ..Self::new()
        }
    }

    fn property(label: &str, key: &str) -> Self {
        Self {
            key: ByteView::from_bytes(key.as_bytes()),
            ..Self::label(label)
        }
    }
}

#[repr(C)]
pub struct ReplyView {
    id: u64,
    source: u64,
    target: u64,
    label: ByteView,
    properties: *const PropertyView,
    count: usize,
}

struct Reply {
    id: u64,
    source: u64,
    target: u64,
    label: String,
    properties: Properties,
}

impl Reply {
    fn node(self) -> Node {
        ffi_ast::node_snapshot(NodeId::from_raw(self.id), &self.label, self.properties)
    }

    fn edge(self) -> Edge {
        ffi_ast::edge_snapshot(
            EdgeId::from_raw(self.id),
            &self.label,
            NodeId::from_raw(self.source),
            NodeId::from_raw(self.target),
            self.properties,
        )
    }
}

type Sink = extern "C" fn(*mut c_void, *const ReplyView) -> u32;
pub(crate) type AccessCallback = extern "C" fn(u8, *const Request, *mut c_void, Sink) -> u32;

pub(crate) struct ManagedAccess {
    call: AccessCallback,
    failed: Cell<bool>,
}

impl ManagedAccess {
    pub(crate) fn new(call: AccessCallback) -> Self {
        Self {
            call,
            failed: Cell::new(false),
        }
    }

    pub(crate) fn status(&self) -> Status {
        if self.failed.get() {
            Status::CallbackFailed
        } else {
            Status::Ok
        }
    }

    fn invoke(&self, op: Operation, request: Request) -> Result<Vec<Reply>> {
        if self.failed.get() {
            return Err(callback_error());
        }
        let id = request.id;
        let mut replies = Vec::<Reply>::new();
        let data = ptr::from_mut(&mut replies).cast();
        match (self.call)(op as u8, &request, data, emit_reply) {
            0 => Ok(replies),
            4 => Err(Error::NodeNotFound(NodeId::from_raw(id))),
            8 => Err(Error::EdgeNotFound(EdgeId::from_raw(id))),
            _ => {
                self.failed.set(true);
                Err(callback_error())
            }
        }
    }

    fn one(&self, op: Operation, request: Request) -> Result<Reply> {
        let mut replies = self.invoke(op, request)?;
        if replies.len() != 1 {
            self.failed.set(true);
            return Err(callback_error());
        }
        replies.pop().ok_or_else(callback_error)
    }

    fn nodes(&self, op: Operation, request: Request) -> Vec<NodeId> {
        self.invoke(op, request)
            .unwrap_or_default()
            .into_iter()
            .map(|reply| NodeId::from_raw(reply.id))
            .collect()
    }

    fn edges(&self, op: Operation, request: Request) -> Result<Vec<Edge>> {
        self.invoke(op, request)
            .map(|edges| edges.into_iter().map(Reply::edge).collect())
    }

    fn scalar(&self, op: Operation, request: Request) -> u64 {
        self.one(op, request).map_or(0, |reply| reply.id)
    }
}

pub(crate) fn receive<T>(
    callback: Option<AccessCallback>,
    read: impl FnOnce(&ManagedAccess) -> std::result::Result<T, Status>,
    send: impl FnOnce(T) -> u32,
) -> Status {
    let Some(callback) = callback else {
        return Status::InvalidArgument;
    };
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let graph = ManagedAccess::new(callback);
        let result = read(&graph);
        if graph.failed.get() {
            return Status::CallbackFailed;
        }
        match result {
            Ok(value) => {
                if send(value) == 0 {
                    Status::Ok
                } else {
                    Status::CallbackFailed
                }
            }
            Err(status) => status,
        }
    }))
    .unwrap_or(Status::EnginePanicked)
}

fn callback_error() -> Error {
    Error::Io(std::io::Error::other("managed GraphAccess callback failed"))
}

extern "C" fn emit_reply(output: *mut c_void, value: *const ReplyView) -> u32 {
    // SAFETY: The managed callback guarantees a live reply and nested readable buffers.
    let result = unsafe {
        (|| {
            let value = read_slice(value, 1)?
                .first()
                .ok_or(Status::InvalidArgument)?;
            Ok::<_, Status>(Reply {
                id: value.id,
                source: value.source,
                target: value.target,
                label: utf8(value.label.bytes()?)?.to_owned(),
                properties: to_properties(read_slice(value.properties, value.count)?)?,
            })
        })()
    };
    match result {
        Ok(value) => {
            // SAFETY: The managed callback forwards the synchronous, non-retained output slot.
            unsafe { &mut *output.cast::<Vec<Reply>>() }.push(value);
            0
        }
        Err(_) => 1,
    }
}

impl GraphAccess for ManagedAccess {
    fn node_ids(&self) -> Vec<NodeId> {
        self.nodes(Operation::NodeIds, Request::new())
    }

    fn nodes_by_label(&self, label: &str) -> Vec<NodeId> {
        self.nodes(Operation::NodesByLabel, Request::label(label))
    }

    fn node(&self, id: NodeId) -> Result<Node> {
        self.one(Operation::Node, Request::id(id.as_u64()))
            .map(Reply::node)
    }

    fn node_label(&self, id: NodeId) -> Result<String> {
        self.one(Operation::NodeLabel, Request::id(id.as_u64()))
            .map(|reply| reply.label)
    }

    fn node_projected(&self, id: NodeId, keys: &[&str]) -> Result<Node> {
        let keys: Vec<_> = keys
            .iter()
            .map(|key| ByteView::from_bytes(key.as_bytes()))
            .collect();
        self.one(
            Operation::NodeProjected,
            Request {
                projection: keys.as_ptr(),
                projection_count: keys.len(),
                ..Request::id(id.as_u64())
            },
        )
        .map(Reply::node)
    }

    fn node_exists(&self, id: NodeId) -> bool {
        self.scalar(Operation::NodeExists, Request::id(id.as_u64())) != 0
    }

    fn node_visible(&self, id: NodeId) -> bool {
        self.scalar(Operation::NodeVisible, Request::id(id.as_u64())) != 0
    }

    fn node_count(&self) -> usize {
        self.scalar(Operation::NodeCount, Request::new()) as usize
    }

    fn edges_by_label(&self, label: &str) -> Vec<EdgeId> {
        self.invoke(Operation::EdgesByLabel, Request::label(label))
            .unwrap_or_default()
            .into_iter()
            .map(|reply| EdgeId::from_raw(reply.id))
            .collect()
    }

    fn edge(&self, id: EdgeId) -> Result<Edge> {
        self.one(Operation::Edge, Request::id(id.as_u64()))
            .map(Reply::edge)
    }

    fn edge_count(&self) -> usize {
        self.scalar(Operation::EdgeCount, Request::new()) as usize
    }

    fn outgoing_edges(&self, id: NodeId) -> Result<Vec<Edge>> {
        self.edges(Operation::Outgoing, Request::id(id.as_u64()))
    }

    fn incoming_edges(&self, id: NodeId) -> Result<Vec<Edge>> {
        self.edges(Operation::Incoming, Request::id(id.as_u64()))
    }

    fn add_node(&mut self, _: &str, _: Properties) -> Result<NodeId> {
        Err(managed_access_read_only())
    }

    fn update_node(&mut self, _: NodeId, _: &Node) -> Result<()> {
        Err(managed_access_read_only())
    }

    fn remove_node(&mut self, _: NodeId) -> Result<Node> {
        Err(managed_access_read_only())
    }

    fn add_edge(&mut self, _: &str, _: NodeId, _: NodeId, _: Properties) -> Result<EdgeId> {
        Err(managed_access_read_only())
    }

    fn update_edge(&mut self, _: EdgeId, _: &Edge) -> Result<()> {
        Err(managed_access_read_only())
    }

    fn remove_edge(&mut self, _: EdgeId) -> Result<Edge> {
        Err(managed_access_read_only())
    }

    fn nodes_by_label_and_property(&self, label: &str, key: &str, value: &Property) -> Vec<NodeId> {
        let property = PropertyView::borrow(key, value);
        self.nodes(
            Operation::Equal,
            Request {
                properties: &property,
                property_count: 1,
                ..Request::property(label, key)
            },
        )
    }

    fn nodes_by_label_and_property_range(
        &self,
        label: &str,
        key: &str,
        low: Option<i64>,
        high: Option<i64>,
    ) -> Vec<NodeId> {
        self.nodes(
            Operation::Range,
            Request {
                low: low.unwrap_or_default(),
                high: high.unwrap_or_default(),
                flags: u8::from(low.is_some()) | (u8::from(high.is_some()) << 1),
                ..Request::property(label, key)
            },
        )
    }

    fn max_node_by_property(&self, label: &str, key: &str) -> Option<NodeId> {
        self.nodes(Operation::Max, Request::property(label, key))
            .into_iter()
            .next()
    }

    fn nodes_by_label_without_property(&self, label: &str, key: &str) -> Vec<NodeId> {
        self.nodes(Operation::Without, Request::property(label, key))
    }

    fn outgoing_edges_by_label(&self, node: NodeId, label: &str) -> Result<Vec<Edge>> {
        self.edges(
            Operation::OutgoingByLabel,
            Request {
                id: node.as_u64(),
                ..Request::label(label)
            },
        )
    }

    fn incoming_edges_by_label(&self, node: NodeId, label: &str) -> Result<Vec<Edge>> {
        self.edges(
            Operation::IncomingByLabel,
            Request {
                id: node.as_u64(),
                ..Request::label(label)
            },
        )
    }
}

fn managed_access_read_only() -> Error {
    Error::GqlUnsupported("the managed query provider is read-only".into())
}

type AdjacencyReceiver = extern "C" fn(u32, u32, u8) -> u32;

/// # Safety
/// Keep the graph handle and receiver live throughout this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_adj_pointer(
    graph: *const crate::GraphHandle,
    node: u64,
    receive: Option<AdjacencyReceiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    // SAFETY: The export guarantees a live handle and a synchronous receiver.
    unsafe {
        crate::entities::receive_output(
            graph,
            |graph| {
                GraphAccess::adj_pointer(graph, NodeId::from_raw(node))
                    .map_err(crate::entities::entity_error)
            },
            |pointer| {
                pointer.map_or(0, |pointer| {
                    receive(
                        pointer.outgoing_page.unwrap_or_default(),
                        pointer.incoming_page.unwrap_or_default(),
                        u8::from(pointer.outgoing_page.is_some())
                            | (u8::from(pointer.incoming_page.is_some()) << 1),
                    )
                })
            },
        )
    }
}

/// # Safety
/// Keep the graph handle live throughout this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_set_adj_pointer(
    graph: *const crate::GraphHandle,
    node: u64,
    outgoing: u32,
    incoming: u32,
    flags: u8,
) -> Status {
    crate::error_details::clear();
    if flags & !3 != 0 {
        return Status::InvalidArgument;
    }
    // SAFETY: The export guarantees a live handle.
    unsafe {
        crate::with_graph(graph, |graph| {
            let node = NodeId::from_raw(node);
            if !GraphAccess::node_exists(graph, node) {
                return crate::entities::entity_error(Error::NodeNotFound(node));
            }
            let requested = AdjacencyPointer {
                outgoing_page: (flags & 1 != 0).then_some(outgoing),
                incoming_page: (flags & 2 != 0).then_some(incoming),
            };
            let current = match GraphAccess::adj_pointer(graph, node) {
                Ok(pointer) => pointer.unwrap_or(AdjacencyPointer {
                    outgoing_page: None,
                    incoming_page: None,
                }),
                Err(error) => return crate::entities::entity_error(error),
            };
            if requested != current {
                return Status::InvalidArgument;
            }
            GraphAccess::set_adj_pointer(graph, node, requested);
            Status::Ok
        })
    }
}

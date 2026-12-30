// SPDX-License-Identifier: MIT

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;

use ermya_graph::{Edge, EdgeId, Error, Graph, Node, NodeId, Properties};

use crate::{
    GraphHandle, Status,
    property::{ByteView, PropertyView, read_slice, to_properties, utf8},
    with_graph,
};

type Utf8Receiver = extern "C" fn(*const u8, usize) -> u32;
pub(crate) type NodeReceiver = extern "C" fn(ByteView, *const PropertyView, usize) -> u32;
pub(crate) type EdgeReceiver = extern "C" fn(u64, u64, ByteView, *const PropertyView, usize) -> u32;

/// # Safety
/// The handle must be live. A nonzero label length requires that many readable
/// bytes from label. The output must be writable and independent of both.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_add_node(
    handle: *const GraphHandle,
    label: *const u8,
    label_len: usize,
    id: *mut u64,
) -> Status {
    crate::error_details::clear();
    // SAFETY: Forward the supplied buffers and use an empty property slice.
    unsafe { ermya_graph_add_node_with_properties(handle, label, label_len, ptr::null(), 0, id) }
}

/// # Safety
/// The handle must be live. Nonempty inputs and their nested buffers must be
/// readable and aligned. The output must be writable and independent of them.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_add_node_with_properties(
    handle: *const GraphHandle,
    label: *const u8,
    label_len: usize,
    properties: *const PropertyView,
    property_count: usize,
    id: *mut u64,
) -> Status {
    crate::error_details::clear();
    if id.is_null() || !id.is_aligned() {
        return Status::InvalidArgument;
    }
    // SAFETY: The caller keeps all input and output buffers valid during the call.
    unsafe {
        with_graph(handle, |graph| {
            let (label, properties) =
                match read_entity_input(label, label_len, properties, property_count) {
                    Ok(input) => input,
                    Err(status) => return status,
                };
            match graph.add_node(label, properties) {
                Ok(node_id) => {
                    id.write(node_id.as_u64());
                    Status::Ok
                }
                Err(error) => entity_error(error),
            }
        })
    }
}

/// # Safety
/// The handle must be live. The receiver may read the buffers only while
/// called and must return zero on success or nonzero on failure.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_node(
    handle: *const GraphHandle,
    id: u64,
    receive: Option<NodeReceiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    // SAFETY: The caller keeps the handle live until the call returns.
    unsafe {
        receive_output(
            handle,
            |graph| graph.node(NodeId::from_raw(id)).map_err(entity_error),
            |node| send_node(&node, receive),
        )
    }
}

/// # Safety
/// The handle must be live. The receiver may read the buffer only during the
/// callback and must return zero on success or nonzero on failure.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_node_label(
    handle: *const GraphHandle,
    id: u64,
    receive: Option<Utf8Receiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    // SAFETY: The caller keeps the handle live until the call returns.
    unsafe {
        receive_output(
            handle,
            |graph| graph.node_label(NodeId::from_raw(id)).map_err(entity_error),
            |label| receive(label.as_ptr(), label.len()),
        )
    }
}

pub(crate) unsafe fn receive_output<T>(
    handle: *const GraphHandle,
    read: impl FnOnce(&Graph) -> Result<T, Status>,
    receive: impl FnOnce(T) -> u32,
) -> Status {
    // SAFETY: The caller keeps the handle live until the call returns.
    output(
        |result| unsafe { crate::with_read_graph(handle, |graph| capture(result, read(graph))) },
        receive,
    )
}

unsafe fn mutate_and_receive<T>(
    handle: *const GraphHandle,
    action: impl FnOnce(&mut Graph) -> ermya_graph::Result<T>,
    receive: impl FnOnce(T) -> u32,
) -> Status {
    // SAFETY: The caller keeps the handle live until the call returns.
    output(
        |result| unsafe {
            with_graph(handle, |graph| {
                capture(result, action(graph).map_err(entity_error))
            })
        },
        receive,
    )
}

fn capture<T>(slot: &mut Option<T>, value: Result<T, Status>) -> Status {
    match value {
        Ok(value) => {
            *slot = Some(value);
            Status::Ok
        }
        Err(status) => status,
    }
}

fn output<T>(
    read: impl FnOnce(&mut Option<T>) -> Status,
    receive: impl FnOnce(T) -> u32,
) -> Status {
    let mut value = None;
    let status = read(&mut value);
    let Some(value) = value else {
        return status;
    };
    catch_unwind(AssertUnwindSafe(|| {
        if receive(value) == 0 {
            Status::Ok
        } else {
            Status::CallbackFailed
        }
    }))
    .unwrap_or(Status::EnginePanicked)
}

/// # Safety
/// All nonempty inputs and their nested buffers must be readable and aligned.
/// The handle stays live, and the output must be writable and independent.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_add_edge(
    handle: *const GraphHandle,
    label: *const u8,
    label_len: usize,
    source: u64,
    target: u64,
    properties: *const PropertyView,
    property_count: usize,
    id: *mut u64,
) -> Status {
    crate::error_details::clear();
    if id.is_null() || !id.is_aligned() {
        return Status::InvalidArgument;
    }
    // SAFETY: The caller keeps all input and output buffers valid during the call.
    unsafe {
        with_graph(handle, |graph| {
            let (label, properties) =
                match read_entity_input(label, label_len, properties, property_count) {
                    Ok(input) => input,
                    Err(status) => return status,
                };
            match graph.add_edge(
                label,
                NodeId::from_raw(source),
                NodeId::from_raw(target),
                properties,
            ) {
                Ok(edge_id) => {
                    id.write(edge_id.as_u64());
                    Status::Ok
                }
                Err(error) => entity_error(error),
            }
        })
    }
}

/// # Safety
/// The handle must be live. The receiver may read the buffers only while called.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_edge(
    handle: *const GraphHandle,
    id: u64,
    receive: Option<EdgeReceiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    // SAFETY: The caller keeps the handle valid until the call returns.
    unsafe {
        receive_output(
            handle,
            |graph| graph.edge(EdgeId::from_raw(id)).map_err(entity_error),
            |edge| send_edge(&edge, receive),
        )
    }
}

/// # Safety
/// The handle must be live. The receiver may read the buffers only while called.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_remove_edge(
    handle: *const GraphHandle,
    id: u64,
    receive: Option<EdgeReceiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    // SAFETY: The caller keeps the handle valid until the call returns.
    unsafe {
        mutate_and_receive(
            handle,
            |graph| graph.remove_edge(EdgeId::from_raw(id)),
            |edge| send_edge(&edge, receive),
        )
    }
}

/// # Safety
/// The handle must be live. The receiver may read the buffers only while called.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_remove_node(
    handle: *const GraphHandle,
    id: u64,
    receive: Option<NodeReceiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    // SAFETY: The caller keeps the handle valid until the call returns.
    unsafe {
        mutate_and_receive(
            handle,
            |graph| graph.remove_node(NodeId::from_raw(id)),
            |node| send_node(&node, receive),
        )
    }
}

pub(crate) fn send_node(node: &Node, receive: NodeReceiver) -> u32 {
    send_properties(node.label(), node.properties(), |label, properties, len| {
        receive(label, properties, len)
    })
}

pub(crate) fn send_edge(edge: &Edge, receive: EdgeReceiver) -> u32 {
    send_properties(edge.label(), edge.properties(), |label, properties, len| {
        receive(
            edge.source().as_u64(),
            edge.target().as_u64(),
            label,
            properties,
            len,
        )
    })
}

pub(crate) fn send_properties(
    label: &str,
    properties: &Properties,
    receive: impl FnOnce(ByteView, *const PropertyView, usize) -> u32,
) -> u32 {
    let views: Vec<_> = properties
        .iter()
        .map(|(key, value)| PropertyView::borrow(key, value))
        .collect();
    receive(
        ByteView::from_bytes(label.as_bytes()),
        views.as_ptr(),
        views.len(),
    )
}

pub(crate) fn entity_error(error: Error) -> Status {
    let status = match &error {
        Error::NotPersisted => Status::StoreNotFound,
        Error::Backup(_) => Status::BackupError,
        Error::WalCorrupt(_) => Status::WalError,
        Error::GqlSyntaxError { .. } => Status::GqlSyntaxError,
        Error::GqlCompileError(_) => Status::GqlCompileError,
        Error::GqlMutationError(_) => Status::GqlMutationError,
        Error::GqlUnsupported(_) => Status::GqlUnsupported,
        Error::NodeNotFound(_) => Status::NodeNotFound,
        Error::EdgeNotFound(_) => Status::EdgeNotFound,
        Error::MvccNotEnabled => Status::MvccNotEnabled,
        Error::TxnNotActive(_) => Status::TransactionNotActive,
        Error::WriteConflict => Status::WriteConflict,
        Error::ConstraintViolation { .. } => Status::ConstraintViolation,
        Error::TxnMemoryCapExceeded { .. } => Status::TransactionMemoryCapExceeded,
        Error::PrivateStorage(_) => Status::PrivateStorageError,
        Error::InvalidPattern(_) => Status::InvalidPattern,
        Error::PatternVariableNotFound(_) => Status::PatternVariableNotFound,
        Error::SecondaryIndex(_) => Status::SecondaryIndexError,
        Error::QuotaExceeded { .. } => Status::QuotaExceeded,
        Error::BatchLimitExceeded { .. } => Status::BatchLimitExceeded,
        Error::Io(error)
            if error
                .get_ref()
                .is_some_and(|inner| inner.is::<crate::hooks::QuotaCallbackFailed>()) =>
        {
            Status::CallbackFailed
        }
        _ => Status::EngineError,
    };
    crate::error_details::remember(status, error);
    status
}

pub(crate) unsafe fn read_entity_input<'a>(
    label: *const u8,
    label_len: usize,
    properties: *const PropertyView,
    property_count: usize,
) -> Result<(&'a str, Properties), Status> {
    // SAFETY: The export guarantees valid input buffers through this borrow.
    let label = utf8(unsafe { read_slice(label, label_len)? })?;
    let properties = unsafe { to_properties(read_slice(properties, property_count)?)? };
    Ok((label, properties))
}

/// # Safety
/// Keep the graph and all nonempty input buffers live and readable for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_update_node(
    handle: *const GraphHandle,
    id: u64,
    label: *const u8,
    label_len: usize,
    properties: *const PropertyView,
    property_count: usize,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees the input lifetimes.
    unsafe {
        update_entity(
            handle,
            label,
            label_len,
            properties,
            property_count,
            |graph, label, properties| {
                let id = NodeId::from_raw(id);
                let mut node = graph.node(id)?;
                node.set_label(label);
                *node.properties_mut() = properties;
                graph.update_node(id, &node)
            },
        )
    }
}

/// # Safety
/// Keep the graph and all nonempty input buffers live and readable for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_update_edge(
    handle: *const GraphHandle,
    id: u64,
    source: u64,
    target: u64,
    label: *const u8,
    label_len: usize,
    properties: *const PropertyView,
    property_count: usize,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees the input lifetimes.
    unsafe {
        update_entity(
            handle,
            label,
            label_len,
            properties,
            property_count,
            |graph, label, properties| {
                let id = EdgeId::from_raw(id);
                let mut edge = graph.edge(id)?;
                if edge.source().as_u64() != source || edge.target().as_u64() != target {
                    return Err(Error::InvalidEntityUpdate("edge endpoints cannot change"));
                }
                edge.set_label(label);
                *edge.properties_mut() = properties;
                graph.update_edge(id, &edge)
            },
        )
    }
}

pub(crate) unsafe fn update_entity(
    handle: *const GraphHandle,
    label: *const u8,
    label_len: usize,
    properties: *const PropertyView,
    property_count: usize,
    update: impl FnOnce(&mut Graph, &str, Properties) -> ermya_graph::Result<()>,
) -> Status {
    // SAFETY: The caller guarantees the input lifetimes.
    unsafe {
        with_graph(handle, |graph| {
            let (label, properties) =
                match read_entity_input(label, label_len, properties, property_count) {
                    Ok(input) => input,
                    Err(status) => return status,
                };
            match update(graph, label, properties) {
                Ok(()) => Status::Ok,
                Err(error) => entity_error(error),
            }
        })
    }
}

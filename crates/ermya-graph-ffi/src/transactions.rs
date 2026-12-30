// SPDX-License-Identifier: MIT

use ermya_graph::{EdgeId, Error, Graph, NodeId};

use crate::{
    GraphHandle, Status,
    entities::{
        EdgeReceiver, NodeReceiver, entity_error, read_entity_input, receive_output, send_edge,
        send_node, update_entity,
    },
    property::PropertyView,
    with_graph, with_read_graph,
};

use crate::property::{read_slice, utf8};
use crate::selection::{AdjacencyReceiver, IdsReceiver, receive_edges, receive_ids};
use crate::shared::SharedReceiver;
use ermya_graph::{GraphAccess, gql::TxnReadView};

/// # Safety
/// Keep the handle live. The receiver must use the borrowed handle only on
/// this thread during this call, without reentering the original graph handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_with_txn_read_view(
    handle: *const GraphHandle,
    txn: u64,
    receive: Option<SharedReceiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    // SAFETY: The guard and stack-allocated handle outlive the receiver.
    unsafe {
        with_read_graph(handle, |graph| match check_active_transaction(graph, txn) {
            Ok(()) => callback_status(receive(&GraphHandle::Read(graph))),
            Err(error) => entity_error(error),
        })
    }
}

/// # Safety
/// Keep the handle live. The receiver must use the borrowed handle only on
/// this thread during this call, without reentering the original graph handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_with_txn_view(
    handle: *const GraphHandle,
    txn: u64,
    receive: Option<SharedReceiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    // SAFETY: The exclusive guard and stack-allocated handle outlive the receiver.
    unsafe {
        with_graph(handle, |graph| match check_active_transaction(graph, txn) {
            Ok(()) => callback_status(receive(&GraphHandle::Write(graph))),
            Err(error) => entity_error(error),
        })
    }
}

fn check_active_transaction(graph: &Graph, txn: u64) -> Result<(), Error> {
    if !graph.mvcc_enabled() {
        return Err(Error::MvccNotEnabled);
    }
    if !graph.txn_is_active(txn) {
        return Err(Error::TxnNotActive(txn));
    }
    Ok(())
}

fn callback_status(code: u32) -> Status {
    if code == 0 {
        Status::Ok
    } else {
        Status::CallbackFailed
    }
}

/// # Safety
/// Keep the handle and label valid. The receiver must copy the IDs during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_edges_by_label_in_transaction(
    handle: *const GraphHandle,
    txn: u64,
    label: *const u8,
    label_len: usize,
    receive: Option<IdsReceiver>,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The handle and label are live and the receiver copies the output.
    unsafe {
        receive_ids(handle, receive, |graph| {
            check_active_transaction(graph, txn).map_err(entity_error)?;
            let label = utf8(read_slice(label, label_len)?)?;
            Ok(TxnReadView::new(graph, txn)
                .edges_by_label(label)
                .into_iter()
                .map(EdgeId::as_u64)
                .collect())
        })
    }
}

/// # Safety
/// Keep the graph handle live throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_enable_mvcc(handle: *const GraphHandle) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller keeps the handle live.
    unsafe {
        with_graph(handle, |graph| {
            graph.enable_mvcc();
            Status::Ok
        })
    }
}

/// # Safety
/// Keep the handle live and the output independently writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_mvcc_enabled(
    handle: *const GraphHandle,
    value: *mut u8,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees the handle and output lifetimes.
    unsafe { read_flag(handle, value, Graph::mvcc_enabled) }
}

/// # Safety
/// Keep the handle live and the output independently writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_begin_transaction(
    handle: *const GraphHandle,
    id: *mut u64,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees the handle and output lifetimes.
    unsafe { write_result(handle, id, |graph| graph.begin_txn().map_err(entity_error)) }
}

/// # Safety
/// Keep the graph handle live throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_commit_transaction(
    handle: *const GraphHandle,
    txn: u64,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller keeps the handle live.
    unsafe { mutate(handle, |graph| graph.commit_txn(txn)) }
}

/// # Safety
/// Keep the graph handle live throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_rollback_transaction(
    handle: *const GraphHandle,
    txn: u64,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller keeps the handle live.
    unsafe { mutate(handle, |graph| graph.rollback_txn(txn)) }
}

/// # Safety
/// Keep the handle live and the output independently writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_transaction_is_active(
    handle: *const GraphHandle,
    txn: u64,
    active: *mut u8,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees the handle and output lifetimes.
    unsafe { read_flag(handle, active, |graph| graph.txn_is_active(txn)) }
}

/// # Safety
/// Keep all input buffers readable, the graph live and the output independently writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_add_node_in_transaction(
    handle: *const GraphHandle,
    txn: u64,
    label: *const u8,
    len: usize,
    properties: *const PropertyView,
    count: usize,
    output: *mut u64,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees valid input buffers and output slot.
    unsafe {
        write_result(handle, output, |graph| {
            let (label, properties) = read_entity_input(label, len, properties, count)?;
            graph
                .add_node_in_txn(txn, label, properties)
                .map(NodeId::as_u64)
                .map_err(entity_error)
        })
    }
}

/// # Safety
/// Keep the handle live. The receiver may read the buffers only while called.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_node_in_transaction(
    handle: *const GraphHandle,
    txn: u64,
    node: u64,
    receive: Option<NodeReceiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    // SAFETY: The caller guarantees the handle and receiver lifetimes.
    unsafe {
        receive_output(
            handle,
            |graph| {
                graph
                    .node_in_txn(txn, NodeId::from_raw(node))
                    .map_err(entity_error)
            },
            |node| send_node(&node, receive),
        )
    }
}

/// # Safety
/// Keep the handle live and the output independently writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_node_visible(
    handle: *const GraphHandle,
    node: u64,
    value: *mut u8,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees the handle and output lifetimes.
    unsafe {
        read_flag(handle, value, |graph| {
            graph.node_visible(NodeId::from_raw(node))
        })
    }
}

/// # Safety
/// Keep the handle live and the output independently writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_node_visible_in_transaction(
    handle: *const GraphHandle,
    txn: u64,
    node: u64,
    value: *mut u8,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees the handle and output lifetimes.
    unsafe {
        read_flag(handle, value, |graph| {
            graph.node_visible_in_txn(txn, NodeId::from_raw(node))
        })
    }
}

/// # Safety
/// Keep the handle live and the output independently writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_vacuum_once(
    handle: *const GraphHandle,
    count: *mut usize,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees the handle and output lifetimes.
    unsafe {
        write_result(handle, count, |graph| {
            graph.vacuum_once().map_err(entity_error)
        })
    }
}

unsafe fn mutate(
    handle: *const GraphHandle,
    action: impl FnOnce(&mut Graph) -> ermya_graph::Result<()>,
) -> Status {
    // SAFETY: The caller keeps the handle live for the duration of the operation.
    unsafe {
        with_graph(handle, |graph| match action(graph) {
            Ok(()) => Status::Ok,
            Err(error) => entity_error(error),
        })
    }
}

unsafe fn write_result<T>(
    handle: *const GraphHandle,
    output: *mut T,
    action: impl FnOnce(&mut Graph) -> Result<T, Status>,
) -> Status {
    if output.is_null() || !output.is_aligned() {
        return Status::InvalidArgument;
    }
    // SAFETY: The caller guarantees a live handle and a writable output slot.
    unsafe {
        with_graph(handle, |graph| match action(graph) {
            Ok(value) => {
                output.write(value);
                Status::Ok
            }
            Err(status) => status,
        })
    }
}

unsafe fn read_flag(
    handle: *const GraphHandle,
    output: *mut u8,
    read: impl FnOnce(&Graph) -> bool,
) -> Status {
    if output.is_null() {
        return Status::InvalidArgument;
    }
    // SAFETY: The caller guarantees a live handle and a writable output slot.
    unsafe {
        with_read_graph(handle, |graph| {
            output.write(u8::from(read(graph)));
            Status::Ok
        })
    }
}

/// # Safety
/// Keep the graph and input buffers valid and the output independently writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_add_edge_in_transaction(
    handle: *const GraphHandle,
    txn: u64,
    source: u64,
    target: u64,
    label: *const u8,
    len: usize,
    properties: *const PropertyView,
    count: usize,
    output: *mut u64,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees valid input buffers and output slot.
    unsafe {
        write_result(handle, output, |graph| {
            let (label, properties) = read_entity_input(label, len, properties, count)?;
            graph
                .add_edge_in_txn(
                    txn,
                    label,
                    NodeId::from_raw(source),
                    NodeId::from_raw(target),
                    properties,
                )
                .map(EdgeId::as_u64)
                .map_err(entity_error)
        })
    }
}

/// # Safety
/// Keep the handle live. The receiver may read the buffers only while called.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_edge_in_transaction(
    handle: *const GraphHandle,
    txn: u64,
    edge: u64,
    receive: Option<EdgeReceiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    // SAFETY: The caller guarantees the handle and receiver lifetimes.
    unsafe {
        receive_output(
            handle,
            |graph| {
                graph
                    .edge_in_txn(txn, EdgeId::from_raw(edge))
                    .map_err(entity_error)
            },
            |edge| send_edge(&edge, receive),
        )
    }
}

/// # Safety
/// Keep the graph and input buffers valid throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_update_node_in_transaction(
    handle: *const GraphHandle,
    txn: u64,
    node: u64,
    label: *const u8,
    len: usize,
    properties: *const PropertyView,
    count: usize,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees the handle and input lifetimes.
    unsafe {
        update_entity(
            handle,
            label,
            len,
            properties,
            count,
            |graph, label, properties| {
                let id = NodeId::from_raw(node);
                let mut node = graph.node_in_txn(txn, id)?;
                node.set_label(label);
                *node.properties_mut() = properties;
                graph.update_node_in_txn(txn, id, &node)
            },
        )
    }
}

/// # Safety
/// Keep the graph and input buffers valid throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_update_edge_in_transaction(
    handle: *const GraphHandle,
    txn: u64,
    edge: u64,
    source: u64,
    target: u64,
    label: *const u8,
    len: usize,
    properties: *const PropertyView,
    count: usize,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees the handle and input lifetimes.
    unsafe {
        update_entity(
            handle,
            label,
            len,
            properties,
            count,
            |graph, label, properties| {
                let id = EdgeId::from_raw(edge);
                let mut edge = graph.edge_in_txn(txn, id)?;
                if edge.source().as_u64() != source || edge.target().as_u64() != target {
                    return Err(Error::InvalidEntityUpdate("edge endpoints cannot change"));
                }
                edge.set_label(label);
                *edge.properties_mut() = properties;
                graph.update_edge_in_txn(txn, id, &edge)
            },
        )
    }
}

/// # Safety
/// Keep the graph handle live throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_remove_node_in_transaction(
    handle: *const GraphHandle,
    txn: u64,
    node: u64,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller keeps the handle live.
    unsafe {
        mutate(handle, |graph| {
            graph.remove_node_in_txn(txn, NodeId::from_raw(node))
        })
    }
}

/// # Safety
/// Keep the graph handle live throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_remove_edge_in_transaction(
    handle: *const GraphHandle,
    txn: u64,
    edge: u64,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller keeps the handle live.
    unsafe {
        mutate(handle, |graph| {
            graph.remove_edge_in_txn(txn, EdgeId::from_raw(edge))
        })
    }
}

/// # Safety
/// Keep the graph live and the count independently writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_node_count_in_transaction(
    handle: *const GraphHandle,
    txn: u64,
    output: *mut usize,
) -> Status {
    crate::error_details::clear();
    if output.is_null() || !output.is_aligned() {
        return Status::InvalidArgument;
    }
    // SAFETY: The caller guarantees a live handle and a writable output slot.
    unsafe {
        with_read_graph(handle, |graph| match graph.node_count_in_txn(txn) {
            Ok(count) => {
                output.write(count);
                Status::Ok
            }
            Err(error) => entity_error(error),
        })
    }
}

/// # Safety
/// Keep the graph live. The receiver may read the buffer only while called.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_node_ids_in_transaction(
    handle: *const GraphHandle,
    txn: u64,
    receive: Option<IdsReceiver>,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees the handle and receiver lifetimes.
    unsafe {
        receive_ids(handle, receive, |graph| {
            let ids = graph.node_ids_in_txn(txn).map_err(entity_error)?;
            Ok(ids.into_iter().map(NodeId::as_u64).collect())
        })
    }
}

/// # Safety
/// Keep the graph and label valid. The receiver may read the buffer only while called.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_nodes_by_label_in_transaction(
    handle: *const GraphHandle,
    txn: u64,
    label: *const u8,
    len: usize,
    receive: Option<IdsReceiver>,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees the input and receiver lifetimes.
    unsafe {
        receive_ids(handle, receive, |graph| {
            let ids = graph
                .nodes_by_label_in_txn(txn, utf8(read_slice(label, len)?)?)
                .map_err(entity_error)?;
            Ok(ids.into_iter().map(NodeId::as_u64).collect())
        })
    }
}

/// # Safety
/// Keep the graph live. The receiver may read each buffer only while called.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_outgoing_edges_in_transaction(
    handle: *const GraphHandle,
    txn: u64,
    node: u64,
    receive: Option<AdjacencyReceiver>,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees the handle and receiver lifetimes.
    unsafe {
        receive_edges(handle, receive, |graph| {
            graph
                .outgoing_edges_in_txn(txn, NodeId::from_raw(node))
                .map_err(entity_error)
        })
    }
}

/// # Safety
/// Keep the graph live. The receiver may read each buffer only while called.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_incoming_edges_in_transaction(
    handle: *const GraphHandle,
    txn: u64,
    node: u64,
    receive: Option<AdjacencyReceiver>,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees the handle and receiver lifetimes.
    unsafe {
        receive_edges(handle, receive, |graph| {
            graph
                .incoming_edges_in_txn(txn, NodeId::from_raw(node))
                .map_err(entity_error)
        })
    }
}

/// # Safety
/// Keep the graph and label valid. The receiver may read each buffer only while called.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_outgoing_edges_by_label_in_transaction(
    handle: *const GraphHandle,
    txn: u64,
    node: u64,
    label: *const u8,
    len: usize,
    receive: Option<AdjacencyReceiver>,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees the input and receiver lifetimes.
    unsafe {
        receive_edges(handle, receive, |graph| {
            graph
                .outgoing_edges_by_label_in_txn(
                    txn,
                    NodeId::from_raw(node),
                    utf8(read_slice(label, len)?)?,
                )
                .map_err(entity_error)
        })
    }
}

/// # Safety
/// Keep the graph and label valid. The receiver may read each buffer only while called.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_incoming_edges_by_label_in_transaction(
    handle: *const GraphHandle,
    txn: u64,
    node: u64,
    label: *const u8,
    len: usize,
    receive: Option<AdjacencyReceiver>,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees the input and receiver lifetimes.
    unsafe {
        receive_edges(handle, receive, |graph| {
            graph
                .incoming_edges_by_label_in_txn(
                    txn,
                    NodeId::from_raw(node),
                    utf8(read_slice(label, len)?)?,
                )
                .map_err(entity_error)
        })
    }
}

/// # Safety
/// Keep the graph handle live throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_set_transaction_memory_cap(
    handle: *const GraphHandle,
    has_cap: u8,
    cap: u64,
) -> Status {
    crate::error_details::clear();
    let cap = match has_cap {
        0 => None,
        1 => Some(cap),
        _ => return Status::InvalidArgument,
    };
    // SAFETY: The caller guarantees a live handle.
    unsafe {
        with_graph(handle, |graph| {
            graph.set_txn_memory_cap(cap);
            Status::Ok
        })
    }
}

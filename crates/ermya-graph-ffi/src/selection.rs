// SPDX-License-Identifier: MIT

use ermya_graph::{Edge, EdgeId, Graph, NodeId};

use crate::{
    GraphHandle, Status,
    entities::{NodeReceiver, entity_error, receive_output, send_properties},
    property::{ByteView, PropertyView, read_slice, utf8},
};

pub(crate) type IdsReceiver = extern "C" fn(*const u64, usize) -> u32;

/// # Safety
/// Keep the handle live. The receiver may read the buffer only while called.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_node_ids(
    handle: *const GraphHandle,
    receive: Option<IdsReceiver>,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller keeps the handle live and copies the callback slice.
    unsafe {
        receive_ids(handle, receive, |graph| {
            Ok(graph.node_ids().into_iter().map(NodeId::as_u64).collect())
        })
    }
}

/// # Safety
/// Keep the handle and label valid. The receiver may read the buffer only while called.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_nodes_by_label(
    handle: *const GraphHandle,
    label: *const u8,
    label_len: usize,
    receive: Option<IdsReceiver>,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller keeps the input readable and copies the callback slice.
    unsafe {
        receive_ids(handle, receive, |graph| {
            let label = utf8(read_slice(label, label_len)?)?;
            Ok(graph
                .nodes_by_label(label)
                .into_iter()
                .map(NodeId::as_u64)
                .collect())
        })
    }
}

/// # Safety
/// Keep the handle and label valid. The receiver may read the buffer only while called.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_edges_by_label(
    handle: *const GraphHandle,
    label: *const u8,
    label_len: usize,
    receive: Option<IdsReceiver>,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller keeps the input readable and copies the callback slice.
    unsafe {
        receive_ids(handle, receive, |graph| {
            let label = utf8(read_slice(label, label_len)?)?;
            Ok(graph
                .edges_by_label(label)
                .into_iter()
                .map(EdgeId::as_u64)
                .collect())
        })
    }
}

pub(crate) unsafe fn receive_ids(
    handle: *const GraphHandle,
    receive: Option<IdsReceiver>,
    read: impl FnOnce(&Graph) -> Result<Vec<u64>, Status>,
) -> Status {
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    // SAFETY: The caller keeps the graph live until the call returns.
    unsafe {
        receive_output(
            handle,
            |graph| read(graph),
            |ids| receive(ids.as_ptr(), ids.len()),
        )
    }
}

/// # Safety
/// Keep the graph and all key buffers valid during the call. The receiver may
/// read the result only while called.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_node_projected(
    handle: *const GraphHandle,
    id: u64,
    keys: *const ByteView,
    key_count: usize,
    receive: Option<NodeReceiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    // SAFETY: The caller guarantees all input lifetimes and receiver validity.
    unsafe {
        receive_output(
            handle,
            |graph| {
                let keys = read_slice(keys, key_count)?
                    .iter()
                    .map(|key| utf8(key.bytes()?))
                    .collect::<Result<Vec<_>, _>>()?;
                graph
                    .node_projected(NodeId::from_raw(id), &keys)
                    .map_err(entity_error)
            },
            |node| {
                send_properties(node.label(), node.properties(), |label, properties, len| {
                    receive(label, properties, len)
                })
            },
        )
    }
}

pub(crate) type AdjacencyReceiver =
    extern "C" fn(u64, u64, u64, ByteView, *const PropertyView, usize) -> u32;

/// # Safety
/// Keep the handle live. The receiver may read each buffer only while called.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_outgoing_edges(
    handle: *const GraphHandle,
    node: u64,
    receive: Option<AdjacencyReceiver>,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees the handle and receiver lifetimes.
    unsafe {
        receive_edges(handle, receive, |graph| {
            graph
                .outgoing_edges(NodeId::from_raw(node))
                .map_err(entity_error)
        })
    }
}

/// # Safety
/// Keep the handle live. The receiver may read each buffer only while called.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_incoming_edges(
    handle: *const GraphHandle,
    node: u64,
    receive: Option<AdjacencyReceiver>,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees the handle and receiver lifetimes.
    unsafe {
        receive_edges(handle, receive, |graph| {
            graph
                .incoming_edges(NodeId::from_raw(node))
                .map_err(entity_error)
        })
    }
}

pub(crate) unsafe fn receive_edges(
    handle: *const GraphHandle,
    receive: Option<AdjacencyReceiver>,
    read: impl FnOnce(&Graph) -> Result<Vec<Edge>, Status>,
) -> Status {
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    // SAFETY: The caller guarantees the handle and receiver lifetimes.
    unsafe {
        receive_output(
            handle,
            |graph| read(graph),
            |edges| {
                for edge in edges {
                    let result = send_edge(&edge, receive);
                    if result != 0 {
                        return result;
                    }
                }
                0
            },
        )
    }
}

pub(crate) fn send_edge(edge: &Edge, receive: AdjacencyReceiver) -> u32 {
    send_properties(edge.label(), edge.properties(), |label, properties, len| {
        receive(
            edge.id().as_u64(),
            edge.source().as_u64(),
            edge.target().as_u64(),
            label,
            properties,
            len,
        )
    })
}

/// # Safety
/// Keep the graph and label readable and the callback valid for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_outgoing_edges_by_label(
    handle: *const GraphHandle,
    node: u64,
    label: *const u8,
    len: usize,
    receive: Option<AdjacencyReceiver>,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees readable input and a synchronous receiver.
    unsafe {
        receive_edges(handle, receive, |graph| {
            let label = utf8(read_slice(label, len)?)?;
            graph
                .outgoing_edges_by_label(NodeId::from_raw(node), label)
                .map_err(entity_error)
        })
    }
}

/// # Safety
/// Keep the graph and label readable and the callback valid for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_incoming_edges_by_label(
    handle: *const GraphHandle,
    node: u64,
    label: *const u8,
    len: usize,
    receive: Option<AdjacencyReceiver>,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees readable input and a synchronous receiver.
    unsafe {
        receive_edges(handle, receive, |graph| {
            let label = utf8(read_slice(label, len)?)?;
            graph
                .incoming_edges_by_label(NodeId::from_raw(node), label)
                .map_err(entity_error)
        })
    }
}

/// # Safety
/// Keep the graph and label readable and the callback valid for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_edges_between(
    handle: *const GraphHandle,
    from: u64,
    to: u64,
    label: *const u8,
    len: usize,
    receive: Option<AdjacencyReceiver>,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees readable input and a synchronous receiver.
    unsafe {
        receive_edges(handle, receive, |graph| {
            let label = utf8(read_slice(label, len)?)?;
            graph
                .edges_between(NodeId::from_raw(from), NodeId::from_raw(to), label)
                .map_err(entity_error)
        })
    }
}

/// # Safety
/// Keep the graph and label readable and the output writable throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_has_edge(
    handle: *const GraphHandle,
    from: u64,
    to: u64,
    label: *const u8,
    len: usize,
    output: *mut u8,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees readable input and writable output.
    unsafe {
        write_flag(handle, output, |graph| {
            let label = utf8(read_slice(label, len)?)?;
            graph
                .has_edge(NodeId::from_raw(from), NodeId::from_raw(to), label)
                .map_err(entity_error)
        })
    }
}

/// # Safety
/// Keep the graph readable and the output writable throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_node_exists(
    handle: *const GraphHandle,
    id: u64,
    output: *mut u8,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees readable input and writable output.
    unsafe {
        write_flag(handle, output, |graph| {
            Ok(graph.node_exists(NodeId::from_raw(id)))
        })
    }
}

unsafe fn write_flag(
    handle: *const GraphHandle,
    output: *mut u8,
    read: impl FnOnce(&Graph) -> Result<bool, Status>,
) -> Status {
    if output.is_null() {
        return Status::InvalidArgument;
    }
    // SAFETY: The caller guarantees both the handle and the output slot remain valid.
    unsafe {
        crate::with_read_graph(handle, |graph| match read(graph) {
            Ok(value) => {
                output.write(u8::from(value));
                Status::Ok
            }
            Err(status) => status,
        })
    }
}

type LabelReceiver = extern "C" fn(*const u8, usize) -> u32;

/// # Safety
/// Keep the handle live. The receiver may read each label only while called.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_node_labels(
    handle: *const GraphHandle,
    receive: Option<LabelReceiver>,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees the handle and receiver lifetimes.
    unsafe { receive_labels(handle, receive, Graph::node_labels) }
}

/// # Safety
/// Keep the handle live. The receiver may read each label only while called.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_edge_types(
    handle: *const GraphHandle,
    receive: Option<LabelReceiver>,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees the handle and receiver lifetimes.
    unsafe { receive_labels(handle, receive, Graph::edge_types) }
}

unsafe fn receive_labels(
    handle: *const GraphHandle,
    receive: Option<LabelReceiver>,
    read: fn(&Graph) -> Vec<String>,
) -> Status {
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    // SAFETY: The caller guarantees the handle and receiver lifetimes.
    unsafe {
        receive_output(
            handle,
            |graph| Ok(read(graph)),
            |labels| {
                for label in labels {
                    let result = receive(label.as_ptr(), label.len());
                    if result != 0 {
                        return result;
                    }
                }
                0
            },
        )
    }
}

/// # Safety
/// Keep the graph and input views readable. The receiver is synchronous.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_nodes_by_label_and_property(
    handle: *const GraphHandle,
    label: ByteView,
    key: ByteView,
    value: *const PropertyView,
    receive: Option<IdsReceiver>,
) -> Status {
    crate::error_details::clear();
    if value.is_null() || !value.is_aligned() {
        return Status::InvalidArgument;
    }
    // SAFETY: The caller guarantees the value and slices until this call returns.
    unsafe {
        property_ids(handle, label, key, receive, |graph, label, key| {
            let value = (&*value).decode()?;
            Ok(graph.nodes_by_label_and_property(label, key, &value))
        })
    }
}

/// # Safety
/// Keep the graph and input views readable. The receiver is synchronous.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_nodes_by_label_and_property_range(
    handle: *const GraphHandle,
    label: ByteView,
    key: ByteView,
    lo: i64,
    hi: i64,
    flags: u8,
    receive: Option<IdsReceiver>,
) -> Status {
    crate::error_details::clear();
    if flags > 3 || flags == 3 && lo > hi {
        return Status::InvalidArgument;
    }
    let lo = (flags & 1 != 0).then_some(lo);
    let hi = (flags & 2 != 0).then_some(hi);
    // SAFETY: The caller guarantees the input lifetimes.
    unsafe {
        property_ids(handle, label, key, receive, |graph, label, key| {
            Ok(graph.nodes_by_label_and_property_range(label, key, lo, hi))
        })
    }
}

/// # Safety
/// Keep the graph and input views readable. The receiver is synchronous.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_max_node_by_property(
    handle: *const GraphHandle,
    label: ByteView,
    key: ByteView,
    receive: Option<IdsReceiver>,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees the input lifetimes.
    unsafe {
        property_ids(handle, label, key, receive, |graph, label, key| {
            Ok(graph.max_node_by_property(label, key).into_iter().collect())
        })
    }
}

/// # Safety
/// Keep the graph and input views readable. The receiver is synchronous.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_nodes_by_label_without_property(
    handle: *const GraphHandle,
    label: ByteView,
    key: ByteView,
    receive: Option<IdsReceiver>,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees the input lifetimes.
    unsafe {
        property_ids(handle, label, key, receive, |graph, label, key| {
            Ok(graph.nodes_by_label_without_property(label, key))
        })
    }
}

unsafe fn property_ids(
    handle: *const GraphHandle,
    label: ByteView,
    key: ByteView,
    receive: Option<IdsReceiver>,
    lookup: impl FnOnce(&Graph, &str, &str) -> Result<Vec<NodeId>, Status>,
) -> Status {
    // SAFETY: The caller guarantees the input lifetimes.
    unsafe {
        receive_ids(handle, receive, |graph| {
            let ids = lookup(graph, utf8(label.bytes()?)?, utf8(key.bytes()?)?)?;
            Ok(ids.into_iter().map(NodeId::as_u64).collect())
        })
    }
}

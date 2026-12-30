// SPDX-License-Identifier: MIT

use std::cell::Cell;

use crate::{
    GraphHandle, Status,
    entities::{entity_error, receive_output, send_properties},
    graph_access::{self, AccessCallback},
    property::{ByteView, PropertyView, utf8},
    selection::{AdjacencyReceiver, IdsReceiver, receive_edges, receive_ids, send_edge},
};
use ermya_graph::{
    Direction, Edge, EdgeId, GraphAccess, NeighborQuery, NodeId, Path, Subgraph, SubgraphQuery,
    TraversalBuilder,
};

#[repr(C)]
pub struct QueryOptions {
    label: ByteView,
    depth: usize,
    direction: u8,
    has_label: u8,
    has_depth: u8,
    dfs: u8,
}

impl QueryOptions {
    fn direction(&self) -> Result<Direction, Status> {
        match self.direction {
            0 => Ok(Direction::Both),
            1 => Ok(Direction::Outgoing),
            2 => Ok(Direction::Incoming),
            _ => Err(Status::InvalidArgument),
        }
    }

    /// The caller must keep the optional label readable for the borrow.
    unsafe fn label(&self) -> Result<Option<&str>, Status> {
        match self.has_label {
            0 => Ok(None),
            // SAFETY: The export guarantees the input lifetime.
            1 => Ok(Some(utf8(unsafe { self.label.bytes()? })?)),
            _ => Err(Status::InvalidArgument),
        }
    }

    fn depth(&self) -> Result<Option<usize>, Status> {
        match self.has_depth {
            0 => Ok(None),
            1 => Ok(Some(self.depth)),
            _ => Err(Status::InvalidArgument),
        }
    }
}

type PathReceiver = extern "C" fn(*const u64, usize, *const u64, usize) -> u32;
type WeightedPathReceiver = extern "C" fn(f64, *const u64, usize, *const u64, usize) -> u32;
type EdgeWeightReceiver =
    extern "C" fn(u64, u64, u64, ByteView, *const PropertyView, usize, *mut f64) -> u32;
type QueryNodeReceiver = extern "C" fn(u64, ByteView, *const PropertyView, usize) -> u32;

/// # Safety
/// Keep the graph, label and callbacks valid until the export returns. The
/// callbacks may borrow node or edge data only for the duration of each call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_extract_subgraph(
    graph: *const GraphHandle,
    start: u64,
    options: QueryOptions,
    receive_node: Option<QueryNodeReceiver>,
    receive_edge: Option<AdjacencyReceiver>,
) -> Status {
    crate::error_details::clear();
    let (Some(receive_node), Some(receive_edge)) = (receive_node, receive_edge) else {
        return Status::InvalidArgument;
    };
    // SAFETY: The caller guarantees all input lifetimes and receiver scope.
    unsafe {
        receive_output(
            graph,
            |graph| extract(graph, start, &options),
            |subgraph| send_subgraph(&subgraph, receive_node, receive_edge),
        )
    }
}

/// # Safety
/// Keep the graph and optional label valid. Results are borrowed for each callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_neighbor_edges(
    graph: *const GraphHandle,
    node: u64,
    options: QueryOptions,
    receive: Option<AdjacencyReceiver>,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees all input lifetimes and receiver scope.
    unsafe {
        receive_edges(graph, receive, |graph| {
            neighbor_query(graph, node, &options)?
                .collect()
                .map_err(entity_error)
        })
    }
}

/// # Safety
/// Keep the graph and optional label valid. Results are borrowed for the callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_neighbor_nodes(
    graph: *const GraphHandle,
    node: u64,
    options: QueryOptions,
    receive: Option<IdsReceiver>,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees all input lifetimes and receiver scope.
    unsafe {
        receive_ids(graph, receive, |graph| {
            let query = neighbor_query(graph, node, &options)?;
            Ok(query
                .node_ids()
                .map_err(entity_error)?
                .into_iter()
                .map(NodeId::as_u64)
                .collect())
        })
    }
}

/// # Safety
/// Keep the graph and optional label valid. Results are borrowed for the callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_shortest_path(
    graph: *const GraphHandle,
    from: u64,
    to: u64,
    options: QueryOptions,
    receive: Option<PathReceiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    // SAFETY: The caller guarantees all input lifetimes and receiver scope.
    unsafe {
        receive_output(
            graph,
            |graph| {
                let query = graph
                    .shortest_path(NodeId::from_raw(from), NodeId::from_raw(to))
                    .direction(options.direction()?);
                let query = match options.label()? {
                    Some(label) => query.label(label),
                    None => query,
                };
                query.find().map_err(entity_error)
            },
            |path| path.map_or(0, |path| send_unweighted_path(&path, receive)),
        )
    }
}

/// # Safety
/// Keep the graph and optional label valid. Result arrays are borrowed for the callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_weighted_shortest_path(
    graph: *const GraphHandle,
    from: u64,
    to: u64,
    options: QueryOptions,
    receive: Option<WeightedPathReceiver>,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The export and helper have the same lifetime requirements.
    unsafe { weighted_path(graph, from, to, options, None, receive) }
}

/// # Safety
/// Keep all inputs valid until the export returns. The weight callback must
/// return synchronously and avoid reentering the graph. The output slot and
/// borrowed edge fields are valid only for the duration of the weight callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_weighted_shortest_path_with_weight(
    graph: *const GraphHandle,
    from: u64,
    to: u64,
    options: QueryOptions,
    weight: Option<EdgeWeightReceiver>,
    receive: Option<WeightedPathReceiver>,
) -> Status {
    crate::error_details::clear();
    if weight.is_none() {
        return Status::InvalidArgument;
    }
    // SAFETY: The caller guarantees input lifetimes and callback scope.
    unsafe { weighted_path(graph, from, to, options, weight, receive) }
}

unsafe fn weighted_path(
    graph: *const GraphHandle,
    from: u64,
    to: u64,
    options: QueryOptions,
    weight: Option<EdgeWeightReceiver>,
    receive: Option<WeightedPathReceiver>,
) -> Status {
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    // SAFETY: The caller guarantees all input lifetimes and receiver scope.
    unsafe {
        receive_output(
            graph,
            |graph| {
                let mut query = graph
                    .weighted_shortest_path(NodeId::from_raw(from), NodeId::from_raw(to))
                    .direction(options.direction()?);
                if let Some(label) = options.label()? {
                    query = query.label(label);
                }
                let Some(weight) = weight else {
                    return query.find().map_err(entity_error);
                };
                let failure = Cell::new(None);
                let result = query
                    .weight(|edge| {
                        if failure.get().is_some() {
                            return f64::INFINITY;
                        }
                        let mut cost = f64::NAN;
                        let status = send_properties(
                            edge.label(),
                            edge.properties(),
                            |label, properties, len| {
                                weight(
                                    edge.id().as_u64(),
                                    edge.source().as_u64(),
                                    edge.target().as_u64(),
                                    label,
                                    properties,
                                    len,
                                    &mut cost,
                                )
                            },
                        );
                        if status != 0 {
                            failure.set(Some(Status::CallbackFailed));
                        } else if cost.is_nan() || cost < 0.0 {
                            failure.set(Some(Status::InvalidArgument));
                        }
                        if failure.get().is_some() {
                            f64::INFINITY
                        } else {
                            cost
                        }
                    })
                    .find();
                match failure.get() {
                    Some(status) => Err(status),
                    None => result.map_err(entity_error),
                }
            },
            |path| {
                path.map_or(0, |(cost, path)| {
                    send_path(&path, |n, nc, e, ec| receive(cost, n, nc, e, ec))
                })
            },
        )
    }
}

/// # Safety
/// Keep the graph and optional label valid. Results are borrowed for the callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_traverse_nodes(
    graph: *const GraphHandle,
    node: u64,
    options: QueryOptions,
    receive: Option<IdsReceiver>,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees all input lifetimes and receiver scope.
    unsafe {
        receive_ids(graph, receive, |graph| {
            Ok(traversal(graph, node, &options)?
                .collect()
                .map_err(entity_error)?
                .into_iter()
                .map(NodeId::as_u64)
                .collect())
        })
    }
}

/// # Safety
/// Keep the graph and optional label valid. Results are borrowed for each callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_traverse_paths(
    graph: *const GraphHandle,
    node: u64,
    options: QueryOptions,
    receive: Option<PathReceiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    // SAFETY: The caller guarantees all input lifetimes and receiver scope.
    unsafe {
        receive_output(
            graph,
            |graph| {
                traversal(graph, node, &options)?
                    .collect_paths()
                    .map_err(entity_error)
            },
            |paths| send_paths(paths, receive),
        )
    }
}

unsafe fn traversal<'a>(
    graph: &'a dyn GraphAccess,
    node: u64,
    options: &QueryOptions,
) -> Result<TraversalBuilder<'a, dyn GraphAccess + 'a>, Status> {
    let query =
        TraversalBuilder::new(graph, NodeId::from_raw(node)).direction(options.direction()?);
    // SAFETY: The caller guarantees the label buffer until it is copied.
    let query = match unsafe { options.label()? } {
        Some(label) => query.label(label),
        None => query,
    };
    let query = match options.depth()? {
        None => query,
        Some(depth) => query.max_depth(depth),
    };
    match options.dfs {
        0 => Ok(query.bfs()),
        1 => Ok(query.dfs()),
        _ => Err(Status::InvalidArgument),
    }
}

fn send_path(
    path: &Path,
    receive: impl FnOnce(*const u64, usize, *const u64, usize) -> u32,
) -> u32 {
    let nodes: Vec<_> = path.nodes().iter().copied().map(NodeId::as_u64).collect();
    let edges: Vec<_> = path.edges().iter().copied().map(EdgeId::as_u64).collect();
    receive(nodes.as_ptr(), nodes.len(), edges.as_ptr(), edges.len())
}

// Rust 1.88 Clippy suggests passing the callback directly, but extern "C"
// function pointers do not implement the Rust FnOnce trait.
#[allow(clippy::redundant_closure)]
fn send_unweighted_path(path: &Path, receive: PathReceiver) -> u32 {
    send_path(path, |nodes, node_count, edges, edge_count| {
        receive(nodes, node_count, edges, edge_count)
    })
}

unsafe fn neighbor_query<'a>(
    graph: &'a dyn GraphAccess,
    node: u64,
    options: &'a QueryOptions,
) -> Result<NeighborQuery<'a, dyn GraphAccess + 'a>, Status> {
    let query = NeighborQuery::new(graph, NodeId::from_raw(node)).direction(options.direction()?);
    // SAFETY: The caller guarantees readable options and nested label bytes.
    Ok(match unsafe { options.label()? } {
        Some(label) => query.label(label),
        None => query,
    })
}

unsafe fn extract(
    graph: &dyn GraphAccess,
    start: u64,
    options: &QueryOptions,
) -> Result<Subgraph, Status> {
    let mut query =
        SubgraphQuery::new(graph, NodeId::from_raw(start)).direction(options.direction()?);
    // SAFETY: The caller guarantees readable label bytes.
    if let Some(label) = unsafe { options.label()? } {
        query = query.label(label);
    }
    if let Some(depth) = options.depth()? {
        query = query.max_depth(depth);
    }
    query.extract().map_err(entity_error)
}

fn send_subgraph(subgraph: &Subgraph, node: QueryNodeReceiver, edge: AdjacencyReceiver) -> u32 {
    for entity in subgraph.nodes() {
        let status = send_properties(
            entity.label(),
            entity.properties(),
            |label, properties, len| node(entity.id().as_u64(), label, properties, len),
        );
        if status != 0 {
            return status;
        }
    }
    send_edge_list(subgraph.edges(), edge)
}

fn send_edge_list(edges: &[Edge], receive: AdjacencyReceiver) -> u32 {
    for edge in edges {
        let status = send_edge(edge, receive);
        if status != 0 {
            return status;
        }
    }
    0
}

fn send_paths(paths: Vec<Path>, receive: PathReceiver) -> u32 {
    for path in paths {
        let status = send_unweighted_path(&path, receive);
        if status != 0 {
            return status;
        }
    }
    0
}

/// # Safety
/// Keep the options and all callbacks valid and synchronous through this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_access_query_ids(
    access: Option<AccessCallback>,
    node: u64,
    options: QueryOptions,
    traverse: u8,
    receive: Option<IdsReceiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    // SAFETY: The export keeps the nested options and both callbacks valid.
    graph_access::receive(
        access,
        |graph| unsafe {
            let nodes = match traverse {
                0 => neighbor_query(graph, node, &options)?.node_ids(),
                1 => traversal(graph, node, &options)?.collect(),
                _ => return Err(Status::InvalidArgument),
            };
            nodes.map_err(entity_error)
        },
        |nodes| {
            let values: Vec<_> = nodes.into_iter().map(NodeId::as_u64).collect();
            receive(values.as_ptr(), values.len())
        },
    )
}

/// # Safety
/// Keep the options and all callbacks valid and synchronous through this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_access_neighbor_edges(
    access: Option<AccessCallback>,
    node: u64,
    options: QueryOptions,
    receive: Option<AdjacencyReceiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    // SAFETY: The export keeps the nested options and callbacks valid.
    graph_access::receive(
        access,
        |graph| unsafe {
            neighbor_query(graph, node, &options)?
                .collect()
                .map_err(entity_error)
        },
        |edges| send_edge_list(&edges, receive),
    )
}

/// # Safety
/// Keep the options and all callbacks valid and synchronous through this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_access_traverse_paths(
    access: Option<AccessCallback>,
    node: u64,
    options: QueryOptions,
    receive: Option<PathReceiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    // SAFETY: The export keeps the nested options and callbacks valid.
    graph_access::receive(
        access,
        |graph| unsafe {
            traversal(graph, node, &options)?
                .collect_paths()
                .map_err(entity_error)
        },
        |paths| send_paths(paths, receive),
    )
}

/// # Safety
/// Keep the options and all callbacks valid and synchronous through this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_access_extract_subgraph(
    access: Option<AccessCallback>,
    node: u64,
    options: QueryOptions,
    receive_node: Option<QueryNodeReceiver>,
    receive_edge: Option<AdjacencyReceiver>,
) -> Status {
    crate::error_details::clear();
    let (Some(receive_node), Some(receive_edge)) = (receive_node, receive_edge) else {
        return Status::InvalidArgument;
    };
    // SAFETY: The export keeps the nested options and callbacks valid.
    graph_access::receive(
        access,
        |graph| unsafe { extract(graph, node, &options) },
        |subgraph| send_subgraph(&subgraph, receive_node, receive_edge),
    )
}

// SPDX-License-Identifier: MIT

use crate::{GraphHandle, Status, entities::entity_error, with_graph, with_read_graph};

type Endpoints = extern "C" fn(u64, u64) -> u32;

/// # Safety
/// Keep the graph and receiver live. Result counters are borrowed only
/// until the receiver returns. Mode 2 resets the counters without output.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_pool_counters(
    graph: *const GraphHandle,
    mode: u8,
    receive: Option<crate::selection::IdsReceiver>,
) -> Status {
    crate::error_details::clear();
    #[cfg(feature = "pool-instrumentation")]
    {
        let Some(receive) = receive else {
            return Status::InvalidArgument;
        };
        // SAFETY: The export guarantees a live handle and callback scope.
        unsafe {
            crate::entities::receive_output(
                graph,
                |graph| match mode {
                    0 => {
                        let (hits, misses, evictions) = graph.pool_instrumentation();
                        Ok(vec![hits, misses, evictions])
                    }
                    1 => {
                        let (nodes, edges, adjacency, strings) = graph.data_file_page_counts();
                        Ok([nodes, edges, adjacency, strings]
                            .into_iter()
                            .map(u64::from)
                            .collect())
                    }
                    2 => {
                        graph.reset_pool_instrumentation();
                        Ok(Vec::new())
                    }
                    _ => Err(Status::InvalidArgument),
                },
                |values| {
                    if mode == 2 {
                        0
                    } else {
                        receive(values.as_ptr(), values.len())
                    }
                },
            )
        }
    }
    #[cfg(not(feature = "pool-instrumentation"))]
    {
        let _ = (graph, mode, receive);
        Status::FeatureUnavailable
    }
}

/// # Safety
/// Keep the graph and receiver live. The receiver must return synchronously.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_read_edge_endpoints(
    graph: *const GraphHandle,
    edge: u64,
    receive: Option<Endpoints>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    // SAFETY: The export guarantees a live handle and callback scope.
    unsafe {
        crate::entities::receive_output(
            graph,
            |graph| graph.read_edge_endpoints(edge).map_err(entity_error),
            |(source, target)| receive(source, target),
        )
    }
}

/// # Safety
/// Keep the graph live and the output slot independent, aligned and writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_diagnostic_value(
    graph: *const GraphHandle,
    mode: u8,
    edge: u64,
    output: *mut u64,
) -> Status {
    crate::error_details::clear();
    if output.is_null() || !output.is_aligned() {
        return Status::InvalidArgument;
    }
    // SAFETY: The caller guarantees a live handle and independent output slot.
    unsafe {
        with_read_graph(graph, |graph| {
            let value = match mode {
                0 => graph.pending_version_chains() as u64,
                1 => u64::from(graph.overflow_page_count()),
                2 => u64::from(graph.reusable_overflow_page_count()),
                3 => match graph.read_edge_label_hash(edge) {
                    Ok(value) => u64::from(value),
                    Err(error) => return entity_error(error),
                },
                _ => return Status::InvalidArgument,
            };
            output.write(value);
            Status::Ok
        })
    }
}

/// # Safety
/// Keep the graph handle live throughout this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_rebuild_indexes(graph: *const GraphHandle) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees a live handle.
    unsafe {
        with_graph(graph, |graph| {
            graph
                .rebuild_indexes()
                .map_or_else(entity_error, |()| Status::Ok)
        })
    }
}

/// # Safety
/// Keep the graph handle live throughout this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_verify_all_pages(graph: *const GraphHandle) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees a live handle.
    unsafe {
        with_read_graph(graph, |graph| {
            graph
                .verify_all_pages()
                .map_or_else(entity_error, |()| Status::Ok)
        })
    }
}

/// # Safety
/// Keep the graph handle live throughout this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_set_batch_limits(
    graph: *const GraphHandle,
    operations: u64,
    bytes: u64,
    flags: u8,
) -> Status {
    crate::error_details::clear();
    if flags & !3 != 0 {
        return Status::InvalidArgument;
    }
    // SAFETY: The caller guarantees a live handle.
    unsafe {
        with_graph(graph, |graph| {
            graph.set_batch_limits(
                (flags & 1 != 0).then_some(operations),
                (flags & 2 != 0).then_some(bytes),
            );
            Status::Ok
        })
    }
}

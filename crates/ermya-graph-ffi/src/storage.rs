// SPDX-License-Identifier: MIT

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;

use ermya_graph::{Graph, GraphConfig};

use crate::{
    GraphHandle, Status,
    property::{read_slice, utf8},
    with_graph,
};

#[repr(C)]
pub struct GraphConfigView {
    memory_limit_bytes: usize,
    adj_cache_capacity: usize,
    wal_checkpoint_threshold_bytes: u64,
    create_if_missing: u8,
    wal_enabled: u8,
    has_wal_checkpoint_threshold: u8,
}

impl GraphConfigView {
    pub(crate) fn decode(&self) -> Result<GraphConfig, Status> {
        if self.create_if_missing > 1
            || self.wal_enabled > 1
            || self.has_wal_checkpoint_threshold > 1
        {
            return Err(Status::InvalidArgument);
        }
        Ok(GraphConfig {
            memory_limit_bytes: self.memory_limit_bytes,
            create_if_missing: self.create_if_missing == 1,
            adj_cache_capacity: self.adj_cache_capacity,
            wal_enabled: self.wal_enabled == 1,
            wal_checkpoint_threshold_bytes: (self.has_wal_checkpoint_threshold == 1)
                .then_some(self.wal_checkpoint_threshold_bytes),
        })
    }
}

/// # Safety
/// The path and config must be readable, and the graph slot must be writable,
/// aligned and independent from the inputs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_open(
    path: *const u8,
    path_len: usize,
    config: *const GraphConfigView,
    graph: *mut *mut GraphHandle,
) -> Status {
    crate::error_details::clear();
    if config.is_null() || !config.is_aligned() || graph.is_null() || !graph.is_aligned() {
        return Status::InvalidArgument;
    }
    // SAFETY: The caller provides a writable pointer slot.
    unsafe { graph.write(ptr::null_mut()) };
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: The caller keeps all buffers valid for this call.
        let path = match unsafe { read_slice(path, path_len) }.and_then(utf8) {
            Ok(path) => path,
            Err(status) => return status,
        };
        let config = match unsafe { &*config }.decode() {
            Ok(config) => config,
            Err(status) => return status,
        };
        match Graph::open(path, &config) {
            Ok(opened) => {
                let handle = Box::into_raw(Box::new(GraphHandle::owned(opened)));
                // SAFETY: The caller receives ownership of a live graph handle.
                unsafe { graph.write(handle) };
                Status::Ok
            }
            Err(error) => crate::entities::entity_error(error),
        }
    }))
    .unwrap_or(Status::EnginePanicked)
}

/// # Safety
/// A non-null handle must remain live throughout this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_flush(handle: *const GraphHandle) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller keeps the handle live.
    unsafe {
        with_graph(handle, |graph| match graph.flush() {
            Ok(()) => Status::Ok,
            Err(error) => crate::entities::entity_error(error),
        })
    }
}

/// # Safety
/// A non-null handle must remain live throughout this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_begin_batch(handle: *const GraphHandle) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller keeps the handle live.
    unsafe {
        with_graph(handle, |graph| {
            graph.begin_batch();
            Status::Ok
        })
    }
}

/// # Safety
/// A non-null handle must remain live throughout this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_end_batch(handle: *const GraphHandle) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller keeps the handle live.
    unsafe {
        with_graph(handle, |graph| match graph.end_batch() {
            Ok(()) => Status::Ok,
            Err(error) => crate::entities::entity_error(error),
        })
    }
}

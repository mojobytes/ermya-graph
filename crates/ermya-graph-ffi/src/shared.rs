// SPDX-License-Identifier: MIT

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;

use ermya_graph::SharedGraph;

use crate::{GraphHandle, Status};

pub(crate) type SharedReceiver = extern "C" fn(*const GraphHandle) -> u32;

/// # Safety
/// Keep the owned graph handle live and provide a separate writable output slot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_share(
    graph: *const GraphHandle,
    output: *mut *mut SharedGraph,
) -> Status {
    crate::error_details::clear();
    if graph.is_null() || output.is_null() || !output.is_aligned() {
        return Status::InvalidArgument;
    }
    // SAFETY: The caller supplies an independent writable output slot.
    unsafe { output.write(ptr::null_mut()) };
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: The source handle stays live during transfer.
        let GraphHandle::Owned(graph) = (unsafe { &*graph }) else {
            return Status::InvalidArgument;
        };
        let Ok(mut graph) = graph.lock() else {
            return Status::EnginePanicked;
        };
        let Some(graph) = graph.take() else {
            return Status::GraphMoved;
        };
        let shared = Box::into_raw(Box::new(SharedGraph::new(*graph)));
        // SAFETY: Transfer ownership of the new shared handle to the caller.
        unsafe { output.write(shared) };
        Status::Ok
    }))
    .unwrap_or(Status::EnginePanicked)
}

/// # Safety
/// Release an owned shared handle at most once and after all pending calls.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_shared_graph_free(graph: *mut SharedGraph) {
    if !graph.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            // SAFETY: Ownership is returned exactly once.
            drop(unsafe { Box::from_raw(graph) });
        }));
    }
}

/// # Safety
/// The callback must stay on the calling thread, return synchronously and
/// refrain from retaining the borrowed graph handle or reacquiring this guard.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_shared_graph_read(
    shared: *const SharedGraph,
    receive: Option<SharedReceiver>,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees the scope and lifetime of the callback.
    unsafe {
        with_shared(shared, receive, |shared, receive| {
            let guard = shared.read();
            let borrowed = GraphHandle::Read(&*guard);
            receive(&borrowed)
        })
    }
}

/// # Safety
/// The callback must stay on the calling thread, return synchronously and
/// refrain from retaining the borrowed graph handle or reacquiring this guard.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_shared_graph_write(
    shared: *const SharedGraph,
    receive: Option<SharedReceiver>,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees the scope and lifetime of the callback.
    unsafe {
        with_shared(shared, receive, |shared, receive| {
            let mut guard = shared.write();
            let borrowed = GraphHandle::Write(&mut *guard);
            receive(&borrowed)
        })
    }
}

unsafe fn with_shared(
    shared: *const SharedGraph,
    receive: Option<SharedReceiver>,
    run: impl FnOnce(&SharedGraph, SharedReceiver) -> u32,
) -> Status {
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    if shared.is_null() {
        return Status::InvalidArgument;
    }
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: The shared handle stays live through the synchronous callback.
        if run(unsafe { &*shared }, receive) == 0 {
            Status::Ok
        } else {
            Status::CallbackFailed
        }
    }))
    .unwrap_or(Status::EnginePanicked)
}

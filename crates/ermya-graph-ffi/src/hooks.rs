// SPDX-License-Identifier: MIT

use std::{
    io,
    panic::{AssertUnwindSafe, catch_unwind},
    ptr,
    time::Duration,
};

use ermya_graph::{Error, FsyncCause, Graph, QuotaHook, WalObserver};

use crate::{
    GraphHandle, Status,
    entities::entity_error,
    property::{ByteView, utf8},
    storage::GraphConfigView,
    with_graph,
};

type Release = extern "C" fn(usize);
type Quota = extern "C" fn(usize, *mut u64, *mut u64) -> u32;
type Observe = extern "C" fn(usize, u8, u64, u64);

#[derive(Debug)]
pub(crate) struct QuotaCallbackFailed;

impl std::fmt::Display for QuotaCallbackFailed {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("managed quota callback failed")
    }
}

impl std::error::Error for QuotaCallbackFailed {}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Callbacks {
    release: Option<Release>,
    quota: Option<Quota>,
    observe: Option<Observe>,
}

struct Root {
    context: usize,
    release: Release,
}

impl Drop for Root {
    fn drop(&mut self) {
        (self.release)(self.context);
    }
}

fn quota_hook(path: String, root: Root, check: Quota) -> QuotaHook {
    Box::new(move || {
        let root = &root;
        let mut limit = 0;
        let mut current = 0;
        match check(root.context, &mut limit, &mut current) {
            0 => Ok(()),
            1 => Err(Error::QuotaExceeded {
                path: path.clone(),
                limit_bytes: limit,
                current_bytes: current,
            }),
            _ => Err(Error::Io(io::Error::other(QuotaCallbackFailed))),
        }
    })
}

fn observer(root: Root, observe: Observe) -> WalObserver {
    Box::new(move |cause: FsyncCause, duration: Duration| {
        let root = &root;
        let (kind, count) = match cause {
            FsyncCause::Individual => (0, 0),
            FsyncCause::BatchClose { op_count } => (1, op_count),
        };
        let ticks = u64::try_from(duration.as_nanos() / 100)
            .unwrap_or(u64::MAX)
            .min(i64::MAX as u64);
        observe(root.context, kind, count, ticks);
    })
}

/// # Safety
/// Keep the path and configuration readable and the independent output slots
/// writable. Once accepted, the callback context is valid until release.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_open_with_hooks(
    path: ByteView,
    config: *const GraphConfigView,
    callbacks: Callbacks,
    context: usize,
    accepted: *mut u8,
    output: *mut *mut GraphHandle,
) -> Status {
    crate::error_details::clear();
    if config.is_null()
        || !config.is_aligned()
        || output.is_null()
        || !output.is_aligned()
        || accepted.is_null()
    {
        return Status::InvalidArgument;
    }
    // SAFETY: The export guarantees independent writable output slots.
    unsafe {
        accepted.write(0);
        output.write(ptr::null_mut());
    }
    let Some(release) = callbacks.release else {
        return Status::InvalidArgument;
    };
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: The export guarantees a readable path and configuration.
        let path = match unsafe { path.bytes() }.and_then(utf8) {
            Ok(path) => path,
            Err(status) => return status,
        };
        let config = match unsafe { &*config }.decode() {
            Ok(config) => config,
            Err(status) => return status,
        };
        if callbacks.quota.is_none() && callbacks.observe.is_none() {
            return Status::InvalidArgument;
        }
        let root = Root { context, release };
        // SAFETY: A native root now owns the accepted context.
        unsafe { accepted.write(1) };
        let graph = match (callbacks.quota, callbacks.observe) {
            (Some(quota), None) => {
                Graph::open_with_hook(path, &config, quota_hook(path.to_owned(), root, quota))
            }
            (None, Some(observe)) => {
                Graph::open_with_wal_observer(path, &config, observer(root, observe))
            }
            _ => return Status::InvalidArgument,
        };
        match graph {
            Ok(graph) => {
                let handle = Box::into_raw(Box::new(GraphHandle::owned(graph)));
                // SAFETY: Ownership transfers into the caller's independent output slot.
                unsafe { output.write(handle) };
                Status::Ok
            }
            Err(error) => entity_error(error),
        }
    }))
    .unwrap_or(Status::EnginePanicked)
}

/// # Safety
/// Keep the graph live and the acceptance flag writable. Once accepted, the
/// callback context must stay valid until release.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_set_wal_observer(
    graph: *const GraphHandle,
    callbacks: Callbacks,
    context: usize,
    accepted: *mut u8,
) -> Status {
    crate::error_details::clear();
    if accepted.is_null() {
        return Status::InvalidArgument;
    }
    // SAFETY: The caller guarantees a writable acceptance flag.
    unsafe { accepted.write(0) };
    let (Some(release), Some(observe)) = (callbacks.release, callbacks.observe) else {
        return Status::InvalidArgument;
    };
    // SAFETY: The export guarantees a live handle.
    unsafe {
        with_graph(graph, |graph| {
            let root = Root { context, release };
            accepted.write(1);
            graph.set_wal_observer_for_binding(observer(root, observe));
            Status::Ok
        })
    }
}

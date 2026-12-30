// SPDX-License-Identifier: MIT

//! C ABI for the embedded engine. All ownership transfer happens here.

#![allow(unsafe_code, reason = "This crate implements the C ABI boundary.")]

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;
use std::sync::Mutex;

use ermya_graph::Graph;

mod backup;
mod diagnostics;
mod entities;
mod error_details;
mod gql;
mod gql_ast;
mod gql_values;
mod graph_access;
mod hooks;
mod patterns;
mod private_storage;
mod procedures;
mod property;
mod property_index;
mod queries;
mod schema;
mod schema_codec;
mod schema_editor;
mod secondary_index;
mod selection;
mod shared;
mod storage;
mod transactions;
mod wal;

const ABI_VERSION: u32 = 3;

#[repr(u32)]
#[derive(Clone, Copy)]
pub enum Status {
    Ok = 0,
    InvalidArgument = 1,
    EnginePanicked = 2,
    InvalidUtf8 = 3,
    NodeNotFound = 4,
    EngineError = 5,
    CallbackFailed = 6,
    StoreNotFound = 7,
    EdgeNotFound = 8,
    GraphMoved = 9,
    MvccNotEnabled = 10,
    TransactionNotActive = 11,
    WriteConflict = 12,
    ConstraintViolation = 13,
    TransactionMemoryCapExceeded = 14,
    PrivateStorageError = 15,
    InvalidPattern = 16,
    PatternVariableNotFound = 17,
    GqlSyntaxError = 18,
    GqlCompileError = 19,
    GqlMutationError = 20,
    GqlUnsupported = 21,
    GqlParameterError = 22,
    BackupError = 23,
    RestoreSourceInvalid = 24,
    RestoreCopyFailed = 25,
    RestoreValidationFailed = 26,
    RestoreRollbackFailed = 27,
    SecondaryIndexError = 28,
    WalError = 29,
    QuotaExceeded = 30,
    BatchLimitExceeded = 31,
    FeatureUnavailable = 32,
}

pub enum GraphHandle {
    Owned(Mutex<Option<Box<Graph>>>),
    Read(*const Graph),
    Write(*mut Graph),
}

impl GraphHandle {
    fn owned(graph: Graph) -> Self {
        Self::Owned(Mutex::new(Some(Box::new(graph))))
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ermya_graph_abi_version() -> u32 {
    ABI_VERSION
}

#[unsafe(no_mangle)]
pub extern "C" fn ermya_graph_new() -> *mut GraphHandle {
    crate::error_details::clear();
    catch_unwind(|| Box::into_raw(Box::new(GraphHandle::owned(Graph::new()))))
        .unwrap_or(ptr::null_mut())
}

/// # Safety
/// A non-null handle must be an owned handle from create or open. No call may be in
/// progress on the handle, and the handle must be released at most once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_free(handle: *mut GraphHandle) {
    if !handle.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            // SAFETY: The caller transfers the live allocation back exactly once.
            drop(unsafe { Box::from_raw(handle) });
        }));
    }
}

/// # Safety
/// Non-null arguments must be a live graph handle and a writable, aligned
/// output slot respectively. Both must stay valid for the duration of the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_node_count(
    handle: *const GraphHandle,
    count: *mut usize,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The export and helper have the same pointer requirements.
    unsafe { graph_count(handle, count, Graph::node_count) }
}

/// # Safety
/// Non-null arguments must be a live graph handle and a writable, aligned
/// output slot respectively. Both must stay valid for the duration of the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_edge_count(
    handle: *const GraphHandle,
    count: *mut usize,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The export and helper have the same pointer requirements.
    unsafe { graph_count(handle, count, Graph::edge_count) }
}

unsafe fn graph_count(
    handle: *const GraphHandle,
    count: *mut usize,
    read: fn(&Graph) -> usize,
) -> Status {
    if count.is_null() || !count.is_aligned() {
        return Status::InvalidArgument;
    }
    // SAFETY: The caller keeps the handle live and the output slot writable.
    unsafe {
        with_read_graph(handle, |graph| {
            count.write(read(graph));
            Status::Ok
        })
    }
}

unsafe fn with_graph(
    handle: *const GraphHandle,
    action: impl FnOnce(&mut Graph) -> Status,
) -> Status {
    if handle.is_null() {
        return Status::InvalidArgument;
    }
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: The caller guarantees a live handle. Borrowed write
        // handles are exclusive and may only be accessed on the callback thread.
        match unsafe { &*handle } {
            GraphHandle::Owned(graph) => {
                let Ok(mut graph) = graph.lock() else {
                    return Status::EnginePanicked;
                };
                match graph.as_deref_mut() {
                    Some(graph) => action(graph),
                    None => Status::GraphMoved,
                }
            }
            GraphHandle::Write(graph) => action(unsafe { &mut **graph }),
            GraphHandle::Read(_) => Status::InvalidArgument,
        }
    }))
    .unwrap_or(Status::EnginePanicked)
}

unsafe fn with_read_graph(
    handle: *const GraphHandle,
    action: impl FnOnce(&Graph) -> Status,
) -> Status {
    if handle.is_null() {
        return Status::InvalidArgument;
    }
    // SAFETY: The caller guarantees a live handle and the scoped read guard
    // remains held for the lifetime of a read callback.
    unsafe {
        if let GraphHandle::Read(graph) = &*handle {
            catch_unwind(AssertUnwindSafe(|| action(&**graph))).unwrap_or(Status::EnginePanicked)
        } else {
            with_graph(handle, |graph| action(graph))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::{ermya_graph_add_node, ermya_graph_node_label};

    #[test]
    fn invalid_arguments_leave_outputs_untouched() {
        let invalid = [0xff];
        let mut id = u64::MAX;
        let mut count = usize::MAX;
        let handle = ermya_graph_new();
        assert!(!handle.is_null());

        // SAFETY: The handle and output slots are live. Null inputs are tested
        // where the exports explicitly accept them for validation.
        unsafe {
            assert!(matches!(
                ermya_graph_add_node(handle, invalid.as_ptr(), invalid.len(), &mut id),
                Status::InvalidUtf8
            ));
            assert!(matches!(
                ermya_graph_node_count(ptr::null(), &mut count),
                Status::InvalidArgument
            ));
            assert_eq!(id, u64::MAX);
            assert_eq!(count, usize::MAX);
            assert!(matches!(
                ermya_graph_node_count(handle, &mut count),
                Status::Ok
            ));
            ermya_graph_free(handle);
        }
        assert_eq!(count, 0);
    }

    #[test]
    fn failed_receiver_does_not_change_the_graph() {
        extern "C" fn reject(_data: *const u8, _len: usize) -> u32 {
            1
        }
        let label = b"Plant";
        let mut id = 0;
        let mut count = 0;
        let handle = ermya_graph_new();
        assert!(!handle.is_null());

        // SAFETY: The handle and buffers are live and the receiver does not
        // retain or access the data pointer.
        unsafe {
            assert!(matches!(
                ermya_graph_add_node(handle, label.as_ptr(), label.len(), &mut id),
                Status::Ok
            ));
            assert!(matches!(
                ermya_graph_node_label(handle, id, Some(reject)),
                Status::CallbackFailed
            ));
            assert!(matches!(
                ermya_graph_node_count(handle, &mut count),
                Status::Ok
            ));
            ermya_graph_free(handle);
        }
        assert_eq!(count, 1);
    }

    #[test]
    fn a_panic_is_contained_and_poisoned_graphs_are_rejected() {
        let handle = ermya_graph_new();
        assert!(!handle.is_null());
        let mut count = usize::MAX;

        // SAFETY: The handle is live and count points to a separate stack slot.
        unsafe {
            assert!(matches!(
                with_graph(handle, |_| panic!("injected FFI failure")),
                Status::EnginePanicked
            ));
            assert!(matches!(
                ermya_graph_node_count(handle, &mut count),
                Status::EnginePanicked
            ));
            ermya_graph_free(handle);
        }
        assert_eq!(count, usize::MAX);
    }
}

// SPDX-License-Identifier: MIT

use std::ptr;

use ermya_graph::{Graph, PrivateNamespace};

use crate::{
    GraphHandle, Status,
    entities::{entity_error, receive_output},
    property::{read_slice, utf8},
    with_graph,
};

type PrivateReceiver = extern "C" fn(*const u8, usize) -> u32;

/// # Safety
/// Keep the graph and name valid. A separate writable slot receives ownership.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_register_private_namespace(
    graph: *const GraphHandle,
    name: *const u8,
    len: usize,
    output: *mut *mut PrivateNamespace,
) -> Status {
    crate::error_details::clear();
    if output.is_null() || !output.is_aligned() {
        return Status::InvalidArgument;
    }
    // SAFETY: The caller guarantees readable input and a writable output slot.
    unsafe {
        output.write(ptr::null_mut());
        with_graph(graph, |graph| {
            let name = match read_slice(name, len).and_then(utf8) {
                Ok(name) => name,
                Err(status) => return status,
            };
            match graph.register_private_namespace(name) {
                Ok(owner) => {
                    output.write(Box::into_raw(Box::new(owner)));
                    Status::Ok
                }
                Err(error) => entity_error(error),
            }
        })
    }
}

/// # Safety
/// Return the namespace allocation exactly once after all its pending calls.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_private_namespace_free(owner: *mut PrivateNamespace) {
    crate::error_details::clear();
    if !owner.is_null() {
        // SAFETY: The caller returns ownership; this type holds a String and Arc<()>.
        drop(unsafe { Box::from_raw(owner) });
    }
}

/// # Safety
/// Keep all inputs alive. The receiver may read the buffer only while called.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_private_get(
    graph: *const GraphHandle,
    owner: *const PrivateNamespace,
    key: *const u8,
    len: usize,
    receive: Option<PrivateReceiver>,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees the input lifetimes and receiver scope.
    unsafe { private_read(graph, owner, key, len, receive, Graph::private_get) }
}

/// # Safety
/// Keep all inputs alive. The receiver may read the buffer only while called.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_private_get_in_transaction(
    graph: *const GraphHandle,
    txn: u64,
    owner: *const PrivateNamespace,
    key: *const u8,
    len: usize,
    receive: Option<PrivateReceiver>,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees the input lifetimes and receiver scope.
    unsafe {
        private_read(graph, owner, key, len, receive, |graph, owner, key| {
            graph.private_get_in_txn(txn, owner, key)
        })
    }
}

/// # Safety
/// Keep the graph, namespace and byte ranges valid throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_private_put_in_transaction(
    graph: *const GraphHandle,
    txn: u64,
    owner: *const PrivateNamespace,
    key: *const u8,
    key_len: usize,
    value: *const u8,
    value_len: usize,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees readable inputs.
    unsafe {
        private_write(graph, owner, key, key_len, |graph, owner, key| {
            let value = read_slice(value, value_len)?;
            graph
                .private_put_in_txn(txn, owner, key, value)
                .map_err(entity_error)
        })
    }
}

/// # Safety
/// Keep the graph, namespace and key valid throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_private_delete_in_transaction(
    graph: *const GraphHandle,
    txn: u64,
    owner: *const PrivateNamespace,
    key: *const u8,
    len: usize,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees readable inputs.
    unsafe {
        private_write(graph, owner, key, len, |graph, owner, key| {
            graph
                .private_delete_in_txn(txn, owner, key)
                .map_err(entity_error)
        })
    }
}

unsafe fn private_read(
    graph: *const GraphHandle,
    owner: *const PrivateNamespace,
    key: *const u8,
    len: usize,
    receive: Option<PrivateReceiver>,
    read: impl FnOnce(&Graph, &PrivateNamespace, &[u8]) -> ermya_graph::Result<Option<Vec<u8>>>,
) -> Status {
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    if owner.is_null() {
        return Status::InvalidArgument;
    }
    // SAFETY: The graph and capability are live and key is readable.
    unsafe {
        receive_output(
            graph,
            |graph| read(graph, &*owner, read_slice(key, len)?).map_err(entity_error),
            |value| value.map_or(0, |value| receive(value.as_ptr(), value.len())),
        )
    }
}

unsafe fn private_write(
    graph: *const GraphHandle,
    owner: *const PrivateNamespace,
    key: *const u8,
    len: usize,
    write: impl FnOnce(&mut Graph, &PrivateNamespace, &[u8]) -> Result<(), Status>,
) -> Status {
    if owner.is_null() {
        return Status::InvalidArgument;
    }
    // SAFETY: The graph and capability are live and key is readable.
    unsafe {
        with_graph(graph, |graph| {
            match read_slice(key, len).and_then(|key| write(graph, &*owner, key)) {
                Ok(()) => Status::Ok,
                Err(status) => status,
            }
        })
    }
}

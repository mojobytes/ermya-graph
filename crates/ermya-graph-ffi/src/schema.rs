// SPDX-License-Identifier: MIT

use crate::{
    GraphHandle, Status,
    entities::entity_error,
    property::{ByteView, read_slice, utf8},
    with_graph,
};

/// # Safety
/// Keep the graph and label buffer valid throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_declare_unique_edge_type(
    handle: *const GraphHandle,
    label: *const u8,
    len: usize,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees the input lifetimes.
    unsafe {
        with_graph(handle, |graph| {
            let label = match read_slice(label, len).and_then(utf8) {
                Ok(label) => label,
                Err(status) => return status,
            };
            match graph.declare_unique_edge_type(label) {
                Ok(()) => Status::Ok,
                Err(error) => entity_error(error),
            }
        })
    }
}

/// # Safety
/// Keep the graph, label and property-name buffers valid throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_declare_composite_node_key(
    handle: *const GraphHandle,
    label: *const u8,
    len: usize,
    names: *const ByteView,
    count: usize,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees the input lifetimes.
    unsafe {
        with_graph(handle, |graph| {
            let label = match read_slice(label, len).and_then(utf8) {
                Ok(label) => label,
                Err(status) => return status,
            };
            let names = match read_slice(names, count).and_then(|names| {
                names
                    .iter()
                    .map(|name| utf8(name.bytes()?))
                    .collect::<Result<Vec<_>, _>>()
            }) {
                Ok(names) => names,
                Err(status) => return status,
            };
            match graph.declare_composite_node_key(label, &names) {
                Ok(()) => Status::Ok,
                Err(error) => entity_error(error),
            }
        })
    }
}

/// # Safety
/// Keep the graph handle live throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_persist_schema(handle: *const GraphHandle) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees the graph lifetime.
    unsafe {
        with_graph(handle, |graph| match graph.persist_schema() {
            Ok(()) => Status::Ok,
            Err(error) => entity_error(error),
        })
    }
}

/// # Safety
/// Keep the graph and both text buffers readable throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_change_schema_entry(
    handle: *const GraphHandle,
    kind: u32,
    add: u8,
    label: *const u8,
    label_len: usize,
    property: *const u8,
    property_len: usize,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees readable input buffers and a live handle.
    unsafe {
        with_graph(handle, |graph| {
            let (label, property) = match schema_entry(label, label_len, property, property_len) {
                Ok(entry) => entry,
                Err(status) => return status,
            };
            let catalog = graph.schema_catalog_mut();
            match (kind, add) {
                (0, 0) => catalog.remove_index(label, property),
                (0, 1) => catalog.add_index(label, property),
                (1, 0) => catalog.remove_unique_constraint(label, property),
                (1, 1) => catalog.add_unique_constraint(label, property),
                _ => return Status::InvalidArgument,
            }
            Status::Ok
        })
    }
}

/// # Safety
/// Keep the graph and both text buffers readable and the output independently writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_has_schema_entry(
    handle: *const GraphHandle,
    kind: u32,
    label: *const u8,
    label_len: usize,
    property: *const u8,
    property_len: usize,
    output: *mut u8,
) -> Status {
    crate::error_details::clear();
    if output.is_null() {
        return Status::InvalidArgument;
    }
    // SAFETY: The caller guarantees readable inputs and a writable output slot.
    unsafe {
        crate::with_read_graph(handle, |graph| {
            let (label, property) = match schema_entry(label, label_len, property, property_len) {
                Ok(entry) => entry,
                Err(status) => return status,
            };
            let catalog = graph.schema_catalog();
            let found = match kind {
                0 => catalog.has_index(label, property),
                1 => catalog.has_unique_constraint(label, property),
                _ => return Status::InvalidArgument,
            };
            output.write(u8::from(found));
            Status::Ok
        })
    }
}

unsafe fn schema_entry<'a>(
    label: *const u8,
    label_len: usize,
    property: *const u8,
    property_len: usize,
) -> Result<(&'a str, &'a str), Status> {
    // SAFETY: The caller guarantees readable buffers for both text borrows.
    unsafe {
        Ok((
            utf8(read_slice(label, label_len)?)?,
            utf8(read_slice(property, property_len)?)?,
        ))
    }
}

/// # Safety
/// Keep the graph and label buffer valid throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_set_label_append_only(
    handle: *const GraphHandle,
    label: *const u8,
    len: usize,
    enabled: u8,
) -> Status {
    crate::error_details::clear();
    if enabled > 1 {
        return Status::InvalidArgument;
    }
    // SAFETY: The caller guarantees the input lifetimes.
    unsafe {
        with_graph(handle, |graph| {
            let label = match read_slice(label, len).and_then(utf8) {
                Ok(label) => label,
                Err(status) => return status,
            };
            graph.set_label_append_only(label, enabled == 1);
            Status::Ok
        })
    }
}

pub(crate) type SchemaReceiver = extern "C" fn(u32, ByteView, ByteView, u64) -> u32;

/// # Safety
/// Keep the graph live. The receiver may read each buffer only while called.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_schema_catalog(
    handle: *const GraphHandle,
    receive: Option<SchemaReceiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    // SAFETY: The caller guarantees the handle and receiver lifetimes.
    unsafe {
        crate::entities::receive_output(
            handle,
            |graph| Ok(graph.schema_catalog().clone()),
            |catalog| send_catalog(&catalog, receive),
        )
    }
}

pub(crate) fn send_catalog(catalog: &ermya_graph::SchemaCatalog, receive: SchemaReceiver) -> u32 {
    let view = |text: &str| ByteView::from_bytes(text.as_bytes());
    for entry in catalog.indexes() {
        if receive(0, view(&entry.label), view(&entry.prop), 0) != 0 {
            return 1;
        }
    }
    for entry in catalog.constraints() {
        if receive(1, view(&entry.label), view(&entry.prop), 0) != 0 {
            return 1;
        }
    }
    for entry in catalog.append_only_labels() {
        if receive(2, view(&entry.label), view(""), entry.since_node_id) != 0 {
            return 1;
        }
    }
    0
}

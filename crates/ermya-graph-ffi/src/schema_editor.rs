// SPDX-License-Identifier: MIT

use std::panic::{AssertUnwindSafe, catch_unwind};

use ermya_graph::SchemaCatalog;

use crate::{
    GraphHandle, Status,
    property::{ByteView, utf8},
    schema::{SchemaReceiver, send_catalog},
    with_graph,
};

type Editor = extern "C" fn(*mut SchemaCatalog) -> u32;

/// # Safety
/// Keep the graph live. The receiver must use the borrowed catalog on the
/// calling thread, return synchronously, and avoid reentering the graph.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_edit_schema(
    graph: *const GraphHandle,
    edit: Option<Editor>,
) -> Status {
    crate::error_details::clear();
    let Some(edit) = edit else {
        return Status::InvalidArgument;
    };
    // SAFETY: The export guarantees graph lifetime and that the catalog borrow cannot escape.
    unsafe {
        with_graph(graph, |graph| {
            if edit(graph.schema_catalog_mut()) == 0 {
                Status::Ok
            } else {
                Status::CallbackFailed
            }
        })
    }
}

/// # Safety
/// The catalog must be the live view supplied by the editor callback. The
/// receiver borrows each declaration only until its callback returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_schema_editor_snapshot(
    catalog: *const SchemaCatalog,
    receive: Option<SchemaReceiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    // SAFETY: The export guarantees a non-null catalog is live in the enclosing callback.
    let Some(catalog) = (unsafe { catalog.as_ref() }) else {
        return Status::InvalidArgument;
    };
    catch_unwind(AssertUnwindSafe(|| {
        if send_catalog(catalog, receive) == 0 {
            Status::Ok
        } else {
            Status::CallbackFailed
        }
    }))
    .unwrap_or(Status::EnginePanicked)
}

/// # Safety
/// The catalog must be the live, exclusive view supplied by the editor
/// callback. Keep both input strings readable throughout this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_schema_editor_change(
    catalog: *mut SchemaCatalog,
    operation: u8,
    label: ByteView,
    property: ByteView,
    since: u64,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The caller guarantees a live, exclusive scoped catalog.
    let Some(catalog) = (unsafe { catalog.as_mut() }) else {
        return Status::InvalidArgument;
    };
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: The caller guarantees readable input bytes.
        let (label, property) = match unsafe {
            (
                label.bytes().and_then(utf8),
                property.bytes().and_then(utf8),
            )
        } {
            (Ok(label), Ok(property)) => (label, property),
            (Err(status), _) | (_, Err(status)) => return status,
        };
        match operation {
            0 => catalog.add_index(label, property),
            1 => catalog.remove_index(label, property),
            2 => catalog.add_unique_constraint(label, property),
            3 => catalog.remove_unique_constraint(label, property),
            4 => catalog.mark_label_append_only(label, since),
            5 => catalog.unmark_label_append_only(label),
            _ => return Status::InvalidArgument,
        }
        Status::Ok
    }))
    .unwrap_or(Status::EnginePanicked)
}

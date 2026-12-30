// SPDX-License-Identifier: MIT

use std::panic::{AssertUnwindSafe, catch_unwind};

use ermya_graph::{SchemaCatalog, schema::codec};

use crate::{
    Status,
    entities::entity_error,
    property::{ByteView, read_slice, utf8},
    schema::{SchemaReceiver, send_catalog},
};

#[repr(C)]
pub struct Entry {
    kind: u32,
    label: ByteView,
    property: ByteView,
    since: u64,
}

type BytesReceiver = extern "C" fn(ByteView) -> u32;
type CodecReceiver = extern "C" fn(u16, ByteView) -> u32;

/// # Safety
/// Keep the receiver live. The magic bytes may be borrowed during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_schema_codec_info(receive: Option<CodecReceiver>) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    if receive(
        codec::SCHEMA_VERSION,
        ByteView::from_bytes(&codec::SCHEMA_MAGIC),
    ) == 0
    {
        Status::Ok
    } else {
        Status::CallbackFailed
    }
}

/// # Safety
/// The entry array and nested strings must remain readable for this call.
/// The receiver may borrow the encoded bytes only until it returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_schema_serialize(
    entries: *const Entry,
    count: usize,
    receive: Option<BytesReceiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: The export guarantees readable entries and nested strings.
        let catalog = match unsafe { read_catalog(entries, count) } {
            Ok(catalog) => catalog,
            Err(status) => return status,
        };
        match codec::serialize(&catalog) {
            Ok(bytes) if receive(ByteView::from_bytes(&bytes)) == 0 => Status::Ok,
            Ok(_) => Status::CallbackFailed,
            Err(error) => entity_error(error),
        }
    }))
    .unwrap_or(Status::EnginePanicked)
}

unsafe fn read_catalog(entries: *const Entry, count: usize) -> Result<SchemaCatalog, Status> {
    let mut catalog = SchemaCatalog::new();
    // SAFETY: The caller guarantees readable, aligned entries.
    for entry in unsafe { read_slice(entries, count)? } {
        // SAFETY: The caller guarantees the nested text remains readable.
        let (label, property) =
            unsafe { (utf8(entry.label.bytes()?)?, utf8(entry.property.bytes()?)?) };
        match entry.kind {
            0 => catalog.add_index(label, property),
            1 => catalog.add_unique_constraint(label, property),
            2 => catalog.mark_label_append_only(label, entry.since),
            _ => return Err(Status::InvalidArgument),
        }
    }
    Ok(catalog)
}

/// # Safety
/// The input bytes must remain readable. The receiver may borrow each
/// decoded declaration only until its callback returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_schema_deserialize(
    bytes: ByteView,
    receive: Option<SchemaReceiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: The caller guarantees a readable buffer through the call.
        let bytes = match unsafe { bytes.bytes() } {
            Ok(bytes) => bytes,
            Err(status) => return status,
        };
        match codec::deserialize(bytes) {
            Ok(catalog) if send_catalog(&catalog, receive) == 0 => Status::Ok,
            Ok(_) => Status::CallbackFailed,
            Err(error) => entity_error(error),
        }
    }))
    .unwrap_or(Status::EnginePanicked)
}

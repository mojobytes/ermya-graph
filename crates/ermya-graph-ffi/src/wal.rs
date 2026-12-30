// SPDX-License-Identifier: MIT

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    ptr,
    sync::Mutex,
};

use ermya_graph::{WalReader, WalWriter};

use crate::{
    Status,
    property::{ByteView, read_slice, utf8},
};

mod record;
use record::RecordView;

type Writer = Mutex<WalWriter>;
type RecordReceiver = extern "C" fn(*const RecordView) -> u32;
type SummaryReceiver = extern "C" fn(usize, *const u64, usize) -> u32;

unsafe fn open<T>(
    path: ByteView,
    output: *mut *mut T,
    open: impl FnOnce(&Path) -> ermya_graph::Result<T>,
) -> Status {
    if output.is_null() || !output.is_aligned() {
        return Status::InvalidArgument;
    }
    // SAFETY: The export guarantees a writable aligned output slot.
    unsafe { output.write(ptr::null_mut()) };
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: The caller guarantees readable path bytes.
        let path = match unsafe { path.bytes() }.and_then(utf8) {
            Ok(path) => path,
            Err(status) => return status,
        };
        match open(Path::new(path)) {
            Ok(handle) => {
                // SAFETY: The independent output slot receives ownership.
                unsafe { output.write(Box::into_raw(Box::new(handle))) };
                Status::Ok
            }
            Err(error) => wal_error(error),
        }
    }))
    .unwrap_or(Status::EnginePanicked)
}

/// # Safety
/// Keep the path buffer readable and the independent output slot writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_wal_reader_open(
    path: ByteView,
    output: *mut *mut WalReader,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The export and helper have the same buffer requirements.
    unsafe { open(path, output, WalReader::open) }
}

/// # Safety
/// Keep the path buffer readable and the independent output slot writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_wal_writer_open(path: ByteView, output: *mut *mut Writer) -> Status {
    crate::error_details::clear();
    // SAFETY: The export and helper have the same buffer requirements.
    unsafe { open(path, output, |path| WalWriter::open(path).map(Mutex::new)) }
}

unsafe fn free<T>(handle: *mut T) {
    if !handle.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            // SAFETY: The caller transfers the live ownership back exactly once.
            drop(unsafe { Box::from_raw(handle) });
        }));
    }
}

/// # Safety
/// Free a live owned reader exactly once, with no pending operations.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_wal_reader_free(reader: *mut WalReader) {
    // SAFETY: The export guarantees ownership and callback scope.
    unsafe { free(reader) };
}

/// # Safety
/// Free a live owned writer exactly once, with no pending operations.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_wal_writer_free(writer: *mut Writer) {
    // SAFETY: The export guarantees ownership and callback scope.
    unsafe { free(writer) };
}

/// # Safety
/// The reader must stay live and both cursor outputs must be independent,
/// aligned, valid, and writable. The receiver borrows the record for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_wal_reader_next(
    reader: *const WalReader,
    offset: *mut usize,
    skipped: *mut usize,
    receive: Option<RecordReceiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    if offset.is_null() || !offset.is_aligned() || skipped.is_null() || !skipped.is_aligned() {
        return Status::InvalidArgument;
    }
    // SAFETY: A non-null reader is a live owned handle.
    let Some(reader) = (unsafe { reader.as_ref() }) else {
        return Status::InvalidArgument;
    };
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: The export guarantees both cursor slots are initialized and independent.
        let (mut current, mut skipped_count) = unsafe { (offset.read(), skipped.read()) };
        if let Some(record) = reader.next_for_binding(&mut current, &mut skipped_count)
            && receive(&RecordView::borrow(&record)) != 0
        {
            return Status::CallbackFailed;
        }
        // SAFETY: Commit iteration state only after the receiving callback succeeds.
        unsafe {
            offset.write(current);
            skipped.write(skipped_count);
        }
        Status::Ok
    }))
    .unwrap_or(Status::EnginePanicked)
}

/// # Safety
/// Keep the path readable until the export returns. The receivers borrow
/// records and commit IDs only until each callback returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_wal_read_all(
    path: ByteView,
    receive: Option<RecordReceiver>,
    summarize: Option<SummaryReceiver>,
) -> Status {
    crate::error_details::clear();
    let (Some(receive), Some(summarize)) = (receive, summarize) else {
        return Status::InvalidArgument;
    };
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: The export guarantees readable path bytes.
        let path = match unsafe { path.bytes() }.and_then(utf8) {
            Ok(path) => path,
            Err(status) => return status,
        };
        let result = match WalReader::read_all(Path::new(path)) {
            Ok(result) => result,
            Err(error) => return wal_error(error),
        };
        for record in &result.records {
            if receive(&RecordView::borrow(record)) != 0 {
                return Status::CallbackFailed;
            }
        }
        let committed: Vec<_> = result.committed_txn_ids.into_iter().collect();
        if summarize(
            result.skipped_corrupt_regions,
            committed.as_ptr(),
            committed.len(),
        ) != 0
        {
            return Status::CallbackFailed;
        }
        Status::Ok
    }))
    .unwrap_or(Status::EnginePanicked)
}

unsafe fn with_writer(
    writer: *const Writer,
    operation: impl FnOnce(&mut WalWriter) -> Status,
) -> Status {
    // SAFETY: Any non-null handle is live and points to a native writer.
    let Some(writer) = (unsafe { writer.as_ref() }) else {
        return Status::InvalidArgument;
    };
    catch_unwind(AssertUnwindSafe(|| match writer.lock() {
        Ok(mut guard) => operation(&mut guard),
        Err(_) => Status::EnginePanicked,
    }))
    .unwrap_or(Status::EnginePanicked)
}

/// # Safety
/// Keep the writer and nested record buffers valid. The output slot must be
/// independent, aligned and writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_wal_append(
    writer: *const Writer,
    record: *const RecordView,
    lsn: *mut u64,
) -> Status {
    crate::error_details::clear();
    if lsn.is_null() || !lsn.is_aligned() {
        return Status::InvalidArgument;
    }
    // SAFETY: The export guarantees the writer and nested record lifetimes.
    unsafe {
        with_writer(writer, |writer| {
            let record = match read_slice(record, 1).and_then(|records| records[0].decode()) {
                Ok(record) => record,
                Err(status) => return status,
            };
            match writer.append(record) {
                Ok(assigned) => {
                    lsn.write(assigned);
                    Status::Ok
                }
                Err(error) => wal_error(error),
            }
        })
    }
}

/// # Safety
/// Keep the writer handle live until the call returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_wal_writer_flush(writer: *const Writer, truncate: u8) -> Status {
    crate::error_details::clear();
    // SAFETY: The export guarantees a live writer.
    unsafe {
        with_writer(writer, |writer| {
            let result = match truncate {
                0 => writer.sync(),
                1 => writer.truncate(),
                _ => return Status::InvalidArgument,
            };
            result.map_or_else(wal_error, |()| Status::Ok)
        })
    }
}

/// # Safety
/// Keep the writer live and the output slot aligned, independent, and writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_wal_writer_counter(
    writer: *const Writer,
    bytes: u8,
    output: *mut u64,
) -> Status {
    crate::error_details::clear();
    if output.is_null() || !output.is_aligned() {
        return Status::InvalidArgument;
    }
    // SAFETY: The export guarantees the live writer and independent output slot.
    unsafe {
        with_writer(writer, |writer| {
            let value = match bytes {
                0 => writer.next_lsn(),
                1 => writer.bytes_written(),
                _ => return Status::InvalidArgument,
            };
            output.write(value);
            Status::Ok
        })
    }
}

fn wal_error(error: ermya_graph::Error) -> Status {
    crate::error_details::remember(Status::WalError, error);
    Status::WalError
}

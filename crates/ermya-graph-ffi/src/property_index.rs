// SPDX-License-Identifier: MIT

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Mutex,
};

use ermya_graph::PropertyIndex;

use crate::{
    Status,
    property::{ByteView, PropertyView, read_slice, to_properties, utf8},
};

type Index = Mutex<PropertyIndex>;
type Receiver = extern "C" fn(i64, *const u64, usize) -> u32;

#[repr(C)]
pub struct Input {
    label: ByteView,
    key: ByteView,
    properties: *const PropertyView,
    count: usize,
    id: u64,
    low: i64,
    high: i64,
    flags: u8,
}

#[unsafe(no_mangle)]
pub extern "C" fn ermya_property_index_new() -> *mut Index {
    crate::error_details::clear();
    catch_unwind(|| Box::into_raw(Box::new(Mutex::new(PropertyIndex::new()))))
        .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// Release an owned, idle index handle exactly once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_property_index_free(index: *mut Index) {
    if !index.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            // SAFETY: The caller transfers the live owned handle back exactly once.
            drop(unsafe { Box::from_raw(index) });
        }));
    }
}

unsafe fn with_index<T>(
    index: *const Index,
    run: impl FnOnce(&mut PropertyIndex) -> Result<T, Status>,
) -> Result<T, Status> {
    // SAFETY: Any non-null handle refers to a live index allocation.
    let index = unsafe { index.as_ref() }.ok_or(Status::InvalidArgument)?;
    catch_unwind(AssertUnwindSafe(|| {
        let mut index = index.lock().map_err(|_| Status::EnginePanicked)?;
        run(&mut index)
    }))
    .unwrap_or(Err(Status::EnginePanicked))
}

/// # Safety
/// The index, input array, and all nested buffers must remain live throughout this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_property_index_mutate(
    index: *const Index,
    operation: u8,
    input: Input,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The export guarantees readable input buffers and handle validity.
    unsafe {
        with_index(index, |index| {
            if operation == 4 {
                index.clear();
                return Ok(());
            }
            let label = utf8(input.label.bytes()?)?;
            let properties = read_slice(input.properties, input.count)?;
            match operation {
                0 | 1 => {
                    let [property] = properties else {
                        return Err(Status::InvalidArgument);
                    };
                    let key = utf8(input.key.bytes()?)?;
                    let value = property.decode()?;
                    if operation == 0 {
                        index.insert(label, key, &value, input.id)
                    } else {
                        index.remove(label, key, &value, input.id)
                    }
                }
                2 => index.insert_node(label, &to_properties(properties)?, input.id),
                3 => index.remove_node(label, &to_properties(properties)?, input.id),
                _ => return Err(Status::InvalidArgument),
            }
            Ok(())
        })
    }
    .err()
    .unwrap_or(Status::Ok)
}

/// # Safety
/// Keep the index, readable nested buffers and receiver valid through the call.
/// Result groups are borrowed only for the duration of a callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_property_index_read(
    index: *const Index,
    operation: u8,
    input: Input,
    receive: Option<Receiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    // SAFETY: The export guarantees a live index and readable input buffers.
    let result = unsafe {
        with_index(index, |index| {
            let label = utf8(input.label.bytes()?)?;
            let key = utf8(input.key.bytes()?)?;
            match operation {
                0 | 1 => {
                    let [property] = read_slice(input.properties, input.count)? else {
                        return Err(Status::InvalidArgument);
                    };
                    let value = property.decode()?;
                    if operation == 0 {
                        Ok(vec![(0, index.lookup(label, key, &value))])
                    } else {
                        Ok(index
                            .lookup_set(label, key, &value)
                            .into_iter()
                            .map(|ids| (0, ids.iter().copied().collect()))
                            .collect())
                    }
                }
                2 => {
                    if input.flags & !3 != 0 || input.flags == 3 && input.low > input.high {
                        return Err(Status::InvalidArgument);
                    }
                    Ok(vec![(
                        0,
                        index.range_i64(
                            label,
                            key,
                            (input.flags & 1 != 0).then_some(input.low),
                            (input.flags & 2 != 0).then_some(input.high),
                        ),
                    )])
                }
                3 => Ok(vec![(
                    0,
                    index.ids_with_property(label, key).into_iter().collect(),
                )]),
                4 => Ok(index
                    .iter_i64_desc(label, key)
                    .map(|(value, ids)| (value, ids.iter().copied().collect()))
                    .collect()),
                _ => Err(Status::InvalidArgument),
            }
        })
    };
    match result {
        Ok(groups) => catch_unwind(AssertUnwindSafe(|| {
            for (value, ids) in groups {
                if receive(value, ids.as_ptr(), ids.len()) != 0 {
                    return Status::CallbackFailed;
                }
            }
            Status::Ok
        }))
        .unwrap_or(Status::EnginePanicked),
        Err(status) => status,
    }
}

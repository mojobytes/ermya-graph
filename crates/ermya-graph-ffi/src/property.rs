// SPDX-License-Identifier: MIT

use ermya_graph::{Properties, Property};

use crate::Status;

const TEXT: u32 = 1;
const INTEGER: u32 = 2;
const FLOAT: u32 = 3;
const BOOLEAN: u32 = 4;
const BYTES: u32 = 5;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ByteView {
    data: *const u8,
    len: usize,
}

impl ByteView {
    pub fn from_bytes(bytes: &[u8]) -> Self {
        Self {
            data: bytes.as_ptr(),
            len: bytes.len(),
        }
    }

    /// The caller must keep the bytes readable for the returned borrow.
    pub(crate) unsafe fn bytes(&self) -> Result<&[u8], Status> {
        // SAFETY: The export guarantees a readable buffer for this borrow.
        unsafe { read_slice(self.data, self.len) }
    }
}

#[repr(C)]
pub struct PropertyView {
    key: ByteView,
    payload: ByteView,
    scalar: u64,
    tag: u32,
}

impl PropertyView {
    /// Keep the referenced key buffer readable while borrowing the key.
    pub(crate) unsafe fn key(&self) -> Result<&str, Status> {
        // SAFETY: The export guarantees a readable nested key buffer.
        utf8(unsafe { self.key.bytes()? })
    }

    pub fn borrow(key: &str, value: &Property) -> Self {
        let (tag, scalar, payload) = match value {
            Property::String(value) => (TEXT, 0, value.as_bytes()),
            Property::I64(value) => (INTEGER, u64::from_ne_bytes(value.to_ne_bytes()), &[][..]),
            Property::F64(value) => (FLOAT, value.to_bits(), &[][..]),
            Property::Bool(value) => (BOOLEAN, u64::from(*value), &[][..]),
            Property::Bytes(value) => (BYTES, 0, value.as_slice()),
        };
        Self {
            key: ByteView::from_bytes(key.as_bytes()),
            payload: ByteView::from_bytes(payload),
            scalar,
            tag,
        }
    }

    /// The caller must keep any payload bytes readable for this call.
    pub(crate) unsafe fn decode(&self) -> Result<Property, Status> {
        // SAFETY: The export guarantees readable nested buffers for this call.
        match self.tag {
            TEXT => Ok(Property::String(
                utf8(unsafe { self.payload.bytes()? })?.to_owned(),
            )),
            INTEGER => Ok(Property::I64(i64::from_ne_bytes(self.scalar.to_ne_bytes()))),
            FLOAT => Ok(Property::F64(f64::from_bits(self.scalar))),
            BOOLEAN if self.scalar <= 1 => Ok(Property::Bool(self.scalar == 1)),
            BYTES => Ok(Property::Bytes(unsafe { self.payload.bytes()? }.to_vec())),
            _ => Err(Status::InvalidArgument),
        }
    }
}

/// All nested byte buffers must remain readable for the duration of this call.
pub unsafe fn to_properties(views: &[PropertyView]) -> Result<Properties, Status> {
    let mut properties = Properties::with_capacity(views.len());
    for view in views {
        // SAFETY: The export guarantees readable nested buffers for this call.
        let key = utf8(unsafe { view.key.bytes()? })?.to_owned();
        let value = unsafe { view.decode()? };
        if properties.insert(key, value).is_some() {
            return Err(Status::InvalidArgument);
        }
    }
    Ok(properties)
}

pub fn utf8(bytes: &[u8]) -> Result<&str, Status> {
    std::str::from_utf8(bytes).map_err(|_| Status::InvalidUtf8)
}

/// A nonempty input must be aligned, initialized and readable for this borrow.
pub unsafe fn read_slice<'a, T>(data: *const T, len: usize) -> Result<&'a [T], Status> {
    if len == 0 {
        return Ok(&[]);
    }
    if data.is_null() || !data.is_aligned() || len > isize::MAX as usize / size_of::<T>() {
        return Err(Status::InvalidArgument);
    }
    // SAFETY: The caller guarantees that the elements form a readable allocation.
    Ok(unsafe { std::slice::from_raw_parts(data, len) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        entities::ermya_graph_add_node_with_properties, ermya_graph_free, ermya_graph_new,
        ermya_graph_node_count,
    };

    #[test]
    fn invalid_property_rejects_the_whole_insert() {
        let valid = Property::I64(10);
        let good = PropertyView::borrow("good", &valid);
        let bad = PropertyView {
            key: ByteView::from_bytes(b"bad"),
            payload: ByteView::from_bytes(&[]),
            scalar: 2,
            tag: BOOLEAN,
        };
        let views = [good, bad];
        let mut id = u64::MAX;
        let mut count = usize::MAX;
        let handle = ermya_graph_new();
        assert!(!handle.is_null());

        // SAFETY: All inputs and outputs are live and initialized.
        use std::ptr;
        unsafe {
            assert!(matches!(
                ermya_graph_add_node_with_properties(
                    handle,
                    ptr::null(),
                    0,
                    views.as_ptr(),
                    views.len(),
                    &mut id
                ),
                Status::InvalidArgument
            ));
            assert!(matches!(
                ermya_graph_node_count(handle, &mut count),
                Status::Ok
            ));
            ermya_graph_free(handle);
        }
        assert_eq!(id, u64::MAX);
        assert_eq!(count, 0);
    }
}

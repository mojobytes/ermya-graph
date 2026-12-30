// SPDX-License-Identifier: MIT

use std::panic::{AssertUnwindSafe, catch_unwind};

use ermya_graph::{ProcedureKind, resolve_procedure};

use crate::{
    Status,
    property::{ByteView, utf8},
};

/// # Safety
/// Input buffers must remain readable and the output slot writable until the call returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_graph_resolve_procedure(
    namespace: ByteView,
    has_namespace: u8,
    name: ByteView,
    kind: *mut u8,
) -> Status {
    crate::error_details::clear();
    if kind.is_null() {
        return Status::InvalidArgument;
    }

    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: The caller guarantees readable input buffers and a writable result slot.
        let result = unsafe {
            (|| {
                let namespace = match has_namespace {
                    0 => None,
                    1 => Some(utf8(namespace.bytes()?)?),
                    _ => return Err(Status::InvalidArgument),
                };
                let name = utf8(name.bytes()?)?;
                let code = match resolve_procedure(namespace, name) {
                    None => 0,
                    Some(ProcedureKind::VertexLabels) => 1,
                    Some(ProcedureKind::EdgeTypes) => 2,
                    Some(ProcedureKind::Snapshot) => 3,
                    Some(ProcedureKind::Restore) => 4,
                };
                kind.write(code);
                Ok(())
            })()
        };
        result.err().unwrap_or(Status::Ok)
    }))
    .unwrap_or(Status::EnginePanicked)
}

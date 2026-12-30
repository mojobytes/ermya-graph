// SPDX-License-Identifier: MIT

use crate::graph_access::{AccessCallback, ManagedAccess};

use super::{
    AssertUnwindSafe, CompiledStatement, DiagnosticReceiver, Execution, ExecutionInput,
    RowReceiver, Status, catch_unwind, execute_read_only, send_query_rows,
};

/// # Safety
/// Keep the compiled handle and nested buffers live until this call returns.
/// Access and row receivers must return synchronously and may neither retain
/// borrowed data nor call a reply sink after the access request returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_gql_execute_access(
    compiled: *const CompiledStatement,
    input: ExecutionInput,
    access: Option<AccessCallback>,
    row: Option<RowReceiver>,
    diagnostic: Option<DiagnosticReceiver>,
) -> Status {
    crate::error_details::clear();
    let (Some(call), Some(row), Some(diagnostic)) = (access, row, diagnostic) else {
        return Status::InvalidArgument;
    };
    // SAFETY: The export guarantees a non-null handle is live and immutable.
    let Some(compiled) = (unsafe { compiled.as_ref() }) else {
        return Status::InvalidArgument;
    };
    catch_unwind(AssertUnwindSafe(|| {
        let access = ManagedAccess::new(call);
        // SAFETY: The caller guarantees readable, live parameter buffers.
        let result = unsafe { Execution::read(None, input) }.and_then(|execution| {
            let execution = execution.with_bound_maps(compiled);
            let statement = execution.bind(&compiled.ast)?;
            execute_read_only(&access, &statement, &execution)
        });
        let status = access.status();
        if !matches!(status, Status::Ok) {
            return status;
        }
        match result {
            Ok(rows) => send_query_rows(rows, row),
            Err(error) => error.send(diagnostic),
        }
    }))
    .unwrap_or(Status::EnginePanicked)
}

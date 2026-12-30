// SPDX-License-Identifier: MIT

use super::{
    AssertUnwindSafe, CompiledStatement, DiagnosticReceiver, Execution, ExecutionInput, Failure,
    GqlStatement, GraphAccess, GraphHandle, RowReceiver, Status, ValueView, catch_unwind, gql,
    send_query_rows, with_read_graph,
};
use crate::property::read_slice;

/// # Safety
/// Keep the graph, statement, and nested buffers live throughout the call.
/// Receivers may borrow the row data only until they return.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_gql_execute_call_result(
    graph: *const GraphHandle,
    compiled: *const CompiledStatement,
    procedure_list: *const ValueView,
    input: ExecutionInput,
    row: Option<RowReceiver>,
    diagnostic: Option<DiagnosticReceiver>,
) -> Status {
    crate::error_details::clear();
    let (Some(row), Some(diagnostic)) = (row, diagnostic) else {
        return Status::InvalidArgument;
    };
    // SAFETY: A non-null pointer references a live compiled handle.
    let Some(compiled) = (unsafe { compiled.as_ref() }) else {
        return Status::InvalidArgument;
    };
    let GqlStatement::Call(call) = &compiled.ast else {
        return Status::InvalidArgument;
    };
    let mut result = None;
    // SAFETY: The caller guarantees live handles and readable input buffers.
    let status = unsafe {
        with_read_graph(graph, |graph| {
            result = Some((|| {
                let mut call = call.clone();
                if let Some(unwind) = call.unwind.as_mut() {
                    gql::ffi_ast::validate_expr(&mut unwind.expr)
                        .map_err(super::parameter_failure)?;
                }
                if let Some(clause) = call.return_clause.as_mut() {
                    for item in &mut clause.items {
                        gql::ffi_ast::validate_expr(&mut item.expr)
                            .map_err(super::parameter_failure)?;
                    }
                }
                let execution = Execution::read(Some(graph), input)?;
                let value = read_slice(procedure_list, 1)
                    .and_then(|views| views[0].decode(0))
                    .map_err(Failure::status)?;
                let transaction;
                let access: &dyn GraphAccess = if let Some(txn) = execution.transaction {
                    transaction = gql::TxnReadView::new(graph, txn);
                    &transaction
                } else {
                    graph
                };
                Ok::<_, Failure>(gql::execute_call_result(
                    access,
                    value,
                    &call.yield_col,
                    call.unwind.as_ref(),
                    call.return_clause.as_ref(),
                ))
            })());
            Status::Ok
        })
    };
    match result {
        Some(Ok(rows)) => catch_unwind(AssertUnwindSafe(|| send_query_rows(rows, row)))
            .unwrap_or(Status::EnginePanicked),
        Some(Err(error)) => error.send(diagnostic),
        None => status,
    }
}

// SPDX-License-Identifier: MIT

use crate::gql_ast::{Ast, read_ast_input};
use crate::gql_values::ValueView;

use super::{
    AssertUnwindSafe, CompiledStatement, DiagnosticReceiver, Error, Execution, ExecutionInput,
    Failure, GqlResult, GqlStatement, GqlValue, Graph, GraphAccess, GraphHandle, HashMap,
    RowReceiver, Status, catch_unwind, gql, send_query_rows, with_read_graph,
};

/// # Safety
/// Keep the handles and nested input buffers live for this call. Copy any
/// row or diagnostic data needed after its callback returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_gql_compile_match(
    graph: *const GraphHandle,
    statement: *const CompiledStatement,
    input: ExecutionInput,
    mode: u8,
    row: Option<RowReceiver>,
    diagnostic: Option<DiagnosticReceiver>,
) -> Status {
    crate::error_details::clear();
    let (Some(row), Some(diagnostic)) = (row, diagnostic) else {
        return Status::InvalidArgument;
    };
    // SAFETY: A non-null pointer references a live compiled handle.
    let Some(compiled) = (unsafe { statement.as_ref() }) else {
        return Status::InvalidArgument;
    };
    // SAFETY: The export guarantees readable input buffers and handle lifetimes.
    unsafe {
        compile_and_receive(graph, input, mode, row, diagnostic, || {
            let (clause, predicate) = match &compiled.ast {
                GqlStatement::Query(query) => {
                    (Some(&query.match_clause), query.where_clause.as_ref())
                }
                GqlStatement::Mutation(mutation) => (
                    mutation.match_clause.as_ref(),
                    mutation.where_clause.as_ref(),
                ),
                _ => (None, None),
            };
            let clause = clause
                .ok_or_else(|| Error::GqlCompileError("statement has no MATCH clause".into()))?;
            Ok((clause.clone(), predicate.cloned()))
        })
    }
}

/// # Safety
/// Keep the graph handle and encoded clauses live while called. A null
/// predicate means no WHERE clause. Receivers must copy borrowed outputs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_gql_compile_match_clauses(
    graph: *const GraphHandle,
    clause: *const ValueView,
    predicate: *const ValueView,
    input: ExecutionInput,
    mode: u8,
    row: Option<RowReceiver>,
    diagnostic: Option<DiagnosticReceiver>,
) -> Status {
    crate::error_details::clear();
    let (Some(row), Some(diagnostic)) = (row, diagnostic) else {
        return Status::InvalidArgument;
    };
    // SAFETY: The caller guarantees live handles and readable encoded clauses.
    unsafe {
        compile_and_receive(graph, input, mode, row, diagnostic, || {
            let clause = read_ast_input(clause)
                .and_then(Ast::decode)
                .map_err(Failure::status)?;
            let predicate = if predicate.is_null() {
                None
            } else {
                Some(
                    read_ast_input(predicate)
                        .and_then(Ast::decode)
                        .map_err(Failure::status)?,
                )
            };
            Ok((clause, predicate))
        })
    }
}

unsafe fn compile_and_receive(
    graph: *const GraphHandle,
    input: ExecutionInput,
    mode: u8,
    row: RowReceiver,
    diagnostic: DiagnosticReceiver,
    clauses: impl FnOnce() -> Result<(gql::MatchClause, Option<gql::WhereClause>), Failure>,
) -> Status {
    let mut result = None;
    // SAFETY: The export guarantees readable input buffers and handle lifetimes.
    let status = unsafe {
        with_read_graph(graph, |graph| {
            result = Some(Execution::read(Some(graph), input).and_then(|execution| {
                let (clause, predicate) = clauses()?;
                compile_match(graph, clause, predicate, &execution, mode)
            }));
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

fn compile_match(
    graph: &Graph,
    mut clause: gql::MatchClause,
    predicate: Option<gql::WhereClause>,
    execution: &Execution,
    mode: u8,
) -> Result<GqlResult, Failure> {
    let mut predicate = if mode == 3 { predicate } else { None };
    gql::ffi_ast::bind_match(&mut clause, predicate.as_mut(), &execution.params)
        .map_err(super::parameter_failure)?;
    let clause = &clause;
    let predicate = predicate.as_ref();
    let transaction;
    let access: &dyn GraphAccess = if let Some(txn) = execution.transaction {
        transaction = gql::TxnReadView::new(graph, txn);
        &transaction
    } else {
        graph
    };
    let deadline = execution.deadline;
    let rows = match mode {
        0 => gql::compile_match_for_mutation(access, clause, deadline)?
            .into_iter()
            .map(|(name, node)| id_bindings([(name, node.as_u64())]))
            .collect(),
        1 => gql::compile_match_bindings(access, clause, deadline)?
            .into_iter()
            .map(|nodes| id_bindings(nodes.into_iter().map(|(name, node)| (name, node.as_u64()))))
            .collect(),
        2 => gql::compile_match_rows(access, clause, deadline)?
            .into_iter()
            .map(binding_row)
            .collect(),
        3 => gql::compile_match_rows_for_mutation(access, clause, predicate, deadline)?
            .into_iter()
            .map(binding_row)
            .collect(),
        _ => return Err(Failure::status(Status::InvalidArgument)),
    };
    Ok(rows)
}

fn id_bindings(ids: impl IntoIterator<Item = (String, u64)>) -> gql::GqlRow {
    ids.into_iter()
        .map(|(name, id)| (name, GqlValue::Int(i64::from_ne_bytes(id.to_ne_bytes()))))
        .collect()
}

fn binding_row(row: gql::MatchRow) -> gql::GqlRow {
    let nodes = id_bindings(
        row.nodes
            .into_iter()
            .map(|(name, node)| (name, node.as_u64())),
    );
    let edges = id_bindings(
        row.edges
            .into_iter()
            .map(|(name, edge)| (name, edge.as_u64())),
    );
    HashMap::from([
        ("nodes".into(), GqlValue::Map(nodes)),
        ("edges".into(), GqlValue::Map(edges)),
    ])
}

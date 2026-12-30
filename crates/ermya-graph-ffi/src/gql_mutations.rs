// SPDX-License-Identifier: MIT

use ermya_graph::{
    EdgeId, NodeId,
    gql::{CreateClause, DeleteClause, MatchRow, MergeClause, MutationStatement, UnwindClause},
};

use super::{
    AssertUnwindSafe, DiagnosticReceiver, Execution, ExecutionInput, Failure, GqlResult, GqlValue,
    Graph, GraphAccess, GraphHandle, HashMap, RowReceiver, StatsReceiver, Status, catch_unwind,
    gql, send_rows, with_graph, with_read_graph,
};
use crate::{
    gql_ast::{Ast, read_ast_input, send_value},
    property::{PropertyView, read_slice},
};

type LookupReceiver = extern "C" fn(u64, u8, *const PropertyView, usize) -> u32;
type ValueReceiver = extern "C" fn(*const super::ValueView) -> u32;

#[repr(C)]
pub struct MergeInput {
    id: u64,
    has_id: u8,
    properties: *const PropertyView,
    count: usize,
}

/// # Safety
/// Keep the graph and input buffers valid throughout this call. The receiver
/// may borrow the lookup properties only while it runs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_gql_merge_lookup(
    graph: *const GraphHandle,
    clause: *const super::ValueView,
    input: ExecutionInput,
    receive: Option<LookupReceiver>,
    diagnostic: Option<DiagnosticReceiver>,
) -> Status {
    crate::error_details::clear();
    let (Some(receive), Some(diagnostic)) = (receive, diagnostic) else {
        return Status::InvalidArgument;
    };
    let mut result = None;
    // SAFETY: The export guarantees the input lifetimes and handle validity.
    let status = unsafe {
        with_read_graph(graph, |graph| {
            result = Some((|| {
                let execution = Execution::read(Some(graph), input)?;
                let mut clause = decode::<MergeClause>(clause)?;
                for (_, expression) in &mut clause.props {
                    gql::ffi_ast::validate_expr(expression).map_err(super::parameter_failure)?;
                }
                let view;
                let access = match execution.transaction {
                    Some(txn) => {
                        view = gql::TxnReadView::new(graph, txn);
                        &view as &dyn GraphAccess
                    }
                    None => graph,
                };
                Ok::<_, Failure>(gql::merge_lookup(access, &clause))
            })());
            Status::Ok
        })
    };
    match result {
        Some(Ok(lookup)) => catch_unwind(AssertUnwindSafe(|| {
            let properties: Vec<_> = lookup
                .lookup_props
                .iter()
                .map(|(key, value)| PropertyView::borrow(key, value))
                .collect();
            let id = lookup.existing_id.map_or(0, NodeId::as_u64);
            let found = u8::from(lookup.existing_id.is_some());
            if receive(id, found, properties.as_ptr(), properties.len()) == 0 {
                Status::Ok
            } else {
                Status::CallbackFailed
            }
        }))
        .unwrap_or(Status::EnginePanicked),
        Some(Err(error)) => error.send(diagnostic),
        None => status,
    }
}

/// # Safety
/// Input buffers, graph handle, and callbacks must remain live throughout this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_gql_eval_unwind_match(
    graph: *const GraphHandle,
    mutation: *const super::ValueView,
    unwind: *const super::ValueView,
    input: ExecutionInput,
    receive: Option<ValueReceiver>,
    diagnostic: Option<DiagnosticReceiver>,
) -> Status {
    crate::error_details::clear();
    let (Some(receive), Some(diagnostic)) = (receive, diagnostic) else {
        return Status::InvalidArgument;
    };
    let mut result = None;
    // SAFETY: The export guarantees the input lifetimes and handle validity.
    let status = unsafe {
        with_read_graph(graph, |graph| {
            result = Some((|| {
                let execution = Execution::read(Some(graph), input)?;
                let mut mutation = decode::<MutationStatement>(mutation)?;
                let mut unwind = decode::<UnwindClause>(unwind)?;
                gql::ffi_ast::validate_expr(&mut unwind.expr).map_err(super::parameter_failure)?;
                if let Some(clause) = mutation.match_clause.as_mut() {
                    gql::ffi_ast::bind_match(clause, None, &execution.params)
                        .map_err(super::parameter_failure)?;
                }
                let view;
                let access = match execution.transaction {
                    Some(txn) => {
                        view = gql::TxnReadView::new(graph, txn);
                        &view as &dyn GraphAccess
                    }
                    None => graph,
                };
                let (elements, rows) =
                    gql::eval_unwind_and_match(access, &mutation, &unwind, execution.deadline)?;
                let rows = rows
                    .into_iter()
                    .map(|row| {
                        GqlValue::Map(
                            row.into_iter()
                                .map(|(name, id)| {
                                    (
                                        name,
                                        GqlValue::Int(i64::from_ne_bytes(
                                            id.as_u64().to_ne_bytes(),
                                        )),
                                    )
                                })
                                .collect(),
                        )
                    })
                    .collect();
                Ok::<_, Failure>(GqlValue::List(vec![
                    GqlValue::List(elements),
                    GqlValue::List(rows),
                ]))
            })());
            Status::Ok
        })
    };
    match result {
        Some(Ok(value)) => catch_unwind(AssertUnwindSafe(|| send_value(&value, receive)))
            .unwrap_or(Status::EnginePanicked),
        Some(Err(error)) => error.send(diagnostic),
        None => status,
    }
}

#[repr(C)]
pub struct MutationInput {
    ast: *const super::ValueView,
    auxiliary_ast: *const super::ValueView,
    rows: *const super::ValueView,
    elements: *const super::ValueView,
    lookup: MergeInput,
    execution: ExecutionInput,
    mode: u8,
}

/// # Safety
/// All active mode input buffers, graph handle, and receivers must remain
/// live during this call. Callback data is borrowed only while a receiver runs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_gql_apply_mutation(
    graph: *const GraphHandle,
    input: MutationInput,
    row: Option<RowReceiver>,
    stats: Option<StatsReceiver>,
    diagnostic: Option<DiagnosticReceiver>,
) -> Status {
    crate::error_details::clear();
    let (Some(row), Some(stats), Some(diagnostic)) = (row, stats, diagnostic) else {
        return Status::InvalidArgument;
    };
    let mut result = None;
    // SAFETY: The export guarantees readable inputs and a live native handle.
    let status = unsafe {
        with_graph(graph, |graph| {
            result = Some(apply_mutation(graph, input));
            Status::Ok
        })
    };
    match result {
        Some(Ok((rows, summary))) => catch_unwind(AssertUnwindSafe(|| {
            send_rows(rows, Some(summary), row, stats)
        }))
        .unwrap_or(Status::EnginePanicked),
        Some(Err(error)) => error.send(diagnostic),
        None => status,
    }
}

unsafe fn apply_mutation(
    graph: &mut Graph,
    input: MutationInput,
) -> Result<(GqlResult, gql::GqlMutationResult), Failure> {
    // SAFETY: The export guarantees every active input mode's nested buffers.
    unsafe {
        let execution = Execution::read(Some(graph), input.execution)?;
        let txn = execution.transaction;
        match input.mode {
            0 => {
                let mut mutation = decode::<MutationStatement>(input.ast)?;
                // Bind only the write phase. The caller already supplied the MATCH rows.
                mutation.match_clause = None;
                mutation.where_clause = None;
                mutation.unwind_clause = None;
                let mutation = bind_mutation(mutation, &execution.params)?;
                let rows = list(input.rows)?
                    .into_iter()
                    .map(match_row)
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(gql::apply_match_mutation_body(
                    graph,
                    &mutation,
                    &rows,
                    &execution.params,
                    txn,
                )?)
            }
            1 => {
                let mut clause = decode::<MergeClause>(input.ast)?;
                // The caller supplies lookup properties separately from ON SET.
                clause.props.clear();
                let mut statement = gql::GqlStatement::Mutation(MutationStatement {
                    unwind_clause: None,
                    match_clause: None,
                    where_clause: None,
                    mutation: gql::MutationClause::Merge(clause),
                    set_clause: None,
                    return_clause: None,
                });
                gql::param_substitution::apply(&mut statement, &execution.params)
                    .map_err(super::parameter_failure)?;
                let gql::GqlStatement::Mutation(MutationStatement {
                    mutation: gql::MutationClause::Merge(clause),
                    ..
                }) = statement
                else {
                    return Err(Failure::status(Status::InvalidArgument));
                };
                let lookup = input.lookup.read()?;
                Ok(gql::apply_merge_write(
                    graph,
                    &clause,
                    lookup,
                    &execution.params,
                    txn,
                )?)
            }
            2 => {
                let unwind = decode::<UnwindClause>(input.ast)?;
                let clause = decode::<CreateClause>(input.auxiliary_ast)?;
                let mutation = bind_mutation(
                    MutationStatement {
                        unwind_clause: None,
                        match_clause: None,
                        where_clause: None,
                        mutation: gql::MutationClause::Create(clause),
                        set_clause: None,
                        return_clause: None,
                    },
                    &execution.params,
                )?;
                let gql::MutationClause::Create(clause) = mutation.mutation else {
                    return Err(Failure::status(Status::InvalidArgument));
                };
                let elements = list(input.elements)?;
                let rows = list(input.rows)?
                    .into_iter()
                    .map(node_bindings)
                    .collect::<Result<Vec<_>, _>>()?;
                Ok((
                    Vec::new(),
                    gql::apply_unwind_create_body(graph, &unwind, &clause, &elements, &rows, txn)?,
                ))
            }
            3 => {
                let clause = decode::<DeleteClause>(input.ast)?;
                let rows = list(input.rows)?
                    .into_iter()
                    .map(node_bindings)
                    .collect::<Result<Vec<_>, _>>()?;
                Ok((
                    Vec::new(),
                    gql::apply_unwind_delete_body(graph, &rows, &clause, txn)?,
                ))
            }
            _ => Err(Failure::status(Status::InvalidArgument)),
        }
    }
}

fn bind_mutation(
    mutation: MutationStatement,
    params: &super::QueryParameters,
) -> Result<MutationStatement, Failure> {
    let mut statement = gql::GqlStatement::Mutation(mutation);
    gql::param_substitution::apply(&mut statement, params).map_err(super::parameter_failure)?;
    statement
        .into_mutation()
        .ok_or_else(|| Failure::status(Status::InvalidArgument))
}

impl MergeInput {
    unsafe fn read(&self) -> Result<gql::MergeLookup, Failure> {
        let existing_id = match self.has_id {
            0 => None,
            1 => Some(NodeId::from_raw(self.id)),
            _ => return Err(Failure::status(Status::InvalidArgument)),
        };
        // SAFETY: Active MERGE inputs supply aligned, readable property views.
        let properties =
            unsafe { read_slice(self.properties, self.count) }.map_err(Failure::status)?;
        let lookup_props = properties
            .iter()
            .map(|property| {
                // SAFETY: The export guarantees the nested key and payload buffers.
                Ok(unsafe { (property.key()?.to_owned(), property.decode()?) })
            })
            .collect::<Result<Vec<_>, _>>()
            .map_err(Failure::status)?;
        Ok(gql::MergeLookup {
            existing_id,
            lookup_props,
        })
    }
}

/// # Safety
/// Keep the graph and all nested map buffers live and readable for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_gql_apply_property_map(
    graph: *const GraphHandle,
    id: u64,
    input: *const super::ValueView,
    overwrite: u8,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The export guarantees a live handle and nested input buffers.
    unsafe {
        with_graph(graph, |graph| {
            let map = match read_ast_input(input) {
                Ok(GqlValue::Map(map)) => map,
                Ok(_) => return Status::InvalidArgument,
                Err(status) => return status,
            };
            let id = NodeId::from_raw(id);
            let result = match overwrite {
                0 => gql::apply_map_to_node_merge(graph, id, &map),
                1 => gql::apply_map_to_node_overwrite(graph, id, &map),
                _ => return Status::InvalidArgument,
            };
            result.map_or_else(crate::entities::entity_error, |()| Status::Ok)
        })
    }
}

unsafe fn decode<T: Ast>(value: *const super::ValueView) -> Result<T, Failure> {
    // SAFETY: The caller guarantees a readable value and nested buffers.
    unsafe { read_ast_input(value) }
        .and_then(T::decode)
        .map_err(Failure::status)
}

unsafe fn list(value: *const super::ValueView) -> Result<Vec<GqlValue>, Failure> {
    // SAFETY: The caller guarantees a readable value and nested buffers.
    match unsafe { read_ast_input(value) }.map_err(Failure::status)? {
        GqlValue::List(items) => Ok(items),
        _ => Err(Failure::status(Status::InvalidArgument)),
    }
}

fn match_row(value: GqlValue) -> Result<MatchRow, Failure> {
    let GqlValue::List(items) = value else {
        return Err(Failure::status(Status::InvalidArgument));
    };
    let [nodes, edges] =
        <[GqlValue; 2]>::try_from(items).map_err(|_| Failure::status(Status::InvalidArgument))?;
    Ok(MatchRow {
        nodes: node_bindings(nodes)?,
        edges: bindings(edges, EdgeId::from_raw)?,
    })
}

fn node_bindings(value: GqlValue) -> Result<HashMap<String, NodeId>, Failure> {
    bindings(value, NodeId::from_raw)
}

fn bindings<T>(value: GqlValue, parse: impl Fn(u64) -> T) -> Result<HashMap<String, T>, Failure> {
    let GqlValue::Map(values) = value else {
        return Err(Failure::status(Status::InvalidArgument));
    };
    values
        .into_iter()
        .map(|(name, value)| {
            u64::decode(value)
                .map(|id| (name, parse(id)))
                .map_err(Failure::status)
        })
        .collect()
}

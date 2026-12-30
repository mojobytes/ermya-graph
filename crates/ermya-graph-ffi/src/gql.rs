// SPDX-License-Identifier: MIT

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;
use std::time::{Duration, Instant};

use ermya_graph::{
    Error, Graph, GraphAccess,
    gql::{
        self, GqlMutationResult, GqlResult, GqlStatement, GqlValue, MutationClause,
        PipelineTerminal,
    },
};

use crate::{
    GraphHandle, Status,
    entities::entity_error,
    gql_values::{RowViews, ValueView, read_parameters},
    property::{ByteView, utf8},
    with_graph, with_read_graph,
};

#[path = "gql_call.rs"]
mod calls;
#[path = "gql_access.rs"]
mod external_access;
#[path = "gql_match.rs"]
mod matching;
#[path = "gql_mutations.rs"]
mod mutations;

type DiagnosticReceiver = extern "C" fn(ByteView, u32, u32) -> u32;
type RowReceiver = extern "C" fn(*const ValueView, usize) -> u32;
type StatsReceiver = extern "C" fn(*const MutationStats) -> u32;

#[repr(C)]
pub struct MutationStats {
    nodes_created: u64,
    edges_created: u64,
    nodes_deleted: u64,
    edges_deleted: u64,
    properties_set: u64,
    labels_added: u64,
    elements_changed: u64,
}

struct Failure {
    status: Status,
    details: Option<(String, u32, u32)>,
}

impl Failure {
    const fn status(status: Status) -> Self {
        Self {
            status,
            details: None,
        }
    }

    fn send(self, receive: DiagnosticReceiver) -> Status {
        if let Some((message, line, col)) = self.details
            && receive(ByteView::from_bytes(message.as_bytes()), line, col) != 0
        {
            return Status::CallbackFailed;
        }
        self.status
    }
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        let message = error.to_string();
        let (line, col) = match &error {
            Error::GqlSyntaxError { line, col, .. } => (*line, *col),
            _ => (0, 0),
        };
        let status = entity_error(error);
        Self {
            status,
            details: Some((message, line, col)),
        }
    }
}

type QueryParameters = HashMap<String, GqlValue>;

pub struct CompiledStatement {
    pub(crate) ast: GqlStatement,
    bound_maps: QueryParameters,
}

impl CompiledStatement {
    pub(crate) fn new(ast: GqlStatement) -> Self {
        Self {
            ast,
            bound_maps: HashMap::new(),
        }
    }

    fn extend_parameters(&self, mut parameters: QueryParameters) -> QueryParameters {
        // Like already substituted scalars, an earlier Bind takes precedence.
        parameters.extend(
            self.bound_maps
                .iter()
                .map(|(key, value)| (key.clone(), value.clone())),
        );
        parameters
    }
}

#[repr(C)]
pub struct ExecutionInput {
    parameters: *const ValueView,
    count: usize,
    transaction: u64,
    max_rows: u64,
    timeout_millis: u64,
    has_transaction: u8,
    has_timeout: u8,
}

struct Execution {
    params: QueryParameters,
    transaction: Option<u64>,
    max_rows: u64,
    deadline: Option<Instant>,
}

impl Execution {
    /// All input buffers must be readable for this call.
    unsafe fn read(graph: Option<&Graph>, input: ExecutionInput) -> Result<Self, Failure> {
        let transaction = match input.has_transaction {
            0 => None,
            1 => {
                let graph = graph.ok_or_else(|| Failure::status(Status::InvalidArgument))?;
                if !graph.mvcc_enabled() {
                    return Err(Failure::from(Error::MvccNotEnabled));
                }
                if !graph.txn_is_active(input.transaction) {
                    return Err(Failure::from(Error::TxnNotActive(input.transaction)));
                }
                Some(input.transaction)
            }
            _ => return Err(Failure::status(Status::InvalidArgument)),
        };
        let deadline = match input.has_timeout {
            0 => None,
            1 => Some(
                Instant::now()
                    .checked_add(Duration::from_millis(input.timeout_millis))
                    .ok_or_else(|| Failure::status(Status::InvalidArgument))?,
            ),
            _ => return Err(Failure::status(Status::InvalidArgument)),
        };
        // SAFETY: The export guarantees readable input buffers and alignment.
        let params =
            unsafe { read_parameters(input.parameters, input.count) }.map_err(Failure::status)?;
        Ok(Self {
            params,
            transaction,
            max_rows: input.max_rows,
            deadline,
        })
    }

    fn with_bound_maps(mut self, compiled: &CompiledStatement) -> Self {
        self.params = compiled.extend_parameters(self.params);
        self
    }

    fn bind(&self, compiled: &GqlStatement) -> Result<GqlStatement, Failure> {
        bind_statement(compiled, &self.params)
    }
}

fn bind_statement(
    compiled: &GqlStatement,
    params: &QueryParameters,
) -> Result<GqlStatement, Failure> {
    let mut statement = compiled.clone();
    gql::param_substitution::apply(&mut statement, params).map_err(parameter_failure)?;
    Ok(statement)
}

fn parameter_failure(error: gql::param_substitution::ParamError) -> Failure {
    let message = error.to_string();
    Failure {
        status: crate::error_details::parameter(error),
        details: Some((message, 0, 0)),
    }
}

/// # Safety
/// The immutable handle and nested buffers must remain live. The independent
/// output slot must remain writable through this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_gql_bind_statement(
    compiled: *const CompiledStatement,
    parameters: *const ValueView,
    count: usize,
    bound: *mut *mut CompiledStatement,
    diagnostic: Option<DiagnosticReceiver>,
) -> Status {
    crate::error_details::clear();
    let Some(diagnostic) = diagnostic else {
        return Status::InvalidArgument;
    };
    if bound.is_null() || !bound.is_aligned() {
        return Status::InvalidArgument;
    }
    // SAFETY: The export guarantees a valid independent output slot.
    unsafe { bound.write(ptr::null_mut()) };
    // SAFETY: A non-null pointer references a live compiled handle.
    let Some(compiled) = (unsafe { compiled.as_ref() }) else {
        return Status::InvalidArgument;
    };
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: The export guarantees readable parameters and nested views.
        let parameters = match unsafe { read_parameters(parameters, count) } {
            Ok(parameters) => parameters,
            Err(status) => return status,
        };
        let mut parameters = compiled.extend_parameters(parameters);
        match bind_statement(&compiled.ast, &parameters) {
            Ok(ast) => {
                parameters.retain(|_, value| matches!(value, GqlValue::Map(_)));
                let statement = CompiledStatement {
                    ast,
                    bound_maps: parameters,
                };
                // SAFETY: Transfer ownership to the caller's independent output slot.
                unsafe { bound.write(Box::into_raw(Box::new(statement))) };
                Status::Ok
            }
            Err(error) => error.send(diagnostic),
        }
    }))
    .unwrap_or(Status::EnginePanicked)
}

/// # Safety
/// Keep the text readable and output slots writable and independent until the
/// export returns. The diagnostic is borrowed only while the receiver runs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_gql_compile(
    text: ByteView,
    statement: *mut *mut CompiledStatement,
    kind: *mut u8,
    diagnostic: Option<DiagnosticReceiver>,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The export and helper have the same buffer requirements.
    unsafe { compile(text, statement, kind, diagnostic, gql::parse_statement) }
}

/// # Safety
/// The text and independent output slots must remain valid for the call.
/// The diagnostic is borrowed while the receiver runs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_gql_parse_query(
    text: ByteView,
    statement: *mut *mut CompiledStatement,
    kind: *mut u8,
    diagnostic: Option<DiagnosticReceiver>,
) -> Status {
    crate::error_details::clear();
    // SAFETY: The export and helper have the same buffer requirements.
    unsafe {
        compile(text, statement, kind, diagnostic, |text| {
            gql::parse(text).map(GqlStatement::Query)
        })
    }
}

unsafe fn compile(
    text: ByteView,
    statement: *mut *mut CompiledStatement,
    kind: *mut u8,
    diagnostic: Option<DiagnosticReceiver>,
    parse: fn(&str) -> ermya_graph::Result<GqlStatement>,
) -> Status {
    let Some(diagnostic) = diagnostic else {
        return Status::InvalidArgument;
    };
    if statement.is_null() || !statement.is_aligned() || kind.is_null() {
        return Status::InvalidArgument;
    }

    // SAFETY: The caller guarantees a writable, aligned output slot.
    unsafe { statement.write(ptr::null_mut()) };
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: The caller guarantees readable input text.
        let text = match unsafe { text.bytes() }.and_then(utf8) {
            Ok(text) => text,
            Err(status) => return status,
        };
        let parsed = match parse(text) {
            Ok(parsed) => parsed,
            Err(error) => return Failure::from(error).send(diagnostic),
        };
        let code = match &parsed {
            GqlStatement::Query(_) => 1,
            GqlStatement::Mutation(_) => 2,
            GqlStatement::Pipeline(_) => 3,
            GqlStatement::ConstReturn(_) => 4,
            GqlStatement::Call(_) => 5,
            GqlStatement::Ddl(_) => 6,
            GqlStatement::Admin(_) => 7,
        };
        // SAFETY: The caller supplied independent, writable output slots.
        unsafe {
            kind.write(code);
            statement.write(Box::into_raw(Box::new(CompiledStatement::new(parsed))));
        }
        Status::Ok
    }))
    .unwrap_or(Status::EnginePanicked)
}

/// # Safety
/// Release an owned, idle compiled handle exactly once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_gql_free(statement: *mut CompiledStatement) {
    if !statement.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            // SAFETY: The caller transfers the live allocation back exactly once.
            drop(unsafe { Box::from_raw(statement) });
        }));
    }
}

/// # Safety
/// Keep both handles and the nested input buffers live until the call returns.
/// Receivers may borrow rows and statistics only for the duration of a callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_gql_execute(
    graph: *const GraphHandle,
    statement: *const CompiledStatement,
    input: ExecutionInput,
    row: Option<RowReceiver>,
    stats: Option<StatsReceiver>,
    diagnostic: Option<DiagnosticReceiver>,
) -> Status {
    crate::error_details::clear();
    let (Some(row), Some(stats), Some(diagnostic)) = (row, stats, diagnostic) else {
        return Status::InvalidArgument;
    };
    // SAFETY: A non-null pointer references a live, immutable compiled handle.
    let Some(statement) = (unsafe { statement.as_ref() }) else {
        return Status::InvalidArgument;
    };
    let mut result = None;
    // SAFETY: The export guarantees the handle and input buffer lifetimes.
    let status = unsafe {
        if is_write(&statement.ast) {
            with_graph(graph, |graph| {
                result = Some(Execution::read(Some(graph), input).and_then(|execution| {
                    write(graph, &statement.ast, &execution.with_bound_maps(statement))
                }));
                Status::Ok
            })
        } else {
            with_read_graph(graph, |graph| {
                result = Some(
                    Execution::read(Some(graph), input)
                        .and_then(|execution| {
                            read(graph, &statement.ast, &execution.with_bound_maps(statement))
                        })
                        .map(|rows| (rows, None)),
                );
                Status::Ok
            })
        }
    };
    match result {
        Some(Ok((rows, summary))) => {
            catch_unwind(AssertUnwindSafe(|| send_rows(rows, summary, row, stats)))
                .unwrap_or(Status::EnginePanicked)
        }
        Some(Err(error)) => error.send(diagnostic),
        None => status,
    }
}

fn is_write(statement: &GqlStatement) -> bool {
    match statement {
        GqlStatement::Mutation(_) => true,
        GqlStatement::Pipeline(pipeline) => {
            !matches!(pipeline.terminal, PipelineTerminal::Return { .. })
        }
        _ => false,
    }
}

/// # Safety
/// Keep both handles and the nested input buffers live throughout the call.
/// Receivers may borrow result data only while they run.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_gql_execute_read(
    graph: *const GraphHandle,
    statement: *const CompiledStatement,
    input: ExecutionInput,
    row: Option<RowReceiver>,
    diagnostic: Option<DiagnosticReceiver>,
) -> Status {
    crate::error_details::clear();
    let (Some(row), Some(diagnostic)) = (row, diagnostic) else {
        return Status::InvalidArgument;
    };
    // SAFETY: A non-null statement is a live immutable compiled handle.
    let Some(statement) = (unsafe { statement.as_ref() }) else {
        return Status::InvalidArgument;
    };
    let mut result = None;
    // SAFETY: The export guarantees the handle and input buffer lifetimes.
    let status = unsafe {
        with_read_graph(graph, |graph| {
            result = Some(Execution::read(Some(graph), input).and_then(|execution| {
                read(graph, &statement.ast, &execution.with_bound_maps(statement))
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

fn read(
    graph: &Graph,
    compiled: &GqlStatement,
    execution: &Execution,
) -> Result<GqlResult, Failure> {
    let statement = execution.bind(compiled)?;
    let view;
    let access: &dyn GraphAccess = if let Some(transaction) = execution.transaction {
        view = gql::TxnReadView::new(graph, transaction);
        &view
    } else {
        graph
    };
    execute_read_only(access, &statement, execution)
}

fn execute_read_only(
    access: &dyn GraphAccess,
    statement: &GqlStatement,
    execution: &Execution,
) -> Result<GqlResult, Failure> {
    if is_write(statement) {
        return Err(Failure::from(Error::GqlUnsupported(
            "statement requires write access".into(),
        )));
    }
    let result = match statement {
        GqlStatement::ConstReturn(query) => {
            gql::execute_const_return(access, query, execution.max_rows, execution.deadline)
        }
        GqlStatement::Query(query) => {
            gql::execute_with_deadline(access, query, execution.max_rows, execution.deadline)
        }
        GqlStatement::Pipeline(query) => gql::execute_pipeline_with_deadline(
            access,
            query,
            execution.max_rows,
            execution.deadline,
        ),
        _ => Err(Error::GqlUnsupported(
            "statement requires a host handler".into(),
        )),
    };
    result.map_err(Failure::from)
}

fn write(
    graph: &mut Graph,
    compiled: &GqlStatement,
    execution: &Execution,
) -> Result<(GqlResult, Option<GqlMutationResult>), Failure> {
    let statement = execution.bind(compiled)?;
    let txn = execution.transaction;
    let (rows, stats) = match &statement {
        GqlStatement::Pipeline(_) => (
            Vec::new(),
            gql::execute_pipeline_mutation(graph, &statement, txn)?,
        ),
        GqlStatement::Mutation(mutation) if mutation.unwind_clause.is_some() => (
            Vec::new(),
            gql::execute_unwind_mutation(graph, mutation, execution.deadline, txn)?,
        ),
        GqlStatement::Mutation(mutation) => {
            if let Some(clause) = &mutation.match_clause {
                let view;
                let access: &dyn GraphAccess = if let Some(txn) = txn {
                    view = gql::TxnReadView::new(graph, txn);
                    &view
                } else {
                    &*graph
                };
                let rows = gql::compile_match_rows_for_mutation(
                    access,
                    clause,
                    mutation.where_clause.as_ref(),
                    execution.deadline,
                )?;
                gql::apply_match_mutation_body(graph, mutation, &rows, &execution.params, txn)?
            } else if let MutationClause::Merge(merge) = &mutation.mutation {
                gql::execute_bare_merge(graph, merge, &execution.params, txn)?
            } else {
                gql::execute_bare_mutation(graph, mutation, &execution.params, txn)?
            }
        }
        _ => {
            return Err(Failure::from(Error::GqlUnsupported(
                "statement is not a mutation".into(),
            )));
        }
    };
    Ok((rows, Some(stats)))
}

fn send_rows(
    rows: GqlResult,
    stats: Option<GqlMutationResult>,
    row: RowReceiver,
    summary: StatsReceiver,
) -> Status {
    let status = send_query_rows(rows, row);
    if !matches!(status, Status::Ok) {
        return status;
    }
    if let Some(stats) = stats {
        let stats = MutationStats {
            nodes_created: stats.nodes_created,
            edges_created: stats.edges_created,
            nodes_deleted: stats.nodes_deleted,
            edges_deleted: stats.edges_deleted,
            properties_set: stats.properties_set,
            labels_added: stats.labels_added,
            elements_changed: stats.elements_changed,
        };
        if summary(&stats) != 0 {
            return Status::CallbackFailed;
        }
    }
    Status::Ok
}

fn send_query_rows(rows: GqlResult, row: RowReceiver) -> Status {
    for values in rows {
        let mut storage = RowViews::default();
        let views = match storage.encode(&values) {
            Ok(views) => views,
            Err(status) => return status,
        };
        if row(views.as_ptr(), views.len()) != 0 {
            return Status::CallbackFailed;
        }
    }
    Status::Ok
}

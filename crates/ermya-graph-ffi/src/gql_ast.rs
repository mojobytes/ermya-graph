// SPDX-License-Identifier: MIT

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;

use ermya_graph::gql::{self, Expr, GqlStatement, GqlValue};

use crate::{
    GraphHandle, Status,
    entities::receive_output,
    gql::CompiledStatement,
    gql_values::{RowViews, ValueView},
    property::{PropertyView, read_slice},
    with_read_graph,
};

mod bindings;
mod codec;
use bindings::BindingsView;
pub(crate) use codec::Ast;

type AstReceiver = extern "C" fn(*const ValueView) -> u32;
type PropertiesReceiver = extern "C" fn(*const PropertyView, usize) -> u32;

/// # Safety
/// Keep the compiled handle live throughout this call. Data passed to the
/// receiver is borrowed only until it returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_gql_statement_ast(
    compiled: *const CompiledStatement,
    kind: u8,
    receive: Option<AstReceiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    // SAFETY: The export requires a live immutable compiled handle.
    let Some(compiled) = (unsafe { compiled.as_ref() }) else {
        return Status::InvalidArgument;
    };
    catch_unwind(AssertUnwindSafe(|| {
        let value = match (kind, &compiled.ast) {
            (1, GqlStatement::Query(ast)) => ast.encode(),
            (2, GqlStatement::Mutation(ast)) => ast.encode(),
            (3, GqlStatement::Pipeline(ast)) => ast.encode(),
            (4, GqlStatement::ConstReturn(ast)) => ast.encode(),
            (5, GqlStatement::Call(ast)) => ast.encode(),
            (6, GqlStatement::Ddl(ast)) => ast.encode(),
            (7, GqlStatement::Admin(ast)) => ast.encode(),
            (1..=7, _) => return Status::Ok,
            _ => return Status::InvalidArgument,
        };
        match value {
            Ok(value) => send_value(&value, receive),
            Err(status) => status,
        }
    }))
    .unwrap_or(Status::EnginePanicked)
}

/// # Safety
/// Keep the input tree and all nested buffers readable. The output slot must
/// be independent and writable throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_gql_statement_from_ast(
    value: *const ValueView,
    kind: u8,
    compiled: *mut *mut CompiledStatement,
) -> Status {
    crate::error_details::clear();
    if compiled.is_null() || !compiled.is_aligned() {
        return Status::InvalidArgument;
    }
    // SAFETY: The caller guarantees a writable aligned output slot.
    unsafe { compiled.write(ptr::null_mut()) };
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: The export guarantees a readable tree and nested buffers.
        let result = unsafe { read_ast_input(value) }.and_then(|value| match kind {
            1 => Ast::decode(value).map(GqlStatement::Query),
            2 => Ast::decode(value).map(GqlStatement::Mutation),
            3 => Ast::decode(value).map(GqlStatement::Pipeline),
            4 => Ast::decode(value).map(GqlStatement::ConstReturn),
            5 => Ast::decode(value).map(GqlStatement::Call),
            6 => Ast::decode(value).map(GqlStatement::Ddl),
            7 => Ast::decode(value).map(GqlStatement::Admin),
            _ => Err(Status::InvalidArgument),
        });
        match result {
            Ok(statement) => {
                // SAFETY: Transfer ownership into the caller's writable output slot.
                unsafe {
                    compiled.write(Box::into_raw(Box::new(CompiledStatement::new(statement))))
                };
                Status::Ok
            }
            Err(status) => status,
        }
    }))
    .unwrap_or(Status::EnginePanicked)
}

/// # Safety
/// Keep the graph and input tree valid throughout this call. The receiver
/// may borrow the result only while it runs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_gql_execute_expr(
    graph: *const GraphHandle,
    expression: *const ValueView,
    bindings: BindingsView,
    receive: Option<AstReceiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    let mut result = None;
    // SAFETY: The caller guarantees the handle and input tree lifetimes.
    let status = unsafe {
        with_read_graph(graph, |graph| {
            let mut expression = match read_ast_input(expression).and_then(Expr::decode) {
                Ok(expression) => expression,
                Err(status) => return status,
            };
            if let Err(error) = gql::ffi_ast::validate_expr(&mut expression) {
                return crate::error_details::parameter(error);
            }
            let bindings = match bindings.read() {
                Ok(bindings) => bindings,
                Err(status) => return status,
            };
            result = Some(gql::execute_expr(&expression, &bindings, graph));
            Status::Ok
        })
    };
    match result {
        Some(value) => catch_unwind(AssertUnwindSafe(|| send_value(&value, receive)))
            .unwrap_or(Status::EnginePanicked),
        None => status,
    }
}

pub(crate) unsafe fn read_ast_input(value: *const ValueView) -> Result<GqlValue, Status> {
    // SAFETY: The caller guarantees the input tree and nested buffer lifetimes.
    unsafe { read_slice(value, 1)?[0].decode(0) }
}

pub(crate) fn send_value(value: &GqlValue, receive: AstReceiver) -> Status {
    let mut storage = RowViews::default();
    match storage.value(value, 0) {
        Ok(view) if receive(&view) == 0 => Status::Ok,
        Ok(_) => Status::CallbackFailed,
        Err(status) => status,
    }
}

/// # Safety
/// Keep the graph and input buffers live for this call. The receiver may
/// borrow the returned property views only until it returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_gql_resolve_create_props(
    graph: *const GraphHandle,
    properties: *const ValueView,
    bindings: BindingsView,
    unwind: *const ValueView,
    receive: Option<PropertiesReceiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    // SAFETY: The export guarantees readable input buffers and handle lifetimes.
    unsafe {
        receive_output(
            graph,
            |graph| {
                let mut properties = Vec::<(String, Expr)>::decode(read_ast_input(properties)?)?;
                for (_, expression) in &mut properties {
                    gql::ffi_ast::validate_expr(expression)
                        .map_err(crate::error_details::parameter)?;
                }
                let bindings = bindings.read()?;
                let unwind = unwind_binding(read_ast_input(unwind)?)?;
                Ok(gql::resolve_create_props(
                    &properties,
                    &bindings,
                    graph,
                    unwind.as_ref().map(|(name, value)| (name.as_str(), value)),
                ))
            },
            |properties| {
                let views: Vec<_> = properties
                    .iter()
                    .map(|(key, value)| PropertyView::borrow(key, value))
                    .collect();
                receive(views.as_ptr(), views.len())
            },
        )
    }
}

fn unwind_binding(value: GqlValue) -> Result<Option<(String, GqlValue)>, Status> {
    match value {
        GqlValue::Null => Ok(None),
        GqlValue::List(items) => {
            let [GqlValue::Str(name), value] =
                <[GqlValue; 2]>::try_from(items).map_err(|_| Status::InvalidArgument)?
            else {
                return Err(Status::InvalidArgument);
            };
            Ok(Some((name, value)))
        }
        _ => Err(Status::InvalidArgument),
    }
}

/// # Safety
/// Keep the input tree valid throughout this call. The receiver may borrow
/// the result only while it runs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_gql_expr_surface_name(
    expression: *const ValueView,
    receive: Option<AstReceiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: The export guarantees readable AST data and nested buffers.
        match unsafe { read_ast_input(expression) }.and_then(Expr::decode) {
            Ok(expression) => {
                send_value(&GqlValue::Str(gql::expr_surface_name(&expression)), receive)
            }
            Err(status) => status,
        }
    }))
    .unwrap_or(Status::EnginePanicked)
}

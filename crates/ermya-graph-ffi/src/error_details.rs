// SPDX-License-Identifier: MIT

use std::{
    cell::RefCell,
    panic::{AssertUnwindSafe, catch_unwind},
};

use ermya_graph::{BatchLimitKind, Error, gql::param_substitution::ParamError};

use crate::{Status, property::ByteView};

thread_local! {
    static LAST: RefCell<Option<(Status, Fault)>> = const { RefCell::new(None) };
}

pub(crate) fn clear() {
    LAST.with(|last| last.borrow_mut().take());
}

pub(crate) fn remember(status: Status, error: Error) {
    LAST.with(|last| last.replace(Some((status, Fault::Engine(error)))));
}

enum Fault {
    Engine(Error),
    Parameter(ParamError),
}

pub(crate) fn parameter(error: ParamError) -> Status {
    LAST.with(|last| last.replace(Some((Status::GqlParameterError, Fault::Parameter(error)))));
    Status::GqlParameterError
}

fn parameter_detail(error: &ParamError) -> (u16, Vec<(&'static str, Field<'_>)>) {
    match error {
        ParamError::MissingParameter(name) => (37, vec![("name", Field::Text(name))]),
        ParamError::MissingPositionalParameter(index) => {
            (38, vec![("index", Field::Unsigned(u64::from(*index)))])
        }
        ParamError::UnsupportedParamValue { name, got } => (
            39,
            vec![("name", Field::Text(name)), ("got", Field::Text(got))],
        ),
    }
}

type ErrorReceiver = extern "C" fn(u16, ByteView) -> u32;
type FieldReceiver = extern "C" fn(ByteView, u8, u64, ByteView) -> u32;

enum Field<'a> {
    Text(&'a str),
    Unsigned(u64),
    Signed(i64),
    BatchLimit(BatchLimitKind),
}

fn detail(error: &Error) -> (u16, Vec<(&'static str, Field<'_>)>) {
    use Field::{BatchLimit, Signed, Text, Unsigned};
    match error {
        Error::PrivateStorage(message) => (1, vec![("message", Text(message))]),
        Error::SecondaryIndex(message) => (2, vec![("message", Text(message))]),
        Error::WriteConflict => (3, vec![]),
        Error::NodeNotFound(id) => (4, vec![("node_id", Unsigned(id.as_u64()))]),
        Error::EdgeNotFound(id) => (5, vec![("edge_id", Unsigned(id.as_u64()))]),
        Error::InvalidEntityUpdate(reason) => (6, vec![("reason", Text(reason))]),
        Error::Io(error) => (
            7,
            error
                .raw_os_error()
                .map(|value| vec![("os_error", Signed(i64::from(value)))])
                .unwrap_or_default(),
        ),
        Error::CorruptPage {
            file,
            page_id,
            reason,
        } => (
            8,
            vec![
                ("file", Text(file)),
                ("page_id", Unsigned(u64::from(*page_id))),
                ("reason", Text(reason)),
            ],
        ),
        Error::ChecksumMismatch {
            file,
            page_id,
            expected,
            actual,
        } => (
            9,
            vec![
                ("file", Text(file)),
                ("page_id", Unsigned(u64::from(*page_id))),
                ("expected", Unsigned(u64::from(*expected))),
                ("actual", Unsigned(u64::from(*actual))),
            ],
        ),
        Error::MissingPropertyBlob {
            entity_kind,
            entity_id,
            page_id,
        } => (
            10,
            vec![
                ("entity_kind", Text(entity_kind)),
                ("entity_id", Unsigned(*entity_id)),
                ("page_id", Unsigned(u64::from(*page_id))),
            ],
        ),
        Error::BufferPoolExhausted => (11, vec![]),
        Error::IncompatibleVersion { found, expected } => (
            12,
            vec![
                ("found", Unsigned(u64::from(*found))),
                ("expected", Unsigned(u64::from(*expected))),
            ],
        ),
        Error::InvalidMagic(file) => (13, vec![("file", Text(file))]),
        Error::NotPersisted => (14, vec![]),
        Error::DirtyStore => (15, vec![]),
        Error::RecordTooLarge { size } => (16, vec![("size", Unsigned(*size as u64))]),
        Error::InvalidStringRef(offset) => (17, vec![("offset", Unsigned(u64::from(*offset)))]),
        Error::CorruptIndex(reason) => (18, vec![("reason", Text(reason))]),
        Error::WalCorrupt(reason) => (19, vec![("reason", Text(reason))]),
        Error::PatternVariableNotFound(variable) => (20, vec![("variable", Text(variable))]),
        Error::InvalidPattern(reason) => (21, vec![("reason", Text(reason))]),
        Error::GqlSyntaxError { line, col, message } => (
            22,
            vec![
                ("line", Unsigned(u64::from(*line))),
                ("col", Unsigned(u64::from(*col))),
                ("message", Text(message)),
            ],
        ),
        Error::GqlUnsupported(message) => (23, vec![("message", Text(message))]),
        Error::GqlCompileError(message) => (24, vec![("message", Text(message))]),
        Error::GqlMutationError(message) => (25, vec![("message", Text(message))]),
        Error::DeleteConnectedNode {
            node,
            relationships,
        } => (
            26,
            vec![
                ("node", Unsigned(node.as_u64())),
                ("relationships", Unsigned(*relationships as u64)),
            ],
        ),
        Error::QuotaExceeded {
            path,
            limit_bytes,
            current_bytes,
        } => (
            27,
            vec![
                ("path", Text(path)),
                ("limit_bytes", Unsigned(*limit_bytes)),
                ("current_bytes", Unsigned(*current_bytes)),
            ],
        ),
        Error::ConstraintViolation { label, prop, value } => (
            28,
            vec![
                ("label", Text(label)),
                ("prop", Text(prop)),
                ("value", Text(value)),
            ],
        ),
        Error::InvalidCompositeKey => (29, vec![]),
        Error::ConstraintActivationPending(reason) => (30, vec![("reason", Text(reason))]),
        Error::Backup(message) => (31, vec![("message", Text(message))]),
        Error::MvccNotEnabled => (32, vec![]),
        Error::TxnNotActive(id) => (33, vec![("txn_id", Unsigned(*id))]),
        Error::TxnMemoryCapExceeded {
            txn_id,
            used_bytes,
            cap_bytes,
        } => (
            34,
            vec![
                ("txn_id", Unsigned(*txn_id)),
                ("used_bytes", Unsigned(*used_bytes)),
                ("cap_bytes", Unsigned(*cap_bytes)),
            ],
        ),
        Error::AppendOnlyLabelInTxn { label } => (35, vec![("label", Text(label))]),
        Error::BatchLimitExceeded {
            kind,
            current,
            limit,
        } => (
            36,
            vec![
                ("kind", BatchLimit(*kind)),
                ("current", Unsigned(*current)),
                ("limit", Unsigned(*limit)),
            ],
        ),
    }
}

/// # Safety
/// Keep the receivers live for this call. Copy diagnostics and fields before
/// the receiving callback returns. Call on the thread that received the status.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_take_last_error(
    status: u32,
    receive: Option<ErrorReceiver>,
    field: Option<FieldReceiver>,
) -> Status {
    let (Some(receive), Some(field)) = (receive, field) else {
        return Status::InvalidArgument;
    };
    catch_unwind(AssertUnwindSafe(|| {
        let Some((recorded, error)) = LAST.with(|last| last.borrow_mut().take()) else {
            return Status::Ok;
        };
        if recorded as u32 != status {
            return Status::Ok;
        }
        let ((kind, fields), message) = match &error {
            Fault::Engine(error) => (detail(error), error.to_string()),
            Fault::Parameter(error) => (parameter_detail(error), error.to_string()),
        };
        let bytes = |text: &str| ByteView::from_bytes(text.as_bytes());
        if receive(kind, bytes(&message)) != 0 {
            return Status::CallbackFailed;
        }
        for (name, value) in fields {
            let (tag, number, text) = match value {
                Field::Text(text) => (0, 0, text),
                Field::Unsigned(value) => (1, value, ""),
                Field::Signed(value) => (2, u64::from_ne_bytes(value.to_ne_bytes()), ""),
                Field::BatchLimit(BatchLimitKind::Operations) => (3, 0, ""),
                Field::BatchLimit(BatchLimitKind::Bytes) => (3, 1, ""),
            };
            if field(bytes(name), tag, number, bytes(text)) != 0 {
                return Status::CallbackFailed;
            }
        }
        Status::Ok
    }))
    .unwrap_or(Status::EnginePanicked)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ermya_graph::NodeId;

    type RawField = (String, u8, u64, String);

    #[derive(Default)]
    struct Capture {
        kind: Option<u16>,
        fields: Vec<RawField>,
    }

    thread_local! {
        static CAPTURE: RefCell<Capture> = RefCell::new(Capture::default());
    }

    extern "C" fn receive(kind: u16, _message: ByteView) -> u32 {
        CAPTURE.with_borrow_mut(|capture| capture.kind = Some(kind));
        0
    }

    extern "C" fn field(name: ByteView, tag: u8, number: u64, text: ByteView) -> u32 {
        // SAFETY: The pointers come from the diagnostic export and stay valid
        // during the callback. Copy before returning.
        let (Ok(name), Ok(text)) = (unsafe { (name.bytes(), text.bytes()) }) else {
            return 1;
        };
        let (Ok(name), Ok(text)) = (std::str::from_utf8(name), std::str::from_utf8(text)) else {
            return 1;
        };
        CAPTURE.with_borrow_mut(|capture| {
            capture.fields.push((name.into(), tag, number, text.into()));
        });
        0
    }

    fn take(status: Status) -> Capture {
        // SAFETY: Static receivers copy the diagnostic within their call.
        assert!(matches!(
            unsafe { ermya_take_last_error(status as u32, Some(receive), Some(field)) },
            Status::Ok
        ));
        CAPTURE.with_borrow_mut(std::mem::take)
    }

    #[test]
    fn diagnostic_is_thread_local_and_consumed_once() {
        remember(
            Status::NodeNotFound,
            Error::NodeNotFound(NodeId::from_raw(u64::MAX)),
        );
        std::thread::spawn(|| {
            assert!(take(Status::NodeNotFound).kind.is_none());
            remember(
                Status::EngineError,
                Error::Io(std::io::Error::from_raw_os_error(-17)),
            );
            let captured = take(Status::EngineError);
            assert_eq!(captured.kind, Some(7));
            assert_eq!(
                captured.fields,
                [("os_error".into(), 2, (-17_i64) as u64, "".into())]
            );
        })
        .join()
        .unwrap();
        let captured = take(Status::NodeNotFound);
        assert_eq!(captured.kind, Some(4));
        assert_eq!(
            captured.fields,
            [("node_id".into(), 1, u64::MAX, "".into())]
        );
        assert!(take(Status::NodeNotFound).kind.is_none());
    }

    #[test]
    fn unrelated_export_clears_diagnostic_before_returning() {
        remember(Status::EngineError, Error::RecordTooLarge { size: 40 });
        let captured = take(Status::EngineError);
        assert_eq!(captured.kind, Some(16));
        assert_eq!(captured.fields, [("size".into(), 1, 40, "".into())]);

        remember(Status::EngineError, Error::RecordTooLarge { size: 40 });
        let graph = crate::ermya_graph_new();
        assert!(!graph.is_null());
        assert!(take(Status::EngineError).kind.is_none());
        // SAFETY: Transfer ownership of the live graph once.
        unsafe { crate::ermya_graph_free(graph) };
    }

    #[test]
    fn diagnostic_payloads_for_errors_without_public_fault_controls() {
        let cases = [
            (Error::DirtyStore, 15, vec![]),
            (Error::BufferPoolExhausted, 11, vec![]),
            (
                Error::MissingPropertyBlob {
                    entity_kind: "edge",
                    entity_id: u64::MAX,
                    page_id: 17,
                },
                10,
                vec![
                    ("entity_kind".into(), 0, 0, "edge".into()),
                    ("entity_id".into(), 1, u64::MAX, "".into()),
                    ("page_id".into(), 1, 17, "".into()),
                ],
            ),
            (
                Error::InvalidStringRef(u32::MAX),
                17,
                vec![("offset".into(), 1, u64::from(u32::MAX), "".into())],
            ),
            (
                Error::WalCorrupt("bad record"),
                19,
                vec![("reason".into(), 0, 0, "bad record".into())],
            ),
        ];
        for (error, kind, fields) in cases {
            let status = crate::entities::entity_error(error);
            let captured = take(status);
            assert_eq!(captured.kind, Some(kind));
            assert_eq!(captured.fields, fields);
        }
    }
}

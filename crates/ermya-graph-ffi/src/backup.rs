// SPDX-License-Identifier: MIT

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
};

use ermya_graph::{
    Error,
    backup::{self, ReconcileOutcome, RestoreError},
};

use crate::{
    Status,
    property::{ByteView, utf8},
};

type BackupReceiver = extern "C" fn(u8, ByteView) -> u32;

/// # Safety
/// Keep the input buffers live and readable for this call. The receiver may
/// borrow the path or diagnostic only until it returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ermya_backup(
    operation: u8,
    first: ByteView,
    second: ByteView,
    receive: Option<BackupReceiver>,
) -> Status {
    crate::error_details::clear();
    let Some(receive) = receive else {
        return Status::InvalidArgument;
    };
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: The export guarantees readable UTF-8 input buffers.
        let (first, second) = unsafe {
            match (first.bytes().and_then(utf8), second.bytes().and_then(utf8)) {
                (Ok(first), Ok(second)) => (first, second),
                (Err(status), _) | (_, Err(status)) => return status,
            }
        };
        let report_error = |status, message: &str| {
            if receive(0, ByteView::from_bytes(message.as_bytes())) == 0 {
                status
            } else {
                Status::CallbackFailed
            }
        };
        let report_engine_error = |status, error: Error| {
            let message = error.to_string();
            crate::error_details::remember(status, error);
            report_error(status, &message)
        };
        let first_path = Path::new(first);
        let second_path = Path::new(second);
        match operation {
            0 => backup::validate_db_name(first),
            1 => {
                return match backup::validate_path_under(first_path, second_path) {
                    Ok(path) => {
                        let Some(path) = path.to_str() else {
                            return Status::InvalidUtf8;
                        };
                        if receive(0, ByteView::from_bytes(path.as_bytes())) == 0 {
                            Status::Ok
                        } else {
                            Status::CallbackFailed
                        }
                    }
                    Err(error) => report_engine_error(Status::BackupError, error),
                };
            }
            2 => backup::copy_db_files_atomic(first_path, second_path),
            3 => {
                return match backup::restore_db_files_atomic(first_path, second_path) {
                    Ok(()) => Status::Ok,
                    Err(error) => {
                        let status = restore_status(&error);
                        match error {
                            RestoreError::CopyFailed(error) => report_engine_error(status, error),
                            RestoreError::SourceInvalid(message)
                            | RestoreError::ValidationFailed(message)
                            | RestoreError::RollbackFailed(message) => {
                                report_error(status, &message)
                            }
                        }
                    }
                };
            }
            4 => {
                return match backup::reconcile_restore_artifacts(first_path) {
                    Ok(outcome) => {
                        let code = match outcome {
                            ReconcileOutcome::Clean => 0,
                            ReconcileOutcome::RolledBackFromBackup => 1,
                            ReconcileOutcome::RemovedResidual => 2,
                        };
                        if receive(code, ByteView::from_bytes(&[])) == 0 {
                            Status::Ok
                        } else {
                            Status::CallbackFailed
                        }
                    }
                    Err(error) => report_engine_error(Status::BackupError, error),
                };
            }
            _ => return Status::InvalidArgument,
        }
        .map_or_else(
            |error| report_engine_error(Status::BackupError, error),
            |()| Status::Ok,
        )
    }))
    .unwrap_or(Status::EnginePanicked)
}

fn restore_status(error: &RestoreError) -> Status {
    match error {
        RestoreError::SourceInvalid(_) => Status::RestoreSourceInvalid,
        RestoreError::CopyFailed(_) => Status::RestoreCopyFailed,
        RestoreError::ValidationFailed(_) => Status::RestoreValidationFailed,
        RestoreError::RollbackFailed(_) => Status::RestoreRollbackFailed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rollback_failure_keeps_its_distinct_status() {
        let error = RestoreError::RollbackFailed("source and backup unavailable".into());
        assert_eq!(restore_status(&error) as u32, 27);
    }
}

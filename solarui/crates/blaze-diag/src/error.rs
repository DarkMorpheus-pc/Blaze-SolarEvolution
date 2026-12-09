//! Error types and stable CLI exit codes for `blaze-diag` and `blaze-doctor`.

use std::io;

use thiserror::Error;

pub const EXIT_OK: i32 = 0;
pub const EXIT_FINDINGS_FAIL: i32 = 1;
pub const EXIT_USAGE_OR_VALIDATION: i32 = 2;
pub const EXIT_PERMISSION_DENIED: i32 = 3;
pub const EXIT_AUDIT_TAMPER_OR_ROLLBACK_ERR: i32 = 4;

/// Errors returned by deterministic diagnostics, Polkit gating, audit logging, and remediation.
#[derive(Debug, Error)]
pub enum DoctorError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),

    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("validation error: {0}")]
    Validation(String),

    #[error("unknown check id: {0}")]
    UnknownCheckId(String),

    #[error("unknown operation id: {0}")]
    UnknownOperationId(String),

    #[error("check '{0}' does not provide a safe deterministic autofix")]
    NotSafeAutofix(String),

    #[error("permission denied: {0}")]
    PermissionDenied(String),

    #[error("audit integrity verification failed: {0}")]
    AuditIntegrity(String),

    #[error("remediation failed for {check_id} (rolled_back={rolled_back}): {reason}")]
    RemediationFailed {
        check_id: String,
        reason: String,
        rolled_back: bool,
    },
}

impl DoctorError {
    /// Maps the error into a deterministic CLI exit status code.
    pub fn exit_code(&self) -> i32 {
        match self {
            Self::Validation(_) | Self::UnknownCheckId(_) | Self::UnknownOperationId(_) | Self::NotSafeAutofix(_) => {
                EXIT_USAGE_OR_VALIDATION
            }
            Self::PermissionDenied(_) => EXIT_PERMISSION_DENIED,
            Self::AuditIntegrity(_) | Self::RemediationFailed { .. } => EXIT_AUDIT_TAMPER_OR_ROLLBACK_ERR,
            Self::Io(_) | Self::Json(_) => EXIT_FINDINGS_FAIL,
        }
    }
}

//! Error definitions and process exit codes for `blaze-config-migrate`.

use std::io;

use thiserror::Error;

pub const EXIT_OK: i32 = 0;
pub const EXIT_DOMAIN_ERR: i32 = 1;
pub const EXIT_USAGE: i32 = 2;
pub const EXIT_PERMISSION_DENIED: i32 = 3;
pub const EXIT_AUDIT_TAMPERED: i32 = 4;

#[derive(Debug, Error)]
pub enum MigrateError {
    #[error("permission denied: {0}")]
    PermissionDenied(String),

    #[error("audit event chain verification failed: {0}")]
    AuditTampered(String),

    #[error("invalid path or unsafe symlink: {0}")]
    UnsafePath(String),

    #[error("invalid migration argument or state: {0}")]
    InvalidInput(String),

    #[error("backup integrity verification failed: {0}")]
    BackupIntegrity(String),

    #[error("I/O error: {0}")]
    Io(#[from] io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

impl MigrateError {
    pub fn exit_code(&self) -> i32 {
        match self {
            Self::PermissionDenied(_) => EXIT_PERMISSION_DENIED,
            Self::AuditTampered(_) => EXIT_AUDIT_TAMPERED,
            _ => EXIT_DOMAIN_ERR,
        }
    }
}

//! Error types for the BlazeOS generation registry.

use std::path::PathBuf;
use thiserror::Error;

use crate::manifest::GenerationStatus;

/// Exit code used when a non-root caller attempts to mutate the system registry root.
pub const EXIT_PERMISSION_DENIED: i32 = 77;

/// Errors returned by generation registry operations.
#[derive(Debug, Error)]
pub enum RegistryError {
    /// Input or persisted data failed schema/invariant validation.
    #[error("validation error: {0}")]
    Validation(String),

    /// A persisted JSON file could not be parsed and was quarantined.
    #[error("corrupt registry file {path} (quarantined to {quarantined_to}): {message}")]
    CorruptFile {
        path: PathBuf,
        quarantined_to: PathBuf,
        message: String,
    },

    /// Requested generation or store metadata was not found.
    #[error("generation or registry item not found: {0}")]
    NotFound(String),

    /// Attempted to create a generation ID that already exists.
    #[error("generation already exists: {0}")]
    AlreadyExists(String),

    /// Attempted an illegal generation state transition.
    #[error("forbidden status transition from {from} to {to}")]
    InvalidTransition {
        from: GenerationStatus,
        to: GenerationStatus,
    },

    /// Non-root caller attempted to mutate the privileged system generation root.
    #[error("root privileges required to mutate system registry at {0}")]
    PermissionDenied(PathBuf),

    /// Verification of the hash-chained `events.jsonl` log failed.
    #[error("event chain broken at line {line} (seq {seq}): {reason}")]
    EventChainBroken {
        line: usize,
        seq: u64,
        reason: String,
    },

    /// System SHA-256 helper (`/usr/bin/sha256sum`) invocation failed.
    #[error("sha256sum helper failed: {0}")]
    HashToolFailure(String),

    /// Underlying filesystem I/O failure.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

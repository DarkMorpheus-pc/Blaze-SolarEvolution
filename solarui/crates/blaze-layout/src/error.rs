//! Error types and exit codes for BlazeOS persistent state layout (`blaze-layout`).

use std::path::PathBuf;
use thiserror::Error;

/// Success exit code.
pub const EXIT_OK: i32 = 0;
/// Generic domain, verification, or I/O failure exit code.
pub const EXIT_DOMAIN_ERR: i32 = 1;
/// CLI usage / invalid arguments exit code.
pub const EXIT_USAGE: i32 = 2;
/// Root filesystem is not Btrfs (strict preflight without `--allow-unsupported-fs`).
pub const EXIT_UNSUPPORTED_FS: i32 = 3;
/// Blocking `/etc` vs `/var/lib` persistent-data compatibility drift detected.
pub const EXIT_COMPAT_DRIFT: i32 = 4;
/// Non-root caller attempted to mutate live system `/`.
pub const EXIT_PERMISSION_DENIED: i32 = 77;

/// Errors returned by persistent state layout inspection, migration, and revert operations.
#[derive(Debug, Error)]
pub enum LayoutError {
    /// Target root filesystem is not Btrfs.
    #[error("unsupported root filesystem '{0}' (requires btrfs)")]
    UnsupportedFilesystem(String),

    /// Insufficient Btrfs data or metadata space for safe migration.
    #[error("insufficient Btrfs space: {0}")]
    InsufficientSpace(String),

    /// Conflicting unmanaged entry exists in `/etc/fstab`.
    #[error("conflicting /etc/fstab entry for {mount_point}: {reason}")]
    ConflictingFstabEntry { mount_point: String, reason: String },

    /// An unexpected mount or busy sub-mount blocks safe migration.
    #[error("unexpected or busy mount at {mount_point}: {reason}")]
    UnexpectedMountState { mount_point: String, reason: String },

    /// Tree copy verification failed prior to mutating root directory state.
    #[error("copy verification failed between {src} and {dst}: {reason}")]
    VerificationFailed {
        src: PathBuf,
        dst: PathBuf,
        reason: String,
    },

    /// Persistent-data compatibility check failed.
    #[error("persistent-data compatibility drift: {0}")]
    CompatibilityDrift(String),

    /// Invalid input or invariant violation.
    #[error("validation error: {0}")]
    Validation(String),

    /// Non-root caller attempted to mutate live system `/`.
    #[error("root privileges required to mutate system layout at {0}")]
    PermissionDenied(PathBuf),

    /// External system tool invocation failed.
    #[error("command '{cmd}' failed: {reason}")]
    CommandFailed { cmd: String, reason: String },

    /// Error propagated from generation registry.
    #[error("generation registry error: {0}")]
    Registry(#[from] blaze_generations::error::RegistryError),

    /// Underlying filesystem I/O failure.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

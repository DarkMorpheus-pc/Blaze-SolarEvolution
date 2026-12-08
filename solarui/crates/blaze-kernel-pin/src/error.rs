//! Error types and exit codes for Stage 3 kernel pinning, driver gate, and hash-gated dracut.

use std::path::PathBuf;
use thiserror::Error;

/// Success exit code.
pub const EXIT_OK: i32 = 0;
/// Generic domain or I/O failure exit code.
pub const EXIT_DOMAIN_ERR: i32 = 1;
/// CLI usage / argument parsing error exit code.
pub const EXIT_USAGE: i32 = 2;
/// `/boot` free space below required safety margin + new kernel/initramfs budget.
pub const EXIT_BOOT_SPACE_LOW: i32 = 3;
/// Archived kernel or initramfs integrity check failed with no clean donor available.
pub const EXIT_INTEGRITY_MISMATCH: i32 = 4;
/// Critical kernel driver build or Secure Boot MOK verification blocked default kernel promotion.
pub const EXIT_DRIVER_GATE_BLOCKED: i32 = 5;
/// Non-root caller attempted to mutate live `/` or `/boot`.
pub const EXIT_PERMISSION_DENIED: i32 = 77;

/// Errors returned by `blaze_kernel_pin` operations.
#[derive(Debug, Error)]
pub enum PinError {
    /// `/boot` lacks sufficient free space (exact contract refusal message).
    #[error("/boot bölümünde yeterli boş alan yok (Gerekli: {required_mib} MiB, Mevcut: {available_mib} MiB). Eski nesilleri temizlemek için `blaze-gen gc` veya çekirdek sayısını azaltın.")]
    InsufficientBootSpace {
        required_mib: u64,
        available_mib: u64,
        required_bytes: u64,
        available_bytes: u64,
    },

    /// Pinned archive SHA-256 differs from disk and could not be repaired from a clean donor.
    #[error("pinned kernel artifact integrity mismatch for {gen_id} ({artifact}): {reason}")]
    IntegrityMismatch {
        gen_id: String,
        artifact: String,
        reason: String,
    },

    /// Required kernel, initramfs, or donor artifact is missing.
    #[error("missing kernel artifact at {}: {reason}", path.display())]
    ArtifactMissing { path: PathBuf, reason: String },

    /// Critical akmod or Secure Boot / MOK gate rejected switching the default kernel.
    #[error("driver gate blocked kernel {kver}: {reason}")]
    DriverGateBlocked { kver: String, reason: String },

    /// Validation or invariant violation.
    #[error("validation error: {0}")]
    Validation(String),

    /// Caller lacks root privileges on live system `/boot` or `/`.
    #[error("root privileges required to mutate system kernel artifacts under {}", .0.display())]
    PermissionDenied(PathBuf),

    /// External helper tool failure.
    #[error("command '{cmd}' failed: {reason}")]
    CommandFailed { cmd: String, reason: String },

    /// Error propagated from generation registry.
    #[error("generation registry error: {0}")]
    Registry(#[from] blaze_generations::error::RegistryError),

    /// Underlying filesystem I/O failure.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

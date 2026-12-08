//! Error types and deterministic exit codes for BlazeOS boot state machine (`blaze-boot-state`).

use std::path::PathBuf;

use blaze_generations::error::RegistryError;
use blaze_kernel_pin::error::PinError;
use blaze_layout::error::LayoutError;
use thiserror::Error;

/// Success exit code.
pub const EXIT_OK: i32 = 0;
/// Generic domain, snapshot, or I/O failure exit code.
pub const EXIT_DOMAIN_ERR: i32 = 1;
/// CLI argument or usage error exit code.
pub const EXIT_USAGE: i32 = 2;
/// Btrfs or `/boot` free space below required threshold.
pub const EXIT_SPACE_LOW: i32 = 3;
/// Blocking persistent compatibility drift, corrupt state, or unrepairable integrity error.
pub const EXIT_INTEGRITY_OR_COMPAT: i32 = 4;
/// Kernel / Driver Gate blocked default kernel switch (`akmods` or MOK failure).
pub const EXIT_DRIVER_GATE_BLOCKED: i32 = 5;
/// Root filesystem is not Btrfs (with `--strict-btrfs`).
pub const EXIT_UNSUPPORTED_FS: i32 = 6;
/// Second consecutive failure after rollback or no eligible `GOOD` target (`BERE` armed).
pub const EXIT_BERE_ESCALATION: i32 = 7;
/// Tier 1 System Health (`required.d`) verification failed.
pub const EXIT_HEALTH_CHECK_FAILED: i32 = 8;
/// Non-root caller attempted to mutate live `/` or `/boot`.
pub const EXIT_PERMISSION_DENIED: i32 = 77;

/// Domain errors returned across bootloader adapters, Btrfs swaps, and boot state transactions.
#[derive(Debug, Error)]
pub enum BootStateError {
    /// Insufficient Btrfs data/metadata or `/boot` space (exact Stage 2/3 contract message preserved).
    #[error("{0}")]
    SpaceLow(String),

    /// Persistent compatibility drift or artifact integrity mismatch.
    #[error("{0}")]
    IntegrityOrCompat(String),

    /// Critical kernel driver or MOK check blocked kernel promotion.
    #[error("driver gate blocked kernel {kver}: {reason}")]
    DriverGateBlocked { kver: String, reason: String },

    /// Root filesystem is not Btrfs when strict Btrfs rollback mode was requested.
    #[error("unsupported root filesystem '{0}' (automatic rollback disabled)")]
    UnsupportedFs(String),

    /// Repeated fault during rollback recovery or no valid `GOOD` rollback generation exists.
    #[error("BERE recovery armed: {0}")]
    BereEscalation(String),

    /// Tier 1 System Health (`required.d`) check failed.
    #[error("system health gate failed: {0}")]
    HealthCheckFailed(String),

    /// Non-root caller attempted to mutate live system `/` or `/boot`.
    #[error("root privileges required to mutate boot state under {}", .0.display())]
    PermissionDenied(PathBuf),

    /// Validation or invariant violation.
    #[error("validation error: {0}")]
    Validation(String),

    /// External system tool invocation failed.
    #[error("command '{cmd}' failed: {reason}")]
    CommandFailed { cmd: String, reason: String },

    /// Error propagated from generation registry.
    #[error("generation registry error: {0}")]
    Registry(#[from] RegistryError),

    /// Underlying filesystem I/O failure.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

impl From<LayoutError> for BootStateError {
    fn from(err: LayoutError) -> Self {
        match err {
            LayoutError::InsufficientSpace(msg) => Self::SpaceLow(msg),
            LayoutError::CompatibilityDrift(msg) => Self::IntegrityOrCompat(msg),
            LayoutError::UnsupportedFilesystem(fs) => Self::UnsupportedFs(fs),
            LayoutError::PermissionDenied(p) => Self::PermissionDenied(p),
            LayoutError::Registry(e) => Self::Registry(e),
            LayoutError::Io(e) => Self::Io(e),
            other => Self::Validation(other.to_string()),
        }
    }
}

impl From<PinError> for BootStateError {
    fn from(err: PinError) -> Self {
        match err {
            e @ PinError::InsufficientBootSpace { .. } => Self::SpaceLow(e.to_string()),
            e @ PinError::IntegrityMismatch { .. } => Self::IntegrityOrCompat(e.to_string()),
            PinError::DriverGateBlocked { kver, reason } => {
                Self::DriverGateBlocked { kver, reason }
            }
            PinError::PermissionDenied(p) => Self::PermissionDenied(p),
            PinError::Registry(e) => Self::Registry(e),
            PinError::Io(e) => Self::Io(e),
            PinError::CommandFailed { cmd, reason } => Self::CommandFailed { cmd, reason },
            other => Self::Validation(other.to_string()),
        }
    }
}

impl BootStateError {
    /// Maps domain error into its deterministic CLI exit code.
    pub fn exit_code(&self) -> i32 {
        match self {
            Self::SpaceLow(_) => EXIT_SPACE_LOW,
            Self::IntegrityOrCompat(_) => EXIT_INTEGRITY_OR_COMPAT,
            Self::DriverGateBlocked { .. } => EXIT_DRIVER_GATE_BLOCKED,
            Self::UnsupportedFs(_) => EXIT_UNSUPPORTED_FS,
            Self::BereEscalation(_) => EXIT_BERE_ESCALATION,
            Self::HealthCheckFailed(_) => EXIT_HEALTH_CHECK_FAILED,
            Self::PermissionDenied(_) => EXIT_PERMISSION_DENIED,
            Self::Registry(RegistryError::PermissionDenied(_)) => EXIT_PERMISSION_DENIED,
            _ => EXIT_DOMAIN_ERR,
        }
    }
}

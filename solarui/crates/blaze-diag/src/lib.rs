//! Deterministic, zero-AI, zero-network diagnostic backend shared by `blaze-doctor`
//! and future higher-level system doctor layers (`00-ilkeler.md` Principle 4).

pub mod audit;
pub mod catalog;
pub mod checks;
pub mod context;
pub mod error;
pub mod fix;
pub mod hardware;
pub mod model;
pub mod redact;

pub use audit::{read_audit_history, verify_audit_chain, AuditVerifyReport, DoctorEventAction, HistoryReport};
pub use catalog::{explain_rule, list_rules};
pub use checks::run_diagnostics;
pub use context::{is_live_root, CommandOutput, CommandRunner, DiagContext, SystemCommandRunner};
pub use error::{
    DoctorError, EXIT_AUDIT_TAMPER_OR_ROLLBACK_ERR, EXIT_FINDINGS_FAIL, EXIT_OK,
    EXIT_PERMISSION_DENIED, EXIT_USAGE_OR_VALIDATION,
};
pub use fix::{apply_fixes, requires_system_privilege, undo_operation, AppliedFixItem, FixReport, UndoReport};
pub use hardware::{
    evaluate_hardware_category, BtrfsDeviceStats, HardwareTelemetry, MemorySwapTelemetry,
    PsiDomainMetrics, PsiMetrics, StorageHealthDevice, ThermalSensorReading, ThermalTelemetry,
    ZramDeviceTelemetry,
};
pub use model::{
    CheckFinding, DiagCategory, DiagnosticReport, DiagnosticSummary, Lang, RuleExplanation,
    Severity,
};
pub use redact::redact_evidence;

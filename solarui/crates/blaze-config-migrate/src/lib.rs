//! Numbered, idempotent, reversible configuration migration engine for BlazeOS.

pub mod engine;
pub mod error;
pub mod ledger;
pub mod steps_system;
pub mod steps_user;

pub use engine::{
    apply, plan, reset_user, rollback_step, rollback_to, run_default_user_migrations, status,
    verify_events, ApplyReport, MigrateOptions, PlannedStepInfo, PlannedStepState, RollbackReport,
    StatusReport,
};
pub use error::MigrateError;
pub use ledger::{MigrationScope, VerifyEventsReport};

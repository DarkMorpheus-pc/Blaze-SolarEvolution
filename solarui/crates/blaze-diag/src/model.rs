//! Structured data models for deterministic diagnostic checks and offline rule explanations.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::DoctorError;
use crate::redact::{redact_evidence, redact_list};

pub const DIAG_SCHEMA_VERSION: u32 = 1;
pub const ENGINE_IDENTIFIER: &str = "blaze-diag-deterministic-v1";

/// Supported localization languages for offline diagnostic explanations and summaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lang {
    Tr,
    En,
}

impl Lang {
    /// Resolves language from explicit CLI option or `LC_ALL` / `LC_MESSAGES` / `LANG`.
    pub fn from_env_or_str(explicit: Option<&str>) -> Result<Self, DoctorError> {
        if let Some(raw) = explicit {
            return match raw.trim().to_ascii_lowercase().as_str() {
                "tr" | "tr_tr" | "tr-tr" => Ok(Self::Tr),
                "en" | "en_us" | "en-us" | "c" | "posix" => Ok(Self::En),
                other => Err(DoctorError::Validation(format!(
                    "unsupported --lang '{other}' (expected 'tr' or 'en')"
                ))),
            };
        }
        for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(val) = std::env::var(key) {
                let low = val.trim().to_ascii_lowercase();
                if low.starts_with("tr") {
                    return Ok(Self::Tr);
                }
                if !low.is_empty() && low != "c" && low != "posix" {
                    return Ok(Self::En);
                }
            }
        }
        Ok(Self::En)
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Tr => "tr",
            Self::En => "en",
        }
    }

    pub fn pick(self, tr: &str, en: &str) -> String {
        match self {
            Self::Tr => tr.to_owned(),
            Self::En => en.to_owned(),
        }
    }
}

/// Canonical `v1` deterministic diagnostic rule categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagCategory {
    Generations,
    Storage,
    Boot,
    Drivers,
    Bootloader,
    Services,
    Packages,
    Session,
    Hardware,
}

impl DiagCategory {
    pub const ALL: [DiagCategory; 9] = [
        Self::Generations,
        Self::Storage,
        Self::Boot,
        Self::Drivers,
        Self::Bootloader,
        Self::Services,
        Self::Packages,
        Self::Session,
        Self::Hardware,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Generations => "generations",
            Self::Storage => "storage",
            Self::Boot => "boot",
            Self::Drivers => "drivers",
            Self::Bootloader => "bootloader",
            Self::Services => "services",
            Self::Packages => "packages",
            Self::Session => "session",
            Self::Hardware => "hardware",
        }
    }
}

impl fmt::Display for DiagCategory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for DiagCategory {
    type Err = DoctorError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "generations" | "generation" | "gen" => Ok(Self::Generations),
            "storage" | "layout" | "btrfs" => Ok(Self::Storage),
            "boot" | "kernel" => Ok(Self::Boot),
            "drivers" | "driver" | "akmods" => Ok(Self::Drivers),
            "bootloader" | "grub" | "limine" => Ok(Self::Bootloader),
            "services" | "service" | "systemd" => Ok(Self::Services),
            "packages" | "package" | "pkg" | "rpm" => Ok(Self::Packages),
            "session" | "user" => Ok(Self::Session),
            "hardware" | "hw" | "smart" | "thermal" | "psi" => Ok(Self::Hardware),
            other => Err(DoctorError::Validation(format!(
                "unknown diagnostic category '{other}' (expected one of: generations, storage, boot, drivers, bootloader, services, packages, session, hardware)"
            ))),
        }
    }
}

/// Ordered finding severity (`Ok < Info < Skip < Warn < Fail`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Severity {
    Ok,
    Info,
    Skip,
    Warn,
    Fail,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "OK",
            Self::Info => "INFO",
            Self::Skip => "SKIP",
            Self::Warn => "WARN",
            Self::Fail => "FAIL",
        }
    }
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Single deterministic check outcome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckFinding {
    pub check_id: String,
    pub category: DiagCategory,
    pub severity: Severity,
    pub title: String,
    pub summary: String,
    pub root_cause: Option<String>,
    pub evidence: Vec<String>,
    pub remediation_id: Option<String>,
    pub safe_autofix: bool,
    pub manual_steps: Vec<String>,
}

impl CheckFinding {
    /// Sanitizes sensitive strings in `root_cause` and `evidence` before emitting or persisting.
    pub fn sanitized(mut self) -> Self {
        self.root_cause = self.root_cause.map(|s| redact_evidence(&s));
        self.evidence = redact_list(self.evidence);
        self
    }
}

/// Aggregated counts across all executed rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticSummary {
    pub total: usize,
    pub ok: usize,
    pub info: usize,
    pub skip: usize,
    pub warn: usize,
    pub fail: usize,
    pub safe_autofix_available: usize,
    pub overall_severity: Severity,
}

impl DiagnosticSummary {
    pub fn from_findings(findings: &[CheckFinding]) -> Self {
        let mut ok = 0usize;
        let mut info = 0usize;
        let mut skip = 0usize;
        let mut warn = 0usize;
        let mut fail = 0usize;
        let mut safe_autofix_available = 0usize;
        let mut overall_severity = Severity::Ok;

        for f in findings {
            match f.severity {
                Severity::Ok => ok += 1,
                Severity::Info => info += 1,
                Severity::Skip => skip += 1,
                Severity::Warn => warn += 1,
                Severity::Fail => fail += 1,
            }
            if f.safe_autofix && f.remediation_id.is_some() {
                safe_autofix_available += 1;
            }
            if f.severity > overall_severity {
                overall_severity = f.severity;
            }
        }

        Self {
            total: findings.len(),
            ok,
            info,
            skip,
            warn,
            fail,
            safe_autofix_available,
            overall_severity,
        }
    }
}

/// Complete JSON-serializable report emitted by `blaze-doctor check --json` and consumed by UI/AI callers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiagnosticReport {
    pub schema_version: u32,
    pub generated_at: String,
    pub engine: String,
    pub ai_used: bool,
    pub target_root: String,
    pub lang: String,
    pub categories_checked: Vec<DiagCategory>,
    pub summary: DiagnosticSummary,
    pub findings: Vec<CheckFinding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hardware: Option<crate::hardware::HardwareTelemetry>,
}

/// Offline rule documentation returned by `blaze-doctor explain`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleExplanation {
    pub check_id: String,
    pub category: DiagCategory,
    pub lang: String,
    pub title: String,
    pub what_it_measures: String,
    pub thresholds: Vec<String>,
    pub possible_impacts: Vec<String>,
    pub remediation_id: Option<String>,
    pub safe_autofix: bool,
    pub autofix_behavior: Option<String>,
    pub undo_behavior: Option<String>,
    pub manual_guidance: Vec<String>,
}

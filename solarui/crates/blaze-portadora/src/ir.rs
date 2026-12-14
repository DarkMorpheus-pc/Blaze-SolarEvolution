//! Universal Package IR and core domain types for Portadora (Fedora 45 Edition).
//!
//! Intentionally decoupled from target package formats so Fedora RPM, rootless CIL,
//! and future downstream backends share a single auditable intermediate representation.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Maximum length of a valid Arch/AUR package identifier.
pub const MAX_PKG_NAME_LEN: usize = 128;

/// Maximum length of a validated Arch/AUR version component or full version string.
pub const MAX_PKG_VERSION_LEN: usize = 64;

/// Strict package-name validator (`^[a-z0-9@._+-]{1,128}$`, rejecting leading `-` or `.`,
/// path separators, whitespace, and `..`).
pub fn validate_pkg_name(name: &str) -> Result<&str, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_PKG_NAME_LEN {
        return Err(format!(
            "Invalid package name length ({} chars): must be 1..={}",
            trimmed.len(),
            MAX_PKG_NAME_LEN
        ));
    }
    if trimmed.starts_with('-') || trimmed.starts_with('.') || trimmed.contains("..") {
        return Err(format!("Unsafe package name prefix or traversal: '{trimmed}'"));
    }
    if !trimmed.bytes().all(|b| {
        matches!(
            b,
            b'a'..=b'z' | b'0'..=b'9' | b'@' | b'.' | b'_' | b'+' | b'-'
        )
    }) {
        return Err(format!(
            "Package name '{trimmed}' contains disallowed characters"
        ));
    }
    Ok(trimmed)
}

/// Strict package-version validator (`^[A-Za-z0-9._+:~-]{1,64}$`, rejecting path separators,
/// `..`, leading `.` or `-`, NUL, and whitespace) so version strings can NEVER escape
/// `~/.local/share/portadora/apps/<pkg>/{versions,staging}/<ver>` or OCI tags.
pub fn validate_pkg_version(ver: &str) -> Result<&str, String> {
    if ver.contains('\0') {
        return Err("Package version contains NUL byte".to_string());
    }
    let trimmed = ver.trim();
    if trimmed.len() != ver.len() || trimmed.is_empty() || trimmed.len() > MAX_PKG_VERSION_LEN {
        return Err(format!(
            "Invalid package version length or surrounding whitespace: '{ver}'"
        ));
    }
    if trimmed.starts_with('.') || trimmed.starts_with('-') || trimmed.contains("..") {
        return Err(format!(
            "Unsafe package version prefix or traversal: '{trimmed}'"
        ));
    }
    if !trimmed.bytes().all(|b| {
        matches!(
            b,
            b'A'..=b'Z'
                | b'a'..=b'z'
                | b'0'..=b'9'
                | b'.'
                | b'_'
                | b'+'
                | b':'
                | b'~'
                | b'-'
        )
    }) {
        return Err(format!(
            "Package version '{trimmed}' contains disallowed characters"
        ));
    }
    Ok(trimmed)
}

/// Sanitize metadata strings for safe `.desktop` / `.spec` / CLI presentation
/// (strips CR/LF and ASCII control characters).
pub fn sanitize_single_line(input: &str, max_len: usize) -> String {
    let mut out = String::with_capacity(input.len().min(max_len));
    for ch in input.chars() {
        if out.len() >= max_len {
            break;
        }
        if ch.is_control() {
            if ch == '\t' || ch == '\n' || ch == '\r' {
                if !out.ends_with(' ') {
                    out.push(' ');
                }
            }
            continue;
        }
        out.push(ch);
    }
    out.trim().to_string()
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChecksumKind {
    Sha256,
    Sha512,
    Blake2b,
    Sha1,
    Md5,
    Skip,
    Missing,
}

impl ChecksumKind {
    pub fn is_strong(self) -> bool {
        matches!(
            self,
            ChecksumKind::Sha256 | ChecksumKind::Sha512 | ChecksumKind::Blake2b
        )
    }

    pub fn is_weak(self) -> bool {
        matches!(self, ChecksumKind::Sha1 | ChecksumKind::Md5)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SourceEntry {
    /// Optional explicit output filename (`dest::url` syntax in Arch `source=()`).
    pub filename: Option<String>,
    /// Raw URL or local filename relative to the AUR repo directory.
    pub uri: String,
    /// Architecture qualifier if sourced from `source_x86_64`, etc.
    pub arch: Option<String>,
    /// Checksum algorithm found for this entry.
    pub checksum_kind: ChecksumKind,
    /// Expected hex checksum (empty when `Missing` or `"SKIP"`).
    pub checksum: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BuildSystem {
    PrebuiltBinary,
    AppImage,
    Cargo,
    Go,
    CMake,
    Meson,
    PythonPep517,
    MakeAutotools,
    ComplexBash,
    Unknown,
}

impl BuildSystem {
    pub fn label_tr(self) -> &'static str {
        match self {
            BuildSystem::PrebuiltBinary => "Hazır İkili (-bin / Arşiv)",
            BuildSystem::AppImage => "AppImage",
            BuildSystem::Cargo => "Rust / Cargo",
            BuildSystem::Go => "Go Modülü",
            BuildSystem::CMake => "CMake",
            BuildSystem::Meson => "Meson",
            BuildSystem::PythonPep517 => "Python (PEP 517)",
            BuildSystem::MakeAutotools => "Make / Autotools",
            BuildSystem::ComplexBash => "Karmaşık Bash Betiği",
            BuildSystem::Unknown => "Bilinmiyor",
        }
    }

    pub fn is_declarative_native_candidate(self) -> bool {
        matches!(self, BuildSystem::PrebuiltBinary | BuildSystem::AppImage)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InstallStrategy {
    NativeIsolated,
    ArchOciSandbox,
    Unsupported,
}

impl InstallStrategy {
    pub fn label_tr(self) -> &'static str {
        match self {
            InstallStrategy::NativeIsolated => "Native İzole (bwrap)",
            InstallStrategy::ArchOciSandbox => "Arch OCI Sandbox (podman)",
            InstallStrategy::Unsupported => "Desteklenmiyor",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum RequestedStrategy {
    #[default]
    Auto,
    Native,
    ArchOci,
}

impl RequestedStrategy {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "native" | "native_isolated" => Ok(Self::Native),
            "arch-oci" | "arch_oci" | "oci" => Ok(Self::ArchOci),
            other => Err(format!(
                "Invalid strategy '{other}' (expected: auto, native, arch-oci)"
            )),
        }
    }
}

/// Universal Package Intermediate Representation parsed declaratively from AUR metadata.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PackageIr {
    pub pkgbase: String,
    pub pkgname: String,
    pub split_packages: Vec<String>,
    pub pkgver: String,
    pub pkgrel: String,
    pub epoch: Option<String>,
    pub pkgdesc: String,
    pub url: String,
    pub license: Vec<String>,
    pub arch: Vec<String>,
    pub depends: Vec<String>,
    pub makedepends: Vec<String>,
    pub optdepends: Vec<String>,
    pub provides: Vec<String>,
    pub conflicts: Vec<String>,
    pub sources: Vec<SourceEntry>,
    pub validpgpkeys: Vec<String>,
    pub install_script: Option<String>,
    pub build_system: BuildSystem,
    pub has_prepare_fn: bool,
    pub has_build_fn: bool,
    pub has_check_fn: bool,
    pub has_package_fn: bool,
    pub srcinfo_present: bool,
    pub pkgbuild_present: bool,
    pub pkgbuild_sha256: String,
    pub srcinfo_sha256: String,
    /// Raw drift issues detected between `.SRCINFO` and `PKGBUILD`.
    pub drift_notes: Vec<String>,
}

impl PackageIr {
    pub fn full_version(&self) -> String {
        match &self.epoch {
            Some(ep) if !ep.is_empty() => format!("{ep}:{}-{}", self.pkgver, self.pkgrel),
            _ => format!("{}-{}", self.pkgver, self.pkgrel),
        }
    }

    /// Validates `pkgver`, `pkgrel`, optional numeric `epoch`, and combined `full_version()`
    /// against path traversal and shell/OCI metacharacters.
    pub fn validate_version_fields(&self) -> Result<String, String> {
        let pv = validate_pkg_version(&self.pkgver)?;
        if pv.contains(':') {
            return Err(format!("pkgver must not contain ':': '{pv}'"));
        }
        let pr = validate_pkg_version(&self.pkgrel)?;
        if pr.contains(':') {
            return Err(format!("pkgrel must not contain ':': '{pr}'"));
        }
        if let Some(ref ep) = self.epoch {
            if !ep.is_empty()
                && (ep.len() > 16 || !ep.bytes().all(|b| b.is_ascii_digit()))
            {
                return Err(format!("Invalid non-numeric epoch: '{ep}'"));
            }
        }
        let full = self.full_version();
        validate_pkg_version(&full)?;
        Ok(full)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Warn,
    High,
    Critical,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SecurityFinding {
    pub code: String,
    pub severity: Severity,
    pub category: String,
    pub message: String,
    pub line: Option<usize>,
    pub evidence: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AuditVerdict {
    Portable,
    NeedsReview,
    Rejected,
}

impl AuditVerdict {
    pub fn label_tr(self) -> &'static str {
        match self {
            AuditVerdict::Portable => "Taşınabilir (Portable)",
            AuditVerdict::NeedsReview => "İnceleme Gerekli (Needs Review)",
            AuditVerdict::Rejected => "Reddedildi (Rejected)",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SecurityAudit {
    pub findings: Vec<SecurityFinding>,
    pub critical_count: usize,
    pub high_count: usize,
    pub warn_count: usize,
    pub info_count: usize,
    pub has_critical_veto: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DependencyResolution {
    pub arch_name: String,
    pub role: String, // "runtime" | "build"
    pub fedora_packages: Vec<String>,
    pub source: String, // "curated_db" | "dnf5_repoquery" | "same_name" | "unmapped"
    pub installed_on_host: Option<bool>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StageStatus {
    Passed,
    Partial,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PortabilityBreakdown {
    pub metadata: StageStatus,
    pub dependencies: StageStatus,
    pub build_instructions: StageStatus,
    pub security_audit: StageStatus,
    pub elf_abi: StageStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ElfBinaryReport {
    pub path: String,
    pub arch: String,
    pub interp: Option<String>,
    pub needed_libs: Vec<String>,
    pub rpath: Vec<String>,
    pub runpath: Vec<String>,
    pub min_glibc: Option<String>,
    pub host_glibc: Option<String>,
    pub missing_host_libs: Vec<String>,
    pub abi_compatible: bool,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum AiMode {
    #[default]
    Off,
    Assisted,
    Advanced,
}

impl AiMode {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "off" | "disabled" | "none" => Ok(Self::Off),
            "assisted" => Ok(Self::Assisted),
            "advanced" => Ok(Self::Advanced),
            other => Err(format!(
                "Invalid AI mode '{other}' (expected: off, assisted, advanced)"
            )),
        }
    }
}

/// Strictly advisory AI Motion output — NEVER has authority to modify `SecurityAudit` or `AuditVerdict`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AiAdvisorNote {
    pub mode: AiMode,
    pub models_consulted: Vec<String>,
    pub consent_verified: bool,
    pub summary: String,
    pub dependency_hints: Vec<String>,
    pub authority_disclaimer: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PortabilityReport {
    pub ir: PackageIr,
    pub score: u8,
    pub verdict: AuditVerdict,
    pub recommended_strategy: InstallStrategy,
    pub breakdown: PortabilityBreakdown,
    pub security: SecurityAudit,
    pub dependencies: Vec<DependencyResolution>,
    pub elf_reports: Vec<ElfBinaryReport>,
    pub ai_note: Option<AiAdvisorNote>,
    pub generated_at: String,
}

/// Persistent installed-package record stored in `~/.local/share/portadora/registry.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PortadoraRecord {
    pub pkgname: String,
    pub pkgbase: String,
    pub version: String,
    pub strategy: InstallStrategy,
    pub install_root: String,
    pub current_link: String,
    pub data_dir: String,
    pub launchers: Vec<String>,
    pub desktop_files: Vec<String>,
    pub pkgbuild_sha256: String,
    pub source_hashes: BTreeMap<String, String>,
    pub portability_score: u8,
    pub verdict: AuditVerdict,
    pub installed_at: String,
    pub oci_image: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct PortadoraRegistry {
    pub schema_version: u32,
    pub packages: BTreeMap<String, PortadoraRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AurSearchHit {
    pub name: String,
    pub package_base: String,
    pub version: String,
    pub description: String,
    pub url: Option<String>,
    pub num_votes: u64,
    pub popularity: String,
    pub out_of_date: Option<i64>,
    pub maintainer: Option<String>,
    pub last_modified: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_pkg_names_strictly() {
        assert!(validate_pkg_name("spotify-launcher").is_ok());
        assert!(validate_pkg_name("visual-studio-code-bin").is_ok());
        assert!(validate_pkg_name("foo+bar_1.2@x").is_ok());
        assert!(validate_pkg_name("").is_err());
        assert!(validate_pkg_name("../etc/passwd").is_err());
        assert!(validate_pkg_name("foo/bar").is_err());
        assert!(validate_pkg_name("-leading-dash").is_err());
        assert!(validate_pkg_name(".hidden").is_err());
        assert!(validate_pkg_name("FooUpper").is_err());
        assert!(validate_pkg_name("pkg;rm -rf /").is_err());
    }

    #[test]
    fn validates_pkg_versions_strictly() {
        assert!(validate_pkg_version("1.0.0-1").is_ok());
        assert!(validate_pkg_version("2:1.2.3_rc1+git2026-1").is_ok());
        assert!(validate_pkg_version("0.1~beta-2").is_ok());
        assert!(validate_pkg_version("").is_err());
        assert!(validate_pkg_version("../../../tmp/pwn").is_err());
        assert!(validate_pkg_version("1.0/../../foo").is_err());
        assert!(validate_pkg_version("1.0\\foo").is_err());
        assert!(validate_pkg_version("..").is_err());
        assert!(validate_pkg_version(".hidden").is_err());
        assert!(validate_pkg_version("-1.0").is_err());
        assert!(validate_pkg_version("1.0;rm -rf /").is_err());
        assert!(validate_pkg_version("1.0\0a").is_err());
        assert!(validate_pkg_version(" 1.0").is_err());
    }

    #[test]
    fn sanitizes_single_line_metadata() {
        assert_eq!(
            sanitize_single_line("App\nExec=/bin/evil\r\n\tTool", 120),
            "App Exec=/bin/evil Tool"
        );
    }
}

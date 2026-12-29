//! Universal Package IR, 8-Principle Security Contracts, Capability Threat Profiles,
//! Honest RPM Verification Stages, and Build Fingerprint Foundations for Portadora (Fedora 45).
//!
//! Intentionally decoupled from target package formats so Fedora RPM, rootless CIL,
//! and Arch Fidelity OCI backends share a single auditable intermediate representation.

use serde::{Deserialize, Serialize};
use solar_common::sha256::sha256_bytes;
use std::collections::BTreeMap;

/// Maximum length of a valid Arch/AUR package identifier.
pub const MAX_PKG_NAME_LEN: usize = 128;

/// Maximum length of a validated Arch/AUR version component or full version string.
pub const MAX_PKG_VERSION_LEN: usize = 64;

/// Canonical error emitted whenever Portadora is invoked as root (`euid == 0`).
pub const ROOT_EXECUTION_BLOCKED_MSG: &str =
    "Portadora: ROOT_EXECUTION_BLOCKED — Portadora is designed to run rootless. Do not use sudo. Run: portadora <command>";

/// Version identifier of the deterministic Portadora Security Engine included in every `AuditFingerprint`.
pub const SECURITY_ENGINE_VERSION: &str = "portadora-sec-5.12.9";

/// Native host CPU architecture string (`"x86_64"` or `"aarch64"`).
pub const HOST_ARCH: &str = std::env::consts::ARCH;

/// Returns the `/sbin/ldconfig -p` architecture tag matching `arch`.
pub fn host_ldconfig_arch_tag(arch: &str) -> &'static str {
    match arch {
        "aarch64" | "arm64" => "AArch64",
        _ => "x86-64",
    }
}

/// Pure testable helper verifying an effective UID is non-root.
pub fn check_euid_not_root(euid: u32) -> Result<(), String> {
    if euid == 0 {
        return Err(ROOT_EXECUTION_BLOCKED_MSG.to_string());
    }
    Ok(())
}

/// Hard root-execution guard enforced across both CLI (`/usr/bin/portadora`) and GTK4 GUI (`solar-shell portadora`).
pub fn require_non_root() -> Result<(), String> {
    // SAFETY: `libc::geteuid()` is a thread-safe, side-effect-free POSIX syscall wrapper.
    let euid = unsafe { libc::geteuid() };
    check_euid_not_root(euid)
}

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

/// Environment variable names that can NEVER be injected via `--inject-secret`, because they
/// hijack dynamic linking, shell startup, or Portadora's sandbox confinement.
const FORBIDDEN_SECRET_ENV_KEYS: &[&str] = &[
    "LD_PRELOAD",
    "LD_LIBRARY_PATH",
    "LD_AUDIT",
    "LD_DEBUG",
    "LD_DYNAMIC_WEAK",
    "LD_ORIGIN_PATH",
    "LD_PROFILE",
    "PATH",
    "HOME",
    "USER",
    "TMPDIR",
    "IFS",
    "ENV",
    "BASH_ENV",
    "PROMPT_COMMAND",
    "SHELLOPTS",
    "BASHOPTS",
    "GCONV_PATH",
    "LOCPATH",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_CACHE_HOME",
    "XDG_RUNTIME_DIR",
    "DBUS_SESSION_BUS_ADDRESS",
    "WAYLAND_DISPLAY",
    "DISPLAY",
    "PYTHONSTARTUP",
    "PYTHONPATH",
    "PERL5OPT",
    "PERL5LIB",
    "NODE_OPTIONS",
    "NODE_EXTRA_CA_CERTS",
    "RUBYOPT",
    "RUBYLIB",
    "GTK_MODULES",
    "QT_PLUGIN_PATH",
    "JAVA_TOOL_OPTIONS",
    "_JAVA_OPTIONS",
    "SSL_CERT_FILE",
    "CURL_CA_BUNDLE",
    "REQUESTS_CA_BUNDLE",
    "OPENSSL_CONF",
];

/// Validates a user-specified environment variable name for controlled per-run secret injection.
pub fn validate_secret_env_name(key: &str) -> Result<&str, String> {
    let k = key.trim();
    if k.is_empty() || k.len() > 128 {
        return Err(format!("Invalid secret variable name length: '{key}'"));
    }
    let mut bytes = k.bytes();
    let first = bytes.next().unwrap();
    if !(first.is_ascii_alphabetic() || first == b'_') {
        return Err(format!("Secret variable name must start with [A-Za-z_]: '{k}'"));
    }
    if !bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return Err(format!(
            "Secret variable name contains invalid characters: '{k}'"
        ));
    }
    if FORBIDDEN_SECRET_ENV_KEYS
        .iter()
        .any(|&f| f.eq_ignore_ascii_case(k))
        || k.to_ascii_uppercase().starts_with("LD_")
    {
        return Err(format!(
            "Refused unsafe environment variable '{k}' for controlled secret injection"
        ));
    }
    Ok(k)
}

/// Replaces any injected secret values (>= 4 chars) with `[REDACTED]` before logging or error display.
pub fn redact_secret_values(input: &str, secret_values: &[&str]) -> String {
    let mut out = input.to_string();
    for val in secret_values {
        if val.len() >= 4 {
            out = out.replace(val, "[REDACTED]");
        }
    }
    out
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

/// Two-Mode AUR Compatibility Architecture:
/// - `NativePort`: Declarative recipes mapped to Fedora 45 deps + rootless `bwrap` CIL / RPM `.spec`.
/// - `ArchFidelity`: Complex or Arch-ABI recipes built & executed inside a pinned rootless Arch OCI sandbox.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum CompatibilityMode {
    #[default]
    NativePort,
    ArchFidelity,
}

impl CompatibilityMode {
    pub fn label_tr(self) -> &'static str {
        match self {
            CompatibilityMode::NativePort => "Native Port Mode (Fedora 45)",
            CompatibilityMode::ArchFidelity => "Arch Fidelity Mode (İzole Arch OCI)",
        }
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

    pub fn compatibility_mode(self) -> CompatibilityMode {
        match self {
            InstallStrategy::NativeIsolated => CompatibilityMode::NativePort,
            InstallStrategy::ArchOciSandbox | InstallStrategy::Unsupported => {
                CompatibilityMode::ArchFidelity
            }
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
            "native" | "native_isolated" | "native-port" => Ok(Self::Native),
            "arch-oci" | "arch_oci" | "oci" | "arch-fidelity" => Ok(Self::ArchOci),
            other => Err(format!(
                "Invalid strategy '{other}' (expected: auto, native, arch-oci)"
            )),
        }
    }
}

/// Honest RPM verification progression (Principle #7: NEVER report `SpecGenerated` as built/verified).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum RpmVerificationStage {
    #[default]
    SpecGenerated,
    RpmBuilt,
    RpmVerified,
    RpmLifecycleTested,
}

impl RpmVerificationStage {
    pub fn label_tr(self) -> &'static str {
        match self {
            RpmVerificationStage::SpecGenerated => "Spec Üretildi (Derlenmedi)",
            RpmVerificationStage::RpmBuilt => "RPM Derlendi (rpmbuild)",
            RpmVerificationStage::RpmVerified => "RPM Doğrulandı (rpm -qp + rpmlint)",
            RpmVerificationStage::RpmLifecycleTested => "RPM Yaşam Döngüsü Doğrulandı",
        }
    }
}

/// Separate reproducibility verification result (strictly distinct from `AuditVerdict` and `RpmVerificationStage`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ReproducibilityStatus {
    #[default]
    NotChecked,
    Reproducible,
    NonReproducible,
    Failed,
}

impl ReproducibilityStatus {
    pub fn label_tr(self) -> &'static str {
        match self {
            ReproducibilityStatus::NotChecked => "Ölçülmedi (NotChecked)",
            ReproducibilityStatus::Reproducible => "Tekrarlanabilir (Bit-Birebir Eşleşti)",
            ReproducibilityStatus::NonReproducible => "Tekrarlanabilir Değil (Fark Saptandı)",
            ReproducibilityStatus::Failed => "Doğrulama Hatası",
        }
    }
}

/// Result of running two independent clean RPM builds under identical `SOURCE_DATE_EPOCH`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct ReproducibilityReport {
    pub status: ReproducibilityStatus,
    #[serde(default)]
    pub build_a_sha256: Option<String>,
    #[serde(default)]
    pub build_b_sha256: Option<String>,
    #[serde(default)]
    pub source_date_epoch: Option<i64>,
    #[serde(default)]
    pub diff_summary: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RpmVerificationReport {
    pub package: String,
    #[serde(default)]
    pub rpm_name: String,
    pub stage: RpmVerificationStage,
    pub spec_generated: bool,
    pub rpm_built: bool,
    pub rpm_verified: bool,
    pub rpm_lifecycle_tested: bool,
    pub spec_sha256: String,
    #[serde(default)]
    pub rpm_path: Option<String>,
    #[serde(default)]
    pub srpm_path: Option<String>,
    #[serde(default)]
    pub rpm_sha256: Option<String>,
    #[serde(default)]
    pub build_backend: String,
    #[serde(default)]
    pub clean_chroot: bool,
    #[serde(default)]
    pub rpmlint_executed: bool,
    #[serde(default)]
    pub rpmlint_errors: Option<usize>,
    #[serde(default)]
    pub rpmlint_warnings: Option<usize>,
    #[serde(default)]
    pub rpmlint_output: Vec<String>,
    #[serde(default)]
    pub rpm_requires: Vec<String>,
    #[serde(default)]
    pub rpm_provides: Vec<String>,
    #[serde(default)]
    pub rpm_files: Vec<String>,
    #[serde(default)]
    pub rpm_scripts_empty: bool,
    #[serde(default)]
    pub rpm_signature_status: String,
    #[serde(default)]
    pub lifecycle_install_ok: Option<bool>,
    #[serde(default)]
    pub lifecycle_run_ok: Option<bool>,
    #[serde(default)]
    pub lifecycle_upgrade_ok: Option<bool>,
    #[serde(default)]
    pub lifecycle_remove_ok: Option<bool>,
    #[serde(default)]
    pub lifecycle_residue: Vec<String>,
    #[serde(default)]
    pub reproducibility: ReproducibilityReport,
    #[serde(default)]
    pub build_fingerprint: Option<BuildFingerprint>,
    #[serde(default)]
    pub cache_hit: bool,
    pub notes: Vec<String>,
}

/// Explicit CPU optimization policy (NEVER auto-apply `-march=native`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum OptimizationProfile {
    #[default]
    Generic,
    TargetOptimized,
    LocalNative,
}

/// Content-addressed Build Fingerprint schema foundation (cache invalidates on any changed field).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct BuildFingerprint {
    pub source_commit: Option<String>,
    pub pkgbuild_sha256: String,
    pub srcinfo_sha256: String,
    #[serde(default)]
    pub install_hooks_sha256: String,
    pub source_checksums: BTreeMap<String, String>,
    pub dependency_versions: BTreeMap<String, String>,
    pub compiler_version: Option<String>,
    pub toolchain_image_digest: Option<String>,
    pub build_flags: Vec<String>,
    pub patch_set: Vec<String>,
    pub target_arch: String,
    pub optimization_profile: OptimizationProfile,
    pub fingerprint_sha256: String,
}

impl BuildFingerprint {
    /// Computes deterministic SHA-256 fingerprint across all build/source provenance inputs.
    pub fn recompute_digest(&mut self) {
        let mut canonical = String::new();
        canonical.push_str("commit=");
        canonical.push_str(self.source_commit.as_deref().unwrap_or("none"));
        canonical.push_str("\npkgbuild=");
        canonical.push_str(&self.pkgbuild_sha256);
        canonical.push_str("\nsrcinfo=");
        canonical.push_str(&self.srcinfo_sha256);
        canonical.push_str("\ninstall_hooks=");
        canonical.push_str(&self.install_hooks_sha256);
        canonical.push_str("\narch=");
        canonical.push_str(&self.target_arch);
        canonical.push_str("\nopt=");
        canonical.push_str(match self.optimization_profile {
            OptimizationProfile::Generic => "generic",
            OptimizationProfile::TargetOptimized => "target_optimized",
            OptimizationProfile::LocalNative => "local_native",
        });
        canonical.push_str("\ncompiler=");
        canonical.push_str(self.compiler_version.as_deref().unwrap_or("none"));
        canonical.push_str("\ntoolchain=");
        canonical.push_str(self.toolchain_image_digest.as_deref().unwrap_or("none"));
        for (k, v) in &self.source_checksums {
            canonical.push_str(&format!("\nsrc:{k}={v}"));
        }
        for (k, v) in &self.dependency_versions {
            canonical.push_str(&format!("\ndep:{k}={v}"));
        }
        for f in &self.build_flags {
            canonical.push_str(&format!("\nflag:{f}"));
        }
        for p in &self.patch_set {
            canonical.push_str(&format!("\npatch:{p}"));
        }
        self.fingerprint_sha256 = sha256_bytes(canonical.as_bytes());
    }
}

/// Capability-based Threat Profile preset.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ThreatProfilePreset {
    #[default]
    CliStrict,
    CliNet,
    GuiStandard,
    Custom,
}

impl ThreatProfilePreset {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "cli-strict" | "cli_strict" | "strict" => Ok(Self::CliStrict),
            "cli-net" | "cli_net" => Ok(Self::CliNet),
            "gui-standard" | "gui_standard" | "gui" => Ok(Self::GuiStandard),
            "custom" => Ok(Self::Custom),
            other => Err(format!(
                "Invalid threat profile '{other}' (expected: cli-strict, cli-net, gui-standard)"
            )),
        }
    }

    pub fn label_tr(self) -> &'static str {
        match self {
            ThreatProfilePreset::CliStrict => "cli-strict (Ağ/GPU/GUI Kapalı)",
            ThreatProfilePreset::CliNet => "cli-net (Yalnızca Ağ, GPU/GUI Kapalı)",
            ThreatProfilePreset::GuiStandard => "gui-standard (Wayland + Render GPU + PipeWire + Ağ)",
            ThreatProfilePreset::Custom => "custom (Özel permissions.toml)",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppMetaSection {
    pub id: String,
    #[serde(default)]
    pub profile: ThreatProfilePreset,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppPermissionsSection {
    #[serde(default)]
    pub network: bool,
    #[serde(default)]
    pub gpu: bool,
    #[serde(default)]
    pub wayland: bool,
    #[serde(default)]
    pub pipewire: bool,
    #[serde(default)]
    pub x11: bool,
    #[serde(default = "default_private_fs")]
    pub filesystem: String,
}

fn default_private_fs() -> String {
    "private".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppLimitsSection {
    #[serde(default = "default_memory_mb")]
    pub memory_mb: u32,
    #[serde(default = "default_cpu_quota")]
    pub cpu_quota: u32,
    #[serde(default = "default_processes")]
    pub processes: u32,
}

fn default_memory_mb() -> u32 {
    1024
}
fn default_cpu_quota() -> u32 {
    200
}
fn default_processes() -> u32 {
    128
}

/// Per-application capability manifest stored at `~/.local/share/portadora/apps/<pkg>/permissions.toml`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppPermissionManifest {
    pub application: AppMetaSection,
    pub permissions: AppPermissionsSection,
    pub limits: AppLimitsSection,
}

impl AppPermissionManifest {
    pub fn from_preset(pkgname: &str, preset: ThreatProfilePreset) -> Self {
        let id = format!("portadora.{pkgname}");
        match preset {
            ThreatProfilePreset::CliStrict | ThreatProfilePreset::Custom => Self {
                application: AppMetaSection { id, profile: preset },
                permissions: AppPermissionsSection {
                    network: false,
                    gpu: false,
                    wayland: false,
                    pipewire: false,
                    x11: false,
                    filesystem: "private".to_string(),
                },
                limits: AppLimitsSection {
                    memory_mb: 1024,
                    cpu_quota: 200,
                    processes: 128,
                },
            },
            ThreatProfilePreset::CliNet => Self {
                application: AppMetaSection { id, profile: preset },
                permissions: AppPermissionsSection {
                    network: true,
                    gpu: false,
                    wayland: false,
                    pipewire: false,
                    x11: false,
                    filesystem: "private".to_string(),
                },
                limits: AppLimitsSection {
                    memory_mb: 1536,
                    cpu_quota: 200,
                    processes: 192,
                },
            },
            ThreatProfilePreset::GuiStandard => Self {
                application: AppMetaSection { id, profile: preset },
                permissions: AppPermissionsSection {
                    network: true,
                    gpu: true,
                    wayland: true,
                    pipewire: true,
                    x11: false,
                    filesystem: "private".to_string(),
                },
                limits: AppLimitsSection {
                    memory_mb: 4096,
                    cpu_quota: 400,
                    processes: 512,
                },
            },
        }
    }

    /// Deterministically infers the least-privilege threat profile for an AUR package.
    pub fn infer_for_package(ir: &PackageIr, has_bundled_desktop: bool) -> Self {
        let gui_markers = [
            "gtk3",
            "gtk4",
            "libadwaita",
            "qt5-base",
            "qt6-base",
            "electron",
            "wayland",
            "libx11",
            "libxkbcommon",
            "libxcomposite",
            "libxdamage",
            "webkit2gtk",
            "webkit2gtk-4.1",
            "sdl2",
            "sdl3",
            "mesa",
            "vulkan-icd-loader",
            "libappindicator-gtk3",
            "libayatana-appindicator",
            "at-spi2-atk",
            "at-spi2-core",
            "alsa-lib",
            "nss",
        ];
        let is_gui = has_bundled_desktop
            || ir.build_system == BuildSystem::AppImage
            || ir.depends.iter().any(|d| {
                let base = d
                    .split(|c: char| matches!(c, '>' | '<' | '=' | ':'))
                    .next()
                    .unwrap_or(d)
                    .trim()
                    .to_ascii_lowercase();
                gui_markers.contains(&base.as_str())
            });
        if is_gui {
            return Self::from_preset(&ir.pkgname, ThreatProfilePreset::GuiStandard);
        }

        let lower_name = ir.pkgname.to_ascii_lowercase();
        let net_name_hints = [
            "act",
            "lazydocker",
            "docker",
            "podman",
            "gh",
            "git",
            "curl",
            "http",
            "ssh",
            "yt-dlp",
            "aria2",
            "kubectl",
            "helm",
            "terraform",
            "yay",
            "paru",
        ];
        let net_dep_hints = ["curl", "openssl", "gnutls", "docker", "podman", "ca-certificates"];
        let needs_net = net_name_hints
            .iter()
            .any(|h| lower_name == *h || lower_name.starts_with(&format!("{h}-")))
            || ir.depends.iter().any(|d| {
                let base = d
                    .split(|c: char| matches!(c, '>' | '<' | '=' | ':'))
                    .next()
                    .unwrap_or(d)
                    .trim()
                    .to_ascii_lowercase();
                net_dep_hints.contains(&base.as_str())
            });
        if needs_net {
            Self::from_preset(&ir.pkgname, ThreatProfilePreset::CliNet)
        } else {
            Self::from_preset(&ir.pkgname, ThreatProfilePreset::CliStrict)
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.application.id.is_empty() || self.application.id.len() > 160 {
            return Err("Invalid permissions.toml application.id".to_string());
        }
        if !matches!(self.permissions.filesystem.as_str(), "private" | "none") {
            return Err(format!(
                "Unsupported filesystem scope '{}' in permissions.toml (allowed: private, none)",
                self.permissions.filesystem
            ));
        }
        if self.limits.memory_mb < 64 || self.limits.memory_mb > 65536 {
            return Err(format!(
                "limits.memory_mb={} out of safe bounds (64..=65536)",
                self.limits.memory_mb
            ));
        }
        if self.limits.processes < 8 || self.limits.processes > 8192 {
            return Err(format!(
                "limits.processes={} out of safe bounds (8..=8192)",
                self.limits.processes
            ));
        }
        Ok(())
    }
}

/// Tiered Podman storage driver selected for Arch Fidelity OCI execution.
/// Portadora NEVER disables SELinux (`--security-opt label=disable` is strictly forbidden);
/// if no SELinux-enforcing storage backend works, `Unavailable` fails closed with `OCI_STORAGE_UNAVAILABLE`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PodmanStorageBackend {
    /// Installed Btrfs/ext4 native kernel overlay (SELinux Enforcing preserved).
    NativeOverlay,
    /// Rootless `fuse-overlayfs` fallback when native rootless overlay is unavailable (SELinux preserved).
    FuseOverlayFs,
    /// Live ISO bounded `/tmp` VFS fallback WITH SELinux Enforcing preserved (NO `label=disable`).
    LiveIsoVfs,
    /// Fail-closed state when no SELinux-enforcing rootless Podman storage backend is available.
    Unavailable,
}

impl PodmanStorageBackend {
    pub fn as_str(self) -> &'static str {
        match self {
            PodmanStorageBackend::NativeOverlay => "native_overlay",
            PodmanStorageBackend::FuseOverlayFs => "fuse_overlayfs",
            PodmanStorageBackend::LiveIsoVfs => "live_iso_vfs",
            PodmanStorageBackend::Unavailable => "unavailable",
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
    #[serde(default)]
    pub checkdepends: Vec<String>,
    pub optdepends: Vec<String>,
    pub provides: Vec<String>,
    pub conflicts: Vec<String>,
    #[serde(default)]
    pub replaces: Vec<String>,
    #[serde(default)]
    pub backup: Vec<String>,
    pub sources: Vec<SourceEntry>,
    pub validpgpkeys: Vec<String>,
    pub install_script: Option<String>,
    /// All declared `.install` lifecycle hooks across base + split packages (every one is audited).
    #[serde(default)]
    pub install_scripts: Vec<String>,
    pub build_system: BuildSystem,
    pub has_prepare_fn: bool,
    pub has_build_fn: bool,
    pub has_check_fn: bool,
    pub has_package_fn: bool,
    pub srcinfo_present: bool,
    pub pkgbuild_present: bool,
    pub pkgbuild_sha256: String,
    pub srcinfo_sha256: String,
    /// Deterministic SHA-256 digest over all declared `.install` hook filenames and contents.
    #[serde(default)]
    pub install_hooks_sha256: String,
    #[serde(default)]
    pub aur_git_commit: Option<String>,
    /// Confirmed `.SRCINFO` <-> `PKGBUILD` mismatches (triggers Critical `SRCINFO_PKGBUILD_DRIFT`).
    pub drift_notes: Vec<String>,
    /// Unsupported dynamic Bash expressions that cannot be statically expanded (triggers `NeedsReview`, NOT false drift).
    #[serde(default)]
    pub dynamic_notes: Vec<String>,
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

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum AuditVerdict {
    Portable,
    NeedsReview,
    #[default]
    Rejected,
}

impl AuditVerdict {
    pub fn as_str(self) -> &'static str {
        match self {
            AuditVerdict::Portable => "portable",
            AuditVerdict::NeedsReview => "needs_review",
            AuditVerdict::Rejected => "rejected",
        }
    }

    pub fn label_tr(self) -> &'static str {
        match self {
            AuditVerdict::Portable => "Taşınabilir (Portable)",
            AuditVerdict::NeedsReview => "İnceleme Gerekli (Needs Review)",
            AuditVerdict::Rejected => "Reddedildi (Rejected)",
        }
    }
}

/// Cryptographic Audit-to-Install Integrity Lock binding an audit decision (and any `--allow-needs-review`
/// approval) to the exact AUR commit, `PKGBUILD`, `.SRCINFO`, source manifest, dependency map version,
/// security engine version, and target threat profile (blocks audit-to-install TOCTOU tampering).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct AuditFingerprint {
    pub pkgname: String,
    #[serde(default)]
    pub aur_git_commit: Option<String>,
    pub pkgbuild_sha256: String,
    pub srcinfo_sha256: String,
    #[serde(default)]
    pub install_hooks_sha256: String,
    pub source_manifest_hash: String,
    pub dep_map_version: String,
    pub security_engine_version: String,
    pub target_profile: ThreatProfilePreset,
    pub verdict: AuditVerdict,
    pub score: u8,
    pub fingerprint_sha256: String,
    pub audited_at: String,
}

/// Computes a deterministic SHA-256 digest over all declared AUR source entries (`arch|filename|uri|kind|checksum`).
pub fn compute_source_manifest_hash(sources: &[SourceEntry]) -> String {
    let mut rows: Vec<String> = sources
        .iter()
        .map(|s| {
            let kind = match s.checksum_kind {
                ChecksumKind::Sha256 => "sha256",
                ChecksumKind::Sha512 => "sha512",
                ChecksumKind::Blake2b => "b2",
                ChecksumKind::Sha1 => "sha1",
                ChecksumKind::Md5 => "md5",
                ChecksumKind::Skip => "skip",
                ChecksumKind::Missing => "missing",
            };
            format!(
                "{}|{}|{}|{}|{}",
                s.arch.as_deref().unwrap_or("any"),
                s.filename.as_deref().unwrap_or(""),
                s.uri,
                kind,
                s.checksum.to_ascii_lowercase()
            )
        })
        .collect();
    rows.sort();
    sha256_bytes(rows.join("\n").as_bytes())
}

impl AuditFingerprint {
    pub fn build(
        ir: &PackageIr,
        dep_map_version: &str,
        target_profile: ThreatProfilePreset,
        verdict: AuditVerdict,
        score: u8,
        audited_at: String,
    ) -> Self {
        let mut fp = Self {
            pkgname: ir.pkgname.clone(),
            aur_git_commit: ir.aur_git_commit.clone(),
            pkgbuild_sha256: ir.pkgbuild_sha256.clone(),
            srcinfo_sha256: ir.srcinfo_sha256.clone(),
            install_hooks_sha256: ir.install_hooks_sha256.clone(),
            source_manifest_hash: compute_source_manifest_hash(&ir.sources),
            dep_map_version: dep_map_version.to_string(),
            security_engine_version: SECURITY_ENGINE_VERSION.to_string(),
            target_profile,
            verdict,
            score,
            fingerprint_sha256: String::new(),
            audited_at,
        };
        fp.recompute_digest();
        fp
    }

    pub fn recompute_digest(&mut self) {
        let profile_str = match self.target_profile {
            ThreatProfilePreset::CliStrict => "cli-strict",
            ThreatProfilePreset::CliNet => "cli-net",
            ThreatProfilePreset::GuiStandard => "gui-standard",
            ThreatProfilePreset::Custom => "custom",
        };
        let canonical = format!(
            "pkgname={}\ncommit={}\npkgbuild={}\nsrcinfo={}\ninstall_hooks={}\nsource_manifest={}\ndep_map={}\nsec_engine={}\nprofile={}\nverdict={}\nscore={}",
            self.pkgname,
            self.aur_git_commit.as_deref().unwrap_or("none"),
            self.pkgbuild_sha256,
            self.srcinfo_sha256,
            self.install_hooks_sha256,
            self.source_manifest_hash,
            self.dep_map_version,
            self.security_engine_version,
            profile_str,
            self.verdict.as_str(),
            self.score
        );
        self.fingerprint_sha256 = sha256_bytes(canonical.as_bytes());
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
    pub role: String, // "runtime" | "build" | "check" | "optional"
    pub fedora_packages: Vec<String>,
    pub source: String, // "external_dep_map" | "curated_db" | "dnf5_repoquery" | "heuristic" | "unmapped"
    pub installed_on_host: Option<bool>,
    /// Explicit confidence level (`verified` | `repoquery` | `heuristic` | `unmapped`).
    #[serde(default)]
    pub confidence: String,
    /// Provenance of the mapping (`fedora-45-repoquery`, `dnf5-whatprovides`, `python-prefix-heuristic`, etc.).
    #[serde(default)]
    pub evidence: String,
    /// Explicit resolution layer separating name matches from RPM capability / ELF SONAME / ABI checks
    /// (`package_name` | `rpm_capability` | `heuristic` | `unmapped`).
    #[serde(default)]
    pub resolution_layer: String,
    /// Optional RPM capabilities / SONAMEs known to be provided by the mapped Fedora package(s).
    #[serde(default)]
    pub capabilities: Vec<String>,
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
    #[serde(default)]
    pub compatibility_mode: CompatibilityMode,
    #[serde(default)]
    pub recommended_profile: ThreatProfilePreset,
    #[serde(default)]
    pub dep_map_version: String,
    #[serde(default)]
    pub audit_fingerprint: AuditFingerprint,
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
    #[serde(default)]
    pub previous_version: Option<String>,
    pub strategy: InstallStrategy,
    #[serde(default)]
    pub compatibility_mode: CompatibilityMode,
    #[serde(default)]
    pub threat_profile: ThreatProfilePreset,
    #[serde(default)]
    pub permissions_manifest_path: Option<String>,
    pub install_root: String,
    pub current_link: String,
    pub data_dir: String,
    pub launchers: Vec<String>,
    pub desktop_files: Vec<String>,
    pub pkgbuild_sha256: String,
    #[serde(default)]
    pub srcinfo_sha256: String,
    #[serde(default)]
    pub aur_git_commit: Option<String>,
    pub source_hashes: BTreeMap<String, String>,
    pub portability_score: u8,
    pub verdict: AuditVerdict,
    pub installed_at: String,
    pub oci_image: Option<String>,
    #[serde(default)]
    pub oci_base_digest: Option<String>,
    #[serde(default)]
    pub oci_image_digest: Option<String>,
    #[serde(default)]
    pub oci_storage_backend: Option<String>,
    #[serde(default)]
    pub live_iso_selinux_exception: bool,
    #[serde(default)]
    pub build_fingerprint: Option<BuildFingerprint>,
    #[serde(default)]
    pub audit_fingerprint: Option<String>,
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
    fn root_guard_blocks_uid_zero_and_allows_unprivileged_user() {
        let err = check_euid_not_root(0).unwrap_err();
        assert!(err.contains("ROOT_EXECUTION_BLOCKED"), "err={err}");
        assert!(err.contains("Do not use sudo"), "err={err}");
        assert!(check_euid_not_root(1000).is_ok());
    }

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
    fn secret_injection_name_validator_blocks_ld_and_sandbox_vars() {
        assert!(validate_secret_env_name("GITHUB_TOKEN").is_ok());
        assert!(validate_secret_env_name("MY_API_KEY_2").is_ok());
        assert!(validate_secret_env_name("LD_PRELOAD").is_err());
        assert!(validate_secret_env_name("LD_LIBRARY_PATH").is_err());
        assert!(validate_secret_env_name("LD_CUSTOM").is_err());
        assert!(validate_secret_env_name("PATH").is_err());
        assert!(validate_secret_env_name("HOME").is_err());
        assert!(validate_secret_env_name("DBUS_SESSION_BUS_ADDRESS").is_err());
        assert!(validate_secret_env_name("1BAD").is_err());
        assert!(validate_secret_env_name("FOO=BAR").is_err());

        let redacted = redact_secret_values(
            "failed auth using token_super_secret_123 in request",
            &["token_super_secret_123"],
        );
        assert!(!redacted.contains("token_super_secret_123"));
        assert!(redacted.contains("[REDACTED]"));
    }

    #[test]
    fn permission_manifest_toml_roundtrip_and_validation() {
        let strict = AppPermissionManifest::from_preset("gojq-bin", ThreatProfilePreset::CliStrict);
        assert!(!strict.permissions.network);
        assert!(!strict.permissions.gpu);
        assert!(!strict.permissions.wayland);
        let serialized = toml::to_string_pretty(&strict).unwrap();
        assert!(serialized.contains("id = \"portadora.gojq-bin\""));
        assert!(serialized.contains("network = false"));
        let parsed: AppPermissionManifest = toml::from_str(&serialized).unwrap();
        assert_eq!(parsed, strict);
        assert!(parsed.validate().is_ok());
    }

    #[test]
    fn build_fingerprint_changes_when_any_provenance_input_changes() {
        let mut fp1 = BuildFingerprint {
            source_commit: Some("abc123".to_string()),
            pkgbuild_sha256: "deadbeef".to_string(),
            srcinfo_sha256: "cafebabe".to_string(),
            target_arch: "x86_64".to_string(),
            optimization_profile: OptimizationProfile::Generic,
            ..Default::default()
        };
        fp1.recompute_digest();
        let mut fp2 = fp1.clone();
        fp2.toolchain_image_digest = Some("sha256:1111".to_string());
        fp2.recompute_digest();
        assert_ne!(fp1.fingerprint_sha256, fp2.fingerprint_sha256);
    }

    #[test]
    fn sanitizes_single_line_metadata() {
        assert_eq!(
            sanitize_single_line("App\nExec=/bin/evil\r\n\tTool", 120),
            "App Exec=/bin/evil Tool"
        );
    }
}

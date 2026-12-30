//! Externalized Arch Linux -> Fedora 45 Dependency Translation Database + optional live `dnf5` resolver.
//!
//! Loads versioned mappings from `/usr/share/portadora/dependency-maps/fedora-45.toml` (root-owned,
//! `O_NOFOLLOW`, bounded <= 2 MiB, token-validated) with compile-time embedded fallback from
//! `data/dependency-maps/fedora-45.toml`.
//!
//! Explicitly separates:
//! 1. Package name matches (`resolution_layer = "package_name"`)
//! 2. RPM capability / `whatprovides` matches (`resolution_layer = "rpm_capability"`)
//! 3. ELF `DT_NEEDED` SONAME inspection (handled post-download by `elf.rs`)
//! 4. Actual ABI / GLIBC symbol version compatibility (handled post-download by `elf.rs`)

use crate::ir::{DependencyResolution, PackageIr};
use serde::Deserialize;
use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::Read;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;

const SYSTEM_DEP_MAP_PATH: &str = "/usr/share/portadora/dependency-maps/fedora-45.toml";
const EMBEDDED_FEDORA45_TOML: &str = include_str!("../data/dependency-maps/fedora-45.toml");
const MAX_DEP_MAP_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Clone, Deserialize)]
pub struct DependencyMapTarget {
    pub distribution: String,
    pub release: String,
    pub architecture: String,
    pub map_version: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DependencyMapEntry {
    pub arch_name: String,
    #[serde(default)]
    pub fedora_runtime: Vec<String>,
    #[serde(default)]
    pub fedora_devel: Vec<String>,
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(default = "default_confidence")]
    pub confidence: String,
    #[serde(default = "default_evidence")]
    pub evidence: String,
}

fn default_confidence() -> String {
    "verified".to_string()
}

fn default_evidence() -> String {
    "fedora-45-repoquery".to_string()
}

#[derive(Debug, Clone, Deserialize)]
pub struct DependencyMapFile {
    pub target: DependencyMapTarget,
    #[serde(default)]
    pub mapping: Vec<DependencyMapEntry>,
}

struct LoadedDependencyMap {
    version: String,
    source_tag: String,
    by_arch_lower: HashMap<String, DependencyMapEntry>,
}

static ACTIVE_DEP_MAP: OnceLock<LoadedDependencyMap> = OnceLock::new();

fn is_safe_fedora_pkg_token(tok: &str) -> bool {
    if tok.is_empty() || tok.len() > 128 {
        return false;
    }
    if let Some(grp) = tok.strip_prefix('@') {
        return !grp.is_empty()
            && !grp.starts_with('-')
            && grp
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    }
    let bytes = tok.as_bytes();
    if matches!(bytes[0], b'-' | b'.' | b'+') {
        return false;
    }
    bytes
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'+'))
}

fn is_safe_map_version(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 64
        && !v.starts_with('.')
        && !v.starts_with('-')
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Parses and strictly validates an externalized dependency map TOML string.
pub fn parse_dependency_map_toml(raw: &str) -> Result<DependencyMapFile, String> {
    let parsed: DependencyMapFile =
        toml::from_str(raw).map_err(|e| format!("Invalid dependency map TOML: {e}"))?;
    if !parsed.target.distribution.eq_ignore_ascii_case("fedora")
        || parsed.target.release != "45"
        || !matches!(parsed.target.architecture.as_str(), "x86_64" | "aarch64" | "any")
        || !is_safe_map_version(&parsed.target.map_version)
    {
        return Err("Unsupported or invalid [target] header in dependency map".to_string());
    }
    for entry in &parsed.mapping {
        if entry.arch_name.is_empty()
            || entry.arch_name.trim() != entry.arch_name
            || entry.arch_name.len() > 128
            || entry
                .arch_name
                .chars()
                .any(|c| c.is_control() || c.is_whitespace())
        {
            return Err(format!(
                "Invalid arch_name in dependency map: '{}'",
                entry.arch_name
            ));
        }
        for pkg in entry.fedora_runtime.iter().chain(entry.fedora_devel.iter()) {
            if !is_safe_fedora_pkg_token(pkg) {
                return Err(format!(
                    "Disallowed Fedora package token '{}' for Arch dep '{}'",
                    pkg, entry.arch_name
                ));
            }
        }
    }
    Ok(parsed)
}

fn load_dep_map_under_root_safe(
    root: &Path,
    rel_path: &Path,
    require_root_owner: bool,
) -> Option<DependencyMapFile> {
    use std::path::Component;
    if rel_path.is_absolute() {
        return None;
    }
    let parent_rel = rel_path.parent()?;
    let leaf_name = rel_path.file_name()?;
    let mut cur = root.to_path_buf();
    if require_root_owner {
        let root_meta = std::fs::symlink_metadata(&cur).ok()?;
        if root_meta.file_type().is_symlink()
            || !root_meta.is_dir()
            || root_meta.uid() != 0
            || (root_meta.mode() & 0o022) != 0
        {
            return None;
        }
    }
    for comp in parent_rel.components() {
        match comp {
            Component::Normal(seg) => {
                cur.push(seg);
                let dir_meta = std::fs::symlink_metadata(&cur).ok()?;
                if dir_meta.file_type().is_symlink()
                    || !dir_meta.is_dir()
                    || (dir_meta.mode() & 0o022) != 0
                    || (require_root_owner && dir_meta.uid() != 0)
                {
                    return None;
                }
            }
            _ => return None,
        }
    }
    let full_leaf = cur.join(leaf_name);
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
        .open(&full_leaf)
        .ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_DEP_MAP_BYTES {
        return None;
    }
    // System vendor map under /usr/share/portadora MUST be root-owned and neither group- nor world-writable.
    if (meta.mode() & 0o022) != 0 || (require_root_owner && meta.uid() != 0) {
        return None;
    }
    let mut raw = String::new();
    file.by_ref()
        .take(MAX_DEP_MAP_BYTES + 1)
        .read_to_string(&mut raw)
        .ok()?;
    if (raw.len() as u64) > MAX_DEP_MAP_BYTES {
        return None;
    }
    parse_dependency_map_toml(&raw).ok()
}

fn load_system_dep_map_safe(path: &Path) -> Option<DependencyMapFile> {
    let rel = path.strip_prefix("/").ok()?;
    load_dep_map_under_root_safe(Path::new("/"), rel, true)
}

fn build_loaded_map(parsed: DependencyMapFile, source_tag: &str) -> LoadedDependencyMap {
    let mut by_arch_lower = HashMap::with_capacity(parsed.mapping.len());
    for entry in parsed.mapping {
        by_arch_lower.insert(entry.arch_name.to_ascii_lowercase(), entry);
    }
    LoadedDependencyMap {
        version: parsed.target.map_version,
        source_tag: source_tag.to_string(),
        by_arch_lower,
    }
}

fn active_map() -> &'static LoadedDependencyMap {
    ACTIVE_DEP_MAP.get_or_init(|| {
        if let Some(sys_map) = load_system_dep_map_safe(Path::new(SYSTEM_DEP_MAP_PATH)) {
            return build_loaded_map(sys_map, "external_dep_map");
        }
        let embedded = parse_dependency_map_toml(EMBEDDED_FEDORA45_TOML)
            .expect("embedded fedora-45.toml dependency map must be valid");
        build_loaded_map(embedded, "embedded_dep_map")
    })
}

/// Returns the version identifier of the active Fedora dependency map (included in `AuditFingerprint`).
pub fn active_dependency_map_version() -> String {
    active_map().version.clone()
}

/// Strips Arch version constraints (`foo>=1.2`, `bar=3`, `baz: description`) cleanly.
pub fn strip_arch_dep_constraint(raw: &str) -> String {
    let before_colon = raw.split(':').next().unwrap_or(raw).trim();
    let end = before_colon
        .find(|c: char| matches!(c, '>' | '<' | '='))
        .unwrap_or(before_colon.len());
    before_colon[..end].trim().to_string()
}

/// Translates a single Arch package name into Fedora 45 RPM package(s).
/// When `probe_live_dnf5` is true, falls back to `dnf5 repoquery --whatprovides` if absent from the map.
pub fn translate_arch_dep(
    raw_arch_dep: &str,
    is_build_dep: bool,
    probe_live_dnf5: bool,
) -> DependencyResolution {
    let arch_name = strip_arch_dep_constraint(raw_arch_dep);
    let role = if is_build_dep { "build" } else { "runtime" }.to_string();
    let map = active_map();

    if let Some(entry) = map.by_arch_lower.get(&arch_name.to_ascii_lowercase()) {
        let pkgs: Vec<String> = if is_build_dep {
            entry.fedora_devel.clone()
        } else {
            entry.fedora_runtime.clone()
        };
        let installed = if probe_live_dnf5 {
            check_rpm_installed(&pkgs)
        } else {
            None
        };
        return DependencyResolution {
            arch_name,
            role,
            fedora_packages: pkgs,
            source: map.source_tag.clone(),
            installed_on_host: installed,
            confidence: entry.confidence.clone(),
            evidence: entry.evidence.clone(),
            resolution_layer: "package_name".to_string(),
            capabilities: entry.capabilities.clone(),
        };
    }

    if probe_live_dnf5 {
        if let Some(found) = query_dnf5_whatprovides(&arch_name) {
            let installed = check_rpm_installed(&found);
            return DependencyResolution {
                arch_name,
                role,
                fedora_packages: found,
                source: "dnf5_repoquery".to_string(),
                installed_on_host: installed,
                confidence: "repoquery".to_string(),
                evidence: "dnf5-whatprovides".to_string(),
                resolution_layer: "rpm_capability".to_string(),
                capabilities: Vec::new(),
            };
        }
    }

    // Heuristic: `python-*` in Arch -> `python3-*` in Fedora (labeled honestly as "heuristic")
    if let Some(rest) = arch_name.strip_prefix("python-") {
        if !rest.is_empty()
            && rest.len() <= 96
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'+'))
            && !rest.starts_with('-')
        {
            let candidate = format!("python3-{rest}");
            let installed = if probe_live_dnf5 {
                check_rpm_installed(std::slice::from_ref(&candidate))
            } else {
                None
            };
            return DependencyResolution {
                arch_name,
                role,
                fedora_packages: vec![candidate],
                source: "heuristic".to_string(),
                installed_on_host: installed,
                confidence: "heuristic".to_string(),
                evidence: "python-prefix-heuristic".to_string(),
                resolution_layer: "heuristic".to_string(),
                capabilities: Vec::new(),
            };
        }
    }

    DependencyResolution {
        arch_name,
        role,
        fedora_packages: Vec::new(),
        source: "unmapped".to_string(),
        installed_on_host: None,
        confidence: "unmapped".to_string(),
        evidence: "none".to_string(),
        resolution_layer: "unmapped".to_string(),
        capabilities: Vec::new(),
    }
}

/// Resolves runtime (`depends`), build (`makedepends`), and test (`checkdepends`) dependencies of a `PackageIr`.
/// `optdepends` are intentionally preserved separately in `PackageIr` and NEVER promoted into required runtime deps.
pub fn resolve_package_dependencies(
    ir: &PackageIr,
    probe_live_dnf5: bool,
) -> Vec<DependencyResolution> {
    let mut out = Vec::new();
    for dep in &ir.depends {
        out.push(translate_arch_dep(dep, false, probe_live_dnf5));
    }
    for mdep in &ir.makedepends {
        out.push(translate_arch_dep(mdep, true, probe_live_dnf5));
    }
    for cdep in &ir.checkdepends {
        let mut r = translate_arch_dep(cdep, true, probe_live_dnf5);
        r.role = "check".to_string();
        out.push(r);
    }
    out
}

fn check_rpm_installed(pkgs: &[String]) -> Option<bool> {
    if pkgs.is_empty() {
        return None;
    }
    for p in pkgs {
        if p.starts_with('@') {
            continue;
        }
        let status = Command::new("/usr/bin/rpm")
            .args(["-q", "--quiet", "--", p])
            .status()
            .ok()?;
        if !status.success() {
            return Some(false);
        }
    }
    Some(true)
}

fn query_dnf5_whatprovides(name: &str) -> Option<Vec<String>> {
    // Only allow safe RPM identifier tokens (never leading `-`)
    if name.is_empty()
        || name.starts_with('-')
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'+'))
    {
        return None;
    }
    let out = Command::new("/usr/bin/dnf5")
        .args([
            "-q",
            "--cacheonly",
            "repoquery",
            "--qf",
            "%{name}\n",
            "--whatprovides",
            name,
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let first = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())?
        .to_string();
    Some(vec![first])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_common_arch_runtime_and_devel_deps() {
        assert_eq!(active_dependency_map_version(), "fedora-45-2026.12.15");

        let rt = translate_arch_dep("openssl>=3.0", false, false);
        assert_eq!(rt.arch_name, "openssl");
        assert_eq!(rt.fedora_packages, vec!["openssl-libs"]);
        assert!(matches!(rt.source.as_str(), "external_dep_map" | "embedded_dep_map"));
        assert_eq!(rt.confidence, "verified");
        assert_eq!(rt.resolution_layer, "package_name");
        assert!(rt.capabilities.iter().any(|c| c.contains("libssl.so.3")));

        let dev = translate_arch_dep("openssl", true, false);
        assert_eq!(dev.fedora_packages, vec!["openssl-devel"]);

        // Verify all 11 newly audited Fedora 45 dependencies map cleanly from external TOML
        for (arch, expected_rt) in [
            ("libgcc", "libgcc"),
            ("util-linux-libs", "libuuid"),
            ("xdg-user-dirs", "xdg-user-dirs"),
            ("libayatana-appindicator", "libayatana-appindicator-gtk3"),
            ("at-spi2-atk", "at-spi2-atk"),
            ("libsm", "libSM"),
            ("dconf", "dconf"),
            ("imagemagick", "ImageMagick"),
            ("libnm", "NetworkManager-libnm"),
            ("ocl-icd", "ocl-icd"),
            ("dbus-glib", "dbus-glib"),
        ] {
            let res = translate_arch_dep(arch, false, false);
            assert!(
                res.fedora_packages.iter().any(|p| p == expected_rt),
                "expected {arch} -> {expected_rt}, got {:?}",
                res.fedora_packages
            );
            assert_eq!(res.confidence, "verified");
        }

        let qt = translate_arch_dep("qt6-base", false, false);
        assert_eq!(qt.fedora_packages, vec!["qt6-qtbase"]);

        let x11 = translate_arch_dep("libx11", false, false);
        assert_eq!(x11.fedora_packages, vec!["libX11"]);

        let py = translate_arch_dep("python-click", false, false);
        assert_eq!(py.fedora_packages, vec!["python3-click"]);
        assert_eq!(py.resolution_layer, "heuristic");

        // Malicious or invalid python-* suffixes must NOT produce heuristic fedora packages
        for bad_py in [
            "python--evil",
            "python-foo bar /etc/shadow",
            "python-foo%macro",
            "python-",
        ] {
            let r = translate_arch_dep(bad_py, false, false);
            assert!(
                r.fedora_packages.is_empty(),
                "expected unmapped empty fedora_packages for {bad_py:?}, got {:?}",
                r.fedora_packages
            );
            assert_eq!(r.source, "unmapped");
        }

        let sd = translate_arch_dep("systemd", false, false);
        assert_eq!(sd.fedora_packages, vec!["systemd"]);

        let unknown = translate_arch_dep("arch-only-weird-lib-xyz", false, false);
        assert_eq!(unknown.source, "unmapped");
        assert_eq!(unknown.resolution_layer, "unmapped");
        assert!(unknown.fedora_packages.is_empty());

        // Direct negative guard test for query_dnf5_whatprovides (leading '-', whitespace, empty, invalid chars)
        for bad_q in ["", "-evil", "--help", "foo bar", "foo;id", "foo/bar"] {
            assert_eq!(
                query_dnf5_whatprovides(bad_q),
                None,
                "query_dnf5_whatprovides must reject {bad_q:?}"
            );
        }
    }

    #[test]
    fn external_dependency_map_parser_rejects_malicious_tokens_and_bad_targets() {
        let evil = r#"
[target]
distribution = "fedora"
release = "45"
architecture = "x86_64"
map_version = "evil-1"

[[mapping]]
arch_name = "foo"
fedora_runtime = ["glibc; rm -rf /"]
"#;
        assert!(parse_dependency_map_toml(evil).is_err());

        let macro_inj = r#"
[target]
distribution = "fedora"
release = "45"
architecture = "x86_64"
map_version = "evil-2"

[[mapping]]
arch_name = "foo"
fedora_runtime = ["%{expand:pwn}"]
"#;
        assert!(parse_dependency_map_toml(macro_inj).is_err());

        // Leading '-' in @group token, wrong Fedora release, and multiline map_version MUST be rejected
        for bad_toml in [
            r#"
[target]
distribution = "fedora"
release = "45"
architecture = "x86_64"
map_version = "bad-group"

[[mapping]]
arch_name = "foo"
fedora_runtime = ["@--evil"]
"#,
            r#"
[target]
distribution = "fedora"
release = "44"
architecture = "x86_64"
map_version = "wrong-rel"
"#,
            r#"
[target]
distribution = "fedora"
release = "45"
architecture = "x86_64"
map_version = "line1\nline2"
"#,
        ] {
            assert!(
                parse_dependency_map_toml(bad_toml).is_err(),
                "expected rejection for:\n{bad_toml}"
            );
        }

        // Non-root file in temp dir must fail root-required system loader
        let td = tempfile::TempDir::new().unwrap();
        let non_root = td.path().join("fedora-45.toml");
        std::fs::write(&non_root, EMBEDDED_FEDORA45_TOML).unwrap();
        assert!(load_system_dep_map_safe(&non_root).is_none());

        // Exercise ancestor-symlink, leaf-symlink, and group/world-writable (0o022) checks directly
        use std::os::unix::fs::{symlink, PermissionsExt};
        let safe_dir = td.path().join("safe/sub");
        std::fs::create_dir_all(&safe_dir).unwrap();
        std::fs::set_permissions(td.path().join("safe"), std::fs::Permissions::from_mode(0o755))
            .unwrap();
        std::fs::set_permissions(&safe_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        let map_file = safe_dir.join("fedora-45.toml");
        std::fs::write(&map_file, EMBEDDED_FEDORA45_TOML).unwrap();
        std::fs::set_permissions(&map_file, std::fs::Permissions::from_mode(0o644)).unwrap();

        assert!(
            load_dep_map_under_root_safe(td.path(), Path::new("safe/sub/fedora-45.toml"), false)
                .is_some(),
            "0755 dirs + 0644 file should load under non-root test policy"
        );

        // Group-writable file (0664) MUST be rejected
        std::fs::set_permissions(&map_file, std::fs::Permissions::from_mode(0o664)).unwrap();
        assert!(
            load_dep_map_under_root_safe(td.path(), Path::new("safe/sub/fedora-45.toml"), false)
                .is_none()
        );
        std::fs::set_permissions(&map_file, std::fs::Permissions::from_mode(0o644)).unwrap();

        // Group-writable ancestor directory (0775) MUST be rejected
        std::fs::set_permissions(&safe_dir, std::fs::Permissions::from_mode(0o775)).unwrap();
        assert!(
            load_dep_map_under_root_safe(td.path(), Path::new("safe/sub/fedora-45.toml"), false)
                .is_none()
        );
        std::fs::set_permissions(&safe_dir, std::fs::Permissions::from_mode(0o755)).unwrap();

        // Symlinked ancestor directory MUST be rejected
        symlink(&safe_dir, td.path().join("sym_sub")).unwrap();
        assert!(
            load_dep_map_under_root_safe(td.path(), Path::new("sym_sub/fedora-45.toml"), false)
                .is_none()
        );

        // Symlinked leaf file MUST be rejected
        symlink(&map_file, safe_dir.join("link.toml")).unwrap();
        assert!(
            load_dep_map_under_root_safe(td.path(), Path::new("safe/sub/link.toml"), false)
                .is_none()
        );
    }
}

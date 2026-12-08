//! Kernel / Driver Gate (`akmods` critical/optional classification + Secure Boot MOK check).

use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::Command;

use blaze_generations::manifest::GenerationStatus;
use blaze_generations::registry::GenerationStore;
use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::archive::{ensure_mutate_allowed_for_euid, resolve_gen_root, PinOptions};
use crate::error::PinError;

const LOCK_FILE_SYSTEM: &str = "/run/blaze-driver-gate.lock";

/// Criticality tier for kernel module builders (`04-kernel-surucu-kapisi.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DriverTier {
    Critical,
    Optional,
}

/// Verification result for one installed akmod package against the target kernel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriverBuildResult {
    pub kmod: String,
    pub tier: DriverTier,
    pub built_ok: bool,
    pub module_path: Option<String>,
    pub reason: Option<String>,
}

/// Outcome report produced by `run_driver_gate`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriverGateReport {
    pub new_kernel: String,
    pub prev_kernel: Option<String>,
    pub secure_boot_enabled: bool,
    pub mok_enrolled: Option<bool>,
    pub nvidia_gpu_present: bool,
    pub blocked: bool,
    pub critical_failures: Vec<String>,
    pub optional_failures: Vec<String>,
    pub results: Vec<DriverBuildResult>,
}

/// Configurable external tool and sysfs paths for production execution and deterministic testing.
#[derive(Debug, Clone)]
pub struct DriverGateConfig {
    pub new_kernel: String,
    pub prev_kernel: Option<String>,
    pub gen_id: Option<String>,
    pub akmods_bin: PathBuf,
    pub mokutil_bin: PathBuf,
    pub grubby_bin: PathBuf,
    pub pci_devices_dir: PathBuf,
    pub critical_overrides: Vec<String>,
}

impl DriverGateConfig {
    /// Builds default configuration honoring environment overrides (`BLAZE_AKMODS_BIN`, etc.).
    pub fn from_env(new_kernel: String, prev_kernel: Option<String>, gen_id: Option<String>) -> Self {
        let env_path = |var: &str, default: &str| -> PathBuf {
            std::env::var_os(var)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(default))
        };
        let env_critical = std::env::var("BLAZE_DRIVER_GATE_CRITICAL")
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        Self {
            new_kernel,
            prev_kernel,
            gen_id,
            akmods_bin: env_path("BLAZE_AKMODS_BIN", "/usr/bin/akmods"),
            mokutil_bin: env_path("BLAZE_MOKUTIL_BIN", "/usr/bin/mokutil"),
            grubby_bin: env_path("BLAZE_GRUBBY_BIN", "/usr/bin/grubby"),
            pci_devices_dir: env_path("BLAZE_PCI_DEVICES_DIR", "/sys/bus/pci/devices"),
            critical_overrides: env_critical,
        }
    }
}

struct GateLock {
    _file: File,
}

impl GateLock {
    fn acquire(opts: &PinOptions) -> Result<Self, PinError> {
        let lock_path = if opts.target_root == Path::new("/") {
            PathBuf::from(LOCK_FILE_SYSTEM)
        } else {
            opts.target_root.join(".blaze-driver-gate.lock")
        };
        if let Some(parent) = lock_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .mode(0o600)
            .open(&lock_path)?;
        let fd = file.as_raw_fd();
        loop {
            let rc = unsafe { libc::flock(fd, libc::LOCK_EX) };
            if rc == 0 {
                return Ok(Self { _file: file });
            }
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() != Some(libc::EINTR) {
                return Err(PinError::Io(err));
            }
        }
    }
}

/// Scans `<pci_devices_dir>/*` for an NVIDIA PCI display controller (`vendor=0x10de`, `class=0x03*`).
pub fn has_nvidia_pci_device(pci_devices_dir: &Path) -> bool {
    let Ok(rd) = fs::read_dir(pci_devices_dir) else {
        return false;
    };
    for entry in rd.flatten() {
        let dev = entry.path();
        let Ok(vendor) = fs::read_to_string(dev.join("vendor")) else {
            continue;
        };
        let Ok(class) = fs::read_to_string(dev.join("class")) else {
            continue;
        };
        if vendor.trim().eq_ignore_ascii_case("0x10de")
            && class.trim().to_ascii_lowercase().starts_with("0x03")
        {
            return true;
        }
    }
    false
}

/// Reads `<target_root>/etc/blazeos/critical-akmods.d/*.conf` for explicit critical kmod names.
pub fn discover_critical_akmod_configs(target_root: &Path) -> Vec<String> {
    let dir = target_root.join("etc/blazeos/critical-akmods.d");
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut set = BTreeSet::new();
    let mut paths: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("conf"))
        .collect();
    paths.sort();
    for path in paths {
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        for raw in content.lines() {
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            set.insert(trimmed.to_owned());
        }
    }
    set.into_iter().collect()
}

/// Lists installed akmod names under `<target_root>/usr/src/akmods/*-kmod.latest`.
pub fn discover_installed_akmods(target_root: &Path) -> Vec<String> {
    let dir = target_root.join("usr/src/akmods");
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut set = BTreeSet::new();
    for entry in rd.flatten() {
        let name = entry.file_name();
        let Some(s) = name.to_str() else {
            continue;
        };
        if let Some(kmod) = s.strip_suffix("-kmod.latest") {
            if !kmod.is_empty() {
                set.insert(kmod.to_owned());
            }
        }
    }
    set.into_iter().collect()
}

fn classify_kmod(kmod: &str, nvidia_present: bool, critical_overrides: &[String]) -> DriverTier {
    if critical_overrides
        .iter()
        .any(|o| o.eq_ignore_ascii_case(kmod))
    {
        return DriverTier::Critical;
    }
    if kmod.eq_ignore_ascii_case("nvidia") && nvidia_present {
        return DriverTier::Critical;
    }
    if kmod.eq_ignore_ascii_case("zfs") {
        return DriverTier::Critical;
    }
    DriverTier::Optional
}

fn expected_module_prefixes(kmod: &str) -> Vec<String> {
    if kmod.eq_ignore_ascii_case("nvidia") {
        vec!["nvidia.ko".into()]
    } else if kmod.eq_ignore_ascii_case("VirtualBox") {
        vec!["vboxdrv.ko".into()]
    } else {
        vec![format!("{}.ko", kmod.to_ascii_lowercase())]
    }
}

fn locate_built_module(target_root: &Path, kver: &str, kmod: &str) -> Option<PathBuf> {
    let prefixes = expected_module_prefixes(kmod);
    for mod_base in [
        target_root.join(format!("lib/modules/{kver}")),
        target_root.join(format!("usr/lib/modules/{kver}")),
    ] {
        if !mod_base.is_dir() {
            continue;
        }
        for entry in WalkDir::new(&mod_base).follow_links(false).into_iter().flatten() {
            if !entry.file_type().is_file() {
                continue;
            }
            let Some(name) = entry.file_name().to_str() else {
                continue;
            };
            if prefixes.iter().any(|p| {
                name == p || name.starts_with(&format!("{p}."))
            }) {
                return Some(entry.path().to_path_buf());
            }
        }
    }
    None
}

fn check_secure_boot_and_mok(target_root: &Path, mokutil_bin: &Path) -> (bool, Option<bool>, Option<String>) {
    if !mokutil_bin.is_file() {
        return (false, None, None);
    }
    let Ok(sb_out) = Command::new(mokutil_bin).arg("--sb-state").output() else {
        return (false, None, None);
    };
    let sb_text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&sb_out.stdout),
        String::from_utf8_lossy(&sb_out.stderr)
    );
    let enabled = sb_text.contains("SecureBoot enabled")
        && !sb_text.contains("validation is disabled");
    if !enabled {
        return (false, None, None);
    }

    let cert_candidates = [
        target_root.join("etc/pki/akmods/certs/public_key.der"),
        target_root.join("etc/pki/akmods/certs/public_key.pem"),
    ];
    let Some(cert) = cert_candidates.into_iter().find(|p| p.is_file()) else {
        return (
            true,
            Some(false),
            Some("Secure Boot açık ve MOK kaydı bulunamadı (/etc/pki/akmods/certs eksik)".into()),
        );
    };

    match Command::new(mokutil_bin).args(["--test-key"]).arg(&cert).output() {
        Ok(out) => {
            let txt = format!(
                "{}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            // Upstream `mokutil --test-key` exits 1 with "<cert> is already enrolled"
            // and exits 0 with "<cert> is not enrolled", so parse output explicitly.
            let enrolled = !txt.contains("not enrolled")
                && (txt.contains("is already enrolled") || txt.contains("enrolled"));
            if enrolled {
                (true, Some(true), None)
            } else {
                (
                    true,
                    Some(false),
                    Some("Secure Boot açık ve MOK kaydı bulunamadı".into()),
                )
            }
        }
        Err(err) => (
            true,
            Some(false),
            Some(format!("Secure Boot açık ancak MOK doğrulaması yapılamadı: {err}")),
        ),
    }
}

fn hold_previous_default_kernel(
    opts: &PinOptions,
    grubby_bin: &Path,
    prev_kver: Option<&str>,
) -> Result<(), PinError> {
    let Some(prev) = prev_kver else {
        return Ok(());
    };
    if !grubby_bin.is_file() {
        return Err(PinError::CommandFailed {
            cmd: grubby_bin.display().to_string(),
            reason: "grubby binary missing when holding previous kernel".into(),
        });
    }
    let vmlinuz = opts.boot_root.join(format!("vmlinuz-{prev}"));
    let arg = format!("--set-default={}", vmlinuz.display());
    let out = Command::new(grubby_bin).arg(&arg).output().map_err(|e| PinError::CommandFailed {
        cmd: format!("{} {arg}", grubby_bin.display()),
        reason: e.to_string(),
    })?;
    if !out.status.success() {
        return Err(PinError::CommandFailed {
            cmd: format!("{} {arg}", grubby_bin.display()),
            reason: String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        });
    }
    Ok(())
}

fn record_driver_failed_on_generation(
    opts: &PinOptions,
    gen_id: Option<&str>,
    detail: &str,
) -> Result<(), PinError> {
    let Some(id) = gen_id else {
        return Ok(());
    };
    let gen_root = resolve_gen_root(opts);
    if !gen_root.join("registry.json").is_file() {
        return Ok(());
    }
    let store = GenerationStore::new(gen_root);
    let Ok(manifest) = store.load_manifest(id) else {
        return Ok(());
    };
    let note = format!("DRIVER_FAILED: {detail}");
    store.update_kernel_artifacts(id, manifest.active_kernel, manifest.artifacts, Some(&note))?;
    if !matches!(manifest.status, GenerationStatus::Bad | GenerationStatus::Good | GenerationStatus::RolledBack) {
        store.transition(id, GenerationStatus::Bad, Some(&note))?;
    }
    Ok(())
}

/// Executes the single-instance locked Kernel / Driver Gate (`akmods --kernels <NEW_KVER>`).
/// Holds the previous default kernel via `grubby` and marks `gen_id` `bad` (`DRIVER_FAILED`)
/// whenever a critical kmod or Secure Boot / MOK requirement fails.
pub fn run_driver_gate(
    opts: &PinOptions,
    cfg: &DriverGateConfig,
) -> Result<DriverGateReport, PinError> {
    let euid = unsafe { libc::geteuid() };
    ensure_mutate_allowed_for_euid(opts, euid)?;
    let _lock = GateLock::acquire(opts)?;

    let kmods = discover_installed_akmods(&opts.target_root);
    let nvidia_gpu_present = has_nvidia_pci_device(&cfg.pci_devices_dir);
    let (secure_boot_enabled, mok_enrolled, sb_error) =
        check_secure_boot_and_mok(&opts.target_root, &cfg.mokutil_bin);

    let mut effective_critical = cfg.critical_overrides.clone();
    effective_critical.extend(discover_critical_akmod_configs(&opts.target_root));

    let classified: Vec<(String, DriverTier)> = kmods
        .into_iter()
        .map(|k| {
            let tier = classify_kmod(&k, nvidia_gpu_present, &effective_critical);
            (k, tier)
        })
        .collect();

    if classified.is_empty() {
        return Ok(DriverGateReport {
            new_kernel: cfg.new_kernel.clone(),
            prev_kernel: cfg.prev_kernel.clone(),
            secure_boot_enabled,
            mok_enrolled,
            nvidia_gpu_present,
            blocked: false,
            critical_failures: Vec::new(),
            optional_failures: Vec::new(),
            results: Vec::new(),
        });
    }

    let has_critical = classified.iter().any(|(_, t)| *t == DriverTier::Critical);
    if has_critical {
        if let Some(sb_reason) = sb_error {
            let mut full_reason = sb_reason;
            if let Err(hold_err) =
                hold_previous_default_kernel(opts, &cfg.grubby_bin, cfg.prev_kernel.as_deref())
            {
                full_reason.push_str(&format!("; fallback hold warning: {hold_err}"));
            }
            let _ = record_driver_failed_on_generation(opts, cfg.gen_id.as_deref(), &full_reason);
            return Err(PinError::DriverGateBlocked {
                kver: cfg.new_kernel.clone(),
                reason: full_reason,
            });
        }
    }

    let mut results = Vec::new();
    let mut critical_failures = Vec::new();
    let mut optional_failures = Vec::new();

    for (kmod, tier) in classified {
        // Note: `/usr/bin/akmods` may return exit 0 even when a module failed to build,
        // so we ALWAYS verify the real `.ko*` artifact exists under `/lib/modules/<new_kver>/`.
        let cmd_out = Command::new(&cfg.akmods_bin)
            .args(["--kernels", &cfg.new_kernel, "--akmod", &kmod])
            .output();

        let (cmd_ok, cmd_msg) = match cmd_out {
            Ok(out) if out.status.success() => (true, None),
            Ok(out) => (
                false,
                Some(format!(
                    "akmods exited {}: {}",
                    out.status,
                    String::from_utf8_lossy(&out.stderr).trim()
                )),
            ),
            Err(e) => (false, Some(format!("failed to invoke akmods: {e}"))),
        };

        let mod_path = locate_built_module(&opts.target_root, &cfg.new_kernel, &kmod);
        let built_ok = cmd_ok && mod_path.is_some();
        let reason = if built_ok {
            None
        } else {
            Some(cmd_msg.unwrap_or_else(|| {
                format!(
                    "compiled module not found under lib/modules/{} for {kmod}",
                    cfg.new_kernel
                )
            }))
        };

        if !built_ok {
            let msg = format!("{kmod}: {}", reason.as_deref().unwrap_or("build failed"));
            match tier {
                DriverTier::Critical => critical_failures.push(msg),
                DriverTier::Optional => optional_failures.push(msg),
            }
        }

        results.push(DriverBuildResult {
            kmod,
            tier,
            built_ok,
            module_path: mod_path.map(|p| p.display().to_string()),
            reason,
        });
    }

    if !critical_failures.is_empty() {
        let mut joined = critical_failures.join("; ");
        if let Err(hold_err) =
            hold_previous_default_kernel(opts, &cfg.grubby_bin, cfg.prev_kernel.as_deref())
        {
            joined.push_str(&format!("; fallback hold warning: {hold_err}"));
        }
        let _ = record_driver_failed_on_generation(opts, cfg.gen_id.as_deref(), &joined);
        return Err(PinError::DriverGateBlocked {
            kver: cfg.new_kernel.clone(),
            reason: joined,
        });
    }

    Ok(DriverGateReport {
        new_kernel: cfg.new_kernel.clone(),
        prev_kernel: cfg.prev_kernel.clone(),
        secure_boot_enabled,
        mok_enrolled,
        nvidia_gpu_present,
        blocked: false,
        critical_failures,
        optional_failures,
        results,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use tempfile::TempDir;

    #[test]
    fn critical_akmods_d_config_promotes_custom_kmod_to_critical_and_blocks() {
        let tmp = TempDir::new().unwrap();
        let target = tmp.path().join("target");
        let boot = tmp.path().join("boot");
        let gen_root = tmp.path().join("gen");
        let state = tmp.path().join("state");
        fs::create_dir_all(target.join("usr/src/akmods")).unwrap();
        fs::create_dir_all(target.join("etc/blazeos/critical-akmods.d")).unwrap();
        fs::create_dir_all(&boot).unwrap();
        fs::create_dir_all(&state).unwrap();

        fs::write(target.join("usr/src/akmods/failtest-kmod.latest"), "1.0\n").unwrap();
        fs::write(
            target.join("etc/blazeos/critical-akmods.d/failtest.conf"),
            "# comment\nfailtest\n",
        )
        .unwrap();
        fs::write(boot.join("vmlinuz-7.3.6-old"), b"OLD").unwrap();

        let akmods = tmp.path().join("mock-akmods");
        fs::write(&akmods, "#!/bin/sh\nexit 1\n").unwrap();
        fs::set_permissions(&akmods, fs::Permissions::from_mode(0o755)).unwrap();

        let grubby = tmp.path().join("mock-grubby");
        let marker = tmp.path().join("grubby.called");
        fs::write(
            &grubby,
            format!("#!/bin/sh\necho \"$*\" > {}\nexit 0\n", marker.display()),
        )
        .unwrap();
        fs::set_permissions(&grubby, fs::Permissions::from_mode(0o755)).unwrap();

        let opts = PinOptions {
            target_root: target,
            boot_root: boot,
            gen_root: Some(gen_root),
            state_dir: state,
        };
        let mut cfg = DriverGateConfig::from_env(
            "7.3.9-fail".into(),
            Some("7.3.6-old".into()),
            None,
        );
        cfg.akmods_bin = akmods;
        cfg.mokutil_bin = tmp.path().join("missing-mokutil");
        cfg.grubby_bin = grubby;
        cfg.pci_devices_dir = tmp.path().join("no-pci");

        let err = run_driver_gate(&opts, &cfg).unwrap_err();
        assert!(matches!(err, PinError::DriverGateBlocked { .. }));
        assert!(fs::read_to_string(&marker)
            .unwrap()
            .contains("--set-default="));
    }
}

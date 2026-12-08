//! Tier 1 pluggable System Health checks (`/usr/lib/blaze/health-check/{required.d,wanted.d}`)
//! with `/etc/blaze/health-check/` overrides and `/dev/null` masks.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use crate::error::BootStateError;
use crate::machine::BootStateOptions;

/// Default vendor health-check directory relative to `target_root`.
pub const DEFAULT_USR_HEALTH_DIR: &str = "usr/lib/blaze/health-check";
/// Default administrator override/mask directory relative to `target_root`.
pub const DEFAULT_ETC_HEALTH_DIR: &str = "etc/blaze/health-check";
/// Exit status returned by a health script to indicate an intentionally skipped check.
pub const EXIT_CHECK_SKIPPED: i32 = 77;
const DEFAULT_REQUIRED_TIMEOUT_SECS: u64 = 30;
const DEFAULT_WANTED_TIMEOUT_SECS: u64 = 15;
const HISTORY_MAX_LINES: usize = 32;
const OUTPUT_MAX_BYTES: usize = 4096;

/// Priority tier of a System Health check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HealthTier {
    Required,
    Wanted,
}

/// Execution outcome of an individual System Health script.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HealthCheckStatus {
    Passed,
    Skipped,
    Failed,
    TimedOut,
}

/// Structured result of one executed health-check script.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthCheckItem {
    pub name: String,
    pub tier: HealthTier,
    pub status: HealthCheckStatus,
    pub exit_code: Option<i32>,
    pub duration_ms: u64,
    pub script_path: String,
    pub output: String,
}

/// Full Tier 1 System Health verification report stored under `/var/lib/blaze/health/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemHealthReport {
    pub schema_version: u32,
    pub checked_at: String,
    pub boot_id: Option<String>,
    pub generation_id: Option<String>,
    pub required_passed: bool,
    pub wanted_warnings: usize,
    pub failed_required: Vec<String>,
    pub failed_wanted: Vec<String>,
    pub checks: Vec<HealthCheckItem>,
}

/// Options controlling System Health script discovery, timeouts, and persistence.
#[derive(Debug, Clone)]
pub struct HealthRunOptions {
    pub usr_health_dir: Option<PathBuf>,
    pub etc_health_dir: Option<PathBuf>,
    pub required_timeout_secs: u64,
    pub wanted_timeout_secs: u64,
    pub run_wanted: bool,
    pub persist_report: bool,
}

impl Default for HealthRunOptions {
    fn default() -> Self {
        let env_timeout = std::env::var("BLAZE_HEALTH_TIMEOUT_SECS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .filter(|&v| v > 0);
        Self {
            usr_health_dir: None,
            etc_health_dir: None,
            required_timeout_secs: env_timeout.unwrap_or(DEFAULT_REQUIRED_TIMEOUT_SECS),
            wanted_timeout_secs: env_timeout.unwrap_or(DEFAULT_WANTED_TIMEOUT_SECS),
            run_wanted: true,
            persist_report: true,
        }
    }
}

impl HealthRunOptions {
    /// Resolves `<target_root>/usr/lib/blaze/health-check` unless overridden.
    pub fn resolve_usr_dir(&self, target_root: &Path) -> PathBuf {
        self.usr_health_dir
            .clone()
            .unwrap_or_else(|| target_root.join(DEFAULT_USR_HEALTH_DIR))
    }

    /// Resolves `<target_root>/etc/blaze/health-check` unless overridden.
    pub fn resolve_etc_dir(&self, target_root: &Path) -> PathBuf {
        self.etc_health_dir
            .clone()
            .unwrap_or_else(|| target_root.join(DEFAULT_ETC_HEALTH_DIR))
    }
}

fn is_ignored_script_name(name: &str) -> bool {
    name.is_empty()
        || name.starts_with('.')
        || name.ends_with('~')
        || [".bak", ".rpmsave", ".rpmnew", ".orig"]
            .iter()
            .any(|sfx| name.ends_with(sfx))
}

fn is_dev_null_mask(path: &Path) -> bool {
    if let Ok(target) = fs::read_link(path) {
        if target == Path::new("/dev/null") {
            return true;
        }
    }
    matches!(fs::canonicalize(path), Ok(c) if c == Path::new("/dev/null"))
}

/// Discovers runnable scripts in `<usr_base>/<subdir>` and `<etc_base>/<subdir>`,
/// applying `/etc` overrides and `/dev/null` masks deterministically.
pub fn discover_tier_scripts(
    usr_base: &Path,
    etc_base: &Path,
    subdir: &str,
) -> Result<Vec<(String, PathBuf)>, BootStateError> {
    let mut selected: BTreeMap<String, PathBuf> = BTreeMap::new();

    let usr_dir = usr_base.join(subdir);
    if usr_dir.is_dir() {
        for entry in fs::read_dir(&usr_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                continue;
            }
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if is_ignored_script_name(&name) || is_dev_null_mask(&path) {
                continue;
            }
            selected.insert(name, path);
        }
    }

    let etc_dir = etc_base.join(subdir);
    if etc_dir.is_dir() {
        for entry in fs::read_dir(&etc_dir)? {
            let entry = entry?;
            let path = entry.path();
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if is_ignored_script_name(&name) {
                continue;
            }
            if is_dev_null_mask(&path) {
                selected.remove(&name);
                continue;
            }
            if path.is_dir() {
                continue;
            }
            selected.insert(name, path);
        }
    }

    Ok(selected.into_iter().collect())
}

fn truncate_utf8(raw: &[u8], max_bytes: usize) -> String {
    let s = String::from_utf8_lossy(raw);
    let trimmed = s.trim();
    if trimmed.len() <= max_bytes {
        return trimmed.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !trimmed.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...(truncated)", &trimmed[..end])
}

fn is_executable_file(path: &Path) -> bool {
    fs::metadata(path)
        .map(|m| m.is_file() && (m.permissions().mode() & 0o111) != 0)
        .unwrap_or(false)
}

fn build_script_path_env() -> String {
    let base = std::env::var("PATH").unwrap_or_default();
    let mut parts: Vec<String> = base
        .split(':')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    for std_dir in ["/usr/sbin", "/usr/bin", "/sbin", "/bin"] {
        if !parts.iter().any(|p| p == std_dir) {
            parts.push(std_dir.to_owned());
        }
    }
    parts.join(":")
}

fn run_single_script(
    name: &str,
    path: &Path,
    tier: HealthTier,
    timeout: Duration,
    opts: &BootStateOptions,
) -> HealthCheckItem {
    let start = Instant::now();
    if !is_executable_file(path) {
        return HealthCheckItem {
            name: name.to_owned(),
            tier,
            status: HealthCheckStatus::Skipped,
            exit_code: Some(EXIT_CHECK_SKIPPED),
            duration_ms: start.elapsed().as_millis() as u64,
            script_path: path.display().to_string(),
            output: "skipped: not executable".into(),
        };
    }

    let mut cmd = Command::new(path);
    cmd.env("BLAZE_TARGET_ROOT", &opts.target_root)
        .env("BLAZE_BOOT_ROOT", &opts.boot_root)
        .env("BLAZE_STATE_DIR", opts.resolve_blaze_state_dir())
        .env("LC_ALL", "C")
        .env("PATH", build_script_path_env())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // Isolate script subtree into its own process group for clean timeout kill.
    cmd.process_group(0);

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(err) => {
            return HealthCheckItem {
                name: name.to_owned(),
                tier,
                status: HealthCheckStatus::Failed,
                exit_code: None,
                duration_ms: start.elapsed().as_millis() as u64,
                script_path: path.display().to_string(),
                output: format!("failed to spawn: {err}"),
            };
        }
    };

    let pid = child.id() as libc::pid_t;
    let out_reader = child.stdout.take().map(|mut pipe| {
        thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            buf
        })
    });
    let err_reader = child.stderr.take().map(|mut pipe| {
        thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            buf
        })
    });

    let mut timed_out = false;
    let exit_status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    timed_out = true;
                    unsafe {
                        libc::kill(-pid, libc::SIGKILL);
                    }
                    break child.wait().ok();
                }
                thread::sleep(Duration::from_millis(25));
            }
            Err(_) => break child.wait().ok(),
        }
    };

    let mut combined = Vec::new();
    if let Some(h) = out_reader {
        if let Ok(b) = h.join() {
            combined.extend_from_slice(&b);
        }
    }
    if let Some(h) = err_reader {
        if let Ok(b) = h.join() {
            if !combined.is_empty() && !b.is_empty() && !combined.ends_with(b"\n") {
                combined.push(b'\n');
            }
            combined.extend_from_slice(&b);
        }
    }

    let mut output = truncate_utf8(&combined, OUTPUT_MAX_BYTES);
    let duration_ms = start.elapsed().as_millis() as u64;
    if timed_out {
        if output.is_empty() {
            output = format!("timed out after {}s", timeout.as_secs());
        } else {
            output.push_str(&format!("\ntimed out after {}s", timeout.as_secs()));
        }
        return HealthCheckItem {
            name: name.to_owned(),
            tier,
            status: HealthCheckStatus::TimedOut,
            exit_code: None,
            duration_ms,
            script_path: path.display().to_string(),
            output,
        };
    }

    let exit_code = exit_status
        .and_then(|s| s.code().or_else(|| s.signal().map(|sig| 128 + sig)));
    let status = match exit_status.and_then(|s| s.code()) {
        Some(0) => HealthCheckStatus::Passed,
        Some(EXIT_CHECK_SKIPPED) => HealthCheckStatus::Skipped,
        _ => HealthCheckStatus::Failed,
    };

    HealthCheckItem {
        name: name.to_owned(),
        tier,
        status,
        exit_code,
        duration_ms,
        script_path: path.display().to_string(),
        output,
    }
}

fn read_boot_id(target_root: &Path) -> Option<String> {
    let candidate = if target_root == Path::new("/") {
        PathBuf::from("/proc/sys/kernel/random/boot_id")
    } else {
        target_root.join("proc/sys/kernel/random/boot_id")
    };
    fs::read_to_string(&candidate)
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

/// Runs Tier 1 `required.d` (and optionally `wanted.d`) health checks against `opts`.
pub fn execute_health_checks(
    opts: &BootStateOptions,
    run_opts: &HealthRunOptions,
    generation_id: Option<String>,
) -> Result<SystemHealthReport, BootStateError> {
    let usr_base = run_opts.resolve_usr_dir(&opts.target_root);
    let etc_base = run_opts.resolve_etc_dir(&opts.target_root);

    let req_scripts = discover_tier_scripts(&usr_base, &etc_base, "required.d")?;
    let wanted_scripts = if run_opts.run_wanted {
        discover_tier_scripts(&usr_base, &etc_base, "wanted.d")?
    } else {
        Vec::new()
    };

    let req_timeout = Duration::from_secs(run_opts.required_timeout_secs.max(1));
    let wanted_timeout = Duration::from_secs(run_opts.wanted_timeout_secs.max(1));

    let mut checks = Vec::with_capacity(req_scripts.len() + wanted_scripts.len());
    let mut failed_required = Vec::new();
    let mut failed_wanted = Vec::new();

    for (name, path) in req_scripts {
        let item = run_single_script(&name, &path, HealthTier::Required, req_timeout, opts);
        if matches!(
            item.status,
            HealthCheckStatus::Failed | HealthCheckStatus::TimedOut
        ) {
            failed_required.push(item.name.clone());
        }
        checks.push(item);
    }

    for (name, path) in wanted_scripts {
        let item = run_single_script(&name, &path, HealthTier::Wanted, wanted_timeout, opts);
        if matches!(
            item.status,
            HealthCheckStatus::Failed | HealthCheckStatus::TimedOut
        ) {
            failed_wanted.push(item.name.clone());
        }
        checks.push(item);
    }

    Ok(SystemHealthReport {
        schema_version: 1,
        checked_at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
        boot_id: read_boot_id(&opts.target_root),
        generation_id,
        required_passed: failed_required.is_empty(),
        wanted_warnings: failed_wanted.len(),
        failed_required,
        failed_wanted,
        checks,
    })
}

fn atomic_write_file_0644(path: &Path, bytes: &[u8]) -> Result<(), BootStateError> {
    let parent = path.parent().ok_or_else(|| {
        BootStateError::Validation(format!("path has no parent directory: {}", path.display()))
    })?;
    fs::create_dir_all(parent)?;
    let mut tmp = NamedTempFile::new_in(parent)?;
    tmp.write_all(bytes)?;
    fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o644))?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| BootStateError::Io(e.error))?;
    if let Ok(dir) = File::open(parent) {
        let _ = dir.sync_all();
    }
    Ok(())
}

/// Ensures `blaze_state_dir` (0755-safe) and `blaze_state_dir/health` exist and persists
/// `last-system-health.json` plus bounded `history.jsonl` (32 entries max) atomically.
pub fn persist_health_report(
    blaze_state_dir: &Path,
    report: &SystemHealthReport,
) -> Result<(), BootStateError> {
    fs::create_dir_all(blaze_state_dir)?;
    fs::set_permissions(blaze_state_dir, fs::Permissions::from_mode(0o755))?;
    let health_dir = blaze_state_dir.join("health");
    fs::create_dir_all(&health_dir)?;
    fs::set_permissions(&health_dir, fs::Permissions::from_mode(0o755))?;

    let pretty = serde_json::to_vec_pretty(report)
        .map_err(|e| BootStateError::Validation(format!("serialize health report: {e}")))?;
    let mut latest_bytes = pretty;
    latest_bytes.push(b'\n');
    atomic_write_file_0644(&health_dir.join("last-system-health.json"), &latest_bytes)?;

    let history_path = health_dir.join("history.jsonl");
    let mut lines: Vec<String> = if history_path.is_file() {
        fs::read_to_string(&history_path)?
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(str::to_owned)
            .collect()
    } else {
        Vec::new()
    };
    let line = serde_json::to_string(report)
        .map_err(|e| BootStateError::Validation(format!("serialize health history line: {e}")))?;
    lines.push(line);
    if lines.len() > HISTORY_MAX_LINES {
        let drain = lines.len() - HISTORY_MAX_LINES;
        lines.drain(0..drain);
    }
    let mut body = lines.join("\n");
    body.push('\n');
    atomic_write_file_0644(&history_path, body.as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use tempfile::TempDir;

    fn write_script(dir: &Path, name: &str, body: &str, mode: u32) {
        fs::create_dir_all(dir).unwrap();
        let p = dir.join(name);
        fs::write(&p, body).unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn discovery_honors_etc_override_devnull_mask_and_ignored_suffixes() {
        let tmp = TempDir::new().unwrap();
        let usr = tmp.path().join("usr/lib/blaze/health-check");
        let etc = tmp.path().join("etc/blaze/health-check");

        write_script(&usr.join("required.d"), "10-a", "#!/bin/sh\nexit 0\n", 0o755);
        write_script(&usr.join("required.d"), "20-b", "#!/bin/sh\nexit 0\n", 0o755);
        write_script(&usr.join("required.d"), "30-c.rpmsave", "#!/bin/sh\nexit 1\n", 0o755);
        write_script(&usr.join("required.d"), ".hidden", "#!/bin/sh\nexit 1\n", 0o755);

        fs::create_dir_all(etc.join("required.d")).unwrap();
        symlink("/dev/null", etc.join("required.d/10-a")).unwrap();
        write_script(&etc.join("required.d"), "20-b", "#!/bin/sh\necho overridden\nexit 0\n", 0o755);
        write_script(&etc.join("required.d"), "40-d", "#!/bin/sh\nexit 0\n", 0o755);

        let found = discover_tier_scripts(&usr, &etc, "required.d").unwrap();
        let names: Vec<&str> = found.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, vec!["20-b", "40-d"]);
        assert!(found[0].1.starts_with(&etc));
    }

    #[test]
    fn execution_handles_skip_wanted_warnings_timeout_and_history_cap() {
        let tmp = TempDir::new().unwrap();
        let target = tmp.path().join("target");
        let boot = target.join("boot");
        fs::create_dir_all(&boot).unwrap();

        let opts = BootStateOptions {
            target_root: target.clone(),
            boot_root: boot,
            ..BootStateOptions::default()
        };
        let req_dir = target.join("usr/lib/blaze/health-check/required.d");
        let want_dir = target.join("usr/lib/blaze/health-check/wanted.d");

        write_script(&req_dir, "10-pass", "#!/bin/sh\necho ok\nexit 0\n", 0o755);
        write_script(&req_dir, "20-skip", "#!/bin/sh\necho skip\nexit 77\n", 0o755);
        write_script(&req_dir, "30-nonexec", "#!/bin/sh\nexit 1\n", 0o644);
        write_script(&want_dir, "10-warn", "#!/bin/sh\necho vbox-missing >&2\nexit 1\n", 0o755);

        let run_opts = HealthRunOptions {
            required_timeout_secs: 2,
            wanted_timeout_secs: 2,
            run_wanted: true,
            persist_report: true,
            ..HealthRunOptions::default()
        };
        let rep = execute_health_checks(&opts, &run_opts, Some("gen-1".into())).unwrap();
        assert!(rep.required_passed);
        assert_eq!(rep.wanted_warnings, 1);
        assert_eq!(rep.failed_wanted, vec!["10-warn".to_string()]);
        assert_eq!(rep.checks[1].status, HealthCheckStatus::Skipped);
        assert_eq!(rep.checks[2].status, HealthCheckStatus::Skipped);

        // Add hanging required check and verify SIGKILL timeout classification.
        write_script(&req_dir, "90-hang", "#!/bin/sh\nsleep 30\nexit 0\n", 0o755);
        let fast_timeout = HealthRunOptions {
            required_timeout_secs: 1,
            wanted_timeout_secs: 1,
            run_wanted: false,
            persist_report: true,
            ..HealthRunOptions::default()
        };
        let fail_rep = execute_health_checks(&opts, &fast_timeout, Some("gen-2".into())).unwrap();
        assert!(!fail_rep.required_passed);
        assert_eq!(fail_rep.failed_required, vec!["90-hang".to_string()]);
        assert_eq!(
            fail_rep.checks.last().unwrap().status,
            HealthCheckStatus::TimedOut
        );

        let state_dir = opts.resolve_blaze_state_dir();
        fs::create_dir_all(&state_dir).unwrap();
        fs::set_permissions(&state_dir, fs::Permissions::from_mode(0o700)).unwrap();
        for i in 0..40 {
            let mut r = rep.clone();
            r.generation_id = Some(format!("gen-{i}"));
            persist_health_report(&state_dir, &r).unwrap();
        }
        let hist = fs::read_to_string(state_dir.join("health/history.jsonl")).unwrap();
        assert_eq!(hist.lines().count(), HISTORY_MAX_LINES);
        assert_eq!(
            fs::metadata(&state_dir).unwrap().permissions().mode() & 0o777,
            0o755
        );
    }
}

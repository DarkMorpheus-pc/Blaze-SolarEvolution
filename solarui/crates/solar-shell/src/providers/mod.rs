pub mod caelestia;
pub mod end4_pc;
pub mod ii_p3drovfx;
pub mod noctalia;
pub mod solar_native;
pub mod we10x;

use crate::actions::ShellAction;
use anyhow::Result;
use async_trait::async_trait;

pub use caelestia::CaelestiaProvider;
pub use end4_pc::End4PcProvider;
pub use ii_p3drovfx::IiP3drovfxProvider;
pub use noctalia::NoctaliaProvider;
pub use solar_native::SolarNativeProvider;
pub use we10x::We10xProvider;

#[async_trait]
pub trait ProcessExt {
    async fn checked_status(&mut self) -> Result<()>;
    async fn output_timeout(&mut self) -> Result<std::process::Output>;
}

#[async_trait]
impl ProcessExt for tokio::process::Command {
    async fn checked_status(&mut self) -> Result<()> {
        let output = self.output_timeout().await?;
        anyhow::ensure!(
            output.status.success(),
            "Command failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
        anyhow::ensure!(
            !output.stdout.starts_with(b"error:"),
            "IPC command failed: {}",
            String::from_utf8_lossy(&output.stdout)
        );
        Ok(())
    }
    async fn output_timeout(&mut self) -> Result<std::process::Output> {
        use anyhow::Context;
        self.kill_on_drop(true);
        tokio::time::timeout(std::time::Duration::from_secs(2), self.output())
            .await
            .context("Shell IPC command timed out")?
            .context("Cannot run shell command")
    }
}

pub(crate) fn is_icon_theme_installed_any(name: &str) -> bool {
    let mut dirs = vec![
        std::path::PathBuf::from("/usr/share/icons"),
        std::path::PathBuf::from("/usr/local/share/icons"),
    ];
    if let Ok(home) = std::env::var("HOME") {
        let hp = std::path::PathBuf::from(home);
        dirs.push(hp.join(".local/share/icons"));
        dirs.push(hp.join(".icons"));
    }
    dirs.into_iter()
        .any(|base| base.join(name).join("index.theme").is_file())
}

pub(crate) fn apply_icon_theme_env_with_cfg(
    cmd: &mut tokio::process::Command,
    cfg: &solar_common::SolarConfig,
    shell_default: Option<&str>,
) {
    let app = cfg.effective_appearance();
    let override_name = app.icon_theme_override.trim();
    let resolved = if !override_name.is_empty() && !override_name.eq_ignore_ascii_case("auto") {
        override_name.to_string()
    } else if let Some(fallback) = shell_default {
        if fallback == "We10X" || is_icon_theme_installed_any(fallback) {
            fallback.to_string()
        } else {
            solar_common::resolve_system_icon_theme_name(&app, is_icon_theme_installed_any)
        }
    } else {
        solar_common::resolve_system_icon_theme_name(&app, is_icon_theme_installed_any)
    };
    cmd.env("QS_ICON_THEME", resolved);
}

#[allow(dead_code)]
pub(crate) fn apply_icon_theme_env(
    cmd: &mut tokio::process::Command,
    shell_default: Option<&str>,
) {
    let cfg = solar_common::SolarConfig::load();
    apply_icon_theme_env_with_cfg(cmd, &cfg, shell_default);
}

pub(crate) fn apply_theme_lock_env_with_cfg(
    cmd: &mut tokio::process::Command,
    cfg: &solar_common::SolarConfig,
) {
    let app = cfg.effective_appearance();
    cmd.env(
        "SOLARUI_THEME_LOCK",
        if app.theme_lock_external_shells {
            "1"
        } else {
            "0"
        },
    );
}

#[allow(dead_code)]
pub(crate) fn apply_theme_lock_env(cmd: &mut tokio::process::Command) {
    let cfg = solar_common::SolarConfig::load();
    apply_theme_lock_env_with_cfg(cmd, &cfg);
}

pub(crate) fn apply_cursor_env_with_cfg(
    cmd: &mut tokio::process::Command,
    cfg: &solar_common::SolarConfig,
) {
    let app = cfg.effective_appearance();
    let configured_theme = app.cursor_theme.trim();
    let theme = if !configured_theme.is_empty() && !configured_theme.eq_ignore_ascii_case("auto") {
        configured_theme.to_string()
    } else {
        std::env::var("XCURSOR_THEME")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| {
                !v.is_empty()
                    && !matches!(v.as_str(), "Adwaita" | "default" | "We10X")
            })
            .unwrap_or_else(|| "Moga-Cursor".to_string())
    };
    let size = if app.cursor_size > 0 {
        app.cursor_size.clamp(16, 64).to_string()
    } else {
        std::env::var("XCURSOR_SIZE")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "32".to_string())
    };
    cmd.env("XCURSOR_THEME", theme).env("XCURSOR_SIZE", size);
}

#[allow(dead_code)]
pub(crate) fn apply_cursor_env(cmd: &mut tokio::process::Command) {
    let cfg = solar_common::SolarConfig::load();
    apply_cursor_env_with_cfg(cmd, &cfg);
}

pub(crate) fn resolve_locale_for_pref(
    pref: solar_common::UiLanguagePref,
    current_lang: Option<&str>,
) -> String {
    match pref {
        solar_common::UiLanguagePref::Tr => "tr_TR.UTF-8".to_string(),
        solar_common::UiLanguagePref::En => "en_US.UTF-8".to_string(),
        solar_common::UiLanguagePref::Auto => {
            let trimmed = current_lang.unwrap_or("").trim();
            if trimmed.is_empty()
                || trimmed.eq_ignore_ascii_case("c")
                || trimmed.eq_ignore_ascii_case("posix")
                || trimmed.to_ascii_lowercase().starts_with("c.")
            {
                "tr_TR.UTF-8".to_string()
            } else {
                trimmed.to_string()
            }
        }
    }
}

pub(crate) fn apply_locale_env_with_cfg(
    cmd: &mut tokio::process::Command,
    cfg: &solar_common::SolarConfig,
) {
    let inherited = std::env::var("LC_ALL")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .or_else(|| std::env::var("LANG").ok());
    let locale = resolve_locale_for_pref(cfg.ui_language, inherited.as_deref());
    cmd.env("LANG", &locale).env("LC_MESSAGES", &locale);
}

/// Applies cursor, icon theme, theme-lock, and UI locale env vars with a single
/// `SolarConfig::load()` call instead of parsing `config.toml` three times per spawn.
pub(crate) fn apply_common_shell_env(
    cmd: &mut tokio::process::Command,
    shell_default: Option<&str>,
) {
    let cfg = solar_common::SolarConfig::load();
    apply_cursor_env_with_cfg(cmd, &cfg);
    apply_icon_theme_env_with_cfg(cmd, &cfg, shell_default);
    apply_theme_lock_env_with_cfg(cmd, &cfg);
    apply_locale_env_with_cfg(cmd, &cfg);
}

fn read_json_object_nofollow(path: &std::path::Path) -> Option<serde_json::Map<String, serde_json::Value>> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return None;
    }
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .ok()?;
    let mut buf = String::new();
    f.read_to_string(&mut buf).ok()?;
    serde_json::from_str::<serde_json::Value>(&buf)
        .ok()
        .and_then(|v| v.as_object().cloned())
}

fn sync_json_nested_string(
    path: &std::path::Path,
    section: &str,
    key: &str,
    desired: &str,
    create_if_missing: bool,
    extra_top_int: Option<(&str, i64)>,
) -> bool {
    let exists = match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_file() {
                return false;
            }
            true
        }
        Err(_) => {
            if !create_if_missing {
                return false;
            }
            false
        }
    };

    let mut root = if exists {
        match read_json_object_nofollow(path) {
            Some(m) => m,
            None => return false,
        }
    } else {
        serde_json::Map::new()
    };

    let mut changed = !exists;
    if let Some((k, v)) = extra_top_int {
        if !root.contains_key(k) {
            root.insert(k.to_string(), serde_json::Value::from(v));
            changed = true;
        }
    }

    let sec = root
        .entry(section.to_string())
        .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
    if !sec.is_object() {
        *sec = serde_json::Value::Object(serde_json::Map::new());
        changed = true;
    }
    let sec_obj = sec.as_object_mut().expect("object inserted above");
    let current = sec_obj.get(key).and_then(|v| v.as_str()).unwrap_or("");
    if current != desired {
        sec_obj.insert(key.to_string(), serde_json::Value::String(desired.to_string()));
        changed = true;
    }

    if !changed {
        return false;
    }

    if let Some(parent) = path.parent() {
        if std::fs::create_dir_all(parent).is_err() {
            return false;
        }
    }
    if let Ok(serialized) = serde_json::to_string_pretty(&serde_json::Value::Object(root)) {
        return solar_common::persistence::atomic_write(path, serialized.as_bytes()).is_ok();
    }
    false
}

/// Synchronizes SolarUI's `ui_language` preference into external Quickshell configs
/// (`ii-p3drovfx`, `caelestia`, and `end4-pC`/`illogical-impulse`).
pub(crate) fn sync_external_shell_languages_in_dir(
    xdg_config_home: &std::path::Path,
    pref: solar_common::UiLanguagePref,
) {
    let ii_lang = match pref {
        solar_common::UiLanguagePref::Tr => "tr_TR",
        solar_common::UiLanguagePref::En => "en_US",
        solar_common::UiLanguagePref::Auto => "auto",
    };
    let ii_cfg = xdg_config_home.join("ii-p3drovfx/config.json");
    // Only write language.ui if ii-p3drovfx config exists or user explicitly picked Tr/En
    let ii_create = !matches!(pref, solar_common::UiLanguagePref::Auto)
        || ii_cfg.parent().is_some_and(|p| p.is_dir());
    sync_json_nested_string(&ii_cfg, "language", "ui", ii_lang, ii_create, Some(("configVersion", 35)));

    let end4_cfg = xdg_config_home.join("illogical-impulse/config.json");
    if end4_cfg.is_file() {
        sync_json_nested_string(&end4_cfg, "language", "ui", ii_lang, false, None);
    }

    // For Caelestia: "tr_TR" resolves /usr/share/caelestia/translations/tr_TR.mo directly,
    // bypassing the older embedded :/qt/qml/Caelestia/I18n/tr.mo resource. Legacy "tr" is
    // automatically upgraded to "" (Auto) or "tr_TR" (Tr).
    let caelestia_cfg = xdg_config_home.join("caelestia/shell.json");
    let caelestia_lang = match pref {
        solar_common::UiLanguagePref::Tr => "tr_TR",
        solar_common::UiLanguagePref::En => "en",
        solar_common::UiLanguagePref::Auto => "",
    };
    if caelestia_cfg.is_file() {
        let needs_caelestia_sync = match pref {
            solar_common::UiLanguagePref::Tr | solar_common::UiLanguagePref::En => true,
            solar_common::UiLanguagePref::Auto => read_json_object_nofollow(&caelestia_cfg)
                .and_then(|root| root.get("general")?.get("language")?.as_str().map(String::from))
                .map(|cur| cur == "tr" || cur == "tr_TR" || cur == "en" || cur == "en_US")
                .unwrap_or(false),
        };
        if needs_caelestia_sync {
            sync_json_nested_string(&caelestia_cfg, "general", "language", caelestia_lang, false, None);
        }
    }
}

pub fn sync_external_shell_languages(pref: solar_common::UiLanguagePref) {
    let cfg_base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|v| !v.is_empty())
                .map(|h| std::path::PathBuf::from(h).join(".config"))
        });
    if let Some(base) = cfg_base {
        sync_external_shell_languages_in_dir(&base, pref);
    }
}

pub(crate) fn collect_descendants_from_ppid_map(
    roots: &[i32],
    pid_to_ppid: &[(i32, i32)],
) -> Vec<i32> {
    use std::collections::{HashSet, VecDeque};
    let mut seen: HashSet<i32> = roots.iter().copied().collect();
    let mut queue: VecDeque<i32> = roots.iter().copied().collect();
    let mut descendants = Vec::new();
    while let Some(parent) = queue.pop_front() {
        for &(pid, ppid) in pid_to_ppid {
            if ppid == parent && seen.insert(pid) {
                descendants.push(pid);
                queue.push_back(pid);
            }
        }
    }
    descendants
}

/// Finds all live descendant PIDs owned by the current UID for the given parent PIDs.
/// Prevents orphaned helper processes (e.g. `niri msg -j event-stream`) from leaking on hot-swap.
pub(crate) fn find_uid_descendant_pids(roots: &[i32]) -> Vec<i32> {
    if roots.is_empty() {
        return Vec::new();
    }
    let uid = solar_common::current_uid();
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    let mut pid_to_ppid = Vec::new();
    for entry in entries.flatten() {
        let Some(pid) = entry.file_name().to_string_lossy().parse::<i32>().ok() else {
            continue;
        };
        let Ok(metadata) = std::fs::metadata(entry.path()) else {
            continue;
        };
        use std::os::unix::fs::MetadataExt;
        if metadata.uid() != uid {
            continue;
        }
        let Ok(status) = std::fs::read_to_string(entry.path().join("status")) else {
            continue;
        };
        if status
            .lines()
            .any(|l| l.starts_with("State:") && (l.contains("Z (zombie)") || l.contains("X (dead)")))
        {
            continue;
        }
        if let Some(ppid) = status
            .lines()
            .find_map(|l| l.strip_prefix("PPid:").and_then(|v| v.trim().parse::<i32>().ok()))
        {
            pid_to_ppid.push((pid, ppid));
        }
    }
    collect_descendants_from_ppid_map(roots, &pid_to_ppid)
}

/// Sends a POSIX signal directly via `libc::kill` without spawning `/usr/bin/kill`.
pub(crate) fn kill_pids_direct(pids: &[i32], sig: libc::c_int) {
    for &pid in pids {
        if pid > 1 {
            unsafe {
                libc::kill(pid, sig);
            }
        }
    }
}

/// Sends SIGTERM (or SIGKILL) to a shell's root PIDs and all of their UID-owned descendants.
pub(crate) async fn signal_pid_tree(roots: &[i32], signal: &str) -> Vec<i32> {
    let valid_roots: Vec<i32> = roots.iter().copied().filter(|&p| p > 1).collect();
    if valid_roots.is_empty() {
        return Vec::new();
    }
    let sig_num = match signal.trim() {
        "-KILL" | "-9" | "KILL" | "9" => libc::SIGKILL,
        "-HUP" | "-1" | "HUP" | "1" => libc::SIGHUP,
        _ => libc::SIGTERM,
    };
    let descendants = find_uid_descendant_pids(&valid_roots);
    let mut all = descendants;
    all.extend(valid_roots);
    all.retain(|&p| p > 1);
    kill_pids_direct(&all, sig_num);
    all
}

/// Zero-subprocess check whether any of the given Quickshell PIDs has created its
/// `by-pid/<pid>/ipc.sock` listener socket under `runtime_dir`.
pub(crate) fn has_quickshell_ipc_socket_in(runtime_dir: &std::path::Path, pids: &[i32]) -> bool {
    let base = runtime_dir.join("quickshell/by-pid");
    pids.iter()
        .any(|pid| std::fs::metadata(base.join(pid.to_string()).join("ipc.sock")).is_ok())
}

pub(crate) fn has_quickshell_ipc_socket(pids: &[i32]) -> bool {
    if pids.is_empty() {
        return false;
    }
    match std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()) {
        Some(rt) => has_quickshell_ipc_socket_in(std::path::Path::new(&rt), pids),
        None => true,
    }
}

/// Matches only actual Quickshell executable `comm` names (Linux `/proc/<pid>/comm`
/// is truncated to 15 bytes, so `quickshell-fedora` appears as `quickshell-fedo`).
/// Prevents shell transitions from killing unrelated `bash`/`python3`/`grep` processes
/// whose command-line arguments happen to mention Quickshell paths.
pub(crate) fn is_quickshell_comm(comm: &str) -> bool {
    comm == "qs" || comm.starts_with("quickshell") || comm == ".quickshell-wra"
}

pub(crate) fn find_uid_process_pids(matches_proc: impl Fn(&str, &str) -> bool) -> Vec<i32> {
    let uid = solar_common::current_uid();
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let pid = entry.file_name().to_string_lossy().parse::<i32>().ok()?;
            let metadata = std::fs::metadata(entry.path()).ok()?;
            use std::os::unix::fs::MetadataExt;
            if metadata.uid() != uid {
                return None;
            }
            let comm = std::fs::read_to_string(entry.path().join("comm")).ok()?;
            let status = std::fs::read_to_string(entry.path().join("status")).unwrap_or_default();
            if status.lines().any(|l| l.starts_with("State:") && (l.contains("Z (zombie)") || l.contains("X (dead)"))) {
                return None;
            }
            let cmdline = std::fs::read(entry.path().join("cmdline")).ok()?;
            let text = String::from_utf8_lossy(&cmdline).replace('\0', " ");
            matches_proc(comm.trim(), &text).then_some(pid)
        })
        .collect()
}

/// Parses `--path <dir>` or `-p <dir>` from a NUL-separated `/proc/<pid>/cmdline`.
pub(crate) fn parse_quickshell_path_from_args(args: &[String], needles: &[&str]) -> Option<std::path::PathBuf> {
    if args.iter().any(|a| a == "ipc") {
        return None;
    }
    let mut i = 0;
    while i < args.len() {
        let candidate = if (args[i] == "--path" || args[i] == "-p") && i + 1 < args.len() {
            i += 1;
            Some(args[i].as_str())
        } else if let Some(rest) = args[i].strip_prefix("--path=") {
            Some(rest)
        } else {
            None
        };
        if let Some(p) = candidate {
            if needles.iter().any(|n| p.contains(n)) {
                return Some(std::path::PathBuf::from(p));
            }
        }
        i += 1;
    }
    None
}

/// Inspects live current-UID Quickshell daemon processes and returns the exact `--path`
/// directory matching any substring in `needles` (ignoring short-lived `ipc` client invocations).
pub(crate) fn find_running_quickshell_path(needles: &[&str]) -> Option<std::path::PathBuf> {
    let uid = solar_common::current_uid();
    let entries = std::fs::read_dir("/proc").ok()?;
    for entry in entries.flatten() {
        let Ok(_pid) = entry.file_name().to_string_lossy().parse::<i32>() else {
            continue;
        };
        let Ok(metadata) = std::fs::metadata(entry.path()) else {
            continue;
        };
        use std::os::unix::fs::MetadataExt;
        if metadata.uid() != uid {
            continue;
        }
        let Ok(comm) = std::fs::read_to_string(entry.path().join("comm")) else {
            continue;
        };
        if !is_quickshell_comm(comm.trim()) {
            continue;
        }
        let status = std::fs::read_to_string(entry.path().join("status")).unwrap_or_default();
        if status
            .lines()
            .any(|l| l.starts_with("State:") && (l.contains("Z (zombie)") || l.contains("X (dead)")))
        {
            continue;
        }
        let Ok(raw) = std::fs::read(entry.path().join("cmdline")) else {
            continue;
        };
        let args: Vec<String> = raw
            .split(|&b| b == 0)
            .filter(|s| !s.is_empty())
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .collect();
        if let Some(found) = parse_quickshell_path_from_args(&args, needles) {
            return Some(found);
        }
    }
    None
}

/// Outcome of waiting for a `--daemonize` Quickshell child to become IPC-ready.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DaemonReadyOutcome {
    Ready,
    LauncherExited(Option<i32>),
    DaemonExitedEarly,
    TimedOut,
}

/// Polls a spawned Quickshell `--daemonize` child until `is_ready()` succeeds,
/// bounded by an explicit wall-clock `max_wait` deadline so slow IPC probes never
/// stretch a 30s startup timeout into minutes. Fails fast if the launcher exits
/// non-zero (e.g. Qt ABI mismatch) or if all daemon PIDs vanish after grace window.
pub(crate) async fn wait_for_quickshell_daemon_ready<FReady, FutReady, FAlive, FutAlive>(
    mut child: tokio::process::Child,
    max_wait: std::time::Duration,
    tick_interval: std::time::Duration,
    empty_grace_ticks: u32,
    mut is_ready: FReady,
    mut has_live_pids: FAlive,
) -> DaemonReadyOutcome
where
    FReady: FnMut() -> FutReady,
    FutReady: std::future::Future<Output = bool>,
    FAlive: FnMut() -> FutAlive,
    FutAlive: std::future::Future<Output = bool>,
{
    let deadline = std::time::Instant::now() + max_wait;
    let mut child_exited = false;
    let mut empty_pid_streak: u32 = 0;
    let mut tick: u32 = 0;

    while std::time::Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            break;
        }
        tokio::time::sleep(tick_interval.min(remaining)).await;
        tick = tick.saturating_add(1);

        if !child_exited {
            match child.try_wait() {
                Ok(Some(status)) => {
                    child_exited = true;
                    if !status.success() {
                        return DaemonReadyOutcome::LauncherExited(status.code());
                    }
                }
                Ok(None) => {}
                Err(_) => {
                    child_exited = true;
                }
            }
        }

        if is_ready().await {
            if !child_exited {
                tokio::spawn(async move {
                    let _ = child.wait().await;
                });
            }
            return DaemonReadyOutcome::Ready;
        }

        if child_exited && tick >= empty_grace_ticks {
            if has_live_pids().await {
                empty_pid_streak = 0;
            } else {
                empty_pid_streak += 1;
                if empty_pid_streak >= 5 {
                    return DaemonReadyOutcome::DaemonExitedEarly;
                }
            }
        }
    }

    if !child_exited {
        let _ = child.kill().await;
        let _ = child.wait().await;
    }
    DaemonReadyOutcome::TimedOut
}

#[async_trait]
pub trait ShellProvider: Send + Sync {
    fn name(&self) -> &'static str;
    async fn is_installed(&self) -> bool;
    async fn start(&self) -> Result<()>;
    async fn stop(&self) -> Result<()>;
    async fn health_check(&self) -> Result<bool>;
    async fn process_alive(&self) -> bool {
        self.health_check().await.unwrap_or(false)
    }
    async fn dispatch(&self, action: ShellAction) -> Result<()>;
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn failed_commands_and_ipc_errors_are_not_success() {
        assert!(tokio::process::Command::new("false")
            .checked_status()
            .await
            .is_err());
        assert!(tokio::process::Command::new("printf")
            .arg("error: unavailable\n")
            .checked_status()
            .await
            .is_err());
        assert!(tokio::process::Command::new("true")
            .checked_status()
            .await
            .is_ok());
    }

    #[test]
    fn collect_descendants_from_ppid_map_handles_multi_level_tree_without_cycles() {
        let map = vec![
            (100, 1),
            (101, 100), // direct child (e.g. niri msg -j event-stream)
            (102, 100), // second child
            (103, 101), // grandchild
            (200, 1),   // unrelated process
            (100, 103), // adversarial cycle back-edge
        ];
        let mut desc = collect_descendants_from_ppid_map(&[100], &map);
        desc.sort_unstable();
        assert_eq!(desc, vec![101, 102, 103]);
    }

    #[test]
    fn is_quickshell_comm_matches_only_quickshell_executables() {
        assert!(is_quickshell_comm("quickshell"));
        assert!(is_quickshell_comm("quickshell-fedo"));
        assert!(is_quickshell_comm("quickshell.bin"));
        assert!(is_quickshell_comm("qs"));
        assert!(!is_quickshell_comm("bash"));
        assert!(!is_quickshell_comm("sh"));
        assert!(!is_quickshell_comm("python3"));
        assert!(!is_quickshell_comm("unshare"));
        assert!(!is_quickshell_comm("cp"));
    }

    #[tokio::test]
    async fn wait_for_quickshell_daemon_ready_fails_fast_on_nonzero_exit() {
        let started = std::time::Instant::now();
        let child = tokio::process::Command::new("sh")
            .args(["-c", "exit 127"])
            .spawn()
            .expect("spawn sh");
        let outcome = wait_for_quickshell_daemon_ready(
            child,
            std::time::Duration::from_secs(30),
            std::time::Duration::from_millis(20),
            10,
            || async { false },
            || async { false },
        )
        .await;
        assert_eq!(outcome, DaemonReadyOutcome::LauncherExited(Some(127)));
        assert!(
            started.elapsed() < std::time::Duration::from_secs(1),
            "Must fail fast instead of stalling 30s, took {:?}",
            started.elapsed()
        );
    }

    #[tokio::test]
    async fn wait_for_quickshell_daemon_ready_fails_fast_when_daemon_pids_vanish() {
        let started = std::time::Instant::now();
        let child = tokio::process::Command::new("true").spawn().expect("spawn true");
        let outcome = wait_for_quickshell_daemon_ready(
            child,
            std::time::Duration::from_secs(30),
            std::time::Duration::from_millis(10),
            3,
            || async { false },
            || async { false },
        )
        .await;
        assert_eq!(outcome, DaemonReadyOutcome::DaemonExitedEarly);
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
    }

    #[tokio::test]
    async fn wait_for_quickshell_daemon_ready_respects_wall_clock_deadline() {
        let started = std::time::Instant::now();
        let child = tokio::process::Command::new("sleep")
            .arg("10")
            .spawn()
            .expect("spawn sleep");
        let outcome = wait_for_quickshell_daemon_ready(
            child,
            std::time::Duration::from_millis(250),
            std::time::Duration::from_millis(20),
            10,
            || async {
                tokio::time::sleep(std::time::Duration::from_millis(90)).await;
                false
            },
            || async { true },
        )
        .await;
        assert_eq!(outcome, DaemonReadyOutcome::TimedOut);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(1),
            "Wall-clock deadline must prevent slow IPC from multiplying timeout, took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn has_quickshell_ipc_socket_detects_bound_pid_socket() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(!has_quickshell_ipc_socket_in(tmp.path(), &[4242]));
        let sock_dir = tmp.path().join("quickshell/by-pid/4242");
        std::fs::create_dir_all(&sock_dir).unwrap();
        std::fs::write(sock_dir.join("ipc.sock"), b"").unwrap();
        assert!(has_quickshell_ipc_socket_in(tmp.path(), &[4242]));
        assert!(!has_quickshell_ipc_socket_in(tmp.path(), &[9999]));
    }

    #[test]
    fn resolve_locale_for_pref_maps_tr_en_and_auto() {
        assert_eq!(
            resolve_locale_for_pref(solar_common::UiLanguagePref::Tr, Some("en_US.UTF-8")),
            "tr_TR.UTF-8"
        );
        assert_eq!(
            resolve_locale_for_pref(solar_common::UiLanguagePref::En, Some("tr_TR.UTF-8")),
            "en_US.UTF-8"
        );
        assert_eq!(
            resolve_locale_for_pref(solar_common::UiLanguagePref::Auto, Some("tr_TR.UTF-8")),
            "tr_TR.UTF-8"
        );
        assert_eq!(
            resolve_locale_for_pref(solar_common::UiLanguagePref::Auto, Some("C.UTF-8")),
            "tr_TR.UTF-8"
        );
    }

    #[test]
    fn sync_external_shell_languages_updates_ii_caelestia_and_end4_safely() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = tmp.path();
        std::fs::create_dir_all(cfg.join("ii-p3drovfx")).unwrap();
        std::fs::create_dir_all(cfg.join("caelestia")).unwrap();
        std::fs::create_dir_all(cfg.join("illogical-impulse")).unwrap();
        std::fs::write(
            cfg.join("caelestia/shell.json"),
            r#"{"general":{"language":"tr"}}"#,
        )
        .unwrap();
        std::fs::write(
            cfg.join("illogical-impulse/config.json"),
            r#"{"language":{"ui":"en_US"}}"#,
        )
        .unwrap();

        sync_external_shell_languages_in_dir(cfg, solar_common::UiLanguagePref::Tr);

        let ii: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(cfg.join("ii-p3drovfx/config.json")).unwrap()).unwrap();
        assert_eq!(ii["configVersion"].as_i64(), Some(35));
        assert_eq!(ii["language"]["ui"].as_str(), Some("tr_TR"));

        let cae: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(cfg.join("caelestia/shell.json")).unwrap()).unwrap();
        assert_eq!(cae["general"]["language"].as_str(), Some("tr_TR"));

        let end4: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(cfg.join("illogical-impulse/config.json")).unwrap()).unwrap();
        assert_eq!(end4["language"]["ui"].as_str(), Some("tr_TR"));

        // Auto resets explicit language back to auto/empty cleanly
        sync_external_shell_languages_in_dir(cfg, solar_common::UiLanguagePref::Auto);
        let ii_auto: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(cfg.join("ii-p3drovfx/config.json")).unwrap()).unwrap();
        assert_eq!(ii_auto["language"]["ui"].as_str(), Some("auto"));
    }
}

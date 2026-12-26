use super::{ProcessExt, ShellProvider};
use crate::actions::ShellAction;
use anyhow::{bail, Context, Result};
use async_trait::async_trait;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::time::sleep;
use tracing::{info, warn};

/// Migrates legacy object-typed `wallpaper.dimensions` and `overview.realGnomeAreas`
/// entries inside `~/.local/state/quickshell/states.json` into JSON-string fields
/// (`dimensionsJson` and `realGnomeAreasJson`) and strips the legacy object keys.
///
/// Quickshell 0.2.1 + Qt 6.12+ crashes with `SIGSEGV` in
/// `qs::io::JsonAdapter::deserializeRec -> QQmlVMEMetaObject::writeProperty` when
/// deserializing a `property var` inside a nested `JsonObject`.
pub(crate) fn migrate_legacy_states_json(states_path: &Path) -> Result<bool> {
    let Ok(meta) = std::fs::symlink_metadata(states_path) else {
        return Ok(false);
    };
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Ok(false);
    }
    let raw = {
        use std::io::Read;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(states_path)?;
        let mut buf = String::new();
        f.read_to_string(&mut buf)?;
        buf
    };
    let Ok(mut root) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return Ok(false);
    };
    let Some(root_obj) = root.as_object_mut() else {
        return Ok(false);
    };

    let mut changed = false;
    for (section, old_key, new_key) in [
        ("wallpaper", "dimensions", "dimensionsJson"),
        ("overview", "realGnomeAreas", "realGnomeAreasJson"),
    ] {
        if let Some(sec_obj) = root_obj.get_mut(section).and_then(|v| v.as_object_mut()) {
            if let Some(legacy_val) = sec_obj.remove(old_key) {
                changed = true;
                if legacy_val.is_object() {
                    let already_populated = sec_obj
                        .get(new_key)
                        .and_then(|v| v.as_str())
                        .map(|s| !s.trim().is_empty() && s.trim() != "{}")
                        .unwrap_or(false);
                    if !already_populated {
                        if let Ok(encoded) = serde_json::to_string(&legacy_val) {
                            sec_obj.insert(
                                new_key.to_string(),
                                serde_json::Value::String(encoded),
                            );
                        }
                    }
                }
            }
        }
    }

    if changed {
        let serialized = serde_json::to_string_pretty(&root)?;
        solar_common::persistence::atomic_write(states_path, serialized.as_bytes())?;
    }
    Ok(changed)
}

/// Pre-seeds `~/.local/state/quickshell/states.json` with `{}` when absent so
/// `ii-p3drovfx`'s `Persistent.qml` never stalls 6 seconds waiting for its missing-file
/// grace period on first launch, and migrates any legacy nested object maps when present.
pub(crate) fn ensure_states_json_ready(states_path: &Path) -> Result<bool> {
    if std::fs::symlink_metadata(states_path).is_err() {
        if let Some(parent) = states_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .custom_flags(libc::O_NOFOLLOW)
            .mode(0o600)
            .open(states_path)
        {
            Ok(mut f) => {
                f.write_all(b"{}\n")?;
                return Ok(true);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    migrate_legacy_states_json(states_path)
}

const LOCAL_QML_CACHE_SCHEMA: &str = "v1";

fn local_qml_cache_base() -> Option<PathBuf> {
    std::env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|v| !v.is_empty())
                .map(|h| PathBuf::from(h).join(".cache"))
        })
        .map(|base| base.join("solarui/ii-p3drovfx-local"))
}

fn tree_qml_stats(root: &Path) -> (u64, i64, u64) {
    use std::os::unix::fs::MetadataExt;
    let mut count = 0u64;
    let mut max_mtime = 0i64;
    let mut total_size = 0u64;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.is_dir() {
                let name = entry.file_name();
                if !name.to_string_lossy().starts_with('.') {
                    stack.push(path);
                }
            } else if meta.is_file() {
                let name = entry.file_name();
                let s = name.to_string_lossy();
                if s.ends_with(".qml") || s == "qmldir" || s.ends_with(".json") {
                    count += 1;
                    total_size = total_size.wrapping_add(meta.size());
                    let mt = meta.mtime();
                    if mt > max_mtime {
                        max_mtime = mt;
                    }
                }
            }
        }
    }
    (count, max_mtime, total_size)
}

fn compute_ii_source_fingerprint(source_dir: &Path) -> String {
    use std::os::unix::fs::MetadataExt;
    let canon = std::fs::canonicalize(source_dir).unwrap_or_else(|_| source_dir.to_path_buf());
    let mut parts = vec![
        LOCAL_QML_CACHE_SCHEMA.to_string(),
        canon.to_string_lossy().into_owned(),
    ];
    for rel in [
        "shell.qml",
        "GlobalStates.qml",
        "scripts/startup/build-local-qml.py",
    ] {
        let p = canon.join(rel);
        match std::fs::metadata(&p) {
            Ok(m) => parts.push(format!("{}:{}:{}:{}", rel, m.size(), m.mtime(), m.mtime_nsec())),
            Err(_) => parts.push(format!("{}:missing", rel)),
        }
    }
    for sub in ["modules", "services", "panelFamilies", "translations", "apps"] {
        let (cnt, mt, sz) = tree_qml_stats(&canon.join(sub));
        parts.push(format!("{}:{}:{}:{}", sub, cnt, mt, sz));
    }
    parts.join("|")
}

/// Supervised P3DROVFX `ii-p3drovfx` (Material 3 Expressive Quickshell) provider.
///
/// Launches Fedora's ABI-verified Quickshell binary explicitly by path (preferring a
/// fingerprinted `QS_NO_FILE_VFS=1` local-QML module cache for native Qt6 `.qmlc`
/// bytecode caching, with clean fallback to `/usr/share/quickshell/ii-p3drovfx`) and
/// isolates PIDs by command-line path so it never collides with other shells.
pub struct IiP3drovfxProvider {
    qs_bin: PathBuf,
    config_dir: PathBuf,
}

impl Default for IiP3drovfxProvider {
    fn default() -> Self {
        let home_opt = std::env::var("HOME").ok().filter(|s| !s.trim().is_empty());
        let checkout = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("../../vendor/ii-p3drovfx")));
        let candidates = [
            std::env::var_os("SOLARUI_II_P3DROVFX_DIR").map(PathBuf::from),
            Some(PathBuf::from("/usr/share/quickshell/ii-p3drovfx")),
            Some(PathBuf::from("/etc/xdg/quickshell/ii-p3drovfx")),
            home_opt.map(|h| PathBuf::from(h).join(".config/quickshell/ii-p3drovfx")),
            checkout,
        ];
        let config_dir = candidates
            .into_iter()
            .flatten()
            .find(|path| path.join("shell.qml").is_file())
            .unwrap_or_else(|| PathBuf::from("/usr/share/quickshell/ii-p3drovfx"));

        let qs_bin = solar_common::resolve_quickshell_binary();

        Self { qs_bin, config_dir }
    }
}

impl IiP3drovfxProvider {
    pub fn new() -> Self {
        Self::default()
    }

    fn resolved_qs_bin(&self) -> PathBuf {
        solar_common::resolve_quickshell_binary_checked().unwrap_or_else(|| self.qs_bin.clone())
    }

    pub fn effective_launch_dir(&self) -> PathBuf {
        if let Some(cache_base) = local_qml_cache_base() {
            let stamp = cache_base.join(".blaze-fingerprint");
            let entry_dir = cache_base.join("quickshell/ii");
            if entry_dir.join("shell.qml").is_file() {
                if let Ok(stored) = std::fs::read_to_string(&stamp) {
                    if stored.trim() == compute_ii_source_fingerprint(&self.config_dir) {
                        return entry_dir;
                    }
                }
            }
        }
        self.config_dir.clone()
    }

    pub fn resolve_active_launch_dir() -> PathBuf {
        let provider = Self::new();
        let fallback = provider.effective_launch_dir();
        if let Some(live) = super::find_running_quickshell_path(&["ii-p3drovfx"]) {
            return live;
        }
        fallback
    }

    fn ensure_local_qml_cache(&self) -> PathBuf {
        let Some(cache_base) = local_qml_cache_base() else {
            return self.config_dir.clone();
        };
        let expected_fp = compute_ii_source_fingerprint(&self.config_dir);
        let stamp = cache_base.join(".blaze-fingerprint");
        let entry_dir = cache_base.join("quickshell/ii");
        if entry_dir.join("shell.qml").is_file() {
            if let Ok(stored) = std::fs::read_to_string(&stamp) {
                if stored.trim() == expected_fp {
                    return entry_dir;
                }
            }
        }
        let builder = self.config_dir.join("scripts/startup/build-local-qml.py");
        if !builder.is_file() {
            return self.config_dir.clone();
        }
        let Some(parent) = cache_base.parent() else {
            return self.config_dir.clone();
        };
        if std::fs::create_dir_all(parent).is_err() {
            return self.config_dir.clone();
        }
        let backup = parent.join(format!(".ii-p3drovfx-local-bak-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&backup);
        let had_old = cache_base.exists() && std::fs::rename(&cache_base, &backup).is_ok();
        if !had_old {
            let _ = std::fs::remove_dir_all(&cache_base);
        }
        // build-local-qml.py builds inside an internal staging dir and atomically renames to --output.
        match std::process::Command::new("python3")
            .arg("-B")
            .arg(&builder)
            .arg("--source")
            .arg(&self.config_dir)
            .arg("--output")
            .arg(&cache_base)
            .env_remove("QML2_IMPORT_PATH")
            .env_remove("QML_IMPORT_PATH")
            .output()
        {
            Ok(out) if out.status.success() && entry_dir.join("shell.qml").is_file() => {
                if let Err(e) = solar_common::persistence::atomic_write(&stamp, expected_fp.as_bytes()) {
                    warn!("Could not persist ii-p3drovfx local-QML fingerprint stamp: {e}");
                }
                if had_old {
                    let _ = std::fs::remove_dir_all(&backup);
                }
                info!("Prepared ii-p3drovfx local-QML cache at {:?}", entry_dir);
                entry_dir
            }
            Ok(out) => {
                warn!(
                    "build-local-qml.py failed ({}): {}",
                    out.status,
                    String::from_utf8_lossy(&out.stderr).trim()
                );
                let _ = std::fs::remove_dir_all(&cache_base);
                if had_old {
                    let _ = std::fs::rename(&backup, &cache_base);
                }
                self.config_dir.clone()
            }
            Err(e) => {
                warn!("Could not execute build-local-qml.py: {e}");
                let _ = std::fs::remove_dir_all(&cache_base);
                if had_old {
                    let _ = std::fs::rename(&backup, &cache_base);
                }
                self.config_dir.clone()
            }
        }
    }

    pub fn cmd(&self) -> tokio::process::Command {
        let launch_dir = self.effective_launch_dir();
        let mut cmd = tokio::process::Command::new(self.resolved_qs_bin());
        cmd.env_remove("LD_LIBRARY_PATH")
            .env_remove("QT_PLUGIN_PATH")
            .env_remove("QT_QPA_PLATFORM_PLUGIN_PATH")
            .env_remove("QML2_IMPORT_PATH")
            .env_remove("QML_IMPORT_PATH")
            .args(["--path"])
            .arg(&launch_dir)
            .env("QS_NO_RELOAD_POPUP", "1")
            .env("QML_DISK_CACHE", "aot,qmlc-write,qmlc-read")
            .env("SOLARUI_II_LAUNCH_DIR", &launch_dir)
            .env("XDG_CURRENT_DESKTOP", "SolarUI:Niri")
            .env("XDG_SESSION_DESKTOP", "SolarUI:Niri")
            .env("QT_QPA_PLATFORM", "wayland");
        if let Ok(value) = std::env::var("WAYLAND_DISPLAY") {
            cmd.env("WAYLAND_DISPLAY", value);
        }
        if let Ok(value) = std::env::var("XDG_RUNTIME_DIR") {
            cmd.env("XDG_RUNTIME_DIR", value);
        }
        if let Ok(sock) = solar_niri::find_niri_socket() {
            cmd.env("NIRI_SOCKET", sock);
        }
        super::apply_common_shell_env(&mut cmd, Some("ii-icon-pack"));
        cmd
    }

    async fn get_pids(&self) -> Vec<i32> {
        let needle = self.config_dir.to_string_lossy();
        let cache_needle = local_qml_cache_base()
            .map(|b| b.join("quickshell/ii").to_string_lossy().into_owned());
        super::find_uid_process_pids(|comm, text| {
            super::is_quickshell_comm(comm)
                && (text.contains(needle.as_ref())
                    || cache_needle
                        .as_deref()
                        .is_some_and(|cn| text.contains(cn)))
                && !text.contains(" ipc ")
        })
    }

    pub async fn ipc(&self, target: &str, function: &str) -> Result<std::process::Output> {
        self.cmd()
            .args(["ipc", "call", target, function])
            .output_timeout()
            .await
    }

    pub async fn ipc_with_arg(
        &self,
        target: &str,
        function: &str,
        arg: &str,
    ) -> Result<std::process::Output> {
        self.cmd()
            .args(["ipc", "call", target, function, arg])
            .output_timeout()
            .await
    }

    async fn ipc_checked(&self, target: &str, function: &str) -> Result<()> {
        let output = self.ipc(target, function).await?;
        anyhow::ensure!(
            output.status.success(),
            "ii-p3drovfx IPC failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(())
    }

    pub fn ipc_target(action: ShellAction) -> (&'static str, &'static str) {
        match action {
            ShellAction::Launcher | ShellAction::Overview | ShellAction::WindowSwitcher => {
                ("search", "toggle")
            }
            ShellAction::ControlCenter | ShellAction::Dashboard => ("sidebarRight", "toggle"),
            ShellAction::Session => ("session", "toggle"),
            ShellAction::Settings => ("settings", "toggle"),
        }
    }

    pub async fn lock_session(&self) -> Result<()> {
        self.ipc_checked("lock", "activate").await
    }

    pub async fn is_locked(&self) -> bool {
        let Ok(out) = self.ipc("lock", "isLocked").await else {
            return false;
        };
        out.status.success()
            && String::from_utf8_lossy(&out.stdout)
                .trim()
                .eq_ignore_ascii_case("true")
    }
}

#[async_trait]
impl ShellProvider for IiP3drovfxProvider {
    fn name(&self) -> &'static str {
        "ii-p3drovfx"
    }

    async fn is_installed(&self) -> bool {
        self.config_dir.join("shell.qml").is_file()
            && solar_common::resolve_quickshell_binary_checked().is_some()
    }

    async fn start(&self) -> Result<()> {
        if self.health_check().await.unwrap_or(false) {
            return Ok(());
        }
        if !self.get_pids().await.is_empty() {
            self.stop().await?;
        }
        anyhow::ensure!(
            self.is_installed().await,
            "ii-p3drovfx or a Qt6-ABI-compatible Quickshell binary is not installed"
        );

        // Pre-seed states.json if absent (eliminates 6s Persistent.qml first-run stall)
        // and heal any legacy nested JsonObject maps that SIGSEGV on Qt 6.12+.
        let state_base = std::env::var_os("XDG_STATE_HOME")
            .filter(|v| !v.is_empty())
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .filter(|v| !v.is_empty())
                    .map(|h| std::path::PathBuf::from(h).join(".local/state"))
            });
        if let Some(base) = state_base {
            let states_file = base.join("quickshell/states.json");
            match ensure_states_json_ready(&states_file) {
                Ok(true) => info!(
                    "Prepared/migrated ii-p3drovfx states.json at {:?}",
                    states_file
                ),
                Ok(false) => {}
                Err(e) => warn!("Could not prepare ii-p3drovfx states.json: {e:#}"),
            }
        }

        // Pre-seed/update config.json (configVersion=35 + canonical SolarUI wallpaper + UI locale)
        // so ii-p3drovfx reaches Config.ready cleanly, preserves the user's wallpaper, and speaks
        // the active SolarUI language on first frame.
        crate::wallpaper::sync_wallpaper_config_for_engine(crate::engine::ShellEngine::IiP3drovfx);
        super::sync_external_shell_languages(solar_common::SolarConfig::load().ui_language);
        let cfg_base = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .filter(|v| !v.is_empty())
                    .map(|h| std::path::PathBuf::from(h).join(".config"))
            });
        if let Some(base) = cfg_base {
            let cfg_dir = base.join("ii-p3drovfx");
            let cfg_file = cfg_dir.join("config.json");
            if std::fs::symlink_metadata(&cfg_file).is_err()
                && std::fs::create_dir_all(&cfg_dir).is_ok()
            {
                use std::io::Write;
                use std::os::unix::fs::OpenOptionsExt;
                if let Ok(mut f) = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .custom_flags(libc::O_NOFOLLOW)
                    .mode(0o600)
                    .open(&cfg_file)
                {
                    let _ = f.write_all(b"{\"configVersion\": 35}\n");
                }
            }
        }

        let launch_dir = self.ensure_local_qml_cache();
        info!(
            "Starting ii-p3drovfx from {:?} using {:?}",
            launch_dir,
            self.resolved_qs_bin()
        );
        let child = self
            .cmd()
            .arg("--daemonize")
            .spawn()
            .context("Cannot start ii-p3drovfx")?;

        let outcome = super::wait_for_quickshell_daemon_ready(
            child,
            Duration::from_secs(30),
            Duration::from_millis(200),
            8,
            || async { self.health_check().await.unwrap_or(false) },
            || async { !self.get_pids().await.is_empty() },
        )
        .await;
        if outcome == super::DaemonReadyOutcome::Ready {
            return Ok(());
        }
        let diagnostics = self
            .cmd()
            .arg("log")
            .output_timeout()
            .await
            .map(|out| {
                format!(
                    "{}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                )
            })
            .unwrap_or_else(|error| format!("log unavailable: {error:#}"));
        let _ = self.stop().await;
        let tail = diagnostics
            .lines()
            .rev()
            .take(20)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n");
        bail!("ii-p3drovfx failed to start ({outcome:?})\n{tail}")
    }

    async fn stop(&self) -> Result<()> {
        let pids = self.get_pids().await;
        if pids.is_empty() {
            return Ok(());
        }
        let tracked = super::signal_pid_tree(&pids, "-TERM").await;
        for _ in 0..80 {
            if self.get_pids().await.is_empty() {
                let leftovers: Vec<i32> = tracked
                    .iter()
                    .copied()
                    .filter(|pid| !pids.contains(pid))
                    .collect();
                super::kill_pids_direct(&leftovers, libc::SIGTERM);
                return Ok(());
            }
            sleep(Duration::from_millis(25)).await;
        }
        warn!("ii-p3drovfx ignored SIGTERM; terminating owned PIDs");
        let remaining = self.get_pids().await;
        let _ = super::signal_pid_tree(&remaining, "-KILL").await;
        super::kill_pids_direct(&tracked, libc::SIGKILL);
        sleep(Duration::from_millis(120)).await;
        anyhow::ensure!(
            self.get_pids().await.is_empty(),
            "ii-p3drovfx processes could not be stopped"
        );
        Ok(())
    }

    async fn process_alive(&self) -> bool {
        !self.get_pids().await.is_empty()
    }

    async fn health_check(&self) -> Result<bool> {
        let pids = self.get_pids().await;
        if pids.is_empty() || !super::has_quickshell_ipc_socket(&pids) {
            return Ok(false);
        }
        let output = match self.ipc("solarui", "ping").await {
            Ok(output) => output,
            Err(_) => return Ok(false),
        };
        Ok(output.status.success()
            && String::from_utf8_lossy(&output.stdout)
                .to_lowercase()
                .contains("ready"))
    }

    async fn dispatch(&self, action: ShellAction) -> Result<()> {
        let (target, function) = Self::ipc_target(action);
        self.ipc_checked(target, function).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solar_actions_have_stable_ii_p3drovfx_ipc_targets() {
        assert_eq!(
            IiP3drovfxProvider::ipc_target(ShellAction::Launcher),
            ("search", "toggle")
        );
        assert_eq!(
            IiP3drovfxProvider::ipc_target(ShellAction::ControlCenter),
            ("sidebarRight", "toggle")
        );
        assert_eq!(
            IiP3drovfxProvider::ipc_target(ShellAction::Session),
            ("session", "toggle")
        );
        assert_eq!(
            IiP3drovfxProvider::ipc_target(ShellAction::Settings),
            ("settings", "toggle")
        );
    }

    #[test]
    fn cmd_sanitizes_qt_env_and_exports_icon_cursor_and_theme_lock() {
        let provider = IiP3drovfxProvider::new();
        let std_cmd = provider.cmd().into_std();
        let envs: Vec<(&std::ffi::OsStr, Option<&std::ffi::OsStr>)> = std_cmd.get_envs().collect();
        for key in [
            "LD_LIBRARY_PATH",
            "QT_PLUGIN_PATH",
            "QT_QPA_PLATFORM_PLUGIN_PATH",
            "QML2_IMPORT_PATH",
            "QML_IMPORT_PATH",
        ] {
            assert!(
                envs.iter()
                    .any(|(k, v)| *k == std::ffi::OsStr::new(key) && v.is_none()),
                "Expected {key} to be explicitly removed in IiP3drovfxProvider::cmd()"
            );
        }
        for key in ["QS_ICON_THEME", "XCURSOR_THEME", "XCURSOR_SIZE", "SOLARUI_THEME_LOCK"] {
            assert!(
                envs.iter()
                    .any(|(k, v)| *k == std::ffi::OsStr::new(key) && v.is_some()),
                "Expected {key} to be explicitly exported in IiP3drovfxProvider::cmd()"
            );
        }
    }

    #[test]
    fn migrate_legacy_states_json_converts_nested_object_maps_and_refuses_symlinks() {
        let td = tempfile::tempdir().unwrap();
        let states = td.path().join("states.json");
        let legacy = serde_json::json!({
            "wallpaper": {
                "favourites": ["/a.png"],
                "favouriteDirectories": [],
                "dimensions": {
                    "/usr/share/backgrounds/blazeos/wallpaperplant.jpeg": { "width": 1920, "height": 1080 }
                }
            },
            "overview": {
                "realGnomeAreas": {
                    "eDP-1": { "x": 0, "y": 40, "width": 1920, "height": 900 }
                }
            }
        });
        std::fs::write(&states, serde_json::to_string_pretty(&legacy).unwrap()).unwrap();

        assert!(migrate_legacy_states_json(&states).unwrap());
        let migrated: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&states).unwrap()).unwrap();
        assert!(migrated["wallpaper"].get("dimensions").is_none());
        assert!(migrated["overview"].get("realGnomeAreas").is_none());
        let dims: serde_json::Value =
            serde_json::from_str(migrated["wallpaper"]["dimensionsJson"].as_str().unwrap())
                .unwrap();
        assert_eq!(
            dims["/usr/share/backgrounds/blazeos/wallpaperplant.jpeg"]["width"].as_i64(),
            Some(1920)
        );
        let areas: serde_json::Value =
            serde_json::from_str(migrated["overview"]["realGnomeAreasJson"].as_str().unwrap())
                .unwrap();
        assert_eq!(areas["eDP-1"]["height"].as_i64(), Some(900));

        // Second pass is a no-op
        assert!(!migrate_legacy_states_json(&states).unwrap());

        // Symlink is safely ignored
        let outside = td.path().join("outside.json");
        std::fs::write(&outside, serde_json::to_string(&legacy).unwrap()).unwrap();
        let link = td.path().join("link.json");
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        assert!(!migrate_legacy_states_json(&link).unwrap());
        let untouched: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&outside).unwrap()).unwrap();
        assert!(untouched["wallpaper"].get("dimensions").is_some());
    }

    #[test]
    fn ensure_states_json_ready_seeds_empty_object_and_preserves_existing() {
        let td = tempfile::tempdir().unwrap();
        let states = td.path().join("quickshell/states.json");
        assert!(ensure_states_json_ready(&states).unwrap());
        assert_eq!(std::fs::read_to_string(&states).unwrap().trim(), "{}");
        // Second call is a no-op
        assert!(!ensure_states_json_ready(&states).unwrap());
    }
}

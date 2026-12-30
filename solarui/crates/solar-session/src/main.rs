use anyhow::Result;
use solar_common::session_health::{
    dismiss_recovery_notice, load_recovery_state, reconcile_and_validate_session_configs,
    reset_to_system_default, restore_from_last_good, validate_niri_config, SessionHealthPaths,
};
use solar_common::SolarConfig;
use solar_session::run_supervised_compositor;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use tracing::{error, info};

fn handle_cli_flags(args: &[String]) -> Option<Result<i32>> {
    let json_mode = args.iter().any(|a| a == "--json");
    let mut action: Option<&str> = None;
    for arg in args.iter().skip(1) {
        match arg.as_str() {
            "--check-config"
            | "--recovery-status"
            | "--restore-last-good"
            | "--reset-system-default"
            | "--dismiss-recovery"
            | "--help"
            | "-h" => {
                action = Some(arg.as_str());
                break;
            }
            _ => {}
        }
    }
    let cmd = action?;
    let paths = SessionHealthPaths::from_env();

    match cmd {
        "--help" | "-h" => {
            println!(
                "Usage: solar-session [--check-config | --recovery-status | --restore-last-good | --reset-system-default | --dismiss-recovery] [--json]"
            );
            Some(Ok(0))
        }
        "--check-config" => {
            let kdl = if paths.user_niri_kdl().is_file() {
                paths.user_niri_kdl()
            } else {
                paths
                    .system_niri_paths
                    .iter()
                    .find(|p| p.is_file())
                    .cloned()
                    .unwrap_or_else(|| paths.user_niri_kdl())
            };
            let niri_res = validate_niri_config(&paths.niri_bin, &kdl);
            let toml_path = paths.user_config_toml();
            let toml_res = if toml_path.exists() {
                SolarConfig::try_load_from(&toml_path).map(|_| ())
            } else {
                Ok(())
            };
            let ok = niri_res.is_ok() && toml_res.is_ok();
            if json_mode {
                let payload = serde_json::json!({
                    "valid": ok,
                    "niri_config": kdl,
                    "niri_error": niri_res.as_ref().err(),
                    "toml_config": toml_path,
                    "toml_error": toml_res.as_ref().err().map(|e| e.to_string()),
                });
                println!(
                    "{}",
                    serde_json::to_string_pretty(&payload).unwrap_or_default()
                );
            } else if ok {
                println!("Session config valid ({})", kdl.display());
            } else {
                if let Err(ref e) = niri_res {
                    eprintln!("niri.kdl invalid: {e}");
                }
                if let Err(ref e) = toml_res {
                    eprintln!("config.toml invalid: {e}");
                }
            }
            Some(Ok(if ok { 0 } else { 1 }))
        }
        "--recovery-status" => {
            let rec = match load_recovery_state(&paths) {
                Ok(r) => r,
                Err(e) => return Some(Err(e.into())),
            };
            let has_last_good = paths.last_good_niri_kdl().is_file();
            if json_mode {
                let payload = serde_json::json!({
                    "has_last_good": has_last_good,
                    "last_good_dir": paths.last_good_dir,
                    "broken_dir": paths.broken_dir,
                    "record": rec,
                });
                println!(
                    "{}",
                    serde_json::to_string_pretty(&payload).unwrap_or_default()
                );
            } else if let Some(r) = rec {
                println!(
                    "pending={} reason={:?} source={} root_rollback={} repaired={}",
                    r.pending_notice,
                    r.reason,
                    r.fallback_source.as_str(),
                    r.root_rollback_triggered,
                    r.repaired_files.join(",")
                );
            } else {
                println!("pending=false has_last_good={has_last_good}");
            }
            Some(Ok(0))
        }
        "--restore-last-good" => {
            let rec = match restore_from_last_good(&paths) {
                Ok(r) => r,
                Err(e) => return Some(Err(e.into())),
            };
            if json_mode {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&rec).unwrap_or_default()
                );
            } else {
                println!("Restored last_good_config: {}", rec.repaired_files.join(", "));
            }
            Some(Ok(0))
        }
        "--reset-system-default" => {
            let rec = match reset_to_system_default(&paths) {
                Ok(r) => r,
                Err(e) => return Some(Err(e.into())),
            };
            if json_mode {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&rec).unwrap_or_default()
                );
            } else {
                println!("Reset to system default ({})", rec.fallback_source.as_str());
            }
            Some(Ok(0))
        }
        "--dismiss-recovery" => {
            let changed = match dismiss_recovery_notice(&paths) {
                Ok(c) => c,
                Err(e) => return Some(Err(e.into())),
            };
            if json_mode {
                println!("{}", serde_json::json!({ "dismissed": changed }));
            } else {
                println!("dismissed={changed}");
            }
            Some(Ok(0))
        }
        _ => None,
    }
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if let Some(res) = handle_cli_flags(&args) {
        let code = res?;
        if code != 0 {
            std::process::exit(code);
        }
        return Ok(());
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "solar_session=info".into()),
        )
        .init();

    info!("=========================================");
    info!("   Starting BlazeOS SolarUI Session      ");
    info!("=========================================");

    // 1. Setup Wayland & Desktop environment variables
    std::env::set_var("XDG_CURRENT_DESKTOP", "SolarUI");
    std::env::set_var("XDG_SESSION_TYPE", "wayland");
    std::env::set_var("XDG_SESSION_DESKTOP", "SolarUI");
    std::env::set_var("DESKTOP_SESSION", "SolarUI");
    std::env::set_var("MOZ_ENABLE_WAYLAND", "1");
    std::env::set_var("QT_QPA_PLATFORM", "wayland;xcb");
    std::env::set_var("CLUTTER_BACKEND", "wayland");

    // ChromeOS Ash Performance & Low-Power Idle Optimizations
    let is_vm = std::process::Command::new("systemd-detect-virt")
        .args(["--vm", "--quiet"])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
        || (std::path::Path::new("/sys/class/dmi/id/product_name").exists()
            && std::fs::read_to_string("/sys/class/dmi/id/product_name")
                .map(|s| {
                    let lower = s.to_lowercase();
                    lower.contains("virtualbox")
                        || lower.contains("vmware")
                        || lower.contains("qemu")
                        || lower.contains("kvm")
                        || lower.contains("bochs")
                })
                .unwrap_or(false));

    if is_vm {
        info!("Virtual Machine environment detected; configuring rock-solid basic QtQuick render loop.");
        std::env::set_var("QSG_RENDER_LOOP", "basic");
    } else if std::env::var("QSG_RENDER_LOOP").is_err() {
        std::env::set_var("QSG_RENDER_LOOP", "threaded");
    }
    std::env::set_var("QT_QUICK_BACKEND", "rhi");
    std::env::set_var("QSG_RHI_BACKEND", "opengl");

    // Initialize portal configs & systemd graphical session target for PipeWire / OBS screencast
    setup_desktop_portals();
    reconcile_gtk_icon_theme();
    if let Some(shell_bin) = find_binary("solar-shell") {
        let _ = Command::new(shell_bin).arg("sync-appearance").status();
    }

    // Branding belongs in shell assets; do not inject GTK/Pango overrides into
    // every application launched by this session.

    // Configure Noctalia to use SolarUI branded assets (Signature SolarUI translations & icons)
    if let Some(assets_dir) = find_noctalia_assets_dir() {
        info!("Using SolarUI Noctalia assets directory: {:?}", assets_dir);
        std::env::set_var("NOCTALIA_ASSETS_DIR", &assets_dir);
    }

    // 2. Prepare Solar runtime directories
    let runtime_dir = solar_common::get_solar_runtime_dir();
    let _ = std::fs::create_dir_all(&runtime_dir);

    // 2.5. Run idempotent reversible user configuration migrations (e.g. delta compaction)
    match blaze_config_migrate::run_default_user_migrations() {
        Ok(rep) if !rep.applied.is_empty() => info!(
            "Applied user configuration migration(s): {}",
            rep.applied.join(", ")
        ),
        Ok(_) => {}
        Err(err) => tracing::warn!("Non-fatal user configuration migration notice: {err}"),
    }

    // 3. Validate and prepare Solar Niri config (Tier 2 Session Health pre-flight)
    let health_paths = SessionHealthPaths::from_env();
    let prepared = reconcile_and_validate_session_configs(&health_paths);
    let config_path = prepared.niri_config_path.clone();
    info!(
        "Using Niri configuration: {:?} (fallback={})",
        config_path, prepared.used_fallback
    );

    // 4. Start SolarCore in background if not already running via systemd
    let solar_core_bin =
        find_binary("solar-core").unwrap_or_else(|| PathBuf::from("/usr/bin/solar-core"));
    if solar_core_bin.exists() {
        info!(
            "Spawning SolarCore platform daemon from {:?}",
            solar_core_bin
        );
        let _ = Command::new(&solar_core_bin).spawn();
    }

    // 4.5. Synchronize display scale if configured (multi-monitor & per-output)
    let solar_cfg = solar_common::SolarConfig::load();
    let global_scale = solar_cfg.display.scale;
    let custom_outputs = solar_cfg.display.outputs.clone();
    let has_custom = !custom_outputs.is_empty();
    let has_scale_change = (global_scale - 1.0).abs() > 0.001 || has_custom;

    if has_scale_change {
        info!(
            "Applying persistent display scale (global: {}, custom outputs: {})",
            global_scale,
            custom_outputs.len()
        );
        std::thread::spawn(move || {
            for _ in 0..40 {
                std::thread::sleep(std::time::Duration::from_millis(200));
                let out = Command::new("niri")
                    .args(["msg", "--json", "outputs"])
                    .output();
                if let Ok(output) = out {
                    if output.status.success() {
                        let text = String::from_utf8_lossy(&output.stdout);
                        let global_scale_str = format!("{:.2}", global_scale);
                        for token in text.split('"') {
                            if token == "Virtual-1"
                                || token.starts_with("eDP")
                                || token.starts_with("HDMI")
                                || token.starts_with("DP-")
                            {
                                if let Some(m) = custom_outputs.iter().find(|o| o.name == token) {
                                    if let Some(ref mode_str) = m.mode {
                                        let subcmd = if m.custom_mode { "custom-mode" } else { "mode" };
                                        let _ = Command::new("niri")
                                            .args(["msg", "output", token, subcmd, mode_str])
                                            .status();
                                    }
                                }
                                let scale_to_apply = if let Some(m) = custom_outputs.iter().find(|o| o.name == token) {
                                    format!("{:.2}", m.scale)
                                } else {
                                    global_scale_str.clone()
                                };
                                let _ = Command::new("niri")
                                    .args(["msg", "output", token, "scale", &scale_to_apply])
                                    .status();
                            }
                        }
                        let _ = Command::new("gsettings")
                            .args([
                                "set",
                                "org.gnome.desktop.interface",
                                "text-scaling-factor",
                                &global_scale_str,
                            ])
                            .status();
                        break;
                    }
                }
            }
        });
    }

    // 5. Supervise Niri compositor across 3s startup stability window
    let niri_bin = find_binary("niri").unwrap_or_else(|| PathBuf::from("/usr/bin/niri"));
    if !niri_bin.exists() {
        error!("Fatal: niri compositor binary not found at {:?}", niri_bin);
        anyhow::bail!("Niri compositor is required to run SolarUI. Please install niri.");
    }

    let crash_window_ms = std::env::var("BLAZE_SESSION_CRASH_WINDOW_MS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(3000);
    info!(
        "Supervising Niri Wayland session: {:?} (crash_window={}ms)",
        niri_bin, crash_window_ms
    );

    let code = run_supervised_compositor(
        &niri_bin,
        &health_paths,
        prepared,
        Duration::from_millis(crash_window_ms),
        &[],
    )?;
    if code != 0 {
        std::process::exit(code);
    }
    Ok(())
}

fn find_binary(name: &str) -> Option<PathBuf> {
    // 1. Check same directory as current exe (for dev/testing)
    if let Ok(current_exe) = std::env::current_exe() {
        if let Some(parent) = current_exe.parent() {
            let candidate = parent.join(name);
            if candidate.exists() {
                return Some(candidate);
            }
        }
    }

    // 2. Check PATH
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(name);
            if candidate.exists() {
                return Some(candidate);
            }
        }
    }

    // 3. Common system locations
    for loc in &["/usr/local/bin", "/usr/bin"] {
        let candidate = Path::new(loc).join(name);
        if candidate.exists() {
            return Some(candidate);
        }
    }

    None
}

fn find_noctalia_assets_dir() -> Option<PathBuf> {
    // 1. User local directory: ~/.local/share/solarui/noctalia-assets
    if let Ok(home) = std::env::var("HOME") {
        let user_assets = PathBuf::from(home).join(".local/share/solarui/noctalia-assets");
        if user_assets.exists() && user_assets.join("translations/en.json").exists() {
            return Some(user_assets);
        }
    }

    // 2. System directory: /usr/share/solarui/noctalia-assets
    let sys_assets = PathBuf::from("/usr/share/solarui/noctalia-assets");
    if sys_assets.exists() && sys_assets.join("translations/en.json").exists() {
        return Some(sys_assets);
    }

    // 3. Workspace directory: <root>/data/noctalia-assets
    if let Ok(current_exe) = std::env::current_exe() {
        if let Some(parent) = current_exe.parent() {
            let ws_assets = parent.join("../../data/noctalia-assets");
            if ws_assets.exists() && ws_assets.join("translations/en.json").exists() {
                return Some(ws_assets);
            }
        }
    }

    None
}

fn setup_desktop_portals() {
    if let Ok(home) = std::env::var("HOME") {
        let home_path = PathBuf::from(home);

        // 1. Ensure ~/.config/xdg-desktop-portal/solarui-portals.conf uses gtk + blazeos wallpaper portal
        let portal_dir = home_path.join(".config/xdg-desktop-portal");
        let _ = std::fs::create_dir_all(&portal_dir);
        let portal_conf = portal_dir.join("solarui-portals.conf");
        let desired_portals = "[preferred]\ndefault=gtk;\norg.freedesktop.impl.portal.FileChooser=gtk;\norg.freedesktop.impl.portal.AppChooser=gtk;\norg.freedesktop.impl.portal.Print=gtk;\norg.freedesktop.impl.portal.Access=gtk;\norg.freedesktop.impl.portal.Notification=gtk;\norg.freedesktop.impl.portal.Secret=gnome-keyring;\norg.freedesktop.impl.portal.ScreenCast=gnome;\norg.freedesktop.impl.portal.Screenshot=gnome;\norg.freedesktop.impl.portal.Wallpaper=blazeos;\n";
        let should_update = if !portal_conf.exists() {
            true
        } else if let Ok(existing) = std::fs::read_to_string(&portal_conf) {
            existing.contains("default=gnome;gtk;") && !existing.contains("org.freedesktop.impl.portal.Wallpaper=")
        } else {
            false
        };
        if should_update {
            let _ = std::fs::write(&portal_conf, desired_portals);
        }

        // 2. Ensure ~/.config/systemd/user/solarui-session.service exists
        let systemd_dir = home_path.join(".config/systemd/user");
        let _ = std::fs::create_dir_all(&systemd_dir);
        let service_file = systemd_dir.join("solarui-session.service");
        if !service_file.exists() {
            let content = "[Unit]\nDescription=SolarUI Session Manager\nBindsTo=graphical-session.target\nBefore=graphical-session.target\n\n[Service]\nType=oneshot\nRemainAfterExit=yes\nExecStart=/usr/bin/true\nNice=-10\nOOMScoreAdjust=-500\n";
            if std::fs::write(&service_file, content).is_ok() {
                let _ = Command::new("systemctl")
                    .args(["--user", "daemon-reload"])
                    .status();
            }
        }
    }

    let _ = Command::new("systemctl")
        .args([
            "--user",
            "import-environment",
            "WAYLAND_DISPLAY",
            "XDG_CURRENT_DESKTOP",
            "XDG_SESSION_TYPE",
            "XDG_SESSION_DESKTOP",
            "DESKTOP_SESSION",
        ])
        .status();
    let _ = Command::new("dbus-update-activation-environment")
        .args([
            "--systemd",
            "WAYLAND_DISPLAY",
            "XDG_CURRENT_DESKTOP",
            "XDG_SESSION_TYPE",
            "XDG_SESSION_DESKTOP",
            "DESKTOP_SESSION",
        ])
        .status();
    let _ = Command::new("systemctl")
        .args(["--user", "start", "solarui-session.service"])
        .status();
}

fn is_icon_theme_installed(theme_name: &str) -> bool {
    let clean = theme_name.trim().trim_matches('\'').trim_matches('"');
    if clean.is_empty() {
        return false;
    }
    let mut dirs = vec![
        PathBuf::from("/usr/share/icons"),
        PathBuf::from("/usr/local/share/icons"),
    ];
    if let Ok(home) = std::env::var("HOME") {
        let hp = PathBuf::from(home);
        dirs.push(hp.join(".local/share/icons"));
        dirs.push(hp.join(".icons"));
    }
    dirs.into_iter()
        .any(|base| base.join(clean).join("index.theme").is_file())
}

fn reconcile_gtk_icon_theme() {
    let fallback_theme = if is_icon_theme_installed("Colloid-Grey-Dark") {
        "Colloid-Grey-Dark"
    } else if is_icon_theme_installed("Colloid-Dark") {
        "Colloid-Dark"
    } else if is_icon_theme_installed("Papirus-Dark") {
        "Papirus-Dark"
    } else {
        "Adwaita"
    };

    if let Ok(out) = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "icon-theme"])
        .output()
    {
        if out.status.success() {
            let raw = String::from_utf8_lossy(&out.stdout);
            let current = raw.trim().trim_matches('\'').trim_matches('"');
            if !is_icon_theme_installed(current) {
                info!(
                    "Configured GTK icon theme '{}' is not installed; switching to '{}'",
                    current, fallback_theme
                );
                let _ = Command::new("gsettings")
                    .args([
                        "set",
                        "org.gnome.desktop.interface",
                        "icon-theme",
                        fallback_theme,
                    ])
                    .status();
            }
        }
    }

    if let Ok(home) = std::env::var("HOME") {
        let hp = PathBuf::from(home);
        for rel in [".config/gtk-3.0/settings.ini", ".config/gtk-4.0/settings.ini"] {
            let ini_path = hp.join(rel);
            let Ok(content) = std::fs::read_to_string(&ini_path) else {
                continue;
            };
            let mut changed = false;
            let mut out_lines: Vec<String> = Vec::new();
            for line in content.lines() {
                if let Some(rest) = line.strip_prefix("gtk-icon-theme-name=") {
                    let theme_val = rest.trim();
                    if !is_icon_theme_installed(theme_val) {
                        out_lines.push(format!("gtk-icon-theme-name={}", fallback_theme));
                        changed = true;
                        continue;
                    }
                }
                out_lines.push(line.to_string());
            }
            if changed {
                let mut rebuilt = out_lines.join("\n");
                rebuilt.push('\n');
                let _ = std::fs::write(&ini_path, rebuilt);
            }
        }
    }
}

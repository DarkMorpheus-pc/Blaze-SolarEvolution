// ==============================================================================
// SolarUI GTA V-Style "Boyut değiştiriliyor..." Shell Dimension Transition
// Orchestrates parallel per-output grim captures, detached Quickshell Overlay,
// optional subtle synthesized low-pass beat pulse, and RAII crash-safe cleanup.
// ==============================================================================

use crate::engine::ShellEngine;
use solar_common::i18n::ui_lang;
use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use tracing::warn;

const TRANSITION_STATE_FILE: &str = "shell-transition.json";
const TRANSITION_READY_FILE: &str = "shell-transition-ready";

pub fn target_display_name(target: ShellEngine) -> &'static str {
    match target {
        ShellEngine::Noctalia => "Noctalia",
        ShellEngine::Caelestia => "Caelestia",
        ShellEngine::End4Pc => "end4-pC",
        ShellEngine::IiP3drovfx => "ii-p3drovfx",
        ShellEngine::We10x => "We10X",
        ShellEngine::SolarNative => "SolarUI Native (Beta)",
    }
}

pub fn transition_title() -> &'static str {
    if ui_lang().is_en() {
        "Switching dimensions..."
    } else {
        "Boyut değiştiriliyor..."
    }
}

pub fn resolve_transition_qml_dir() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(env_dir) = std::env::var("SOLARUI_TRANSITION_DIR") {
        if !env_dir.trim().is_empty() {
            candidates.push(PathBuf::from(env_dir));
        }
    }
    candidates.push(PathBuf::from("/usr/share/solarui/shell-transition"));
    candidates.push(PathBuf::from("/etc/solarui/shell-transition"));
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("../../../blazeos_custom_apps/usr/share/solarui/shell-transition"));
            candidates.push(dir.join("../../blazeos_custom_apps/usr/share/solarui/shell-transition"));
        }
    }
    candidates
        .into_iter()
        .find(|d| d.join("shell.qml").is_file())
}

pub fn compute_mirror_seek_ms(reverse_pos_ms: u64, duration_ms: u64) -> u64 {
    if duration_ms == 0 {
        return 0;
    }
    duration_ms.saturating_sub(reverse_pos_ms)
}

/// Resolves an optional Option 2A SuperWallpaper choreography payload for the
/// `"Boyut değiştiriliyor..."` shell-switch overlay. Returns `None` in `Static`
/// mode or when no valid shader/cached reverse video pack is available so the
/// overlay seamlessly falls back to the classic GTA V 3-beat choreography.
pub fn resolve_shell_switch_super_wallpaper(
    cfg: &solar_common::SolarConfig,
    cache_base: &Path,
) -> Option<serde_json::Value> {
    let sw = &cfg.solar_wallpaper;
    if sw.mode == solar_common::SolarWallpaperMode::Static {
        return None;
    }
    let vp = Path::new(&sw.video_path);
    if !vp.is_file() {
        return None;
    }
    let is_dark = !cfg.effective_appearance().preset.is_light();
    if crate::solar_wallpaper::is_shader_path(vp) {
        let meta = crate::solar_wallpaper::load_meta_for_asset(vp);
        let poster = crate::solar_wallpaper::resolve_effective_poster_with_accent(
            vp,
            is_dark,
            &sw.accent_override,
        )
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
        return Some(serde_json::json!({
            "kind": "shader",
            "shader_path": vp.to_string_lossy(),
            "poster": poster,
            "dark_mode": is_dark,
            "accent_hex": crate::solar_wallpaper::resolve_active_accent_hex(cfg),
            "speed": meta.as_ref().map(|m| m.speed).unwrap_or(1.0),
        }));
    }

    let pack = crate::solar_wallpaper::resolve_cached_reverse_pack_fast(sw, cache_base)?;
    let baked_ease_out = crate::solar_wallpaper::load_meta_for_asset(vp)
        .map(|m| m.baked_ease_out)
        .unwrap_or(false);
    Some(serde_json::json!({
        "kind": "video",
        "forward_video": pack.forward_video,
        "reverse_video": pack.reverse_video,
        "first_frame": pack.first_frame,
        "last_frame": pack.last_frame,
        "baked_ease_out": baked_ease_out,
    }))
}

#[allow(clippy::too_many_arguments)]
pub fn build_transition_state_json(
    phase: &str,
    owner_pid: u32,
    title: &str,
    target_label: &str,
    wallpaper_path: &str,
    captures: &HashMap<String, String>,
    sound_enabled: bool,
    nonce: u64,
    super_wallpaper: Option<&serde_json::Value>,
) -> serde_json::Value {
    serde_json::json!({
        "phase": phase,
        "owner_pid": owner_pid,
        "title": title,
        "target_label": target_label,
        "wallpaper_path": wallpaper_path,
        "captures": captures,
        "sound_enabled": sound_enabled,
        "nonce": nonce,
        "super_wallpaper": super_wallpaper.cloned().unwrap_or(serde_json::Value::Null),
    })
}

fn capture_active_outputs_for_transition(rt_dir: &Path) -> (HashMap<String, String>, Vec<PathBuf>) {
    let outputs = crate::magic_pointer_gui::query_active_niri_outputs();
    let pid = std::process::id();
    let mut map = HashMap::new();
    let mut files = Vec::new();

    if outputs.is_empty() {
        let out_png = rt_dir.join(format!("transition-capture-{}-0.png", pid));
        let ok = Command::new("/usr/bin/grim")
            .arg(&out_png)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok && out_png.is_file() {
            map.insert("default".to_string(), out_png.to_string_lossy().into_owned());
            files.push(out_png);
        }
        return (map, files);
    }

    let handles: Vec<_> = outputs
        .into_iter()
        .enumerate()
        .map(|(idx, name)| {
            let png = rt_dir.join(format!("transition-capture-{}-{}.png", pid, idx));
            std::thread::spawn(move || {
                let ok = Command::new("/usr/bin/grim")
                    .args(["-o", &name])
                    .arg(&png)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false);
                if ok && png.is_file() {
                    Some((name, png))
                } else {
                    let _ = fs::remove_file(&png);
                    None
                }
            })
        })
        .collect();

    for h in handles {
        if let Ok(Some((name, png))) = h.join() {
            map.insert(name, png.to_string_lossy().into_owned());
            files.push(png);
        }
    }
    (map, files)
}

/// Generates a short, warm, low-pass 3-beat rhythmic pulse WAV (48 kHz mono 16-bit PCM)
/// for optional GTA-style transition feedback without shipping binary audio assets.
pub fn synthesize_three_beat_wav(ascending: bool) -> Vec<u8> {
    let sample_rate: u32 = 48_000;
    let total_ms: u32 = 660;
    let num_samples = (sample_rate * total_ms / 1000) as usize;
    let beat_starts_ms: [usize; 3] = [0, 220, 440];
    let freqs: [f64; 3] = if ascending {
        [68.0, 82.0, 98.0]
    } else {
        [96.0, 78.0, 62.0]
    };

    let mut pcm = vec![0i16; num_samples];
    for (b_idx, &start_ms) in beat_starts_ms.iter().enumerate() {
        let start = start_ms * (sample_rate as usize) / 1000;
        let dur_samples = (145 * sample_rate as usize) / 1000;
        let base_f = freqs[b_idx];
        for i in 0..dur_samples {
            if start + i >= num_samples {
                break;
            }
            let t = i as f64 / sample_rate as f64;
            let attack = (t / 0.008).min(1.0);
            let decay = (-t * 22.0).exp();
            let env = attack * decay;
            // Subtle downward pitch envelope gives a tight cinematic sub-thump
            let freq = base_f * (1.0 + 0.35 * (-t * 35.0).exp());
            let wave = (2.0 * std::f64::consts::PI * freq * t).sin();
            let sample = (wave * env * 9500.0).clamp(-32000.0, 32000.0) as i16;
            pcm[start + i] = pcm[start + i].saturating_add(sample);
        }
    }

    let data_bytes = (pcm.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * 2).to_le_bytes()); // byte rate
    wav.extend_from_slice(&2u16.to_le_bytes()); // block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for s in pcm {
        wav.extend_from_slice(&s.to_le_bytes());
    }
    wav
}

fn play_optional_beat_audio(rt_dir: &Path, ascending: bool) {
    let wav_path = rt_dir.join(format!(
        "transition-beat-{}-{}.wav",
        std::process::id(),
        if ascending { "in" } else { "out" }
    ));
    let wav = synthesize_three_beat_wav(ascending);
    if fs::write(&wav_path, wav).is_err() {
        return;
    }
    std::thread::spawn(move || {
        let player = if Path::new("/usr/bin/pw-play").is_file() {
            "/usr/bin/pw-play"
        } else if Path::new("/usr/bin/paplay").is_file() {
            "/usr/bin/paplay"
        } else {
            let _ = fs::remove_file(&wav_path);
            return;
        };
        let _ = Command::new(player)
            .arg(&wav_path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = fs::remove_file(&wav_path);
    });
}

/// RAII handle owning a live multi-monitor Quickshell transition overlay.
/// Calling `finish_success()` plays the 3-beat zoom-in reveal; dropping early
/// (e.g. on switch failure or panic) immediately writes `phase: "abort"` and cleans up.
pub struct TransitionGuard {
    rt_dir: PathBuf,
    state_path: PathBuf,
    ready_path: PathBuf,
    capture_files: Vec<PathBuf>,
    captures_map: HashMap<String, String>,
    wallpaper_path: String,
    target_label: String,
    title: String,
    sound_enabled: bool,
    super_wallpaper: Option<serde_json::Value>,
    paused_loop_for_transition: bool,
    child: Option<Child>,
    finished: bool,
}

impl TransitionGuard {
    /// Captures active outputs and launches the overlay before the outgoing shell stops.
    /// Returns `None` gracefully if no Wayland session, Quickshell, or QML asset is present.
    pub fn begin(target: ShellEngine, sound_enabled: bool) -> Option<Self> {
        let has_wayland = std::env::var("WAYLAND_DISPLAY")
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false);
        if !has_wayland {
            return None;
        }
        let qml_dir = resolve_transition_qml_dir()?;
        let qs_bin = solar_common::resolve_quickshell_binary_checked()?;

        let rt_dir = solar_common::get_solar_runtime_dir();
        let _ = fs::create_dir_all(&rt_dir);
        let _ = fs::set_permissions(&rt_dir, fs::Permissions::from_mode(0o700));

        let state_path = rt_dir.join(TRANSITION_STATE_FILE);
        let ready_path = rt_dir.join(TRANSITION_READY_FILE);
        let _ = fs::remove_file(&ready_path);

        let wallpaper_path = crate::wallpaper::effective_wallpaper_for_engine(target);
        let (captures_map, capture_files) = capture_active_outputs_for_transition(&rt_dir);
        let title = transition_title().to_string();
        let target_label = target_display_name(target).to_string();
        let cfg = solar_common::SolarConfig::load();
        let super_wallpaper =
            resolve_shell_switch_super_wallpaper(&cfg, &crate::solar_wallpaper::cache_root_dir());
        let paused_loop_for_transition = if super_wallpaper.is_some() {
            crate::solar_wallpaper::set_active_loop_transition_pause(true)
        } else {
            false
        };

        let init_json = build_transition_state_json(
            "zoom_out",
            std::process::id(),
            &title,
            &target_label,
            &wallpaper_path,
            &captures_map,
            sound_enabled,
            1,
            super_wallpaper.as_ref(),
        );
        if let Ok(bytes) = serde_json::to_vec(&init_json) {
            let _ = solar_common::persistence::atomic_write(&state_path, &bytes);
        }

        let mut cmd = Command::new(qs_bin);
        cmd.env_remove("LD_LIBRARY_PATH")
            .env_remove("QT_PLUGIN_PATH")
            .env_remove("QT_QPA_PLATFORM_PLUGIN_PATH")
            .env_remove("QML2_IMPORT_PATH")
            .env_remove("QML_IMPORT_PATH")
            .env("QT_QPA_PLATFORM", "wayland")
            .env("QS_NO_RELOAD_POPUP", "1")
            .env("QML_DISK_CACHE", "aot,qmlc-write,qmlc-read")
            .env("SOLAR_RUNTIME_DIR", &rt_dir)
            .args(["--path"])
            .arg(&qml_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Ok(wd) = std::env::var("WAYLAND_DISPLAY") {
            cmd.env("WAYLAND_DISPLAY", wd);
        }
        if let Ok(xdg_rt) = std::env::var("XDG_RUNTIME_DIR") {
            cmd.env("XDG_RUNTIME_DIR", xdg_rt);
        }

        let child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                warn!("Could not launch shell transition overlay: {e}");
                if paused_loop_for_transition {
                    crate::solar_wallpaper::set_active_loop_transition_pause(false);
                }
                for p in &capture_files {
                    let _ = fs::remove_file(p);
                }
                let _ = fs::remove_file(&state_path);
                return None;
            }
        };

        if sound_enabled {
            play_optional_beat_audio(&rt_dir, false);
        }

        // Wait briefly for the overlay surface to map so the outgoing shell stops invisibly behind it
        let deadline = Instant::now() + Duration::from_millis(550);
        while Instant::now() < deadline {
            if ready_path.is_file() {
                // Allow first 1-2 Wayland frames to present before tearing down old shell
                std::thread::sleep(Duration::from_millis(140));
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }

        Some(Self {
            rt_dir,
            state_path,
            ready_path,
            capture_files,
            captures_map,
            wallpaper_path,
            target_label,
            title,
            sound_enabled,
            super_wallpaper,
            paused_loop_for_transition,
            child: Some(child),
            finished: false,
        })
    }

    fn write_phase(&self, phase: &str, nonce: u64) {
        let payload = build_transition_state_json(
            phase,
            std::process::id(),
            &self.title,
            &self.target_label,
            &self.wallpaper_path,
            &self.captures_map,
            self.sound_enabled,
            nonce,
            self.super_wallpaper.as_ref(),
        );
        if let Ok(bytes) = serde_json::to_vec(&payload) {
            // Always atomic_write so QML never observes a 0-byte truncated file (QML polls every 120ms).
            let _ = solar_common::persistence::atomic_write(&self.state_path, &bytes);
        }
    }

    async fn wait_child_or_kill_async(&mut self, timeout: Duration) {
        if let Some(ref mut ch) = self.child {
            let deadline = Instant::now() + timeout;
            loop {
                match ch.try_wait() {
                    Ok(Some(_)) => break,
                    Ok(None) if Instant::now() < deadline => {
                        tokio::time::sleep(Duration::from_millis(25)).await;
                    }
                    _ => {
                        let _ = ch.kill();
                        let _ = ch.wait();
                        break;
                    }
                }
            }
        }
        self.child = None;
    }

    fn wait_child_or_kill_sync(&mut self, timeout: Duration) {
        if let Some(ref mut ch) = self.child {
            let deadline = Instant::now() + timeout;
            loop {
                match ch.try_wait() {
                    Ok(Some(_)) => break,
                    Ok(None) if Instant::now() < deadline => {
                        std::thread::sleep(Duration::from_millis(25));
                    }
                    _ => {
                        let _ = ch.kill();
                        let _ = ch.wait();
                        break;
                    }
                }
            }
        }
        self.child = None;
    }

    fn cleanup_files(&self) {
        for f in &self.capture_files {
            let _ = fs::remove_file(f);
        }
        let _ = fs::remove_file(&self.ready_path);
        let _ = fs::remove_file(&self.state_path);
    }

    /// Signals QML to dismiss "Boyut değiştiriliyor..." and run either the clean Option 2A
    /// SuperWallpaper mirror-forward dive or the classic 3-beat zoom-in reveal.
    pub async fn finish_success(mut self) {
        self.finished = true;
        // Brief settle so the newly healthy shell has committed its first wallpaper + bar frame
        tokio::time::sleep(Duration::from_millis(260)).await;
        self.write_phase("zoom_in", 2);
        if self.sound_enabled {
            play_optional_beat_audio(&self.rt_dir, true);
        }
        let wait_ms = if self.super_wallpaper.is_some() {
            3400
        } else {
            1400
        };
        self.wait_child_or_kill_async(Duration::from_millis(wait_ms))
            .await;
        if self.paused_loop_for_transition {
            crate::solar_wallpaper::set_active_loop_transition_pause(false);
        }
        self.cleanup_files();
    }
}

impl Drop for TransitionGuard {
    fn drop(&mut self) {
        if !self.finished {
            self.write_phase("abort", 99);
            self.wait_child_or_kill_sync(Duration::from_millis(450));
            if self.paused_loop_for_transition {
                crate::solar_wallpaper::set_active_loop_transition_pause(false);
            }
            self.cleanup_files();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transition_state_json_contains_required_contract_fields() {
        let mut caps = HashMap::new();
        caps.insert("DP-1".to_string(), "/run/user/1000/solar/cap0.png".to_string());
        let val = build_transition_state_json(
            "zoom_out",
            4242,
            "Boyut değiştiriliyor...",
            "Noctalia",
            "/usr/share/backgrounds/blazeos/default.png",
            &caps,
            false,
            1,
            None,
        );
        assert_eq!(val["phase"], "zoom_out");
        assert_eq!(val["owner_pid"], 4242);
        assert_eq!(val["title"], "Boyut değiştiriliyor...");
        assert_eq!(val["target_label"], "Noctalia");
        assert_eq!(val["captures"]["DP-1"], "/run/user/1000/solar/cap0.png");
        assert_eq!(val["sound_enabled"], false);
    }

    #[test]
    fn transition_guard_drop_writes_abort_and_removes_captures() {
        let td = tempfile::tempdir().unwrap();
        let cap = td.path().join("cap0.png");
        let state = td.path().join(TRANSITION_STATE_FILE);
        let ready = td.path().join(TRANSITION_READY_FILE);
        fs::write(&cap, b"PNG").unwrap();
        fs::write(&state, b"{\"phase\":\"zoom_out\"}").unwrap();
        fs::write(&ready, b"").unwrap();

        {
            let _guard = TransitionGuard {
                rt_dir: td.path().to_path_buf(),
                state_path: state.clone(),
                ready_path: ready.clone(),
                capture_files: vec![cap.clone()],
                captures_map: HashMap::new(),
                wallpaper_path: String::new(),
                target_label: "We10X".to_string(),
                title: "Boyut değiştiriliyor...".to_string(),
                sound_enabled: false,
                super_wallpaper: None,
                paused_loop_for_transition: false,
                child: None,
                finished: false,
            };
        }

        assert!(!cap.exists(), "Capture PNG must be cleaned up on drop");
        assert!(!ready.exists(), "Ready marker must be cleaned up on drop");
        assert!(!state.exists(), "State JSON must be cleaned up on drop");
    }

    #[test]
    fn shell_provider_matchers_never_match_shell_transition_cmdline() {
        let transition_args: Vec<String> = vec![
            "/usr/bin/quickshell",
            "--path",
            "/usr/share/solarui/shell-transition",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        for needle in ["caelestia", "end4-pC", "ii-p3drovfx", "we10x", "noctalia"] {
            assert_eq!(
                crate::providers::parse_quickshell_path_from_args(&transition_args, &[needle]),
                None,
                "Provider needle '{}' must never match shell-transition overlay",
                needle
            );
        }
    }

    #[test]
    fn synthesize_three_beat_wav_produces_valid_riff_wave_header() {
        let wav = synthesize_three_beat_wav(false);
        assert!(wav.len() > 44);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[36..40], b"data");
    }

    #[test]
    fn build_transition_state_includes_super_wallpaper_video_and_shader_payloads() {
        let td = tempfile::tempdir().unwrap();
        let mut cfg = solar_common::SolarConfig::default();

        // 1. Static mode emits None / JSON null
        cfg.solar_wallpaper.mode = solar_common::SolarWallpaperMode::Static;
        assert_eq!(resolve_shell_switch_super_wallpaper(&cfg, td.path()), None);
        let caps = HashMap::new();
        let static_json = build_transition_state_json(
            "zoom_out",
            100,
            "Boyut değiştiriliyor...",
            "Noctalia",
            "/tmp/wp.jpg",
            &caps,
            false,
            1,
            None,
        );
        assert!(static_json["super_wallpaper"].is_null());

        // 2. Video mode with cached forward + reverse pack emits kind="video"
        let vid_src = td.path().join("super_saturn.webm");
        fs::write(&vid_src, b"dummy").unwrap();
        let meta_src = td.path().join("super_saturn.meta.json");
        fs::write(
            &meta_src,
            r#"{"id":"super_saturn","kind":"video","title_tr":"Super Satürn","title_en":"Super Saturn","entry":"super_saturn.webm","baked_ease_out":true}"#,
        )
        .unwrap();
        let pack_dir = td.path().join("pack");
        fs::create_dir_all(&pack_dir).unwrap();
        let fwd = pack_dir.join("forward.webm");
        let rev = pack_dir.join("reverse.webm");
        let first = pack_dir.join("first.jpg");
        let last = pack_dir.join("last.jpg");
        for p in [&fwd, &rev, &first, &last] {
            fs::write(p, b"ok").unwrap();
        }
        let pack = crate::solar_wallpaper::SolarWallpaperPack {
            source_video: vid_src.to_string_lossy().into_owned(),
            forward_video: fwd.to_string_lossy().into_owned(),
            reverse_video: rev.to_string_lossy().into_owned(),
            first_frame: first.to_string_lossy().into_owned(),
            last_frame: last.to_string_lossy().into_owned(),
        };
        fs::write(
            pack_dir.join("manifest.json"),
            serde_json::to_vec(&pack).unwrap(),
        )
        .unwrap();

        cfg.solar_wallpaper.mode = solar_common::SolarWallpaperMode::Transition;
        cfg.solar_wallpaper.video_path = vid_src.to_string_lossy().into_owned();
        cfg.solar_wallpaper.cache_dir = pack_dir.to_string_lossy().into_owned();
        let video_swp = resolve_shell_switch_super_wallpaper(&cfg, td.path())
            .expect("cached video transition pack should resolve");
        assert_eq!(video_swp["kind"], "video");
        assert_eq!(video_swp["forward_video"], fwd.to_string_lossy().as_ref());
        assert_eq!(video_swp["reverse_video"], rev.to_string_lossy().as_ref());
        assert_eq!(video_swp["first_frame"], first.to_string_lossy().as_ref());
        assert_eq!(video_swp["last_frame"], last.to_string_lossy().as_ref());
        assert_eq!(video_swp["baked_ease_out"], true);

        let video_state = build_transition_state_json(
            "zoom_out",
            100,
            "Boyut değiştiriliyor...",
            "Caelestia",
            "/tmp/wp.jpg",
            &caps,
            false,
            1,
            Some(&video_swp),
        );
        assert_eq!(video_state["super_wallpaper"]["kind"], "video");

        // 3. Shader mode emits kind="shader" honoring accent_override
        let shader_src = td.path().join("liquid_glass.frag.qsb");
        let poster_src = td.path().join("liquid_glass.poster.jpg");
        fs::write(&shader_src, b"QSB").unwrap();
        fs::write(&poster_src, b"JPG").unwrap();
        cfg.solar_wallpaper.mode = solar_common::SolarWallpaperMode::Loop;
        cfg.solar_wallpaper.video_path = shader_src.to_string_lossy().into_owned();
        cfg.solar_wallpaper.cache_dir.clear();
        cfg.solar_wallpaper.accent_override = "#ff6a24".to_string();

        let shader_swp = resolve_shell_switch_super_wallpaper(&cfg, td.path())
            .expect("shader super wallpaper should resolve");
        assert_eq!(shader_swp["kind"], "shader");
        assert_eq!(shader_swp["shader_path"], shader_src.to_string_lossy().as_ref());
        assert_eq!(shader_swp["accent_hex"], "#ff6a24");
        assert!(shader_swp["dark_mode"].is_boolean());
    }

    #[test]
    fn mirror_seek_clamps_mid_rewind_and_zero_duration_safely() {
        assert_eq!(compute_mirror_seek_ms(1000, 2500), 1500);
        assert_eq!(compute_mirror_seek_ms(2600, 2500), 0);
        assert_eq!(compute_mirror_seek_ms(0, 2500), 2500);
        assert_eq!(compute_mirror_seek_ms(500, 0), 0);
    }
}

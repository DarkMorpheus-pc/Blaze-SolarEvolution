// ==============================================================================
// BlazeOS Annual New Year Tradition Orchestrator
// Modular chapter registry (2027–2030+), smart midnight & Jan 1 first-login
// watcher, deferred fullscreen protection, primary/all-monitor dispatch, and
// frame-time performance telemetry.
// ==============================================================================

use anyhow::{Context, Result};
use chrono::{Datelike, Local, Timelike};
use serde::{Deserialize, Serialize};
use solar_common::config::{PerformanceProfile, SolarConfig};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tracing::{info, warn};

const STATE_RUNTIME_FILE: &str = "new-year-state.json";
const PERF_RUNTIME_FILE: &str = "new-year-perf.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewYearChapter {
    pub year: i32,
    pub title: &'static str,
    pub subtitle_tr: &'static str,
    pub scene_rel_path: &'static str,
    pub implemented: bool,
}

/// Annual BlazeOS New Year Tradition anthology.
pub const NEW_YEAR_CHAPTERS: &[NewYearChapter] = &[
    NewYearChapter {
        year: 2027,
        title: "A New Universe Begins.",
        subtitle_tr: "Blaze ile yeni bir yıla girdin, anı yaşa!",
        scene_rel_path: "scenes/Year2027.qml",
        implemented: true,
    },
    NewYearChapter {
        year: 2028,
        title: "Beyond The Horizon.",
        subtitle_tr: "Ufkun ötesinde yeni bir yolculuk.",
        scene_rel_path: "scenes/Year2028.qml",
        implemented: false,
    },
    NewYearChapter {
        year: 2029,
        title: "Another Dimension.",
        subtitle_tr: "Başka bir boyutun eşiğinde.",
        scene_rel_path: "scenes/Year2029.qml",
        implemented: false,
    },
    NewYearChapter {
        year: 2030,
        title: "S-Stella ?!?!",
        subtitle_tr: "Yıldızların arasından tanıdık bir ses.",
        scene_rel_path: "scenes/Year2030.qml",
        implemented: false,
    },
];

pub fn lookup_chapter(year: i32) -> Option<NewYearChapter> {
    NEW_YEAR_CHAPTERS.iter().copied().find(|c| c.year == year)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MonitorScope {
    Primary,
    All,
}

impl MonitorScope {
    pub fn as_str(&self) -> &'static str {
        match self {
            MonitorScope::Primary => "primary",
            MonitorScope::All => "all",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct NewYearSeenState {
    #[serde(default)]
    pub seen_years: Vec<i32>,
    #[serde(default)]
    pub dismissed_years: Vec<i32>,
    #[serde(default)]
    pub last_shown_at: Option<String>,
}

impl NewYearSeenState {
    pub fn is_handled(&self, year: i32) -> bool {
        self.seen_years.contains(&year) || self.dismissed_years.contains(&year)
    }

    pub fn mark_seen(&mut self, year: i32, timestamp_iso: String) {
        if !self.seen_years.contains(&year) {
            self.seen_years.push(year);
            self.seen_years.sort_unstable();
        }
        self.dismissed_years.retain(|&y| y != year);
        self.last_shown_at = Some(timestamp_iso);
    }

    pub fn mark_dismissed(&mut self, year: i32) {
        if !self.dismissed_years.contains(&year) && !self.seen_years.contains(&year) {
            self.dismissed_years.push(year);
            self.dismissed_years.sort_unstable();
        }
    }

    pub fn clear_year(&mut self, year: i32) {
        self.seen_years.retain(|&y| y != year);
        self.dismissed_years.retain(|&y| y != year);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    NotNewYearsDay,
    NoChapterForYear,
    SceneNotAvailable,
    AlreadyHandled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerDecision {
    LaunchNow { year: i32 },
    DeferAndNotify { year: i32 },
    WaitDeferred { year: i32 },
    OfferAfterFullscreen { year: i32 },
    Skip(SkipReason),
}

/// Pure, deterministic eligibility & deferred-fullscreen state machine.
pub fn evaluate_trigger(
    year: i32,
    month: u32,
    day: u32,
    seen_state: &NewYearSeenState,
    is_fullscreen: bool,
    scene_available: bool,
    was_deferred: bool,
) -> TriggerDecision {
    if month != 1 || day != 1 {
        return TriggerDecision::Skip(SkipReason::NotNewYearsDay);
    }
    let Some(chapter) = lookup_chapter(year) else {
        return TriggerDecision::Skip(SkipReason::NoChapterForYear);
    };
    if !chapter.implemented || !scene_available {
        return TriggerDecision::Skip(SkipReason::SceneNotAvailable);
    }
    if seen_state.is_handled(year) {
        return TriggerDecision::Skip(SkipReason::AlreadyHandled);
    }
    if is_fullscreen {
        if was_deferred {
            TriggerDecision::WaitDeferred { year }
        } else {
            TriggerDecision::DeferAndNotify { year }
        }
    } else if was_deferred {
        TriggerDecision::OfferAfterFullscreen { year }
    } else {
        TriggerDecision::LaunchNow { year }
    }
}

/// Resolves the persistent state file path dynamically without any hardcoded user paths.
pub fn state_file_path() -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_STATE_HOME") {
        let p = PathBuf::from(xdg);
        if !p.as_os_str().is_empty() {
            return p.join("solarui").join("new-year-seen.json");
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let p = PathBuf::from(home);
        if !p.as_os_str().is_empty() {
            return p
                .join(".local")
                .join("state")
                .join("solarui")
                .join("new-year-seen.json");
        }
    }
    solar_common::get_solar_runtime_dir().join("new-year-seen.json")
}

pub fn load_seen_state_from(path: &Path) -> NewYearSeenState {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub fn save_seen_state_to(path: &Path, state: &NewYearSeenState) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(state)?;
    let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    fs::write(&tmp, format!("{}\n", json))?;
    fs::rename(&tmp, path)?;
    Ok(())
}

/// Resolves the Quickshell QML directory for the New Year overlay.
pub fn resolve_new_year_qml_dir() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(env_dir) = std::env::var("SOLARUI_NEW_YEAR_DIR") {
        if !env_dir.trim().is_empty() {
            candidates.push(PathBuf::from(env_dir));
        }
    }
    candidates.push(PathBuf::from("/usr/share/solarui/new-year"));
    candidates.push(PathBuf::from("/etc/solarui/new-year"));
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("../../../blazeos_custom_apps/usr/share/solarui/new-year"));
            candidates.push(dir.join("../../blazeos_custom_apps/usr/share/solarui/new-year"));
            candidates.push(dir.join("../../../../blazeos_custom_apps/usr/share/solarui/new-year"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("blazeos_custom_apps/usr/share/solarui/new-year"));
        candidates.push(cwd.join("../blazeos_custom_apps/usr/share/solarui/new-year"));
    }
    candidates
        .into_iter()
        .find(|d| d.join("shell.qml").is_file())
}

pub fn scene_file_available(qml_dir: &Path, year: i32) -> bool {
    let Some(chapter) = lookup_chapter(year) else {
        return false;
    };
    chapter.implemented && qml_dir.join(chapter.scene_rel_path).is_file()
}

/// Queries Niri IPC (`windows` and `focused-window`) to determine whether ANY
/// fullscreen application or game is active on any monitor.
pub fn is_niri_fullscreen_active() -> bool {
    if let Ok(o) = Command::new("niri")
        .args(["msg", "-j", "windows"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    {
        if o.status.success() {
            if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&o.stdout) {
                if parse_niri_windows_fullscreen_json(&val) {
                    return true;
                }
            }
        }
    }
    if let Ok(o) = Command::new("niri")
        .args(["msg", "-j", "focused-window"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    {
        if o.status.success() {
            if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&o.stdout) {
                if parse_niri_fullscreen_json(&val) {
                    return true;
                }
            }
        }
    }
    false
}

pub fn parse_niri_windows_fullscreen_json(val: &serde_json::Value) -> bool {
    if let Some(arr) = val.as_array() {
        return arr.iter().any(parse_niri_fullscreen_json);
    }
    parse_niri_fullscreen_json(val)
}

pub fn parse_niri_fullscreen_json(val: &serde_json::Value) -> bool {
    if val.is_null() {
        return false;
    }
    if val
        .get("is_fullscreen")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        return true;
    }
    if let Some(layout) = val.get("layout") {
        if layout
            .get("is_fullscreen")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            return true;
        }
    }
    false
}

/// Queries Niri IPC for the currently focused output name so `MonitorScope::Primary`
/// targets the user's primary/active display without disturbing secondary monitors.
pub fn resolve_primary_output_name() -> Option<String> {
    let out = Command::new("niri")
        .args(["msg", "-j", "focused-output"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let val: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    val.get("name")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn is_unaccelerated_vm_or_software_gpu_inputs(
    gallium_driver: Option<&str>,
    dmi_vendor: Option<&str>,
    drm_drivers: &[&str],
    virtio_virgl_param: Option<&str>,
) -> bool {
    if let Some(g) = gallium_driver {
        let gl = g.trim().to_ascii_lowercase();
        if gl.contains("llvmpipe") || gl.contains("softpipe") || gl.contains("swrast") || gl.contains("lavapipe") {
            return true;
        }
    }
    let is_vm_vendor = dmi_vendor
        .map(|v| {
            let vl = v.to_ascii_lowercase();
            vl.contains("qemu")
                || vl.contains("bochs")
                || vl.contains("kvm")
                || vl.contains("innotek")
                || vl.contains("virtualbox")
                || vl.contains("vmware")
        })
        .unwrap_or(false);

    if !drm_drivers.is_empty() {
        let mut has_hw_3d = false;
        let mut has_sw_only_drm = false;
        for drv in drm_drivers {
            let dl = drv.trim().to_ascii_lowercase();
            if matches!(
                dl.as_str(),
                "amdgpu" | "i915" | "xe" | "nouveau" | "nvidia" | "nvidia-drm" | "panfrost" | "panthor" | "msm" | "v3d" | "asahi"
            ) {
                has_hw_3d = true;
            } else if matches!(
                dl.as_str(),
                "bochs-drm" | "qxl" | "simpledrm" | "simple-framebuffer" | "vkms" | "cirrus" | "efifb" | "vesafb"
            ) {
                has_sw_only_drm = true;
            } else if dl.contains("virtio") {
                let virgl_on = virtio_virgl_param
                    .map(|p| matches!(p.trim(), "1" | "Y" | "y" | "true"))
                    .unwrap_or(false);
                if virgl_on && !is_vm_vendor {
                    has_hw_3d = true;
                } else if !virgl_on {
                    has_sw_only_drm = true;
                }
            }
        }
        if !has_hw_3d && (has_sw_only_drm || is_vm_vendor) {
            return true;
        }
    } else if is_vm_vendor {
        return true;
    }
    false
}

pub fn detect_software_or_vm_unaccelerated_gpu() -> bool {
    let gallium = std::env::var("GALLIUM_DRIVER").ok();
    let dmi_vendor = std::fs::read_to_string("/sys/class/dmi/id/sys_vendor")
        .ok()
        .or_else(|| std::fs::read_to_string("/sys/class/dmi/id/product_name").ok());
    let virgl = std::fs::read_to_string("/sys/module/virtio_gpu/parameters/virgl").ok();

    let mut drivers_owned: Vec<String> = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/sys/class/drm") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("card") || name.contains('-') {
                continue;
            }
            let drv_link = entry.path().join("device/driver");
            if let Ok(target) = std::fs::read_link(&drv_link) {
                if let Some(base) = target.file_name() {
                    drivers_owned.push(base.to_string_lossy().to_string());
                }
            }
        }
    }
    let drv_refs: Vec<&str> = drivers_owned.iter().map(|s| s.as_str()).collect();
    is_unaccelerated_vm_or_software_gpu_inputs(
        gallium.as_deref(),
        dmi_vendor.as_deref(),
        &drv_refs,
        virgl.as_deref(),
    )
}

pub fn should_use_reduced_motion(cfg: &SolarConfig, explicit_flag: bool) -> bool {
    if explicit_flag {
        return true;
    }
    if cfg.performance.profile == PerformanceProfile::Legacy {
        return true;
    }
    if std::env::var("SOLAR_NEW_YEAR_REDUCED_MOTION")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
    {
        return true;
    }
    if std::env::var("LIBGL_ALWAYS_SOFTWARE")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
    {
        return true;
    }
    if std::env::var("QSG_RHI_BACKEND")
        .map(|v| v.eq_ignore_ascii_case("software"))
        .unwrap_or(false)
    {
        return true;
    }
    if detect_software_or_vm_unaccelerated_gpu() {
        return true;
    }
    false
}

#[derive(Debug, Clone)]
pub struct LaunchOptions {
    pub year: i32,
    pub preview: bool,
    pub monitor_scope: MonitorScope,
    pub reduced_motion: bool,
    pub perf_log: bool,
    pub mute: bool,
}

/// Synthesizes a heavy, spacious, stereo 48kHz 16-bit PCM cinematic soundtrack (~26.2s)
/// choreographed to Chapter 2027's exact rocket launches, bursts, and poetic beats:
/// - Deep cosmic D-add9 sub-bass & warm breathing analog pad
/// - Subtle upward air-whoosh + muffled sub-boom + crystalline starlight chimes at each burst
/// - Warm major-9th harmonic lift at t=16.0s for the closing revelation & 2027 reveal
pub fn synthesize_new_year_2027_wav() -> Vec<u8> {
    let sample_rate: u32 = 48_000;
    let duration_sec: f32 = 26.2;
    let total_samples = (sample_rate as f32 * duration_sec) as usize;
    let mut pcm: Vec<i16> = Vec::with_capacity(total_samples * 2);

    // Exact burst timestamps matching Year2027.qml rocket schedule (launch + ~1.35s ascent)
    let bursts: [(f32, f32, f32); 5] = [
        (2.15, -0.32, 0.95), // Beat 1 opening burst (left-center)
        (6.95, 0.36, 0.82),  // Quiet second burst (right-upper)
        (12.95, -0.40, 0.88), // Mid-story burst (left)
        (17.85, 0.30, 1.00), // Finale burst A (right)
        (18.65, -0.26, 1.05), // Finale burst B (left-center)
    ];

    // Deterministic lightweight noise state for soft rocket whoosh & boom air
    let mut noise_state: u32 = 0x5EED_2027;
    let mut lp_whoosh_l: f32 = 0.0;
    let mut lp_whoosh_r: f32 = 0.0;

    let two_pi = std::f32::consts::TAU;

    for i in 0..total_samples {
        let t = i as f32 / sample_rate as f32;

        // Master cinematic envelope: 1.6s velvet fade-in, 2.8s exponential tail
        let env_in = (t / 1.6).clamp(0.0, 1.0);
        let env_in = env_in * env_in * (3.0 - 2.0 * env_in);
        let env_out = if t > 23.4 {
            let u = ((26.2 - t) / 2.8).clamp(0.0, 1.0);
            u * u
        } else {
            1.0
        };
        let master_env = env_in * env_out;

        // Slow stereo breathing LFO
        let breathe_l = 0.82 + 0.18 * (two_pi * 0.11 * t).sin();
        let breathe_r = 0.82 + 0.18 * (two_pi * 0.11 * t + 1.1).sin();

        // 1. Deep Cosmic Sub-Bass & Warm Pad (D1=36.71, D2=73.42, A2=110.0, E3=164.81)
        let sub = (two_pi * 36.708 * t).sin() * 0.24
            + (two_pi * 73.416 * t).sin() * 0.17
            + (two_pi * 110.0 * t).sin() * 0.11;

        // Warm detuned stereo pad (fifth + ninth)
        let pad_l = (two_pi * 146.832 * t).sin() * 0.075
            + (two_pi * 164.814 * t + 0.3).sin() * 0.055
            + (two_pi * 220.0 * t + 0.7).sin() * 0.045;
        let pad_r = (two_pi * 147.18 * t + 0.5).sin() * 0.075
            + (two_pi * 165.15 * t + 0.9).sin() * 0.055
            + (two_pi * 219.65 * t + 1.2).sin() * 0.045;

        // 2. Emotional Major-9th Lift (F#3=185.0, A3=220.0, C#4=277.18, F#4=369.99)
        // Swells gently from t=15.4s into the closing message & 2027 reveal
        let lift_env = if t >= 15.2 {
            let rise = ((t - 15.2) / 3.0).clamp(0.0, 1.0);
            let smooth = rise * rise * (3.0 - 2.0 * rise);
            smooth * 0.14
        } else {
            0.0
        };
        let lift_l = lift_env
            * ((two_pi * 184.997 * t).sin() * 0.55
                + (two_pi * 277.183 * t + 0.4).sin() * 0.30
                + (two_pi * 369.994 * t).sin() * 0.18);
        let lift_r = lift_env
            * ((two_pi * 185.35 * t + 0.7).sin() * 0.55
                + (two_pi * 276.85 * t + 1.1).sin() * 0.30
                + (two_pi * 370.45 * t + 0.5).sin() * 0.18);

        // White noise sample (xorshift32) for gentle filtered rocket whoosh & boom air
        noise_state ^= noise_state << 13;
        noise_state ^= noise_state >> 17;
        noise_state ^= noise_state << 5;
        let white = ((noise_state as i32) as f32) / (i32::MAX as f32);

        let mut fx_l: f32 = 0.0;
        let mut fx_r: f32 = 0.0;

        for &(burst_t, pan, gain) in &bursts {
            let pan_l = ((1.0 - pan) * 0.5).sqrt();
            let pan_r = ((1.0 + pan) * 0.5).sqrt();

            // Soft rising rocket air-whoosh (1.25s before burst)
            let launch_t = burst_t - 1.25;
            if t >= launch_t && t < burst_t {
                let u = (t - launch_t) / 1.25;
                let w_env = u * u * (1.0 - u * 0.45) * 0.045 * gain;
                let tone = (two_pi * (220.0 + 340.0 * u * u) * (t - launch_t)).sin() * 0.012 * u;
                lp_whoosh_l = lp_whoosh_l * 0.90 + (white * w_env + tone) * 0.10;
                lp_whoosh_r = lp_whoosh_r * 0.89 + (white * w_env + tone) * 0.11;
                fx_l += lp_whoosh_l * pan_l;
                fx_r += lp_whoosh_r * pan_r;
            }

            // Distant heavy cinematic boom + crystalline starlight chime on burst
            let dt = t - burst_t;
            if dt >= 0.0 && dt < 3.6 {
                // Deep pitch-dropping sub-thump (56Hz -> 27Hz)
                let boom_env = (-dt * 4.2).exp() * 0.34 * gain;
                let boom_freq = 27.0 + 29.0 * (-dt * 6.5).exp();
                let boom = (two_pi * boom_freq * dt).sin() * boom_env;

                // Soft low-passed burst air
                let air_env = (-dt * 7.5).exp() * 0.06 * gain;
                let air = white * air_env;

                // Crystalline bell / starlight dot shimmer (D5, A5, F#5, E6)
                let chime_env = (-dt * 1.45).exp() * (1.0 - (-dt * 45.0).exp()) * 0.075 * gain;
                let chime = chime_env
                    * ((two_pi * 587.33 * dt).sin() * 0.45
                        + (two_pi * 880.0 * dt).sin() * 0.30
                        + (two_pi * 1174.66 * dt).sin() * 0.16
                        + (two_pi * 1479.98 * dt).sin() * 0.09);

                fx_l += (boom + air * 0.5 + chime) * pan_l;
                fx_r += (boom + air * 0.5 + chime * 0.95) * pan_r;
            }
        }

        // Soft-clipping warmth (tanh) so the mix stays rich, heavy, and zero-clipping
        let raw_l = ((sub + pad_l) * breathe_l + lift_l + fx_l) * master_env;
        let raw_r = ((sub + pad_r) * breathe_r + lift_r + fx_r) * master_env;
        let out_l = (raw_l * 0.85).tanh() * 0.88;
        let out_r = (raw_r * 0.85).tanh() * 0.88;

        pcm.push((out_l * 32767.0) as i16);
        pcm.push((out_r * 32767.0) as i16);
    }

    let data_bytes = (pcm.len() * 2) as u32;
    let riff_size = 36 + data_bytes;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&riff_size.to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    wav.extend_from_slice(&2u16.to_le_bytes()); // stereo
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * 4).to_le_bytes()); // byte rate (stereo 16-bit)
    wav.extend_from_slice(&4u16.to_le_bytes()); // block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for s in pcm {
        wav.extend_from_slice(&s.to_le_bytes());
    }
    wav
}

/// RAII audio playback guard: plays the bundled chapter soundtrack (`assets/new-year-<year>.ogg`)
/// via PipeWire/PulseAudio (falling back to the synthesized 2027 WAV if the asset is missing)
/// and cleanly terminates playback + removes any temp file on exit or early dismiss.
struct NewYearAudioGuard {
    child: Option<std::process::Child>,
    temp_wav_path: Option<PathBuf>,
}

impl NewYearAudioGuard {
    fn start(qml_dir: &Path, rt_dir: &Path, year: i32, cfg: &SolarConfig, mute: bool) -> Option<Self> {
        if mute {
            return None;
        }
        if cfg.acoustic.volume <= 0.01 {
            return None;
        }

        let bundled_ogg = qml_dir.join("assets").join(format!("new-year-{}.ogg", year));
        let (audio_path, temp_wav_path) = if bundled_ogg.is_file() {
            (bundled_ogg, None)
        } else if year == 2027 {
            let wav_path = rt_dir.join(format!("new-year-{}-{}.wav", year, std::process::id()));
            let wav = synthesize_new_year_2027_wav();
            if fs::write(&wav_path, wav).is_err() {
                return None;
            }
            (wav_path.clone(), Some(wav_path))
        } else {
            return None;
        };

        let vol = cfg.acoustic.volume.clamp(0.15, 0.95);
        let child = if Path::new("/usr/bin/pw-play").is_file() {
            let pw_vol = format!("{:.2}", vol);
            Command::new("/usr/bin/pw-play")
                .args(["--volume", &pw_vol])
                .arg(&audio_path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .ok()
        } else if Path::new("/usr/bin/paplay").is_file() {
            let pa_vol = ((vol * 65536.0).round() as u32).to_string();
            Command::new("/usr/bin/paplay")
                .args(["--volume", &pa_vol])
                .arg(&audio_path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .ok()
        } else {
            if let Some(ref tmp) = temp_wav_path {
                let _ = fs::remove_file(tmp);
            }
            return None;
        };

        if child.is_none() {
            if let Some(ref tmp) = temp_wav_path {
                let _ = fs::remove_file(tmp);
            }
            return None;
        }

        Some(Self {
            child,
            temp_wav_path,
        })
    }
}

impl Drop for NewYearAudioGuard {
    fn drop(&mut self) {
        if let Some(ref mut ch) = self.child {
            let _ = ch.kill();
            let _ = ch.wait();
        }
        if let Some(ref tmp) = self.temp_wav_path {
            let _ = fs::remove_file(tmp);
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RuntimeOverlayPayload {
    year: i32,
    chapter_title: String,
    scene_rel_path: String,
    monitor_scope: String,
    primary_output: String,
    reduced_motion: bool,
    preview: bool,
    perf_log_path: String,
    sync_start_epoch_ms: u64,
    owner_pid: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PerfReport {
    pub frame_count: u64,
    pub avg_frame_ms: f64,
    pub p95_frame_ms: f64,
    pub max_frame_ms: f64,
    pub effective_fps: f64,
    pub dropped_frames: u64,
    pub reduced_motion: bool,
    pub monitor_scope: String,
}

/// Launches the Quickshell New Year celebration overlay and waits for clean completion.
pub fn launch_celebration(opts: &LaunchOptions) -> Result<()> {
    let chapter = lookup_chapter(opts.year)
        .with_context(|| format!("No New Year chapter registered for year {}", opts.year))?;
    let qml_dir = resolve_new_year_qml_dir().context(
        "New Year QML directory not found (checked SOLARUI_NEW_YEAR_DIR, /usr/share/solarui/new-year, repo)",
    )?;
    if !scene_file_available(&qml_dir, opts.year) {
        anyhow::bail!(
            "Scene {} for year {} is not implemented or missing under {}",
            chapter.scene_rel_path,
            opts.year,
            qml_dir.display()
        );
    }

    let has_wayland = std::env::var("WAYLAND_DISPLAY")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false);
    if !has_wayland {
        anyhow::bail!("WAYLAND_DISPLAY is not set; cannot launch Wayland overlay");
    }

    let qs_bin = solar_common::resolve_quickshell_binary_checked()
        .context("quickshell binary not found in PATH or standard locations")?;

    let rt_dir = solar_common::get_solar_runtime_dir();
    fs::create_dir_all(&rt_dir)?;
    let state_path = rt_dir.join(STATE_RUNTIME_FILE);
    let perf_path = rt_dir.join(PERF_RUNTIME_FILE);
    let _ = fs::remove_file(&perf_path);

    let cfg = SolarConfig::load();
    let reduced_motion = should_use_reduced_motion(&cfg, opts.reduced_motion);
    let primary_output = resolve_primary_output_name().unwrap_or_default();

    let sync_start_epoch_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);

    let payload = RuntimeOverlayPayload {
        year: chapter.year,
        chapter_title: chapter.title.to_string(),
        scene_rel_path: chapter.scene_rel_path.to_string(),
        monitor_scope: opts.monitor_scope.as_str().to_string(),
        primary_output,
        reduced_motion,
        preview: opts.preview,
        perf_log_path: if opts.perf_log {
            perf_path.to_string_lossy().into_owned()
        } else {
            String::new()
        },
        sync_start_epoch_ms,
        owner_pid: std::process::id(),
    };

    let tmp_state = state_path.with_extension(format!("json.{}.tmp", std::process::id()));
    fs::write(&tmp_state, serde_json::to_string_pretty(&payload)?)?;
    fs::rename(&tmp_state, &state_path)?;

    info!(
        "Launching BlazeOS New Year {} ({}) [scope={}, reduced_motion={}, preview={}]",
        chapter.year,
        chapter.title,
        opts.monitor_scope.as_str(),
        reduced_motion,
        opts.preview
    );

    let _audio_guard = NewYearAudioGuard::start(&qml_dir, &rt_dir, chapter.year, &cfg, opts.mute);

    let status = Command::new(&qs_bin)
        .arg("--path")
        .arg(&qml_dir)
        .env("SOLAR_RUNTIME_DIR", &rt_dir)
        .env("QT_QPA_PLATFORM", "wayland")
        .stdin(Stdio::null())
        .status()
        .with_context(|| format!("Failed to spawn {}", qs_bin.display()))?;

    drop(_audio_guard);
    let _ = fs::remove_file(&state_path);

    if status.success() && !opts.preview {
        let seen_path = state_file_path();
        let mut seen = load_seen_state_from(&seen_path);
        seen.mark_seen(chapter.year, Local::now().to_rfc3339());
        if let Err(e) = save_seen_state_to(&seen_path, &seen) {
            warn!("Failed to persist New Year seen state: {}", e);
        }
    }

    if opts.perf_log {
        if let Ok(raw) = fs::read_to_string(&perf_path) {
            if let Ok(rep) = serde_json::from_str::<PerfReport>(&raw) {
                println!(
                    "[new-year perf] year={} frames={} avg={:.2}ms p95={:.2}ms max={:.2}ms fps={:.1} dropped={} reduced_motion={} scope={}",
                    chapter.year,
                    rep.frame_count,
                    rep.avg_frame_ms,
                    rep.p95_frame_ms,
                    rep.max_frame_ms,
                    rep.effective_fps,
                    rep.dropped_frames,
                    rep.reduced_motion,
                    rep.monitor_scope
                );
            } else {
                println!("[new-year perf] raw={}", raw.trim());
            }
        } else {
            println!("[new-year perf] no telemetry file written (overlay exited early or before first frame)");
        }
        let _ = fs::remove_file(&perf_path);
    }

    if !status.success() {
        warn!("Quickshell New Year overlay exited with status: {}", status);
    }
    Ok(())
}

/// Sends a one-time actionable desktop notification when a fullscreen app/game is active
/// or when returning to the desktop after a deferred midnight trigger.
fn send_actionable_invitation(year: i32, after_fullscreen: bool) {
    let chapter = match lookup_chapter(year) {
        Some(c) => c,
        None => return,
    };
    let summary = format!("BlazeOS · {}", chapter.year);
    let body = if after_fullscreen {
        format!(
            "{} — Yeni yıla hoş geldin. Kutlamayı şimdi izlemek ister misin?",
            chapter.title
        )
    } else {
        format!(
            "{} — Tam ekran oturumunu bölmedik. Hazır olduğunda kutlamayı izleyebilirsin.",
            chapter.title
        )
    };

    std::thread::spawn(move || {
        let out = Command::new("notify-send")
            .args([
                "-a",
                "BlazeOS",
                "-u",
                "normal",
                "--action=watch=Kutlamayı İzle",
                "--action=dismiss=Daha Sonra",
                &summary,
                &body,
            ])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output();

        if let Ok(o) = out {
            let action = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if action == "watch" {
                let cfg = SolarConfig::load();
                let opts = LaunchOptions {
                    year,
                    preview: false,
                    monitor_scope: MonitorScope::Primary,
                    reduced_motion: should_use_reduced_motion(&cfg, false),
                    perf_log: false,
                    mute: false,
                };
                if let Err(e) = launch_celebration(&opts) {
                    warn!("Failed to launch New Year celebration from notification: {}", e);
                }
            } else if action == "dismiss" {
                let path = state_file_path();
                let mut st = load_seen_state_from(&path);
                st.mark_dismissed(year);
                let _ = save_seen_state_to(&path, &st);
            }
        }
    });
}

/// Runs a single check against the current local date, fullscreen state, and seen state.
pub fn run_check_once(monitor_scope: MonitorScope, was_deferred: bool) -> TriggerDecision {
    let now = Local::now();
    let year = now.year();
    let month = now.month();
    let day = now.day();
    let seen = load_seen_state_from(&state_file_path());
    let scene_avail = resolve_new_year_qml_dir()
        .map(|d| scene_file_available(&d, year))
        .unwrap_or(false);
    let fullscreen = is_niri_fullscreen_active();

    let decision = evaluate_trigger(
        year,
        month,
        day,
        &seen,
        fullscreen,
        scene_avail,
        was_deferred,
    );

    match decision {
        TriggerDecision::LaunchNow { year } => {
            let cfg = SolarConfig::load();
            let opts = LaunchOptions {
                year,
                preview: false,
                monitor_scope,
                reduced_motion: should_use_reduced_motion(&cfg, false),
                perf_log: false,
                mute: false,
            };
            if let Err(e) = launch_celebration(&opts) {
                warn!("New Year launch failed: {}", e);
            }
        }
        TriggerDecision::DeferAndNotify { year } => {
            send_actionable_invitation(year, false);
        }
        TriggerDecision::OfferAfterFullscreen { year } => {
            send_actionable_invitation(year, true);
        }
        TriggerDecision::WaitDeferred { .. } | TriggerDecision::Skip(_) => {}
    }

    decision
}

/// Computes the optimal low-CPU sleep duration before the next New Year clock check.
pub fn compute_next_sleep_duration(
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
    deferred_active: bool,
) -> Duration {
    if deferred_active {
        return Duration::from_secs(5);
    }
    if month == 12 && day == 31 {
        let secs_elapsed = (hour * 3600) + (minute * 60) + second;
        let secs_until_midnight = 86_400u32.saturating_sub(secs_elapsed);
        if secs_until_midnight <= 65 {
            return Duration::from_secs(1);
        }
        if secs_until_midnight <= 600 {
            return Duration::from_secs(15);
        }
        return Duration::from_secs(300);
    }
    if month == 1 && day == 1 {
        return Duration::from_secs(60);
    }
    Duration::from_secs(3600)
}

pub fn default_monitor_scope(all_monitors_flag: bool) -> MonitorScope {
    if all_monitors_flag {
        return MonitorScope::All;
    }
    if std::env::var("SOLAR_NEW_YEAR_ALL_MONITORS")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
    {
        return MonitorScope::All;
    }
    MonitorScope::Primary
}

/// Spawns the lightweight background New Year watcher from `solar-shell autostart`.
/// Handles both:
/// - Exact midnight transition (Dec 31 23:59 -> Jan 1 00:00)
/// - Jan 1 first-login catch-up if the PC was off at midnight
/// - Deferred fullscreen re-evaluation (with 3s settle grace period) once a game/video exits
pub fn spawn_new_year_watcher() {
    std::thread::spawn(|| {
        // Let the desktop shell & compositor settle cleanly after login.
        std::thread::sleep(Duration::from_secs(4));

        let mut was_deferred = false;
        let mut offered_after_fullscreen_year: Option<i32> = None;

        loop {
            let now = Local::now();
            let current_year = now.year();
            let scope = default_monitor_scope(false);

            let decision = if offered_after_fullscreen_year == Some(current_year) {
                TriggerDecision::Skip(SkipReason::AlreadyHandled)
            } else if was_deferred && !is_niri_fullscreen_active() {
                // 3-second settle grace period after fullscreen exit before re-evaluating
                std::thread::sleep(Duration::from_secs(3));
                run_check_once(scope, true)
            } else {
                run_check_once(scope, was_deferred)
            };

            match decision {
                TriggerDecision::DeferAndNotify { .. } | TriggerDecision::WaitDeferred { .. } => {
                    was_deferred = true;
                }
                TriggerDecision::OfferAfterFullscreen { year } => {
                    offered_after_fullscreen_year = Some(year);
                    was_deferred = false;
                }
                TriggerDecision::LaunchNow { .. } => {
                    was_deferred = false;
                }
                TriggerDecision::Skip(_) => {
                    if was_deferred {
                        was_deferred = false;
                    }
                }
            }

            let now_after = Local::now();
            let sleep_dur = compute_next_sleep_duration(
                now_after.month(),
                now_after.day(),
                now_after.hour(),
                now_after.minute(),
                now_after.second(),
                was_deferred,
            );
            std::thread::sleep(sleep_dur);
        }
    });
}

/// CLI entrypoint for `solar-shell new-year [flags]`.
pub fn handle_cli(args: &[String]) -> Result<()> {
    let explicit_preview = args.iter().any(|a| a == "--preview");
    let mark_seen = args.iter().any(|a| a == "--mark-seen");
    let check = args.iter().any(|a| a == "--check");
    let list = args.iter().any(|a| a == "--list");
    let all_monitors = args.iter().any(|a| a == "--all-monitors");
    let reduced_motion = args.iter().any(|a| a == "--reduced-motion");
    let perf_log = args.iter().any(|a| a == "--perf-log");
    let mute = args.iter().any(|a| a == "--mute");
    // Manual CLI invocation defaults to preview mode unless --mark-seen is explicitly passed.
    let preview = explicit_preview || !mark_seen;

    let mut year_arg: Option<i32> = None;
    let mut reset_year: Option<i32> = None;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--year" {
            if let Some(v) = args.get(i + 1) {
                year_arg = Some(v.parse::<i32>().context("Invalid --year value")?);
                i += 1;
            }
        } else if args[i] == "--reset-year" {
            if let Some(v) = args.get(i + 1) {
                reset_year = Some(v.parse::<i32>().context("Invalid --reset-year value")?);
                i += 1;
            }
        }
        i += 1;
    }

    if let Some(y) = reset_year {
        let path = state_file_path();
        let mut st = load_seen_state_from(&path);
        st.clear_year(y);
        save_seen_state_to(&path, &st)?;
        println!("Cleared New Year seen/dismissed state for {}.", y);
        return Ok(());
    }

    if list {
        let seen = load_seen_state_from(&state_file_path());
        let qml_dir = resolve_new_year_qml_dir();
        println!("BlazeOS Annual New Year Tradition:");
        for ch in NEW_YEAR_CHAPTERS {
            let scene_ok = qml_dir
                .as_ref()
                .map(|d| scene_file_available(d, ch.year))
                .unwrap_or(false);
            let status = if seen.seen_years.contains(&ch.year) {
                "seen"
            } else if seen.dismissed_years.contains(&ch.year) {
                "dismissed"
            } else {
                "unseen"
            };
            println!(
                "  {} | {:<24} | scene={} | status={}",
                ch.year,
                ch.title,
                if scene_ok { "ready" } else { "planned" },
                status
            );
        }
        return Ok(());
    }

    let monitor_scope = default_monitor_scope(all_monitors);

    if check {
        let decision = run_check_once(monitor_scope, false);
        println!("New Year check decision: {:?}", decision);
        return Ok(());
    }

    let current_year = Local::now().year();
    let target_year = year_arg.unwrap_or_else(|| {
        if lookup_chapter(current_year)
            .map(|c| c.implemented)
            .unwrap_or(false)
        {
            current_year
        } else {
            2027
        }
    });

    let opts = LaunchOptions {
        year: target_year,
        preview,
        monitor_scope,
        reduced_motion,
        perf_log,
        mute,
    };
    launch_celebration(&opts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chapter_registry_contains_2027_through_2030() {
        assert_eq!(lookup_chapter(2027).unwrap().title, "A New Universe Begins.");
        assert!(lookup_chapter(2027).unwrap().implemented);
        assert_eq!(lookup_chapter(2028).unwrap().title, "Beyond The Horizon.");
        assert_eq!(lookup_chapter(2029).unwrap().title, "Another Dimension.");
        assert_eq!(lookup_chapter(2030).unwrap().title, "S-Stella ?!?!");
        assert!(lookup_chapter(2026).is_none());
    }

    #[test]
    fn trigger_skips_non_jan_first() {
        let st = NewYearSeenState::default();
        assert_eq!(
            evaluate_trigger(2026, 12, 31, &st, false, true, false),
            TriggerDecision::Skip(SkipReason::NotNewYearsDay)
        );
        assert_eq!(
            evaluate_trigger(2027, 1, 2, &st, false, true, false),
            TriggerDecision::Skip(SkipReason::NotNewYearsDay)
        );
    }

    #[test]
    fn trigger_launches_on_jan_1_when_idle_and_unseen() {
        let st = NewYearSeenState::default();
        assert_eq!(
            evaluate_trigger(2027, 1, 1, &st, false, true, false),
            TriggerDecision::LaunchNow { year: 2027 }
        );
    }

    #[test]
    fn trigger_deferred_fullscreen_state_machine() {
        let st = NewYearSeenState::default();
        // Midnight arrives while in a fullscreen game -> defer and send one-time notification
        assert_eq!(
            evaluate_trigger(2027, 1, 1, &st, true, true, false),
            TriggerDecision::DeferAndNotify { year: 2027 }
        );
        // Still in fullscreen -> wait silently without spamming notifications
        assert_eq!(
            evaluate_trigger(2027, 1, 1, &st, true, true, true),
            TriggerDecision::WaitDeferred { year: 2027 }
        );
        // User exits fullscreen -> re-evaluate and offer invitation
        assert_eq!(
            evaluate_trigger(2027, 1, 1, &st, false, true, true),
            TriggerDecision::OfferAfterFullscreen { year: 2027 }
        );
    }

    #[test]
    fn trigger_skips_already_seen_or_dismissed() {
        let mut st = NewYearSeenState::default();
        st.mark_seen(2027, "2027-01-01T00:00:01+03:00".to_string());
        assert_eq!(
            evaluate_trigger(2027, 1, 1, &st, false, true, false),
            TriggerDecision::Skip(SkipReason::AlreadyHandled)
        );

        let mut st2 = NewYearSeenState::default();
        st2.mark_dismissed(2027);
        assert_eq!(
            evaluate_trigger(2027, 1, 1, &st2, false, true, false),
            TriggerDecision::Skip(SkipReason::AlreadyHandled)
        );
    }

    #[test]
    fn trigger_skips_unimplemented_future_chapter() {
        let st = NewYearSeenState::default();
        assert_eq!(
            evaluate_trigger(2028, 1, 1, &st, false, true, false),
            TriggerDecision::Skip(SkipReason::SceneNotAvailable)
        );
    }

    #[test]
    fn seen_state_round_trip_persistence() {
        let tmp = std::env::temp_dir().join(format!(
            "blaze-new-year-test-{}.json",
            std::process::id()
        ));
        let _ = fs::remove_file(&tmp);

        let mut st = NewYearSeenState::default();
        st.mark_seen(2027, "2027-01-01T00:00:00+03:00".to_string());
        save_seen_state_to(&tmp, &st).unwrap();

        let loaded = load_seen_state_from(&tmp);
        assert_eq!(loaded, st);
        assert!(loaded.is_handled(2027));
        assert!(!loaded.is_handled(2028));

        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn niri_fullscreen_json_parsing() {
        let fs_true = serde_json::json!({"id": 42, "is_fullscreen": true});
        let fs_false = serde_json::json!({"id": 42, "is_fullscreen": false});
        let fs_null = serde_json::Value::Null;
        assert!(parse_niri_fullscreen_json(&fs_true));
        assert!(!parse_niri_fullscreen_json(&fs_false));
        assert!(!parse_niri_fullscreen_json(&fs_null));

        let multi_win = serde_json::json!([
            {"id": 1, "is_fullscreen": false},
            {"id": 2, "is_fullscreen": true}
        ]);
        let multi_none = serde_json::json!([
            {"id": 1, "is_fullscreen": false},
            {"id": 2, "is_fullscreen": false}
        ]);
        assert!(parse_niri_windows_fullscreen_json(&multi_win));
        assert!(!parse_niri_windows_fullscreen_json(&multi_none));
    }

    #[test]
    fn watcher_sleep_precision_tightens_before_midnight() {
        assert_eq!(
            compute_next_sleep_duration(12, 31, 23, 59, 10, false),
            Duration::from_secs(1)
        );
        assert_eq!(
            compute_next_sleep_duration(12, 31, 23, 55, 0, false),
            Duration::from_secs(15)
        );
        assert_eq!(
            compute_next_sleep_duration(12, 31, 14, 0, 0, false),
            Duration::from_secs(300)
        );
        assert_eq!(
            compute_next_sleep_duration(1, 1, 0, 5, 0, true),
            Duration::from_secs(5)
        );
        assert_eq!(
            compute_next_sleep_duration(6, 15, 12, 0, 0, false),
            Duration::from_secs(3600)
        );
    }

    #[test]
    fn synthesized_2027_soundtrack_is_valid_stereo_wav() {
        let wav = synthesize_new_year_2027_wav();
        assert!(wav.len() > 44);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        let channels = u16::from_le_bytes([wav[22], wav[23]]);
        let sample_rate = u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]);
        assert_eq!(channels, 2);
        assert_eq!(sample_rate, 48_000);
        // Verify non-silent audio around burst 1 (t ~ 2.2s)
        let sample_offset = 44 + (48_000 * 2 * 2) * 2;
        let peak = wav[sample_offset..sample_offset + 4000]
            .chunks_exact(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs())
            .max()
            .unwrap_or(0);
        assert!(peak > 500, "expected audible cinematic signal, got peak={}", peak);
    }

    #[test]
    fn software_and_vm_gpu_detection_selects_reduced_motion() {
        // QEMU virtio-pci without virgl -> unaccelerated llvmpipe
        assert!(is_unaccelerated_vm_or_software_gpu_inputs(
            None,
            Some("QEMU"),
            &["virtio-pci"],
            Some("0\n"),
        ));
        // Explicit llvmpipe Gallium driver
        assert!(is_unaccelerated_vm_or_software_gpu_inputs(
            Some("llvmpipe"),
            Some("ASUS"),
            &["amdgpu"],
            None,
        ));
        // Real hardware GPU (AMD / Intel / NVIDIA) even with virtualized CPU flags -> full 60 FPS GPU path
        assert!(!is_unaccelerated_vm_or_software_gpu_inputs(
            None,
            Some("ASUS"),
            &["amdgpu"],
            None,
        ));
        assert!(!is_unaccelerated_vm_or_software_gpu_inputs(
            None,
            Some("Dell Inc."),
            &["xe"],
            None,
        ));
    }
}

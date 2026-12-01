// ==============================================================================
// SolarUI Delight & Atmosphere Engine
// Acoustic Feedback, Easter Eggs (Konami Code, CRT Mode) & Seasonal Dynamics
// ==============================================================================

use anyhow::Result;
use chrono::{Datelike, Local};
use solar_common::config::SolarConfig;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const STARTUP_CHIME_PATH: &str = "/usr/share/sounds/blazeos/startup-chime.ogg";

/// Decides whether the session startup chime should play.
pub fn should_play_startup_chime(enabled: bool, force: bool, stamp_path: &Path) -> bool {
    if force {
        return true;
    }
    if !enabled {
        return false;
    }
    !stamp_path.exists()
}

fn startup_chime_stamp_path() -> PathBuf {
    solar_common::get_solar_runtime_dir().join("startup-chime.played")
}

fn wait_for_audio_server(max_wait: Duration) {
    let deadline = Instant::now() + max_wait;
    while Instant::now() < deadline {
        let pw_ready = Command::new("pw-cli")
            .args(["info", "0"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if pw_ready {
            // Brief settle cushion so the default PipeWire sink finishes binding
            std::thread::sleep(Duration::from_millis(220));
            return;
        }
        let pa_ready = Command::new("pactl")
            .arg("info")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if pa_ready {
            std::thread::sleep(Duration::from_millis(180));
            return;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Plays the gentle BlazeOS startup chime via PipeWire (with PulseAudio fallback).
/// Plays at most once per graphical session unless `force` is true (e.g. Settings Preview).
pub fn play_startup_chime(force: bool) -> Result<bool> {
    let cfg = SolarConfig::load();
    let stamp = startup_chime_stamp_path();
    if !should_play_startup_chime(cfg.acoustic.startup_chime_enabled, force, &stamp) {
        return Ok(false);
    }

    let chime_path = Path::new(STARTUP_CHIME_PATH);
    if !chime_path.exists() {
        return Ok(false);
    }

    if !force {
        if let Some(parent) = stamp.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&stamp, "1\n");
        wait_for_audio_server(Duration::from_millis(3500));
    }

    let vol = cfg.acoustic.volume.clamp(0.15, 0.85);
    let pw_vol = format!("{:.2}", vol);
    if Command::new("pw-play")
        .args(["--volume", &pw_vol, STARTUP_CHIME_PATH])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
    {
        return Ok(true);
    }

    let pa_vol = ((vol * 65536.0).round() as u32).to_string();
    let played = Command::new("paplay")
        .args(["--volume", &pa_vol, STARTUP_CHIME_PATH])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);

    Ok(played)
}

pub fn trigger_easter_egg(egg_type: &str) -> Result<()> {
    match egg_type {
        "konami" | "crt" => {
            println!("[KONAMI] [KONAMI CODE DETECTED] Blaze SolarEvolution Retro Mode Activated!");

            // 1. Play retro acoustic chime
            let _ = play_acoustic_feedback("easter-egg");

            // 2. Send desktop notification
            let _ = Command::new("notify-send")
                .args([
                    "-a", "SolarUI Delight",
                    "-i", "input-gaming",
                    "-u", "critical",
                    "[KONAMI] Konami Kodu Devrede!",
                    "Tebrikler! Blaze SolarEvolution 80'ler Retro CRT & Matrix Modunu Keşfettiniz.\n(Yukari Yukari Asagi Asagi Sol Sag Sol Sag B A)",
                ])
                .status();

            // 3. If in terminal or GUI, display retro ASCII banner
            println!(r#"
  ____  _        _     ____________ ___  ____  
 | __ )| |      / \   |__  / ____/ / _ \/ ___| 
 |  _ \| |     / _ \    / /|  _|  | | | \___ \ 
 | |_) | |___ / ___ \  / /_| |___ | |_| |___) |
 |____/|_____/_/   \_\/____|_____(_)___/|____/ 
                                               
 >>> RETRO SCANLINE & SOLAR GRAVITY UNLOCKED <<<
"#);
        }
        "gravity" => {
            let _ = Command::new("notify-send")
                .args([
                    "-a", "SolarUI Physics",
                    "-i", "preferences-desktop-display",
                    "[GRAVITY] Solar Gravity Modu",
                    "Pencere yay fiziği ve elastik lastikleme (rubber-banding) maksimum ivmeye ayarlandı!",
                ])
                .status();
            println!("Solar Gravity & Dynamic Elasticity active.");
        }
        other => {
            println!("Bilinmeyen sürpriz yumurta: '{}'. Geçerli olanlar: konami, crt, gravity", other);
        }
    }
    Ok(())
}

pub fn play_acoustic_feedback(event: &str) -> Result<()> {
    // Check if system sound effects are enabled or use lightweight system sounds
    let sound_candidates = match event {
        "click" => vec!["/usr/share/sounds/freedesktop/stereo/button-pressed.oga", "/usr/share/sounds/gnome/default/alerts/glass.ogg"],
        "slide" => vec!["/usr/share/sounds/freedesktop/stereo/dialog-information.oga"],
        "screenshot" => vec!["/usr/share/sounds/freedesktop/stereo/camera-shutter.oga"],
        "alert" | "easter-egg" => vec!["/usr/share/sounds/freedesktop/stereo/bell.oga", "/usr/share/sounds/gnome/default/alerts/bark.ogg"],
        _ => vec!["/usr/share/sounds/freedesktop/stereo/button-pressed.oga"],
    };

    for snd in sound_candidates {
        if std::path::Path::new(snd).exists()
            && (Command::new("pw-play").arg(snd).spawn().is_ok()
                || Command::new("paplay").arg(snd).spawn().is_ok())
        {
            return Ok(());
        }
    }

    Ok(())
}

pub fn get_seasonal_atmosphere() -> (&'static str, &'static str) {
    let now = Local::now();
    let month = now.month();
    let day = now.day();

    // Check specific astronomical events
    if month == 3 && (20..=22).contains(&day) {
        ("Bahar Ekinoksu (Spring Equinox)", "#00e676") // Emerald warmth
    } else if month == 6 && (20..=22).contains(&day) {
        ("Yaz Gündönümü (Summer Solstice)", "#ffab00") // Solar Gold
    } else if month == 9 && (22..=24).contains(&day) {
        ("Sonbahar Ekinoksu (Autumn Equinox)", "#ff6d00") // Amber Sunset
    } else if month == 12 && (21..=23).contains(&day) {
        ("Kış Gündönümü (Winter Solstice)", "#00b0ff") // Arctic Blue
    } else {
        match month {
            12 | 1 | 2 => ("Solar Kış Atmosferi", "#29b6f6"),
            3..=5 => ("Solar Bahar Tazeliği", "#66bb6a"),
            6..=8 => ("Solar Yaz Sıcaklığı", "#ffa726"),
            _ => ("Solar Sonbahar Zarafeti", "#ab47bc"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_chime_respects_enabled_stamp_and_force() {
        let dir = std::env::temp_dir().join(format!("blaze_chime_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let stamp = dir.join("startup-chime.played");
        let _ = std::fs::remove_file(&stamp);

        assert!(should_play_startup_chime(true, false, &stamp));
        assert!(!should_play_startup_chime(false, false, &stamp));
        assert!(should_play_startup_chime(false, true, &stamp));

        std::fs::write(&stamp, "1\n").unwrap();
        assert!(!should_play_startup_chime(true, false, &stamp));
        assert!(should_play_startup_chime(true, true, &stamp));

        let _ = std::fs::remove_dir_all(&dir);
    }
}

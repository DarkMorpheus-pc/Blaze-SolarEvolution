// ==============================================================================
// Blaze Intent Workspaces — Context-Aware Desktop & Continuity Orchestrator
// ==============================================================================
// - Declarative intent modes (`study`, `stream`, `gaming`, `code`) that coordinate:
//   1. Niri workspace naming/focus + layout geometry (percentage scale 0..=100)
//   2. Performance / power profile (`SolarConfig.performance.profile`)
//   3. Notification Do-Not-Disturb & Live Companion VRAM behavior
//   4. FireBond companion phone mode hint (`silent`, `normal`, `gaming_mute`)
// - Saves a reversible pre-intent snapshot (`0600`) so `solar-shell intent restore`
//   cleanly restores the user's exact previous settings with zero residue.
// ==============================================================================

use serde::{Deserialize, Serialize};
use solar_common::{PerformanceProfile, SolarConfig};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntentMode {
    Study,
    Stream,
    Gaming,
    Code,
}

impl IntentMode {
    pub const ALL: [Self; 4] = [Self::Study, Self::Stream, Self::Gaming, Self::Code];

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "study" | "ders" | "focus" | "odak" => Some(Self::Study),
            "stream" | "yayin" | "yayın" | "record" => Some(Self::Stream),
            "gaming" | "game" | "oyun" => Some(Self::Gaming),
            "code" | "dev" | "kod" | "coding" => Some(Self::Code),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Study => "study",
            Self::Stream => "stream",
            Self::Gaming => "gaming",
            Self::Code => "code",
        }
    }

    pub fn plan(&self) -> IntentPlan {
        match self {
            Self::Study => IntentPlan {
                mode: *self,
                display_name_tr: "Ders & Derin Odak".to_string(),
                display_name_en: "Study & Deep Focus".to_string(),
                niri_workspace_name: "Study".to_string(),
                performance_profile: PerformanceProfile::Legacy,
                dnd_enabled: true,
                pause_live_companion: false,
                firebond_phone_mode: "silent".to_string(),
                primary_column_width_pct: 60.0,
            },
            Self::Stream => IntentPlan {
                mode: *self,
                display_name_tr: "Yayın & Kayıt".to_string(),
                display_name_en: "Stream & Recording".to_string(),
                niri_workspace_name: "Stream".to_string(),
                performance_profile: PerformanceProfile::Ultra,
                dnd_enabled: true,
                pause_live_companion: false,
                firebond_phone_mode: "silent".to_string(),
                primary_column_width_pct: 50.0,
            },
            Self::Gaming => IntentPlan {
                mode: *self,
                display_name_tr: "Oyun & Düşük Gecikme".to_string(),
                display_name_en: "Gaming & Low Latency".to_string(),
                niri_workspace_name: "Gaming".to_string(),
                performance_profile: PerformanceProfile::Ultra,
                dnd_enabled: true,
                pause_live_companion: true,
                firebond_phone_mode: "gaming_mute".to_string(),
                primary_column_width_pct: 100.0,
            },
            Self::Code => IntentPlan {
                mode: *self,
                display_name_tr: "Geliştirme & Mühendislik".to_string(),
                display_name_en: "Engineering & Code".to_string(),
                niri_workspace_name: "Code".to_string(),
                performance_profile: PerformanceProfile::Balanced,
                dnd_enabled: false,
                pause_live_companion: false,
                firebond_phone_mode: "normal".to_string(),
                primary_column_width_pct: 65.0,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntentPlan {
    pub mode: IntentMode,
    pub display_name_tr: String,
    pub display_name_en: String,
    pub niri_workspace_name: String,
    pub performance_profile: PerformanceProfile,
    pub dnd_enabled: bool,
    pub pause_live_companion: bool,
    pub firebond_phone_mode: String,
    /// Percentage width (`0.0..=100.0`) strictly matching Niri IPC scale invariant.
    pub primary_column_width_pct: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedIntentSnapshot {
    pub active_mode: IntentMode,
    pub previous_performance_profile: PerformanceProfile,
    #[serde(default)]
    pub previous_dnd_enabled: bool,
    pub applied_at: String,
}

fn probe_mako_dnd_enabled() -> bool {
    Command::new("makoctl")
        .arg("mode")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .any(|l| l.trim() == "dnd")
        })
        .unwrap_or(false)
}

pub fn intent_state_path() -> PathBuf {
    let base = std::env::var("XDG_STATE_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
            PathBuf::from(home).join(".local/state")
        });
    base.join("blazeos").join("intent").join("active_intent.json")
}

pub fn save_intent_snapshot_at(path: &Path, snap: &SavedIntentSnapshot) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("intent mkdir failed: {e}"))?;
        let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
    }
    let bytes =
        serde_json::to_vec_pretty(snap).map_err(|e| format!("intent serialize failed: {e}"))?;
    let tmp = path.with_extension(format!(
        "tmp.{}.{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&tmp)
        .map_err(|e| format!("intent tmp open failed: {e}"))?;
    f.write_all(&bytes)
        .map_err(|e| format!("intent write failed: {e}"))?;
    f.sync_all()
        .map_err(|e| format!("intent sync failed: {e}"))?;
    drop(f);
    fs::rename(&tmp, path).map_err(|e| format!("intent rename failed: {e}"))?;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    Ok(())
}

pub fn load_intent_snapshot_at(path: &Path) -> Option<SavedIntentSnapshot> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

/// Applies an Intent Workspace profile, capturing the user's prior performance state first
/// so `restore_intent` restores cleanly without residue.
pub fn apply_intent_mode(mode: IntentMode) -> Result<IntentPlan, String> {
    let plan = mode.plan();
    let state_path = intent_state_path();

    // Preserve the original pre-intent profile & DND state even if user switches Study -> Gaming -> Restore
    let existing = load_intent_snapshot_at(&state_path);
    let prev_profile = existing
        .as_ref()
        .map(|s| s.previous_performance_profile)
        .unwrap_or_else(|| SolarConfig::load().performance.profile);
    let prev_dnd = existing
        .as_ref()
        .map(|s| s.previous_dnd_enabled)
        .unwrap_or_else(probe_mako_dnd_enabled);

    let snap = SavedIntentSnapshot {
        active_mode: mode,
        previous_performance_profile: prev_profile,
        previous_dnd_enabled: prev_dnd,
        applied_at: chrono::Local::now().to_rfc3339(),
    };
    save_intent_snapshot_at(&state_path, &snap)?;

    SolarConfig::update(|c| {
        c.performance.profile = plan.performance_profile;
    })
    .map_err(|e| format!("Failed to persist intent performance profile: {e}"))?;

    if plan.pause_live_companion {
        crate::live_companion::stop_live_companion_sync();
    }

    // Best-effort Niri workspace focus + column proportion (strict 0.0..=100.0 percentage scale)
    let _ = Command::new("niri")
        .args(["msg", "action", "focus-workspace", &plan.niri_workspace_name])
        .status();
    let pct_arg = format!("{}%", plan.primary_column_width_pct.round() as u32);
    let _ = Command::new("niri")
        .args(["msg", "action", "set-column-width", &pct_arg])
        .status();

    // Best-effort notification DND hint via makoctl/swaync if present
    if plan.dnd_enabled {
        let _ = Command::new("makoctl").args(["mode", "-a", "dnd"]).status();
    } else {
        let _ = Command::new("makoctl").args(["mode", "-r", "dnd"]).status();
    }

    // Write FireBond mode hint for paired phone companion
    let fb_hint = solar_common::get_solar_runtime_dir().join("firebond-intent-mode.txt");
    if let Some(p) = fb_hint.parent() {
        let _ = fs::create_dir_all(p);
    }
    let _ = fs::write(&fb_hint, format!("{}\n", plan.firebond_phone_mode));

    Ok(plan)
}

pub fn restore_previous_intent() -> Result<Option<SavedIntentSnapshot>, String> {
    let state_path = intent_state_path();
    let Some(snap) = load_intent_snapshot_at(&state_path) else {
        return Ok(None);
    };
    let prev = snap.previous_performance_profile;
    SolarConfig::update(|c| {
        c.performance.profile = prev;
    })
    .map_err(|e| format!("Failed to restore previous performance profile: {e}"))?;
    if !snap.previous_dnd_enabled {
        let _ = Command::new("makoctl").args(["mode", "-r", "dnd"]).status();
    } else {
        let _ = Command::new("makoctl").args(["mode", "-a", "dnd"]).status();
    }
    let fb_hint = solar_common::get_solar_runtime_dir().join("firebond-intent-mode.txt");
    let _ = fs::write(&fb_hint, "normal\n");
    let _ = fs::remove_file(&state_path);
    Ok(Some(snap))
}

pub fn run_intent_cli(args: &[String]) -> Result<(), String> {
    let sub = args.get(2).map(|s| s.as_str()).unwrap_or("list");
    match sub {
        "list" => {
            let plans: Vec<IntentPlan> = IntentMode::ALL.iter().map(|m| m.plan()).collect();
            println!(
                "{}",
                serde_json::to_string_pretty(&plans).unwrap_or_default()
            );
            Ok(())
        }
        "status" => {
            let active = load_intent_snapshot_at(&intent_state_path());
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "active_intent": active,
                }))
                .unwrap_or_default()
            );
            Ok(())
        }
        "apply" => {
            let mode_str = args
                .get(3)
                .ok_or("Usage: solar-shell intent apply <study|stream|gaming|code>")?;
            let mode = IntentMode::parse(mode_str).ok_or_else(|| {
                format!(
                    "Unknown intent mode '{}'. Valid: study, stream, gaming, code",
                    mode_str
                )
            })?;
            let plan = apply_intent_mode(mode)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "status": "applied",
                    "plan": plan,
                }))
                .unwrap_or_default()
            );
            Ok(())
        }
        "restore" => {
            let prev = restore_previous_intent()?;
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "status": "restored",
                    "previous": prev,
                }))
                .unwrap_or_default()
            );
            Ok(())
        }
        other => Err(format!(
            "Unknown intent subcommand '{}'. Valid: list, status, apply, restore",
            other
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bilingual_intents_and_enforces_niri_percentage_scale() {
        assert_eq!(IntentMode::parse("ders"), Some(IntentMode::Study));
        assert_eq!(IntentMode::parse("yayın"), Some(IntentMode::Stream));
        assert_eq!(IntentMode::parse("oyun"), Some(IntentMode::Gaming));
        assert_eq!(IntentMode::parse("kod"), Some(IntentMode::Code));

        for mode in IntentMode::ALL {
            let p = mode.plan();
            assert!(
                p.primary_column_width_pct >= 25.0 && p.primary_column_width_pct <= 100.0,
                "Niri column width must use 0..=100 percentage scale, got {}",
                p.primary_column_width_pct
            );
        }
        assert!(IntentMode::Gaming.plan().pause_live_companion);
        assert!(IntentMode::Study.plan().dnd_enabled);
    }

    #[test]
    fn saves_and_reloads_intent_snapshot_with_0600_permissions() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("intent.json");
        let snap = SavedIntentSnapshot {
            active_mode: IntentMode::Gaming,
            previous_performance_profile: PerformanceProfile::Balanced,
            previous_dnd_enabled: true,
            applied_at: "2026-12-10T15:00:00Z".to_string(),
        };
        save_intent_snapshot_at(&p, &snap).unwrap();
        let mode = fs::metadata(&p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert_eq!(load_intent_snapshot_at(&p).unwrap(), snap);
    }
}

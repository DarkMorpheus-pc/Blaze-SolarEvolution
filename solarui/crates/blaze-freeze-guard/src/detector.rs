//! Pure, deterministic hard-freeze detection state machine for Blaze Freeze-Guard.
//!
//! Zero false-positive design:
//! - Startup grace window (`20 s`).
//! - Suspend/resume protection: symmetric wall-vs-monotonic delta (`> 3 s`) AND explicit
//!   `logind` `PrepareForSleep` suppress probes for `15 s`.
//! - Screen-lock suppression (`session_locked || logind_locked || locker_running`).
//! - Progressive rescue: Stage 1 surgical game kill (`game_kill_secs`, default 5 s) ->
//!   Stage 2 in-session compositor restart (`compositor_restart_secs`, default 9 s) ->
//!   Storm Guard cap (`max_restarts_per_10m` = 2 / 600 s).

use regex::Regex;
use solar_common::FreezeGuardConfig;

pub const STARTUP_GRACE_SECS: u64 = 20;
pub const RESUME_GRACE_SECS: u64 = 15;
pub const CLOCK_JUMP_THRESHOLD_SECS: i64 = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusedWindowSnapshot {
    pub pid: Option<u32>,
    pub app_id: Option<String>,
    pub title: Option<String>,
    pub is_game: bool,
}

#[derive(Debug, Clone)]
pub struct ProbeSample {
    /// Monotonic elapsed seconds since daemon start.
    pub mono_secs: u64,
    /// Current wall-clock Unix epoch seconds.
    pub wall_epoch_secs: i64,
    /// True while system is entering/in suspend (`logind` `PrepareForSleep(true)`).
    pub preparing_for_sleep: bool,
    /// True while screen is locked (Niri pointer state, `logind` LockedHint, or locker PID).
    pub session_locked: bool,
    /// True when a Niri socket exists on disk / a Niri process is running for this user.
    pub compositor_present: bool,
    /// True if Niri IPC responded cleanly within the 1.5 s timeout.
    pub ipc_ok: bool,
    /// Updated focused window when `ipc_ok == true`.
    pub focused_window: Option<FocusedWindowSnapshot>,
    /// True when an active Wine/Proton/Steam/Gamescope game process exists right now.
    pub has_active_game: bool,
    /// True if storm guard already reached `max_restarts_per_10m` inside the 10-minute window.
    pub storm_guard_tripped: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuardAction {
    None,
    Stage1KillHungGame {
        stall_secs: u64,
        reason: String,
    },
    Stage2RestartCompositor {
        stall_secs: u64,
        reason: String,
    },
    StormGuardSuppressed {
        stall_secs: u64,
        reason: String,
    },
}

#[derive(Debug, Clone)]
pub struct FreezeDetector {
    cfg: FreezeGuardConfig,
    grace_until_mono_secs: u64,
    last_mono_secs: Option<u64>,
    last_wall_epoch_secs: Option<i64>,
    was_sleeping: bool,
    stall_started_mono_secs: Option<u64>,
    stage1_fired_for_current_stall: bool,
    stage1_settle_until_mono_secs: u64,
    stage2_fired_for_current_stall: bool,
    last_focused: Option<FocusedWindowSnapshot>,
}

impl FreezeDetector {
    pub fn new(cfg: FreezeGuardConfig, start_mono_secs: u64) -> Self {
        Self {
            cfg,
            grace_until_mono_secs: start_mono_secs.saturating_add(STARTUP_GRACE_SECS),
            last_mono_secs: None,
            last_wall_epoch_secs: None,
            was_sleeping: false,
            stall_started_mono_secs: None,
            stage1_fired_for_current_stall: false,
            stage1_settle_until_mono_secs: 0,
            stage2_fired_for_current_stall: false,
            last_focused: None,
        }
    }

    /// Gives Niri a 3-second post-Stage-1 settle window after a hung game is terminated
    /// so compositor recovery is observed before Stage 2 fires.
    pub fn note_stage1_completed(&mut self, now_mono_secs: u64) {
        self.stage1_settle_until_mono_secs = now_mono_secs.saturating_add(3);
    }

    pub fn update_config(&mut self, cfg: FreezeGuardConfig) {
        self.cfg = cfg;
    }

    pub fn last_focused(&self) -> Option<&FocusedWindowSnapshot> {
        self.last_focused.as_ref()
    }

    pub fn current_stall_secs(&self, now_mono_secs: u64) -> u64 {
        self.stall_started_mono_secs
            .map(|s| now_mono_secs.saturating_sub(s))
            .unwrap_or(0)
    }

    pub fn reset_after_recovery(&mut self, now_mono_secs: u64) {
        self.stall_started_mono_secs = None;
        self.stage1_fired_for_current_stall = false;
        self.stage1_settle_until_mono_secs = 0;
        self.stage2_fired_for_current_stall = false;
        self.grace_until_mono_secs = now_mono_secs.saturating_add(RESUME_GRACE_SECS);
    }

    pub fn step(&mut self, sample: &ProbeSample) -> GuardAction {
        // 1. Symmetric wall vs monotonic jump detection (catches S3/s2idle sleep & NTP steps)
        if let (Some(prev_m), Some(prev_w)) = (self.last_mono_secs, self.last_wall_epoch_secs) {
            let dm = (sample.mono_secs.saturating_sub(prev_m)) as i64;
            let dw = sample.wall_epoch_secs.saturating_sub(prev_w);
            if (dw - dm).abs() > CLOCK_JUMP_THRESHOLD_SECS {
                self.stall_started_mono_secs = None;
                self.stage1_fired_for_current_stall = false;
                self.stage1_settle_until_mono_secs = 0;
                self.stage2_fired_for_current_stall = false;
                self.grace_until_mono_secs = self
                    .grace_until_mono_secs
                    .max(sample.mono_secs.saturating_add(RESUME_GRACE_SECS));
            }
        }
        self.last_mono_secs = Some(sample.mono_secs);
        self.last_wall_epoch_secs = Some(sample.wall_epoch_secs);

        // 2. Explicit logind PrepareForSleep suppression
        if sample.preparing_for_sleep {
            self.was_sleeping = true;
            self.stall_started_mono_secs = None;
            self.stage1_fired_for_current_stall = false;
            self.stage1_settle_until_mono_secs = 0;
            self.stage2_fired_for_current_stall = false;
            return GuardAction::None;
        }
        if self.was_sleeping {
            self.was_sleeping = false;
            self.grace_until_mono_secs = self
                .grace_until_mono_secs
                .max(sample.mono_secs.saturating_add(RESUME_GRACE_SECS));
            return GuardAction::None;
        }

        // 3. Disabled / grace / locked / no compositor -> zero false positives
        if !self.cfg.enabled
            || sample.mono_secs < self.grace_until_mono_secs
            || sample.session_locked
            || !sample.compositor_present
        {
            self.stall_started_mono_secs = None;
            self.stage1_fired_for_current_stall = false;
            self.stage1_settle_until_mono_secs = 0;
            self.stage2_fired_for_current_stall = false;
            return GuardAction::None;
        }

        // 4. Healthy IPC probe resets stall timer and refreshes cached focused window
        if sample.ipc_ok {
            if let Some(ref foc) = sample.focused_window {
                self.last_focused = Some(foc.clone());
            }
            self.stall_started_mono_secs = None;
            self.stage1_fired_for_current_stall = false;
            self.stage1_settle_until_mono_secs = 0;
            self.stage2_fired_for_current_stall = false;
            return GuardAction::None;
        }

        // 5. Compositor IPC stalled!
        let stall_start = *self
            .stall_started_mono_secs
            .get_or_insert(sample.mono_secs);
        // Count the first missed probe as 1s elapsed since probes fire every 1s with 1.5s timeout
        let stall_secs = sample.mono_secs.saturating_sub(stall_start).saturating_add(1);

        let game_threshold = self.cfg.effective_game_kill_secs();
        let restart_threshold = self.cfg.effective_compositor_restart_secs();

        // Stage 1: Surgical Game Termination (only if a game is active or was last focused)
        let game_suspected =
            sample.has_active_game || self.last_focused.as_ref().is_some_and(|f| f.is_game);
        if self.cfg.allow_game_kill
            && !self.stage1_fired_for_current_stall
            && game_suspected
            && stall_secs >= game_threshold
        {
            self.stage1_fired_for_current_stall = true;
            let app_label = self
                .last_focused
                .as_ref()
                .and_then(|f| f.title.as_deref().or(f.app_id.as_deref()))
                .unwrap_or("Wine/Proton oyunu");
            return GuardAction::Stage1KillHungGame {
                stall_secs,
                reason: format!(
                    "Niri IPC {stall_secs} sn boyunca yanıt vermedi (etkin oyun: {app_label})"
                ),
            };
        }

        // Stage 2: In-Session Compositor Revival (bounded by storm guard + post-Stage-1 settle window)
        if self.cfg.allow_compositor_restart
            && !self.stage2_fired_for_current_stall
            && sample.mono_secs >= self.stage1_settle_until_mono_secs
            && stall_secs >= restart_threshold
        {
            self.stage2_fired_for_current_stall = true;
            if sample.storm_guard_tripped {
                return GuardAction::StormGuardSuppressed {
                    stall_secs,
                    reason: format!(
                        "Son 10 dakikada {} kez yeniden başlatma sınırına ulaşıldı; sonsuz döngü önlendi",
                        self.cfg.effective_max_restarts()
                    ),
                };
            }
            return GuardAction::Stage2RestartCompositor {
                stall_secs,
                reason: format!(
                    "Niri dizgicisi {stall_secs} sn boyunca kilitli kaldı; oturum içi kurtarma başlatılıyor"
                ),
            };
        }

        GuardAction::None
    }
}

/// Classifies kernel DRM/GPU ring timeout or wedge lines (best-effort diagnostic corroboration).
pub fn extract_gpu_hang_lines(kernel_log_text: &str) -> Vec<String> {
    let re = Regex::new(
        r"(?i)(?:amdgpu:.*ring\s+\S+\s+timeout|amdgpu:.*GPU reset|GPU HANG|NVRM:\s*Xid|i915.*GPU HANG|xe\s+.*timed out|drm:.*flip_done timed out)",
    )
    .expect("valid gpu hang regex");
    kernel_log_text
        .lines()
        .filter(|l| re.is_match(l))
        .map(|l| l.trim().chars().take(220).collect())
        .take(12)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_sample(mono: u64, wall: i64, ipc_ok: bool) -> ProbeSample {
        ProbeSample {
            mono_secs: mono,
            wall_epoch_secs: wall,
            preparing_for_sleep: false,
            session_locked: false,
            compositor_present: true,
            ipc_ok,
            focused_window: None,
            has_active_game: false,
            storm_guard_tripped: false,
        }
    }

    #[test]
    fn healthy_and_transient_3s_hiccup_never_trigger() {
        let mut det = FreezeDetector::new(FreezeGuardConfig::default(), 0);
        for t in 0..30 {
            assert_eq!(det.step(&base_sample(t, 1_700_000_000 + t as i64, true)), GuardAction::None);
        }
        // 3s stall then recovery
        for t in 30..33 {
            assert_eq!(det.step(&base_sample(t, 1_700_000_000 + t as i64, false)), GuardAction::None);
        }
        assert_eq!(det.step(&base_sample(33, 1_700_000_033, true)), GuardAction::None);
        assert_eq!(det.current_stall_secs(33), 0);
    }

    #[test]
    fn suspend_resume_clock_jump_and_locked_screen_suppress_false_positives() {
        let mut det = FreezeDetector::new(FreezeGuardConfig::default(), 0);
        det.step(&base_sample(25, 1_700_000_025, true));
        // 60s wall-clock jump during S3 sleep while monotonic advanced 1s
        for t in 26..36 {
            let s = base_sample(t, 1_700_000_085 + (t - 25) as i64, false);
            assert_eq!(det.step(&s), GuardAction::None, "must suppress during resume grace t={t}");
        }
        // Locked screen never triggers even after grace expires
        for t in 50..65 {
            let mut s = base_sample(t, 1_700_000_085 + (t - 25) as i64, false);
            s.session_locked = true;
            assert_eq!(det.step(&s), GuardAction::None);
        }
    }

    #[test]
    fn stage1_kills_forza_game_at_5s_and_avoids_compositor_restart_on_recovery() {
        let mut det = FreezeDetector::new(FreezeGuardConfig::default(), 0);
        let mut ok_sample = base_sample(25, 1_700_000_025, true);
        ok_sample.focused_window = Some(FocusedWindowSnapshot {
            pid: Some(7777),
            app_id: Some("steam_app_1293830".to_string()),
            title: Some("Forza Horizon 4".to_string()),
            is_game: true,
        });
        ok_sample.has_active_game = true;
        assert_eq!(det.step(&ok_sample), GuardAction::None);

        let mut fired_stage1 = false;
        for t in 26..31 {
            let mut s = base_sample(t, 1_700_000_000 + t as i64, false);
            s.has_active_game = true;
            match det.step(&s) {
                GuardAction::Stage1KillHungGame { stall_secs, reason } => {
                    assert_eq!(stall_secs, 5);
                    assert!(reason.contains("Forza Horizon 4"));
                    fired_stage1 = true;
                }
                GuardAction::None => {}
                other => panic!("unexpected action at t={t}: {other:?}"),
            }
        }
        assert!(fired_stage1);

        // Compositor recovers at t=31 after game kill -> NO Stage 2 restart!
        assert_eq!(det.step(&base_sample(31, 1_700_000_031, true)), GuardAction::None);
    }

    #[test]
    fn stage2_restarts_compositor_at_9s_and_storm_guard_blocks_loop() {
        let mut det = FreezeDetector::new(FreezeGuardConfig::default(), 0);
        det.step(&base_sample(25, 1_700_000_025, true));

        let mut stage2_fired = false;
        for t in 26..35 {
            let s = base_sample(t, 1_700_000_000 + t as i64, false);
            if let GuardAction::Stage2RestartCompositor { stall_secs, .. } = det.step(&s) {
                assert_eq!(stall_secs, 9);
                stage2_fired = true;
            }
        }
        assert!(stage2_fired);

        // Storm guard suppresses 3rd freeze
        det.reset_after_recovery(35);
        let mut suppressed = false;
        for t in 51..61 {
            let mut s = base_sample(t, 1_700_000_000 + t as i64, false);
            s.storm_guard_tripped = true;
            if matches!(det.step(&s), GuardAction::StormGuardSuppressed { .. }) {
                suppressed = true;
            }
        }
        assert!(suppressed);
    }

    #[test]
    fn post_stage1_settle_window_delays_stage2_until_compositor_has_time_to_recover() {
        let mut det = FreezeDetector::new(FreezeGuardConfig::default(), 0);
        let mut ok_sample = base_sample(25, 1_700_000_025, true);
        ok_sample.has_active_game = true;
        det.step(&ok_sample);

        // Stall 5s -> Stage 1 triggers at t=30
        for t in 26..30 {
            let mut s = base_sample(t, 1_700_000_000 + t as i64, false);
            s.has_active_game = true;
            assert_eq!(det.step(&s), GuardAction::None);
        }
        let mut s30 = base_sample(30, 1_700_000_030, false);
        s30.has_active_game = true;
        assert!(matches!(det.step(&s30), GuardAction::Stage1KillHungGame { .. }));

        // Suppose Stage 1 took ~3s (completed at t=33) -> settle window holds off Stage 2 until t=36!
        det.note_stage1_completed(33);
        assert_eq!(det.step(&base_sample(34, 1_700_000_034, false)), GuardAction::None);
        assert_eq!(det.step(&base_sample(35, 1_700_000_035, false)), GuardAction::None);
        assert!(matches!(
            det.step(&base_sample(36, 1_700_000_036, false)),
            GuardAction::Stage2RestartCompositor { .. }
        ));

        // reset_after_recovery must clear any stale settle window cleanly
        det.note_stage1_completed(999);
        det.reset_after_recovery(40);
        assert_eq!(det.stage1_settle_until_mono_secs, 0);
    }

    #[test]
    fn extracts_gpu_hang_lines_across_amd_nvidia_intel() {
        let log = "kernel: normal boot line\n\
                   kernel: amdgpu 0000:03:00.0: amdgpu: ring gfx_0.0.0 timeout, signaled seq=123\n\
                   kernel: NVRM: Xid (PCI:0000:01:00): 79, GPU has fallen off the bus\n\
                   kernel: i915 0000:00:02.0: [drm] GPU HANG: ecode 12:1:85dffffb\n";
        let hits = extract_gpu_hang_lines(log);
        assert_eq!(hits.len(), 3);
    }
}

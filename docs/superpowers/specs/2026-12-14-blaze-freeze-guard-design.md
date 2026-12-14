# Blaze Freeze-Guard (Game & Compositor Hard-Freeze Recovery Watchdog) — Design Document

**Date:** 2026-12-14  
**Target Release:** Blaze SolarEvolution 5.10.1  
**Status:** Approved architecture

---

## 1. Intent & Why

When running demanding Windows games under Proton/Wine/DXVK/VKD3D (e.g., Forza Horizon 4), a Vulkan/GPU ring hang, Wine deadlock, or fullscreen compositor wedge can freeze the entire display and keyboard/mouse input so completely that `Super+Q` stops working and only a hard power-off recovers the machine.

Inspired by Android's ANR / SystemUI watchdog recovery model, **Blaze Freeze-Guard** monitors the graphical session from an **independent OS process outside Niri's event loop** and executes a progressive, false-positive-safe rescue within **5–10 seconds**:
1. **0–5 s (Detection):** Confirm a real freeze (Niri IPC ping stall and/or DRM/GPU ring timeout / wedge in kernel log) — NEVER trigger on normal gaming load screens, compilation CPU load, screen lock, or sleep/resume clock jumps.
2. **5–8 s (Stage 1 — Surgical Game Termination):** If a fullscreen Wine/Proton/Steam/Gamescope game is active while Niri is wedged or the game owns the hung GPU/input grab, cleanly terminate ONLY the offending game tree (`SIGTERM` -> 2 s -> `SIGKILL` + `wineserver -k`), keeping the user's desktop and all other apps alive, and notify the user (*"Forza Horizon 4 yanıt vermediği için kapatıldı — masaüstü kurtarıldı"*).
3. **8–10 s (Stage 2 — In-Session Compositor / Desktop Restart):** If Niri IPC remains dead even after Stage 1 (or no game was running and Niri itself deadlocked), capture a bounded freeze diagnostic report (kernel GPU errors, `/proc/pressure/*`, `/proc/meminfo`, active Wine/Proton/Steam PIDs, last focused window), terminate the deadlocked `niri` process (`SIGTERM` -> 2 s -> `SIGKILL`), and let **`solar-session`** automatically revive a fresh Niri compositor inside the same user session (bounded by a restart storm guard: max 2 freeze-restarts per 10 minutes!) and show a post-recovery toast (*"Masaüstü ortamı kilitlenme nedeniyle otomatik olarak yeniden başlatıldı"*).

---

## 2. Goals, Non-Goals, and Anti-Goals

### Goals
- **Independent Watchdog Process (`blaze-freeze-guard`):** Runs with `OOMScoreAdjust=-500`, `Nice=-5`, `MemoryMax=32M` as a lightweight systemd user service (`blaze-freeze-guard.service`, `PartOf=graphical-session.target`) so it stays schedulable even under heavy VRAM/RAM pressure or a deadlocked Niri main thread.
- **Zero False Positives (Strict Multi-Signal Confirmation):**
  - Tracks monotonic time (`Instant`) vs wall-clock (`SystemTime`) delta to ignore suspend/resume wakes cleanly (suppresses probes for 15 s after a clock jump > 3 s).
  - Ignores probes when `org.freedesktop.login1.Session` `LockedHint == true` or no `NIRI_SOCKET` exists yet (startup grace period 20 s).
  - Probes Niri IPC (`niri-ipc` `Request::Version` + `Request::FocusedWindow`) with a strict **1.5 s per-probe timeout** on a non-blocking socket/helper every **1.0 s**.
  - Tracks consecutive missed heartbeats (`consecutive_ipc_failures`) AND parses non-blocking kernel DRM/GPU reset/wedge signals (`amdgpu: ring .* timeout`, `GPU HANG`, `NVRM: Xid`, `i915 .* GPU HANG`, `xe .* timed out`, `drm:.*flip_done timed out`) when readable.
  - Maintains a live rolling snapshot of the last focused fullscreen app/game (`last_focused_pid`, `last_focused_app_id`, `last_focused_title`, `is_game_process`) updated while Niri IS healthy — because once Niri freezes, you can no longer ask Niri which window was focused!
- **Surgical Game-Process Identification & Termination (Stage 1, at 5 s freeze):**
  - Identifies Wine/Proton/Steam/Gamescope/Lutris game processes from the cached `last_focused_pid` (or `/proc` scan of Wine/Proton children `wine64-preloader`, `wine-preloader`, `reaper`, `proton`, `gamescope`, `*.exe` when no focused PID was cached).
  - Explicitly **excludes** desktop shells (`niri`, `quickshell`, `noctalia`, `solar-shell`, `solar-session`), `steam` client UI itself (kills game `reaper` / `.exe` / `wineserver`, not Steam's main UI unless it's the direct hung child), browsers, and editors.
  - Sends `SIGTERM` to the game process group -> waits up to 2 s while re-probing Niri IPC -> if still hung, sends `SIGKILL` + `wineserver -k` for the game's `WINEPREFIX`.
  - If Niri IPC recovers within 2 s after killing the game -> Stage 1 **SUCCEEDS**, desktop stays intact, writes a diagnostic JSON report, and fires a desktop notification via `notify-send`!
- **In-Session Compositor Recovery (Stage 2, at 8–10 s persistent freeze):**
  - If Niri IPC is STILL unreachable after Stage 1 (total stall >= `compositor_restart_threshold_secs`, default **9 s**, configurable 6–20 s):
  - Checks storm-guard ledger (`$XDG_STATE_HOME/blazeos/freeze-guard-state.json`): max **2 automatic compositor restarts within 600 s** (prevents infinite restart loops on broken hardware/drivers!).
  - Captures bounded diagnostic report to `$XDG_STATE_HOME/blazeos/freeze-reports/freeze-<UTC>.json` (keeping last 20 reports; also logs a structured summary to systemd journal for rootless visibility — no root required!).
  - Writes a clean marker file (`$XDG_STATE_HOME/blazeos/freeze-recovery-pending.json`) BEFORE terminating the deadlocked `niri` PID (`SIGTERM` -> 2 s -> `SIGKILL`).
  - **`solar-session`** (`run_supervised_compositor`) detects the `freeze-recovery-pending.json` marker when `niri` exits (even AFTER `crash_window`!), **re-spawns `niri --session` cleanly in-place** without dropping back to SDDM or triggering root rollback, and `solar-shell autostart` reads the marker to display the post-recovery notification banner + link to the saved diagnostic report!
- **Configurable in SolarUI Settings (`settings_gui.rs`) & CLI (`blaze-freeze-guard status|reports|test-dry-run|config`):**
  - Toggle: **"Sert Kilitlenme Kurtarıcısı (Blaze Freeze-Guard)"** (enabled by default; configurable timeout 6–15 s; toggle for Stage 1 surgical game kill & Stage 2 compositor auto-restart; button to view recent freeze diagnostic reports!).

### Non-Goals
- Solving unrecoverable hardware kernel panics (hard MCE/CPU lockups where Linux scheduler itself stops — those are handled by kernel NMI/hardware watchdogs, though we also ship safe sysctl/watchdog defaults where appropriate).
- Triggering Btrfs root rollbacks or touching `/boot` bootloader state (strictly adheres to BlazeOS Principle #7: Session/App Health NEVER increments root rollback counters!).

### Anti-Goals
- Killing user editors, terminals, browsers, or databases as "games".
- Restarting Niri in an unbounded loop if the GPU driver is permanently wedged (enforced by 2 restarts / 10 min storm guard).
- Triggering during Live ISO idle or QEMU/KVM software rendering slowness (gracefully scales or respects `is_live_iso_env()` / configurable threshold).

---

## 3. Architecture & Exact Files

1. **New Workspace Crate `solarui/crates/blaze-freeze-guard/`** (binary `/usr/bin/blaze-freeze-guard` + library `blaze_freeze_guard`):
   - `src/config.rs` — `FreezeGuardConfig` (`enabled`, `game_kill_secs: 5`, `compositor_restart_secs: 9`, `allow_game_kill: true`, `allow_compositor_restart: true`, `max_restarts_per_10m: 2`, `ignore_on_live_iso: true`) stored in `SolarConfig` (`[freeze_guard]`) or standalone `$XDG_CONFIG_HOME/solarui/freeze_guard.toml`.
   - `src/detector.rs` — Pure state machine `FreezeDetector` (unit-testable with injected clock/probe/lock traits!): handles startup grace, sleep/resume clock-jump suppression, session lock suppression, consecutive IPC timeout counting, DRM/GPU dmesg pattern classifier, and exact Stage 1 (`KillHungGame`) vs Stage 2 (`RestartCompositor`) vs `StormGuardSuppressed` transitions.
   - `src/proc_inspector.rs` — `/proc` game-process classifier (`is_wine_or_proton_game`, `find_game_descendants`, `extract_wineprefix_from_environ`, strict denylist of desktop/shell/system/editor processes).
   - `src/diagnostics.rs` — Bounded freeze report collector (GPU DRM errors, `/proc/meminfo`, `/proc/pressure/{cpu,memory,io}`, hung game info, Niri PID) writing atomic JSON to `$XDG_STATE_HOME/blazeos/freeze-reports/` (pruned to last 20 reports) + `freeze-recovery-pending.json` marker.
   - `src/main.rs` — Daemon loop (`blaze-freeze-guard daemon`) + CLI (`status`, `reports`, `clear-notice`, `dry-run` [--json]).
2. **In-Session Compositor Revival in `solarui/crates/solar-session/src/lib.rs`:**
   - Check `$XDG_STATE_HOME/blazeos/freeze-recovery-pending.json` on non-zero `niri` exit even AFTER `crash_window` (`promoted == true`), bounded by `max_restarts_per_10m`: if a valid recent (< 30 s old) freeze-guard restart marker exists, loop and re-spawn `niri --session` cleanly in-place!
3. **Post-Recovery Notification in `solarui/crates/solar-shell/src/main.rs` & UI in `settings_gui.rs`:**
   - On `solar-shell autostart`, check `freeze-recovery-pending.json`: if present, fire a clear `notify-send` toast (*"Masaüstü ortamı kilitlenme nedeniyle otomatik olarak yeniden başlatıldı"*) mentioning the killed game / GPU error summary, and clear the pending flag while keeping the diagnostic report viewable in SolarUI Settings.
   - Add a **Kilitlenme Kurtarıcısı (Blaze Freeze-Guard)** card inside SolarUI Settings (toggle, Stage 1/2 checkboxes, timeout selector 6/9/12/15 sn, recent freeze reports viewer — zero stubs).
4. **Systemd User Unit & Packaging:**
   - `blazeos_custom_apps/usr/lib/systemd/user/blaze-freeze-guard.service` (`PartOf=graphical-session.target`, `After=niri.service`, `OOMScoreAdjust=-500`, `Nice=-5`, `MemoryMax=32M`, `Restart=on-failure`, `RestartSec=3`) + `graphical-session.target.wants` symlink.
   - Package `/usr/bin/blaze-freeze-guard` and systemd unit in `solarui.spec`, `solarui-config.spec`, `ownership-manifest.yaml`, `packages.json`.

---

## 4. Verification Strategy
- Pure-Rust deterministic state-machine unit tests:
  - Normal healthy session (0 actions).
  - Temporary 3 s hiccup then recovery (resets counter, 0 actions).
  - Suspend/resume 60 s wall-clock jump (suppresses probes for grace period, 0 false positives).
  - Locked screen `LockedHint=true` (0 false positives).
  - 5 s Niri freeze with active Forza Horizon 4 Proton `.exe` -> emits `Stage1KillGame`, recovers at 6 s -> **NO compositor restart**!
  - 9 s persistent freeze even after killing game -> writes diagnostic report + `freeze-recovery-pending.json` -> emits `Stage2RestartCompositor`!
  - Storm guard: 3rd freeze within 10 minutes -> emits `StormGuardSuppressed` (no infinite loop!).
  - Process classifier: kills `ForzaHorizon4.exe` / `wine64-preloader` / `reaper` / `gamescope`, NEVER kills `niri`, `quickshell`, `firefox`, `code`, `steam` UI, `solar-shell`.
- `solar-session` unit test: mock compositor killed AFTER `crash_window` with a valid `freeze-recovery-pending.json` marker cleanly restarts once in-place without triggering root rollback!
- Fresh read-only `trust-reviewer` audit (`blocker=0`) + QEMU UEFI/BIOS live verification!

---

## 5. Settled Builder-Check Rulings (2026-12-14)
1. **Systemd & socket discovery:** SolarUI starts `solarui-session.service` (`BindsTo=graphical-session.target`) before `solar-session` spawns `niri --session` directly (not `niri.service`). Ship `blaze-freeze-guard.service` with `PartOf=graphical-session.target`, `After=graphical-session.target`, `Slice=session.slice`, `MemoryHigh=48M`, `MemoryMax=96M`, `OOMScoreAdjust=-500`, `Nice=-5`, and dynamically discover active `niri.*.sock` on every poll cycle.
2. **Stale socket & helper cleanup on Stage 2 revival:** Fix `solar_niri::find_niri_socket()` to probe candidate sockets (`UnixStream::connect`) instead of returning dead sockets. In `solar-session`, on valid Stage 2 freeze revival: verify `freeze-recovery-pending.json` (`O_NOFOLLOW` + `open_lock` + `killed_niri_pid == child.id()` + <30 s age), atomically mark `revival_consumed = true` while keeping `notice_pending = true`, enforce `max_restarts_per_10m` directly in `solar-session`, unlink dead `niri.*.sock`/`wayland-*`/`.lock` sockets, stop lingering old `solar-shell autostart` / `magic-pointer-daemon` / old shell processes, re-trigger display scaling, reset `start`/`promoted`, and never leak freeze-revival exit into `solar-session-wrapper` software-rendering fallback.
3. **Canonical config & Settings tab:** Add `#[serde(default)] pub freeze_guard: FreezeGuardConfig` directly to `SolarConfig` in `solar-common/src/config.rs` (`[freeze_guard]`) and place the UI card in the existing `"health"` tab (`settings_gui.rs`) with `"freeze-guard"` alias.
4. **Kernel logs & false-positive hardening:** Treat `journalctl -k -n 40` as best-effort diagnostic corroboration only (`kernel.dmesg_restrict = 1` returns `EPERM` for unprivileged users). Subscribe to `logind` `PrepareForSleep(bool)` + symmetric `abs_diff` clock-jump suppression; check `niri-pointer-state.json` `session_locked`, `logind` `LockedHint`, and active `solar-lock` process.
5. **Safe Stage 1 targeting:** Keep `xwayland-satellite` on the strict denylist; fall back to `/proc` Wine/Proton/Reaper/Gamescope scan when focused PID is `xwayland-satellite` or missing; re-verify `/proc/<pid>/stat` field 22 (`starttime`) before `SIGKILL`; never blind-`killpg` when `pgid` equals desktop/session PGID; match `wineserver` directly by `comm == "wineserver"` + matching `WINEPREFIX` from `/proc/<pid>/environ`.

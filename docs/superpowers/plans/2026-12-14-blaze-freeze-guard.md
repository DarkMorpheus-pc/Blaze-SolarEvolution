# Blaze Freeze-Guard (Game & Compositor Hard-Freeze Watchdog) — Implementation Plan

> **For agentic workers:** Execute task-by-task using TDD inside `localhost/blaze-f45-rust:latest --offline`. Respect all settled builder-check rulings (dynamic `NIRI_SOCKET` discovery, `find_niri_socket` liveness probe, stale socket & helper cleanup on revival, atomic `killed_niri_pid` marker consumption + storm guard in `solar-session`, `MemoryHigh=48M`/`MemoryMax=96M`, `After=graphical-session.target`, `xwayland-satellite` denylist, `starttime` PID-reuse verification, zero root-rollback interaction).

---

### Task 1: Shared `FreezeGuardConfig` & Persistence/Marker/Storm-Guard Core in `solar-common` + `solar-niri` Live Socket Fix
- Add `FreezeGuardConfig` (`[freeze_guard]`) to `SolarConfig` in `solarui/crates/solar-common/src/config.rs`.
- Add `solarui/crates/solar-common/src/freeze_guard.rs` (`FreezeGuardPaths`, `FreezeRecoveryPending`, `FreezeReport`, `FreezeStormState`, `consume_pending_revival_if_valid`, `load_pending_notice`, `dismiss_pending_notice`, `write_freeze_report`, `list_recent_reports`) with `O_NOFOLLOW` + `open_lock` + `atomic_write`.
- Fix `solar_niri::find_niri_socket()` in `solarui/crates/solar-niri/src/client.rs` to verify socket liveness via `UnixStream::connect` and skip dead stale sockets.
- Tests: config round-trip, marker PID match + atomic revival consumption + storm guard cap, live vs dead Unix socket selection in `solar-niri`.

### Task 2: `blaze-freeze-guard` Crate (State Machine, `/proc` Game Inspector, Diagnostics, IPC Probe & Daemon CLI)
- Register `crates/blaze-freeze-guard` in `solarui/Cargo.toml`.
- Implement `detector.rs` (pure deterministic `FreezeDetector` state machine), `proc_inspector.rs` (strict denylist incl. `xwayland-satellite`, `starttime` PID-reuse guard, safe PGID guard, `WINEPREFIX`-matched `wineserver` lookup), `diagnostics.rs` (bounded `/proc` + best-effort `journalctl -k -n 40` surviving `dmesg_restrict=1`), `ipc_probe.rs` (dynamic `NIRI_SOCKET` probe with 1.5 s timeout, `niri-pointer-state.json` + `logind` `LockedHint`/`PrepareForSleep`), and `main.rs` (`daemon|status|reports|clear-notice|dry-run [--json]`).
- Tests: healthy session, 3s transient hiccup, 60s suspend/resume jump, locked screen, Stage 1 Forza Horizon 4 Proton kill -> desktop saved, Stage 2 persistent 9s freeze -> report + marker + compositor restart, Storm Guard 3rd-in-10m suppression, process classifier denylist & `starttime` check.

### Task 3: In-Session Revival in `solar-session`, Post-Recovery Toast & Settings UI in `solar-shell`, Systemd User Unit
- Update `solarui/crates/solar-session/src/lib.rs` and `main.rs`: consume valid `freeze-recovery-pending.json` matching `child.id()` even after `crash_window`, clean dead `niri.*.sock`/`wayland-*`/`.lock` sockets & lingering old session helpers, re-trigger display scaling, enforce storm guard, and add regression tests.
- Update `solarui/crates/solar-shell/src/main.rs` (`autostart` post-recovery toast) and `settings_gui.rs` (`build_health_tab` Freeze-Guard card + recent freeze reports viewer + `"freeze-guard"` tab alias).
- Add `blazeos_custom_apps/usr/lib/systemd/user/blaze-freeze-guard.service` + `graphical-session.target.wants/blaze-freeze-guard.service` symlink.
- Verify: `cargo test --offline -p solar-common -p solar-niri -p solar-session -p blaze-freeze-guard -p blaze-portadora -p solar-shell -- --test-threads=1`.

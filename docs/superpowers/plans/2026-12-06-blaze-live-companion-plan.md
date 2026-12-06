# Blaze AI Motion Live Companion & Material You Edge Aurora Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Implement Phase 1 of Blaze Live Companion: native Niri `Mod+Space` tap-vs-hold + `Mod+Alt+Space` (`allow-inhibiting=false`) emergency stop, a Material You wallpaper-themed perimeter edge aurora on both Blaze AI Motion and Live Mode launch, a multi-monitor click-through Quickshell overlay rendering all 6 customizable BlazeAI characters with roaming, pointing, floating chat, and 3-step onboarding, backed by a provider-agnostic Rust `solar-shell live` daemon supporting both Cloud and 100% offline local Ollama vision/voice + Studio-parity live coding.

**Architecture:** `niri-src` intercepts exact `Mod+Space` presses with a `calloop` 350 ms hold timer (`<350ms` spawns Omnibar, `>=350ms` toggles `solar-shell live`). `solar-shell live` manages a single-instance Unix socket (`$XDG_RUNTIME_DIR/solarui/blaze-live.sock`, `0600`), KVKK pre-flight & config hot-watch, `niri-ipc` focused-output/sensitive-window/game-only Co-Pilot detection, `/usr/bin/grim` stdout-piped RAM capture with avatar-masked 8x8 dHash across 3 vision modes, `voice_pipeline` half-duplex voice + UI barge-in, `blazeai` Cloud+Local vision/action parsing, and `workspace_agent` approval cards. A Quickshell `Variants` overlay (`/usr/share/quickshell/blaze-live/`) renders the 8-shape/16-expression character, click-through `EdgeAurora.qml` and `PointerOverlay.qml`, dynamic `mask: Region`, floating chat bubble, and 3-step onboarding card.

**Tech Stack:** Rust (`niri-src`, `solar-common`, `solar-shell`, `niri-ipc`, `material-colors`, `tokio`, `gtk4`), QML / Qt6 (`quickshell`, `WlrLayershell`, `Canvas`), Linux Wayland (`/usr/bin/grim`, PipeWire `pw-record`/`pw-play`, `whisper-cli`, `piper`), RPM/DNF5 packaging, KVM QEMU (UEFI OVMF + Legacy BIOS).

**Spec:** `docs/superpowers/specs/2026-12-06-blaze-live-companion-design.md`

## Global Constraints

- Zero new C library or external RPM dependencies (`libgtk4-layer-shell` MUST NOT be added; use existing `/usr/bin/quickshell` + `solar-shell`).
- Never bind `Esc` globally to kill Live Mode; `Esc` only unfocuses the chat text input when focused. Universal kill-switch is `Mod+Alt+Space` (`allow-inhibiting=false`).
- Dynamic `mask: Region` MUST keep >= 98% of the active monitor and 100% of inactive monitors click-through; `EdgeAurora` and `PointerOverlay` MUST NEVER enter `mask: Region`.
- `ai_edge_glow_animation` defaults to `true` (toggleable OFF in Settings) and triggers on BOTH Blaze AI Motion launch and Live Mode launch using live Material You wallpaper tokens (`solar-common/src/theme.rs`).
- Zero screenshots written to disk (`grim` piped to stdout in RAM); zero screen capture without valid KVKK consent or while a sensitive window is focused; immediate shutdown on screen lock.
- Strict game-only Co-Pilot classifier: MUST NOT disable live coding on fullscreen IDEs, browsers, or creative tools (`code`, `zed`, `neovim`, `kitty`, `firefox`, `chromium`, `godot`, `unity`, `unreal`, `blender`).
- Zero `/home/<user>` hardcoded paths in compiled Rust binaries (`--remap-path-prefix`), scripts, specs, or `.iso.sha256`; zero emojis in code/docs/commits.
- Mandatory dual-firmware KVM QEMU verification (UEFI OVMF + Legacy BIOS) with visual screenshot inspection via `read_file` and `trust-reviewer` `REVIEW blocker=0` before delivery.

## Review Focus

1. **`Mod+Space` interrupted by another key or released while screen is locked:** Pressing `Mod+Space` then immediately pressing `Tab` (or triggering on lock screen) MUST cancel the hold timer without firing Omnibar or Live Mode, and must not leave `Space` stuck in `suppressed_keys`. (Tested in Task 1.)
2. **Stale/unresponsive Unix socket or dead child PID on `--toggle` / `--stop`:** If `blaze-live.sock` exists from a killed process, `--toggle` MUST unlink the stale socket and cleanly start a fresh instance instead of hanging or failing, and `--stop` MUST exit 0 idempotently. (Tested in Task 3.)
3. **Proactive Continuous Watch preemption & `[NOOP]` silence:** When a proactive 1 Hz turn returns `[NOOP]` or the user submits speech/text while proactive inference is in flight, the proactive result MUST be silently discarded (never overwriting the user's reply or playing stale TTS). (Tested in Task 3.)
4. **Malformed or out-of-bounds `[BLAZE_LIVE_ACTIONS]` JSON from local Ollama models:** Broken JSON, coordinates outside `0.0..=1.0`, unknown expression names, or unclosed tags MUST degrade gracefully (clamped coords, safe fallback expression, tags stripped from TTS/bubble, never panicking). (Tested in Task 3.)
5. **Sensitive window & Game-only Co-Pilot false positives/negatives:** Fullscreen VS Code (`app_id: "code"`) or Blender MUST NOT trigger `copilot_readonly`, whereas `steam_app_284160` (BeamNG) or `gamescope` MUST trigger `copilot_readonly`, and `org.keepassxc.KeePassXC` or `"Private Browsing"` title MUST pause `grim` capture. (Tested in Task 3.)

---

## File Structure

- **Task 1 (`niri-src`):**
  - Modify: `niri-src/niri-config/src/lib.rs`, `niri-src/src/niri.rs`, `niri-src/src/input/mod.rs`
  - Modify: `blazeos_custom_apps/etc/skel/.config/solarui/niri.kdl`, `blazeos_custom_apps/etc/solarui/niri.kdl`, `blazeos_custom_apps/usr/share/solarui/niri.kdl`, `solarui/data/niri.kdl`, `solarui/crates/solar-shell/src/we10x_profile.rs`, `solarui/crates/solar-shell/src/magic_pointer_shortcut.rs`, `solarui/crates/solar-shell/src/supervisor.rs`
- **Task 2 (`solar-common` Config & Material You Aurora Palette):**
  - Modify: `solarui/crates/solar-common/src/config.rs`, `solarui/crates/solar-common/src/theme.rs`, `solarui/crates/solar-common/src/lib.rs`
- **Task 3 (`solar-shell` Live Companion Daemon & Brain):**
  - Create: `solarui/crates/solar-shell/src/live_companion.rs`
  - Modify: `solarui/crates/solar-shell/src/main.rs`
- **Task 4 (Quickshell Overlay & Material You Edge Aurora):**
  - Create: `blazeos_custom_apps/usr/share/quickshell/blaze-live/shell.qml`
  - Create: `blazeos_custom_apps/usr/share/quickshell/blaze-live/AvatarCanvas.qml`
  - Create: `blazeos_custom_apps/usr/share/quickshell/blaze-live/EdgeAurora.qml`
  - Create: `blazeos_custom_apps/usr/share/quickshell/blaze-live/PointerOverlay.qml`
  - Create: `blazeos_custom_apps/usr/share/quickshell/blaze-live/OnboardingCard.qml`
  - Create: `blazeos_custom_apps/usr/share/quickshell/blaze-live/edge_pulse.qml`
- **Task 5 (Blaze AI Motion Edge-Aurora Trigger, Studio Settings Live Card & Packaging):**
  - Modify: `solarui/crates/solar-shell/src/omnibar.rs` (edge-pulse trigger on launch + `--session` handoff support; topbar KVKK pill already removed)
  - Modify: `solarui/crates/solar-shell/src/studio_views.rs` (Live Companion settings card)
  - Modify: `packaging/packages.json`, `packaging/ownership-manifest.yaml`, `packaging/specs/solarui.spec`, `packaging/specs/solarui-config.spec`
- **Task 6 (Rebuild `niri` & `solar-shell`, `trust-reviewer` Gate, RPMs/ISO & Dual-Firmware KVM QEMU Verification):**
  - Build `niri` & `solar-shell`, run `trust-reviewer`, build/sign RPMs & Hybrid ISO, run UEFI OVMF + Legacy BIOS QEMU visual verification, inspect all screenshots via `read_file`, publish OTA & sync sites.

---

### Task 1: Native Niri `Mod+Space` Tap/Hold & `Mod+Alt+Space` Emergency Kill-Switch

**Files:**
- Modify: `niri-src/niri-config/src/lib.rs`
- Modify: `niri-src/src/niri.rs`
- Modify: `niri-src/src/input/mod.rs`
- Modify: `blazeos_custom_apps/etc/skel/.config/solarui/niri.kdl`, `blazeos_custom_apps/etc/solarui/niri.kdl`, `blazeos_custom_apps/usr/share/solarui/niri.kdl`, `solarui/data/niri.kdl`
- Modify: `solarui/crates/solar-shell/src/we10x_profile.rs`, `solarui/crates/solar-shell/src/magic_pointer_shortcut.rs`, `solarui/crates/solar-shell/src/supervisor.rs`

**Interfaces:**
- Produces in `niri-config`: `Config::{mod_space_tap_spawn: Vec<String>, mod_space_hold_spawn: Vec<String>, mod_space_hold_ms: u64}` parsed from KDL nodes `mod-space-tap-spawn`, `mod-space-hold-spawn`, `mod-space-hold-ms` (default `350`, clamped `150..=1500`).
- Produces in `niri-src`: `ModSpaceHoldState` enum (`Idle`, `Pending { key_code, timer }`, `HeldFired { key_code }`) in `Niri` struct; cancels cleanly on lock, non-Space key press, or pointer/gesture cancel.
- Produces in `supervisor.rs`: `SolarShellSupervisor::migrate_live_companion_binds(kdl: &str) -> String` (idempotent stock-line migration).

- [ ] **Step 1: Write failing unit tests in `niri-config` and `supervisor.rs`**
  - In `niri-src/niri-config/src/lib.rs` tests: assert parsing `mod-space-tap-spawn "solar-shell" "omnibar"`, `mod-space-hold-spawn "solar-shell" "live" "--toggle"`, `mod-space-hold-ms 400`, plus default `350` and clamp bounds (`50 -> 150`, `5000 -> 1500`).
  - In `niri-src/src/input/mod.rs` unit tests: test state-machine helper `ModSpaceTapHoldDecision` for (a) short tap -> `SpawnTap`, (b) timer expiry -> `SpawnHold` and subsequent release -> `NoOp`, (c) interrupted by another key (`Tab`) -> `CancelNoOp`, (d) locked session -> `Ignore`.
  - In `solarui/crates/solar-shell/src/supervisor.rs` tests: assert `migrate_live_companion_binds` upgrades exact stock `Mod+Space` and `Mod+Alt+Space` lines idempotently while leaving custom user binds untouched.
- [ ] **Step 2: Run tests to verify failure**
  - Run `cargo test --locked --offline -p niri-config` inside `localhost/blaze-f45-niri:latest` -> FAIL (missing fields).
- [ ] **Step 3: Implement `niri-config` fields, `niri-src` `ModSpaceHoldState` + `calloop` timer, KDL templates, `we10x_profile.rs`, `magic_pointer_shortcut.rs`, and `supervisor.rs` migration**
  - Mirror `super_tap_spawn` and `bind_repeat_timer` patterns directly in `niri-src`.
  - Add `Mod+Alt+Space allow-inhibiting=false { spawn "solar-shell" "live" "--stop"; }` in all 4 `niri.kdl` files + `we10x_profile.rs`.
- [ ] **Step 4: Build `niri` binary & run tests + `niri validate`**
  - Run inside `localhost/blaze-f45-niri:latest`: `cargo test --locked --offline -p niri-config` and release build of `niri` with `RUSTFLAGS="--remap-path-prefix=/root=/build --remap-path-prefix=/work=/build"`.
  - Install stripped `niri` to `blazeos_custom_apps/usr/bin/niri`, verify `0` `/home/darkmorpheus` strings, and run `niri validate` on all 4 `niri.kdl` files.

---

### Task 2: `solar-common` Live Config & Material You Edge-Aurora Palette Helper

**Files:**
- Modify: `solarui/crates/solar-common/src/config.rs`
- Modify: `solarui/crates/solar-common/src/theme.rs`
- Modify: `solarui/crates/solar-common/src/lib.rs`

**Interfaces:**
- Produces in `solar-common`:
  - `pub enum LiveVisionMode { EventDriven, ContinuousSilent, ContinuousProactive }` (`#[serde(rename_all = "snake_case")]`, default `EventDriven`, with `as_str()`, `from_str_lossy()`, `label_tr()`, `label_en()`).
  - `OmnibarConfig` fields (`#[serde(default)]`):
    - `pub ai_edge_glow_animation: bool` (default `true`)
    - `pub live_onboarding_seen: bool` (default `false`)
    - `pub live_vision_mode: LiveVisionMode` (default `EventDriven`)
    - `pub live_proactive_cooldown_sec: u64` (default `12`, helper `effective_live_proactive_cooldown_sec() -> u64` clamped `5..=120`)
    - `pub live_sensitive_app_blocklist: Vec<String>` (default empty)
  - `pub struct EdgeAuroraPalette { pub primary: String, pub secondary: String, pub tertiary: String, pub container: String }`
  - `pub fn resolve_edge_aurora_palette(cfg: &SolarConfig) -> EdgeAuroraPalette` in `theme.rs` (reads live wallpaper Material You theme from `SolarConfig` / cached wallpaper seed or `studio_theme` accent via `MaterialTheme::from_seed_color`, returning 4 valid `#RRGGBB` tokens).

- [ ] **Step 1: Write failing unit tests in `solar-common`**
  - Test default deserialization of legacy `config.toml` missing new Live fields (`ai_edge_glow_animation == true`, `live_onboarding_seen == false`, `live_vision_mode == EventDriven`, cooldown clamped `5..=120`).
  - Test `resolve_edge_aurora_palette` returns 4 valid 7-char `#RRGGBB` Material You hex colors for both custom seed colors and default configs.
- [ ] **Step 2: Run `cargo test --locked --offline -p solar-common` -> FAIL**
- [ ] **Step 3: Implement `LiveVisionMode`, `OmnibarConfig` fields, and `resolve_edge_aurora_palette`**
- [ ] **Step 4: Run `cargo test --locked --offline -p solar-common` -> PASS**

---

### Task 3: Rust `solar-shell live` Brain Daemon (`live_companion.rs`)

**Files:**
- Create: `solarui/crates/solar-shell/src/live_companion.rs`
- Modify: `solarui/crates/solar-shell/src/main.rs`

**Interfaces:**
- Consumes: `OmnibarConfig`, `LiveVisionMode`, `resolve_edge_aurora_palette` (Task 2); `ai_privacy::check_ai_request_consent`; `voice_pipeline`; `blazeai::{send_chat_completion_with_session_streaming, BlazeAiSecrets, LocalMemoryStore}`; `workspace_agent::{AgentProposal, apply_approved_file_edit, launch_approved_command_in_terminal}`.
- Produces:
  - CLI entrypoint `solar-shell live [--toggle | --start | --stop | --status | --edge-pulse | --send <text>]`
  - Pure testable functions:
    - `pub fn is_sensitive_window(app_id: &str, title: &str, extra_blocklist: &[String]) -> bool`
    - `pub fn is_game_copilot_window(app_id: &str, title: &str, fullscreen: bool) -> bool`
    - `pub fn compute_masked_dhash(rgb: &[u8], w: u32, h: u32, exclude_rects: &[(f64, f64, f64, f64)]) -> u64`
    - `pub fn dhash_distance(a: u64, b: u64) -> u32`
    - `pub fn parse_live_actions(raw: &str) -> ParsedLiveReply` (extracts clamped `move`, `point`, `expression`, `is_noop`, and clean stripped display/TTS text)
    - `pub trait LiveMotorExecutor: Send + Sync` + `pub struct ReadOnlyCoPilotExecutor` (Phase 2 extension contract)
  - Unix socket IPC server at `$XDG_RUNTIME_DIR/solarui/blaze-live.sock` (`0600`) with stale-socket recovery, `config.toml` mtime hot-watch (KVKK revocation halts immediately; character/palette changes push live), lock-screen shutdown watcher, 3-mode vision scheduler (`EventDriven`, `ContinuousSilent` 3-frame RAM ring buffer, `ContinuousProactive` with cooldown + `[NOOP]` + instant user-turn preemption), half-duplex voice + UI barge-in, Studio-parity `workspace_agent` approval cards, and one-shot `--edge-pulse` helper.

- [ ] **Step 1: Write comprehensive unit tests in `live_companion.rs`**
  - Test `is_sensitive_window` (KeePassXC, Bitwarden, Polkit, Private Browsing, Gizli Pencere, custom blocklist vs normal VS Code / Firefox).
  - Test `is_game_copilot_window` (`steam_app_284160`, `gamescope`, `wine` -> `true`; fullscreen `code`, `zed`, `firefox`, `godot`, `blender`, `kitty` -> `false`!).
  - Test `compute_masked_dhash` ignores pixel changes inside excluded avatar/bubble rects while detecting changes outside (`dhash_distance >= 5`).
  - Test `parse_live_actions` for valid JSON, clamped out-of-range coords (`1.8 -> 0.95`, `-0.5 -> 0.05`), malformed JSON fallback, unclosed tag stripping, and `[NOOP]` silence detection.
  - Test `ProactiveGate` cooldown, `[NOOP]` suppression, and generation-counter preemption when user turn arrives.
  - Test KVKK pre-flight gate rejects `MissingConsent` / `OutdatedConsent` and enforces `LocalOnly` boundary.
  - Test Unix socket stale-socket cleanup + `--status` / `--stop` idempotency in `tempfile::tempdir()`.
- [ ] **Step 2: Implement `live_companion.rs` and wire `live` subcommand in `main.rs` (plus clean stop on `run_gamezone_shell_session`)**
- [ ] **Step 3: Run `cargo test --locked --offline -p solar-shell -- live_companion` inside `localhost/blaze-f45-rust:latest` -> PASS**

---

### Task 4: Quickshell Live Overlay & Material You `EdgeAurora.qml`

**Files:**
- Create: `blazeos_custom_apps/usr/share/quickshell/blaze-live/shell.qml`
- Create: `blazeos_custom_apps/usr/share/quickshell/blaze-live/AvatarCanvas.qml`
- Create: `blazeos_custom_apps/usr/share/quickshell/blaze-live/EdgeAurora.qml`
- Create: `blazeos_custom_apps/usr/share/quickshell/blaze-live/PointerOverlay.qml`
- Create: `blazeos_custom_apps/usr/share/quickshell/blaze-live/OnboardingCard.qml`
- Create: `blazeos_custom_apps/usr/share/quickshell/blaze-live/edge_pulse.qml`

**Interfaces:**
- Consumes: JSON-line events on stdout/socket from `solar-shell live` (`sync_profile`, `edge_aurora`, `move_avatar`, `set_expression`, `point_at`, `bubble_message`, `tool_approval_request`, `voice_state`, `shutdown`) and writes JSON-line commands back (`send_text`, `toggle_mic`, `barge_in`, `cycle_vision_mode`, `look_now`, `avatar_dragged`, `tool_approval_reply`, `onboarding_complete`, `open_studio`, `shutdown`).
- Produces:
  - Per-monitor `Variants { model: Quickshell.screens }` transparent `WlrLayer.Overlay` with strict `mask: Region` (only `avatarHitbox`, open `chatBubbleBox`, active `onboardingCard`; `EdgeAurora` and `PointerOverlay` ALWAYS click-through).
  - Exact 8-shape / 16-expression `AvatarCanvas.qml` ported from `companion_avatar.rs` + glasses + 4.2 s blink + speaking wave + vision privacy halo (amber Cloud / emerald Local / dashed gray sensitive-paused).
  - `EdgeAurora.qml`: GPU-accelerated multi-lobe feathered perimeter aurora erupting from bottom and wrapping all 4 edges in live Material You wallpaper colors (`1.6 s` bloom & settle, `visible: false` at rest -> 0% idle GPU), reusable via standalone `edge_pulse.qml` for Blaze AI Motion launch!
  - `PointerOverlay.qml`: click-through pulsing concentric target ring + pill callout.
  - `OnboardingCard.qml`: bilingual TR/EN 3-step onboarding card (`Super+Space` hold / `Super+Alt+Space` stop / `Esc` kept for games; drag/chat/mic; 3 vision modes + privacy/Co-Pilot).
  - Keyboard focus strictly `WlrKeyboardFocus.OnDemand` ONLY while chat `TextField` is explicitly focused; `Esc` inside `TextField` unfocuses & collapses input without closing Live Mode.

- [ ] **Step 1: Implement `EdgeAurora.qml`, `AvatarCanvas.qml`, `PointerOverlay.qml`, `OnboardingCard.qml`, `shell.qml`, and `edge_pulse.qml`**
- [ ] **Step 2: Validate QML syntax (`qmlformat` / `qmllint` if installed or Quickshell parse check + unit assertion verifying `mask: Region`, zero `Esc` kill-switch, and zero `/home/` paths)**

---

### Task 5: Blaze AI Motion Edge-Aurora Hook, Studio Settings Live Card & RPM Packaging

**Files:**
- Modify: `solarui/crates/solar-shell/src/omnibar.rs` (trigger `live_companion::trigger_edge_aurora_pulse()` on Omnibar/Studio open when `ai_edge_glow_animation == true`; support `--studio --session <id>` handoff)
- Modify: `solarui/crates/solar-shell/src/studio_views.rs` (add compact **Live Modu** settings card: Material You Edge Aurora switch, default vision mode selector, sensitive-app blocklist, "Eğitimi Tekrar Göster" button)
- Modify: `packaging/packages.json`, `packaging/ownership-manifest.yaml`, `packaging/specs/solarui.spec`, `packaging/specs/solarui-config.spec`

**Interfaces:**
- Consumes: `OmnibarConfig` Live fields (Task 2), `live_companion::trigger_edge_aurora_pulse()` (Task 3), `/usr/share/quickshell/blaze-live/` (Task 4).

- [ ] **Step 1: Wire `trigger_edge_aurora_pulse()` into `omnibar.rs` launch & Studio expansion + `--session` handoff**
- [ ] **Step 2: Add compact **Live Modu** card in `studio_views.rs` Settings modal (TR/EN localized)**
- [ ] **Step 3: Update `packaging/packages.json`, `packaging/ownership-manifest.yaml`, and bump `solarui.spec` (`-32`) + `solarui-config.spec` (`-24`)**
- [ ] **Step 4: Run `cargo test --locked --offline -p solar-shell` and `python3 -B packaging/check_ownership.py` -> ALL PASS**

---

### Task 6: Release Binaries, `trust-reviewer` Gate, Signed RPMs/ISO & Mandatory Dual-Firmware KVM QEMU Verification

**Files:**
- Update binaries: `blazeos_custom_apps/usr/bin/{niri,solar-shell,solar-settings}`
- Create verification script: `<artifactDir>/scratch/verify_qemu_blaze_live.py`

- [ ] **Step 1: Rebuild & strip `solar-shell` (`--remap-path-prefix`), install to `usr/bin/solar-shell` & `usr/bin/solar-settings`, verify `0` `/home/darkmorpheus` strings in `niri` and `solar-shell`**
- [ ] **Step 2: Invoke unbiased `trust-reviewer` across all modified Rust, Niri, QML, and packaging files; resolve every blocker until `REVIEW blocker=0`**
- [ ] **Step 3: Build & EdDSA-sign all 15 RPMs (`./packaging/build-rpms.sh && ./packaging/verify-repo.sh`) and rebuild/sign final Hybrid ISO (`SKIP_CARGO_BUILD=1 SKIP_RPM_BUILD=1 ./build_f45_final.sh && ./scripts/release-sign.sh ...`)**
- [ ] **Step 4: Run mandatory live KVM QEMU verification on BOTH UEFI OVMF and Legacy BIOS:**
  - Verify unconsented `solar-shell live --toggle` refuses vision capture & opens KVKK gate.
  - Grant consent, verify `solar-shell live --edge-pulse` renders Material You perimeter aurora with wallpaper palette.
  - Verify `solar-shell live --toggle` spawns roaming character + 3-step onboarding card (`live_onboarding_seen == false`), verify `solar-shell live --status` JSON, verify click-through on desktop behind overlay, trigger `point_at` highlight ring + chat bubble, verify `Esc` does NOT stop Live Mode, and verify `solar-shell live --stop` (`Mod+Alt+Space`) cleanly shuts down Live Mode with zero leftover `quickshell` or `blaze-live.sock`.
  - Visually inspect EVERY UEFI + BIOS screenshot via `read_file`!
- [ ] **Step 5: Publish OTA repo (`publish-repo.sh`), sync final ISO SHA-256 to `BlazeWeb`, `BlazeOnline`, and `README.md`, and push `BlazeFedora` `main`**

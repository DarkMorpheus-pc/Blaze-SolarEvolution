# Blaze AI Motion Live Companion & Material You Edge Aurora — Design Document (Phase 1 Core + Phase 2/3 Contracts)

**Date:** 2026-12-06
**Status:** Ready for User Approval (Builder Check Completed & Resolved)
**Scope:** Phase 1 Implementation (`Blaze Live Companion` + `Material You Edge Aurora`) with clean extension points for Phase 2 (`uinput` Game/Desktop Motor Controller) and Phase 3 (`Blaze Model Foundry` VLA Training).

---

## 1. Intent & Why

Users of BlazeOS / SolarEvolution already customize their 6 BlazeAI characters (`Persephone`, `Köz`, `Solar`, `Stolas`, `Kıvılcım`, `Sis`) inside Blaze AI Motion Studio, and use `Super+Space` to launch Solar Omnibar. However, Omnibar and Studio are **modal windows** that interrupt the user's current activity (coding, browsing, gaming).

**Blaze Live Companion** introduces a **frameless, always-accessible desktop AI companion** inspired by Gemini Live — OS-native, provider-agnostic (**full support for both Cloud Gemini/OpenAI/Anthropic/Groq AND 100% offline local Ollama / `llama-server` vision & voice models**), and visually unified with BlazeOS's Material You wallpaper theming:

- Short-tapping `Super+Space` (`< 350 ms`) opens **Solar Omnibar** instantaneously.
- Holding `Super+Space` (`>= 350 ms`) toggles **Blaze Live Mode** — sweeping a **Material You wallpaper-themed perimeter edge aurora** around the screen and spawning ONLY the user's customized animated character on the Wayland overlay, with zero window chrome.
- The exact same **Material You Edge Aurora** also plays when launching/entering **Blaze AI Motion** (enabled by default, toggleable off in Settings).
- The character glides smoothly across any monitor resolution, watches the screen in 3 user-selectable privacy/vision modes (Event-Driven, Silent Continuous Context Buffer, or Opt-In Proactive Continuous Commentary), points at UI/code targets with click-through highlight rings, converses via voice or an attached floating chat bubble (for mic-off/muted users), and performs live coding actions through the existing `workspace_agent` permission shield.
- In games (including anti-cheat titles like *Neverness to Everness*), Phase 1 strictly runs as a **Read-Only Co-Pilot** (vision + voice/pointer only, never stealing keyboard focus or injecting synthetic input).

---

## 2. Goals, Non-Goals, and Anti-Goals

### Goals (Phase 1)
1. **Native `Super+Space` Tap vs Hold in `niri-src`:** Short tap (`< 350 ms`) opens `solar-shell omnibar`; hold (`>= 350 ms`) toggles `solar-shell live --toggle`. Dedicated universal emergency kill-switch: **`Super+Alt+Space`** (`solar-shell live --stop`, `allow-inhibiting=false`).
2. **Material You Wallpaper-Themed Perimeter Edge Aurora (`EdgeAurora.qml`):** Inspired directly by `/home/darkmorpheus/konsept/` (`lv_0_20261206203808.mp4` & `lv_0_20261206204013.mp4`): a soft, multi-lobe feathered aurora wave erupts from the bottom edge and sweeps smoothly around all 4 screen borders using the live wallpaper's Material You palette (`primary`, `secondary`, `tertiary`, `primary_container` from `solar-common/src/theme.rs`). Plays on **both Blaze AI Motion entry and Live Mode launch**; default ON (`ai_edge_glow_animation = true`), toggleable OFF in Settings; 100% click-through (`mask: Region {}`), 0% idle GPU once settled.
3. **Frameless Roaming Character Overlay (Quickshell, Multi-Monitor Aware):** Per-output transparent `WlrLayer.Overlay` (`Variants { model: Quickshell.screens }`) with dynamic `mask: Region` so >= 98% of the active monitor (and 100% of inactive monitors) remains completely click-through.
4. **100% Character & Local/Cloud Model Fidelity:**
   - Renders the user's exact active character from `SolarConfig.omnibar` (all 8 `CompanionShape` geometries, all 16 `CompanionExpression` eye/mouth states, `color_hex`, `wears_glasses`, blink + target/hover gaze, drag-to-move, spring roaming to normalized `(x, y)`).
   - **Full Local + Cloud Provider Parity:** Works identically with local Ollama / `llama-server` vision models (`qwen2.5vl`, `qwen3-vl`, `qwen3.5`, `gemma3`, `llava`, `minicpm-v`, `llama3.2-vision`, plus future Phase 3 Foundry models) paired with offline `whisper.cpp` + Piper TTS (**100% offline Live Mode**), as well as Cloud Gemini/OpenAI/Anthropic/Groq. Non-vision local text models still run voice + text + live coding with a clear inline hint if vision is enabled.
5. **Multimodal Voice + Text Bubble:** Reuses `voice_pipeline.rs` (PipeWire `pw-record`, RMS VAD, `whisper-cli` / Gemini Audio STT, Piper Turkish TTS) with half-duplex audio + instant UI/click/text barge-in. Users without a mic or with mic muted click the character to open a compact floating chat bubble above (or below if near top edge) the character.
6. **3-Mode Live Screen Vision + Click-Through Visual Pointing (`point_at`):**
   - Captures ONLY the focused output via `/usr/bin/grim -o <output> -t jpeg -q 80 -` (in-memory stdout pipe, downscaled `<= 1280px`, zero disk persistence).
   - **Mode 1 — Event-Driven (Default):** Captures fresh frame on voice/chat turn or manual `[Bak]` trigger.
   - **Mode 2 — Continuous Watch / Silent Context (~1 Hz RAM Ring Buffer):** Captures at 1 Hz into a tiny 3-frame RAM buffer (dHash-filtered, masking out avatar/bubble bounds) attached as rich recent context on the next user turn — zero unsolicited API/GPU load.
   - **Mode 3 — Continuous Watch / Proactive Commentary (Opt-In Toggle):** User-enabled continuous mode that dispatches proactive VLM turns on meaningful dHash diffs (`>= 5`), guarded by a configurable cooldown (default `12 s`), explicit `[NOOP]` silence contract (so scrolling/gameplay doesn't spam), and instant preemption when the user speaks or types.
   - Companion remains **visible in OBS/Discord/screenshots** (User Choice A), while its own avatar/bubble bounding rects are masked out of the internal dHash diff calculator.
7. **Live Coding Integration:** Connects to existing `workspace_agent.rs` (`read_file`, `edit_file`, `grep`, `run_command`) with Studio-parity inline Approve/Reject proposal cards in the floating bubble.
8. **Privacy, KVKK, Anti-Cheat Co-Pilot & Onboarding:**
   - Enforces `ai_privacy::check_ai_request_consent` BEFORE starting Live Mode (opens Omnibar KVKK gate if unconsented) and hot-watches `config.toml` so revoking KVKK consent halts Live Mode immediately.
   - Visible live vision halo around character + 1-click `[Göz]` toggle + automatic pause when a sensitive window (password managers, Polkit, private/incognito browser, user blocklist) is focused.
   - Strict Game-Only Read-Only Co-Pilot guard (never falsely triggered by fullscreen IDEs/editors/browsers/engines).
   - Compact 3-step bilingual (TR/EN) first-time onboarding guide (`live_onboarding_seen == false`) directly above the character explaining `Super+Space` hold, `Super+Alt+Space` instant stop, voice/chat controls, vision modes, and Co-Pilot safety.
9. **Topbar Declutter (Completed in Source):** Top-bar KVKK badge buttons removed from `omnibar.rs` (`156/156` unit tests passing); KVKK lives cleanly in Studio Settings (`Ayarlar -> Gizlilik & KVKK`), first-time consent gate, and SolarUI Settings.

### Non-Goals (Deferred to Phase 2 & Phase 3)
- **Phase 2:** Synthetic keyboard/mouse/gamepad input (`uinput`), System-1 20–60 Hz steering/driving controller for allowlisted single-player sandbox games (BeamNG.drive), or game telemetry mods.
- **Phase 3:** Extending `tools/blaze-model-foundry/` with Vision-Language-Action (VLA) gameplay recording and Qwen-VL QLoRA training scripts.
- **Full-Duplex Speaker-AEC Barge-In / Gemini Live WebSocket:** Deferred until PipeWire WebRTC echo-cancel (`libpipewire-module-echo-cancel`) and optional `BidiGenerateContent` transport are added under the same `LiveBrain` abstraction.

### Anti-Goals (Must Never Happen)
- **Never bind `Esc` globally to kill Live Mode:** Games and browsers own `Esc`. Inside Live Mode, `Esc` is only handled when the mini chat `TextField` explicitly holds keyboard focus, and only unfocuses/closes the text input.
- **Never swallow clicks or steal keyboard focus:** Outside the character hitbox and open bubble/onboarding card, `mask: Region` MUST be empty (`WlrKeyboardFocus.None` by default).
- **Never inject synthetic input into anti-cheat games** (e.g., *Neverness to Everness*).
- **Never disable live coding for fullscreen IDEs, browsers, or creative tools** (VS Code, Zed, Neovim, Firefox, Godot, Blender).
- **Never persist live screenshots to disk** or keep recording mic/vision on the lock screen.
- **Never add new C library or external RPM dependencies** (zero `libgtk4-layer-shell` dependency).

---

## 3. Approaches Considered

| Approach | Summary | Trade-offs | Decision |
|---|---|---|---|
| **A. Quickshell Per-Output Overlay + Rust `solar-shell live` Brain + Niri `Mod+Space` Tap/Hold** | Per-screen transparent Quickshell `PanelWindow` (`WlrLayer.Overlay` + `mask: Region` + `EdgeAurora.qml`) driven over local JSON-lines Unix socket by `solar-shell live` Rust daemon. | Porting 8 shapes + 16 expressions to QML `Canvas` (~250 lines). Zero new C/RPM deps; works identically across Noctalia, Caelestia, We10X, end4-pC; 60 FPS Material You edge aurora; full Cloud + local Ollama parity; clean Phase 2/3 hooks. | **Selected by User** |
| **B. Pure Rust GTK4 + `gtk4-layer-shell`** | Reuses `companion_avatar.rs` Cairo code directly. | `libgtk4-layer-shell` absent from Fedora 45 base rootfs & build container; adds new RPM/Cargo deps and fragile Wayland input-region & shader animation plumbing. | Rejected |
| **C. Gemini Multimodal Live WebSocket-Only Client** | Direct WebSocket audio+video to Google's `BidiGenerateContent`. | Locks out local Ollama Vision models, other cloud providers, and future Phase 3 Foundry models. Better added later as an optional transport inside Approach A. | Rejected as sole architecture |

---

## 4. Detailed Architecture (Phase 1)

### 4.1 Compositor Trigger (`niri-src`)
- **Config directives** in `niri-src/niri-config/src/lib.rs` (single source of truth for hold timing — **Engineering Call #7**):
  - `mod-space-tap-spawn "solar-shell" "omnibar"` (optional `Vec<String>`)
  - `mod-space-hold-spawn "solar-shell" "live" "--toggle"` (optional `Vec<String>`)
  - `mod-space-hold-ms 350` (optional `u64`, default `350`, clamped `150..=1500`)
- **Input state machine** in `niri-src/src/input/mod.rs`:
  - Inactive when `this.niri.is_locked()` (never triggers Live Mode on lock screen — **Engineering Call #5**) or when `shortcuts-inhibit` is active on focused surface.
  - On `Mod+Space` press (exact `Mod` modifier only — `Mod+Alt+Space` and `Mod+Shift+Space` route normally to `binds {}`):
    - Cancel `super_tap_candidate`, suppress `Space` keycode, enter `ModSpaceHoldState::Pending { key_code, timer_token }`, arm one-shot `calloop::timer::Timer` for `mod_space_hold_ms`.
  - If timer fires while `Pending`: transition to `HeldFired { key_code }` and spawn `mod_space_hold_spawn` (`solar-shell live --toggle`).
  - On `Space` or `Mod` release before timer expires: cancel timer, transition to `Idle`, spawn `mod_space_tap_spawn` (`solar-shell omnibar`).
  - On any other key press while `Pending`: cancel timer and transition to `Idle` without spawning.
  - On `Space` release while `HeldFired`: transition to `Idle` silently.
- **`Mod+Alt+Space` Emergency Stop & Safe Upgrade Migration (Engineering Call #6):**
  - Repurpose duplicate launcher bind `Mod+Alt+Space` (users retain `Mod+R` and single `Super` tap for launcher) to:
    `Mod+Alt+Space allow-inhibiting=false { spawn "solar-shell" "live" "--stop"; }`
  - `allow-inhibiting=false` guarantees the universal kill-switch works even inside shortcut-inhibiting fullscreen games (and will safely release Phase 2 `uinput` devices immediately).
  - Updated across all stock `niri.kdl` files (`etc/skel/.config/solarui/niri.kdl`, `etc/solarui/niri.kdl`, `usr/share/solarui/niri.kdl`, `solarui/data/niri.kdl`, and `we10x_profile.rs`), plus `magic_pointer_shortcut.rs` reserved-bind table.
  - `supervisor.rs::reconcile_niri_config_symlink` performs a conservative idempotent upgrade: ONLY replaces exact untouched stock `Mod+Space { spawn "solar-shell" "omnibar"; }` and `Mod+Alt+Space { spawn "solar-shell" "route" "launcher"; }` lines, never modifying custom user bindings.

### 4.2 Material You Perimeter Edge Aurora (`EdgeAurora.qml`)
- **Visual Choreography (modeled on `/home/darkmorpheus/konsept/` videos):**
  - Full-monitor click-through (`mask: Region {}`) `PanelWindow` layer rendered inside `/usr/share/quickshell/blaze-live/EdgeAurora.qml` (shared between Live Mode and Blaze AI Motion transition trigger).
  - **Dynamic Wallpaper Colors:** Rust reads the active wallpaper's `MaterialTheme` via `solar-common/src/theme.rs` (`primary`, `secondary`, `tertiary`, `primary_container`, `tertiary_container` — falling back to `studio_theme` accent palette if unavailable) and sends a `edge_aurora` event with the 4–5 hex tokens.
  - **Animation Curve (~1.6 s total, GPU-accelerated Qt6 Quick / Canvas / multi-stop gradient lobes):**
    - `0–350 ms` (*Ignition*): Warm feathered glow blooms up from the bottom edge (`bottom` depth ~68 px) and sweeps symmetrically up left & right borders (`side` depth ~34 px).
    - `350–1050 ms` (*Full Perimeter Bloom*): Smoothly wraps all 4 edges + soft rounded corners with slow counter-orbiting Material You color lobes (`primary` -> `tertiary` -> `secondary` -> `primary_container`), feathered smoothly to `0.0` alpha inward (no hard border lines!).
    - `1050–1600 ms` (*Settle*): Softly breathes and dissolves to `opacity: 0` (`visible: false`, **0% idle GPU/CPU**).
  - **Two Trigger Points (both gated by `omnibar.ai_edge_glow_animation`, default `true`):**
    1. **Live Mode Launch:** Plays automatically on the focused monitor as the character glides into view.
    2. **Blaze AI Motion Launch / Studio Expand:** `omnibar.rs` triggers a lightweight one-shot `solar-shell live --edge-pulse` (or uses the already-running overlay if Live Mode is active) so the exact same Material You perimeter aurora frames the screen when opening Blaze AI Motion!

### 4.3 Rust Brain Daemon (`solar-shell live`)
New module: `solarui/crates/solar-shell/src/live_companion.rs` + CLI subcommand `solar-shell live [--toggle|--start|--stop|--status|--edge-pulse|--send <text>]`.

1. **Lifecycle, Multi-Monitor IPC & Lock-Screen Safety (Engineering Calls #4 & #5):**
   - Runtime Unix socket `$XDG_RUNTIME_DIR/solarui/blaze-live.sock` (`0600`) + PID file (`0600`).
   - Queries `niri-ipc` (`FocusedOutput`, `FocusedWindow`) on startup and via event-stream watcher. Every spatial IPC event (`sync_profile`, `move_avatar`, `point_at`, `edge_aurora`) includes `"output": "<connector_name>"` so Quickshell's per-screen `Variants` renders strictly on the active monitor matching `grim -o <output>`.
   - **Lock-Screen & GameZone Lifecycle:** Watches session lock state (`niri-pointer-state.json` / `loginctl` / `solar-lock`); on screen lock, immediately shuts down Live Mode (closes mic, stops vision, tears down overlay). Entering Blaze GameZone (`Mod+G`) cleanly stops Live Mode on transition; holding `Super+Space` inside a game summons Read-Only Co-Pilot on demand.
   - **Session & Config Synchronization:** Live Mode writes to its own dedicated `LocalMemoryStore` session ID (preventing concurrent clobbering with Studio). Clicking `[Stüdyo]` (`open_studio`) persists the session, launches `solar-shell omnibar --studio --session <id>`, and cleanly shuts down Live Mode. Watches `config.toml` mtime every 1 s so character customization or KVKK consent revocation in Studio immediately updates or halts Live Mode.
2. **Pre-Flight KVKK Privacy Gate:**
   - Checks `ai_privacy::check_ai_request_consent(&cfg.omnibar)` BEFORE starting overlay/audio/vision.
   - If `MissingConsent` / `OutdatedConsent`: launches `solar-shell omnibar --force` to show the mandatory KVKK gate and exits cleanly.
   - If `CloudConsentRequired`: enforces local-only boundary (blocks cloud calls, informs user in bubble or routes to configured local Ollama model).
3. **3-Mode Vision Engine, Sensitive-Window Shield & dHash Self-Exclusion:**
   - Captures focused output via `/usr/bin/grim -o <output> -t jpeg -q 80 -` (stdout pipe to RAM, downscaled `<= 1280px`, zero disk temp files).
   - **Sensitive Window Guard (runs before every `grim` call):** Blocks capture and sets `sensitive_paused = true` when focused window `app_id` or `title` matches password/auth tools (`keepassxc`, `bitwarden`, `1password`, `seahorse`, `polkit`, `pinentry`, `gnome-keyring`, `gpg`), private browser titles (`private browsing`, `gizli pencere`, `incognito`, `inprivate`), or `omnibar.live_sensitive_app_blocklist`.
   - **Perceptual Diff (8x8 dHash) with Avatar/Bubble Masking:** Masks out the companion's own `(avatar_rect, bubble_rect)` normalized coordinates before computing the 64-bit dHash so dragging/animating the character never triggers false screen-change events (while keeping the character visible in OBS/Discord/screenshots per User Choice A).
   - **3 Vision Modes (switchable live via bubble `[Göz]` cycle/menu & Settings):**
     1. `event_driven` *(Default)*: Fresh frame attached when user speaks, types, or clicks `[Bak]`.
     2. `continuous_silent`: 1 Hz background capture into a 3-frame RAM ring buffer (dHash >= 5 updates buffer), zero unsolicited VLM calls; latest changed frames provide instant temporal context when user speaks/types.
     3. `continuous_proactive`: Opt-in 1 Hz watcher; when dHash >= 5 AND cooldown elapsed (default `12 s`) AND no user turn is active, dispatches a lightweight proactive VLM check with explicit `[NOOP]` silence instruction (model replies `[NOOP]` on routine scrolling/noise -> zero speech/bubble). Immediately preempted/aborted if the user speaks or sends text mid-inference.
4. **Strict Game-Only Co-Pilot Classifier (Engineering Call #3):**
   - Separate from `magic_pointer_evdev`'s generic fullscreen guard: triggers `copilot_readonly = true` **ONLY** on actual games (`steam_app_*`, `gamescope`, `wine*`, `proton*`, `lutris`, known game processes/titles — explicitly **excluding** IDEs/editors/browsers/engines like `code`, `zed`, `neovim`, `kitty`, `firefox`, `chromium`, `godot`, `unity`, `unreal`, `blender`).
   - In Co-Pilot mode: companion parks cleanly in a corner (`x=0.92, y=0.80` unless user dragged it), keeps `WlrKeyboardFocus.None` at rest (zero focus steal), restricts actions to voice/bubble + `point_at` (no workspace edits/commands), and still allows an explicit user click on the chat `TextField` to type if mic is off.
5. **Voice Pipeline & Half-Duplex Barge-In (Engineering Call #1):**
   - Reuses `voice_pipeline.rs` (`pw-record` + RMS VAD + `whisper-cli` / Gemini Audio STT + Piper Turkish TTS).
   - Uses proven half-duplex capture (pauses `pw-record` during Piper speaker playback to eliminate speaker feedback self-triggers without PipeWire AEC), paired with **instant UI/click/text barge-in** (clicking avatar/`[Mic]` or submitting text immediately increments `VOICE_SEQ` and halts Piper TTS).
   - Graceful mic-free operation: if no audio input exists or mic is off, text input in the floating bubble works identically with optional Piper TTS playback.
6. **Live Actions & Studio-Parity Coding Tools (Engineering Call #2):**
   - Provider-agnostic structured directive block `[BLAZE_LIVE_ACTIONS]{...}[/BLAZE_LIVE_ACTIONS]` (stripped cleanly before bubble display & TTS):
     - `move`: `{"x": 0.05..0.95, "y": 0.08..0.92}`
     - `point`: `{"x": 0.0..1.0, "y": 0.0..1.0, "label": "...", "duration_ms": 5000}`
     - `expression`: one of the 16 `CompanionExpression` names
   - Local Ollama & Cloud Vision models both receive identical tool/action schemas; text-only local models receive text + workspace tools with an inline note if vision is toggled on.
   - Live coding delegates to `blazeai::send_chat_completion_with_session_streaming` with Studio parity: resolves workspace from `cfg.omnibar.ai_active_project_dir` (plus explicit paths in prompt) and renders inline Approve/Reject proposal cards in the bubble for `RequireApproval` edits/commands (applying diffs directly or spawning approved commands in terminal).

### 4.4 Quickshell Overlay UI (`/usr/share/quickshell/blaze-live/`)
- Files: `shell.qml`, `AvatarCanvas.qml`, `EdgeAurora.qml`, `PointerOverlay.qml`, `OnboardingCard.qml`.
- **Per-Output `Variants { model: Quickshell.screens }`:** Only the screen matching `activeOutput` displays the character/bubble/pointer; all other screens hold `mask: Region {}` (100% click-through).
- **Dynamic `mask: Region` (`AGENTS.md` Rule #4):** Strictly unions ONLY `avatarHitbox`, open `chatBubbleBox`, and active `onboardingCard`; `EdgeAurora` and `PointerOverlay` are ALWAYS click-through.
- **Eye Gaze (Engineering Call #8):** Smoothly tracks active `point_at` targets and pointer hover within avatar/bubble, plus natural 4.2 s blink and voice-level speaking pulse.
- **First-Time 3-Step Onboarding (`OnboardingCard.qml`):** Triggered when `live_onboarding_seen == false`:
  1. **Aç / Kapat & Acil Durdurma:** `Super+Space` basılı tut -> Live aç/kapat; her zaman (oyun içi dahil) anında durdurmak için `Super+Alt+Space` (`Esc` oyunlara ayrılmıştır).
  2. **Gezinme, Yazılı & Sesli Sohbet:** Karakteri sürükle, üzerine tıklayıp metin balonu aç veya `[Mic]` ile sesli konuş.
  3. **Ekran Gözü & Gizlilik:** `[Göz]` ile 3 görme modu arasında geç (Olay-Odaklı / Sessiz İzle / Proaktif); hassas pencerelerde otomatik durur, oyunlarda salt-okunur Ko-Pilot kalır.

### 4.5 Config, Studio Settings & Packaging
- **`OmnibarConfig` (`solar-common/src/config.rs`, backwards-compatible `#[serde(default)]`):**
  - `ai_edge_glow_animation: bool` (default **`true`** — controls Material You perimeter aurora for both Blaze AI Motion and Live Mode)
  - `live_onboarding_seen: bool` (default `false`)
  - `live_vision_mode: LiveVisionMode` (`EventDriven` [default] | `ContinuousSilent` | `ContinuousProactive`)
  - `live_proactive_cooldown_sec: u64` (default `12`, clamped `5..=120`)
  - `live_sensitive_app_blocklist: Vec<String>` (merged with built-in list)
- **Studio Settings -> Live Modu section (`studio_views.rs`, Engineering Call #7):** Compact card with Material You edge-glow toggle, default Live vision mode selector, sensitive-app blocklist input, and `"Eğitimi Tekrar Göster"` button.
- **Packaging (`BlazeFedora`):**
  - Add `/usr/share/quickshell/blaze-live` to `packaging/packages.json` (`solarui-config`), `packaging/ownership-manifest.yaml` (`first-party-rpm`), and `packaging/specs/solarui-config.spec`.
  - Rebuild `niri` (`localhost/blaze-f45-niri:latest`) and `solar-shell` (`localhost/blaze-f45-rust:latest`) with `--remap-path-prefix` (zero `/home/` strings).

---

## 5. Extension Contracts for Phase 2 & Phase 3

- **Phase 2 (`LiveInputBridge` — Future):** `LiveMotorExecutor` trait defaults to `ReadOnlyCoPilotExecutor` in Phase 1; Phase 2 adds `UinputMotorExecutor` (virtual Xbox gamepad + keyboard/mouse via `/dev/uinput`) + 20–60 Hz System-1 steering controller strictly for allowlisted single-player sandbox titles (e.g., BeamNG.drive), hard-blocked on anti-cheat titles, with `Super+Alt+Space` (`allow-inhibiting=false`) immediately releasing all virtual axes/keys.
- **Phase 3 (`Blaze Model Foundry` VLA — Future):** Opt-in `(frame, goal, action_json)` episode recorder in `~/.local/share/solarui/blazeai/vla_episodes/` feeding directly into `tools/blaze-model-foundry/` Qwen-VL QLoRA fine-tuning scripts.

---

## 6. Verification Plan (Mandatory `AGENTS.md` Compliance)

1. **Unit & Config Tests:** `niri-config` tap/hold parser tests; `solar-shell` unit tests (KVKK pre-flight gate, 3 vision modes + proactive cooldown & `[NOOP]` silence + preemption, dHash avatar-rect masking, sensitive-window blocklist, strict game-only Co-Pilot classifier excluding fullscreen IDEs, `[BLAZE_LIVE_ACTIONS]` parser + TTS stripping, Material You edge-aurora palette resolution, `--toggle`/`--stop`/`--status`/`--edge-pulse` lifecycle); `niri validate` on all KDL files; `packaging/check_ownership.py`.
2. **Unbiased Security Review (`trust-reviewer`):** `REVIEW blocker=0`.
3. **Mandatory Live Dual-Firmware KVM QEMU Verification (UEFI OVMF + Legacy BIOS):**
   - Boot live ISO on BOTH UEFI OVMF and Legacy BIOS.
   - Verify unconsented `solar-shell live --toggle` blocks capture and opens KVKK gate.
   - Grant consent, verify Material You `EdgeAurora` renders with active wallpaper palette on both Blaze AI Motion entry and Live Mode launch; verify toggle-off disables it.
   - Verify first-time 3-step onboarding card above roaming character, click-through desktop behind overlay, `point_at` glowing ring + label, floating chat bubble, `Esc` only unfocuses chat input (does NOT kill Live Mode), and `Super+Alt+Space` (`--stop`) cleanly terminates Live Mode.
   - Visually inspect all captured UEFI + BIOS screenshots via `read_file`.

---

## 7. Left to the Builder
- Exact QML easing curve durations, lobe blur radii, and shadow opacities (matched visually to `/home/darkmorpheus/konsept/` Material You aurora videos and SolarUI graphite+ember aesthetic).
- Exact Unix socket framing buffer sizes and reconnect backoff between Quickshell and `solar-shell live`.
- Exact internal `calloop` timer token wiring in `niri-src/src/niri.rs` matching existing `bind_repeat_timer`.

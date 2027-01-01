# BlazeOS Annual New Year Tradition — Design Specification

**Date:** 2026-12-31
**Target Release:** Blaze SolarEvolution 5.14.x+
**Status:** Proposed for Approval

## 1. Intent & Why

While most desktop distributions compete solely on benchmark numbers or minimalism, BlazeOS is built as a living universe and companion. The **Blaze New Year Tradition** turns the turn of every year into a quiet, memorable, signature desktop moment—not a disposable one-off effect, but a modular annual anthology:

- **2027:** `A New Universe Begins.` *(Priority — full implementation in this phase)*
- **2028:** `Beyond The Horizon.` *(Registered chapter slot)*
- **2029:** `Another Dimension.` *(Registered chapter slot)*
- **2030:** `S-Stella ?!?!` *(Registered Stellarbook concept chapter slot)*

Each year owns its own visual story, particle physics, and poetic message while sharing a single reliable trigger, state, and overlay engine.

## 2. Goals, Non-Goals & Anti-Goals

### Goals
- Deliver a reusable, chapter-based New Year celebration engine inside `solar-shell` + Quickshell.
- Implement the complete **2027: A New Universe Begins** scene fusing **Living Expressive** (Material 3 Expressive 35-shape celestial stars + `Google Sans Flex` variable kinetic headline) and **Blaze Kinetic** (pure white circular dot-matrix fireworks + Blaze Ember `#E02626` core spark + `Noto Serif` editorial lines + `5x7` dot-matrix year mark).
- Respect the user's active focus: never hijack a fullscreen game or video at midnight; catch up gently on January 1st first login if the machine was off.
- Support instant on-demand preview (`solar-shell new-year --preview --year 2027`) on any day of the year without altering production "seen" state.
- Respect `PerformanceProfile::Legacy` (reduced particle density and calmer motion).

### Non-Goals
- Implementing the full visual scenes for 2028, 2029, or 2030 in this phase (only registering their metadata and scene-dispatch architecture).
- Modifying SDDM or Plymouth boot themes.
- Adding network calls or telemetry.

### Anti-Goals
- Interrupting fullscreen games/movies/presentations with a surprise forced overlay.
- Replaying the celebration repeatedly on every login after the user has already seen it for that year.
- Using hardcoded `/home/<user>` paths or emojis in UI chrome/code.
- Falling back silently to generic sans-serif fonts instead of the bundled `Noto Serif`, `Google Sans Flex` (variable), and `JetBrains Mono`.

## 3. Approaches Considered

### Approach A (Selected): Rust Orchestrator + Quickshell (Qt6 QML) Modular Scene Engine
- **Rust (`solar-shell/src/new_year.rs`):** Owns the chapter registry, date/midnight watcher, January 1st first-login check, Niri IPC fullscreen detection + deferred re-evaluation, JSON state persistence, actionable `notify-send` invitation when busy, and CLI (`solar-shell new-year ...`).
- **Quickshell (`blazeos_custom_apps/usr/share/solarui/new-year/`):** Mirrors the proven `shell_transition.rs` `WlrLayer.Overlay` architecture. `shell.qml` manages primary-only vs. synchronized multi-monitor targeting, fade-in/out, input dismissal (`Esc`/click), optional frame-time telemetry, and dynamic `Loader` dispatch into `scenes/Year2027.qml` (and future `Year2028.qml`..`Year2030.qml`).
- **Trade-offs:** Qt6.12 scenegraph supports native `font.variableAxes` for `Google Sans Flex` and zero-recompile scene modularity across years; requires QML/Canvas implementations of the curated Material 3 Expressive star subset and `5x7` dot-matrix glyph renderer, and must be empirically profiled across real GPUs (Intel UHD, NVIDIA Quadro RTX 4000) and QEMU VMs rather than assuming 60fps.

### Approach B (Rejected): Pure Rust + GTK4 LayerShell + Cairo
- Reuses Rust `expressive_art.rs` and `dot_matrix.rs` directly, but CPU-rendered fullscreen 60fps Cairo particle scenes carry higher CPU cost on laptops/4K displays and make future cinematic chapters (2028–2030) harder to iterate on.

## 4. Smart Triggering & Lifecycle

1. **Autostart Integration:** `solar-shell autostart` spawns a lightweight background New Year watcher thread (no heavy polling: sleeps until close to midnight on Dec 31, switching to 1-second precision in the final 60 seconds; on Jan 1 startup, evaluates once after a short desktop settle delay).
2. **Eligibility Rule:**
   - Current local date is **January 1** (`month == 1 && day == 1`) of a registered year that has a scene file available.
   - Year is not yet recorded in `$XDG_STATE_HOME/solarui/new-year-seen.json` (fallback `$HOME/.local/state/solarui/new-year-seen.json`).
3. **Smart Fullscreen / Game Protection (Deferred State Machine):**
   - Queries Niri IPC (`niri msg -j focused-window` / `niri msg -j windows`) to detect any active fullscreen window.
   - **Not fullscreen:** Launches the Quickshell overlay automatically and marks the year as seen.
   - **Fullscreen active at 00:00 (or first login):**
     1. Celebration enters a **deferred/pending** state (NOT marked seen yet).
     2. Sends a **one-time actionable notification** (`notify-send --action="watch=Kutlamayı İzle"`) so the user can launch the celebration whenever they want right from the notification without being interrupted.
     3. Background watcher monitors fullscreen state periodically; once fullscreen exits (after a ~3s settle grace period) and the celebration has not yet been watched or dismissed, the system **re-evaluates** and offers a gentle desktop invitation (or launches if the user opted in via notification).
     4. Once watched or explicitly dismissed, the year is recorded in `new-year-seen.json` so it never repeats or nags.
4. **Multi-Monitor Behavior:**
   - **Default (`primary`):** Plays the full celebration exclusively on the primary/focused monitor; secondary monitors keep the user's normal desktop untouched.
   - **Opt-in (`all`):** Synchronized playback across all connected monitors when enabled via `--all-monitors` or config (`new_year_all_monitors = true`), using a shared start timestamp so fireworks and text stay aligned across screens.
5. **CLI Interface (`solar-shell new-year`):**
   - `solar-shell new-year --preview [--year 2027] [--all-monitors] [--reduced-motion] [--perf-log]` — launches immediately on any date without writing to `new-year-seen.json`.
   - `solar-shell new-year --check` — evaluates the real trigger rule once (useful for testing/autostart).
   - `solar-shell new-year --list` — prints registered annual chapters and whether each year's scene is installed and seen.
6. **Dismissal & Cleanup:**
   - `Esc`, `Space`, `Enter`, or mouse click triggers a smooth `0.7s` fade-out and clean exit.
   - Scene auto-completes gracefully after the full poetic sequence (~26s total) and fades back to the user's desktop.
   - Rust launcher writes runtime state JSON under `solar_common::get_solar_runtime_dir()` and cleans up temp files on exit.

## 5. Chapter 2027 Visual & Typography Specification (`A New Universe Begins.`)

### Sky Backdrop
- **96% opaque deep cosmic obsidian** (`#050508`) with slow-breathing Living Expressive radial nebula glow (`rgba(128, 102, 204, 0.14)` lavender-indigo upper mid-sky) and a subtle warm rose/amber horizon glow near the bottom edge.
- Enters with a smooth `1.2s` fade-in over the desktop; exits with a smooth `0.8s` fade-out.

### Living Expressive Starfield (Curated Subset, Not a Shape Gallery)
- Background layer: fine low-opacity ambient star dust (majority of the sky remains calm dark cosmos so it feels like a real night sky, never a cluttered shape catalog).
- Foreground celestial stars use a **curated 5-shape subset** for 2027 (with future chapters rotating to other subsets of the 35-shape family):
  - Primary star shapes for 2027: `Soft burst`, `Sunny`, `4-leaf clover`, `Puffy diamond`, `Diamond`.
- Rendered sparingly in luminous pastel celestial tones (`#D0BCFF`, `#F2B8B5`, `#E8DEF8`, `#C8E6FF`, `#FFF3D6`), gently twinkling and rotating at varied speeds.

### Blaze Kinetic Dot-Matrix Fireworks
- Launch from the bottom horizon as crisp pure-white (`#F5F5F5`) circular dot trails.
- Burst in the upper sky into structured circular dot-matrix rings with an instant **Blaze Ember Red (`#E02626`)** core spark flash; white dot particles decelerate, drift downward under soft gravity, and fade cleanly.
- Choreography syncs launch bursts with the narrative beats (opening launch, mid-story bursts, and a gentle celebratory finale burst on the closing message).

### Three-Voice Typography Choreography
All text uses zero emoji and full Turkish glyph coverage:

1. **Voice 1 — Poetic Narrative (`Noto Serif`, Light/Regular, ~42px, wide tracking):**
   - Beat 1 (`~2.0s – 8.0s`): `"Evren bir yaşına daha girdi..."`
   - Beat 2 (`~8.8s – 15.2s`): `"Ancak sonsuzluk için yaş saymaya gerek var mı?"`
   - Beat 3 (`~16.0s – 24.5s`): `"Belki de asıl kutlama gözünün önündedir?"`
   - Each line fades in smoothly (`1.1s`) with a gentle upward float (`12px -> 0`), holds calmly, then fades out (`0.9s`).
2. **Voice 2 — Living Expressive Kinetic Punchline (`Google Sans Flex` Variable Font):**
   - Appears smoothly right beneath Beat 3 (`~17.6s – 24.5s`):
     `"Blaze ile yeni bir yıla girdin, anı yaşa!"`
   - Uses Qt 6.12 native `font.variableAxes`:
     `{ "slnt": -10, "wdth": 136.1, "wght": 1000, "ROND": 46 }` (wide, forward-leaning, expressive kinetic presence contrasting with the calm editorial serif above).
3. **Voice 3 — Blaze Kinetic Hardware Chapter Mark:**
   - `5x7` circular dot-matrix canvas (`2027`) + `JetBrains Mono` (`A NEW UNIVERSE BEGINS`, `11px`, wide tracking) anchored calmly below the closing message.
   - Subtle bottom-right whisper hint (`ESC` / `TIKLA` in low-opacity `JetBrains Mono`).

### Legacy / Reduced Motion Mode
- When `PerformanceProfile::Legacy` is active (or `--reduced-motion` is passed), star count and firework burst particle count drop by ~60%, star rotation slows/pauses, and frame interval relaxes while keeping the full visual identity and text sequence intact.

## 6. Verification & Performance Profiling Plan
- **Rust unit tests (`cargo test --locked --offline`):**
  - Chapter registry lookup (2027–2030 and unknown years).
  - Trigger eligibility & deferred fullscreen state machine (Dec 31 23:59, Jan 1 00:00, fullscreen active -> deferred -> fullscreen exit -> re-evaluation, Jan 1 already seen, Jan 2, `--preview` bypass).
  - Multi-monitor target resolution (`primary` default vs `all` opt-in).
  - State persistence round-trip (`new-year-seen.json`) in isolated temp dirs.
  - Asset directory resolution and zero hardcoded `/home/<user>` paths.
- **Real Performance & QEMU VM Verification:**
  - Built-in `--perf-log` mode records real frame delta metrics (avg ms, p95 ms, effective FPS, dropped frames) to verify smoothness empirically rather than assuming GPU speed.
  - Verify in isolated QEMU VM (minimum `4 GiB RAM / 2 vCPU` and recommended `8 GiB RAM / 4 vCPU` profiles, including `llvmpipe` / virtio-gpu auto-fallback to reduced motion) before 2027, plus real-hardware spot checks (Intel UHD integrated and NVIDIA Quadro RTX 4000).
- **Live visual verification:**
  - Launch `solar-shell new-year --preview --year 2027` in the live Wayland/Quickshell environment to verify `Google Sans Flex` variable axes, curated 5-shape Material 3 Expressive stars, Blaze Kinetic dot-matrix fireworks, primary-monitor isolation, and clean dismissal.

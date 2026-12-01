# Blaze AI Motion Agentic vNext — Design Specification

Date: 2026-12-01  
Component: `solar-shell` (`Blaze AI Motion` / `omnibar.rs`, `blazeai.rs`, `workspace_agent.rs`, `brain_store.rs`, `character_brain.rs`, `agent_stream.rs`, `studio_theme.rs`)

## 1. Intent & Goals

Upgrade **Blaze AI Motion** from a request-response chat box into a transparent, Antigravity-grade local desktop AI studio running purely in Rust + GTK4 on BlazeOS SolarEvolution 5.05.1 (Fedora 45):

1. **Strict Permission Tiers & Hard `/plan` Read-Only Lock:**
   - **Turbo:** Directly reads, writes (`[DOSYA_YAZ]`), surgically edits (`[DOSYA_DUZENLE]`), and runs safe local commands (`[KOMUT_CALISTIR]`) automatically without nagging popups (Core Safety Shield + interactive `sudo` guard remain immutable).
   - **Default (`Varsayılan`):** Automatically performs read-only inspection; outputs actionable **Run / Apply buttons** for commands and file changes so the user explicitly triggers execution.
   - **Request Review (`İnceleme İste`):** Explicitly asks user confirmation via inline **Approve / Reject** cards before running actions, including readable inspection/command/file actions.
   - **`/plan` Hard Lock:** When `/plan` is active (even in Turbo mode!), ALL file writes, edits, and command executions are strictly **DENIED** — the agent inspects read-only and outputs an approvable `[PLAN_OLUSTUR]` plan artifact without touching a single file.
2. **Interactive `/grill-me` Clarifier (User-Invoked & Model Self-Triggered):**
   - Users can invoke `/grill-me <topic>` directly, AND the model can proactively emit `[SORU_SOR: Title]...[/SORU_SOR]` (or `[GRILL_ME: ...]`) whenever user intent is ambiguous or involves important trade-offs.
   - Renders clickable multi-choice option pills (with `(Önerilen)` / `(Recommended)` highlight + custom text input `"Diğer / Özel yanıt..."`) inline in chat; submitting enriches the prompt and resumes automatically.
3. **Real-Time Streaming Chat, Collapsible Activity Timeline, Diff Viewer & Background Task Drawer:**
   - Real token-by-token streaming over SSE/NDJSON (`curl -sSN`) for Gemini (`streamGenerateContent?alt=sse`), OpenAI / OpenAI-Compatible (`stream: true`), Anthropic (`stream: true`), and Ollama (`stream: true`), with smooth live rendering and clean draft reset/rewrite when tool loops or self-corrections occur.
   - Live collapsible activity header (`"Çalışıyor... · 4sn"` -> `"12sn çalıştı · 5 adım v"`) showing real-time explored files, code searches, and executed tools as they happen.
   - Automatic file diff tracker (`+added -removed` unified diff) surfaced in a compact **`"N dosya değişti  +X -Y  > İncele"`** summary bar with an inline color-coded diff viewer.
   - Live **Background Task Runner** (`"1 görev çalışıyor"` / `"Arka Plan Görevleri"`) with a split-pane drawer showing live scrolling command stdout/stderr, Stop action, and completed task history.
4. **Unforgettable Deep Character Identity & Self-Evolving Character Brain (Option A — Automatic + Undo Badge):**
   - Dedicated per-character brain directory `~/.local/share/solarui/blazeai/brain/characters/<id>/` (`0700`/`0600`) containing:
     - `soul.md`: Detailed character identity blueprint (voice cadence, personality pillars, catchphrases, anti-drift directives, relationship style) auto-seeded for all 6 companions (`persephone`, `koz`, `solar`, `stolas`, `kivilcim`, `sis`).
     - `growth.md`: Living self-evolution memory where the character automatically records learned lessons, workflows, user habits, inside jokes, and technical insights (`[KARAKTER_OGREN: ...]` / `[YETENEK_OGREN: ...]`).
     - `skills/<slug>.md`: Character-acquired reusable playbooks/skills.
   - **Anti-Drift Identity Anchor:** Concise 2-line persona anchor reinforced near the active turn so characters never revert to generic assistant voice after long technical conversations or multi-step tool loops.
   - **Option A UX (User Selected):** Silent automatic saving + compact non-intrusive badge beneath the reply: **`"<Karakter> bunu öğrendi: <özet>"`** with a 1-click **`[Geri Al]`** button that immediately deletes the entry from `growth.md`/`skills/`.

## 2. Non-Goals & Constraints

- Zero new external Rust crates (use existing `std`, `serde`, `serde_json`, `chrono`, `async_channel`, `gtk4`, and `/usr/bin/curl`).
- Zero emojis anywhere in UI copy, specs, plans, commit messages, or logs.
- Zero `/home/<user>` developer paths in compiled binaries, source files, or checksums.
- Preserve Classic Omnibar compact layout (advanced diff/task drawers live cleanly inside Blaze AI Motion Studio without breaking Classic Omnibar).
- Mandatory live verification in BOTH **UEFI OVMF** and **Legacy BIOS** KVM QEMU with visual inspection of screenshots before completion.

## 3. Approaches Considered

1. **Monolithic extension inside `omnibar.rs` and `blazeai.rs`:** Rejected — both files already exceed 6,000–10,000 lines; adding streaming, background task registries, diff computation, and character brains inline would make maintenance and unit testing brittle.
2. **Modular Pure-Rust Core + Thin GTK4 Studio Panels (Selected):**
   - Isolate new domain logic in two focused, independently unit-tested modules: `character_brain.rs` (character `soul.md`/`growth.md`/`skills/` + anti-drift anchor + undo) and `agent_stream.rs` (SSE/NDJSON streaming parsers across all 4 providers, `LiveTurnEvent` channel, `BgTaskRegistry`, and unified diff calculator).
   - Extend `workspace_agent.rs` cleanly with `/plan` hard deny, `[DOSYA_DUZENLE]` surgical edit, and `/grill-me` / `[SORU_SOR]` parser.
   - Wire thin, reactive GTK4 panels in `omnibar.rs` + `studio_theme.rs` matching Living Flow aesthetics.

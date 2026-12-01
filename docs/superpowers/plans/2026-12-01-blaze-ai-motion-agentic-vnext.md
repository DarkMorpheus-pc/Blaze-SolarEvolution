# Blaze AI Motion Agentic vNext Implementation Plan

> **For agentic workers:** Execute task-by-task with unit tests green after every task before proceeding to the next.

**Goal:** Deliver strict `/plan` + permission modes, surgical diff edits, `/grill-me` interactive clarifier, real-time SSE/NDJSON streaming + activity timeline + background task drawer + changed-files diff viewer, and self-evolving per-character brains with undo badges in Blaze AI Motion.

**Architecture:** Extract new pure-Rust domain logic into `character_brain.rs` and `agent_stream.rs`, extend `workspace_agent.rs` and `blazeai.rs` with streaming callbacks + `/grill-me` + surgical edits + hard `/plan` lock, and wire clean reactive GTK4 panels into `omnibar.rs` and `studio_theme.rs`.

**Tech Stack:** Rust (`solar-shell`, `solar-common`), GTK4 (`gtk4 0.11`), `async-channel`, `serde_json`, `chrono`, `/usr/bin/curl` (`-sSN`).

**Spec:** `docs/superpowers/specs/2026-12-01-blaze-ai-motion-agentic-vnext-design.md`

## Global Constraints
- Zero new third-party Cargo dependencies.
- Zero emojis in UI text, code comments, specs, commits, or logs.
- Zero `/home/<user>` developer paths in sources, stripped binaries, or `.iso.sha256`.
- Full TR/EN localization via `solar_common::t`.
- Mandatory UEFI OVMF + Legacy BIOS KVM QEMU live verification with visually inspected screenshots.

## Review Focus
- `/plan` in Turbo mode: must hard-deny `WriteFile`, `EditFile`, and `RunCommand` without modifying disk or queuing silent writes.
- SSE/NDJSON stream partial chunks & non-JSON error bodies: parser must handle split UTF-8 lines, `data: [DONE]`, Gemini SSE arrays, and HTTP 400/503 error fallback without crashing.
- `[DOSYA_DUZENLE]` ambiguous or missing search block: must fail cleanly with a helpful tool error rather than corrupting the file.
- `[SORU_SOR]` / `/grill-me` malformed options: parser must strip tags cleanly and render sensible defaults without raw brackets leaking into chat prose.
- Character brain `Undo` (`Geri Al`): removing a learned entry by ID must delete only that exact bullet/skill file atomically (`0600`) without losing neighboring memories.

---

### Task 1: Deep Character Brain & Anti-Drift Anchor (`character_brain.rs`)
- Create `solarui/crates/solar-shell/src/character_brain.rs` with `CharacterBrainStore`, `CharacterLearnedBadge`, rich seeded `soul.md` blueprints for all 6 companions, `growth.md` append/dedup/undo (`remove_growth_entry`), `skills/` storage, `[KARAKTER_OGREN]` / `[YETENEK_OGREN]` extractor, and `build_character_drift_anchor`.
- Wire into `main.rs` and `blazeai.rs` (`build_system_prompt_with_brain` + turn-end anti-drift anchor + `ChatMessage::character_learnings`).
- Verify: `cargo test -p solar-shell character_brain`.

### Task 2: Permissions Tightening, Hard `/plan` Lock, `[DOSYA_DUZENLE]`, Unified Diff & `/grill-me` Parser
- Extend `workspace_agent.rs`:
  - `ParsedSlashInvocation::GrillMe(String)` + `/grill-me` in `available_slash_commands`.
  - `AgentToolCall::EditFile { path, search, replace }` + `tool_edit_file_auto` + `compute_file_diff` (`ChangedFileDiff` with `+added`, `-removed`, unified diff text).
  - `GrillQuestionCard` & `GrillQuestionItem` + `extract_grill_cards_from_reply` (`[SORU_SOR: ...]` / `[GRILL_ME: ...]`).
  - Hard `/plan` deny enforcement in `blazeai.rs` (even in Turbo) and clean `RequestReview` approval proposals.
- Verify: `cargo test -p solar-shell workspace_agent`.

### Task 3: Real SSE/NDJSON Token Streaming & Live Background Task Runner (`agent_stream.rs` + `blazeai.rs`)
- Create `solarui/crates/solar-shell/src/agent_stream.rs`:
  - `LiveTurnEvent`, `ChangedFileDiff`, `BgTaskSnapshot`, `BgTaskRegistry` (spawns tracked commands with live rolling stdout/stderr buffer and cancellation/kill support).
  - Provider streaming chunk parsers (`parse_gemini_sse_line`, `parse_openai_sse_line`, `parse_anthropic_sse_line`, `parse_ollama_ndjson_line`) + `execute_provider_http_streaming` using `curl -sSN` with automatic non-stream fallback on error.
- Add `send_chat_completion_streaming(...)` in `blazeai.rs` emitting real-time `LiveTurnEvent` status phases, streaming tokens (with tag suppression & clean draft reset on tool calls), tool step logs, changed file diffs, `/grill-me` cards, and character learning badges.
- Verify: `cargo test -p solar-shell agent_stream` and `cargo test -p solar-shell blazeai`.

### Task 4: Blaze AI Motion Studio Reactive UI (`omnibar.rs` + `studio_theme.rs`)
- Wire `send_chat_completion_streaming` into Studio chat dispatch:
  - Live streaming assistant bubble with animated `"Çalışıyor... · Nsn"` collapsible timeline (`Worked for Nsn · K adım v`) updating live as steps run and tokens stream.
  - Interactive `/grill-me` clickable option cards (radio/choice pills + custom response entry + submit button).
  - Compact `"N dosya değişti  +X -Y  > İncele"` bar + expandable color-coded unified diff reviewer.
  - Compact `"N görev çalışıyor"` / `"Arka Plan Görevleri"` pill + split-pane live task output drawer (command header, live log tail, Stop button, task history list).
  - Subtle Option-A character growth badges (`"<Karakter> bunu öğrendi: ... [Geri Al]"`) wired to `CharacterBrainStore::remove_growth_entry`.
- Add matching Living Flow CSS styles in `studio_theme.rs`.
- Verify: `cargo test -p solar-shell`, release build + strip + zero `/home/` leak check.

### Task 5: Package RPMs, Build Hybrid ISO, Live UEFI/BIOS QEMU Verification & Publish
- Bump `solarui.spec` (`5.05.1-25`) and `tests/e2e/config.py`, run `check_ownership.py`, `build-rpms.sh`, `verify-repo.sh`, `build_f45_final.sh`.
- Run live UEFI OVMF + Legacy BIOS KVM QEMU verification (`verify_qemu_motion_vnext.py`) exercising live streaming via local mock Ollama NDJSON stream, live activity timeline, `/grill-me` interactive option card, Turbo file edit + diff bar, Background Tasks drawer, and Stolas character learning badge + Undo — visually inspecting EVERY screenshot via `read_file`.
- Commit cleanly on `main`, publish signed RPMs (`gh-pages`), push `main`, and update `blazeos_release_walkthrough.md`.

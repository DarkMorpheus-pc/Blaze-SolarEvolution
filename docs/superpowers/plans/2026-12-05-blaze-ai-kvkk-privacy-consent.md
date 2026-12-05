# Blaze AI Motion & Circle to Search KVKK Privacy Consent Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task with strict TDD and QEMU verification. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a unified, backend-enforced, versioned TR/EN KVKK/Privacy & AI Liability consent gate, revoke & full local data purge controls, and always-visible Cloud/Local data-route badges across Blaze AI Motion, Classic Omnibar AI, Circle to Search, and SolarUI Settings.

**Architecture:** Persist `ai_privacy_consent_version`, `ai_privacy_consent_scope` (`None` | `LocalOnly` | `CloudAndLocal`), and `ai_privacy_consent_accepted_at` in `solar-common::OmnibarConfig`. Centralize policy evaluation, notice copy, local purge, and shared GTK4 widgets in a new `solar-shell/src/ai_privacy.rs` module, then enforce consent checks in `blazeai.rs`, `voice_pipeline.rs`, and `image_gen.rs`, and wire UI gates, badges, and settings controls in `omnibar.rs`, `studio_views.rs`, `magic_pointer_gui.rs`, `settings_gui.rs`, and `main.rs`.

**Tech Stack:** Rust (`solar-common`, `solar-shell`), GTK4, serde/TOML, `chrono`, Fedora 45 RPM (`solarui-5.05.1-30`), QEMU KVM (UEFI OVMF + Legacy BIOS).

**Spec:** `docs/superpowers/specs/2026-12-05-blaze-ai-kvkk-privacy-consent-design.md`

## Global Constraints
- `CURRENT_AI_PRIVACY_CONSENT_VERSION: u32 = 1`.
- Default `OmnibarConfig` MUST start with `ai_privacy_consent_version = 0`, `ai_privacy_consent_scope = AiPrivacyConsentScope::None`, `ai_privacy_consent_accepted_at = ""`.
- Classic Omnibar (`Super+Space`) app launcher and calculator MUST remain usable when AI consent is missing.
- Local data purge MUST delete chats/sessions, `memory.json`, `brain/memory.md`, `brain/tasks/`, `brain/knowledge/`, `brain/characters/`, `generated_images/`, `chrome-profile/`, and clipboard staging, while PRESERVING `ollama-models/`, `runtime/ollama/`, and `voice/` model caches.
- Zero hardcoded `/home/<user>` paths and zero emojis anywhere in code, docs, or commits.
- Mandatory UEFI OVMF + Legacy BIOS live QEMU verification with screenshot inspection before completion.

## Review Focus
1. **LocalOnly cloud leak paths:** Verify `LocalOnly` blocks Gemini audio STT fallback, keyless FLUX / cloud image generation, DuckDuckGo auto web research, `[WEB_OKU]`, and remote (non-loopback) Ollama / OpenAI-compatible URLs.
2. **Existing user upgrade / config backwards compatibility:** Verify old `config.toml` files without consent fields deserialize cleanly to `None` / version `0` and trigger the gate on first AI access.
3. **Outdated consent version re-prompt:** Verify `ai_privacy_consent_version = 0` or `< CURRENT` with non-`None` scope is treated as invalid/outdated and blocks AI calls until re-accepted.
4. **Symlink safety & model preservation during local purge:** Verify `purge_all_local_ai_data_in_dir` skips symlinks outside the data root and preserves `ollama-models/` and `voice/` directories.
5. **Existing BlazeAI unit test compatibility:** Ensure existing tests in `blazeai.rs` and `image_gen.rs` that intentionally test request execution explicitly opt into consent in their test fixture rather than weakening production checks.

---

### Task 1: Versioned Consent Config in `solar-common` (TDD)

**Files:**
- Modify: `solarui/crates/solar-common/src/config.rs`
- Modify: `solarui/crates/solar-common/src/lib.rs` (re-export `AiPrivacyConsentScope`, `CURRENT_AI_PRIVACY_CONSENT_VERSION`)

**Interfaces:**
- Produces:
  - `pub const CURRENT_AI_PRIVACY_CONSENT_VERSION: u32 = 1;`
  - `pub enum AiPrivacyConsentScope { None, LocalOnly, CloudAndLocal }`
  - `OmnibarConfig` fields: `ai_privacy_consent_version: u32`, `ai_privacy_consent_scope: AiPrivacyConsentScope`, `ai_privacy_consent_accepted_at: String`
  - `OmnibarConfig::has_valid_ai_consent(&self) -> bool`
  - `OmnibarConfig::allows_cloud_ai(&self) -> bool`
  - `OmnibarConfig::is_current_provider_cloud(&self) -> bool`
  - `OmnibarConfig::grant_ai_privacy_consent(&mut self, scope: AiPrivacyConsentScope, accepted_at_iso: &str)`
  - `OmnibarConfig::revoke_ai_privacy_consent(&mut self)`
  - `pub fn is_loopback_http_url(url: &str) -> bool`

- [ ] **Step 1:** Add failing unit tests in `solar-common/src/config.rs` covering defaults, legacy TOML deserialization without consent fields, `LocalOnly` vs `CloudAndLocal` permissions, loopback vs remote URL detection for Ollama and OpenAI-compatible endpoints, outdated version rejection, and revoke reset.
- [ ] **Step 2:** Run `cargo test -p solar-common` (verify RED).
- [ ] **Step 3:** Implement `AiPrivacyConsentScope`, `CURRENT_AI_PRIVACY_CONSENT_VERSION`, `OmnibarConfig` fields and methods, and re-exports in `solar-common/src/lib.rs`.
- [ ] **Step 4:** Run `cargo test -p solar-common` (verify GREEN).

### Task 2: Shared `ai_privacy.rs` Policy Engine, Purge & GTK4 UI Widgets (TDD)

**Files:**
- Create: `solarui/crates/solar-shell/src/ai_privacy.rs`
- Modify: `solarui/crates/solar-shell/src/main.rs` (`pub mod ai_privacy;` + `ai-privacy-status` CLI subcommand)

**Interfaces:**
- Consumes: `solar_common::{AiPrivacyConsentScope, CURRENT_AI_PRIVACY_CONSENT_VERSION, OmnibarConfig, SolarConfig, BlazeAiProvider}`
- Produces:
  - `pub enum AiConsentVerdict { Allowed, MissingConsent, OutdatedConsent { accepted: u32, required: u32 }, CloudConsentRequired { provider_label: String } }`
  - `pub fn check_ai_request_consent(cfg: &OmnibarConfig) -> AiConsentVerdict`
  - `pub fn ensure_ai_request_allowed(cfg: &OmnibarConfig) -> Result<(), String>`
  - `pub fn ensure_cloud_feature_allowed(cfg: &OmnibarConfig, feature_tr: &str, feature_en: &str) -> Result<(), String>`
  - `pub fn effective_gemini_stt_key(cfg: &OmnibarConfig, secrets: &BlazeAiSecrets) -> String`
  - `pub struct AiRouteBadgeInfo { pub is_cloud: bool, pub consent_missing: bool, pub short_label: String, pub detail_tooltip: String }`
  - `pub fn compute_route_badge_info(cfg: &OmnibarConfig) -> AiRouteBadgeInfo`
  - `pub fn record_ai_privacy_consent(scope: AiPrivacyConsentScope) -> Result<SolarConfig, String>`
  - `pub fn revoke_ai_privacy_consent() -> Result<SolarConfig, String>`
  - `pub struct LocalAiPurgeReport { pub removed_entries: usize, pub removed_secrets: bool }`
  - `pub fn purge_all_local_ai_data_in_dir(data_dir: &Path, store: Option<&mut LocalMemoryStore>, secrets_path: Option<&Path>) -> Result<LocalAiPurgeReport, String>`
  - `pub fn purge_all_local_ai_data(store: Option<&mut LocalMemoryStore>, include_secrets: bool) -> Result<LocalAiPurgeReport, String>`
  - `pub fn format_consent_status_line(cfg: &OmnibarConfig) -> String`
  - `pub fn format_ai_privacy_status_json() -> String`
  - `pub fn build_ai_consent_gate_panel(...) -> GtkBox`
  - `pub fn open_ai_privacy_notice_modal(parent: Option<&Window>, on_changed: Option<Rc<dyn Fn()>>)`
  - `pub fn build_route_badge_button(cfg: &OmnibarConfig) -> (Button, Label)`
  - `pub fn update_route_badge(btn: &Button, lbl: &Label, cfg: &OmnibarConfig)`

- [ ] **Step 1:** Create `ai_privacy.rs` with comprehensive unit tests first (verdicts for None/Outdated/LocalOnly/CloudAndLocal, remote Ollama URL treated as Cloud, route badge strings TR/EN, `effective_gemini_stt_key`, `purge_all_local_ai_data_in_dir` wiping chats/brain/images/chrome-profile while preserving `ollama-models` & `voice` and only deleting secrets when asked, JSON diagnostics format).
- [ ] **Step 2:** Wire `pub mod ai_privacy;` in `main.rs` and run `cargo test -p solar-shell ai_privacy` (RED -> GREEN).
- [ ] **Step 3:** Implement shared GTK4 consent gate widget, full privacy notice modal, and Cloud/Local route badge helpers.

### Task 3: Backend Defense-in-Depth Enforcement (TDD)

**Files:**
- Modify: `solarui/crates/solar-shell/src/blazeai.rs`
- Modify: `solarui/crates/solar-shell/src/image_gen.rs`
- Modify: `solarui/crates/solar-shell/src/voice_pipeline.rs`
- Modify: `solarui/crates/solar-shell/src/voice_stage.rs`

- [ ] **Step 1:** Add failing unit tests in `blazeai.rs` and `image_gen.rs` asserting:
  - `send_chat_completion` rejects unconsented `OmnibarConfig::default()`.
  - `send_chat_completion` rejects Cloud provider when scope is `LocalOnly`.
  - `should_auto_web_research` returns `false` when scope is `LocalOnly` or `None`.
  - `generate_studio_image` rejects unconsented config and never invokes cloud/FreeFlux fallback when scope is `LocalOnly`.
- [ ] **Step 2:** Run targeted tests (verify RED).
- [ ] **Step 3:** Enforce `ensure_ai_request_allowed` and `LocalOnly` cloud-suppression in `blazeai.rs`, `image_gen.rs`, `voice_pipeline.rs`, and `voice_stage.rs`; update existing positive test fixtures in `blazeai.rs` to explicitly grant test consent.
- [ ] **Step 4:** Run full `cargo test` across workspace (verify GREEN).

### Task 4: Blaze AI Motion, Classic Omnibar & Studio Settings Integration

**Files:**
- Modify: `solarui/crates/solar-shell/src/omnibar.rs`
- Modify: `solarui/crates/solar-shell/src/studio_views.rs`

- [ ] **Step 1:** Add Cloud/Local route badge styling (`.ai-route-badge-cloud`, `.ai-route-badge-local`, `.ai-route-badge-locked`, `.ai-consent-card`) to `omnibar.rs` CSS.
- [ ] **Step 2:** Wire shared consent gate overlay in Studio mode (full canvas) and inside `left_pane` in Classic Omnibar mode (keeping App Launcher open), plus pre-submit guard for chat, voice, and image generation.
- [ ] **Step 3:** Add clickable Cloud/Local route badges to Studio topbar (`studio_topbar_mid`) and Classic Omnibar AI header (`sub_model_row`), kept live whenever provider/model/consent changes.
- [ ] **Step 4:** Add `"privacy"` (`Gizlilik & KVKK` / `Privacy & KVKK`) tab in `open_studio_settings_modal` (`studio_views.rs`) with live route summary, versioned consent record, View Notice modal button, Switch to Local-Only / Upgrade to Cloud button, Revoke Consent button, Full Local AI Data Purge button, and separate Delete API Keys button; register in Command Palette (`Ctrl+K`) and Gear Popover (`omnibar.rs`).
- [ ] **Step 5:** Update `clear_all_btn` in `omnibar.rs` and `clear_mem_btn` in `studio_views.rs` to invoke `purge_all_local_ai_data`.

### Task 5: Circle to Search & SolarUI Settings Integration

**Files:**
- Modify: `solarui/crates/solar-shell/src/magic_pointer_gui.rs`
- Modify: `solarui/crates/solar-shell/src/settings_gui.rs`

- [ ] **Step 1:** Add `.mp-route-badge-cloud` / `.mp-route-badge-local` / `.mp-route-badge-locked` and consent card CSS to `magic_pointer_gui.rs`.
- [ ] **Step 2:** Show the shared consent gate centered in `magic_pointer_gui.rs` whenever `!cfg.has_valid_ai_consent()`, add the live clickable Cloud/Local route badge to `selector_row`, and prompt upgrade if `LocalOnly` tries to send to a Cloud provider.
- [ ] **Step 3:** Add **Blaze AI Gizlilik ve KVKK Onayi** card in `settings_gui.rs` (`build_magic_pointer_tab`) with live consent/route status, View Notice modal, Revoke Consent, and Full Local AI Data Wipe.

### Task 6: Full Test Suite, Audit, RPM (`solarui-5.05.1-30`), Final ISO & Live UEFI + BIOS QEMU Verification

**Files:**
- Modify: `packaging/specs/solarui.spec` (`Release: 30%{?dist}`)
- Modify: `blazeos_custom_apps/usr/bin/solar-shell` & `solar-settings` (rebuilt stripped binaries)
- Update: `Blaze-SolarEvolution-5.05.1-RC-x86_64.iso` & `.iso.sha256`

- [ ] **Step 1:** Run full `cargo test` in privileged Fedora 45 build container (all `solar-common` + `solar-shell` tests PASS, zero warnings/errors, zero `/home/<user>` strings in stripped binaries).
- [ ] **Step 2:** Run `trust-reviewer` subagent read-only audit on changed files and address any blockers.
- [ ] **Step 3:** Bump `solarui.spec` to Release `30`, rebuild signed RPMs, verify with `./packaging/verify-repo.sh`.
- [ ] **Step 4:** Build final ISO (`SKIP_CARGO_BUILD=1 SKIP_RPM_BUILD=1 ./build_f45_final.sh`) and verify `checkisomd5` + relative `.iso.sha256`.
- [ ] **Step 5:** Boot final ISO in live KVM QEMU in BOTH **UEFI OVMF** and **Legacy BIOS** modes: verify `solar-shell ai-privacy-status`, visual screenshots of Consent Gate in Blaze AI Motion & Circle to Search, Cloud/Local badge after accepting, Studio Settings Privacy & KVKK tab, SolarUI Settings Privacy card, Revoke + Local Purge working end-to-end.
- [ ] **Step 6:** Commit, push `main`, publish signed RPM repo to `gh-pages`, verify `channel.json`, and update walkthrough artifact.

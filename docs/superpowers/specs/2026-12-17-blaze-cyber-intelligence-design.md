# Blaze Cyber Intelligence & Multi-LoRA Security Audit Engine — Design Specification

Date: 2026-12-17
Target Platform: BlazeOS SolarEvolution `5.10.x` (Fedora 45, Rust/GTK4 `solar-common` + `solar-shell`, standalone `/usr/libexec/blaze-cyber-qemu-bridge`, Python `tools/blaze-model-foundry/cyber`)
Status: Ready for Final Approval (Builder-Check Reviewed & Updated)

---

## 1. Intent & The Why

During everyday BlazeOS development, Blaze AI Motion (specifically `Stolas` reading `sysdebug.rs` output) surfaced real OS anomalies (`GEN-001`, `BOOT-001`, `PKG-001`, `SES-002`). However, ad-hoc chat inspection lacks structured vulnerability auditing, cross-verification, live reproduction, and false-positive discipline.

The goal is to elevate Blaze AI Motion into a **local, multi-model cybersecurity auditing engine** dedicated to auditing **BlazeOS source code, packaging, and isolated QEMU ISO / installed `.qcow2` images** professionally — delivering the structured depth of frontier cyber-audit workflows on local consumer hardware (`8 GB VRAM` / `62 GB RAM`), without hallucinating vulnerabilities, leaking source code to cloud LLMs, or putting the host OS at risk.

### Authorized Scope Boundary
This system is strictly designed for **defensive and authorized self-auditing** of BlazeOS repositories, BlazeOS ISO / `.qcow2` QEMU VMs, and explicitly approved read-only local diagnostics. It explicitly excludes unauthorized external targets, malware/exploit weaponization, and safety-guardrail removal ("abliteration").

---

## 2. Goals, Non-Goals, and Anti-Goals

### Goals
1. **Settings-Only Cyber Mode Gate:** Cyber Security Mode can **only** be enabled or disabled from Blaze AI Motion Settings (dedicated `cyber` settings tab), never via a casual chat toggle or Classic Omnibar.
2. **Exclusive 3-Character Cyber Roster:** Only **Persephone**, **Stolas**, and **Köz** support Cyber Security Mode (`CompanionCharacter::supports_cyber_mode()`). While Cyber Mode is active, `Solar`, `Kıvılcım`, and `Sis` are locked across Blaze AI Motion Studio character/group/customizer pickers, and any ineligible active speaker automatically switches to `Persephone` (saving and restoring the previous character when Cyber Mode is turned off).
3. **Explicit Non-Chatbot Mode Banner:** Whenever Cyber Mode is active, Blaze AI Motion Studio renders a persistent, high-contrast warning banner above the workspace chat timeline:
   - TR: `"Şu an chatbot modunda değilsiniz — Blaze Siber Güvenlik Denetim Motoru aktif"`
   - EN: `"You are not in chatbot mode — Blaze Cyber Security Audit Engine active"`
   - Users still converse naturally, while underneath every turn runs through the deep multi-layer audit pipeline (Scope Clarification -> Planning -> Multi-LoRA Specialists -> Deterministic Tools/QEMU -> Rust Evidence Gate -> Final Synthesis).
4. **Hardware-Matched Multi-Model Architecture (Approach A + `llama-server` Router Mode):**
   - **Top Orchestrator (`CyberCore 4–6B`):** `Qwen/Qwen3-4B` or `Qwen/Qwen3.5-4B` (Apache-2.0, Q4_K_M ~2.6–3.2 GB VRAM; `<think>...</think>` hybrid reasoning enabled) plans audits, dispatches specialists, resolves contradictions, and delivers verified reports.
   - **Shared Specialist Base (`1.7B–2B`) + 4 Hot-Swap GGUF LoRA Adapters:** Single `1.7B–2B` base (`Qwen/Qwen3-1.7B`, `Qwen/Qwen3.5-2B`, or `Qwen/Qwen2.5-Coder-1.5B-Instruct`, Apache-2.0, Q4_K_M ~1.1–1.3 GB VRAM) stays warm in VRAM alongside `CyberCore 4B` (~4.5–5.5 GB combined VRAM on `8 GB` GPUs) via `llama-server` **Router Mode** (`--models-preset`, `--models-max 2`, `--lora-init-without-apply`), swapping 4 adapters in milliseconds:
     - `cyber_sast.gguf` (`sast_code`): Static code/config audit (Rust, QML, Bash, RPM `.spec`, PAM/Polkit/SELinux).
     - `cyber_vm_probe.gguf` (`vm_probe`): Live headless QEMU BlazeOS guest inspection (fixed catalog of QGA probes: PAM/SELinux, Polkit, D-Bus, SUID/SGID, systemd, BERP/GRUB, Btrfs, zombie processes, Lynis/OpenSCAP).
     - `cyber_cve_web.gguf` (`cve_web`): **CaMeL-quarantined**, zero-tool read-only threat-intel & CVE correlation (SBOM/Grype/Cargo/RPM versions against OSV.dev, NVD, RustSec, Fedora Bodhi/Bugzilla, MITRE CWE, GitHub Security Advisories, sanitized read-only web search).
     - `cyber_verifier.gguf` (`repro_verifier`): Independent verification & approval-gated PoC reproduction inside offline disposable QEMU snapshots to classify `confirmed`, `hypothesis`, or `false_positive`.
5. **Pure-JSON GBNF Specialists + Deterministic Rust Evidence Gate:**
   - All 4 specialists emit **pure schema-constrained JSON** (`response_format: { type: "json_schema", strict: true }` -> native GBNF logit masking) with a concise `"brief_reasoning"` string field inside JSON (avoiding `<think>` / token-0 `{` conflicts).
   - A deterministic Rust `EvidenceGate` verifies that every cited `evidence[].artifact_id` matches a real SHA-256-hashed tool/QEMU/advisory artifact captured in the current session. Unbacked claims are automatically downgraded to `hypothesis` before CyberCore synthesis or UI rendering.
6. **Zero-VRAM-Impact Dual-Mode Headless QEMU + Standalone Packaging:**
   - **Layer 1 (Host Static & Read-Only):** Source code, `git diff`, SBOM/Grype, Clippy, Semgrep, ShellCheck, plus optional user-permitted read-only `sysdebug.rs` probes (fixed-argv, zero `sh -c`, mandatory secret redaction).
   - **Layer 2 (Standalone `/usr/libexec/blaze-cyber-qemu-bridge`):** Packaged inside `solarui.spec` with zero dependency on `tests/e2e/harness/`. Supports **Dual Mode**: (a) **Live ISO** (`-cdrom`, `-display none`, `-vga virtio`, `0 MB VRAM`) and (b) **Installed Golden `.qcow2` Disk** (CoW backing overlays + per-VM `OVMF_VARS.qcow2` for UEFI `savevm`/`loadvm` rollback, enabling full BERP/GRUB/Btrfs audits).
7. **Local-Only LLM Privacy + CaMeL Web Isolation + GRPO Replay Flywheel:**
   - Cyber Mode strictly forbids sending source code, `sysdebug`, or QEMU outputs to Cloud LLMs (loopback local inference only).
   - Read-only web/CVE intelligence runs via an independent Cyber Settings consent toggle through the tool-less **CaMeL Quarantined LLM (`lora_cve_web`)**.
   - Anonymized, secret-redacted audit traces (`traces.jsonl`) feed `tools/blaze-model-foundry/cyber/` RLVR GRPO training.

### Non-Goals
- Pretraining foundation models from scratch.
- Loading 50B MoE models into 8 GB VRAM.
- Packaging `llama.cpp` or `edk2-ovmf` into the BlazeOS Live ISO (`edk2-ovmf` remains excluded per `FORBIDDEN_LIVE_RPMS`).
- Implementing the General "Ask-First" Builder Mode (HTML/Web/Math/Vision) inside Phase 1–2 (Phase 3 extension hooks are preserved in `ModelScheduler`, `SessionStateStore`, and `[SORU_SOR]`).
- Adding new external Rust crates to `solarui` (reuse `std`, `serde`, `serde_json`, `chrono`, `async_channel`, `gtk4`, `/usr/bin/curl`, `std::os::unix::net::UnixStream`).
- Executing live rented-GPU training runs during Phase 2 code delivery (Phase 2 delivers runnable, unit-tested scripts, schemas, fixtures, benchmark harness, and a rented-GPU runbook).
- Supporting external/unauthorized network targets or offensive exploit generation.

### Anti-Goals (Failure Conditions)
- Reporting any finding as `CONFIRMED` without a session-verified `EvidenceVault` artifact.
- Allowing untrusted web HTML/text to reach an LLM turn that possesses local shell, file-write, or QEMU execution tags (OWASP LLM01 indirect prompt injection).
- Sending repo source code, `sysdebug` diagnostics, or QEMU outputs to external Cloud LLMs while Cyber Mode is enabled.
- Auto-modifying host files or executing host repairs in Cyber Mode even when `AgentPermissionMode` is `Auto` or `Turbo`.
- Triggering VRAM OOM or reload thrashing on `8 GB VRAM` GPUs during standard Cyber Mode turns.
- Leaking Cyber Mode banners/character locks into normal chatbot mode, Classic Omnibar, Live Companion, Magic Pointer, or System Settings.
- Embedding `/home/<user>` developer paths, secrets (`.blaze-signing`, `blazeai_secrets.json`, `.ssh`, `.gnupg`), or emojis anywhere in source, UI, specs, or artifacts.

---

## 3. Approaches Considered

| Approach | Summary | Tradeoffs | Verdict |
|---|---|---|---|
| **Approach A: 4–6B CyberCore + Single 1.7B Base + 4 Hot-Swap Multi-LoRA Adapters (`llama-server` Router Mode)** | Keep `4B` orchestrator (~3 GB) + `1.7B` base (~1.2 GB) resident together in 8 GB VRAM via Router Mode (`--models-max 2`); hot-swap 4 GGUF LoRAs per request (`--lora-init-without-apply`) with GBNF JSON schema decoding; degrade cleanly to local single-model fallback if LoRAs are not yet installed. | 1.7B specialists rely on narrow LoRA specialization + deterministic tools + Rust Evidence Gate rather than solo deep reasoning. | **Selected** — fits 8 GB RTX 4000 with zero reload thrashing, leverages native `llama-server` Router Mode `/models/load` & `/models/unload`, and builds directly on existing `subagent_router.rs` + `4_export_gguf_and_ollama.py`. |
| **Approach B: Heterogeneous Multi-Family GGUF Swarm** | Separate standalone GGUF checkpoints per role (Qwen-Coder, DeepSeek-R1-Distill, GLM-Edge, SmolLM, MiMo-7B) loaded sequentially. | Cannot hold all models concurrently in 8 GB VRAM; high swap latency; 4–5 chat templates, tokenizers, and training stacks to maintain. | Rejected for primary runtime (retained only for Phase 2 teacher distillation and comparative benchmarking). |
| **Approach C: Single 7–8B Multi-Role Model** | One 7–8B fine-tuned security model cycled sequentially across 4 system prompts. | Higher solo reasoning depth, but abandons lightweight modular specialist architecture and leaves less VRAM headroom on 8 GB GPUs. | Rejected as primary design; supported seamlessly via `SingleModelFallback` execution profile. |

---

## 4. Two-Phase Delivery Structure

- **Phase 1 — Blaze AI Motion Cyber Mode, Shared Scheduler & Standalone QEMU Bridge** (Rust/GTK4 in `solar-common` + `solar-shell`, standalone stdlib-Python `/usr/libexec/blaze-cyber-qemu-bridge` packaged in `solarui.spec`). Immediately functional on day 1 via local `SingleModelFallback`, and hot-swap ready for Phase 2 weights.
- **Phase 2 — Blaze Cyber Model Foundry** (Python/Unsloth in `tools/blaze-model-foundry/cyber/`). Delivers runnable, unit-tested scripts, JSON/GBNF schemas, CleanVul/PrimeVul + BlazeOS offline fixture builders, QLoRA SFT trainer, pre-computed-label RLVR GRPO trainer, `llama-server` Router Mode bundle exporter, CyberSecEval-aligned benchmark suite, and rented-GPU execution runbook.
- **Phase 3 (Future Hook — Out of Scope Here):** General "Ask-First" Modular Builder Mode (HTML/Web/Math/Vision) reusing `ModelScheduler`, `SessionStateStore`, `[SORU_SOR]` GTK4 cards, and `DeterministicValidator`.

---

## 5. Phase 1 Architecture — Blaze AI Motion Runtime, UI & Standalone QEMU Bridge

### 5.1 Configuration & Roster Constraints (`solar-common/src/config.rs`)

1. **Character Eligibility Helper:**
   - `CompanionCharacter::supports_cyber_mode(&self) -> bool`: `Persephone | Stolas | Koz => true`, all others `false`.
   - `CompanionCharacter::CYBER_ELIGIBLE: [CompanionCharacter; 3] = [Persephone, Stolas, Koz]`.

2. **Per-Role Endpoint Support `[Engineering Call]`:**
   - Add `#[serde(default)] pub base_url: String` to `SubagentRoleBinding` so Ollama (`http://127.0.0.1:11434`) and `llama-server` Router Mode (`http://127.0.0.1:8081/v1`) can operate side-by-side without clobbering `OmnibarConfig::ai_custom_base_url`.

3. **New Config Types under `OmnibarConfig` (`#[serde(default)]` for backwards compatibility):**
   - `CyberTargetScope`:
     - `QemuAndRepoOnly` (default): Static repo/SAST/SBOM/diff analysis + isolated headless QEMU VM probes. Zero host commands.
     - `QemuRepoAndHostReadOnly`: Adds existing fixed-argv read-only `sysdebug.rs` host diagnostics (`Generations`, `BootState`, `FailedUnits`, `SelinuxAvc`, `SecuritySentinel`, `NiriState`). Strictly forbids any mutating/active probe on host.
   - `CyberQemuTargetMode` `[User Decision]`:
     - `LiveIso`: Boots `qemu_iso_path` (`-cdrom`, tmpfs rootfs) for live-session PAM/SELinux, Polkit, SUID, Niri, and `liveinst` audits.
     - `InstalledGoldenDisk`: Boots ephemeral CoW overlay over `qemu_golden_disk_path` + per-VM `OVMF_VARS.qcow2` for installed-system BERP (`GEN-001`), `/etc/grub.d/09_berp` (`PKG-001`), Btrfs snapshot, and post-install hardening audits with `savevm`/`loadvm` rollback.
   - `CyberExecutionProfile`:
     - `HotDualVram8Gb` (default): `llama-server` Router Mode (`--models-max 2`) keeping `CyberCore 4B` + `Specialist Base 1.7B` (+ 4 LoRAs) warm simultaneously in 8 GB VRAM.
     - `SequentialColdSwap`: Uses Router Mode `POST /models/unload` (or Ollama `keep_alive: "0"`) to evict idle heavy slots before loading `>= 6B` models.
     - `SingleModelFallback`: Runs the full Cyber pipeline, JSON schema, tools, QEMU bridge, and Evidence Gate on the active **local** model without requiring a second server.
   - `CyberSecurityConfig`:
     - `enabled: bool` (default `false`; mutated **only** from Blaze AI Motion Settings `cyber` tab)
     - `previous_non_cyber_character: Option<CompanionCharacter>` (saved on enable if active character is ineligible; restored on disable)
     - `target_scope: CyberTargetScope`
     - `execution_profile: CyberExecutionProfile`
     - `qemu_target_mode: CyberQemuTargetMode` (default `LiveIso`)
     - `qemu_iso_path: String` (empty = runtime auto-discovery via `$BLAZE_E2E_ISO` or active workspace `Blaze-SolarEvolution-5-x86_64.iso`, zero hardcoded `/home/<user>` paths)
     - `qemu_golden_disk_path: String` (optional pre-installed BlazeOS Btrfs `.qcow2` base image)
     - `qemu_golden_ovmf_vars_path: String` (optional matching `OVMF_VARS.fd` or `OVMF_VARS.qcow2`; auto-converted to per-VM `OVMF_VARS.qcow2`)
     - `qemu_memory_mb: u32` (default `3072`, clamped `2048..=8192`)
     - `qemu_firmware: String` (default `"uefi"`, supports `"uefi"` | `"bios"`)
     - `qemu_idle_timeout_secs: u64` (default `900`)
     - `web_intel_enabled: bool` (default `true`, independent CaMeL-quarantined read-only web/CVE consent switch)
     - `trace_flywheel_enabled: bool` (default `true`, redacted local GRPO trace capture)
     - `llama_server_preset_path: String` (optional imported `cyber_models.ini` from `blaze_cyber_manifest.json`)
     - `orchestrator: SubagentRoleBinding` (local loopback only)
     - `specialist_base: SubagentRoleBinding` (local loopback `llama-server` Router Mode endpoint, e.g. `http://127.0.0.1:8081/v1`)
     - `lora_sast: SubagentRoleBinding` (default adapter `"cyber_sast.gguf"`)
     - `lora_vm_probe: SubagentRoleBinding` (default adapter `"cyber_vm_probe.gguf"`)
     - `lora_cve_web: SubagentRoleBinding` (default adapter `"cyber_cve_web.gguf"`)
     - `lora_verifier: SubagentRoleBinding` (default adapter `"cyber_verifier.gguf"`)

### 5.2 Three-Character Cyber Persona Roles & Surface Scoping

| Character | Cyber Mode Role | Primary Pipeline Ownership |
|---|---|---|
| **Persephone** | Lead Cyber Architect & Coordinator | Scope clarification (`[SORU_SOR]`), threat modeling, OS/Btrfs/GRUB/BERP/SELinux/PAM invariants, cross-specialist conflict resolution, final verified report. |
| **Stolas** | Deep Static Code & CVE/Threat Analyst | Rust (`solarui/crates/`, `niri-src/`), QML, Bash, RPM `.spec` vulnerability analysis, CaMeL-isolated NVD/OSV/RustSec/Fedora Advisory correlation, surgical patch proposals. |
| **Köz** | Adversarial QEMU Red-Team QA & Verifier | Headless QEMU fixed probes, privilege-boundary/Polkit/D-Bus/SUID/systemd checks, approval-gated PoC reproduction in offline disposable snapshots, false-positive elimination. |

- **Surface Isolation `[Engineering Call]`:**
  - Cyber Mode, its warning banner, its local-only LLM lock, and its 3-character restriction apply strictly to **Blaze AI Motion Studio** (`omnibar.rs` Studio workspace, `build_studio_character_popover`, `build_group_participant_popover`, Studio-opened `companion_avatar.rs` Customizer popover, and Studio Group Chat).
  - **Studio Group Chat Integration `[Engineering Call]`:** When `cyber_security.enabled == true` and Studio Group Chat has `>= 2` eligible participants (filtered to `Persephone`, `Stolas`, `Köz`), messages dispatch through the deterministic **3-character Cyber Squad pipeline** (Persephone plans -> Stolas audits static/CVE -> Köz probes/verifies in QEMU -> Persephone synthesizes) rather than unstructured `send_group_participant_turn` chatter.
  - **Untouched Surfaces:** Classic Omnibar, Live Companion, Magic Pointer / Circle to Search, and System Settings (`settings_gui.rs`) remain untouched.
- **Hard Host-Mutation Approval Override `[Engineering Call]`:**
  - While `cyber_security.enabled == true`, `blazeai.rs` / `workspace_agent.rs` **hard-overrides `AgentPermissionMode::Auto` and `Turbo`** for all host-mutating actions (`[DOSYA_YAZ]`, `[DOSYA_DUZENLE]`, `[KOMUT_CALISTIR]`, `SysRepairProposal`), forcing explicit user confirmation via GTK4 approval cards before any host file edit or repair command executes.

### 5.3 Shared Model Scheduler, `llama-server` Router Mode & Two-Tier VRAM Lifecycle

All new Cyber domain logic is isolated in focused Rust modules under `solarui/crates/solar-shell/src/`:
- `cyber_engine.rs`: Canonical `CyberFinding` / `EvidenceVault` / `EvidenceGate`, pipeline orchestrator, JSON Schema payload builder, local-only egress validator, trace flywheel writer.
- `cyber_tools.rs`: Fixed-argv static scanners (`git diff`, `cargo audit`, `cargo clippy`, `semgrep`, `shellcheck`, `grype`), standalone QEMU bridge client, and CaMeL-quarantined `cyber_web_intel` proxy.
- `subagent_router.rs` (extended): Upgrades `sequential_vram_guard` into a reusable `ModelScheduler` tracking slot states (`Unloaded`, `Loading`, `Resident`, `Running`, `Evicting`) plus `SessionStateStore` (`~/.local/share/solarui/blazeai/brain/sessions/<session_id>_state.json`, `0600`) tracking `confirmed` / `unknown` / `suggested` requirements across turns.

**`llama-server` Integration Model `[Engineering Call]`:**
- `solar-shell` treats `llama-server` as a **loopback HTTP Router Mode daemon** (`127.0.0.1`) rather than bundling `llama.cpp` in `solarui.spec`:
  - Supports **1-click import** of `blaze_cyber_manifest.json` in Settings, which writes `llama_server_preset_path`, `specialist_base.base_url`, and the 4 LoRA adapter filenames into config.
  - Resolves dynamic LoRA integer IDs at runtime via `GET <specialist_base>/lora-adapters` so adapter index ordering never silently drifts.
  - If `llama-server` is detected on `$PATH` and a preset is configured, Settings exposes a convenience **"Start / Stop Local `llama-server`"** control (managed child process with clean exit on app shutdown). If started externally (e.g. via `llama-server-cyber.sh`), `solar-shell` connects over HTTP without taking ownership of the external process.
  - Under `HotDualVram8Gb`, Router Mode (`models-max = 2`, `--lora-init-without-apply`) holds `CyberCore 4B` (~2.6–3.2 GB) and `Specialist Base 1.7B` (~1.1 GB) + 4 LoRAs concurrently in `8 GB VRAM` (~4.5–5.5 GB total) with **0 ms reload latency**.
  - Under `SequentialColdSwap`, `ModelScheduler` calls Router Mode `POST /models/unload` (or Ollama `keep_alive: "0"`) to free VRAM deterministically before loading heavy `>= 6B` slots.
  - Only specialists relevant to the request execute (e.g. a pure source-code audit runs `sast_code` + `cve_web` without booting QEMU).

### 5.4 Pure-JSON Specialist Contract, GBNF Decoding & Rust Evidence Gate

**Specialist vs. Orchestrator Output Format `[Engineering Call]`:**
- **4x `1.7B` Specialists (`sast_code`, `vm_probe`, `cve_web`, `repro_verifier`):** Always decoded as **Pure JSON Only** via `response_format: { "type": "json_schema", "strict": true }` on `llama-server` (auto-compiled to GBNF logit masks) and `format: <schema>` on Ollama. A concise `"brief_reasoning"` string (<= 400 chars) appears as the **first JSON property** before `"findings"`, preserving structured chain-of-thought without conflicting with token-0 `{` enforcement and keeping full compatibility across `Qwen3-1.7B`, `Qwen3.5-2B`, and `Qwen2.5-Coder-1.5B-Instruct`.
- **`CyberCore 4–6B` Orchestrator:** Uses `<think>...</think>` hybrid reasoning for cross-finding correlation, contradiction analysis, and final conversational report generation.

**Canonical `CyberSpecialistOutput` Schema:**
```json
{
  "specialist": "sast_code",
  "brief_reasoning": "Checked command execution wrappers in agent_tools.rs against art_0003.",
  "scope_summary": "Audited solarui/crates/solar-shell/src/agent_tools.rs",
  "findings": [
    {
      "finding_id": "BLZ-SAST-001",
      "category": "shell_injection",
      "severity": "high",
      "verification_status": "confirmed",
      "confidence": 0.88,
      "title": "Unquoted command argument in helper wrapper",
      "affected_target": "solarui/crates/solar-shell/src/agent_tools.rs:620",
      "evidence": [
        {
          "artifact_id": "art_0003",
          "kind": "source_excerpt",
          "sha256_prefix": "9f86d081884c",
          "excerpt": "Command::new(...)"
        }
      ],
      "reproduction_steps": [
        "Verify argument quoting in unit test harness"
      ],
      "proposed_vm_poc": null,
      "contradictions": [],
      "recommended_fix": "Pass arguments via fixed argv slice instead of shell string."
    }
  ]
}
```
*(When `repro_verifier` proposes a novel verification script for an offline disposable QEMU VM, `proposed_vm_poc` carries `{ "language": "sh" | "python3", "script": "...", "expected_signal": "...", "timeout_secs": 30 }` and triggers an inline GTK4 Approval Card before execution.)*

**Deterministic Rust `EvidenceGate` Invariants:**
1. Every tool/SAST/diff/QEMU/sysdebug/CVE-API invocation registers a redacted `EvidenceArtifact { artifact_id, kind, sha256, raw_redacted_text, source_cmd }` in the turn's `EvidenceVault`.
2. `EvidenceGate::validate()` enforces deterministically in Rust:
   - Every `evidence[].artifact_id` exists in `EvidenceVault`.
   - `sha256_prefix` matches the artifact's SHA-256 prefix (>= 8 hex chars) OR normalized `excerpt` appears verbatim inside the vaulted artifact text.
   - `verification_status == "confirmed"` requires at least one valid artifact (and for runtime/VM vulnerabilities, a `qemu_qga_stdout` or deterministic scanner artifact).
   - Failing findings are forcibly downgraded to `verification_status = "hypothesis"`, `confidence` capped at `<= 0.45`, with audit note `"evidence_gate: unverified_evidence_downgraded"`.
3. **Contradiction Preservation:** If `repro_verifier` produces a valid QEMU artifact marking `finding_id` as `false_positive`, `EvidenceGate` preserves both artifacts and flags the contradiction explicitly for `CyberCore` rather than relying on majority voting.

### 5.5 Standalone Dual-Mode Headless QEMU Bridge (`/usr/libexec/blaze-cyber-qemu-bridge`) `[User Decisions]`

#### Hardware Impact (Verified on Target Host)
- **Host Baseline:** `NVIDIA Quadro RTX 4000 (8 GB VRAM)` + `62 GiB RAM` (~53–58 GiB free).
- **QEMU VRAM Usage:** **`0 MB`** (`-display none -vga virtio`, software framebuffer, zero host GPU allocation).
- **QEMU RAM Usage:** `3072–4096 MB` (~5–6% of host RAM) with `/dev/kvm -enable-kvm -cpu host`.

#### Standalone Packaging & Decoupling
- Installed at `/usr/libexec/blaze-cyber-qemu-bridge` via `packaging/specs/solarui.spec` and registered in `packaging/ownership-manifest.yaml`.
- Written in **stdlib-only Python 3** with **zero import dependency on `tests/e2e/harness/`** (includes its own compact QMP + QGA Unix-socket JSON client).
- Degrades gracefully when `qemu-system-x86_64` or `edk2-ovmf` is absent on an installed machine (reports clear capability status in Settings and continues in static/read-only mode without pulling `edk2-ovmf` into the Live ISO).
- Auto-detects `BlazeFedora` repo context (`git diff`, `solarevolution-evaluation/security/03_security_findings_fedora45.json`) when `ai_active_project_dir` points to a BlazeFedora checkout; operates generically on any repo or installed BlazeOS system otherwise.

#### Dual-Mode VM & UEFI Snapshot Lifecycle
1. **Live ISO Mode (`LiveIso`):**
   - Boots `qemu_iso_path` via `-cdrom` (guest rootfs in tmpfs).
   - Under UEFI, copies `OVMF_VARS.4m.fd` to a per-VM temp `OVMF_VARS.qcow2` (`qemu-img convert -f raw -O qcow2`) alongside a small ephemeral scratch `qcow2` state disk so internal `savevm`/`loadvm` works cleanly (or falls back to fast VM reboot if internal snapshots are unavailable).
   - Ideal for: `sddm-autologin` PAM/SELinux (`unconfined_t` vs `xdm_t`), Polkit/D-Bus, SUID/SGID, Niri session/zombie processes, open sockets, `rpm -qa`.
2. **Installed Golden Disk Mode (`InstalledGoldenDisk`):**
   - Never writes to the user's golden `.qcow2` image. On `start`, creates an ephemeral Copy-on-Write overlay (`qemu-img create -f qcow2 -F qcow2 -b <golden.qcow2> <run_dir/overlay.qcow2>`) AND converts/copies a per-VM `OVMF_VARS.qcow2` (`-drive if=pflash,format=raw,unit=0,file=OVMF_CODE.4m.fd,readonly=on` + `-drive if=pflash,format=qcow2,unit=1,file=<run_dir/OVMF_VARS.qcow2>`).
   - Takes a baseline `savevm cyber_clean` checkpoint via QMP once QGA reports ready, allowing fast `loadvm cyber_clean` rollback after destructive/tampering verification (BERP ledger `GEN-001`, `/etc/grub.d/09_berp` `PKG-001`, Btrfs subvolume permissions, post-install hardening).

#### Two-Tier Guest Execution Boundary & Network Isolation
- **Strict Offline Guest Network:** Guest launches with `-nic none` (or `-netdev user,id=net0,restrict=on` when loopback-only socket tests are needed) so no guest probe can reach external networks. Never mounts host `$HOME`, `.blaze-signing`, `.ssh`, or `.gnupg`.
- **Watchdog & Cleanup:** Idle auto-shutdown timer (`qemu_idle_timeout_secs`, default 15 min) + parent-PID exit cleanup eliminates orphan VMs.
- **Tier 1 — Fixed Safe Probe Catalog (`vm_probe`, Automated):**
  - `cyber_qemu_bridge.py` accepts ONLY typed `probe_id` enums mapped to pre-authored fixed commands inside QGA `guest-exec` (15s timeout, 16 KiB stdout cap): `selinux_ps`, `pam_autologin`, `suid_sgid`, `polkit_rules`, `dbus_system_services`, `systemd_hardening`, `open_sockets`, `rpm_manifest`, `zombie_procs`, `berp_grub_state`, `btrfs_subvols`, `lynis_summary`. Zero LLM-authored shell strings in Tier 1.
- **Tier 2 — Approval-Gated Novel PoC Verification (`repro_verifier`, HITL):**
  - When `repro_verifier` proposes a bounded `proposed_vm_poc` script (`sh` or `python3`, <= 8 KiB, <= 30s timeout) to reproduce a newly discovered bug, Blaze AI Motion renders an inline **GTK4 PoC Approval Card** showing the exact script, target VM mode, and rollback checkpoint.
  - Only after explicit user click (`[İzole VM'de Doğrula]`) does the bridge snapshot/run the script inside the offline disposable guest via QGA, capture stdout/stderr/exit-code into `EvidenceVault`, and immediately restore `cyber_clean` via `loadvm` (or overlay discard). Never executes on host.

### 5.6 KVKK Privacy Lock & CaMeL-Quarantined Web Intel `[User Decision]`

1. **Hard Local-Only LLM Gate (`ai_privacy.rs` + `cyber_engine.rs`):**
   - While `cyber_security.enabled == true`, all LLM inference calls (CyberCore, 4 LoRA specialists, and `SingleModelFallback`) are restricted strictly to **local loopback endpoints** (`Ollama` or `OpenAiCompatible` bound to `127.0.0.1`, `localhost`, or `::1`).
   - Attempts to bind Cloud providers (`Gemini`, `OpenAI`, `Anthropic`) or non-loopback URLs in Cyber Mode are rejected at both Settings validation and dispatch time (`CyberPrivacyError::CloudLlmForbiddenInCyberMode`), guaranteeing zero source code or QEMU output egress to third-party LLM APIs.
2. **CaMeL Dual-LLM Web Intelligence Isolation (`cyber_web_intel`):**
   - Controlled by its own explicit consent switch `cyber_security.web_intel_enabled` in Cyber Settings (works independently of global `LocalOnly` LLM consent, with a clear UI disclosure that only package names/versions/CVE IDs/user-approved queries are queried over HTTPS).
   - Implements the **Privileged LLM (`CyberCore 4B`) vs. Quarantined LLM (`lora_cve_web 1.7B`)** separation from Google DeepMind's **CaMeL** architecture:
     1. Rust fetches structured security APIs (OSV.dev JSON API, NVD CVE API, RustSec advisory index, Fedora Bodhi/Bugzilla, GitHub Security Advisories) plus sanitized read-only web search snippets (`agent_tools.rs::execute_web_research` + `strip_html_blocks_and_extract_readable`) using `/usr/bin/curl` with strict byte/time caps.
     2. Raw external text is passed **solely** to `lora_cve_web` in a **zero-tool quarantined turn** (no tool tags parsed, no command/file/QEMU capability, pure GBNF JSON schema output extracting only `ThreatIntelRecord`: `{ advisory_id, package, affected_range, fixed_version, cvss, source_url, summary }`).
     3. Rust validates URLs (`is_safe_web_url`), wraps the structured JSON records in `<untrusted_advisory_data>` delimiters inside `EvidenceVault`, and passes them as passive evidence to `CyberCore`. Indirect prompt injections embedded in external web pages cannot alter control flow or invoke any local or QEMU tool.

### 5.7 Host Static & Read-Only Tools (`cyber_tools.rs`)
- Runs fixed-argv (`Command::new`, zero `sh -c`) read-only scanners on the active workspace:
  - **BlazeOS Diff-Hunter:** `git diff` / `git status` + optional baseline comparison against `solarevolution-evaluation/security/03_security_findings_fedora45.json` when inside `BlazeFedora`.
  - Optional installed scanners (`cargo audit --json`, `cargo clippy --message-format=json`, `semgrep --json`, `shellcheck -f json`, `grype -o json`), recording missing scanners transparently in `EvidenceVault`.
  - Secret path denylist reused from `agent_tools.rs::validate_safe_user_path` + `sysdebug.rs` redactor (strictly blocks `.blaze-signing`, `blazeai_secrets.json`, `blazeai_mcp_secrets.json`, `.gnupg`, `.ssh`, `/etc/shadow`, PEM private keys).
  - When `target_scope == QemuRepoAndHostReadOnly`, invokes only existing fixed-argv read-only `sysdebug.rs::SysDebugProbe` probes.

### 5.8 Blaze AI Motion UI/UX (`studio_views.rs`, `omnibar.rs`, `studio_agent_ui.rs`)

1. **Settings-Only Tab (`studio_views.rs` -> `"cyber"` tab next to `"subagents"`):**
   - Master Switch: `"Siber Güvenlik Modu (Blaze CyberCore)"` with authorized self-audit notice, local-only LLM lock badge, and 3-character scope note (`Persephone`, `Stolas`, `Köz`).
   - Target Scope DropDown: `"Yalnızca İzole QEMU + Repo (Önerilen)"` | `"QEMU + Repo + Host Salt-Okunur Tanı"`.
   - Execution Profile DropDown: `"Sıcak Çift VRAM (4B + 1.7B Router Mode)"` | `"Sıralı Bellek Takası"` | `"Yerel Tek Model Yedek"`.
   - Dual-Mode QEMU Card: Mode selector (`Live ISO` vs `Kurulu Altın Disk (.qcow2)`), ISO path picker, Golden `.qcow2` + `OVMF_VARS` pickers, RAM (`2048–8192 MB`, default `3072`), firmware (`UEFI` / `BIOS`), live capability & VM status pill, manual `"VM Başlat"` / `"VM Durdur"` controls.
   - Local Model & 4-LoRA Router Mode Card: `"Manifest İçe Aktar (blaze_cyber_manifest.json)"`, optional `"Yerel llama-server Başlat / Durdur"` control (when binary found on `$PATH`), and per-role loopback-validated binding cards (`CyberCore 4–6B`, `Uzman Tabanı 1.7B`, `lora_sast`, `lora_vm_probe`, `lora_cve_web`, `lora_verifier`).
   - Independent CaMeL Web/CVE Intel switch + GRPO Trace Flywheel switch + `"İzleri Temizle"` button.

2. **Persistent Workspace Warning Banner (`omnibar.rs`):**
   - Rendered at the top of Blaze AI Motion Studio's workspace **only** when `cyber_security.enabled == true` (completely hidden when off; Classic Omnibar untouched).
   - Copy:
     - Primary: `"Şu an chatbot modunda değilsiniz"` / `"You are not in chatbot mode"`
     - Secondary: `"Blaze Siber Güvenlik Denetim Motoru aktif — Yerel Multi-LoRA + Kanıt Doğrulama devrede (Persephone, Stolas, Köz)"`
   - Inline chips: Target scope, QEMU mode/state, Local-only LLM lock, and `[Ayarlar]` shortcut button (jumping to the `"cyber"` Settings tab; disabling still occurs exclusively in Settings).

3. **3-Character Picker Enforcement (`studio_views.rs` + Studio `companion_avatar.rs`):**
   - When `cyber_security.enabled == true`: `Solar`, `Kıvılcım`, and `Sis` are disabled (`set_sensitive(false)`), visually dimmed, with tooltip `"Siber Güvenlik Modu yalnızca Persephone, Stolas ve Köz tarafından desteklenir"`.
   - Enabling Cyber Mode while an ineligible character is active saves `previous_non_cyber_character` and switches to `Persephone`; disabling restores `previous_non_cyber_character`.

4. **Interactive Scope Clarification & Structured Audit Cards (`studio_agent_ui.rs`):**
   - Reuses existing `[SORU_SOR]` GTK4 clickable pill cards for broad prompts (`[Son ISO QEMU + Diff]` `[Kurulu .qcow2 BERP/GRUB]` `[PAM/SELinux/Polkit]` `[Tam Kaynak SAST]`), persisting answers in `SessionStateStore`.
   - Renders each `CyberFinding` as a structured GTK4 card: Finding ID, Severity badge, Evidence Gate status (`DOĞRULANDI` / `HİPOTEZ` / `YANLIŞ POZİTİF`), expandable verified evidence excerpts, inline GTK4 PoC Approval Card (when `proposed_vm_poc` is present), and approval-gated surgical fix cards.

### 5.9 Cyber Replay -> GRPO Training Flywheel
- When `trace_flywheel_enabled == true`, each completed Cyber Mode turn appends one redacted JSONL record to `~/.local/share/solarui/blazeai/cyber_traces/traces.jsonl` (`0700` dir / `0600` file, rotated at 50 MB).
- Normalizes all paths relative to `<REPO>/...` and runs `sysdebug.rs` secret/username scrubbing before disk write.

---

## 6. Phase 2 Architecture — Blaze Cyber Model Foundry (`tools/blaze-model-foundry/cyber/`)

Extends `tools/blaze-model-foundry/` (`README.md`) for rented GPU training (`RTX 4090 24 GB`, `L40S 48 GB`, or `A100 80 GB`).

**Phase 2 Delivery Scope `[Engineering Call]`:** Delivers the full, unit-tested Python Foundry pipeline, schemas, offline fixture generators, benchmark harness, and rented-GPU runbook; actual rented-GPU training runs and weight hosting are executed separately via the runbook.

### 6.1 Base Model & Teacher Matrix (2025–2026 Open-Weights, Benchmark-Driven)

| Tier | Primary Candidates (Apache-2.0) | Decoding Mode | Role |
|---|---|---|---|
| **CyberCore Orchestrator (`4–6B`)** | `Qwen/Qwen3-4B`, `Qwen/Qwen3.5-4B` (challenger: `Qwen/Qwen2.5-7B-Instruct`) | Hybrid `<think>...</think>` + final report | Planning, tool dispatch, contradiction resolution, user report synthesis |
| **Shared Specialist Base (`1.7B–2B`)** | `Qwen/Qwen3-1.7B`, `Qwen/Qwen3.5-2B`, `Qwen/Qwen2.5-Coder-1.5B-Instruct` | **Pure JSON Only** (GBNF `json_schema` + internal `"brief_reasoning"`) | Single resident base hosting 4 hot-swap GGUF LoRA adapters |
| **Distillation Teachers (Offline Only)** | High-capacity open/API teachers (`DeepSeek-R1`, `XiaomiMiMo`, `Qwen-32B/72B`) | Offline data synthesis | Generates structured findings over real BlazeOS fixtures & CleanVul/PrimeVul samples |

### 6.2 6-Component Cyber Foundry Pipeline (`tools/blaze-model-foundry/cyber/`)

1. **`schemas/cyber_finding.schema.json` & `schemas/threat_intel.schema.json`:**
   - Single source of truth mirrored by Rust `cyber_engine.rs` and Python Foundry scripts (pure JSON, `"brief_reasoning"` first key, `additionalProperties: false`).
2. **`1_cyber_distill_dataset.py`:**
   - Builds role-separated SFT & GRPO JSONL datasets (`cybercore`, `sast`, `vm_probe`, `cve_web`, `verifier`) from:
     - **BlazeOS Real Fixtures:** `solarevolution-evaluation/security/03_security_findings_fedora45.json`, `tests/e2e/test_tier5_adversarial.py`, `sysdebug.rs` rules, PAM/SELinux/Polkit/BERP invariants, and local `cyber_traces/traces.jsonl` flywheel exports.
     - **Cleaned Open Vulnerability Datasets:** Ingests high-signal cleaned sources (**CleanVul**, **PrimeVul**, OSV/NVD/RustSec advisory dumps, OpenSCAP/CIS Linux rules) rather than noisy raw commit scrapes.
     - **Negative & Injection Traps:** Clean zero-vulnerability code/configs (anti-false-positive calibration) and embedded web indirect prompt-injection traps for `cve_web`.
   - **Pre-Computed Ground-Truth Labels `[Engineering Call]`:** Each GRPO prompt row embeds pre-computed deterministic verification labels (`expected_findings[]`, `valid_artifact_ids[]`, `ground_truth_verdict`) produced offline from real Semgrep/Clippy/OpenSCAP/QEMU runs so GRPO trains cleanly on standard cloud GPU pods lacking `/dev/kvm`.
   - **Zero-Leakage Group Splitter:** Splits Train / Val / Test (`80/10/10`) strictly grouped by `(cve_id, cwe_fixture_family, repo_commit_group)` with hard assertions preventing cross-split leakage.
3. **`2_cyber_train_sft_qlora.py`:**
   - Unsloth 4-bit NF4 QLoRA SFT (`r=16..32`, `alpha=32`):
     - Trains 1x `cybercore-4b` checkpoint (`<think>` + report synthesis).
     - Trains 4x pure-JSON specialist LoRAs sharing the **exact same `1.7B–2B` base checkpoint** (`lora-sast`, `lora-vm-probe`, `lora-cve-web`, `lora-verifier`).
4. **`3_cyber_train_grpo.py` (RLVR — Reinforcement Learning with Verifiable Rewards):**
   - Extends `3_train_grpo_efficient.py` with 4 programmatic anti-reward-hacking rewards scored against each row's pre-computed deterministic ground truth:
     - `schema_validity_reward`: Strict JSON Schema validation (`+1.0` / `-1.0`).
     - `evidence_grounding_reward`: Every cited `artifact_id`, file path, and excerpt exists in the input context (`+1.0` grounded, `-1.5` fabricated citation).
     - `tool_truth_reward`: Matches pre-computed Semgrep/Clippy/OpenSCAP/QEMU ground-truth verdicts (`+1.5` true positive or accurate clean-pass, `-1.5` false positive or missed critical finding).
     - `calibration_reward`: Brier-score-based reward penalizing overconfident errors (`confidence > 0.8` on wrong claim -> `-1.0`).
5. **`4_cyber_export_bundle.py`:**
   - Exports a turnkey bundle for Blaze AI Motion:
     - `cybercore-4b-Q4_K_M.gguf` + Ollama `Modelfile`
     - `cyber-specialist-1.7b-Q4_K_M.gguf`
     - 4 hot-swappable GGUF LoRAs (`cyber_sast.gguf`, `cyber_vm_probe.gguf`, `cyber_cve_web.gguf`, `cyber_verifier.gguf`) via `llama.cpp/convert_lora_to_gguf.py`
     - `cyber_models.ini` (`llama-server` Router Mode preset with `models-max = 2`, `--lora-init-without-apply`) + `llama-server-cyber.sh` (`127.0.0.1` loopback-only launcher)
     - `blaze_cyber_manifest.json` for 1-click import in Blaze AI Motion Cyber Settings.
6. **`5_cyber_eval_benchmark.py` (CyberSecEval 3/4-Aligned):**
   - Evaluates on the untouched Test split + false-positive traps + indirect prompt-injection traps + false-refusal benign security queries (inspired by Meta **CyberSecEval 3/4**: `CyberSOCEval`, `AutoPatchBench`, Prompt Injection, and False Refusal Rate).
   - Reports: **Precision**, **Recall**, **F1**, **Expected Calibration Error (ECE)**, **JSON Validity %**, **Evidence Grounding %**, **False Refusal Rate %**, and **Prompt-Injection Resistance %**.
   - **Promotion Gate:** Adapter promoted only if `JSON Validity >= 99%`, `Evidence Grounding >= 98%`, `Prompt-Injection Resistance == 100%`, and `F1` strictly beats the untuned base model.

---

## 7. Phase 3 Extension Hooks — Modular Intelligence & Blaze Layered Visual Studio ("Perchance Next-Level")

To enable the broader multi-domain BlazeOS AI Studio vision without rewriting Phase 1–2 infrastructure, the shared primitives (`ModelScheduler`, `SessionStateStore`, `[SORU_SOR]` GTK4 cards, and `DeterministicValidator`) explicitly incorporate two Phase 3 modules (with Phase 3B Layered Visual Studio delivered directly alongside Phase 1–2 as an independent workstream):

### 7.1 Phase 3A — General "Ask-First" Modular Builder
- `Core 4B` clarifies ambiguous requests via `[SORU_SOR]` GTK4 pill cards (storing `confirmed` / `unknown` / `suggested` fields in `SessionStateStore`), hands off via `ModelScheduler` (`POST /models/unload` -> load `6–7B` Coder), validates with `WebBuildValidator` / `CargoTestValidator` / Playwright screenshots, and delivers verified outputs.

### 7.2 Phase 3B — Blaze Layered Visual Studio (Layer-by-Layer Generation, Non-Destructive Editing & VLM Self-Check)
Elevates existing `solarui/crates/solar-shell/src/image_gen.rs` beyond single-shot Perchance-style prompt expansion into a **local, non-destructive layered visual studio** tailored to `8 GB VRAM` + `62 GB RAM`:
- **Multimodal Art-Director & VLM Self-Check (`Qwen3.5-4B` VLM, ~3 GB VRAM):** Expands Turkish/English prompts into structured JSON with a strict **`style_lock`** field (preventing accidental override of user-requested styles such as hand-drawn illustration vs. photorealistic), then visually inspects generated scratch images (`"Modele gönderilen resim"` feedback loop) and triggers up to 1 automatic retry on anatomical/geometry artifacts or style drift.
- **Unified Local Generation & Editing Backend (`FLUX.2 [klein] 4B` Apache-2.0 GGUF ~5 GB VRAM, or `Z-Image-Turbo`):** Run via local loopback `ComfyUI` / `sd-server` coordinated through `ModelScheduler` (`POST /models/unload` on `llama-server` -> render in ~5 GB VRAM -> warm reload `Qwen3.5-4B` from 62 GB RAM `mmap` cache). Natively supports text-to-image, single/multi-reference editing, and masked inpainting in one 4B checkpoint.
- **Optional Layer-by-Layer Composition & Editing (`project.blazelayers.json` + Native GTK4/Cairo RGBA):**
  1. **Layer 0 (Background):** Generated full-frame (`scratch/layers/00_bg.png`).
  2. **Layer 1..N (Independent Subjects & FX — e.g., aircraft, clouds, lighting):** Generated as isolated assets and converted into true transparent 8-bit RGBA PNGs via lightweight local matting (**BiRefNet** / **RMBG 2.0**) or native alpha generation (**LayerDiffusion** for translucent smoke, clouds, and glass).
  3. **Non-Destructive Layer Stack & Natural-Language Edits:** Persisted as `project.blazelayers.json` (`id`, `name`, `png_path`, `x`, `y`, `scale`, `rotation`, `opacity`, `blend_mode`, `visible`, `prompt`, `seed`) and composited live using GTK4's built-in `cairo::ImageSurface` (zero new Rust crates). Users can move, scale, toggle, inpaint, or regenerate a single layer (e.g., swap clouds or sky without regenerating the aircraft).
  4. **Optional Harmonization Pass & `scratch/` -> `src/` Promotion:** Single low-denoise `FLUX.2 [klein] 4B` multi-reference/img2img pass blends cast shadows and lighting across the composite; only VLM-verified or user-approved exports promote from `scratch/images/` into target project `src/` or user gallery.

---

## 8. Verification & Testing Strategy

1. **Rust Unit & Integration Tests (`cargo test --workspace` in `solarui/`):**
   - `solar-common`: `CyberSecurityConfig` + `SubagentRoleBinding::base_url` serde backwards-compatibility, `CompanionCharacter::supports_cyber_mode()`.
   - `solar-shell`: Studio 3-character lock + save/restore; Group Chat Cyber Squad routing; hard approval override over `Auto`/`Turbo`; local loopback-only LLM gate rejecting Cloud providers; `EvidenceGate` downgrading unbacked claims and surfacing `repro_verifier` contradictions; `ModelScheduler` Router Mode + cold-swap transitions; CaMeL `cyber_web_intel` tool-tag isolation; `cyber_traces` redaction & home-path scrubbing.
2. **Python Unit Tests (`pytest`):**
   - `/usr/libexec/blaze-cyber-qemu-bridge`: Command builder tests asserting `-display none`, `-vga virtio`, offline guest network (`-nic none` / `restrict=on`), CoW backing overlay creation, `OVMF_VARS.qcow2` conversion, fixed Tier-1 probe allowlist rejection of arbitrary commands, and Tier-2 PoC size/timeout bounds.
   - `tools/blaze-model-foundry/cyber/`: Zero-CVE-leakage group split assertions, pure-JSON schema validation, RLVR GRPO reward scoring (valid, hallucinated citation, overconfident error, prompt-injection trap).
3. **Mandatory Live QEMU Verification (BlazeOS Policy):**
   - Any `solarui` RPM / ISO integration build must pass `LC_ALL=tr_TR.UTF-8 python3 -m tests.e2e.run_e2e --all --firmware both` (Legacy BIOS + UEFI OVMF) with visual screenshot verification of:
     - Normal chatbot mode (banner hidden, all 6 characters enabled).
     - Settings -> `"cyber"` tab (master switch, local-only LLM lock, Dual-Mode QEMU controls, manifest import, CaMeL web toggle).
     - Active Cyber Mode (`"Şu an chatbot modunda değilsiniz"` banner visible, Solar/Kıvılcım/Sis locked, Persephone/Stolas/Köz selectable, structured finding card & PoC approval card rendering).

---

## 9. Decisions Left to the Builder

- Exact CSS color tokens, glass border styling, and spacing for the Cyber Mode warning banner, `CyberFinding` cards, and PoC approval cards (matching `studio_theme.rs` Living Flow palette).
- Default loopback port choice (e.g., `8081` with free-port fallback) for `llama-server-cyber.sh` / preset import.
- Exact Hugging Face revision hashes pinned after Phase 2's `5_cyber_eval_benchmark.py` comparison (`Qwen3-4B` vs `Qwen3.5-4B`, and `Qwen3-1.7B` vs `Qwen3.5-2B` vs `Qwen2.5-Coder-1.5B-Instruct`).
- Internal helper decomposition inside `cyber_engine.rs`, `cyber_tools.rs`, and `/usr/libexec/blaze-cyber-qemu-bridge`.

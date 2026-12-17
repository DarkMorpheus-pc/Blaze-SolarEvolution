# Blaze Layered Visual Studio Phase 3B — Perchance Next-Level Layer Engine & VLM Self-Check Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Upgrade Blaze AI Motion's visual studio (`image_gen.rs`) into a local, non-destructive, layer-by-layer image generation and editing studio powered by `Qwen3.5-4B` VLM Art-Director + Self-Check, `FLUX.2 [klein] 4B` / `Z-Image-Turbo` coordinated via Phase 1's `ModelScheduler`, `BiRefNet`/`RMBG 2.0`/`LayerDiffusion` transparent RGBA layers, native GTK4/Cairo compositing, and `scratch/` -> `src/` promotion.

**Architecture:** `layered_canvas.rs` owns the non-destructive `BlazeLayerProject` (`project.blazelayers.json`), transparent RGBA layer lifecycle, Cairo compositor, and `scratch/` -> `src/` promotion. `image_gen.rs` gains a structured JSON Art-Director with strict `style_lock` (fixing Perchance-style style-override bugs), local ComfyUI/`sd-server` `FLUX.2 [klein] 4B` generation/editing/harmonization calls, `ModelScheduler` VRAM unload/reload handoffs, and the `Qwen3.5-4B` VLM visual self-check retry loop (`<= 1` retry). Thin GTK4 canvas + layer stack inspector panels mount inside Blaze AI Motion Studio.

**Tech Stack:** Rust (`solar-common`, `solar-shell`, GTK4 + built-in `cairo::ImageSurface`, `serde_json`, `/usr/bin/curl`), local loopback `llama-server` Router Mode (`Qwen3.5-4B` VLM), local loopback `ComfyUI` / `sd-server` (`FLUX.2 [klein] 4B` GGUF + `BiRefNet`/`RMBG 2.0` or `LayerDiffusion`).

**Spec:** `docs/superpowers/specs/2026-12-17-blaze-cyber-intelligence-design.md` (Section 7.2)

## Global Constraints

- Zero new external Rust crates in `solarui/Cargo.toml` (use GTK4's existing `cairo` / `gdk_pixbuf` bindings for RGBA PNG loading, transforms, alpha blending, and PNG export).
- Zero emojis and zero hardcoded `/home/<user>` developer paths anywhere in source, UI copy, or saved `.blazelayers.json` files (store layer paths relative to project directory).
- Must fit safely on `8 GB VRAM` + `62 GB RAM` by unloading LLM via `ModelScheduler` (`POST /models/unload`) before calling `FLUX.2 [klein] 4B` (~5 GB VRAM), then reloading `Qwen3.5-4B` from RAM cache for VLM self-check.
- Must respect existing KVKK `ai_privacy.rs` rules (`LocalOnly` blocks Cloud/Pollinations backends; local loopback diffusion & local VLM work fully offline).
- Mandatory verification in BOTH Legacy BIOS and UEFI OVMF KVM QEMU (`LC_ALL=tr_TR.UTF-8 python3 -m tests.e2e.run_e2e --all --firmware both`) with visual screenshot inspection.

## Review Focus

1. **Art-Director overriding explicit user style (e.g., user requests `"çizilmiş bir görüntü gibi olsun"` / illustration, model puts `"illustration, cartoon"` in `negativePrompt` and forces photorealistic):** `style_lock` validator must reject or strip conflicting negative-prompt tokens whenever user explicitly specifies a drawing/anime/pixel/3D style (pinned in Task 1).
2. **Path traversal in `project.blazelayers.json` (`png_path: "../../../.ssh/id_rsa"` or absolute path during `promote_to_src`):** `BlazeLayerProject::resolve_safe_layer_path` and `promote_scratch_to_src` must reject `..`, symlinks escaping workspace, and non-image extensions (pinned in Task 2).
3. **VLM Self-Check infinite regeneration loop when model is never satisfied:** Self-check loop must be hard-capped at `MAX_VLM_VISUAL_RETRIES = 1`, gracefully keeping the best scored scratch candidate if retry still reports minor issues (pinned in Task 3).
4. **Missing local `ComfyUI`/`sd-server` or missing `BiRefNet`/`LayerDiffusion` node when user requests layered generation:** Backend probe must report clear localized capability status and fall back cleanly (single-layer generation or alpha-matte skip) without crashing or leaving VRAM unloaded (pinned in Task 3).
5. **Non-destructive single-layer edit mutating sibling layers or losing seed/prompt metadata:** Regenerating or moving Layer 2 (clouds) must leave Layer 0 (runway) and Layer 1 (aircraft) byte-identical with their original `seed`, `prompt`, `x/y/scale`, and `opacity` intact (pinned in Task 2).

---

## File Structure

- Create: `solarui/crates/solar-shell/src/layered_canvas.rs` — `BlazeLayer`, `LayerBlendMode`, `BlazeLayerProject` (`project.blazelayers.json`), safe relative path resolver, GTK4/Cairo RGBA compositor (`composite_to_png`), single-layer transform/replace operations, `scratch/images/` -> `src/` promotion.
- Modify: `solarui/crates/solar-shell/src/main.rs` — Declare `pub mod layered_canvas;`.
- Modify: `solarui/crates/solar-shell/src/image_gen.rs` — Structured `ArtDirectorPlan` JSON with strict `style_lock` + conflict stripper, `FLUX.2 [klein] 4B` ComfyUI/`sd-server` adapter (text2img, img2img/inpaint, harmonization, `BiRefNet`/`RMBG 2.0` matte), `ModelScheduler` VRAM unload/reload wrapper, `Qwen3.5-4B` VLM Self-Check loop (`MAX_VLM_VISUAL_RETRIES = 1`).
- Modify: `solarui/crates/solar-shell/src/omnibar.rs` & `solarui/crates/solar-shell/src/studio_agent_ui.rs` — Interactive GTK4 Layered Canvas preview card (layer list, eye toggle, opacity slider, up/down reorder, regenerate single layer, harmonize, `[src/ Dizinine Aktar]` promotion button).

---

### Task 1: Structured Art-Director Plan with Strict `style_lock` in `image_gen.rs`

**Files:**
- Modify: `solarui/crates/solar-shell/src/image_gen.rs:40-260`

**Interfaces:**
- Consumes: `ImageStylePreset`, `normalize_turkish`
- Produces:
  - `pub struct ArtDirectorPlan { pub prompt: String, pub negative_prompt: String, pub resolution: String, pub style_lock: String, pub requested_layers: Vec<LayerPlanSpec> }`
  - `pub struct LayerPlanSpec { pub name: String, pub role: String, pub prompt: String, pub transparent: bool }`
  - `pub fn detect_explicit_user_style_lock(raw_prompt: &str) -> Option<ImageStylePreset>`
  - `pub fn enforce_style_lock_on_negative_prompt(style: ImageStylePreset, negative_prompt: &str) -> String`

- [ ] **Step 1: Write failing style-lock tests in `solarui/crates/solar-shell/src/image_gen.rs`**

```rust
#[test]
fn style_lock_detects_drawn_request_and_strips_conflicting_negative_terms() {
    // Review Focus #1: exact regression caught in Perchance screenshot
    let prompt = "bana bir airbus a320neo görseli oluştur pistten havalanırken çizilmiş bir görüntü gibi olsun";
    assert_eq!(detect_explicit_user_style_lock(prompt), Some(ImageStylePreset::Anime));
    let cleaned = enforce_style_lock_on_negative_prompt(
        ImageStylePreset::Anime,
        "cartoon, illustration, drawing, blurry, watermark, extra wings",
    );
    assert!(!cleaned.to_lowercase().contains("illustration"));
    assert!(!cleaned.to_lowercase().contains("drawing"));
    assert!(cleaned.contains("blurry") && cleaned.contains("extra wings"));
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test --manifest-path solarui/Cargo.toml -p solar-shell style_lock_detects_drawn_request`
Expected: FAIL with missing functions.

- [ ] **Step 3: Implement `ArtDirectorPlan`, `detect_explicit_user_style_lock`, and `enforce_style_lock_on_negative_prompt` in `image_gen.rs`**

Detect explicit Turkish/English style cues (`çizim`, `çizilmiş`, `illüstrasyon`, `anime`, `piksel`, `3d render`, `fotogerçekçi`, `fotoğraf`), lock `style_lock` in the structured Art-Director prompt, and filter out contradicting tokens from `negative_prompt`.

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test --manifest-path solarui/Cargo.toml -p solar-shell image_gen::tests`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add solarui/crates/solar-shell/src/image_gen.rs
git commit -m "feat(image-gen): add structured ArtDirectorPlan with strict user style_lock conflict protection"
```

---

### Task 2: `layered_canvas.rs` — Non-Destructive RGBA Layer Stack, Cairo Compositor & `scratch/` -> `src/` Promotion

**Files:**
- Create: `solarui/crates/solar-shell/src/layered_canvas.rs`
- Modify: `solarui/crates/solar-shell/src/main.rs:15-60` (declare `pub mod layered_canvas;`)

**Interfaces:**
- Consumes: GTK4 `cairo::ImageSurface` + `gdk_pixbuf::Pixbuf`, `serde_json`
- Produces:
  - `pub enum LayerBlendMode { Normal, Multiply, Screen, Overlay }`
  - `pub struct BlazeLayer { pub id: String, pub name: String, pub png_path: String, pub x: f64, pub y: f64, pub scale: f64, pub rotation_deg: f64, pub opacity: f64, pub blend_mode: LayerBlendMode, pub visible: bool, pub prompt: String, pub seed: u64 }`
  - `pub struct BlazeLayerProject { pub width: i32, pub height: i32, pub layers: Vec<BlazeLayer> }`
  - `BlazeLayerProject::save(&self, project_dir: &Path) -> Result<PathBuf, String>` (writes `project.blazelayers.json` with relative paths only)
  - `BlazeLayerProject::load(project_dir: &Path) -> Result<Self, String>`
  - `BlazeLayerProject::resolve_safe_layer_path(project_dir: &Path, rel_path: &str) -> Result<PathBuf, String>`
  - `BlazeLayerProject::update_layer(&mut self, layer_id: &str, f: impl FnOnce(&mut BlazeLayer)) -> bool`
  - `BlazeLayerProject::composite_to_png(&self, project_dir: &Path, out_png: &Path) -> Result<(), String>`
  - `pub fn promote_scratch_to_src(workspace_root: &Path, scratch_image: &Path, rel_src_target: &str) -> Result<PathBuf, String>`

- [ ] **Step 1: Write failing compositor, non-destructive edit, and path-safety tests in `solarui/crates/solar-shell/src/layered_canvas.rs`**

```rust
#[test]
fn cairo_compositor_blends_rgba_layers_and_single_layer_edit_preserves_siblings() {
    // Review Focus #5: editing layer_2 must not touch layer_0 or layer_1
    let dir = std::env::temp_dir().join(format!("blaze_layers_test_{}", std::process::id()));
    let _ = std::fs::create_dir_all(dir.join("scratch/layers"));
    write_solid_test_png(&dir.join("scratch/layers/00_bg.png"), 64, 64, [20, 40, 80, 255]);
    write_solid_test_png(&dir.join("scratch/layers/01_plane.png"), 32, 32, [220, 220, 220, 200]);

    let mut proj = BlazeLayerProject::new(64, 64);
    proj.layers.push(BlazeLayer::new("l0", "Arka Plan", "scratch/layers/00_bg.png", "runway", 11));
    proj.layers.push(BlazeLayer::new("l1", "Uçak", "scratch/layers/01_plane.png", "a320neo", 22));
    assert!(proj.update_layer("l1", |l| { l.x = 16.0; l.opacity = 0.85; }));
    assert_eq!(proj.layers[0].seed, 11);
    assert_eq!(proj.layers[0].x, 0.0);

    let out = dir.join("scratch/images/composite.png");
    proj.composite_to_png(&dir, &out).expect("composite");
    assert!(out.is_file() && std::fs::metadata(&out).unwrap().len() > 100);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn layer_paths_and_src_promotion_reject_traversal_escapes() {
    // Review Focus #2
    let dir = std::env::temp_dir().join(format!("blaze_layers_sec_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    assert!(BlazeLayerProject::resolve_safe_layer_path(&dir, "../../../etc/passwd").is_err());
    assert!(promote_scratch_to_src(&dir, &dir.join("scratch/images/a.png"), "../escape.png").is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test --manifest-path solarui/Cargo.toml -p solar-shell layered_canvas::tests`
Expected: FAIL with missing module `layered_canvas`.

- [ ] **Step 3: Implement `layered_canvas.rs` and declare `pub mod layered_canvas;` in `main.rs`**

Render each visible layer in order onto a `cairo::ImageSurface::create(Format::ARgb32, width, height)` applying translate (`x`, `y`), rotate (`rotation_deg`), scale (`scale`), `cairo::Operator` for `LayerBlendMode`, and `paint_with_alpha(opacity)`. Enforce `png_path` stays inside `project_dir` and has `.png`/`.jpg`/`.webp` extension. Enforce `promote_scratch_to_src` writes strictly under `workspace_root/src/` (or approved relative `output_path` inside `workspace_root`).

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test --manifest-path solarui/Cargo.toml -p solar-shell layered_canvas::tests`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add solarui/crates/solar-shell/src/layered_canvas.rs solarui/crates/solar-shell/src/main.rs
git commit -m "feat(layered-canvas): add non-destructive BlazeLayerProject, Cairo RGBA compositor, and scratch-to-src promotion"
```

---

### Task 3: `FLUX.2 [klein] 4B` Local Backend, `ModelScheduler` VRAM Dance & `Qwen3.5-4B` VLM Self-Check

**Files:**
- Modify: `solarui/crates/solar-shell/src/image_gen.rs:450-759`

**Interfaces:**
- Consumes: `subagent_router::ModelScheduler`, `layered_canvas::BlazeLayerProject`, `ai_privacy::ensure_ai_request_allowed`
- Produces:
  - `pub const MAX_VLM_VISUAL_RETRIES: usize = 1;`
  - `pub struct VlmSelfCheckVerdict { pub passed: bool, pub style_matched: bool, pub issues: Vec<String>, pub refined_prompt: Option<String> }`
  - `pub struct LocalVisualCapabilities { pub comfyui_available: bool, pub sd_server_available: bool, pub rgba_matte_available: bool }`
  - `pub fn probe_local_visual_capabilities(base_url: &str) -> LocalVisualCapabilities`
  - `pub fn parse_vlm_self_check_json(raw: &str) -> Result<VlmSelfCheckVerdict, String>`
  - `pub fn run_vlm_verified_generation_loop<G, V>(plan: &ArtDirectorPlan, max_retries: usize, generate_fn: G, verify_fn: V) -> Result<(PathBuf, VlmSelfCheckVerdict, usize), String>` (injectable pure loop for deterministic testing)
  - Local loopback ComfyUI (`127.0.0.1:8188`) / `sd-server` (`127.0.0.1:7860` / `:8080`) client supporting: `FLUX.2 [klein] 4B` text2img, img2img/inpaint, low-denoise harmonization pass, and `BiRefNet`/`RMBG 2.0`/`LayerDiffusion` RGBA matte extraction — bracketed by `ModelScheduler` Router Mode `POST /models/unload` before rendering and warm reload after rendering.

- [ ] **Step 1: Write failing bounded-retry & fallback tests in `solarui/crates/solar-shell/src/image_gen.rs`**

```rust
#[test]
fn vlm_self_check_loop_caps_retries_at_one_even_if_critique_stays_negative() {
    // Review Focus #3: hard retry cap prevents infinite generation loop
    let plan = ArtDirectorPlan::simple("a320neo", "blurry", "768x512", "anime");
    let mut gen_calls = 0usize;
    let (_path, verdict, attempts) = run_vlm_verified_generation_loop(
        &plan,
        MAX_VLM_VISUAL_RETRIES,
        |_p, _attempt| {
            gen_calls += 1;
            Ok(PathBuf::from(format!("scratch/images/try_{gen_calls}.png")))
        },
        |_img, _p| Ok(VlmSelfCheckVerdict {
            passed: false,
            style_matched: false,
            issues: vec!["still too photorealistic".into()],
            refined_prompt: Some("hand-drawn ink illustration of a320neo".into()),
        }),
    ).expect("returns best attempt");
    assert_eq!(attempts, 2); // 1 initial + 1 retry max
    assert_eq!(gen_calls, 2);
    assert!(!verdict.passed);
}

#[test]
fn missing_local_matte_backend_degrades_gracefully_without_erroring_pipeline() {
    // Review Focus #4
    let caps = probe_local_visual_capabilities("http://127.0.0.1:1");
    assert!(!caps.comfyui_available && !caps.rgba_matte_available);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test --manifest-path solarui/Cargo.toml -p solar-shell vlm_self_check_loop_caps_retries`
Expected: FAIL.

- [ ] **Step 3: Implement `FLUX.2 [klein] 4B` / ComfyUI / `sd-server` local adapter, `ModelScheduler` VRAM unload/reload hook, and `Qwen3.5-4B` VLM Self-Check loop in `image_gen.rs`**

When local ComfyUI/`sd-server` is reachable, unload `llama-server` slot via `ModelScheduler::build_unload_request` before diffusion render, run `FLUX.2 [klein] 4B` (plus optional `BiRefNet`/`RMBG 2.0` RGBA matte for foreground layers or harmonization pass), save output to `scratch/layers/` or `scratch/images/`, and send the image path back to `Qwen3.5-4B` vision endpoint for structured `VlmSelfCheckVerdict` inspection.

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test --manifest-path solarui/Cargo.toml -p solar-shell image_gen::tests`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add solarui/crates/solar-shell/src/image_gen.rs
git commit -m "feat(image-gen): add FLUX.2 klein local adapter, ModelScheduler VRAM handoff, and bounded VLM self-check loop"
```

---

### Task 4: Blaze AI Motion Studio Layered Canvas UI & Live QEMU Visual Verification

**Files:**
- Modify: `solarui/crates/solar-shell/src/studio_agent_ui.rs`
- Modify: `solarui/crates/solar-shell/src/omnibar.rs`

**Interfaces:**
- Consumes: `BlazeLayerProject`, `BlazeLayer`, `promote_scratch_to_src`, `run_vlm_verified_generation_loop`
- Produces:
  - `pub fn parse_layered_image_slash_command(prompt: &str) -> Option<String>` in `image_gen.rs`
  - `studio_agent_ui::build_layered_canvas_card(project_dir: PathBuf, project: BlazeLayerProject, on_regenerate_layer, on_harmonize, on_promote_src) -> GtkBox` (interactive preview + per-layer visibility eye, opacity slider, reorder up/down, single-layer regenerate, harmonize button, `[src/ Dizinine Aktar]` button)
  - Slash commands `/katman <tarif>` / `/layers <prompt>` routed in `omnibar.rs` to generate multi-layer `BlazeLayerProject` directly inside Studio chat.

- [ ] **Step 1: Write failing command parser test in `solarui/crates/solar-shell/src/image_gen.rs`**

```rust
#[test]
fn layered_slash_command_parses_turkish_and_english_prompts() {
    assert_eq!(
        parse_layered_image_slash_command("/katman arka plan pist, üstüne Airbus A320neo ve bulutlar"),
        Some("arka plan pist, üstüne Airbus A320neo ve bulutlar".to_string())
    );
    assert_eq!(parse_layered_image_slash_command("/layers runway + aircraft"), Some("runway + aircraft".to_string()));
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test --manifest-path solarui/Cargo.toml -p solar-shell layered_slash_command_parses`
Expected: FAIL.

- [ ] **Step 3: Implement `/katman` / `/layers` parsing, GTK4 Layered Canvas card in `studio_agent_ui.rs`, and wire into `omnibar.rs`**

Display live Cairo-composited preview, VLM Self-Check badge (`Görsel Doğrulandı` / `1 Revizyon Yapıldı`), per-layer non-destructive controls (toggle visibility, adjust opacity, move layer up/down, regenerate only that layer), `[Işık Uyumlaştır (FLUX.2)]` action, and `[src/ Dizinine Aktar]` promotion control.

- [ ] **Step 4: Run full workspace unit tests and mandatory BIOS + UEFI QEMU E2E verification**

Run: `cargo test --manifest-path solarui/Cargo.toml --workspace && LC_ALL=tr_TR.UTF-8 python3 -m tests.e2e.run_e2e --all --firmware both`
Expected: All unit tests and BIOS + UEFI QEMU tests PASS; visually inspect Studio Layered Canvas card screenshot.

- [ ] **Step 5: Commit**

```bash
git add solarui/crates/solar-shell/src/image_gen.rs solarui/crates/solar-shell/src/studio_agent_ui.rs solarui/crates/solar-shell/src/omnibar.rs
git commit -m "feat(studio-ui): add interactive GTK4 Layered Visual Studio card with VLM self-check and scratch-to-src promotion"
```

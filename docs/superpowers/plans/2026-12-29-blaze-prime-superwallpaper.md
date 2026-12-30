# Blaze Prime 3D SuperWallpaper Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build and verify the flagship `blaze_prime` ("Blaze Prime") 60 FPS 3D Blender Cycles OptiX SuperWallpaper pack matching the user's two wide-to-closeup planetary concept images with genuine 3D asteroid rubble rings, magma/storm planet surface, outer translucent dust arcs, and zero-idle-GPU SuperWallpaper transition + seamless orbital loop support.

**Architecture:** One deterministic headless Blender 5.x Python generator (`scripts/render_blaze_prime_blender.py`) builds the procedural magma-storm planet, a 32-sector rotationally periodic 3D faceted asteroid belt (~24,000 instanced rock meshes), outer translucent dust arcs, and a curved 3D orbital camera rig (`Frame 0` = Reference 1 wide centered pose -> `Frame 149` = Reference 2 lower-right close-up angle-shifted pose). The generated VP9 assets + `blaze_prime.meta.json` drop directly into `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/` (`sort_order: 3`) where `solar-shell` and `solar-settings` auto-discover them with zero Rust or QML edits.

**Tech Stack:** Blender 5.3.1 headless (`CYCLES` + `OPTIX` GPU + `AgX`), Python 3, FFmpeg (`libvpx-vp9` CRF 20, `1920x1080 @ 60fps`), Quickshell / Qt6 Multimedia (VA-API), Python `unittest`.

**Spec:** `docs/superpowers/specs/2026-12-29-blaze-prime-superwallpaper-design.md`

## Global Constraints

- Output resolution and frame rate: `1920x1080 @ 60fps` (`libvpx-vp9`, `-crf 20`, `-pix_fmt yuv420p`, `-an`).
- Transition clip: `blaze_prime_transition.webm` (`150` frames = `2.5s`, `baked_ease_out: true`); Loop clip: `blaze_prime.webm` (`240` frames = `4.0s`).
- Combined `blaze_prime*` runtime asset footprint: `<= 14.0 MiB` (keeping `solarui` RPM well under GitHub's `100 MiB` hard limit).
- Visual gate: 6-frame `1920x1080` contact sheet MUST be inspected visually against both uploaded concept images before running the 390-frame full render.
- Portability & hygiene: Zero `/home/<user>` paths and zero emojis across scripts, `.meta.json`, tests, and commit messages; zero Rust/QML edits; do not touch unrelated `blaze-firebuild-*` WIP files.

## Review Focus

1. **Discrete 3D asteroid jump at loop wrap (`loop_239 -> loop_0`):** Build the asteroid belt with exact `N_SECTORS = 32` cylindrical symmetry (`M(k, i) = R_z(theta_i + k * 2*pi/32) @ T(r_i, 0, z_i) @ R_local_i`) and advance ring Z rotation by `(loop_angle / 32.0)` so forward Keplerian rock motion is continuous and `loop_angle = 2*pi` lands on bit-identical rock geometry and local `Object` shader coordinates; pinned by `test_boundary_continuity_and_loop_seam` in Task 1/2.
2. **Transition-to-Loop pose/exposure mismatch (`trans_149 -> loop_0`):** Share a single `apply_pose(rig, phase_open, loop_angle)` evaluator with zero random calls in frame render loops; pinned by decoded frame pixel `MAE(trans_149, loop_0) <= 2.5` (raw PNG `MAE <= 1.5`) in `test_boundary_continuity_and_loop_seam`.
3. **BVH memory explosion from realized high-poly rocks:** Keep rock instances shared (`bpy.data.objects.new(name, proto_mesh)` linked into a sub-collection or `Geometry Nodes` `Instance on Points` without `Realize Instances`) across 8 displaced low-poly (`subdivisions=2`, ~80 tris each) asteroid prototypes so OptiX renders each 1080p frame in `< 1.5s`.
4. **Washed-out grey space background obscuring lock-screen clock or planetary ring shadow:** Keep world background strictly `#000000` between Voronoi star pinpoints and use one crisp `SUN` key light for the hard black planetary shadow across the rear rings plus a short-range magma underglow point/area light near the lower-right hemisphere.
5. **RPM ownership or filesize regression:** Pin `blaze_prime*` total size `<= 14 MiB`, metadata schema fields (`supports_transition: true`, `baked_ease_out: true`, `sort_order: 3`), and `packaging/check_ownership.py` classification in Task 2 and `packaging/verify-repo.sh` in Task 3.

---

### Task 1: Contract Test, 3D Blender Scene & Contact-Sheet Visual Gate

**Files:**
- Create: `tests/reliability/test_blaze_prime_wallpaper.py`
- Create: `scripts/render_blaze_prime_blender.py`

**Interfaces:**
- Produces CLI: `blender --background --factory-startup --python scripts/render_blaze_prime_blender.py -- --mode {contact,transition,loop,all} [--samples INT] [--crf INT] [--out-dir PATH] [--contact-dir PATH]`
- Produces functions in `scripts/render_blaze_prime_blender.py`:
  - `build_scene() -> dict`
  - `apply_pose(rig: dict, phase_open: float, loop_angle: float) -> None`
  - `render_contact_sheet(rig: dict, contact_dir: Path) -> None`

- [ ] **Step 1: Write the failing contract test `tests/reliability/test_blaze_prime_wallpaper.py`**

```python
import json
import subprocess
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
SWP_DIR = REPO_ROOT / "blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers"
SCRIPT_PATH = REPO_ROOT / "scripts/render_blaze_prime_blender.py"


class TestBlazePrimeWallpaper(unittest.TestCase):
    def test_script_and_metadata_hygiene(self):
        self.assertTrue(SCRIPT_PATH.is_file(), "render_blaze_prime_blender.py missing")
        src = SCRIPT_PATH.read_text(encoding="utf-8")
        self.assertNotIn("/home/", src)

        meta_path = SWP_DIR / "blaze_prime.meta.json"
        self.assertTrue(meta_path.is_file(), "blaze_prime.meta.json missing")
        raw_meta = meta_path.read_text(encoding="utf-8")
        self.assertNotIn("/home/", raw_meta)
        meta = json.loads(raw_meta)
        self.assertEqual(meta["id"], "blaze_prime")
        self.assertEqual(meta["kind"], "video")
        self.assertEqual(meta["title_tr"], "Blaze Prime")
        self.assertEqual(meta["title_en"], "Blaze Prime")
        self.assertEqual(meta["entry"], "blaze_prime.webm")
        self.assertEqual(meta["transition_video"], "blaze_prime_transition.webm")
        self.assertTrue(meta["supports_transition"])
        self.assertTrue(meta["baked_ease_out"])
        self.assertEqual(meta["fps_hw"], 60)
        self.assertEqual(meta["sort_order"], 3)

    def test_packaged_media_streams_and_size_budget(self):
        files = [
            "blaze_prime.webm",
            "blaze_prime_transition.webm",
            "blaze_prime.poster.jpg",
            "blaze_prime.thumb.jpg",
            "blaze_prime.meta.json",
        ]
        total_bytes = 0
        for name in files:
            p = SWP_DIR / name
            self.assertTrue(p.is_file() and p.stat().st_size > 0, f"missing or empty: {name}")
            total_bytes += p.stat().st_size
        self.assertLessEqual(total_bytes, 14 * 1024 * 1024, f"pack too large: {total_bytes} bytes")

        for clip, expected_frames in [("blaze_prime_transition.webm", 150), ("blaze_prime.webm", 240)]:
            out = subprocess.check_output(
                [
                    "ffprobe", "-v", "error", "-select_streams", "v:0",
                    "-count_frames",
                    "-show_entries", "stream=codec_name,width,height,r_frame_rate,nb_read_frames",
                    "-of", "json", str(SWP_DIR / clip),
                ],
                text=True,
            )
            st = json.loads(out)["streams"][0]
            self.assertEqual(st["codec_name"], "vp9")
            self.assertEqual((st["width"], st["height"]), (1920, 1080))
            self.assertEqual(st["r_frame_rate"], "60/1")
            self.assertEqual(int(st["nb_read_frames"]), expected_frames)

    def test_boundary_continuity_and_loop_seam(self):
        from PIL import Image
        import tempfile

        with tempfile.TemporaryDirectory(prefix="bp-test-") as td:
            td_p = Path(td)
            trans_last = td_p / "trans_last.png"
            loop_first = td_p / "loop_first.png"
            loop_last = td_p / "loop_last.png"
            subprocess.run(
                ["ffmpeg", "-y", "-v", "error", "-sseof", "-0.04", "-i",
                 str(SWP_DIR / "blaze_prime_transition.webm"), "-frames:v", "1", str(trans_last)],
                check=True,
            )
            subprocess.run(
                ["ffmpeg", "-y", "-v", "error", "-i",
                 str(SWP_DIR / "blaze_prime.webm"), "-frames:v", "1", str(loop_first)],
                check=True,
            )
            subprocess.run(
                ["ffmpeg", "-y", "-v", "error", "-sseof", "-0.04", "-i",
                 str(SWP_DIR / "blaze_prime.webm"), "-frames:v", "1", str(loop_last)],
                check=True,
            )

            def mae(a_path: Path, b_path: Path) -> float:
                a = Image.open(a_path).convert("RGB").tobytes()
                b = Image.open(b_path).convert("RGB").tobytes()
                return sum(abs(x - y) for x, y in zip(a, b)) / len(a)

            self.assertLessEqual(mae(trans_last, loop_first), 2.5)
            self.assertLessEqual(mae(loop_last, loop_first), 3.0)


if __name__ == "__main__":
    unittest.main()
```

- [ ] **Step 2: Run test to verify it fails**

Run: `python3 -B -m unittest tests/reliability/test_blaze_prime_wallpaper.py -v`
Expected: FAIL with `AssertionError: False is not true : render_blaze_prime_blender.py missing`

- [ ] **Step 3: Implement `scripts/render_blaze_prime_blender.py`**

Follow the CLI/encoding harness of `scripts/render_super_saturn_blender.py` (`OPTIX` GPU + `AgX` High Contrast, `W=1920, H=1080, FPS=60, TRANSITION_FRAMES=150, LOOP_FRAMES=240`) with the Blaze Prime 3D scene:
- **World (`build_starfield_world`):** Pure `#000000` void with 2-tier crisp Voronoi astronomical pinpoints (`Scale=190` warm-white stars + `Scale=460` fine background star-dust so wide Frame 0 reads near-pure black with sparse stars while close-up Frame 149 reveals denser fine stars).
- **Magma-Storm Planet (`build_blaze_planet_material`):** High-subdivision sphere (`radius=2.0`, `segments=160, ring_count=80`) with domain-warped turbulent zonal storm bands (cream-white `(0.95, 0.88, 0.82)`, burnt copper-rust `(0.74, 0.20, 0.08)`, deep maroon-charcoal `(0.09, 0.02, 0.05)`), sharp fractured volcanic crust `ShaderNodeBump` (`Strength=0.32`), warm grazing atmospheric rim, and intense molten orange-red emission (`(1.0, 0.26, 0.03)` -> `(1.0, 0.58, 0.12)`, `Strength` up to `4.8`) masked into the lower-right/southern volcanic hemisphere so it blazes along the lower limb in both Reference 1 and Reference 2.
- **32-Sector Periodic 3D Asteroid Belt (`build_asteroid_belt`):** Generate 8 displaced jagged low-poly `icosphere(subdivisions=2)` rock prototypes with dusty terracotta/sandstone/basalt roughness-varied materials in `Object` coordinates. Use a Blender Geometry Nodes modifier (or mesh-instanced point cloud via `GeometryNodeInstanceOnPoints` over `Collection Info` with `Pick Instance = True`) fed by a deterministic Python-generated point-attributes mesh (`position`, `instance_index`, `rotx/y/z`, `scale`) built across `N_SECTORS = 32` identical cylindrical sectors (`r in [2.42, 4.55]`, `~750` rocks/sector = `24,000` rocks total, stratified from larger faceted inner/mid boulders `0.026..0.058` to fine outer rubble `0.010..0.024`, thickness `z in [-0.08, 0.08]`).
- **Outer Translucent Dust Arcs (`build_outer_dust_rings`):** Thin annular mesh (`r_inner=4.45, r_outer=7.60`) with subtle warm copper-ochre concentric ringlets (`alpha` peak `0.16` modulated by high-frequency radial `Noise` + fine `Voronoi` dust grain) so it stays dark/subtle in wide Reference 1 and sweeps prominently across the left frame in close-up Reference 2 while receiving the planet's sharp black shadow.
- **Lighting:** Primary `SUN` key light (`energy=15.0`, warm-white, `angle=0.45 deg`) casting crisp black planetary shadow onto the rear asteroid belt and dust rings + localized `POINT` magma bounce light placed near the planet's lower-right magma zone (`color=(1.0, 0.18, 0.04)`) so the back-right inner asteroid wall glows deep crimson in Reference 1.
- **3D Orbital Camera & Angle Flip (`apply_pose`):**
  - `Frame 0` (`phase_open=0.0`): Wide shot (`lens=50mm`), planet centered `(0, 0)`, ring root tilted diagonally (~36 deg bottom-left to top-right) with front asteroid arc crossing the lower-front hemisphere and magma glow visible below it (matching Reference 1).
  - `Frame 149` (`phase_open=1.0`): Quadratic Bezier 3D orbital fly-in climbing above/across the ring plane and pitching/panning so the planet sits in the lower-right quadrant (`~68% X, ~58% Y`), the 3D asteroid belt arches overhead from left-center to upper-right with individual sunlit rocks in sharp close-up, the black planetary shadow cuts cleanly across the upper-right rear ring, and the translucent outer dust arcs curve down the left third of the frame (matching Reference 2).
  - `Loop` (`loop_angle in [0, 2*pi)`): Asteroid belt advances `rotation_euler.z = base_spin + loop_angle / 32.0` (exact 1-sector periodic forward orbital rock stream!), while planet and camera apply subtle zero-anchored periodic breath (`sin(loop_angle)`).

- [ ] **Step 4: Render 6-frame `1920x1080` contact sheet and visually tune against Reference 1 & Reference 2**

Run:
```bash
blender --background --factory-startup --python scripts/render_blaze_prime_blender.py -- \
  --mode contact --samples 24 --contact-dir /tmp/blaze_prime_contact
```
Inspect `/tmp/blaze_prime_contact/blaze_prime_contact_sheet.png`, `blaze_prime_trans_000_wide.png`, and `blaze_prime_trans_149_closeup.png` via `read_file` alongside both user-uploaded references. Iterate camera coordinates, ring tilt, rock size/density, magma emission, and outer dust opacity until both poses match the concept art cleanly.

---

### Task 2: Full 60 FPS OptiX Production Render & Reliability Verification

**Files:**
- Create: `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/blaze_prime_transition.webm`
- Create: `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/blaze_prime.webm`
- Create: `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/blaze_prime.poster.jpg`
- Create: `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/blaze_prime.thumb.jpg`
- Create: `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/blaze_prime.meta.json`
- Test: `tests/reliability/test_blaze_prime_wallpaper.py`

**Interfaces:**
- Consumes: `scripts/render_blaze_prime_blender.py --mode all` from Task 1.
- Produces: Complete auto-discovered `blaze_prime` SolarWallpaper pack in `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/`.

- [ ] **Step 1: Render full 150-frame transition + 240-frame loop + posters + `.meta.json` on RTX 4000 OptiX**

Run:
```bash
blender --background --factory-startup --python scripts/render_blaze_prime_blender.py -- \
  --mode all --samples 24 --crf 20
```
Expected: Exits `0` using `OPTIX`, encoding `blaze_prime_transition.webm`, `blaze_prime.webm`, `blaze_prime.poster.jpg`, `blaze_prime.thumb.jpg`, and `blaze_prime.meta.json`.

- [ ] **Step 2: Visually inspect final `blaze_prime.poster.jpg` and `blaze_prime.thumb.jpg`**

Read `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/blaze_prime.poster.jpg` via `read_file` to confirm zero compression banding, crisp rocks, and clean dark space contrast.

- [ ] **Step 3: Run contract tests, full reliability suite, and RPM ownership check**

Run:
```bash
python3 -B -m unittest tests/reliability/test_blaze_prime_wallpaper.py -v && \
python3 -B -m unittest discover -s tests/reliability -p "test_*.py" -v && \
python3 -B packaging/check_ownership.py
```
Expected: All `tests/reliability` tests PASS (`OK`) and `check_ownership.py` reports `100% classified` (`owner_rpm: solarui`).

- [ ] **Step 4: Commit generator script, contract test, and `blaze_prime` wallpaper assets**

```bash
git add \
  docs/superpowers/specs/2026-12-29-blaze-prime-superwallpaper-design.md \
  docs/superpowers/plans/2026-12-29-blaze-prime-superwallpaper.md \
  scripts/render_blaze_prime_blender.py \
  tests/reliability/test_blaze_prime_wallpaper.py \
  blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/blaze_prime.webm \
  blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/blaze_prime_transition.webm \
  blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/blaze_prime.poster.jpg \
  blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/blaze_prime.thumb.jpg \
  blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/blaze_prime.meta.json
git commit -m "feat(wallpapers): add 60fps blaze_prime 3D asteroid-ringed magma planet SuperWallpaper"
```

---

### Task 3: Repo Smoke Assertions & Live Wayland Playback / UI Verification

**Files:**
- Modify: `packaging/verify-repo.sh:296-304`

**Interfaces:**
- Consumes: `blaze_prime*` runtime assets from Task 2.
- Produces: Repo verification assertions for `blaze_prime` and live Wayland visual proof in `solar-settings`, `solarwallpaper-transition`, and `solarwallpaper-bg`.

- [ ] **Step 1: Add `blaze_prime` asset assertions to `packaging/verify-repo.sh`**

In `packaging/verify-repo.sh` right after the `super_earth.poster.jpg` check, add:
```bash
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/blaze_prime.webm
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/blaze_prime_transition.webm
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/blaze_prime.meta.json
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/blaze_prime.poster.jpg
  test -s /usr/share/backgrounds/blazeos/solarwallpapers/blaze_prime.thumb.jpg
```
Run `bash -n packaging/verify-repo.sh` (Expected: exit `0`).

- [ ] **Step 2: Verify live Wayland discovery in `solar-settings --tab solarwallpaper` and live 60 FPS playback**

Stage/symlink `blaze_prime*` into `$HOME/.local/share/solarui/solarwallpapers/` (temporarily for non-root host live test, cleaned up immediately after) or test against the overlay QML Shells:
1. Launch `solar-settings --tab solarwallpaper` on the active Wayland display, capture a `grim` screenshot, and inspect via `read_file` to confirm **`Blaze Prime`** appears as the top/first card with its thumbnail and `SuperWallpaper` badge.
2. Run `quickshell --path blazeos_custom_apps/usr/share/solarui/solarwallpaper-transition` and `quickshell --path blazeos_custom_apps/usr/share/solarui/solarwallpaper-bg` pointing `SOLAR_RUNTIME_DIR` at `blaze_prime_transition.webm` and `blaze_prime.webm`, capture `grim` proof, verify zero QML/Shader/VA-API errors, and clean up temporary user drop-in symlinks.

- [ ] **Step 3: Commit `packaging/verify-repo.sh` update and run `trust-reviewer` audit**

```bash
git add packaging/verify-repo.sh
git commit -m "test(packaging): verify blaze_prime SuperWallpaper assets in verify-repo.sh"
```
Invoke `trust-reviewer` across the new commits to confirm `REVIEW blocker=0`.

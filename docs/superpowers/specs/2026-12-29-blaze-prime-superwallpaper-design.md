# Blaze Prime (Kor Gezegen) 3D SuperWallpaper — Short Design

**Date:** 2026-12-29  
**Scope:** Small, self-contained asset addition (1 Blender OptiX generator script + 5 auto-discovered SolarWallpaper runtime assets; zero Rust/QML code changes).

## 1. Intent & Why

Create BlazeOS's signature flagship 3D planetary SuperWallpaper (`blaze_prime`, display title **Blaze Prime**) directly modeled on the user's two supplied 2000x1125 concept artworks:

- **Reference 1 (Lock / SDDM Frame 0 — Wide Centered Hero):** Deep volcanic/gas-giant exoplanet centered in near-pure `#000000` space with sparse dim stars. Turbulent cream-white, rust-red, and dark maroon-violet horizontal storm bands wrap the upper-left lit hemisphere while the lower-right limb radiates intense molten ember-orange magma glow. A dense, chunky **3D rocky asteroid rubble belt** (thousands of individual faceted rocks, not a smooth Saturn sheet) cuts diagonally (~35 deg, bottom-left to top-right) across the lower front face of the planet, catching warm red underglow on the back-right arc behind the planet's sharp curved shadow.
- **Reference 2 (Desktop Resting Pose & Loop Frame 0 — Orbital Close-Up Angle Shift):** The camera orbits closer and climbs above the ring plane while swinging sideways. The planet now anchors the **lower-right quadrant** (~68% X, ~58% Y), revealing razor-sharp crust/storm fractures and glowing molten ember under-regions while freeing the upper-left desktop for icons and windows. The 3D asteroid rubble belt now arches dramatically **over the top and forward toward the camera**, displaying a crisp black planetary shadow cast across the rear ring, **delicate multi-band translucent outer dust arcs** sweeping around the left side of the frame, and a richer crisp deep-space starfield.

## 2. Approaches Considered

1. **Approach A — True 3D Blender Cycles OptiX Reconstruction (Chosen):** Rebuild the planet, volcanic storm/crust shader, Geometry Nodes 3D rocky asteroid belt (tens of thousands of instanced irregular faceted rocks with varied albedo/roughness + subtle orbital motion), translucent outer dust rings, dual-light sun + ember bounce rig, and deep starfield in Blender 5.x Cycles OptiX. Animate a true 3D orbital camera fly-in + angle flip from Reference 1's exact pose to Reference 2's exact pose.
   - *Why chosen:* Preserves razor-sharp rock and crust detail across the full 3D orbital angle flip with zero morph smearing, delivers genuine 3D parallax and rock occlusion behind/in front of the planet, and produces a seamless continuous 60 FPS loop where rocks drift organically in orbit.
2. **Approach B — 2.5D Projection / Morph of Original JPEGs (Rejected):** Project the two static 2000x1125 JPEGs onto depth maps with a masked transition.
   - *Why rejected:* The angle flip reverses ring-over-planet occlusion (front-bottom -> top-arching) and reveals new outer dust arcs and rock faces absent from Image 1; 2D morphing blurs the asteroid granules and fakes the 3D rotation.

## 3. Architecture & Technical Calls

- **Wallpaper ID & Metadata (Our Call):**
  - `id`: `blaze_prime` (`title_tr`: `"Blaze Prime"`, `title_en`: `"Blaze Prime"`, `sort_order`: `3` — placed first in the SolarSettings gallery ahead of `super_saturn` (5) and `super_earth` (7), keeping all existing wallpapers untouched).
  - Runtime directory: `blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers/` (`blaze_prime.webm`, `blaze_prime_transition.webm`, `blaze_prime.poster.jpg`, `blaze_prime.thumb.jpg`, `blaze_prime.meta.json`).
  - Zero Rust/QML edits required; `discover_solarwallpapers_in` auto-discovers `blaze_prime.meta.json` (`kind: "video"`, `supports_transition: true`, `baked_ease_out: true`, `fps_hw: 60`, `fps_sw: 12`).
- **3D Scene Architecture (`scripts/render_blaze_prime_blender.py`):**
  - **Planet Core & Surface:** High-subdivision sphere (`uv_sphere` / `icosphere` subdivided smooth) with multi-octave domain-warped procedural shader combining turbulent banded cream/rust/deep-plum storm strata, sharp fractured crust micro-bump (`Bump` + high-frequency Voronoi/Noise ridges), dark-side shadow roll-off, and warm subsurface/emissive molten orange-red magma glow concentrated in the southern/lower-right equatorial belt + thin warm atmospheric rim shell.
  - **3D Rocky Asteroid Belt (Key Visual Signature):** Blender Geometry Nodes distributing ~18,000–30,000 instanced 3D rock meshes (collection of 6–8 distinct displaced jagged low-poly asteroid prototypes) across an elliptical-annular slab with radial density falloff, size stratification (larger hero boulders on inner/front edge, fine gravel pebbles toward outer rim), per-instance random rotation/scale, and warm dusty terracotta/sandstone/charcoal rock shaders that catch both sunlight and the planet's red underglow.
  - **Outer Translucent Dust Arcs (Reference 2 Left Sweep):** Dedicated thin annular shader disc extending beyond the rocky belt with fine concentric dust ringlets and micro-speckle alpha so it remains subtle/invisible in the wide high-contrast Reference 1 framing yet sweeps gracefully across the left third of the frame once the camera orbits into Reference 2's close-up angle.
  - **Lighting & Planetary Shadow:** Hard directional key Sun casting a razor-sharp black planetary shadow onto the rear asteroid belt and dust arcs, paired with a warm localized magma rim/bounce light illuminating the back-right inner asteroid wall in deep glowing crimson just like Reference 1.
  - **Deterministic Boundary Lock (`apply_pose(rig, phase_open, loop_angle)`):**
    - `blaze_prime_transition.webm`: `150` frames (`2.5s @ 60fps`), `phase_open` follows smooth cubic ease-out (`0.0 -> 1.0`), `loop_angle = 0.0`. Frame 0 = Reference 1; Frame 149 = Reference 2.
    - `blaze_prime.webm`: `240` frames (`4.0s @ 60fps`), `phase_open = 1.0`, `loop_angle = 2*pi * f / 240.0`. Periodic camera micro-breathe + seamless asteroid orbital flow (using periodic rotation/azimuth wrap or twin-phase rock motion anchored at `loop_angle == 0`) so `MAE(trans_149, loop_0) <= 1.5/255` and `MAE(loop_239, loop_0) <= 1.5/255`.

## 4. Goals, Non-Goals & Anti-Goals

- **Goals:** Visual parity on both Reference 1 (Frame 0) and Reference 2 (Frame 149) validated via 6-frame `1920x1080` contact-sheet visual gate BEFORE full rendering; crisp 1080p 60 FPS VP9 CRF 20 output (~6–10 MiB combined, keeping `solarui` RPM well below GitHub's 100 MiB ceiling); zero-CPU idle SuperWallpaper (`Transition`) + seamless `Loop` + `"Boyut değiştiriliyor..."` rewind/forward compatibility.
- **Non-Goals:** Replacing `super_saturn` or `super_earth`, editing Rust/QML runtime code, or bundling raw `.blend`/PNG frames into the OS image.
- **Anti-Goals:** Flat smooth Saturn rings instead of genuine 3D rocky asteroids; blurry 2D crossfades; visible jump between `trans_149` and `loop_0`; washed-out grey space background; or exceeding the RPM size budget.

## 5. Verification Plan

1. **Contact-Sheet Visual Gate (Iterative):** Render `trans_000` (Reference 1 match), `trans_045`, `trans_090`, `trans_149` (Reference 2 match), `loop_060`, `loop_180` at `1920x1080` and inspect side-by-side against both uploaded references until rock density, planet magma/storm texture, shadow, outer dust arcs, and camera framing match at flagship quality.
2. **Full 60 FPS OptiX Render & Boundary Lock Check:** Render 150 transition + 240 loop frames on RTX 4000 OptiX, encode VP9 CRF 20, verify `MAE(trans_149, loop_0)` and `MAE(loop_239, loop_0)`, generate `poster.jpg` & `thumb.jpg` (`640x360`), and verify combined size (`<= 12 MiB`).
3. **Live Wayland & Packaging Checks:** Verify VA-API hardware decode & playback in `solarwallpaper-bg` and `solarwallpaper-transition`, verify `solar-settings --tab solarwallpaper` card discovery, and run `packaging/check_ownership.py` + zero `/home/<user>` path check.

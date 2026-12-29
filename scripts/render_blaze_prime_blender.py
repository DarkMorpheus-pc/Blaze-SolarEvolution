#!/usr/bin/env python3
"""Deterministic Blender 5.x Cycles OptiX renderer for BlazeOS
SolarWallpaper `blaze_prime` (Blaze Prime).

100% procedural 3D scene (zero external copyrighted textures).
Produces two boundary-locked 1920x1080 @ 60fps VP9 (CRF 20) clips:
  - blaze_prime_transition.webm (150 frames = 2.5s, baked cubic ease-out):
      Frame 0   = centered wide volcanic-storm gas giant with porous 3D rocky asteroid
                  belt cutting diagonally (/ +34 deg, bottom-left to top-right) across
                  the lower-front face, crimson magma-lit shadowed rear inner pocket,
                  and blazing molten scarlet-orange southern limb in pure black space
      Frame 149 = orbital close-up from below the ring plane (-31 deg) placing the full
                  round planet in the lower-right quadrant (~67% X, ~62% Y) while 22,200
                  high-contrast 3D golden-terracotta boulders arch overhead past the
                  top-right border, crisp black planetary shadow cuts across the 2-o'clock
                  rear ring, and silky multi-band smoky copper outer dust arcs sweep
                  down the left third of the frame
  - blaze_prime.webm (240 frames = 4.0s):
      Seamless 12-sector (30 deg/loop) periodic forward orbital asteroid flow + gentle
      camera drift starting and ending on Frame 149 bit-for-bit.
"""

from __future__ import annotations

import argparse
import json
import math
import random
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import bmesh
import bpy
from mathutils import Quaternion, Vector

SCRIPT_PATH = Path(__file__).resolve()
REPO_ROOT = SCRIPT_PATH.parent.parent
DEFAULT_OUT_DIR = REPO_ROOT / "blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers"

W, H = 1920, 1080
FPS = 60
TRANSITION_FRAMES = 150  # 2.5s @ 60fps with baked smooth cubic ease-out
LOOP_FRAMES = 240        # 4.0s @ 60fps seamless periodic orbital flow
N_SECTORS = 12           # Large 30-deg sectors (1,850 unique rocks/sector -> zero radial spokes!)


def parse_args() -> argparse.Namespace:
    argv = sys.argv
    if "--" in argv:
        argv = argv[argv.index("--") + 1 :]
    else:
        argv = []
    parser = argparse.ArgumentParser(description="Render BlazeOS blaze_prime 3D wallpaper")
    parser.add_argument(
        "--mode",
        choices=["contact", "transition", "loop", "all"],
        default="contact",
    )
    parser.add_argument("--samples", type=int, default=18)
    parser.add_argument("--crf", type=int, default=43)
    parser.add_argument("--out-dir", type=Path, default=DEFAULT_OUT_DIR)
    parser.add_argument("--contact-dir", type=Path, default=None)
    return parser.parse_args(argv)


def configure_cycles_optix(scene: bpy.types.Scene, samples: int) -> str:
    scene.render.engine = "CYCLES"
    scene.cycles.samples = samples
    scene.cycles.use_adaptive_sampling = True
    scene.cycles.adaptive_threshold = 0.026
    scene.cycles.use_denoising = True
    scene.cycles.max_bounces = 2
    scene.cycles.diffuse_bounces = 1
    scene.cycles.glossy_bounces = 1
    scene.cycles.transmission_bounces = 0
    scene.cycles.transparent_max_bounces = 2
    scene.cycles.volume_bounces = 0
    scene.cycles.sample_clamp_direct = 14.0
    scene.cycles.sample_clamp_indirect = 3.5
    scene.render.use_persistent_data = True

    prefs = bpy.context.preferences.addons["cycles"].preferences
    backend_used = "CPU"
    for candidate in ("OPTIX", "CUDA"):
        try:
            prefs.compute_device_type = candidate
            prefs.get_devices()
            gpu_found = False
            for dev in prefs.devices:
                if dev.type == candidate:
                    dev.use = True
                    gpu_found = True
                else:
                    dev.use = False
            if gpu_found:
                scene.cycles.device = "GPU"
                if candidate == "OPTIX":
                    try:
                        scene.cycles.denoiser = "OPTIX"
                    except Exception:
                        scene.cycles.denoiser = "OPENIMAGEDENOISE"
                backend_used = candidate
                break
        except Exception:
            continue

    if backend_used == "CPU":
        scene.cycles.device = "CPU"
        try:
            scene.cycles.denoiser = "OPENIMAGEDENOISE"
        except Exception:
            pass

    scene.view_settings.view_transform = "AgX"
    for look_name in ("AgX - High Contrast", "AgX - Medium High Contrast", "None"):
        try:
            scene.view_settings.look = look_name
            break
        except Exception:
            continue
    scene.view_settings.exposure = -0.18
    scene.view_settings.gamma = 1.0

    scene.render.resolution_x = W
    scene.render.resolution_y = H
    scene.render.resolution_percentage = 100
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGB"
    scene.render.image_settings.color_depth = "8"
    scene.render.dither_intensity = 1.0
    return backend_used


def clear_scene() -> None:
    bpy.ops.wm.read_factory_settings(use_empty=True)


def build_starfield_world(scene: bpy.types.Scene) -> bpy.types.Node:
    """Pure #000000 OLED space void with crisp multi-scale astronomical pinpoints.
    Returns a Value node scaling fine star-dust brightness from subtle (Frame 0)
    to rich cosmic depth (Frame 149)."""
    world = bpy.data.worlds.new("BlazePrimeStars")
    scene.world = world
    nt = world.node_tree
    nodes = nt.nodes
    links = nt.links
    nodes.clear()

    out = nodes.new("ShaderNodeOutputWorld")
    bg = nodes.new("ShaderNodeBackground")
    bg.inputs["Strength"].default_value = 1.0

    tex_coord = nodes.new("ShaderNodeTexCoord")

    # Tier 1: Sparse bright stars
    vor1 = nodes.new("ShaderNodeTexVoronoi")
    vor1.inputs["Scale"].default_value = 170.0
    vor1.inputs["Randomness"].default_value = 1.0
    links.new(tex_coord.outputs["Generated"], vor1.inputs["Vector"])

    ramp1 = nodes.new("ShaderNodeValToRGB")
    ramp1.color_ramp.elements[0].position = 0.0
    ramp1.color_ramp.elements[0].color = (2.30, 2.15, 2.00, 1.0)
    ramp1.color_ramp.elements[1].position = 0.058
    ramp1.color_ramp.elements[1].color = (0.0, 0.0, 0.0, 1.0)
    links.new(vor1.outputs["Distance"], ramp1.inputs["Fac"])

    # Tier 2: Dense fine star-dust field modulated smoothly across the dive
    vor2 = nodes.new("ShaderNodeTexVoronoi")
    vor2.inputs["Scale"].default_value = 395.0
    vor2.inputs["Randomness"].default_value = 1.0
    links.new(tex_coord.outputs["Generated"], vor2.inputs["Vector"])

    ramp2 = nodes.new("ShaderNodeValToRGB")
    ramp2.color_ramp.elements[0].position = 0.0
    ramp2.color_ramp.elements[0].color = (1.35, 1.38, 1.52, 1.0)
    ramp2.color_ramp.elements[1].position = 0.058
    ramp2.color_ramp.elements[1].color = (0.0, 0.0, 0.0, 1.0)
    links.new(vor2.outputs["Distance"], ramp2.inputs["Fac"])

    star_reveal = nodes.new("ShaderNodeValue")
    star_reveal.name = "StarDustReveal"
    star_reveal.outputs[0].default_value = 0.35

    add1 = nodes.new("ShaderNodeMix")
    add1.data_type = "RGBA"
    add1.blend_type = "ADD"
    links.new(star_reveal.outputs[0], add1.inputs["Factor"])
    links.new(ramp1.outputs["Color"], add1.inputs["A"])
    links.new(ramp2.outputs["Color"], add1.inputs["B"])

    links.new(add1.outputs["Result"], bg.inputs["Color"])
    links.new(bg.outputs["Background"], out.inputs["Surface"])
    return star_reveal


def build_blaze_planet_material(sun_dir: Vector) -> bpy.types.Material:
    """Broad painterly storm bands + fractured jasper crust + blazing fiery
    scarlet-orange magma southern/lower-right hemisphere."""
    mat = bpy.data.materials.new("BlazePrimePlanetMat")
    nt = mat.node_tree
    nodes = nt.nodes
    links = nt.links
    nodes.clear()

    out = nodes.new("ShaderNodeOutputMaterial")
    bsdf = nodes.new("ShaderNodeBsdfPrincipled")
    bsdf.inputs["Roughness"].default_value = 0.86

    tex = nodes.new("ShaderNodeTexCoord")
    geom = nodes.new("ShaderNodeNewGeometry")
    sep = nodes.new("ShaderNodeSeparateXYZ")
    links.new(tex.outputs["Object"], sep.inputs["Vector"])

    # Broad sweeping zonal storm slabs
    broad_map = nodes.new("ShaderNodeMapping")
    broad_map.inputs["Scale"].default_value = (0.32, 0.32, 2.55)
    links.new(tex.outputs["Object"], broad_map.inputs["Vector"])

    broad_storm = nodes.new("ShaderNodeTexNoise")
    broad_storm.inputs["Scale"].default_value = 1.75
    broad_storm.inputs["Detail"].default_value = 12.0
    broad_storm.inputs["Roughness"].default_value = 0.56
    broad_storm.inputs["Distortion"].default_value = 0.65
    links.new(broad_map.outputs["Vector"], broad_storm.inputs["Vector"])

    # Medium wind-shear storm streaks
    shear_map = nodes.new("ShaderNodeMapping")
    shear_map.inputs["Scale"].default_value = (0.52, 0.52, 5.20)
    links.new(tex.outputs["Object"], shear_map.inputs["Vector"])

    shear_noise = nodes.new("ShaderNodeTexNoise")
    shear_noise.inputs["Scale"].default_value = 3.10
    shear_noise.inputs["Detail"].default_value = 14.0
    shear_noise.inputs["Roughness"].default_value = 0.64
    shear_noise.inputs["Distortion"].default_value = 0.85
    links.new(shear_map.outputs["Vector"], shear_noise.inputs["Vector"])

    # Fine tectonic jasper crust / marbled cliff detail
    crust_map = nodes.new("ShaderNodeMapping")
    crust_map.inputs["Scale"].default_value = (1.05, 1.05, 2.20)
    links.new(tex.outputs["Object"], crust_map.inputs["Vector"])

    crust_noise = nodes.new("ShaderNodeTexNoise")
    crust_noise.inputs["Scale"].default_value = 6.80
    crust_noise.inputs["Detail"].default_value = 15.0
    crust_noise.inputs["Roughness"].default_value = 0.72
    crust_noise.inputs["Distortion"].default_value = 1.15
    links.new(crust_map.outputs["Vector"], crust_noise.inputs["Vector"])

    vor_edge = nodes.new("ShaderNodeTexVoronoi")
    vor_edge.feature = "DISTANCE_TO_EDGE"
    vor_edge.inputs["Scale"].default_value = 4.6
    vor_edge.inputs["Randomness"].default_value = 0.95
    links.new(broad_storm.outputs["Color"], vor_edge.inputs["Vector"])

    lat_map = nodes.new("ShaderNodeMapRange")
    lat_map.inputs["From Min"].default_value = -2.0
    lat_map.inputs["From Max"].default_value = 2.0
    lat_map.inputs["To Min"].default_value = 0.0
    lat_map.inputs["To Max"].default_value = 1.0
    links.new(sep.outputs["Z"], lat_map.inputs["Value"])

    p1 = nodes.new("ShaderNodeMath")
    p1.operation = "MULTIPLY_ADD"
    p1.inputs[1].default_value = 0.34
    links.new(broad_storm.outputs["Fac"], p1.inputs[0])
    links.new(lat_map.outputs["Result"], p1.inputs[2])

    p2 = nodes.new("ShaderNodeMath")
    p2.operation = "MULTIPLY_ADD"
    p2.inputs[1].default_value = 0.22
    links.new(shear_noise.outputs["Fac"], p2.inputs[0])
    links.new(p1.outputs["Value"], p2.inputs[2])

    p3 = nodes.new("ShaderNodeMath")
    p3.operation = "MULTIPLY_ADD"
    p3.inputs[1].default_value = 0.09
    links.new(crust_noise.outputs["Fac"], p3.inputs[0])
    links.new(p2.outputs["Value"], p3.inputs[2])

    lat_norm = nodes.new("ShaderNodeMapRange")
    lat_norm.clamp = True
    lat_norm.inputs["From Min"].default_value = 0.14
    lat_norm.inputs["From Max"].default_value = 1.18
    lat_norm.inputs["To Min"].default_value = 0.0
    lat_norm.inputs["To Max"].default_value = 1.0
    links.new(p3.outputs["Value"], lat_norm.inputs["Value"])

    ramp = nodes.new("ShaderNodeValToRGB")
    cr = ramp.color_ramp
    cr.interpolation = "LINEAR"
    stops = [
        (0.04, (0.14, 0.008, 0.002, 1.0)),
        (0.20, (0.72, 0.110, 0.020, 1.0)),
        (0.31, (0.95, 0.890, 0.840, 1.0)),
        (0.42, (0.64, 0.140, 0.040, 1.0)),
        (0.50, (0.92, 0.840, 0.790, 1.0)),
        (0.57, (0.04, 0.006, 0.026, 1.0)),
        (0.65, (0.07, 0.012, 0.036, 1.0)),
        (0.73, (0.58, 0.120, 0.038, 1.0)),
        (0.82, (0.94, 0.870, 0.820, 1.0)),
        (0.90, (0.46, 0.085, 0.028, 1.0)),
        (0.97, (0.11, 0.016, 0.022, 1.0)),
    ]
    cr.elements[0].position, cr.elements[0].color = stops[0]
    cr.elements[1].position, cr.elements[1].color = stops[-1]
    for pos, col in stops[1:-1]:
        el = cr.elements.new(pos)
        el.color = col
    links.new(lat_norm.outputs["Result"], ramp.inputs["Fac"])

    crack_mask = nodes.new("ShaderNodeMapRange")
    crack_mask.clamp = True
    crack_mask.inputs["From Min"].default_value = 0.008
    crack_mask.inputs["From Max"].default_value = 0.042
    crack_mask.inputs["To Min"].default_value = 0.86
    crack_mask.inputs["To Max"].default_value = 0.0
    links.new(vor_edge.outputs["Distance"], crack_mask.inputs["Value"])

    cracked_col = nodes.new("ShaderNodeMix")
    cracked_col.data_type = "RGBA"
    cracked_col.inputs["B"].default_value = (0.035, 0.005, 0.010, 1.0)
    links.new(crack_mask.outputs["Result"], cracked_col.inputs["Factor"])
    links.new(ramp.outputs["Color"], cracked_col.inputs["A"])

    # Tilt magma zone slightly up toward (+X, -Z) so the lower-right crescent peeking
    # below the front asteroid belt in Frame 0 blazes molten orange-red just like Ref 1!
    x_bias = nodes.new("ShaderNodeMath")
    x_bias.operation = "MULTIPLY_ADD"
    x_bias.inputs[1].default_value = -0.075
    links.new(sep.outputs["X"], x_bias.inputs[0])
    links.new(p1.outputs["Value"], x_bias.inputs[2])

    magma_zone = nodes.new("ShaderNodeMapRange")
    magma_zone.clamp = True
    magma_zone.inputs["From Min"].default_value = 0.54
    magma_zone.inputs["From Max"].default_value = 0.22
    magma_zone.inputs["To Min"].default_value = 0.0
    magma_zone.inputs["To Max"].default_value = 1.0
    links.new(x_bias.outputs["Value"], magma_zone.inputs["Value"])

    # Deep blood-crimson tint slightly broader than magma emission so white sunlight
    # warms into rich volcanic crimson instead of pale peach!
    crimson_tint_zone = nodes.new("ShaderNodeMapRange")
    crimson_tint_zone.clamp = True
    crimson_tint_zone.inputs["From Min"].default_value = 0.62
    crimson_tint_zone.inputs["From Max"].default_value = 0.30
    crimson_tint_zone.inputs["To Min"].default_value = 0.0
    crimson_tint_zone.inputs["To Max"].default_value = 0.88
    links.new(x_bias.outputs["Value"], crimson_tint_zone.inputs["Value"])

    warmed_col = nodes.new("ShaderNodeMix")
    warmed_col.data_type = "RGBA"
    warmed_col.blend_type = "MULTIPLY"
    warmed_col.inputs["B"].default_value = (0.85, 0.08, 0.02, 1.0)
    links.new(crimson_tint_zone.outputs["Result"], warmed_col.inputs["Factor"])
    links.new(cracked_col.outputs["Result"], warmed_col.inputs["A"])

    final_base = nodes.new("ShaderNodeMix")
    final_base.data_type = "RGBA"
    final_base.inputs["B"].default_value = (0.035, 0.002, 0.0005, 1.0)
    links.new(magma_zone.outputs["Result"], final_base.inputs["Factor"])
    links.new(warmed_col.outputs["Result"], final_base.inputs["A"])
    links.new(final_base.outputs["Result"], bsdf.inputs["Base Color"])

    spec_map = nodes.new("ShaderNodeMapRange")
    spec_map.clamp = True
    spec_map.inputs["From Min"].default_value = 0.0
    spec_map.inputs["From Max"].default_value = 1.0
    spec_map.inputs["To Min"].default_value = 0.12
    spec_map.inputs["To Max"].default_value = 0.01
    links.new(magma_zone.outputs["Result"], spec_map.inputs["Value"])
    links.new(spec_map.outputs["Result"], bsdf.inputs["Specular IOR Level"])

    bump_h = nodes.new("ShaderNodeMath")
    bump_h.operation = "MULTIPLY_ADD"
    bump_h.inputs[1].default_value = 0.55
    links.new(crust_noise.outputs["Fac"], bump_h.inputs[0])
    links.new(vor_edge.outputs["Distance"], bump_h.inputs[2])

    bump = nodes.new("ShaderNodeBump")
    bump.inputs["Strength"].default_value = 0.36
    bump.inputs["Distance"].default_value = 0.020
    links.new(bump_h.outputs["Value"], bump.inputs["Height"])
    links.new(bump.outputs["Normal"], bsdf.inputs["Normal"])

    # Blazing volcanic magma emission with fiery orange-gold veins & dark crust islands
    lava_pat = nodes.new("ShaderNodeMath")
    lava_pat.operation = "MULTIPLY"
    links.new(crust_noise.outputs["Fac"], lava_pat.inputs[0])
    links.new(shear_noise.outputs["Fac"], lava_pat.inputs[1])

    lava_veins = nodes.new("ShaderNodeMapRange")
    lava_veins.clamp = True
    lava_veins.inputs["From Min"].default_value = 0.07
    lava_veins.inputs["From Max"].default_value = 0.50
    lava_veins.inputs["To Min"].default_value = 0.25
    lava_veins.inputs["To Max"].default_value = 1.0
    links.new(lava_pat.outputs["Value"], lava_veins.inputs["Value"])

    magma_intensity = nodes.new("ShaderNodeMath")
    magma_intensity.operation = "MULTIPLY"
    links.new(magma_zone.outputs["Result"], magma_intensity.inputs[0])
    links.new(lava_veins.outputs["Result"], magma_intensity.inputs[1])

    magma_col_ramp = nodes.new("ShaderNodeValToRGB")
    mcr = magma_col_ramp.color_ramp
    mcr.elements[0].position = 0.10
    mcr.elements[0].color = (0.58, 0.010, 0.0005, 1.0)
    mc1 = mcr.elements.new(0.52)
    mc1.color = (1.00, 0.068, 0.0015, 1.0)
    mcr.elements[1].position = 0.92
    mcr.elements[1].color = (1.00, 0.215, 0.0050, 1.0)
    links.new(magma_intensity.outputs["Value"], magma_col_ramp.inputs["Fac"])

    magma_str = nodes.new("ShaderNodeMath")
    magma_str.operation = "MULTIPLY"
    magma_str.inputs[1].default_value = 2.65
    links.new(magma_intensity.outputs["Value"], magma_str.inputs[0])

    # Delicate warm sunlit atmospheric grazing halo
    sun_vec = nodes.new("ShaderNodeCombineXYZ")
    sn = sun_dir.normalized()
    sun_vec.inputs["X"].default_value = sn.x
    sun_vec.inputs["Y"].default_value = sn.y
    sun_vec.inputs["Z"].default_value = sn.z

    dot_sun = nodes.new("ShaderNodeVectorMath")
    dot_sun.operation = "DOT_PRODUCT"
    links.new(geom.outputs["Normal"], dot_sun.inputs[0])
    links.new(sun_vec.outputs["Vector"], dot_sun.inputs[1])

    sun_wrap = nodes.new("ShaderNodeMapRange")
    sun_wrap.clamp = True
    sun_wrap.inputs["From Min"].default_value = -0.10
    sun_wrap.inputs["From Max"].default_value = 0.65
    sun_wrap.inputs["To Min"].default_value = 0.0
    sun_wrap.inputs["To Max"].default_value = 1.0
    links.new(dot_sun.outputs["Value"], sun_wrap.inputs["Value"])

    lw_rim = nodes.new("ShaderNodeLayerWeight")
    lw_rim.inputs["Blend"].default_value = 0.42
    rim_pow = nodes.new("ShaderNodeMath")
    rim_pow.operation = "POWER"
    rim_pow.inputs[1].default_value = 5.4
    links.new(lw_rim.outputs["Facing"], rim_pow.inputs[0])

    rim_str = nodes.new("ShaderNodeMath")
    rim_str.operation = "MULTIPLY"
    links.new(rim_pow.outputs["Value"], rim_str.inputs[0])
    links.new(sun_wrap.outputs["Result"], rim_str.inputs[1])

    rim_gain = nodes.new("ShaderNodeMath")
    rim_gain.operation = "MULTIPLY"
    rim_gain.inputs[1].default_value = 1.25
    links.new(rim_str.outputs["Value"], rim_gain.inputs[0])

    tot_emit_str = nodes.new("ShaderNodeMath")
    tot_emit_str.operation = "ADD"
    links.new(magma_str.outputs["Value"], tot_emit_str.inputs[0])
    links.new(rim_gain.outputs["Value"], tot_emit_str.inputs[1])

    non_magma = nodes.new("ShaderNodeMath")
    non_magma.operation = "SUBTRACT"
    non_magma.use_clamp = True
    non_magma.inputs[0].default_value = 1.0
    links.new(magma_zone.outputs["Result"], non_magma.inputs[1])

    limb_only = nodes.new("ShaderNodeMath")
    limb_only.operation = "MULTIPLY"
    limb_only.use_clamp = True
    links.new(rim_gain.outputs["Value"], limb_only.inputs[0])
    links.new(non_magma.outputs["Value"], limb_only.inputs[1])

    emit_col = nodes.new("ShaderNodeMix")
    emit_col.data_type = "RGBA"
    emit_col.inputs["B"].default_value = (1.00, 0.78, 0.64, 1.0)
    links.new(limb_only.outputs["Value"], emit_col.inputs["Factor"])
    links.new(magma_col_ramp.outputs["Color"], emit_col.inputs["A"])

    links.new(emit_col.outputs["Result"], bsdf.inputs["Emission Color"])
    links.new(tot_emit_str.outputs["Value"], bsdf.inputs["Emission Strength"])
    links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])
    return mat


def build_asteroid_rock_material() -> bpy.types.Material:
    """Warm toasted golden-terracotta / amber-copper 3D boulder shader in local Object
    coordinates (richer amber-gold warmth matching Reference 2, zero chalkiness)."""
    mat = bpy.data.materials.new("BlazeAsteroidRockMat")
    nt = mat.node_tree
    nodes = nt.nodes
    links = nt.links
    nodes.clear()

    out = nodes.new("ShaderNodeOutputMaterial")
    bsdf = nodes.new("ShaderNodeBsdfPrincipled")
    bsdf.inputs["Roughness"].default_value = 0.78
    bsdf.inputs["Specular IOR Level"].default_value = 0.22

    tex = nodes.new("ShaderNodeTexCoord")

    rock_noise = nodes.new("ShaderNodeTexNoise")
    rock_noise.inputs["Scale"].default_value = 4.5
    rock_noise.inputs["Detail"].default_value = 6.0
    rock_noise.inputs["Roughness"].default_value = 0.65
    links.new(tex.outputs["Object"], rock_noise.inputs["Vector"])

    col_ramp = nodes.new("ShaderNodeValToRGB")
    cr = col_ramp.color_ramp
    cr.elements[0].position = 0.18
    cr.elements[0].color = (0.36, 0.14, 0.07, 1.0)  # Deep toasted umber
    mid = cr.elements.new(0.52)
    mid.color = (0.78, 0.36, 0.18, 1.0)              # Rich copper-amber boulder
    cr.elements[1].position = 0.85
    cr.elements[1].color = (0.96, 0.56, 0.32, 1.0)  # Warm golden-apricot sunlit crest
    links.new(rock_noise.outputs["Fac"], col_ramp.inputs["Fac"])
    links.new(col_ramp.outputs["Color"], bsdf.inputs["Base Color"])

    bump = nodes.new("ShaderNodeBump")
    bump.inputs["Strength"].default_value = 0.34
    bump.inputs["Distance"].default_value = 0.035
    links.new(rock_noise.outputs["Fac"], bump.inputs["Height"])
    links.new(bump.outputs["Normal"], bsdf.inputs["Normal"])

    translucent = nodes.new("ShaderNodeBsdfTranslucent")
    links.new(col_ramp.outputs["Color"], translucent.inputs["Color"])

    mix_sh = nodes.new("ShaderNodeMixShader")
    mix_sh.inputs["Fac"].default_value = 0.05
    links.new(bsdf.outputs["BSDF"], mix_sh.inputs[1])
    links.new(translucent.outputs["BSDF"], mix_sh.inputs[2])

    links.new(mix_sh.outputs["Shader"], out.inputs["Surface"])
    return mat


def create_asteroid_prototypes(scene: bpy.types.Scene, rock_mat: bpy.types.Material) -> bpy.types.Collection:
    """Create 8 distinct sculpted asteroid boulder meshes (subdivisions=2)."""
    proto_col = bpy.data.collections.new("AsteroidPrototypes")
    scene.collection.children.link(proto_col)

    for lc in bpy.context.view_layer.layer_collection.children:
        if lc.collection == proto_col:
            lc.exclude = True
            break

    rng = random.Random(20261229)
    for idx in range(8):
        mesh = bpy.data.meshes.new(f"RockProtoMesh_{idx}")
        bm = bmesh.new()
        bmesh.ops.create_icosphere(bm, subdivisions=2, radius=1.0)
        sx = rng.uniform(0.85, 1.24)
        sy = rng.uniform(0.82, 1.18)
        sz = rng.uniform(0.74, 1.08)
        phase_a = rng.uniform(0.0, 10.0)
        phase_b = rng.uniform(0.0, 10.0)
        for v in bm.verts:
            p = v.co
            crag = (
                0.18 * math.sin(3.0 * p.x + phase_a) * math.cos(2.6 * p.y + phase_b)
                + 0.13 * math.cos(4.1 * p.z - phase_a)
                + rng.uniform(-0.08, 0.08)
            )
            scale_r = max(0.60, 1.0 + crag)
            v.co = Vector((p.x * sx * scale_r, p.y * sy * scale_r, p.z * sz * scale_r))
        bm.to_mesh(mesh)
        bm.free()
        for poly in mesh.polygons:
            poly.use_smooth = False
        mesh.materials.append(rock_mat)

        obj = bpy.data.objects.new(f"RockProto_{idx:02d}", mesh)
        proto_col.objects.link(obj)

    return proto_col


def build_periodic_asteroid_belt(
    scene: bpy.types.Scene,
    parent_root: bpy.types.Object,
    proto_col: bpy.types.Collection,
) -> bpy.types.Object:
    """Build 12-sector (30-deg/sector, zero radial spoke artifacts!) porous 3D asteroid
    belt (22,200 rocks total) with seamless forward orbital periodicity."""
    rng = random.Random(51442026)
    delta = math.tau / float(N_SECTORS)

    # 1,850 unique rocks per 30-deg sector * 12 sectors = 22,200 rocks:
    # - 110 sparse inner C-ring pebbles (r in [2.28, 2.62])
    # - 1,280 core main-belt boulders/rocks (r in [2.62, 4.56])
    # - 290 feathered outer fringe boulders/pebbles (r in [4.56, 5.18])
    # - 170 fine glinting dust-arc micro-grains along the outer left arcs (r in [5.42, 7.65])
    sector_templates: list[tuple[float, float, float, int, float, float, float, float, float, float]] = []

    for i in range(1850):
        theta0 = rng.uniform(0.0, delta)
        if i < 110:
            r = rng.uniform(2.28, 2.62)
            z = rng.gauss(0.0, 0.020)
            base_s = rng.uniform(0.009, 0.018)
        elif i < 1390:
            u = rng.betavariate(1.22, 1.38)
            r = 2.62 + (4.56 - 2.62) * u
            edge_taper = math.sin(math.pi * min(1.0, max(0.0, u)))
            z = rng.gauss(0.0, 0.032 + 0.044 * edge_taper)
            z = max(-0.115, min(0.115, z))
            roll_size = rng.random()
            if roll_size < 0.12:
                base_s = rng.uniform(0.028, 0.044)  # Hero 3D boulders
            elif roll_size < 0.52:
                base_s = rng.uniform(0.017, 0.027)  # Medium boulders
            else:
                base_s = rng.uniform(0.009, 0.016)  # Fine rubble
        elif i < 1680:
            u = rng.random() ** 1.55
            r = 4.56 + (5.18 - 4.56) * u
            z = rng.gauss(0.0, 0.028)
            base_s = rng.uniform(0.011, 0.026)
        else:
            band_pick = rng.choice([(5.35, 5.72), (5.90, 6.38), (6.58, 7.05)])
            r = rng.uniform(band_pick[0], band_pick[1])
            z = rng.gauss(0.0, 0.015)
            base_s = rng.uniform(0.006, 0.013)

        p_idx = rng.randrange(0, 8)
        rx = rng.uniform(0.0, math.tau)
        ry = rng.uniform(0.0, math.tau)
        rz0 = rng.uniform(0.0, math.tau)
        sx = base_s * rng.uniform(0.86, 1.18)
        sy = base_s * rng.uniform(0.86, 1.18)
        sz = base_s * rng.uniform(0.80, 1.10)
        sector_templates.append((r, theta0, z, p_idx, rx, ry, rz0, sx, sy, sz))

    total_pts = N_SECTORS * len(sector_templates)
    coords = [0.0] * (total_pts * 3)
    rots = [0.0] * (total_pts * 3)
    scales = [0.0] * (total_pts * 3)
    p_indices = [0] * total_pts

    out_i = 0
    for k in range(N_SECTORS):
        ang_off = k * delta
        for r, theta0, z, p_idx, rx, ry, rz0, sx, sy, sz in sector_templates:
            th = theta0 + ang_off
            c3 = out_i * 3
            coords[c3] = r * math.cos(th)
            coords[c3 + 1] = r * math.sin(th)
            coords[c3 + 2] = z
            rots[c3] = rx
            rots[c3 + 1] = ry
            rots[c3 + 2] = rz0 + ang_off
            scales[c3] = sx
            scales[c3 + 1] = sy
            scales[c3 + 2] = sz
            p_indices[out_i] = p_idx
            out_i += 1

    carrier_mesh = bpy.data.meshes.new("BlazeAsteroidCarrierMesh")
    carrier_mesh.vertices.add(total_pts)
    carrier_mesh.vertices.foreach_set("co", coords)
    carrier_mesh.update()

    attr_rot = carrier_mesh.attributes.new(name="rock_rot", type="FLOAT_VECTOR", domain="POINT")
    attr_rot.data.foreach_set("vector", rots)

    attr_scale = carrier_mesh.attributes.new(name="rock_scale", type="FLOAT_VECTOR", domain="POINT")
    attr_scale.data.foreach_set("vector", scales)

    attr_idx = carrier_mesh.attributes.new(name="proto_idx", type="INT", domain="POINT")
    attr_idx.data.foreach_set("value", p_indices)

    belt_obj = bpy.data.objects.new("BlazeAsteroidBelt", carrier_mesh)
    scene.collection.objects.link(belt_obj)
    belt_obj.parent = parent_root

    try:
        belt_obj.visible_shadow = False
    except Exception:
        pass

    gn_mod = belt_obj.modifiers.new(name="AsteroidInstancer", type="NODES")
    ng = bpy.data.node_groups.new("BlazeAsteroidInstancerGN", "GeometryNodeTree")
    gn_mod.node_group = ng

    ng.interface.new_socket(name="Geometry", in_out="INPUT", socket_type="NodeSocketGeometry")
    ng.interface.new_socket(name="Geometry", in_out="OUTPUT", socket_type="NodeSocketGeometry")

    nodes = ng.nodes
    links = ng.links
    nodes.clear()

    n_in = nodes.new("NodeGroupInput")
    n_out = nodes.new("NodeGroupOutput")

    n_col = nodes.new("GeometryNodeCollectionInfo")
    n_col.inputs["Collection"].default_value = proto_col
    n_col.inputs["Separate Children"].default_value = True
    n_col.inputs["Reset Children"].default_value = True

    n_rot = nodes.new("GeometryNodeInputNamedAttribute")
    n_rot.data_type = "FLOAT_VECTOR"
    n_rot.inputs["Name"].default_value = "rock_rot"

    n_scl = nodes.new("GeometryNodeInputNamedAttribute")
    n_scl.data_type = "FLOAT_VECTOR"
    n_scl.inputs["Name"].default_value = "rock_scale"

    n_idx = nodes.new("GeometryNodeInputNamedAttribute")
    n_idx.data_type = "INT"
    n_idx.inputs["Name"].default_value = "proto_idx"

    n_inst = nodes.new("GeometryNodeInstanceOnPoints")
    n_inst.inputs["Pick Instance"].default_value = True

    links.new(n_in.outputs["Geometry"], n_inst.inputs["Points"])
    links.new(n_col.outputs["Instances"], n_inst.inputs["Instance"])
    links.new(n_idx.outputs["Attribute"], n_inst.inputs["Instance Index"])
    links.new(n_rot.outputs["Attribute"], n_inst.inputs["Rotation"])
    links.new(n_scl.outputs["Attribute"], n_inst.inputs["Scale"])
    links.new(n_inst.outputs["Instances"], n_out.inputs["Geometry"])

    return belt_obj


def create_annular_disc_mesh(
    name: str,
    r_inner: float = 2.24,
    r_outer: float = 7.18,
    segs_ang: int = 320,
    segs_rad: int = 84,
) -> bpy.types.Mesh:
    mesh = bpy.data.meshes.new(name)
    verts = []
    faces = []
    uvs = []
    for ir in range(segs_rad + 1):
        u = ir / float(segs_rad)
        r = r_inner + (r_outer - r_inner) * u
        for ia in range(segs_ang + 1):
            v = ia / float(segs_ang)
            ang = v * math.tau
            verts.append((r * math.cos(ang), r * math.sin(ang), 0.0))
            uvs.append((u, v))
    stride = segs_ang + 1
    for ir in range(segs_rad):
        for ia in range(segs_ang):
            a = ir * stride + ia
            b = a + 1
            c = a + stride + 1
            d = a + stride
            faces.append((a, b, c, d))
    mesh.from_pydata(verts, [], faces)
    mesh.update()
    uv_layer = mesh.uv_layers.new(name="UVMap")
    for poly in mesh.polygons:
        poly.use_smooth = True
        for li in poly.loop_indices:
            uv_layer.data[li].uv = uvs[mesh.loops[li].vertex_index]
    return mesh


def build_dust_rings_material(sun_dir: Vector) -> tuple[bpy.types.Material, bpy.types.Node]:
    """Self-scattering smoky copper-amber dust rings (r = 2.24..7.85) immune to Cycles
    dot(Ng, L)==0 horizon culling, featuring an exact analytic planetary shadow cylinder
    in World/Root (X, Y) coordinates and smooth dive-driven outer arc reveal!"""
    mat = bpy.data.materials.new("BlazeDustRingsMat")
    nt = mat.node_tree
    nodes = nt.nodes
    links = nt.links
    nodes.clear()

    out = nodes.new("ShaderNodeOutputMaterial")
    geom = nodes.new("ShaderNodeNewGeometry")
    uv = nodes.new("ShaderNodeTexCoord")

    sep_uv = nodes.new("ShaderNodeSeparateXYZ")
    links.new(uv.outputs["UV"], sep_uv.inputs["Vector"])

    rad_vec = nodes.new("ShaderNodeCombineXYZ")
    links.new(sep_uv.outputs["X"], rad_vec.inputs["X"])

    # Ultra-fine concentric dust filaments + medium smoky banding
    fine_ringlets = nodes.new("ShaderNodeTexNoise")
    fine_ringlets.inputs["Scale"].default_value = 210.0
    fine_ringlets.inputs["Detail"].default_value = 7.0
    fine_ringlets.inputs["Roughness"].default_value = 0.62
    links.new(rad_vec.outputs["Vector"], fine_ringlets.inputs["Vector"])

    med_ringlets = nodes.new("ShaderNodeTexNoise")
    med_ringlets.inputs["Scale"].default_value = 54.0
    med_ringlets.inputs["Detail"].default_value = 5.0
    links.new(rad_vec.outputs["Vector"], med_ringlets.inputs["Vector"])

    # Inner belt dusty volume (always active, subtle) vs Outer left dust arcs (blooms during dive!)
    inner_ramp = nodes.new("ShaderNodeValToRGB")
    ir = inner_ramp.color_ramp
    inner_stops = [
        (0.000, (0.00, 0.00, 0.00, 1.0)),
        (0.045, (0.16, 0.16, 0.16, 1.0)),  # Gossamer C-ring veil over planet's 11-o'clock crown
        (0.140, (0.26, 0.26, 0.26, 1.0)),  # Warm dusty haze inside porous main boulder belt
        (0.320, (0.22, 0.22, 0.22, 1.0)),
        (0.440, (0.00, 0.00, 0.00, 1.0)),
        (1.000, (0.00, 0.00, 0.00, 1.0)),
    ]
    ir.elements[0].position, ir.elements[0].color = inner_stops[0]
    ir.elements[1].position, ir.elements[1].color = inner_stops[-1]
    for pos, col in inner_stops[1:-1]:
        el = ir.elements.new(pos)
        el.color = col
    links.new(sep_uv.outputs["X"], inner_ramp.inputs["Fac"])

    outer_ramp = nodes.new("ShaderNodeValToRGB")
    orr = outer_ramp.color_ramp
    outer_stops = [
        (0.000, (0.00, 0.00, 0.00, 1.0)),
        (0.510, (0.00, 0.00, 0.00, 1.0)),  # Dark division outside rocky belt (r < 5.10)
        (0.565, (0.22, 0.22, 0.22, 1.0)),  # Outer left dust arc 1 (Ref 2 sweeping C-curve!)
        (0.618, (0.06, 0.06, 0.06, 1.0)),
        (0.685, (0.34, 0.34, 0.34, 1.0)),  # Outer left dust arc 2 (prominent silky copper band)
        (0.758, (0.08, 0.08, 0.08, 1.0)),
        (0.830, (0.24, 0.24, 0.24, 1.0)),  # Outer left dust arc 3
        (0.915, (0.10, 0.10, 0.10, 1.0)),
        (1.000, (0.00, 0.00, 0.00, 1.0)),
    ]
    orr.elements[0].position, orr.elements[0].color = outer_stops[0]
    orr.elements[1].position, orr.elements[1].color = outer_stops[-1]
    for pos, col in outer_stops[1:-1]:
        el = orr.elements.new(pos)
        el.color = col
    links.new(sep_uv.outputs["X"], outer_ramp.inputs["Fac"])

    dust_reveal = nodes.new("ShaderNodeValue")
    dust_reveal.name = "OuterDustReveal"
    dust_reveal.outputs[0].default_value = 0.0

    outer_scaled = nodes.new("ShaderNodeMath")
    outer_scaled.operation = "MULTIPLY"
    links.new(outer_ramp.outputs["Color"], outer_scaled.inputs[0])
    links.new(dust_reveal.outputs[0], outer_scaled.inputs[1])

    base_alpha = nodes.new("ShaderNodeMath")
    base_alpha.operation = "ADD"
    links.new(inner_ramp.outputs["Color"], base_alpha.inputs[0])
    links.new(outer_scaled.outputs["Value"], base_alpha.inputs[1])

    ring_mod = nodes.new("ShaderNodeMapRange")
    ring_mod.inputs["From Min"].default_value = 0.20
    ring_mod.inputs["From Max"].default_value = 0.80
    ring_mod.inputs["To Min"].default_value = 0.25
    ring_mod.inputs["To Max"].default_value = 1.55
    links.new(fine_ringlets.outputs["Fac"], ring_mod.inputs["Value"])

    med_mod = nodes.new("ShaderNodeMapRange")
    med_mod.inputs["From Min"].default_value = 0.24
    med_mod.inputs["From Max"].default_value = 0.76
    med_mod.inputs["To Min"].default_value = 0.65
    med_mod.inputs["To Max"].default_value = 1.35
    links.new(med_ringlets.outputs["Fac"], med_mod.inputs["Value"])

    a1 = nodes.new("ShaderNodeMath")
    a1.operation = "MULTIPLY"
    links.new(base_alpha.outputs["Value"], a1.inputs[0])
    links.new(ring_mod.outputs["Result"], a1.inputs[1])

    final_alpha = nodes.new("ShaderNodeMath")
    final_alpha.operation = "MULTIPLY"
    final_alpha.use_clamp = True
    links.new(a1.outputs["Value"], final_alpha.inputs[0])
    links.new(med_mod.outputs["Result"], final_alpha.inputs[1])

    # --- Exact Analytic Planetary Shadow Cylinder in World (X, Y) Coordinates ---
    sn = sun_dir.normalized()
    sx, sy = -sn.x, -sn.y
    slen = max(1e-6, math.hypot(sx, sy))
    sx, sy = sx / slen, sy / slen

    s_dir_node = nodes.new("ShaderNodeCombineXYZ")
    s_dir_node.inputs["X"].default_value = sx
    s_dir_node.inputs["Y"].default_value = sy
    s_dir_node.inputs["Z"].default_value = 0.0

    s_perp_node = nodes.new("ShaderNodeCombineXYZ")
    s_perp_node.inputs["X"].default_value = -sy
    s_perp_node.inputs["Y"].default_value = sx
    s_perp_node.inputs["Z"].default_value = 0.0

    along_dot = nodes.new("ShaderNodeVectorMath")
    along_dot.operation = "DOT_PRODUCT"
    links.new(geom.outputs["Position"], along_dot.inputs[0])
    links.new(s_dir_node.outputs["Vector"], along_dot.inputs[1])

    perp_dot = nodes.new("ShaderNodeVectorMath")
    perp_dot.operation = "DOT_PRODUCT"
    links.new(geom.outputs["Position"], perp_dot.inputs[0])
    links.new(s_perp_node.outputs["Vector"], perp_dot.inputs[1])

    perp_abs = nodes.new("ShaderNodeMath")
    perp_abs.operation = "ABSOLUTE"
    links.new(perp_dot.outputs["Value"], perp_abs.inputs[0])

    # downstream_mask: 1 behind planet (along > 0), 0 in front of planet
    downstream = nodes.new("ShaderNodeMapRange")
    downstream.clamp = True
    downstream.inputs["From Min"].default_value = -0.15
    downstream.inputs["From Max"].default_value = 0.25
    downstream.inputs["To Min"].default_value = 0.0
    downstream.inputs["To Max"].default_value = 1.0
    links.new(along_dot.outputs["Value"], downstream.inputs["Value"])

    # in_cyl: 1 inside planet radius R=2.0 with soft natural penumbra, 0 outside
    in_cyl = nodes.new("ShaderNodeMapRange")
    in_cyl.clamp = True
    in_cyl.inputs["From Min"].default_value = 1.82
    in_cyl.inputs["From Max"].default_value = 2.55
    in_cyl.inputs["To Min"].default_value = 1.0
    in_cyl.inputs["To Max"].default_value = 0.0
    links.new(perp_abs.outputs["Value"], in_cyl.inputs["Value"])

    in_shadow = nodes.new("ShaderNodeMath")
    in_shadow.operation = "MULTIPLY"
    links.new(downstream.outputs["Result"], in_shadow.inputs[0])
    links.new(in_cyl.outputs["Result"], in_shadow.inputs[1])

    sunlit_mask = nodes.new("ShaderNodeMath")
    sunlit_mask.operation = "SUBTRACT"
    sunlit_mask.use_clamp = True
    sunlit_mask.inputs[0].default_value = 1.0
    links.new(in_shadow.outputs["Value"], sunlit_mask.inputs[1])

    # Delicate gossamer smoky copper-amber dust scatter (leaves starry black void on far left!)
    emit = nodes.new("ShaderNodeEmission")
    emit.inputs["Color"].default_value = (0.74, 0.38, 0.22, 1.0)
    emit_str = nodes.new("ShaderNodeMath")
    emit_str.operation = "MULTIPLY"
    emit_str.inputs[1].default_value = 0.44
    links.new(sunlit_mask.outputs["Value"], emit_str.inputs[0])
    links.new(emit_str.outputs["Value"], emit.inputs["Strength"])

    transp = nodes.new("ShaderNodeBsdfTransparent")
    final_mix = nodes.new("ShaderNodeMixShader")
    links.new(final_alpha.outputs["Value"], final_mix.inputs["Fac"])
    links.new(transp.outputs["BSDF"], final_mix.inputs[1])
    links.new(emit.outputs["Emission"], final_mix.inputs[2])

    links.new(final_mix.outputs["Shader"], out.inputs["Surface"])
    return mat, dust_reveal


def ease_super_dive(u: float) -> float:
    """Smooth SuperWallpaper ease curve: silky departure + long cubic ease-out landing."""
    u = max(0.0, min(1.0, u))
    ease_out = 1.0 - (1.0 - u) ** 3.2
    ease_in_out = 3.0 * u * u - 2.0 * u * u * u
    return 0.68 * ease_out + 0.32 * ease_in_out


def point_camera(cam_obj: bpy.types.Object, loc: Vector, target: Vector, roll_deg: float) -> None:
    cam_obj.location = loc
    direction = (target - loc).normalized()
    quat = direction.to_track_quat("-Z", "Y")
    cam_obj.rotation_mode = "QUATERNION"
    roll_q = Quaternion(Vector((0.0, 0.0, 1.0)), math.radians(roll_deg))
    cam_obj.rotation_quaternion = quat @ roll_q


def screen_offset_target(loc: Vector, lens_mm: float, roll_deg: float, ndc_x: float, ndc_y: float) -> Vector:
    """Compute exact 3D look-at target so world origin (0, 0, 0) projects to (ndc_x, ndc_y)
    in [-1, 1] normalized screen coordinates under the given camera roll and focal length."""
    d = loc.length
    fwd0 = (-loc).normalized()
    quat0 = fwd0.to_track_quat("-Z", "Y")
    roll_q = Quaternion(Vector((0.0, 0.0, 1.0)), math.radians(roll_deg))
    q = quat0 @ roll_q
    x_screen = q @ Vector((1.0, 0.0, 0.0))
    y_screen = q @ Vector((0.0, 1.0, 0.0))
    half_w = d * (18.0 / lens_mm)
    half_h = d * (10.125 / lens_mm)
    return (-ndc_x * half_w) * x_screen + (-ndc_y * half_h) * y_screen


def build_scene() -> dict:
    clear_scene()
    scene = bpy.context.scene
    star_reveal = build_starfield_world(scene)

    # Pure in-plane solar illumination (sun_dir.z == 0.0)
    sun_dir = Vector((-0.75, -0.66, 0.0)).normalized()
    sun_data = bpy.data.lights.new("BlazeSunKey", type="SUN")
    sun_data.energy = 9.8
    sun_data.color = (1.0, 0.91, 0.80)
    sun_data.angle = math.radians(0.45)
    sun_obj = bpy.data.objects.new("BlazeSunKey", sun_data)
    scene.collection.objects.link(sun_obj)
    sun_obj.rotation_mode = "QUATERNION"
    sun_obj.rotation_quaternion = (-sun_dir).to_track_quat("-Z", "Y")

    prime_root = bpy.data.objects.new("BlazePrimeRoot", None)
    scene.collection.objects.link(prime_root)

    bpy.ops.mesh.primitive_uv_sphere_add(segments=160, ring_count=80, radius=2.0, location=(0.0, 0.0, 0.0))
    planet_obj = bpy.context.active_object
    planet_obj.name = "BlazePrimeBody"
    planet_obj.scale = (1.0, 1.0, 0.96)
    for p in planet_obj.data.polygons:
        p.use_smooth = True
    planet_obj.data.materials.append(build_blaze_planet_material(sun_dir))
    planet_obj.parent = prime_root

    # Localized crimson magma bounce light inside the shadowed (+X, +Y) inner ring pocket
    magma_light_data = bpy.data.lights.new("MagmaBounce", type="POINT")
    magma_light_data.energy = 230.0
    magma_light_data.color = (1.0, 0.07, 0.008)
    magma_light_data.shadow_soft_size = 0.85
    magma_light_obj = bpy.data.objects.new("MagmaBounce", magma_light_data)
    scene.collection.objects.link(magma_light_obj)
    magma_light_obj.location = Vector((1.62, 1.28, -0.50))
    magma_light_obj.parent = prime_root

    # 12-sector porous 3D faceted asteroid belt (22,200 rocks, zero radial spokes!)
    rock_mat = build_asteroid_rock_material()
    proto_col = create_asteroid_prototypes(scene, rock_mat)
    belt_obj = build_periodic_asteroid_belt(scene, prime_root, proto_col)

    # Gossamer inner C-ring veil + outer left-sweeping smoky copper dust arcs
    dust_mesh = create_annular_disc_mesh("BlazeDustRingsMesh")
    dust_obj = bpy.data.objects.new("BlazeDustRings", dust_mesh)
    scene.collection.objects.link(dust_obj)
    dust_mat, dust_reveal = build_dust_rings_material(sun_dir)
    dust_obj.data.materials.append(dust_mat)
    dust_obj.parent = prime_root
    try:
        dust_obj.visible_shadow = False
    except Exception:
        pass

    cam_data = bpy.data.cameras.new("MainCam")
    cam_data.lens = 50.0
    cam_data.clip_start = 0.1
    cam_data.clip_end = 500.0
    cam_obj = bpy.data.objects.new("MainCam", cam_data)
    scene.collection.objects.link(cam_obj)
    scene.camera = cam_obj

    return {
        "scene": scene,
        "cam": cam_obj,
        "cam_data": cam_data,
        "root": prime_root,
        "planet": planet_obj,
        "belt": belt_obj,
        "dust": dust_obj,
        "dust_reveal": dust_reveal,
        "star_reveal": star_reveal,
        "magma_light": magma_light_data,
    }


def apply_pose(rig: dict, phase_open: float, loop_angle: float) -> None:
    """Shared deterministic pose evaluator:
      Transition(149): phase_open=1.0, loop_angle=0.0
      Loop(0):         phase_open=1.0, loop_angle=0.0
      Loop(240):       phase_open=1.0, loop_angle=2*pi (exact 1-sector periodic wrap)."""
    t = ease_super_dive(phase_open)

    # Frame 0 (Reference 1 — Centered Wide Shot above ring plane Z > 0):
    loc_start = Vector((0.0, -17.10, 3.70))
    roll_start = -34.0
    lens_start = 50.0
    tgt_start = Vector((0.0, 0.0, 0.0))

    # Frame 149 (Reference 2 — Orbital Close-Up below ring plane Z < 0):
    # - 34.5mm lens extends the upper-right asteroid arch past the top-right screen border
    #   while keeping the left rocky bend at x ~ 30% and outer silky dust arcs at x ~ 8%..27%!
    loc_end = Vector((-2.35, -10.15, -6.35))
    roll_end = -36.0
    lens_end = 34.5
    tgt_end = screen_offset_target(loc_end, lens_end, roll_end, ndc_x=0.33, ndc_y=-0.22)

    loc_mid = Vector((-4.55, -12.90, -0.75))
    tgt_mid = 0.45 * tgt_end

    omt = 1.0 - t
    loc = (omt * omt) * loc_start + (2.0 * omt * t) * loc_mid + (t * t) * loc_end
    tgt = (omt * omt) * tgt_start + (2.0 * omt * t) * tgt_mid + (t * t) * tgt_end
    roll = roll_start + (roll_end - roll_start) * t
    lens = lens_start + (lens_end - lens_start) * t

    # Seamless periodic camera micro-breathe during Loop (exact 0 at loop_angle == 0 and 2*pi)
    drift_sin = math.sin(loop_angle)
    drift_cos0 = 1.0 - math.cos(loop_angle)
    loc = loc + Vector((0.09 * drift_sin, 0.07 * drift_cos0, 0.06 * drift_sin))
    tgt = tgt + Vector((0.03 * drift_sin, 0.03 * drift_cos0, 0.02 * drift_sin))
    roll += 0.45 * drift_sin

    rig["cam_data"].lens = lens
    point_camera(rig["cam"], loc, tgt, roll)

    # Reveal outer silky left dust arcs & deep star-dust smoothly during orbital approach
    # while transitioning MagmaBounce from strong crimson rear glow (Ref 1) to crisp black
    # 2-o'clock planetary shadow (Ref 2)!
    rig["dust_reveal"].outputs[0].default_value = t * t
    rig["star_reveal"].outputs[0].default_value = 0.25 + 0.75 * t
    rig["magma_light"].energy = 235.0 * (1.0 - 0.85 * t)

    rig["planet"].rotation_euler = (0.0, 0.0, -0.34 * t + 0.020 * drift_sin)

    # Exact 1-sector (30 deg over 4.0s) forward Keplerian asteroid stream across Loop [0, 2*pi)
    base_belt_spin = 0.24 * t
    loop_sector_advance = loop_angle / float(N_SECTORS)
    rig["belt"].rotation_euler = (0.0, 0.0, base_belt_spin + loop_sector_advance)
    rig["dust"].rotation_euler = (0.0, 0.0, 0.16 * t + 0.015 * drift_sin)


def encode_vp9_from_frames(
    frame_dir: Path,
    out_webm: Path,
    crf: int = 43,
    ext: str = "tga",
    force_last_keyframe: int | None = None,
) -> None:
    out_webm.parent.mkdir(parents=True, exist_ok=True)
    extra_kf: list[str] = []
    if force_last_keyframe is not None:
        t_last = max(0.0, (force_last_keyframe - 0.5) / float(FPS))
        extra_kf = ["-force_key_frames", f"expr:gte(t,{t_last:.3f})"]
    cmd = [
        "ffmpeg",
        "-y",
        "-hide_banner",
        "-loglevel",
        "error",
        "-framerate",
        str(FPS),
        "-i",
        str(frame_dir / f"frame_%04d.{ext}"),
        "-c:v",
        "libvpx-vp9",
        "-crf",
        str(crf),
        "-b:v",
        "0",
        *extra_kf,
        "-fps_mode",
        "passthrough",
        "-g",
        "60",
        "-keyint_min",
        "1",
        "-deadline",
        "good",
        "-cpu-used",
        "3",
        "-row-mt",
        "1",
        "-pix_fmt",
        "yuv420p",
        "-an",
        str(out_webm),
    ]
    subprocess.run(cmd, check=True)
    size_mb = out_webm.stat().st_size / (1024.0 * 1024.0)
    print(f"[OK] Encoded {out_webm.name} ({W}x{H} @ {FPS}fps VP9 CRF{crf}): {size_mb:.2f} MiB", flush=True)


def render_contact_sheet(rig: dict, contact_dir: Path) -> None:
    scene = rig["scene"]
    contact_dir.mkdir(parents=True, exist_ok=True)
    keyframes = [
        ("trans_000_wide", 0.0, 0.0),
        ("trans_045_plane_cross", 45.0 / (TRANSITION_FRAMES - 1), 0.0),
        ("trans_095_approach", 95.0 / (TRANSITION_FRAMES - 1), 0.0),
        ("trans_149_closeup", 1.0, 0.0),
        ("loop_120_flow", 1.0, math.pi),
        ("loop_240_exact_wrap", 1.0, math.tau),
    ]
    t0 = time.time()
    rendered_paths = []
    for label, p_open, l_ang in keyframes:
        apply_pose(rig, p_open, l_ang)
        out_png = contact_dir / f"blaze_prime_{label}.png"
        scene.render.filepath = str(out_png)
        t_f = time.time()
        bpy.ops.render.render(write_still=True)
        print(f"[FRAME] {label}: {time.time() - t_f:.2f}s -> {out_png}", flush=True)
        rendered_paths.append((label, out_png))
    total_s = time.time() - t0
    print(f"[DONE] Blaze Prime contact sheet 6 frames in {total_s:.2f}s ({total_s/6.0:.2f}s/frame)", flush=True)

    sheet_path = contact_dir / "blaze_prime_contact_sheet.png"
    inputs = []
    for _, p in rendered_paths:
        inputs.extend(["-i", str(p)])
    filter_complex = (
        "[0:v]scale=640:360[v0];[1:v]scale=640:360[v1];[2:v]scale=640:360[v2];"
        "[3:v]scale=640:360[v3];[4:v]scale=640:360[v4];[5:v]scale=640:360[v5];"
        "[v0][v1][v2]hstack=inputs=3[top];[v3][v4][v5]hstack=inputs=3[bot];"
        "[top][bot]vstack=inputs=2[out]"
    )
    subprocess.run(
        ["ffmpeg", "-y", "-hide_banner", "-loglevel", "error", *inputs, "-filter_complex", filter_complex, "-map", "[out]", str(sheet_path)],
        check=True,
    )
    print(f"[OK] Contact sheet stitched: {sheet_path}", flush=True)


def render_sequence(
    rig: dict,
    mode_name: str,
    frame_count: int,
    out_webm: Path,
    crf: int,
    save_canonical_still: Path | None = None,
) -> None:
    scene = rig["scene"]
    scene.render.image_settings.file_format = "TARGA_RAW"
    t0 = time.time()
    with tempfile.TemporaryDirectory(prefix=f"blaze-prime-{mode_name}-") as td:
        fdir = Path(td)
        for f in range(frame_count):
            if mode_name == "transition":
                p_open = f / float(frame_count - 1)
                l_ang = 0.0
            else:
                p_open = 1.0
                l_ang = (math.tau * f) / float(frame_count)
            apply_pose(rig, p_open, l_ang)
            fp = fdir / f"frame_{f:04d}.tga"
            scene.render.filepath = str(fp)
            bpy.ops.render.render(write_still=True)
            if f == 0 or (f + 1) % 50 == 0 or f == frame_count - 1:
                elapsed = time.time() - t0
                fps_rate = (f + 1) / max(elapsed, 1e-3)
                print(f"[{mode_name}] {f + 1}/{frame_count} ({elapsed:.1f}s, {fps_rate:.2f} fr/s)", flush=True)

        if save_canonical_still is not None:
            canonical_tga = fdir / "frame_0000.tga"
            if canonical_tga.is_file():
                subprocess.run(
                    ["ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-i", str(canonical_tga), str(save_canonical_still)],
                    check=True,
                )

        encode_vp9_from_frames(
            fdir,
            out_webm,
            crf=crf,
            ext="tga",
            force_last_keyframe=frame_count - 1,
        )
    scene.render.image_settings.file_format = "PNG"


def write_posters_and_manifest(out_dir: Path, canonical_png: Path) -> None:
    poster_jpg = out_dir / "blaze_prime.poster.jpg"
    thumb_jpg = out_dir / "blaze_prime.thumb.jpg"
    subprocess.run(
        ["ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-i", str(canonical_png), "-q:v", "2", str(poster_jpg)],
        check=True,
    )
    subprocess.run(
        [
            "ffmpeg",
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-i",
            str(canonical_png),
            "-vf",
            "scale=640:360:flags=lanczos",
            "-q:v",
            "2",
            str(thumb_jpg),
        ],
        check=True,
    )
    meta = {
        "id": "blaze_prime",
        "kind": "video",
        "title_tr": "Blaze Prime",
        "title_en": "Blaze Prime",
        "entry": "blaze_prime.webm",
        "transition_video": "blaze_prime_transition.webm",
        "poster": "blaze_prime.poster.jpg",
        "thumb": "blaze_prime.thumb.jpg",
        "supports_transition": True,
        "baked_ease_out": True,
        "theme_adaptive": False,
        "fps_hw": FPS,
        "fps_sw": 12,
        "speed": 1.0,
        "accent_reactive": False,
        "sort_order": 3,
    }
    (out_dir / "blaze_prime.meta.json").write_text(
        json.dumps(meta, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )
    print("[OK] Wrote blaze_prime.poster.jpg, blaze_prime.thumb.jpg, blaze_prime.meta.json", flush=True)


def main() -> int:
    args = parse_args()
    rig = build_scene()
    backend = configure_cycles_optix(rig["scene"], args.samples)
    print(f"[INFO] Blaze Prime Cycles backend={backend}, samples={args.samples}, res={W}x{H}@{FPS}fps", flush=True)

    if args.mode == "contact":
        cdir = args.contact_dir or (Path(tempfile.gettempdir()) / "blaze_prime_contact")
        render_contact_sheet(rig, cdir)
        return 0

    args.out_dir.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="blaze-prime-canonical-") as ctd:
        canonical_png = Path(ctd) / "canonical.png"
        if args.mode in ("transition", "all"):
            render_sequence(
                rig,
                "transition",
                TRANSITION_FRAMES,
                args.out_dir / "blaze_prime_transition.webm",
                crf=args.crf,
            )
        if args.mode in ("loop", "all"):
            render_sequence(
                rig,
                "loop",
                LOOP_FRAMES,
                args.out_dir / "blaze_prime.webm",
                crf=args.crf,
                save_canonical_still=canonical_png,
            )
            if canonical_png.is_file():
                write_posters_and_manifest(args.out_dir, canonical_png)
    return 0


if __name__ == "__main__":
    sys.exit(main())

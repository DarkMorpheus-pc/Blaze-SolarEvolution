#!/usr/bin/env python3
"""Deterministic Blender 5.x Cycles OptiX (Quadro RTX 4000) renderer for BlazeOS
SolarWallpaper `super_earth` (Super Dünya / Super Earth).

100% procedural (zero external copyrighted textures).
Produces two boundary-locked 1920x1080 @ 60fps VP9 (CRF 20) clips:
  - super_earth_transition.webm (150 frames = 2.5s, baked cubic ease-out):
      Frame 0   = distant sunlit Blue Marble Earth in deep starfield (Lock / SDDM Frame 0)
                  with sapphire oceans, emerald/ochre continents, swirling cyclone clouds,
                  luminous cyan Rayleigh limb, and delicate golden night-side city lights
      Frame 149 = dramatic ISS low-orbit horizon close-up sweeping over sunlit sculpted clouds,
                  sapphire ocean glint, coastal turquoise reefs, and glowing cyan limb
  - super_earth.webm (240 frames = 4.0s):
      Seamless periodic low-orbit drift loop starting and ending on Frame 149 bit-for-bit.
"""

from __future__ import annotations

import argparse
import json
import math
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import bpy
from mathutils import Quaternion, Vector

SCRIPT_PATH = Path(__file__).resolve()
REPO_ROOT = SCRIPT_PATH.parent.parent
DEFAULT_OUT_DIR = REPO_ROOT / "blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers"

W, H = 1920, 1080
FPS = 60
TRANSITION_FRAMES = 150  # 2.5s @ 60fps with baked smooth cubic ease-out
LOOP_FRAMES = 240        # 4.0s @ 60fps seamless periodic orbital drift


def parse_args() -> argparse.Namespace:
    argv = sys.argv
    if "--" in argv:
        argv = argv[argv.index("--") + 1 :]
    else:
        argv = []
    parser = argparse.ArgumentParser(description="Render BlazeOS super_earth 3D wallpaper")
    parser.add_argument(
        "--mode",
        choices=["contact", "transition", "loop", "all"],
        default="contact",
    )
    parser.add_argument("--samples", type=int, default=20)
    parser.add_argument("--crf", type=int, default=20)
    parser.add_argument("--out-dir", type=Path, default=DEFAULT_OUT_DIR)
    parser.add_argument("--contact-dir", type=Path, default=None)
    return parser.parse_args(argv)


def configure_cycles_optix(scene: bpy.types.Scene, samples: int) -> str:
    scene.render.engine = "CYCLES"
    scene.cycles.samples = samples
    scene.cycles.use_adaptive_sampling = True
    scene.cycles.adaptive_threshold = 0.025
    scene.cycles.use_denoising = True
    scene.cycles.max_bounces = 4
    scene.cycles.diffuse_bounces = 2
    scene.cycles.glossy_bounces = 2
    scene.cycles.transmission_bounces = 0
    scene.cycles.transparent_max_bounces = 4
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
    for look_name in ("AgX - Medium High Contrast", "AgX - High Contrast", "None"):
        try:
            scene.view_settings.look = look_name
            break
        except Exception:
            continue
    scene.view_settings.exposure = -0.30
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


def build_starfield_world(scene: bpy.types.Scene) -> None:
    world = bpy.data.worlds.new("EarthSpaceStars")
    scene.world = world
    nt = world.node_tree
    nodes = nt.nodes
    links = nt.links
    nodes.clear()

    out = nodes.new("ShaderNodeOutputWorld")
    bg = nodes.new("ShaderNodeBackground")
    bg.inputs["Strength"].default_value = 1.0

    tex_coord = nodes.new("ShaderNodeTexCoord")

    vor1 = nodes.new("ShaderNodeTexVoronoi")
    vor1.inputs["Scale"].default_value = 170.0
    vor1.inputs["Randomness"].default_value = 1.0
    links.new(tex_coord.outputs["Generated"], vor1.inputs["Vector"])

    ramp1 = nodes.new("ShaderNodeValToRGB")
    ramp1.color_ramp.elements[0].position = 0.0
    ramp1.color_ramp.elements[0].color = (1.50, 1.56, 1.72, 1.0)
    ramp1.color_ramp.elements[1].position = 0.050
    ramp1.color_ramp.elements[1].color = (0.0, 0.0, 0.0, 1.0)
    links.new(vor1.outputs["Distance"], ramp1.inputs["Fac"])

    vor2 = nodes.new("ShaderNodeTexVoronoi")
    vor2.inputs["Scale"].default_value = 400.0
    vor2.inputs["Randomness"].default_value = 1.0
    links.new(tex_coord.outputs["Generated"], vor2.inputs["Vector"])

    ramp2 = nodes.new("ShaderNodeValToRGB")
    ramp2.color_ramp.elements[0].position = 0.0
    ramp2.color_ramp.elements[0].color = (0.60, 0.68, 0.86, 1.0)
    ramp2.color_ramp.elements[1].position = 0.044
    ramp2.color_ramp.elements[1].color = (0.0, 0.0, 0.0, 1.0)
    links.new(vor2.outputs["Distance"], ramp2.inputs["Fac"])

    add = nodes.new("ShaderNodeMix")
    add.data_type = "RGBA"
    add.blend_type = "ADD"
    add.inputs["Factor"].default_value = 1.0
    links.new(ramp1.outputs["Color"], add.inputs["A"])
    links.new(ramp2.outputs["Color"], add.inputs["B"])

    links.new(add.outputs["Result"], bg.inputs["Color"])
    links.new(bg.outputs["Background"], out.inputs["Surface"])


def build_earth_surface_material(sun_dir: Vector) -> bpy.types.Material:
    """Photorealistic procedural Blue Marble Earth surface:
    deep sapphire oceans with crisp solar glint, luminous turquoise coastal shelves,
    multi-biome emerald/ochre/alpine continents, delicate warm amber night-side city
    lights across dark continents, and seamless sunlit cyan Rayleigh limb glow."""
    mat = bpy.data.materials.new("SuperEarthSurfaceMat")
    nt = mat.node_tree
    nodes = nt.nodes
    links = nt.links
    nodes.clear()

    out = nodes.new("ShaderNodeOutputMaterial")
    bsdf = nodes.new("ShaderNodeBsdfPrincipled")

    tex = nodes.new("ShaderNodeTexCoord")
    geom = nodes.new("ShaderNodeNewGeometry")
    sep = nodes.new("ShaderNodeSeparateXYZ")
    links.new(tex.outputs["Object"], sep.inputs["Vector"])

    # Macro continental elevation noise (~38% continents, ~62% rich ocean basins)
    cont_noise = nodes.new("ShaderNodeTexNoise")
    cont_noise.inputs["Scale"].default_value = 1.55
    cont_noise.inputs["Detail"].default_value = 12.0
    cont_noise.inputs["Roughness"].default_value = 0.62
    cont_noise.inputs["Distortion"].default_value = 0.30
    links.new(tex.outputs["Object"], cont_noise.inputs["Vector"])

    # Secondary biome noise (emerald lush forests vs golden Sahara deserts)
    biome_noise = nodes.new("ShaderNodeTexNoise")
    biome_noise.inputs["Scale"].default_value = 2.6
    biome_noise.inputs["Detail"].default_value = 7.0
    biome_noise.inputs["Roughness"].default_value = 0.54
    links.new(tex.outputs["Object"], biome_noise.inputs["Vector"])

    # Crisp shoreline mask: ocean < 0.515, land > 0.528
    land_mask = nodes.new("ShaderNodeMapRange")
    land_mask.clamp = True
    land_mask.inputs["From Min"].default_value = 0.514
    land_mask.inputs["From Max"].default_value = 0.526
    land_mask.inputs["To Min"].default_value = 0.0
    land_mask.inputs["To Max"].default_value = 1.0
    links.new(cont_noise.outputs["Fac"], land_mask.inputs["Value"])

    # Deep rich abyssal cobalt-sapphire ocean -> luminous turquoise coastal reefs!
    ocean_ramp = nodes.new("ShaderNodeValToRGB")
    ocr = ocean_ramp.color_ramp
    ocr.elements[0].position = 0.24
    ocr.elements[0].color = (0.004, 0.018, 0.095, 1.0)
    oc1 = ocr.elements.new(0.46)
    oc1.color = (0.008, 0.048, 0.190, 1.0)
    oc2 = ocr.elements.new(0.504)
    oc2.color = (0.015, 0.165, 0.340, 1.0)
    ocr.elements[1].position = 0.518
    ocr.elements[1].color = (0.032, 0.360, 0.460, 1.0)
    links.new(cont_noise.outputs["Fac"], ocean_ramp.inputs["Fac"])

    # Natural multi-biome continent ramp
    land_ramp = nodes.new("ShaderNodeValToRGB")
    lcr = land_ramp.color_ramp
    lcr.elements[0].position = 0.520
    lcr.elements[0].color = (0.032, 0.145, 0.055, 1.0)  # Deep coastal rainforest
    lc1 = lcr.elements.new(0.575)
    lc1.color = (0.088, 0.220, 0.072, 1.0)              # Lush emerald lowland
    lc2 = lcr.elements.new(0.645)
    lc2.color = (0.340, 0.275, 0.135, 1.0)              # Savannah highland
    lc3 = lcr.elements.new(0.715)
    lc3.color = (0.540, 0.390, 0.205, 1.0)              # Golden desert ochre
    lcr.elements[1].position = 0.800
    lcr.elements[1].color = (0.820, 0.850, 0.880, 1.0)  # High alpine peaks
    links.new(cont_noise.outputs["Fac"], land_ramp.inputs["Fac"])

    # Blend warm golden-ochre deserts across dry biome zones
    desert_mix = nodes.new("ShaderNodeMix")
    desert_mix.data_type = "RGBA"
    desert_mix.inputs["B"].default_value = (0.56, 0.40, 0.19, 1.0)
    biome_fac = nodes.new("ShaderNodeMapRange")
    biome_fac.clamp = True
    biome_fac.inputs["From Min"].default_value = 0.50
    biome_fac.inputs["From Max"].default_value = 0.74
    biome_fac.inputs["To Min"].default_value = 0.0
    biome_fac.inputs["To Max"].default_value = 0.72
    links.new(biome_noise.outputs["Fac"], biome_fac.inputs["Value"])
    links.new(biome_fac.outputs["Result"], desert_mix.inputs["Factor"])
    links.new(land_ramp.outputs["Color"], desert_mix.inputs["A"])

    # Compact polar ice caps strictly at poles (|Z| > 1.78) so mid-latitudes stay rich blue/emerald
    abs_z = nodes.new("ShaderNodeMath")
    abs_z.operation = "ABSOLUTE"
    links.new(sep.outputs["Z"], abs_z.inputs[0])

    polar_mask = nodes.new("ShaderNodeMapRange")
    polar_mask.clamp = True
    polar_mask.inputs["From Min"].default_value = 1.78
    polar_mask.inputs["From Max"].default_value = 1.93
    polar_mask.inputs["To Min"].default_value = 0.0
    polar_mask.inputs["To Max"].default_value = 1.0
    links.new(abs_z.outputs["Value"], polar_mask.inputs["Value"])

    surf_col = nodes.new("ShaderNodeMix")
    surf_col.data_type = "RGBA"
    links.new(land_mask.outputs["Result"], surf_col.inputs["Factor"])
    links.new(ocean_ramp.outputs["Color"], surf_col.inputs["A"])
    links.new(desert_mix.outputs["Result"], surf_col.inputs["B"])

    final_col = nodes.new("ShaderNodeMix")
    final_col.data_type = "RGBA"
    final_col.inputs["B"].default_value = (0.86, 0.91, 0.96, 1.0)
    links.new(polar_mask.outputs["Result"], final_col.inputs["Factor"])
    links.new(surf_col.outputs["Result"], final_col.inputs["A"])

    # Subtle aerial Rayleigh blue perspective ONLY near grazing limb (keeps center crystal clear!)
    lw_tint = nodes.new("ShaderNodeLayerWeight")
    lw_tint.inputs["Blend"].default_value = 0.25
    limb_pow = nodes.new("ShaderNodeMath")
    limb_pow.operation = "POWER"
    limb_pow.inputs[1].default_value = 2.6
    links.new(lw_tint.outputs["Facing"], limb_pow.inputs[0])

    atmo_tint = nodes.new("ShaderNodeMix")
    atmo_tint.data_type = "RGBA"
    atmo_tint.inputs["B"].default_value = (0.14, 0.56, 1.00, 1.0)
    links.new(limb_pow.outputs["Value"], atmo_tint.inputs["Factor"])
    links.new(final_col.outputs["Result"], atmo_tint.inputs["A"])
    links.new(atmo_tint.outputs["Result"], bsdf.inputs["Base Color"])

    # Glossy glittering ocean vs matte continents
    rough_map = nodes.new("ShaderNodeMapRange")
    rough_map.clamp = True
    rough_map.inputs["From Min"].default_value = 0.0
    rough_map.inputs["From Max"].default_value = 1.0
    rough_map.inputs["To Min"].default_value = 0.20
    rough_map.inputs["To Max"].default_value = 0.88
    links.new(land_mask.outputs["Result"], rough_map.inputs["Value"])
    links.new(rough_map.outputs["Result"], bsdf.inputs["Roughness"])

    spec_map = nodes.new("ShaderNodeMapRange")
    spec_map.clamp = True
    spec_map.inputs["From Min"].default_value = 0.0
    spec_map.inputs["From Max"].default_value = 1.0
    spec_map.inputs["To Min"].default_value = 0.85
    spec_map.inputs["To Max"].default_value = 0.12
    links.new(land_mask.outputs["Result"], spec_map.inputs["Value"])
    links.new(spec_map.outputs["Result"], bsdf.inputs["Specular IOR Level"])

    # Mountain terrain micro-bump catching crisp raking light near terminator
    land_elev = nodes.new("ShaderNodeMath")
    land_elev.operation = "MULTIPLY"
    links.new(cont_noise.outputs["Fac"], land_elev.inputs[0])
    links.new(land_mask.outputs["Result"], land_elev.inputs[1])

    bump = nodes.new("ShaderNodeBump")
    bump.inputs["Strength"].default_value = 0.22
    bump.inputs["Distance"].default_value = 0.018
    links.new(land_elev.outputs["Value"], bump.inputs["Height"])
    links.new(bump.outputs["Normal"], bsdf.inputs["Normal"])

    # Solar incidence dot product for (A) electric-cyan Rayleigh limb + (B) golden night city lights
    sun_vec = nodes.new("ShaderNodeCombineXYZ")
    sn = sun_dir.normalized()
    sun_vec.inputs["X"].default_value = sn.x
    sun_vec.inputs["Y"].default_value = sn.y
    sun_vec.inputs["Z"].default_value = sn.z

    dot_sun = nodes.new("ShaderNodeVectorMath")
    dot_sun.operation = "DOT_PRODUCT"
    links.new(geom.outputs["Normal"], dot_sun.inputs[0])
    links.new(sun_vec.outputs["Vector"], dot_sun.inputs[1])

    # (A) Crisp blazing electric-cyan Rayleigh atmospheric limb (strictly grazing, zero front fog!)
    sun_wrap = nodes.new("ShaderNodeMapRange")
    sun_wrap.clamp = True
    sun_wrap.inputs["From Min"].default_value = -0.22
    sun_wrap.inputs["From Max"].default_value = 0.42
    sun_wrap.inputs["To Min"].default_value = 0.0
    sun_wrap.inputs["To Max"].default_value = 1.0
    links.new(dot_sun.outputs["Value"], sun_wrap.inputs["Value"])

    lw_rim = nodes.new("ShaderNodeLayerWeight")
    lw_rim.inputs["Blend"].default_value = 0.50
    rim_pow = nodes.new("ShaderNodeMath")
    rim_pow.operation = "POWER"
    rim_pow.inputs[1].default_value = 4.6
    links.new(lw_rim.outputs["Facing"], rim_pow.inputs[0])

    rayleigh_fac = nodes.new("ShaderNodeMath")
    rayleigh_fac.operation = "MULTIPLY"
    links.new(rim_pow.outputs["Value"], rayleigh_fac.inputs[0])
    links.new(sun_wrap.outputs["Result"], rayleigh_fac.inputs[1])

    rayleigh_col = nodes.new("ShaderNodeMix")
    rayleigh_col.data_type = "RGBA"
    rayleigh_col.inputs["A"].default_value = (0.10, 0.56, 1.00, 1.0)
    rayleigh_col.inputs["B"].default_value = (0.62, 0.92, 1.00, 1.0)
    links.new(rim_pow.outputs["Value"], rayleigh_col.inputs["Factor"])

    rayleigh_str = nodes.new("ShaderNodeMath")
    rayleigh_str.operation = "MULTIPLY"
    rayleigh_str.inputs[1].default_value = 5.2
    links.new(rayleigh_fac.outputs["Value"], rayleigh_str.inputs[0])

    rayleigh_emit = nodes.new("ShaderNodeVectorMath")
    rayleigh_emit.operation = "SCALE"
    links.new(rayleigh_col.outputs["Result"], rayleigh_emit.inputs[0])
    links.new(rayleigh_str.outputs["Value"], rayleigh_emit.inputs["Scale"])

    # (B) Delicate clustered golden NASA Black Marble city lights on dark continents
    night_mask = nodes.new("ShaderNodeMapRange")
    night_mask.clamp = True
    night_mask.inputs["From Min"].default_value = -0.02
    night_mask.inputs["From Max"].default_value = -0.20
    night_mask.inputs["To Min"].default_value = 0.0
    night_mask.inputs["To Max"].default_value = 1.0
    links.new(dot_sun.outputs["Value"], night_mask.inputs["Value"])

    city_cluster = nodes.new("ShaderNodeTexNoise")
    city_cluster.inputs["Scale"].default_value = 9.5
    city_cluster.inputs["Detail"].default_value = 6.0
    links.new(tex.outputs["Object"], city_cluster.inputs["Vector"])

    city_pockets = nodes.new("ShaderNodeMapRange")
    city_pockets.clamp = True
    city_pockets.inputs["From Min"].default_value = 0.54
    city_pockets.inputs["From Max"].default_value = 0.72
    city_pockets.inputs["To Min"].default_value = 0.0
    city_pockets.inputs["To Max"].default_value = 1.0
    links.new(city_cluster.outputs["Fac"], city_pockets.inputs["Value"])

    city_dots = nodes.new("ShaderNodeTexVoronoi")
    city_dots.inputs["Scale"].default_value = 95.0
    links.new(tex.outputs["Object"], city_dots.inputs["Vector"])

    city_pin = nodes.new("ShaderNodeMapRange")
    city_pin.clamp = True
    city_pin.inputs["From Min"].default_value = 0.28
    city_pin.inputs["From Max"].default_value = 0.0
    city_pin.inputs["To Min"].default_value = 0.0
    city_pin.inputs["To Max"].default_value = 1.0
    links.new(city_dots.outputs["Distance"], city_pin.inputs["Value"])

    m1 = nodes.new("ShaderNodeMath")
    m1.operation = "MULTIPLY"
    links.new(land_mask.outputs["Result"], m1.inputs[0])
    links.new(night_mask.outputs["Result"], m1.inputs[1])

    m2 = nodes.new("ShaderNodeMath")
    m2.operation = "MULTIPLY"
    links.new(m1.outputs["Value"], m2.inputs[0])
    links.new(city_pockets.outputs["Result"], m2.inputs[1])

    m3 = nodes.new("ShaderNodeMath")
    m3.operation = "MULTIPLY"
    links.new(m2.outputs["Value"], m3.inputs[0])
    links.new(city_pin.outputs["Result"], m3.inputs[1])

    non_polar = nodes.new("ShaderNodeMath")
    non_polar.operation = "SUBTRACT"
    non_polar.inputs[0].default_value = 1.0
    links.new(polar_mask.outputs["Result"], non_polar.inputs[1])

    city_str = nodes.new("ShaderNodeMath")
    city_str.operation = "MULTIPLY"
    links.new(m3.outputs["Value"], city_str.inputs[0])
    links.new(non_polar.outputs["Value"], city_str.inputs[1])

    city_gain = nodes.new("ShaderNodeMath")
    city_gain.operation = "MULTIPLY"
    city_gain.inputs[1].default_value = 3.6
    links.new(city_str.outputs["Value"], city_gain.inputs[0])

    city_emit = nodes.new("ShaderNodeVectorMath")
    city_emit.operation = "SCALE"
    city_emit.inputs[0].default_value = (1.0, 0.70, 0.30)
    links.new(city_gain.outputs["Value"], city_emit.inputs["Scale"])

    total_emit = nodes.new("ShaderNodeVectorMath")
    total_emit.operation = "ADD"
    links.new(rayleigh_emit.outputs["Vector"], total_emit.inputs[0])
    links.new(city_emit.outputs["Vector"], total_emit.inputs[1])

    links.new(total_emit.outputs["Vector"], bsdf.inputs["Emission Color"])
    bsdf.inputs["Emission Strength"].default_value = 1.0

    links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])
    return mat


def build_earth_clouds_material() -> bpy.types.Material:
    """Delicate ~36% coverage sculpted swirling white cyclone & trade-wind clouds,
    leaving ~64% crystal-clear ocean & continent windows underneath while casting real
    crisp cloud shadows onto Earth."""
    mat = bpy.data.materials.new("SuperEarthCloudsMat")
    nt = mat.node_tree
    nodes = nt.nodes
    links = nt.links
    nodes.clear()

    out = nodes.new("ShaderNodeOutputMaterial")
    tex = nodes.new("ShaderNodeTexCoord")

    cloud_map = nodes.new("ShaderNodeMapping")
    cloud_map.inputs["Scale"].default_value = (1.0, 1.0, 1.35)
    links.new(tex.outputs["Object"], cloud_map.inputs["Vector"])

    # Macro sweeping swirling cyclone cloud belts
    cloud_noise = nodes.new("ShaderNodeTexNoise")
    cloud_noise.inputs["Scale"].default_value = 2.4
    cloud_noise.inputs["Detail"].default_value = 11.0
    cloud_noise.inputs["Roughness"].default_value = 0.60
    cloud_noise.inputs["Distortion"].default_value = 1.75
    links.new(cloud_map.outputs["Vector"], cloud_noise.inputs["Vector"])

    # Fine wispy cirrus filaments
    wisps = nodes.new("ShaderNodeTexNoise")
    wisps.inputs["Scale"].default_value = 6.8
    wisps.inputs["Detail"].default_value = 7.0
    wisps.inputs["Roughness"].default_value = 0.56
    wisps.inputs["Distortion"].default_value = 0.90
    links.new(cloud_map.outputs["Vector"], wisps.inputs["Vector"])

    # Weighted blend preserves [0..1] mean at 0.50 so clear-sky threshold stays exact!
    comb = nodes.new("ShaderNodeMix")
    comb.data_type = "FLOAT"
    comb.inputs["Factor"].default_value = 0.28
    links.new(cloud_noise.outputs["Fac"], comb.inputs["A"])
    links.new(wisps.outputs["Fac"], comb.inputs["B"])

    # Clean ~35% cloud coverage threshold (below 0.54 = 100% transparent crystal-clear sky!)
    alpha_ramp = nodes.new("ShaderNodeValToRGB")
    acr = alpha_ramp.color_ramp
    acr.elements[0].position = 0.545
    acr.elements[0].color = (0.0, 0.0, 0.0, 1.0)
    ac_m = acr.elements.new(0.64)
    ac_m.color = (0.58, 0.58, 0.58, 1.0)
    acr.elements[1].position = 0.74
    acr.elements[1].color = (0.94, 0.94, 0.94, 1.0)
    links.new(comb.outputs["Result"], alpha_ramp.inputs["Fac"])

    bsdf = nodes.new("ShaderNodeBsdfPrincipled")
    bsdf.inputs["Base Color"].default_value = (0.96, 0.98, 1.00, 1.0)
    bsdf.inputs["Roughness"].default_value = 0.90
    bsdf.inputs["Specular IOR Level"].default_value = 0.05

    bump = nodes.new("ShaderNodeBump")
    bump.inputs["Strength"].default_value = 0.28
    bump.inputs["Distance"].default_value = 0.015
    links.new(comb.outputs["Result"], bump.inputs["Height"])
    links.new(bump.outputs["Normal"], bsdf.inputs["Normal"])

    # Soft grazing edge fade keeps clouds cleanly hugged to Earth's horizon with zero rim gap!
    lw_edge = nodes.new("ShaderNodeLayerWeight")
    lw_edge.inputs["Blend"].default_value = 0.5
    edge_fade = nodes.new("ShaderNodeMapRange")
    edge_fade.clamp = True
    edge_fade.inputs["From Min"].default_value = 0.86
    edge_fade.inputs["From Max"].default_value = 0.99
    edge_fade.inputs["To Min"].default_value = 1.0
    edge_fade.inputs["To Max"].default_value = 0.0
    links.new(lw_edge.outputs["Facing"], edge_fade.inputs["Value"])

    final_alpha = nodes.new("ShaderNodeMath")
    final_alpha.operation = "MULTIPLY"
    links.new(alpha_ramp.outputs["Color"], final_alpha.inputs[0])
    links.new(edge_fade.outputs["Result"], final_alpha.inputs[1])

    transp = nodes.new("ShaderNodeBsdfTransparent")
    mix = nodes.new("ShaderNodeMixShader")
    links.new(final_alpha.outputs["Value"], mix.inputs["Fac"])
    links.new(transp.outputs["BSDF"], mix.inputs[1])
    links.new(bsdf.outputs["BSDF"], mix.inputs[2])

    links.new(mix.outputs["Shader"], out.inputs["Surface"])
    return mat


def ease_super_dive(u: float) -> float:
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


def build_scene() -> dict:
    clear_scene()
    scene = bpy.context.scene
    build_starfield_world(scene)

    # Single true solar key light angled dramatically from right-side-rear:
    # - Shows gleaming sunlit Blue Marble hemisphere + crisp dark twilight & night city lights!
    # - Zero flat frontal flood lighting!
    sun_dir = Vector((0.88, 0.32, 0.35)).normalized()
    sun_data = bpy.data.lights.new("SolarKey", type="SUN")
    sun_data.energy = 13.5
    sun_data.color = (1.0, 0.97, 0.93)
    sun_data.angle = math.radians(0.55)
    sun_obj = bpy.data.objects.new("SolarKey", sun_data)
    scene.collection.objects.link(sun_obj)
    sun_obj.rotation_mode = "QUATERNION"
    sun_obj.rotation_quaternion = (-sun_dir).to_track_quat("-Z", "Y")

    earth_root = bpy.data.objects.new("EarthRoot", None)
    scene.collection.objects.link(earth_root)
    earth_root.rotation_euler = (math.radians(15.0), math.radians(-16.0), math.radians(38.0))

    # Earth surface sphere (with seamless integrated Rayleigh limb & night city lights)
    bpy.ops.mesh.primitive_uv_sphere_add(segments=160, ring_count=80, radius=2.0, location=(0.0, 0.0, 0.0))
    earth_obj = bpy.context.active_object
    earth_obj.name = "EarthSurface"
    for p in earth_obj.data.polygons:
        p.use_smooth = True
    earth_obj.data.materials.append(build_earth_surface_material(sun_dir))
    earth_obj.parent = earth_root

    # Raised sculpted swirling cloud shell (hugs horizon tightly at 2.008, casts crisp micro-shadows)
    bpy.ops.mesh.primitive_uv_sphere_add(segments=160, ring_count=80, radius=2.008, location=(0.0, 0.0, 0.0))
    clouds_obj = bpy.context.active_object
    clouds_obj.name = "EarthClouds"
    for p in clouds_obj.data.polygons:
        p.use_smooth = True
    clouds_obj.data.materials.append(build_earth_clouds_material())
    clouds_obj.parent = earth_root

    cam_data = bpy.data.cameras.new("MainCam")
    cam_data.lens = 50.0
    cam_data.clip_start = 0.05
    cam_data.clip_end = 500.0
    cam_obj = bpy.data.objects.new("MainCam", cam_data)
    scene.collection.objects.link(cam_obj)
    scene.camera = cam_obj

    return {
        "scene": scene,
        "cam": cam_obj,
        "cam_data": cam_data,
        "earth_root": earth_root,
        "earth": earth_obj,
        "clouds": clouds_obj,
    }


def apply_pose(rig: dict, phase_open: float, loop_angle: float) -> None:
    """Shared deterministic pose function guaranteeing Transition(149) == Loop(0) == Loop(240)."""
    t = ease_super_dive(phase_open)

    # Frame 0 (Wide Lock Screen Pose): crisp floating Blue Marble crescent in deep starry space
    # showing deep sapphire oceans, emerald/ochre continents, swirling clouds,
    # blazing cyan sunlit limb, and twinkling golden city lights on the dark left hemisphere!
    loc_start = Vector((0.55, -12.60, 0.55))
    tgt_start = Vector((0.00, 0.00, 0.00))
    roll_start = 8.0
    lens_start = 50.0

    # Curved orbital dive swooping gracefully across the sunlit equatorial ocean & twilight terminator
    loc_mid = Vector((1.85, -6.40, 0.72))
    tgt_mid = Vector((0.55, -0.25, 0.28))

    # Frame 149 (ISS Low-Orbit Close-Up Desktop Pose):
    # Sweeping sunlit curved electric-cyan atmospheric horizon against starry black space on top-left,
    # vibrant sapphire ocean glint + turquoise archipelagos + emerald/ochre continents + swirling clouds
    # across center-right, and twilight terminator with golden night city lights on lower-left!
    loc_end = Vector((1.70, -3.65, 1.05))
    tgt_end = Vector((0.28, 0.12, 0.92))
    roll_end = -16.0
    lens_end = 36.0

    omt = 1.0 - t
    loc = (omt * omt) * loc_start + (2.0 * omt * t) * loc_mid + (t * t) * loc_end
    tgt = (omt * omt) * tgt_start + (2.0 * omt * t) * tgt_mid + (t * t) * tgt_end
    roll = roll_start + (roll_end - roll_start) * t
    lens = lens_start + (lens_end - lens_start) * t

    # Seamless periodic low-orbit drift during Loop (exact 0 offset at loop_angle == 0 and 2*pi)
    drift_sin = math.sin(loop_angle)
    drift_cos0 = 1.0 - math.cos(loop_angle)
    loc = loc + Vector((0.12 * drift_sin, 0.09 * drift_cos0, 0.06 * drift_sin))
    tgt = tgt + Vector((0.05 * drift_sin, 0.04 * drift_cos0, 0.02 * drift_sin))
    roll += 1.0 * drift_sin

    rig["cam_data"].lens = lens
    point_camera(rig["cam"], loc, tgt, roll)

    # Smooth orbital spin on transition + subtle periodic atmospheric cloud drift in loop
    rig["earth"].rotation_euler = (0.0, 0.0, 0.32 * t + 0.026 * drift_sin)
    rig["clouds"].rotation_euler = (0.0, 0.0, 0.38 * t + 0.040 * drift_sin)


def encode_vp9_from_frames(frame_dir: Path, out_webm: Path, crf: int = 20, ext: str = "tga") -> None:
    out_webm.parent.mkdir(parents=True, exist_ok=True)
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
        "-fps_mode",
        "passthrough",
        "-g",
        "60",
        "-keyint_min",
        "30",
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
        ("trans_050_dive", 50.0 / (TRANSITION_FRAMES - 1), 0.0),
        ("trans_100_approach", 100.0 / (TRANSITION_FRAMES - 1), 0.0),
        ("trans_149_horizon", 1.0, 0.0),
        ("loop_120_drift", 1.0, math.pi),
        ("loop_239_seam", 1.0, math.tau * (239.0 / LOOP_FRAMES)),
    ]
    t0 = time.time()
    rendered_paths = []
    for label, p_open, l_ang in keyframes:
        apply_pose(rig, p_open, l_ang)
        out_png = contact_dir / f"super_earth_{label}.png"
        scene.render.filepath = str(out_png)
        t_f = time.time()
        bpy.ops.render.render(write_still=True)
        print(f"[FRAME] {label}: {time.time() - t_f:.2f}s -> {out_png}", flush=True)
        rendered_paths.append((label, out_png))
    total_s = time.time() - t0
    print(f"[DONE] Earth contact sheet 6 frames in {total_s:.2f}s ({total_s/6.0:.2f}s/frame)", flush=True)

    sheet_path = contact_dir / "super_earth_contact_sheet.png"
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
    with tempfile.TemporaryDirectory(prefix=f"earth-{mode_name}-") as td:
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

        encode_vp9_from_frames(fdir, out_webm, crf=crf, ext="tga")
    scene.render.image_settings.file_format = "PNG"


def write_posters_and_manifest(out_dir: Path, canonical_png: Path) -> None:
    poster_jpg = out_dir / "super_earth.poster.jpg"
    thumb_jpg = out_dir / "super_earth.thumb.jpg"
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
        "id": "super_earth",
        "kind": "video",
        "title_tr": "Super Dünya",
        "title_en": "Super Earth",
        "entry": "super_earth.webm",
        "transition_video": "super_earth_transition.webm",
        "poster": "super_earth.poster.jpg",
        "thumb": "super_earth.thumb.jpg",
        "supports_transition": True,
        "baked_ease_out": True,
        "theme_adaptive": False,
        "fps_hw": FPS,
        "fps_sw": 12,
        "speed": 1.0,
        "accent_reactive": False,
        "sort_order": 7,
    }
    (out_dir / "super_earth.meta.json").write_text(
        json.dumps(meta, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )
    print("[OK] Wrote super_earth.poster.jpg, super_earth.thumb.jpg, super_earth.meta.json", flush=True)


def main() -> int:
    args = parse_args()
    rig = build_scene()
    backend = configure_cycles_optix(rig["scene"], args.samples)
    print(f"[INFO] Super Earth Cycles backend={backend}, samples={args.samples}, res={W}x{H}@{FPS}fps", flush=True)

    if args.mode == "contact":
        cdir = args.contact_dir or (Path(tempfile.gettempdir()) / "super_earth_contact")
        render_contact_sheet(rig, cdir)
        return 0

    args.out_dir.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="earth-canonical-") as ctd:
        canonical_png = Path(ctd) / "canonical.png"
        if args.mode in ("transition", "all"):
            render_sequence(
                rig,
                "transition",
                TRANSITION_FRAMES,
                args.out_dir / "super_earth_transition.webm",
                crf=args.crf,
            )
        if args.mode in ("loop", "all"):
            render_sequence(
                rig,
                "loop",
                LOOP_FRAMES,
                args.out_dir / "super_earth.webm",
                crf=args.crf,
                save_canonical_still=canonical_png,
            )
            if canonical_png.is_file():
                write_posters_and_manifest(args.out_dir, canonical_png)
    return 0


if __name__ == "__main__":
    sys.exit(main())

#!/usr/bin/env python3
"""Deterministic Blender 5.x Cycles OptiX (Quadro RTX 4000) renderer for BlazeOS
SolarWallpaper `super_saturn` (Super Satürn / Super Saturn).

Produces two boundary-locked 1920x1080 @ 60fps VP9 (CRF 20) clips:
  - super_saturn_transition.webm (150 frames = 2.5s, baked cubic ease-out):
      Frame 0   = wide sunlit ringed Saturn floating in crisp starfield (Lock / SDDM Frame 0)
      Frame 149 = dramatic low-orbit close-up with dark-crescent Saturn + glowing burnt-amber
                  sunlit limb in lower-left, starry cosmic gulf in center, and blazing golden /
                  champagne / rose-gold concentric ring arches sweeping across upper-right
  - super_saturn.webm (240 frames = 4.0s):
      Seamless periodic orbital drift loop starting and ending on Frame 149 bit-for-bit.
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
    parser = argparse.ArgumentParser(description="Render BlazeOS super_saturn 3D wallpaper")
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
    scene.cycles.adaptive_threshold = 0.022
    scene.cycles.use_denoising = True
    scene.cycles.max_bounces = 6
    scene.cycles.diffuse_bounces = 2
    scene.cycles.glossy_bounces = 2
    scene.cycles.transmission_bounces = 2
    scene.cycles.transparent_max_bounces = 8
    scene.cycles.volume_bounces = 0
    scene.cycles.sample_clamp_direct = 14.0
    scene.cycles.sample_clamp_indirect = 4.0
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
    scene.view_settings.exposure = -0.15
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
    world = bpy.data.worlds.new("DeepSpaceStars")
    scene.world = world
    nt = world.node_tree
    nodes = nt.nodes
    links = nt.links
    nodes.clear()

    out = nodes.new("ShaderNodeOutputWorld")
    bg = nodes.new("ShaderNodeBackground")
    bg.inputs["Strength"].default_value = 1.0

    tex_coord = nodes.new("ShaderNodeTexCoord")

    # Crisp astronomical stars (layer 1: sparse bright pinpoints)
    vor1 = nodes.new("ShaderNodeTexVoronoi")
    vor1.inputs["Scale"].default_value = 165.0
    vor1.inputs["Randomness"].default_value = 1.0
    links.new(tex_coord.outputs["Generated"], vor1.inputs["Vector"])

    ramp1 = nodes.new("ShaderNodeValToRGB")
    ramp1.color_ramp.elements[0].position = 0.0
    ramp1.color_ramp.elements[0].color = (1.6, 1.5, 1.38, 1.0)
    ramp1.color_ramp.elements[1].position = 0.052
    ramp1.color_ramp.elements[1].color = (0.0, 0.0, 0.0, 1.0)
    links.new(vor1.outputs["Distance"], ramp1.inputs["Fac"])

    # Delicate fine star-dust field visible inside the cosmic gap between Saturn & rings
    vor2 = nodes.new("ShaderNodeTexVoronoi")
    vor2.inputs["Scale"].default_value = 390.0
    vor2.inputs["Randomness"].default_value = 1.0
    links.new(tex_coord.outputs["Generated"], vor2.inputs["Vector"])

    ramp2 = nodes.new("ShaderNodeValToRGB")
    ramp2.color_ramp.elements[0].position = 0.0
    ramp2.color_ramp.elements[0].color = (0.65, 0.68, 0.80, 1.0)
    ramp2.color_ramp.elements[1].position = 0.045
    ramp2.color_ramp.elements[1].color = (0.0, 0.0, 0.0, 1.0)
    links.new(vor2.outputs["Distance"], ramp2.inputs["Fac"])

    # Whisper of deep-space dust glow (keeps black pure OLED black overall)
    dust = nodes.new("ShaderNodeTexNoise")
    dust.inputs["Scale"].default_value = 3.8
    dust.inputs["Detail"].default_value = 6.0
    dust.inputs["Roughness"].default_value = 0.55
    links.new(tex_coord.outputs["Generated"], dust.inputs["Vector"])

    dust_ramp = nodes.new("ShaderNodeValToRGB")
    dust_ramp.color_ramp.elements[0].position = 0.54
    dust_ramp.color_ramp.elements[0].color = (0.0, 0.0, 0.0, 1.0)
    dust_ramp.color_ramp.elements[1].position = 0.90
    dust_ramp.color_ramp.elements[1].color = (0.018, 0.014, 0.020, 1.0)
    links.new(dust.outputs["Fac"], dust_ramp.inputs["Fac"])

    add1 = nodes.new("ShaderNodeMix")
    add1.data_type = "RGBA"
    add1.blend_type = "ADD"
    add1.inputs["Factor"].default_value = 1.0
    links.new(ramp1.outputs["Color"], add1.inputs["A"])
    links.new(ramp2.outputs["Color"], add1.inputs["B"])

    add2 = nodes.new("ShaderNodeMix")
    add2.data_type = "RGBA"
    add2.blend_type = "ADD"
    add2.inputs["Factor"].default_value = 1.0
    links.new(add1.outputs["Result"], add2.inputs["A"])
    links.new(dust_ramp.outputs["Color"], add2.inputs["B"])

    links.new(add2.outputs["Result"], bg.inputs["Color"])
    links.new(bg.outputs["Background"], out.inputs["Surface"])


def build_saturn_planet_material(sun_dir: Vector) -> bpy.types.Material:
    """Silky creamy-ochre / golden-terracotta gas giant shader with smooth organic
    zonal cloud belts (zero repetitive stripes) and integrated sunlit atmospheric
    Fresnel limb scatter matching Concept 2 cleanly."""
    mat = bpy.data.materials.new("SuperSaturnPlanetMat")
    nt = mat.node_tree
    nodes = nt.nodes
    links = nt.links
    nodes.clear()

    out = nodes.new("ShaderNodeOutputMaterial")
    bsdf = nodes.new("ShaderNodeBsdfPrincipled")
    bsdf.inputs["Roughness"].default_value = 0.88
    bsdf.inputs["Specular IOR Level"].default_value = 0.08

    tex = nodes.new("ShaderNodeTexCoord")
    sep = nodes.new("ShaderNodeSeparateXYZ")
    links.new(tex.outputs["Object"], sep.inputs["Vector"])

    # Stretched zonal atmospheric noise (broad horizontal bands, zero corduroy striping)
    zonal_map = nodes.new("ShaderNodeMapping")
    zonal_map.inputs["Scale"].default_value = (0.55, 0.55, 4.8)
    links.new(tex.outputs["Object"], zonal_map.inputs["Vector"])

    zonal_noise = nodes.new("ShaderNodeTexNoise")
    zonal_noise.inputs["Scale"].default_value = 1.65
    zonal_noise.inputs["Detail"].default_value = 8.0
    zonal_noise.inputs["Roughness"].default_value = 0.52
    zonal_noise.inputs["Distortion"].default_value = 0.45
    links.new(zonal_map.outputs["Vector"], zonal_noise.inputs["Vector"])

    # Normalize latitude Z in [-2, 2] -> [0, 1]
    lat_map = nodes.new("ShaderNodeMapRange")
    lat_map.inputs["From Min"].default_value = -2.0
    lat_map.inputs["From Max"].default_value = 2.0
    lat_map.inputs["To Min"].default_value = 0.0
    lat_map.inputs["To Max"].default_value = 1.0
    links.new(sep.outputs["Z"], lat_map.inputs["Value"])

    # Gently perturb latitude with stretched zonal noise
    lat_pert = nodes.new("ShaderNodeMath")
    lat_pert.operation = "MULTIPLY_ADD"
    lat_pert.inputs[1].default_value = 0.16
    links.new(zonal_noise.outputs["Fac"], lat_pert.inputs[0])
    links.new(lat_map.outputs["Result"], lat_pert.inputs[2])

    # Authentic creamy gold / warm honey / dusty amber / terracotta Saturn bands
    ramp = nodes.new("ShaderNodeValToRGB")
    cr = ramp.color_ramp
    cr.interpolation = "B_SPLINE"
    stops = [
        (0.06, (0.34, 0.15, 0.07, 1.0)),
        (0.20, (0.62, 0.30, 0.12, 1.0)),
        (0.34, (0.82, 0.48, 0.20, 1.0)),
        (0.46, (0.96, 0.68, 0.32, 1.0)),
        (0.54, (0.99, 0.78, 0.42, 1.0)),
        (0.64, (0.86, 0.53, 0.22, 1.0)),
        (0.76, (0.66, 0.34, 0.14, 1.0)),
        (0.88, (0.48, 0.22, 0.10, 1.0)),
        (0.96, (0.30, 0.12, 0.06, 1.0)),
    ]
    cr.elements[0].position, cr.elements[0].color = stops[0]
    cr.elements[1].position, cr.elements[1].color = stops[-1]
    for pos, col in stops[1:-1]:
        el = cr.elements.new(pos)
        el.color = col
    links.new(lat_pert.outputs["Value"], ramp.inputs["Fac"])

    # Grazing warm terracotta tint toward horizon
    lw = nodes.new("ShaderNodeLayerWeight")
    lw.inputs["Blend"].default_value = 0.34
    limb_col = nodes.new("ShaderNodeMix")
    limb_col.data_type = "RGBA"
    limb_col.inputs["B"].default_value = (0.86, 0.30, 0.12, 1.0)
    links.new(lw.outputs["Facing"], limb_col.inputs["Factor"])
    links.new(ramp.outputs["Color"], limb_col.inputs["A"])
    links.new(limb_col.outputs["Result"], bsdf.inputs["Base Color"])

    # Seamless sunlit atmospheric limb scattering directly in surface emission (ZERO outer shell artifact!)
    # Glows velvety terracotta-amber right along the grazing crescent catching solar forward-scatter!
    geom = nodes.new("ShaderNodeNewGeometry")
    sun_vec = nodes.new("ShaderNodeCombineXYZ")
    sn = sun_dir.normalized()
    sun_vec.inputs["X"].default_value = sn.x
    sun_vec.inputs["Y"].default_value = sn.y
    sun_vec.inputs["Z"].default_value = sn.z

    dot_sun = nodes.new("ShaderNodeVectorMath")
    dot_sun.operation = "DOT_PRODUCT"
    links.new(geom.outputs["Normal"], dot_sun.inputs[0])
    links.new(sun_vec.outputs["Vector"], dot_sun.inputs[1])

    # Wrap smoothly slightly past the terminator so crescent rim burns luminous burnt-amber!
    sun_wrap = nodes.new("ShaderNodeMapRange")
    sun_wrap.clamp = True
    sun_wrap.inputs["From Min"].default_value = -0.35
    sun_wrap.inputs["From Max"].default_value = 0.45
    sun_wrap.inputs["To Min"].default_value = 0.0
    sun_wrap.inputs["To Max"].default_value = 1.0
    links.new(dot_sun.outputs["Value"], sun_wrap.inputs["Value"])

    lw_rim = nodes.new("ShaderNodeLayerWeight")
    lw_rim.inputs["Blend"].default_value = 0.52
    rim_pow = nodes.new("ShaderNodeMath")
    rim_pow.operation = "POWER"
    rim_pow.inputs[1].default_value = 3.8
    links.new(lw_rim.outputs["Facing"], rim_pow.inputs[0])

    rim_str = nodes.new("ShaderNodeMath")
    rim_str.operation = "MULTIPLY"
    links.new(rim_pow.outputs["Value"], rim_str.inputs[0])
    links.new(sun_wrap.outputs["Result"], rim_str.inputs[1])

    rim_gain = nodes.new("ShaderNodeMath")
    rim_gain.operation = "MULTIPLY"
    rim_gain.inputs[1].default_value = 2.4
    links.new(rim_str.outputs["Value"], rim_gain.inputs[0])

    # Color transitions from rich burnt-terracotta to bright warm apricot right at the sharpest edge
    rim_ramp = nodes.new("ShaderNodeValToRGB")
    rim_ramp.color_ramp.elements[0].position = 0.10
    rim_ramp.color_ramp.elements[0].color = (0.72, 0.22, 0.09, 1.0)
    el_m = rim_ramp.color_ramp.elements.new(0.65)
    el_m.color = (1.00, 0.50, 0.22, 1.0)
    rim_ramp.color_ramp.elements[1].position = 0.96
    rim_ramp.color_ramp.elements[1].color = (1.00, 0.84, 0.62, 1.0)
    links.new(rim_pow.outputs["Value"], rim_ramp.inputs["Fac"])

    links.new(rim_ramp.outputs["Color"], bsdf.inputs["Emission Color"])
    links.new(rim_gain.outputs["Value"], bsdf.inputs["Emission Strength"])

    links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])
    return mat


def create_ring_mesh(
    name: str,
    r_inner: float = 2.65,
    r_outer: float = 6.20,
    segs_ang: int = 320,
    segs_rad: int = 48,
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


def build_saturn_rings_material() -> bpy.types.Material:
    """Blazing multi-band translucent icy Saturn rings with ultra-crisp concentric
    filaments, champagne-ivory & warm-gold crests, shimmering dusty rose-pink inner
    band, and clean Cassini/Encke divisions matching Concept 2."""
    mat = bpy.data.materials.new("SuperSaturnRingsMat")
    nt = mat.node_tree
    nodes = nt.nodes
    links = nt.links
    nodes.clear()

    out = nodes.new("ShaderNodeOutputMaterial")
    uv = nodes.new("ShaderNodeTexCoord")
    sep = nodes.new("ShaderNodeSeparateXYZ")
    links.new(uv.outputs["UV"], sep.inputs["Vector"])

    rad_vec = nodes.new("ShaderNodeCombineXYZ")
    links.new(sep.outputs["X"], rad_vec.inputs["X"])

    # High-frequency razor-sharp radial ringlets (2 layered frequencies)
    fine_noise = nodes.new("ShaderNodeTexNoise")
    fine_noise.inputs["Scale"].default_value = 185.0
    fine_noise.inputs["Detail"].default_value = 6.0
    fine_noise.inputs["Roughness"].default_value = 0.55
    links.new(rad_vec.outputs["Vector"], fine_noise.inputs["Vector"])

    med_noise = nodes.new("ShaderNodeTexNoise")
    med_noise.inputs["Scale"].default_value = 48.0
    med_noise.inputs["Detail"].default_value = 5.0
    med_noise.inputs["Roughness"].default_value = 0.52
    links.new(rad_vec.outputs["Vector"], med_noise.inputs["Vector"])

    # Macro ring opacity profile (gossamer C -> blazing dense B -> Cassini -> crisp A -> Encke -> F)
    alpha_ramp = nodes.new("ShaderNodeValToRGB")
    ar = alpha_ramp.color_ramp
    ar.interpolation = "LINEAR"
    alpha_stops = [
        (0.000, (0.00, 0.00, 0.00, 1.0)),
        (0.030, (0.16, 0.16, 0.16, 1.0)),
        (0.130, (0.34, 0.34, 0.34, 1.0)),
        (0.175, (0.86, 0.86, 0.86, 1.0)),  # Inner B-ring luminous rose-gold crest
        (0.320, (0.96, 0.96, 0.96, 1.0)),  # Blazing B-ring core
        (0.490, (0.90, 0.90, 0.90, 1.0)),
        (0.555, (0.94, 0.94, 0.94, 1.0)),
        (0.574, (0.04, 0.04, 0.04, 1.0)),  # Cassini Division
        (0.625, (0.04, 0.04, 0.04, 1.0)),
        (0.648, (0.78, 0.78, 0.78, 1.0)),  # Inner A-ring
        (0.812, (0.68, 0.68, 0.68, 1.0)),
        (0.832, (0.05, 0.05, 0.05, 1.0)),  # Encke Gap
        (0.855, (0.64, 0.64, 0.64, 1.0)),
        (0.948, (0.52, 0.52, 0.52, 1.0)),
        (0.970, (0.02, 0.02, 0.02, 1.0)),
        (0.986, (0.30, 0.30, 0.30, 1.0)),  # F-ring
        (1.000, (0.00, 0.00, 0.00, 1.0)),
    ]
    ar.elements[0].position, ar.elements[0].color = alpha_stops[0]
    ar.elements[1].position, ar.elements[1].color = alpha_stops[-1]
    for pos, col in alpha_stops[1:-1]:
        el = ar.elements.new(pos)
        el.color = col
    links.new(sep.outputs["X"], alpha_ramp.inputs["Fac"])

    ringlet_mod = nodes.new("ShaderNodeMapRange")
    ringlet_mod.inputs["From Min"].default_value = 0.24
    ringlet_mod.inputs["From Max"].default_value = 0.76
    ringlet_mod.inputs["To Min"].default_value = 0.32
    ringlet_mod.inputs["To Max"].default_value = 1.25
    links.new(fine_noise.outputs["Fac"], ringlet_mod.inputs["Value"])

    final_alpha = nodes.new("ShaderNodeMath")
    final_alpha.operation = "MULTIPLY"
    final_alpha.use_clamp = True
    links.new(alpha_ramp.outputs["Color"], final_alpha.inputs[0])
    links.new(ringlet_mod.outputs["Result"], final_alpha.inputs[1])

    # Iconic golden / champagne-ivory / dusty rose-pink ring palette (matching Concept 2!)
    col_ramp = nodes.new("ShaderNodeValToRGB")
    ccr = col_ramp.color_ramp
    ccr.interpolation = "LINEAR"
    col_stops = [
        (0.00, (0.42, 0.16, 0.14, 1.0)),  # Smoky mahogany-rose C-ring
        (0.14, (0.82, 0.34, 0.36, 1.0)),  # Dusty rose-copper inner transition
        (0.21, (1.00, 0.64, 0.68, 1.0)),  # Luminous rose-pink shimmer accent band!
        (0.27, (1.00, 0.90, 0.70, 1.0)),  # Bright champagne ivory filament
        (0.35, (1.00, 0.74, 0.34, 1.0)),  # Radiant warm gold B-ring
        (0.45, (1.00, 0.88, 0.58, 1.0)),  # Luminous cream-gold crest
        (0.54, (0.94, 0.56, 0.28, 1.0)),  # Warm burnt-amber outer B-ring
        (0.66, (0.88, 0.56, 0.34, 1.0)),  # Golden-amber inner A-ring
        (0.78, (1.00, 0.76, 0.48, 1.0)),  # Champagne-gold A-ring
        (0.89, (0.86, 0.46, 0.36, 1.0)),  # Subtle rose-copper outer A-ring
        (1.00, (0.68, 0.34, 0.24, 1.0)),
    ]
    ccr.elements[0].position, ccr.elements[0].color = col_stops[0]
    ccr.elements[1].position, ccr.elements[1].color = col_stops[-1]
    for pos, col in col_stops[1:-1]:
        el = ccr.elements.new(pos)
        el.color = col
    links.new(sep.outputs["X"], col_ramp.inputs["Fac"])

    # High-contrast radial filament gleam
    streak_gain = nodes.new("ShaderNodeMapRange")
    streak_gain.inputs["From Min"].default_value = 0.22
    streak_gain.inputs["From Max"].default_value = 0.78
    streak_gain.inputs["To Min"].default_value = 0.42
    streak_gain.inputs["To Max"].default_value = 1.55
    links.new(med_noise.outputs["Fac"], streak_gain.inputs["Value"])

    fine_sparkle = nodes.new("ShaderNodeMapRange")
    fine_sparkle.inputs["From Min"].default_value = 0.28
    fine_sparkle.inputs["From Max"].default_value = 0.72
    fine_sparkle.inputs["To Min"].default_value = 0.65
    fine_sparkle.inputs["To Max"].default_value = 1.35
    links.new(fine_noise.outputs["Fac"], fine_sparkle.inputs["Value"])

    streak_comb = nodes.new("ShaderNodeMath")
    streak_comb.operation = "MULTIPLY"
    links.new(streak_gain.outputs["Result"], streak_comb.inputs[0])
    links.new(fine_sparkle.outputs["Result"], streak_comb.inputs[1])

    ring_col = nodes.new("ShaderNodeMix")
    ring_col.data_type = "RGBA"
    ring_col.blend_type = "MULTIPLY"
    ring_col.inputs["Factor"].default_value = 0.92
    links.new(col_ramp.outputs["Color"], ring_col.inputs["A"])
    links.new(streak_comb.outputs["Value"], ring_col.inputs["B"])

    # Crisp icy Principled + bright Translucent + subtle internal backlit solar scatter
    # so the rings gleam champagne-gold & rose-gold even with ONE single astronomical Sun!
    bsdf = nodes.new("ShaderNodeBsdfPrincipled")
    bsdf.inputs["Roughness"].default_value = 0.38
    bsdf.inputs["Specular IOR Level"].default_value = 0.50
    links.new(ring_col.outputs["Result"], bsdf.inputs["Base Color"])
    links.new(ring_col.outputs["Result"], bsdf.inputs["Emission Color"])
    bsdf.inputs["Emission Strength"].default_value = 0.22

    translucent = nodes.new("ShaderNodeBsdfTranslucent")
    links.new(ring_col.outputs["Result"], translucent.inputs["Color"])

    ice_shader = nodes.new("ShaderNodeMixShader")
    ice_shader.inputs["Fac"].default_value = 0.55
    links.new(bsdf.outputs["BSDF"], ice_shader.inputs[1])
    links.new(translucent.outputs["BSDF"], ice_shader.inputs[2])

    transp = nodes.new("ShaderNodeBsdfTransparent")
    final_mix = nodes.new("ShaderNodeMixShader")
    links.new(final_alpha.outputs["Value"], final_mix.inputs["Fac"])
    links.new(transp.outputs["BSDF"], final_mix.inputs[1])
    links.new(ice_shader.outputs["Shader"], final_mix.inputs[2])

    links.new(final_mix.outputs["Shader"], out.inputs["Surface"])
    return mat


def ease_super_dive(u: float) -> float:
    """Smooth SuperWallpaper ease curve: silky initial departure + long cubic/quartic
    ease-out landing (t(0)=0, t(1)=1, t'(1)=0) baked directly into the 60 FPS motion."""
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

    # Single true astronomical Solar key light for ONE razor-crisp cosmic terminator (no double shadow!)
    sun_dir = Vector((0.88, 0.34, 0.33)).normalized()
    sun_data = bpy.data.lights.new("SolarKey", type="SUN")
    sun_data.energy = 14.5
    sun_data.color = (1.0, 0.94, 0.84)
    sun_data.angle = math.radians(0.55)
    sun_obj = bpy.data.objects.new("SolarKey", sun_data)
    scene.collection.objects.link(sun_obj)
    sun_obj.rotation_mode = "QUATERNION"
    sun_obj.rotation_quaternion = (-sun_dir).to_track_quat("-Z", "Y")

    # Saturn root group tilted gracefully diagonally (matching Concept 2)
    saturn_root = bpy.data.objects.new("SaturnRoot", None)
    scene.collection.objects.link(saturn_root)
    saturn_root.rotation_euler = (math.radians(14.0), math.radians(-22.0), math.radians(6.0))

    # Saturn oblate gas-giant body (integrated smooth atmospheric rim, zero hard shell outline!)
    bpy.ops.mesh.primitive_uv_sphere_add(segments=128, ring_count=64, radius=2.0, location=(0.0, 0.0, 0.0))
    planet_obj = bpy.context.active_object
    planet_obj.name = "SaturnBody"
    planet_obj.scale = (1.0, 1.0, 0.91)
    for p in planet_obj.data.polygons:
        p.use_smooth = True
    planet_obj.data.materials.append(build_saturn_planet_material(sun_dir))
    planet_obj.parent = saturn_root

    # Concentric icy rings
    ring_mesh = create_ring_mesh("SaturnRingsMesh")
    ring_obj = bpy.data.objects.new("SaturnRings", ring_mesh)
    scene.collection.objects.link(ring_obj)
    ring_obj.data.materials.append(build_saturn_rings_material())
    ring_obj.parent = saturn_root

    # Camera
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
        "saturn_root": saturn_root,
        "planet": planet_obj,
        "rings": ring_obj,
    }


def apply_pose(rig: dict, phase_open: float, loop_angle: float) -> None:
    """Shared deterministic pose function guaranteeing Transition(149) == Loop(0) == Loop(240)."""
    t = ease_super_dive(phase_open)

    # Frame 0 (Wide Lock Screen Pose): sleek low-angle sunlit Saturn + thin diagonal rings
    # centered cleanly with rich dark starry space around it (Concept 2 wide frame!)
    loc_start = Vector((1.10, -18.80, 1.95))
    tgt_start = Vector((0.00, 0.00, 0.12))
    roll_start = 12.0
    lens_start = 52.0

    # Sweeping curved orbital fly-in swinging gracefully around Saturn's dark flank
    loc_mid = Vector((-5.20, -10.20, 2.75))
    tgt_mid = Vector((1.35, 0.75, 0.55))

    # Frame 149 (Close-Up Desktop Pose matching Concept 2 final frame adapted for 16:9!):
    # Dark-crescent Saturn + glowing burnt-amber sunlit rim anchors lower-left,
    # starry black cosmic gulf opens in center, and sweeping golden/rose-gold ring arches
    # fill the upper-right sky diagonally!
    loc_end = Vector((-5.05, -2.55, 2.25))
    tgt_end = Vector((2.15, 2.15, 0.85))
    roll_end = -18.0
    lens_end = 33.0

    omt = 1.0 - t
    loc = (omt * omt) * loc_start + (2.0 * omt * t) * loc_mid + (t * t) * loc_end
    tgt = (omt * omt) * tgt_start + (2.0 * omt * t) * tgt_mid + (t * t) * tgt_end
    roll = roll_start + (roll_end - roll_start) * t
    lens = lens_start + (lens_end - lens_start) * t

    # Seamless periodic orbital drift during Loop (exact 0 offset at loop_angle == 0 and 2*pi)
    drift_sin = math.sin(loop_angle)
    drift_cos0 = 1.0 - math.cos(loop_angle)
    loc = loc + Vector((0.20 * drift_sin, 0.16 * drift_cos0, 0.11 * drift_sin))
    tgt = tgt + Vector((0.06 * drift_sin, 0.06 * drift_cos0, 0.03 * drift_sin))
    roll += 1.2 * drift_sin

    rig["cam_data"].lens = lens
    point_camera(rig["cam"], loc, tgt, roll)

    rig["planet"].rotation_euler = (0.0, 0.0, 0.22 * t + 0.035 * drift_sin)
    rig["rings"].rotation_euler = (0.0, 0.0, 0.14 * t + 0.025 * drift_sin)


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
        ("trans_149_closeup", 1.0, 0.0),
        ("loop_120_drift", 1.0, math.pi),
        ("loop_239_seam", 1.0, math.tau * (239.0 / LOOP_FRAMES)),
    ]
    t0 = time.time()
    rendered_paths = []
    for label, p_open, l_ang in keyframes:
        apply_pose(rig, p_open, l_ang)
        out_png = contact_dir / f"super_saturn_{label}.png"
        scene.render.filepath = str(out_png)
        t_f = time.time()
        bpy.ops.render.render(write_still=True)
        print(f"[FRAME] {label}: {time.time() - t_f:.2f}s -> {out_png}", flush=True)
        rendered_paths.append((label, out_png))
    total_s = time.time() - t0
    print(f"[DONE] Saturn contact sheet 6 frames in {total_s:.2f}s ({total_s/6.0:.2f}s/frame)", flush=True)

    sheet_path = contact_dir / "super_saturn_contact_sheet.png"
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
    with tempfile.TemporaryDirectory(prefix=f"saturn-{mode_name}-") as td:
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
    poster_jpg = out_dir / "super_saturn.poster.jpg"
    thumb_jpg = out_dir / "super_saturn.thumb.jpg"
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
        "id": "super_saturn",
        "kind": "video",
        "title_tr": "Super Satürn",
        "title_en": "Super Saturn",
        "entry": "super_saturn.webm",
        "transition_video": "super_saturn_transition.webm",
        "poster": "super_saturn.poster.jpg",
        "thumb": "super_saturn.thumb.jpg",
        "supports_transition": True,
        "baked_ease_out": True,
        "theme_adaptive": False,
        "fps_hw": FPS,
        "fps_sw": 12,
        "speed": 1.0,
        "accent_reactive": False,
        "sort_order": 5,
    }
    (out_dir / "super_saturn.meta.json").write_text(
        json.dumps(meta, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )
    print("[OK] Wrote super_saturn.poster.jpg, super_saturn.thumb.jpg, super_saturn.meta.json", flush=True)


def main() -> int:
    args = parse_args()
    rig = build_scene()
    backend = configure_cycles_optix(rig["scene"], args.samples)
    print(f"[INFO] Super Saturn Cycles backend={backend}, samples={args.samples}, res={W}x{H}@{FPS}fps", flush=True)

    if args.mode == "contact":
        cdir = args.contact_dir or (Path(tempfile.gettempdir()) / "super_saturn_contact")
        render_contact_sheet(rig, cdir)
        return 0

    args.out_dir.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="saturn-canonical-") as ctd:
        canonical_png = Path(ctd) / "canonical.png"
        if args.mode in ("transition", "all"):
            render_sequence(
                rig,
                "transition",
                TRANSITION_FRAMES,
                args.out_dir / "super_saturn_transition.webm",
                crf=args.crf,
            )
        if args.mode in ("loop", "all"):
            render_sequence(
                rig,
                "loop",
                LOOP_FRAMES,
                args.out_dir / "super_saturn.webm",
                crf=args.crf,
                save_canonical_still=canonical_png,
            )
            if canonical_png.is_file():
                write_posters_and_manifest(args.out_dir, canonical_png)
    return 0


if __name__ == "__main__":
    sys.exit(main())

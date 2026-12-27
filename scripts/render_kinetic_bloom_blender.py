#!/usr/bin/env python3
"""Deterministic Blender 5.x Cycles OptiX (Quadro RTX 4000) renderer for BlazeOS
SolarWallpaper `kinetic_bloom` (Kinetik Yaprak / Kinetic Bloom).

Produces two boundary-locked 1920x1080 @ 60fps VP9 (CRF 18) clips:
  - kinetic_bloom_transition.webm (180 frames = 3.0s):
      Frame 0   = luminous frosted pearl droplet floating in pure #000 obsidian void (SDDM Frame 0)
      Frame 179 = canonical lush 3D translucent teal helical fan bloom (bit-matched to Loop Frame 0)
  - kinetic_bloom.webm (480 frames = 8.0s):
      Seamless periodic loop starting and ending on the identical canonical open bloom,
      with serene organic petal breathing and gliding pearlescent specular ribbons.
"""

from __future__ import annotations

import argparse
import json
import math
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import bpy
from mathutils import Vector

SCRIPT_PATH = Path(__file__).resolve()
REPO_ROOT = SCRIPT_PATH.parent.parent
DEFAULT_OUT_DIR = REPO_ROOT / "blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers"

W, H = 1920, 1080
FPS = 60
TRANSITION_FRAMES = 150  # 2.5s @ 60fps crisp HyperOS login unfold
LOOP_FRAMES = 360        # 6.0s @ 60fps seamless periodic breathing + sweep loop


def parse_args() -> argparse.Namespace:
    argv = sys.argv
    if "--" in argv:
        argv = argv[argv.index("--") + 1 :]
    else:
        argv = []
    parser = argparse.ArgumentParser(description="Render BlazeOS kinetic_bloom 3D wallpaper")
    parser.add_argument(
        "--mode",
        choices=["contact-sheet", "transition", "loop", "all"],
        default="contact-sheet",
    )
    parser.add_argument("--samples", type=int, default=16)
    parser.add_argument("--out-dir", type=Path, default=DEFAULT_OUT_DIR)
    parser.add_argument("--contact-dir", type=Path, default=None)
    return parser.parse_args(argv)


def configure_cycles_optix(scene: bpy.types.Scene, samples: int) -> str:
    scene.render.engine = "CYCLES"
    scene.cycles.samples = samples
    scene.cycles.use_adaptive_sampling = True
    scene.cycles.adaptive_threshold = 0.035
    scene.cycles.use_denoising = True
    scene.cycles.max_bounces = 4
    scene.cycles.diffuse_bounces = 2
    scene.cycles.glossy_bounces = 2
    scene.cycles.transmission_bounces = 0
    scene.cycles.transparent_max_bounces = 2
    scene.cycles.volume_bounces = 0
    scene.cycles.sample_clamp_direct = 10.0
    scene.cycles.sample_clamp_indirect = 3.0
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
    # Moody studio exposure so 80% of petals stay deep jewel teal while sweeping specular bands shine crisp white
    scene.view_settings.exposure = -1.05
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


def build_petal_material() -> bpy.types.Material:
    """Deep jewel oceanic teal frosted-silk shader with crisp luminous aqua scalloped rim,
    silky micro-ribbed organza weave, and pearlescent gliding specular coat."""
    mat = bpy.data.materials.new("KineticBloomTealSilk")
    mat.use_nodes = True
    nt = mat.node_tree
    nodes = nt.nodes
    links = nt.links
    nodes.clear()

    out = nodes.new("ShaderNodeOutputMaterial")
    out.location = (1050, 0)

    bsdf = nodes.new("ShaderNodeBsdfPrincipled")
    bsdf.location = (600, 40)

    tex_coord = nodes.new("ShaderNodeTexCoord")
    tex_coord.location = (-960, 0)

    sep_uv = nodes.new("ShaderNodeSeparateXYZ")
    sep_uv.location = (-740, 220)
    links.new(tex_coord.outputs["UV"], sep_uv.inputs["Vector"])

    # Scalloped petal border detector: u near 0/1 or tip v near 1
    u_sub = nodes.new("ShaderNodeMath")
    u_sub.operation = "MULTIPLY_ADD"
    u_sub.location = (-520, 360)
    u_sub.inputs[1].default_value = 2.0
    u_sub.inputs[2].default_value = -1.0
    links.new(sep_uv.outputs["X"], u_sub.inputs[0])

    u_abs = nodes.new("ShaderNodeMath")
    u_abs.operation = "ABSOLUTE"
    u_abs.location = (-340, 360)
    links.new(u_sub.outputs["Value"], u_abs.inputs[0])

    edge_max = nodes.new("ShaderNodeMath")
    edge_max.operation = "MAXIMUM"
    edge_max.location = (-160, 340)
    links.new(u_abs.outputs["Value"], edge_max.inputs[0])
    links.new(sep_uv.outputs["Y"], edge_max.inputs[1])

    edge_ramp = nodes.new("ShaderNodeValToRGB")
    edge_ramp.location = (40, 340)
    edge_ramp.color_ramp.elements[0].position = 0.90
    edge_ramp.color_ramp.elements[0].color = (0.0, 0.0, 0.0, 1.0)
    edge_ramp.color_ramp.elements[1].position = 0.995
    edge_ramp.color_ramp.elements[1].color = (1.0, 1.0, 1.0, 1.0)
    links.new(edge_max.outputs["Value"], edge_ramp.inputs["Fac"])

    # Rich, deep, saturated teal/turquoise palette (inspired directly by Concept #1 frames 00:02/00:05/00:08)
    obj_info = nodes.new("ShaderNodeObjectInfo")
    obj_info.location = (-740, -60)

    v_var = nodes.new("ShaderNodeMath")
    v_var.operation = "MULTIPLY_ADD"
    v_var.location = (-500, 140)
    v_var.inputs[1].default_value = 0.10
    links.new(obj_info.outputs["Random"], v_var.inputs[0])
    links.new(sep_uv.outputs["Y"], v_var.inputs[2])

    ramp = nodes.new("ShaderNodeValToRGB")
    ramp.location = (-240, 140)
    cr = ramp.color_ramp
    cr.interpolation = "B_SPLINE"
    cr.elements[0].position = 0.00
    cr.elements[0].color = (0.004, 0.026, 0.036, 1.0)  # deep abyssal ocean teal base
    cr.elements[1].position = 0.38
    cr.elements[1].color = (0.014, 0.118, 0.148, 1.0)  # moody jade-teal core
    e2 = cr.elements.new(0.75)
    e2.color = (0.048, 0.295, 0.345, 1.0)              # rich luminous turquoise blade
    e3 = cr.elements.new(0.98)
    e3.color = (0.210, 0.560, 0.615, 1.0)              # cool frosted seafoam tip
    links.new(v_var.outputs["Value"], ramp.inputs["Fac"])

    # Crisp thin luminous aqua-pearl rim along every overlapping scalloped petal edge
    mix_col = nodes.new("ShaderNodeMix")
    mix_col.data_type = "RGBA"
    mix_col.location = (320, 200)
    mix_col.inputs["B"].default_value = (0.48, 0.86, 0.92, 1.0)
    links.new(edge_ramp.outputs["Color"], mix_col.inputs["Factor"])
    links.new(ramp.outputs["Color"], mix_col.inputs["A"])
    links.new(mix_col.outputs["Result"], bsdf.inputs["Base Color"])

    # Subtle razor-thin edge luminescence so shadowed petals separate cleanly like backlit frosted glass
    layer_w = nodes.new("ShaderNodeLayerWeight")
    layer_w.location = (-240, -100)
    layer_w.inputs["Blend"].default_value = 0.18

    rim_add = nodes.new("ShaderNodeMath")
    rim_add.operation = "MULTIPLY_ADD"
    rim_add.location = (60, -60)
    rim_add.inputs[1].default_value = 0.85
    links.new(edge_ramp.outputs["Color"], rim_add.inputs[0])
    links.new(layer_w.outputs["Fresnel"], rim_add.inputs[2])

    emit_mul = nodes.new("ShaderNodeMath")
    emit_mul.operation = "MULTIPLY"
    emit_mul.location = (320, -60)
    emit_mul.inputs[1].default_value = 0.22
    links.new(rim_add.outputs["Value"], emit_mul.inputs[0])

    bsdf.inputs["Emission Color"].default_value = (0.22, 0.78, 0.86, 1.0)
    links.new(emit_mul.outputs["Value"], bsdf.inputs["Emission Strength"])

    # Satin translucent silk + glossy clearcoat for sweeping bright white specular ribbons!
    bsdf.inputs["Metallic"].default_value = 0.12
    bsdf.inputs["IOR"].default_value = 1.48
    if "Specular IOR Level" in bsdf.inputs:
        bsdf.inputs["Specular IOR Level"].default_value = 0.82
    if "Subsurface Weight" in bsdf.inputs:
        bsdf.inputs["Subsurface Weight"].default_value = 0.36
        try:
            bsdf.subsurface_method = "BURLEY"
        except Exception:
            pass
    if "Subsurface Scale" in bsdf.inputs:
        bsdf.inputs["Subsurface Scale"].default_value = 0.06
    if "Coat Weight" in bsdf.inputs:
        bsdf.inputs["Coat Weight"].default_value = 0.95
    if "Coat Roughness" in bsdf.inputs:
        bsdf.inputs["Coat Roughness"].default_value = 0.11
    if "Anisotropic" in bsdf.inputs:
        bsdf.inputs["Anisotropic"].default_value = 0.65

    # Fine longitudinal organza micro-rib weave (signature texture visible in Concept #1!)
    wave_rib = nodes.new("ShaderNodeTexWave")
    wave_rib.location = (-500, -340)
    wave_rib.wave_type = "BANDS"
    wave_rib.bands_direction = "X"
    wave_rib.wave_profile = "SIN"
    wave_rib.inputs["Scale"].default_value = 64.0
    wave_rib.inputs["Distortion"].default_value = 0.20
    wave_rib.inputs["Detail"].default_value = 1.0
    links.new(tex_coord.outputs["UV"], wave_rib.inputs["Vector"])

    wave_fine = nodes.new("ShaderNodeTexWave")
    wave_fine.location = (-500, -560)
    wave_fine.wave_type = "BANDS"
    wave_fine.bands_direction = "Y"
    wave_fine.inputs["Scale"].default_value = 105.0
    wave_fine.inputs["Distortion"].default_value = 0.10
    links.new(tex_coord.outputs["UV"], wave_fine.inputs["Vector"])

    rib_mix = nodes.new("ShaderNodeMath")
    rib_mix.operation = "MULTIPLY_ADD"
    rib_mix.location = (-220, -380)
    rib_mix.inputs[1].default_value = 0.30
    links.new(wave_fine.outputs["Fac"], rib_mix.inputs[0])
    links.new(wave_rib.outputs["Fac"], rib_mix.inputs[2])

    rough_map = nodes.new("ShaderNodeMapRange")
    rough_map.location = (220, -200)
    rough_map.inputs["From Min"].default_value = 0.0
    rough_map.inputs["From Max"].default_value = 1.30
    rough_map.inputs["To Min"].default_value = 0.18
    rough_map.inputs["To Max"].default_value = 0.34
    links.new(rib_mix.outputs["Value"], rough_map.inputs["Value"])
    links.new(rough_map.outputs["Result"], bsdf.inputs["Roughness"])

    bump = nodes.new("ShaderNodeBump")
    bump.location = (220, -400)
    bump.inputs["Strength"].default_value = 0.18
    bump.inputs["Distance"].default_value = 0.008
    links.new(rib_mix.outputs["Value"], bump.inputs["Height"])
    links.new(bump.outputs["Normal"], bsdf.inputs["Normal"])

    links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])
    return mat


def build_droplet_material() -> bpy.types.Material:
    mat = bpy.data.materials.new("KineticBloomDropletMat")
    mat.use_nodes = True
    nt = mat.node_tree
    nodes = nt.nodes
    links = nt.links
    nodes.clear()

    out = nodes.new("ShaderNodeOutputMaterial")
    bsdf = nodes.new("ShaderNodeBsdfPrincipled")
    bsdf.inputs["Base Color"].default_value = (0.45, 0.80, 0.88, 1.0)
    bsdf.inputs["Roughness"].default_value = 0.16
    bsdf.inputs["IOR"].default_value = 1.48
    if "Subsurface Weight" in bsdf.inputs:
        bsdf.inputs["Subsurface Weight"].default_value = 0.45
        try:
            bsdf.subsurface_method = "BURLEY"
        except Exception:
            pass
    if "Coat Weight" in bsdf.inputs:
        bsdf.inputs["Coat Weight"].default_value = 0.95
    if "Coat Roughness" in bsdf.inputs:
        bsdf.inputs["Coat Roughness"].default_value = 0.05
    bsdf.inputs["Emission Color"].default_value = (0.42, 0.82, 0.90, 1.0)
    bsdf.inputs["Emission Strength"].default_value = 0.45

    links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])
    return mat


def create_curved_wing_petal_mesh(
    name: str,
    length: float,
    max_width: float,
    inplane_curve: float,
    depth_arch: float,
    cup: float,
    twist: float,
    tip_taper: float = 0.72,
    nu: int = 24,
    nv: int = 48,
) -> bpy.types.Mesh:
    """Create an ultra-smooth double-curved sculpted petal in camera view coordinates (+Z length,
    +X width/sickle curve, +Y depth/cup) with cosine-clustered tip rings for zero faceting."""
    mesh = bpy.data.meshes.new(name)
    verts = []
    faces = []
    uvs = []

    for j in range(nv + 1):
        # Cosine clustering puts dense smooth rows right at the rounded scalloped tip!
        v = math.sin((j / nv) * (math.pi * 0.5))
        if v < tip_taper:
            w_prof = 0.04 + 0.96 * (math.sin((v / tip_taper) * (math.pi * 0.5)) ** 0.85)
        else:
            tv = (v - tip_taper) / max(1e-4, 1.0 - tip_taper)
            w_prof = math.sqrt(max(0.0, 1.0 - tv * tv))
        half_w = 0.5 * max_width * w_prof

        z_spine = v * length
        x_spine = inplane_curve * (v ** 1.95)
        y_spine = depth_arch * (v ** 1.65)

        dx_dv = inplane_curve * 1.95 * (v ** 0.95) if v > 1e-4 else 0.0
        dz_dv = length
        inv_t = 1.0 / math.hypot(dx_dv, dz_dv)
        nx_sp = dz_dv * inv_t
        nz_sp = -dx_dv * inv_t

        tw = twist * (v ** 1.2)
        ct, st = math.cos(tw), math.sin(tw)

        for i in range(nu + 1):
            u = i / nu
            s = u * 2.0 - 1.0
            w_loc = s * half_w
            y_cup = cup * (1.0 - s * s) * math.sin(v * math.pi)

            w_rot = w_loc * ct - y_cup * st
            y_rot = w_loc * st + y_cup * ct

            vx = x_spine + w_rot * nx_sp
            vz = z_spine + w_rot * nz_sp
            vy = y_spine + y_rot
            verts.append((vx, vy, vz))
            uvs.append((u, v))

    stride = nu + 1
    for j in range(nv):
        for i in range(nu):
            a = j * stride + i
            b = a + 1
            c = a + stride + 1
            d = a + stride
            faces.append((a, b, c, d))

    mesh.from_pydata(verts, [], faces)
    mesh.update()

    uv_layer = mesh.uv_layers.new(name="UVMap")
    for poly in mesh.polygons:
        poly.use_smooth = True
        for loop_idx in poly.loop_indices:
            v_idx = mesh.loops[loop_idx].vertex_index
            uv_layer.data[loop_idx].uv = uvs[v_idx]

    return mesh


def ease_out_quart(x: float) -> float:
    x = max(0.0, min(1.0, x))
    return 1.0 - (1.0 - x) ** 4


def ease_in_out_cubic(x: float) -> float:
    x = max(0.0, min(1.0, x))
    return 4 * x * x * x if x < 0.5 else 1 - ((-2 * x + 2) ** 3) / 2


def build_scene() -> dict:
    clear_scene()
    scene = bpy.context.scene

    # Pure OLED obsidian black world
    world = bpy.data.worlds.new("ObsidianVoid")
    scene.world = world
    world.use_nodes = True
    bg = world.node_tree.nodes.get("Background")
    if bg:
        bg.inputs["Color"].default_value = (0.0, 0.0, 0.0, 1.0)
        bg.inputs["Strength"].default_value = 0.0

    # Framing camera capturing the entire sculptural feathered wing tips against pure #000 negative space!
    cam_data = bpy.data.cameras.new("MainCam")
    cam_data.lens = 50.0
    cam_obj = bpy.data.objects.new("MainCam", cam_data)
    scene.collection.objects.link(cam_obj)
    scene.camera = cam_obj
    cam_obj.location = (0.0, -9.60, 0.15)
    cam_obj.rotation_euler = (math.radians(90.0), 0.0, 0.0)

    bloom_root = bpy.data.objects.new("BloomRoot", None)
    scene.collection.objects.link(bloom_root)
    bloom_root.location = (-0.15, 0.0, -0.78)

    petal_mat = build_petal_material()
    droplet_mat = build_droplet_material()

    # Central glowing translucent pearl bud/droplet (SDDM Frame 0 focal hero)
    bpy.ops.mesh.primitive_uv_sphere_add(segments=48, ring_count=32, radius=0.34, location=(0.0, 0.0, 0.0))
    droplet = bpy.context.active_object
    droplet.name = "CenterDroplet"
    droplet.parent = bloom_root
    droplet.data.materials.append(droplet_mat)
    for p in droplet.data.polygons:
        p.use_smooth = True

    # Sculpt 32 layered petals into Concept #1's iconic double-wing spiral vortex:
    #   Wing L (13 tall feathered crescent blades): sweeping from bottom-left (-118 deg) up to top (-8 deg),
    #     with gracefully staggered lengths so individual feathered tips separate cleanly against #000!
    #   Wing R (9 sweeping counter-crescent blades): arching from lower-right (+102 deg) up to upper-right (+32 deg),
    #     framing the dramatic pure-black obsidian sky notch in the upper-right center!
    #   Heart Spiral (10 graduated overlapping scalloped petals): cascading across center foreground!
    petal_specs = []

    # 1. Dominant Left-to-Top Feathered Crescent Wing (13 sculpted blades)
    for i in range(13):
        frac = i / 12.0
        # Dramatic staggered feather profile peaking near upper-left wing crest!
        length = 2.65 + 1.35 * math.sin(frac * math.pi * 0.88 + 0.15) + 0.18 * math.sin(i * 1.9)
        width = 0.64 + 0.28 * math.sin(frac * math.pi * 0.90)
        inplane_curve = 0.88 + 0.48 * math.sin(frac * math.pi)
        depth_arch = 0.42 - 0.62 * frac
        cup = -0.24 - 0.10 * math.sin(frac * math.pi)
        twist = -0.36 + 0.56 * frac

        fan_y = math.radians(-116.0 + 108.0 * frac)
        tilt_x = math.radians(-16.0 + 28.0 * frac)
        roll_z = math.radians(22.0 - 34.0 * frac)

        open_loc = (
            -0.30 + 0.26 * frac,
            0.85 - 0.92 * frac,
            -0.18 + 0.36 * frac,
        )
        petal_specs.append({
            "name": f"WingL_{i:02d}",
            "delay": 0.06 + 0.32 * (1.0 - frac),
            "length": length,
            "width": width,
            "inplane_curve": inplane_curve,
            "depth_arch": depth_arch,
            "cup": cup,
            "twist": twist,
            "tip_taper": 0.64,
            "open_rot": (tilt_x, fan_y, roll_z),
            "open_loc": open_loc,
            "phase_offset": i * 0.36,
        })

    # 2. Right Sweeping Counter-Crescent Wing (9 feathered blades arching up-right!)
    for i in range(9):
        frac = i / 8.0
        length = 2.45 + 1.25 * math.sin(frac * math.pi * 0.84 + 0.20) + 0.16 * math.cos(i * 2.1)
        width = 0.62 + 0.26 * math.sin(frac * math.pi)
        inplane_curve = -(0.92 + 0.52 * math.sin(frac * math.pi))
        depth_arch = 0.34 - 0.56 * frac
        cup = -0.22 - 0.08 * math.sin(frac * math.pi)
        twist = 0.38 - 0.50 * frac

        fan_y = math.radians(108.0 - 72.0 * frac)
        tilt_x = math.radians(-12.0 + 24.0 * frac)
        roll_z = math.radians(-24.0 + 30.0 * frac)

        open_loc = (
            0.24 + 0.20 * frac,
            0.68 - 0.80 * frac,
            -0.26 + 0.28 * frac,
        )
        petal_specs.append({
            "name": f"WingR_{i:02d}",
            "delay": 0.10 + 0.30 * frac,
            "length": length,
            "width": width,
            "inplane_curve": inplane_curve,
            "depth_arch": depth_arch,
            "cup": cup,
            "twist": twist,
            "tip_taper": 0.64,
            "open_rot": (tilt_x, fan_y, roll_z),
            "open_loc": open_loc,
            "phase_offset": 2.1 + i * 0.44,
        })

    # 3. Foreground Scalloped Spiral Heart Cascade (10 lush rounded-tip overlapping petals)
    for i in range(10):
        frac = i / 9.0
        length = 1.02 + 1.22 * frac
        width = 0.50 + 0.34 * frac
        inplane_curve = -0.28 - 0.24 * frac
        depth_arch = -0.18 - 0.14 * frac
        cup = -0.16 - 0.06 * frac
        twist = 0.24 - 0.36 * frac

        fan_y = math.radians(14.0 + 130.0 * frac)
        tilt_x = math.radians(14.0 - 20.0 * frac)
        roll_z = math.radians(-12.0 + 24.0 * frac)

        open_loc = (
            -0.08 + 0.14 * frac,
            -0.36 - 0.34 * frac,
            0.06 - 0.14 * frac,
        )
        petal_specs.append({
            "name": f"Heart_{i:02d}",
            "delay": 0.02 + 0.22 * frac,
            "length": length,
            "width": width,
            "inplane_curve": inplane_curve,
            "depth_arch": depth_arch,
            "cup": cup,
            "twist": twist,
            "tip_taper": 0.74,
            "open_rot": (tilt_x, fan_y, roll_z),
            "open_loc": open_loc,
            "phase_offset": 4.4 + i * 0.48,
        })

    petal_entries = []
    for spec in petal_specs:
        mesh = create_curved_wing_petal_mesh(
            spec["name"],
            spec["length"],
            spec["width"],
            spec["inplane_curve"],
            spec["depth_arch"],
            spec["cup"],
            spec["twist"],
            tip_taper=spec["tip_taper"],
        )
        obj = bpy.data.objects.new(spec["name"], mesh)
        scene.collection.objects.link(obj)
        obj.parent = bloom_root
        obj.data.materials.append(petal_mat)

        solid = obj.modifiers.new("GlassThickness", "SOLIDIFY")
        solid.thickness = 0.008
        solid.offset = 0.0
        solid.use_rim = True
        petal_entries.append((obj, spec))

    # Moody Cinematic Studio Lighting — dramatic dark-teal hollows + razor-crisp gliding white specular bands!
    def add_area_light(name: str, energy: float, color: tuple, size_x: float, size_y: float, spread_deg: float, loc: tuple, target: tuple):
        ldata = bpy.data.lights.new(name, type="AREA")
        ldata.energy = energy
        ldata.color = color
        ldata.shape = "RECTANGLE"
        ldata.size = size_x
        ldata.size_y = size_y
        ldata.spread = math.radians(spread_deg)
        lobj = bpy.data.objects.new(name, ldata)
        scene.collection.objects.link(lobj)
        lobj.location = loc
        direction = Vector(target) - Vector(loc)
        lobj.rotation_euler = direction.to_track_quat("-Z", "Y").to_euler()
        return lobj

    # 1. Sculpted oceanic teal-cyan key softbox (left-above)
    key_light = add_area_light(
        "KeySoftbox",
        energy=145.0,
        color=(0.68, 0.96, 1.0),
        size_x=3.0,
        size_y=1.1,
        spread_deg=48.0,
        loc=(-4.6, -5.2, 4.0),
        target=(-0.4, 0.0, 0.4),
    )

    # 2. Focused grazing pearlescent specular strip — glides across the curved fan painting pure-white light bands!
    sweep_light = add_area_light(
        "SpecularSweepStrip",
        energy=440.0,
        color=(1.0, 1.0, 1.0),
        size_x=4.8,
        size_y=0.35,
        spread_deg=32.0,
        loc=(1.6, -4.0, 5.2),
        target=(-0.3, 0.0, 0.9),
    )

    # 3. Cool deep-aqua backlight rim — carves translucent glowing silhouettes out of pure black
    rim_light = add_area_light(
        "AquaBackRim",
        energy=220.0,
        color=(0.18, 0.85, 0.98),
        size_x=5.6,
        size_y=2.2,
        spread_deg=58.0,
        loc=(0.0, 4.8, 1.6),
        target=(0.0, 0.0, 0.2),
    )

    # 4. Crisp right-wing grazing highlight strip (balanced with left wing jewel teal depth)
    right_catch = add_area_light(
        "RightWingCatch",
        energy=125.0,
        color=(0.76, 0.96, 1.0),
        size_x=2.6,
        size_y=0.40,
        spread_deg=34.0,
        loc=(5.4, -3.6, 2.2),
        target=(1.8, 0.0, 0.4),
    )

    return {
        "scene": scene,
        "camera": cam_obj,
        "bloom_root": bloom_root,
        "droplet": droplet,
        "petals": petal_entries,
        "key_light": key_light,
        "sweep_light": sweep_light,
        "rim_light": rim_light,
        "right_catch": right_catch,
    }


def aim_light(lobj: bpy.types.Object, loc: tuple, target: tuple) -> None:
    lobj.location = loc
    direction = Vector(target) - Vector(loc)
    lobj.rotation_euler = direction.to_track_quat("-Z", "Y").to_euler()


def apply_bloom_pose(rig: dict, phase_open: float, loop_angle: float) -> None:
    """Shared deterministic pose evaluator:
    Transition(phase_open=1.0, loop_angle=0.0) == Loop(phase_open=1.0, loop_angle=0.0) == Loop(2*pi)."""
    sa = math.sin(loop_angle)
    ca = math.cos(loop_angle)
    breathe_pulse = 0.5 * (1.0 - ca)

    bloom_root = rig["bloom_root"]
    bloom_root.location = (
        -0.15 + 0.05 * sa,
        0.0 + 0.08 * breathe_pulse,
        -0.78 + 0.05 * breathe_pulse,
    )
    bloom_root.rotation_euler = (
        math.radians(1.6 * breathe_pulse),
        math.radians(-2.8 * sa),
        math.radians(1.8 * sa),
    )

    # Central glowing pearl bud on Frame 0; nests gracefully into petal heart as bloom opens
    droplet = rig["droplet"]
    bud_vis = 1.0 - ease_in_out_cubic(min(1.0, phase_open * 1.45))
    d_scale = 0.14 + 0.96 * bud_vis + 0.05 * breathe_pulse * (1.0 - bud_vis)
    droplet.scale = (1.22 * d_scale, 0.85 * d_scale, 0.84 * d_scale)
    droplet.location = (0.05 * bud_vis, -0.48 * bud_vis - 0.10, 0.68 * bud_vis - 0.05)
    droplet.rotation_euler = (
        math.radians(14.0),
        math.radians(-28.0 + 18.0 * (1.0 - bud_vis) + 8.0 * sa),
        math.radians(12.0),
    )

    for obj, spec in rig["petals"]:
        delay = spec["delay"]
        if phase_open >= 0.9999:
            p = 1.0
        else:
            local_t = max(0.0, (phase_open - delay) / max(1e-4, 1.0 - delay))
            p = ease_out_quart(local_t)

        ox, oy, oz = spec["open_rot"]
        lx, ly, lz = spec["open_loc"]

        closed_rx = math.radians(-42.0)
        closed_ry = oy * 0.16 + math.radians(-24.0)
        closed_rz = oz * 0.25

        ph = spec["phase_offset"]
        sway = (math.sin(loop_angle + ph) - math.sin(ph)) * 0.5
        flutter = (math.cos(loop_angle + ph * 0.7) - math.cos(ph * 0.7)) * 0.5

        rx = closed_rx + (ox - closed_rx) * p + math.radians(2.8 * flutter) * p
        ry = closed_ry + (oy - closed_ry) * p + math.radians(4.2 * sway) * p
        rz = closed_rz + (oz - closed_rz) * p + math.radians(2.4 * flutter) * p

        obj.rotation_euler = (rx, ry, rz)
        obj.location = (
            (0.05 * (1.0 - p)) + lx * p,
            (-0.38 * (1.0 - p)) + ly * p,
            (0.62 * (1.0 - p)) + lz * p,
        )
        sc = 0.032 + 0.968 * (p ** 0.75)
        obj.scale = (sc, sc, sc)

    # Dramatic sweeping pearlescent highlight band traveling across the curved teal fan!
    sweep_ang = math.radians(14.0) + math.radians(66.0) * sa
    sweep_z = 5.2 - 1.8 * breathe_pulse
    sx = 5.6 * math.sin(sweep_ang)
    sy = -4.2 * math.cos(sweep_ang * 0.55)
    aim_light(rig["sweep_light"], (sx, sy, sweep_z), (-0.25 + 0.85 * sa, 0.0, 0.85 - 0.35 * breathe_pulse))
    rig["sweep_light"].data.energy = 440.0 + 160.0 * breathe_pulse

    aim_light(
        rig["key_light"],
        (-4.6 + 1.15 * sa, -5.2, 4.0 - 0.65 * breathe_pulse),
        (-0.3, 0.0, 0.4),
    )
    aim_light(
        rig["right_catch"],
        (5.4 - 0.95 * sa, -3.6 - 0.6 * breathe_pulse, 2.2 + 1.1 * sa),
        (1.7, 0.0, 0.35),
    )

    cam = rig["camera"]
    cam_y = -9.60 + 0.24 * breathe_pulse - 0.85 * (1.0 - ease_out_quart(phase_open))
    cam.location = (0.06 * sa, cam_y, 0.15 + 0.04 * breathe_pulse)


def encode_vp9_from_frames(frame_dir: Path, out_webm: Path, ext: str = "tga") -> None:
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
        "18",
        "-b:v",
        "0",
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
    print(f"[OK] Encoded {out_webm.name} ({W}x{H} @ {FPS}fps VP9 CRF18): {size_mb:.2f} MiB")


def render_contact_sheet(rig: dict, contact_dir: Path) -> None:
    scene = rig["scene"]
    contact_dir.mkdir(parents=True, exist_ok=True)
    keyframes = [
        ("trans_000_bud", 0.0, 0.0),
        ("trans_035_unfold", 35.0 / (TRANSITION_FRAMES - 1), 0.0),
        ("trans_090_mid", 90.0 / (TRANSITION_FRAMES - 1), 0.0),
        ("trans_179_open", 1.0, 0.0),
        ("loop_120_sweep", 1.0, 2.0 * math.pi * (120.0 / LOOP_FRAMES)),
        ("loop_300_sweep", 1.0, 2.0 * math.pi * (300.0 / LOOP_FRAMES)),
    ]
    t0 = time.time()
    rendered_paths = []
    for label, p_open, l_ang in keyframes:
        apply_bloom_pose(rig, p_open, l_ang)
        out_png = contact_dir / f"kinetic_bloom_{label}.png"
        scene.render.filepath = str(out_png)
        t_f = time.time()
        bpy.ops.render.render(write_still=True)
        print(f"[FRAME] {label}: {time.time() - t_f:.2f}s -> {out_png}", flush=True)
        rendered_paths.append((label, out_png))
    total_s = time.time() - t0
    print(f"[DONE] Contact sheet 6 frames rendered in {total_s:.2f}s ({total_s/6.0:.2f}s/frame)")

    sheet_path = contact_dir / "kinetic_bloom_contact_sheet.png"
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
    print(f"[OK] Contact sheet stitched: {sheet_path}")


def render_sequence(rig: dict, mode_name: str, frame_count: int, out_webm: Path, save_canonical_still: Path | None = None) -> None:
    scene = rig["scene"]
    # Use zero-CPU-overhead uncompressed TARGA_RAW for fast multi-hundred-frame OptiX sequences
    scene.render.image_settings.file_format = "TARGA_RAW"
    t0 = time.time()
    with tempfile.TemporaryDirectory(prefix=f"kb-{mode_name}-") as td:
        fdir = Path(td)
        for f in range(frame_count):
            if mode_name == "transition":
                p_open = f / float(frame_count - 1)
                l_ang = 0.0
            else:
                p_open = 1.0
                l_ang = (2.0 * math.pi * f) / float(frame_count)
            apply_bloom_pose(rig, p_open, l_ang)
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

        encode_vp9_from_frames(fdir, out_webm, ext="tga")
    scene.render.image_settings.file_format = "PNG"


def write_posters_and_manifest(out_dir: Path, canonical_png: Path) -> None:
    poster_jpg = out_dir / "kinetic_bloom.poster.jpg"
    thumb_jpg = out_dir / "kinetic_bloom.thumb.jpg"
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
        "id": "kinetic_bloom",
        "kind": "video",
        "title_tr": "Kinetik Yaprak",
        "title_en": "Kinetic Bloom",
        "entry": "kinetic_bloom.webm",
        "transition_video": "kinetic_bloom_transition.webm",
        "poster": "kinetic_bloom.poster.jpg",
        "thumb": "kinetic_bloom.thumb.jpg",
        "supports_transition": True,
        "theme_adaptive": False,
        "fps_hw": FPS,
        "fps_sw": 12,
        "speed": 1.0,
        "accent_reactive": False,
        "sort_order": 10,
    }
    (out_dir / "kinetic_bloom.meta.json").write_text(
        json.dumps(meta, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )
    print("[OK] Wrote kinetic_bloom.poster.jpg, kinetic_bloom.thumb.jpg, kinetic_bloom.meta.json")


def main() -> int:
    args = parse_args()
    rig = build_scene()
    backend = configure_cycles_optix(rig["scene"], args.samples)
    print(f"[INFO] Cycles backend={backend}, samples={args.samples}, res={W}x{H}@{FPS}fps")

    if args.mode == "contact-sheet":
        cdir = args.contact_dir or (Path(tempfile.gettempdir()) / "kinetic_bloom_contact")
        render_contact_sheet(rig, cdir)
        return 0

    args.out_dir.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="kb-canonical-") as ctd:
        canonical_png = Path(ctd) / "canonical.png"
        if args.mode in ("transition", "all"):
            render_sequence(
                rig,
                "transition",
                TRANSITION_FRAMES,
                args.out_dir / "kinetic_bloom_transition.webm",
            )
        if args.mode in ("loop", "all"):
            render_sequence(
                rig,
                "loop",
                LOOP_FRAMES,
                args.out_dir / "kinetic_bloom.webm",
                save_canonical_still=canonical_png,
            )
            if canonical_png.is_file():
                write_posters_and_manifest(args.out_dir, canonical_png)
    return 0


if __name__ == "__main__":
    sys.exit(main())

#!/usr/bin/env python3
"""Generate crisp Full HD (1920x1080 @ 24fps VP9) animated SolarWallpaper clips.

Uses an embedded C99 + OpenMP volumetric per-pixel shader renderer compiled on
demand via gcc and piped directly into ffmpeg (VP9 CRF 18) for banding-free,
photorealistic, 100% seamlessly looping 1080p desktop wallpapers.
"""

from __future__ import annotations

import os
import subprocess
import sys
import tempfile
from pathlib import Path

OUT_DIR = Path("blazeos_custom_apps/usr/share/backgrounds/blazeos/solarwallpapers")
W, H = 1920, 1080
FPS = 24
FRAMES = 336  # 14.0 seconds calm, serene seamless periodic loop

SHADER_C_SRC = r'''
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <omp.h>

#ifndef M_PI
#define M_PI 3.14159265358979323846
#endif

typedef struct { float x, y; } vec2;
typedef struct { float x, y, z; } vec3;

static inline float clampf(float v, float lo, float hi) {
    return v < lo ? lo : (v > hi ? hi : v);
}
static inline float lerpf(float a, float b, float t) {
    return a + (b - a) * t;
}
static inline float smoothstep(float e0, float e1, float x) {
    float t = clampf((x - e0) / (e1 - e0), 0.0f, 1.0f);
    return t * t * (3.0f - 2.0f * t);
}
static inline vec3 v3(float x, float y, float z) { vec3 r = {x, y, z}; return r; }
static inline vec3 v3_add(vec3 a, vec3 b) { return v3(a.x + b.x, a.y + b.y, a.z + b.z); }
static inline vec3 v3_mul(vec3 a, float s) { return v3(a.x * s, a.y * s, a.z * s); }
static inline vec3 v3_mix(vec3 a, vec3 b, float t) {
    return v3(lerpf(a.x, b.x, t), lerpf(a.y, b.y, t), lerpf(a.z, b.z, t));
}

static inline float hash21(float x, float y) {
    float h = sinf(x * 127.1f + y * 311.7f) * 43758.5453123f;
    return h - floorf(h);
}

static inline float hash11(float x) {
    float h = sinf(x * 127.1f) * 43758.5453123f;
    return h - floorf(h);
}

static inline float vnoise2(float x, float y) {
    float ix = floorf(x);
    float iy = floorf(y);
    float fx = x - ix;
    float fy = y - iy;
    float ux = fx * fx * (3.0f - 2.0f * fx);
    float uy = fy * fy * (3.0f - 2.0f * fy);
    float a = hash21(ix, iy);
    float b = hash21(ix + 1.0f, iy);
    float c = hash21(ix, iy + 1.0f);
    float d = hash21(ix + 1.0f, iy + 1.0f);
    return lerpf(lerpf(a, b, ux), lerpf(c, d, ux), uy);
}

static inline float fbm2(float x, float y, int octaves) {
    float sum = 0.0f;
    float amp = 0.5f;
    for (int i = 0; i < octaves; i++) {
        sum += amp * vnoise2(x, y);
        float nx = 1.6f * x + 1.2f * y;
        float ny = -1.2f * x + 1.6f * y;
        x = nx;
        y = ny;
        amp *= 0.5f;
    }
    return sum;
}

static inline float ridged_fbm1(float x, int octaves) {
    float sum = 0.0f;
    float amp = 0.52f;
    float freq = 1.0f;
    for (int i = 0; i < octaves; i++) {
        float ix = floorf(x * freq);
        float fx = x * freq - ix;
        float u = fx * fx * (3.0f - 2.0f * fx);
        float n = lerpf(hash11(ix), hash11(ix + 1.0f), u);
        float r = 1.0f - fabsf(n * 2.0f - 1.0f);
        r = powf(clampf(r, 0.0f, 1.0f), 1.35f);
        sum += r * amp;
        freq *= 2.04f;
        amp *= 0.48f;
    }
    return sum;
}

static inline float tri(float x) {
    return fabsf((x - floorf(x)) - 0.5f);
}

static inline float tri_noise_2d(float px, float py, float cx, float cy) {
    float z = 1.8f;
    float z2 = 2.5f;
    float rz = 0.0f;
    float mx = px * 0.95f + py * 0.29f;
    float my = -px * 0.29f + py * 0.95f;
    float bpx = mx;
    float bpy = my;
    for (int i = 0; i < 4; i++) {
        float tx = tri(bpx * 1.85f);
        float ty = tri(bpy * 1.85f);
        float dx = tx + ty * 0.45f;
        float dy = ty + tx * 0.45f;
        mx += dx * 0.45f + cx * 0.18f;
        my += dy * 0.45f + cy * 0.18f;
        bpx *= 1.30f;
        bpy *= 1.30f;
        z2 *= 0.62f;
        mx *= 1.21f;
        my *= 1.21f;
        float t = tri(mx + tri(my * 0.85f));
        rz += t / z;
        bpx += 0.14f;
        bpy += 0.11f;
        z *= 1.45f;
        float rx = mx * 0.80f - my * 0.60f;
        float ry = mx * 0.60f + my * 0.80f;
        mx = rx;
        my = ry;
    }
    return clampf(1.0f / (rz * 24.0f + 0.001f), 0.0f, 1.4f);
}

static inline vec3 aces_tonemap(vec3 x) {
    const float a = 2.51f;
    const float b = 0.03f;
    const float c = 2.43f;
    const float d = 0.59f;
    const float e = 0.14f;
    return v3(
        clampf((x.x * (a * x.x + b)) / (x.x * (c * x.x + d) + e), 0.0f, 1.0f),
        clampf((x.y * (a * x.y + b)) / (x.y * (c * x.y + d) + e), 0.0f, 1.0f),
        clampf((x.z * (a * x.z + b)) / (x.z * (c * x.z + d) + e), 0.0f, 1.0f)
    );
}

static inline vec3 star_layer(float x, float y, float scale, float density, float phase, float seed) {
    float gx = x * scale + seed * 13.7f;
    float gy = y * scale + seed * 29.3f;
    float ix = floorf(gx);
    float iy = floorf(gy);
    float fx = gx - ix - 0.5f;
    float fy = gy - iy - 0.5f;

    float h1 = hash21(ix + seed * 3.1f, iy - seed * 7.3f);
    if (h1 < density) return v3(0.0f, 0.0f, 0.0f);

    float h2 = hash21(ix * 1.7f + 11.3f, iy * 2.3f - 5.1f);
    float h3 = hash21(ix * 3.1f - 2.7f, iy * 1.3f + 17.9f);
    float ox = (h2 - 0.5f) * 0.44f;
    float oy = (h3 - 0.5f) * 0.44f;
    float dx = fx - ox;
    float dy = fy - oy;
    float d2 = dx * dx + dy * dy;

    float mag = (h1 - density) / (1.0f - density);
    mag = mag * mag;
    float tw = 0.72f + 0.28f * sinf(phase * 2.0f * (float)M_PI + h2 * 40.0f);

    float core = expf(-d2 * (175.0f - 70.0f * mag));
    float halo = expf(-d2 * 42.0f) * 0.14f * mag;
    float spike = 0.0f;
    if (mag > 0.68f) {
        float sx = expf(-fabsf(dy) * 78.0f) * expf(-fabsf(dx) * 16.0f);
        float sy = expf(-fabsf(dx) * 78.0f) * expf(-fabsf(dy) * 16.0f);
        spike = (sx + sy) * 0.30f * (mag - 0.68f) / 0.32f;
    }

    float intensity = (core + halo + spike) * (0.24f + 1.05f * mag) * tw;
    /* Physically-inspired blackbody star tints */
    vec3 tint;
    if (h3 < 0.32f) {
        tint = v3(0.76f, 0.88f, 1.08f); /* O/B blue-white */
    } else if (h3 < 0.74f) {
        tint = v3(0.98f, 0.99f, 1.02f); /* A/F crisp white */
    } else {
        tint = v3(1.08f, 0.90f, 0.72f); /* G/K warm amber-gold */
    }
    return v3_mul(tint, intensity);
}

/* ======================== SHADER 1: SOLAR ECLIPSE ======================== */
static inline vec3 eval_solar_eclipse(float u, float v, float phase) {
    float ang_t = phase * 2.0f * (float)M_PI;
    float ct = cosf(ang_t);
    float st = sinf(ang_t);

    /* Subtle breathing orbital camera drift */
    float zoom = 1.0f - 0.012f * ct;
    float x = u * zoom + 0.008f * st;
    float y = v * zoom + 0.005f * ct;

    /* Planetary geometry: grand curved horizon along lower third */
    const float pcx = 0.0f;
    const float pcy = -3.48f;
    const float pr = 3.06f;

    float pdx = x - pcx;
    float pdy = y - pcy;
    float pdist = sqrtf(pdx * pdx + pdy * pdy);
    float limb_h = pdist - pr;

    /* Sun nestled right behind the crest of the planetary limb */
    float sun_x = 0.065f * st;
    float sun_y = -0.410f + 0.012f * ct;
    float sdx = x - sun_x;
    float sdy = y - sun_y;
    float sdist = sqrtf(sdx * sdx + sdy * sdy);
    float sang = atan2f(sdy, sdx);

    /* Deep space cosmic nebula backdrop */
    float neb1 = fbm2(x * 1.15f + 0.14f * ct, y * 1.15f - 0.10f * st, 5);
    float neb2 = fbm2(x * 2.35f - 0.16f * st + 4.1f, y * 2.35f + 0.12f * ct - 2.3f, 4);
    float band = expf(-powf((y - 0.25f - 0.22f * x), 2.0f) * 3.8f);
    vec3 bg = v3(0.005f, 0.009f, 0.022f);
    bg = v3_add(bg, v3_mul(v3(0.022f, 0.045f, 0.095f), neb1 * band * 0.85f));
    bg = v3_add(bg, v3_mul(v3(0.048f, 0.024f, 0.065f), neb2 * neb1 * band * 0.65f));

    /* Multi-octave crisp starfield */
    vec3 stars = v3(0.0f, 0.0f, 0.0f);
    if (limb_h > -0.004f) {
        float star_vis = smoothstep(-0.003f, 0.030f, limb_h) * smoothstep(0.08f, 0.58f, sdist);
        stars = v3_add(stars, star_layer(x, y, 22.0f, 0.90f, phase, 1.0f));
        stars = v3_add(stars, star_layer(x, y, 48.0f, 0.92f, phase, 2.0f));
        stars = v3_add(stars, star_layer(x, y, 96.0f, 0.93f, phase, 3.0f));
        stars = v3_mul(stars, star_vis);
    }

    vec3 col = v3_add(bg, stars);

    /* Volumetric solar corona & plasma streamers (above the planet limb) */
    float above_mask = smoothstep(-0.006f, 0.007f, limb_h);

    /* Smooth periodic polar streamer fBm (vivid slow cosmic drift, zero wrap seam!) */
    float ca = cosf(sang);
    float sa = sinf(sang);
    float rays1 = fbm2(ca * 3.4f + 0.58f * ct, sa * 3.4f + 0.58f * st + sdist * 1.35f, 5);
    float rays2 = fbm2(ca * 8.0f - 0.72f * st, sa * 8.0f + 0.72f * ct + sdist * 2.15f, 4);
    float streamer = powf(clampf(rays1 * 0.65f + rays2 * 0.45f, 0.0f, 1.0f), 1.55f);
    float upper_fan = smoothstep(-0.25f, 0.45f, sa);

    /* Intense white-gold solar cusp + golden Mie glow + outer amber corona */
    float core_glow = 0.0028f / (sdist * sdist + 0.00055f);
    float inner_corona = expf(-sdist * 5.2f) * (0.72f + 0.55f * streamer);
    float outer_corona = expf(-sdist * 2.15f) * (0.30f + 0.70f * streamer * upper_fan);
    float pulse = 0.93f + 0.09f * sinf(ang_t + 0.6f);

    vec3 corona_col = v3(0.0f, 0.0f, 0.0f);
    corona_col = v3_add(corona_col, v3_mul(v3(1.45f, 1.28f, 0.95f), core_glow * 0.55f * pulse));
    corona_col = v3_add(corona_col, v3_mul(v3(1.18f, 0.58f, 0.16f), inner_corona * 0.85f * pulse));
    corona_col = v3_add(corona_col, v3_mul(v3(0.85f, 0.34f, 0.09f), outer_corona * 0.46f * pulse));

    /* Delicate horizontal anamorphic optical flare along the solar crest */
    float flare_y = expf(-fabsf(sdy) * 46.0f);
    float flare_x = expf(-fabsf(sdx) * 2.15f);
    corona_col = v3_add(corona_col, v3_mul(v3(1.15f, 0.72f, 0.38f), flare_y * flare_x * 0.42f * pulse));

    /* Curved planetary Rayleigh + Mie atmospheric halo */
    float atmo_h = fmaxf(limb_h, 0.0f);
    float sun_prox = expf(-sdx * sdx * 1.45f);
    float rayleigh_thin = expf(-atmo_h * 52.0f);
    float rayleigh_mid = expf(-atmo_h * 15.5f);
    float rayleigh_far = expf(-atmo_h * 5.8f);
    float arc_fade = expf(-pdx * pdx * 0.48f);

    vec3 atmo_blue = v3(0.14f, 0.48f, 1.08f);
    vec3 atmo_cyan = v3(0.45f, 0.78f, 1.15f);
    vec3 atmo_gold = v3(1.22f, 0.66f, 0.24f);
    vec3 rim_tint = v3_mix(atmo_blue, atmo_gold, clampf(sun_prox * 0.82f, 0.0f, 1.0f));
    vec3 thin_tint = v3_mix(atmo_cyan, v3(1.35f, 0.98f, 0.58f), clampf(sun_prox * 0.90f, 0.0f, 1.0f));

    vec3 atmo_col = v3_add(
        v3_mul(thin_tint, rayleigh_thin * (0.62f + 1.15f * sun_prox) * arc_fade),
        v3_add(
            v3_mul(rim_tint, rayleigh_mid * (0.42f + 0.52f * sun_prox) * arc_fade),
            v3_mul(v3(0.08f, 0.24f, 0.58f), rayleigh_far * 0.26f * arc_fade)
        )
    );

    col = v3_add(col, v3_mul(v3_add(corona_col, atmo_col), above_mask));

    /* Dark orbital night-side planet body */
    if (limb_h < 0.008f) {
        float inside = smoothstep(0.005f, -0.005f, limb_h);
        float depth_in = clampf(-limb_h, 0.0f, 1.0f);

        /* Subtle spherical cloud wisps softly rim-lit along the sunlit limb */
        float sph_x = pdx * 2.2f + 0.09f * st;
        float sph_y = (pdy - pr) * 4.8f - 0.04f * ct;
        float clouds = fbm2(sph_x * 2.1f, sph_y * 2.1f, 5);
        float cloud_detail = fbm2(sph_x * 5.2f + 3.0f, sph_y * 5.2f - 1.5f, 3);
        float rim_scatter = expf(-depth_in * 42.0f);
        float deep_scatter = expf(-depth_in * 10.5f);

        vec3 planet = v3(0.003f, 0.006f, 0.014f);
        vec3 lit_cloud_col = v3_mix(v3(0.07f, 0.19f, 0.42f), v3(0.65f, 0.34f, 0.12f), sun_prox * 0.85f);
        planet = v3_add(planet, v3_mul(lit_cloud_col, deep_scatter * (0.20f + 0.65f * clouds * cloud_detail) * arc_fade));
        planet = v3_add(planet, v3_mul(thin_tint, rim_scatter * (0.38f + 0.88f * sun_prox) * arc_fade));

        /* Subtle warm scattered night-side orbital city light glints far below limb */
        if (depth_in > 0.045f) {
            float cl = fbm2(pdx * 7.5f + 1.3f, pdy * 9.5f - 2.1f, 4);
            float micro = vnoise2(pdx * 52.0f, pdy * 52.0f);
            float city = smoothstep(0.66f, 0.82f, cl) * smoothstep(0.62f, 0.90f, micro);
            float city_fade = smoothstep(0.045f, 0.14f, depth_in) * expf(-pdx * pdx * 0.9f);
            planet = v3_add(planet, v3_mul(v3(0.75f, 0.48f, 0.22f), city * city_fade * 0.28f));
        }

        /* Subtle light wrap / bleed from blazing solar cusp over planet edge */
        vec3 wrap = v3_mul(v3(1.15f, 0.72f, 0.34f), expf(-sdist * 14.0f) * expf(-depth_in * 30.0f) * 0.55f);
        planet = v3_add(planet, wrap);

        col = v3_mix(col, planet, inside);
    }

    return col;
}

/* ======================== SHADER 2: ALPINE AURORA ======================== */
static inline vec3 eval_aurora_sky(float x, float y, float phase, float ct, float st, int is_refl, float jhash) {
    /* Deep crisp Arctic midnight sky gradient */
    float hy = clampf((y + 0.34f) / 1.34f, 0.0f, 1.0f);
    vec3 sky = v3_mix(v3(0.008f, 0.022f, 0.048f), v3(0.002f, 0.005f, 0.015f), powf(hy, 0.58f));

    /* Crisp starry night sky */
    if (!is_refl) {
        vec3 st_col = v3_add(
            star_layer(x, y, 26.0f, 0.915f, phase, 5.0f),
            star_layer(x, y, 56.0f, 0.935f, phase, 6.0f)
        );
        st_col = v3_add(st_col, star_layer(x, y, 108.0f, 0.950f, phase, 7.0f));
        sky = v3_add(sky, v3_mul(st_col, smoothstep(-0.24f, 0.14f, y)));
    }

    /* 3D Volumetric Raymarched Aurora Curtains with per-pixel stochastic jitter (zero banding!) */
    float ry = y + 0.24f;
    if (ry > 0.02f) {
        int steps = is_refl ? 18 : 36;
        vec3 acc = v3(0.0f, 0.0f, 0.0f);
        float avg_dens = 0.0f;
        float inv_len = 1.0f / sqrtf(x * x + ry * ry + 1.8225f);
        float rdx = x * inv_len;
        float rdy = ry * inv_len;
        float rdz = 1.35f * inv_len;

        float mx_t = 0.28f * ct;
        float my_t = 0.28f * st;

        for (int i = 0; i < steps; i++) {
            float fi = ((float)i + jhash) / (float)steps;
            float alt = 1.55f + fi * 2.65f;
            float pt = alt / (rdy + 0.17f);
            float px = rdx * pt * 0.54f;
            float pz = rdz * pt * 0.54f;

            /* Slow serene magnetic-field aurora ribbons drifting lazily across the night sky */
            float wave1 = 0.58f * sinf(px * 0.85f + mx_t * 0.95f) + 0.24f * cosf(px * 1.75f - my_t * 0.85f);
            float wave2 = -0.48f * cosf(px * 0.68f - my_t * 0.90f) + 0.20f * sinf(px * 1.45f + mx_t * 0.75f);
            float r1 = expf(-powf(pz - (2.35f + wave1), 2.0f) * 2.15f);
            float r2 = expf(-powf(pz - (3.60f + wave2), 2.0f) * 1.65f);
            float ribbon = clampf(r1 + 0.72f * r2, 0.0f, 1.30f);

            /* Fine silky vertical curtain folds */
            float fold = tri_noise_2d(px * 1.25f + wave1 * 0.42f + mx_t * 0.18f, pz * 0.85f + my_t * 0.18f, ct * 0.55f, st * 0.55f);
            fold = powf(clampf(fold * 1.15f, 0.0f, 1.35f), 1.45f);

            /* Crisp glowing lower curtain edge tapering softly into upper violet veil */
            float vert_fade = smoothstep(0.0f, 0.14f, fi) * powf(1.0f - fi, 1.25f);
            float sample = fold * ribbon * vert_fade;

            /* Authentic O-557.7nm emerald -> arctic cyan -> upper N2/O violet spectrum */
            vec3 c_low  = v3(0.06f, 1.38f, 0.48f);
            vec3 c_mid  = v3(0.04f, 0.82f, 1.05f);
            vec3 c_high = v3(0.62f, 0.14f, 1.08f);
            vec3 tint = fi < 0.42f
                ? v3_mix(c_low, c_mid, fi / 0.42f)
                : v3_mix(c_mid, c_high, (fi - 0.42f) / 0.58f);

            float step_w = (2.35f / (float)steps) * smoothstep(0.02f, 0.20f, rdy);
            acc = v3_add(acc, v3_mul(tint, sample * step_w));
            avg_dens += sample * step_w;
        }
        float dim = expf(-avg_dens * 0.55f);
        sky = v3_add(v3_mul(sky, 0.62f + 0.38f * dim), v3_mul(acc, 1.48f));
    }

    return sky;
}

static inline float mtn_far_h(float x) {
    float center_valley = 0.08f * expf(-x * x * 1.25f);
    float peaks = ridged_fbm1(x * 1.15f + 4.2f, 5) * 0.44f;
    float side_lift = 0.10f * smoothstep(0.35f, 1.55f, fabsf(x));
    return -0.34f + 0.04f + peaks + side_lift - center_valley;
}

static inline float mtn_mid_h(float x) {
    float valley = 0.12f * expf(-x * x * 1.85f);
    float peaks = ridged_fbm1(x * 1.65f - 8.7f, 5) * 0.31f;
    float side_lift = 0.12f * smoothstep(0.55f, 1.65f, fabsf(x));
    return -0.34f + 0.00f + peaks + side_lift - valley;
}

static inline float mtn_near_h(float x) {
    float valley = 0.22f * expf(-x * x * 1.65f);
    float peaks = ridged_fbm1(x * 2.25f + 16.4f, 4) * 0.21f;
    float flanks = 0.17f * smoothstep(0.68f, 1.62f, fabsf(x));
    return -0.34f - 0.06f + peaks + flanks - valley;
}

static inline vec3 eval_alpine_scene_above(float x, float y, float phase, float ct, float st, int is_refl, float jhash) {
    vec3 col = eval_aurora_sky(x, y, phase, ct, st, is_refl, jhash);

    const float shore = -0.34f;
    float hf = mtn_far_h(x);
    float hm = mtn_mid_h(x);
    float hn = mtn_near_h(x);

    vec3 aurora_amb = v3(0.05f + 0.02f * ct, 0.32f + 0.06f * st, 0.26f + 0.05f * ct);

    /* Far misty Alpine peaks with smooth aerial perspective & delicate snow-crest highlights */
    if (y < hf) {
        float slope = (mtn_far_h(x + 0.005f) - mtn_far_h(x - 0.005f)) / 0.010f;
        float ridge_dist = hf - y;
        float crest = expf(-ridge_dist * 34.0f);
        float lit_face = smoothstep(-0.75f, 0.85f, -slope);
        float mist = expf(-clampf(y - shore, 0.0f, 1.0f) * 5.8f);
        vec3 base = v3(0.012f, 0.024f, 0.042f);
        vec3 lit  = v3_add(v3(0.026f, 0.052f, 0.078f), v3_mul(aurora_amb, 0.22f));
        vec3 mcol = v3_mix(base, lit, lit_face * 0.58f);
        mcol = v3_add(mcol, v3_mul(v3_add(v3(0.06f, 0.14f, 0.18f), v3_mul(aurora_amb, 0.45f)), crest * (0.28f + 0.52f * lit_face)));
        mcol = v3_mix(mcol, v3(0.018f, 0.048f, 0.072f), mist * 0.52f);
        float edge = smoothstep(0.0f, 0.0032f, ridge_dist);
        col = v3_mix(col, mcol, edge);
    }

    /* Mid dark slate Alpine ridge */
    if (y < hm) {
        float slope = (mtn_mid_h(x + 0.005f) - mtn_mid_h(x - 0.005f)) / 0.010f;
        float ridge_dist = hm - y;
        float crest = expf(-ridge_dist * 42.0f);
        float lit_face = smoothstep(-0.80f, 0.80f, slope);
        float mist = expf(-clampf(y - shore, 0.0f, 1.0f) * 8.2f);
        vec3 base = v3(0.007f, 0.014f, 0.026f);
        vec3 lit  = v3_add(v3(0.016f, 0.034f, 0.052f), v3_mul(aurora_amb, 0.14f));
        vec3 mcol = v3_mix(base, lit, lit_face * 0.50f);
        mcol = v3_add(mcol, v3_mul(v3_add(v3(0.04f, 0.11f, 0.14f), v3_mul(aurora_amb, 0.32f)), crest * 0.45f));
        mcol = v3_mix(mcol, v3(0.012f, 0.032f, 0.048f), mist * 0.35f);
        float edge = smoothstep(0.0f, 0.0028f, ridge_dist);
        col = v3_mix(col, mcol, edge);
    }

    /* Near dark pine-ridge flanks framing the lake */
    if (y < hn) {
        float ridge_dist = hn - y;
        float pine = vnoise2(x * 180.0f, y * 48.0f) * 0.007f;
        float edge = smoothstep(0.0f, 0.0025f, ridge_dist + pine);
        vec3 mcol = v3(0.003f, 0.008f, 0.015f);
        col = v3_mix(col, mcol, edge);
    }

    return col;
}

static inline vec3 eval_alpine_aurora(float u, float v, float phase, float jhash) {
    float ang_t = phase * 2.0f * (float)M_PI;
    float ct = cosf(ang_t);
    float st = sinf(ang_t);

    float zoom = 1.0f - 0.005f * ct;
    float x = u * zoom + 0.003f * st;
    float y = v * zoom;

    const float shore = -0.34f;
    if (y >= shore) {
        vec3 col = eval_alpine_scene_above(x, y, phase, ct, st, 0, jhash);
        float mist = expf(-(y - shore) * 62.0f);
        col = v3_add(col, v3_mul(v3(0.025f, 0.10f, 0.13f), mist * 0.32f));
        return col;
    } else {
        float depth = shore - y;
        float persp = 1.0f / (depth + 0.055f);

        float wx1 = sinf(persp * 2.6f + x * 4.0f + ang_t);
        float wx2 = sinf(persp * 5.2f - x * 6.2f - ang_t) * 0.42f;
        float wn  = vnoise2(x * 16.0f + 0.24f * ct, persp * 2.0f + 0.24f * st) - 0.5f;

        float amp = clampf(depth * 0.058f, 0.0010f, 0.020f);
        float dx = (wx1 * 0.45f + wx2 * 0.28f + wn * 0.85f) * amp;
        float dy = (wx1 * 0.28f - wx2 * 0.22f + wn * 0.58f) * amp * 1.3f;

        float ry = shore + depth + dy;
        vec3 refl = eval_alpine_scene_above(x + dx, ry, phase, ct, st, 1, jhash);

        float fresnel = 0.40f + 0.46f * expf(-depth * 3.0f);
        vec3 water_tint = v3(0.004f, 0.012f, 0.024f);
        vec3 col = v3_mix(water_tint, v3_mul(refl, 0.84f), fresnel);

        float crest = smoothstep(0.64f, 0.98f, (wx1 * 0.55f + wx2 * 0.45f) * 0.5f + 0.5f);
        float center_glow = expf(-x * x * 1.15f) * smoothstep(0.008f, 0.12f, depth);
        col = v3_add(col, v3_mul(v3(0.05f, 0.24f, 0.22f), crest * center_glow * 0.24f));

        float contact = smoothstep(0.0f, 0.007f, depth);
        col = v3_mul(col, 0.58f + 0.42f * contact);
        return col;
    }
}

int main(int argc, char **argv) {
    if (argc < 5) {
        fprintf(stderr, "Usage: %s <eclipse|aurora> <width> <height> <frames>\n", argv[0]);
        return 1;
    }
    int is_aurora = (strcmp(argv[1], "aurora") == 0);
    int w = atoi(argv[2]);
    int h = atoi(argv[3]);
    int frames = atoi(argv[4]);
    float aspect = (float)w / (float)h;

    size_t frame_bytes = (size_t)w * (size_t)h * 3;
    uint8_t *buf = (uint8_t *)malloc(frame_bytes);
    if (!buf) {
        fprintf(stderr, "OOM\n");
        return 2;
    }

    for (int f = 0; f < frames; f++) {
        float phase = (float)f / (float)frames;
        #pragma omp parallel for schedule(static)
        for (int py = 0; py < h; py++) {
            float v = 1.0f - 2.0f * (((float)py + 0.5f) / (float)h);
            uint8_t *row = buf + (size_t)py * (size_t)w * 3;
            for (int px = 0; px < w; px++) {
                float u = (2.0f * (((float)px + 0.5f) / (float)w) - 1.0f) * aspect;
                float jhash = hash21((float)px * 0.73f + (float)py * 0.37f, (float)py * 0.91f - (float)px * 0.19f);
                vec3 hdr = is_aurora
                    ? eval_alpine_aurora(u, v, phase, jhash)
                    : eval_solar_eclipse(u, v, phase);
                vec3 mapped = aces_tonemap(hdr);
                /* sRGB gamma + subtle triangular dither for zero dark-sky banding */
                float dither = (hash21((float)px + (float)f * 1.3f, (float)py) - 0.5f) * (1.0f / 255.0f);
                float r = clampf(powf(mapped.x, 1.0f / 2.2f) + dither, 0.0f, 1.0f);
                float g = clampf(powf(mapped.y, 1.0f / 2.2f) + dither, 0.0f, 1.0f);
                float b = clampf(powf(mapped.z, 1.0f / 2.2f) + dither, 0.0f, 1.0f);
                row[px * 3 + 0] = (uint8_t)(r * 255.0f + 0.5f);
                row[px * 3 + 1] = (uint8_t)(g * 255.0f + 0.5f);
                row[px * 3 + 2] = (uint8_t)(b * 255.0f + 0.5f);
            }
        }
        if (fwrite(buf, 1, frame_bytes, stdout) != frame_bytes) {
            break;
        }
    }

    free(buf);
    return 0;
}
'''


def compile_shader_binary(tmpdir: Path) -> Path:
    src_path = tmpdir / "swp_shader.c"
    bin_path = tmpdir / "swp_shader"
    src_path.write_text(SHADER_C_SRC, encoding="utf-8")
    cmd = [
        "gcc",
        "-O3",
        "-ffast-math",
        "-fopenmp",
        str(src_path),
        "-o",
        str(bin_path),
        "-lm",
    ]
    subprocess.run(cmd, check=True)
    return bin_path


def render_clip(shader_bin: Path, scene: str, stem: str) -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    webm_path = OUT_DIR / f"{stem}.webm"
    thumb_path = OUT_DIR / f"{stem}.thumb.jpg"

    ffmpeg_cmd = [
        "ffmpeg",
        "-y",
        "-f",
        "rawvideo",
        "-pixel_format",
        "rgb24",
        "-video_size",
        f"{W}x{H}",
        "-framerate",
        str(FPS),
        "-i",
        "pipe:0",
        "-c:v",
        "libvpx-vp9",
        "-crf",
        "18",
        "-b:v",
        "0",
        "-g",
        "48",
        "-keyint_min",
        "24",
        "-deadline",
        "good",
        "-cpu-used",
        "3",
        "-row-mt",
        "1",
        "-pix_fmt",
        "yuv420p",
        "-an",
        str(webm_path),
    ]

    shader_proc = subprocess.Popen(
        [str(shader_bin), scene, str(W), str(H), str(FRAMES)],
        stdout=subprocess.PIPE,
    )
    ffmpeg_proc = subprocess.Popen(
        ffmpeg_cmd,
        stdin=shader_proc.stdout,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
    )
    assert shader_proc.stdout is not None
    shader_proc.stdout.close()
    _, ff_err = ffmpeg_proc.communicate()
    rc_shader = shader_proc.wait()
    if rc_shader != 0 or ffmpeg_proc.returncode != 0:
        raise RuntimeError(
            f"Render failed for {stem} (shader={rc_shader}, ffmpeg={ffmpeg_proc.returncode}): "
            f"{ff_err.decode(errors='replace')[-500:]}"
        )

    # Extract crisp 640x360 preview thumbnail from frame 0
    subprocess.run(
        [
            "ffmpeg",
            "-y",
            "-i",
            str(webm_path),
            "-frames:v",
            "1",
            "-vf",
            "scale=640:360:flags=lanczos",
            "-q:v",
            "2",
            str(thumb_path),
        ],
        check=True,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )

    size_kb = webm_path.stat().st_size / 1024.0
    print(f"Generated {webm_path.name} ({W}x{H} @ {FPS}fps VP9 CRF18): {size_kb:.1f} KiB")


def main() -> int:
    targets = set(sys.argv[1:])
    with tempfile.TemporaryDirectory(prefix="swp-shader-") as tmp:
        shader_bin = compile_shader_binary(Path(tmp))
        if not targets or "eclipse" in targets:
            render_clip(shader_bin, "eclipse", "solar_eclipse")
        if not targets or "aurora" in targets:
            render_clip(shader_bin, "aurora", "alpine_aurora")
    return 0


if __name__ == "__main__":
    sys.exit(main())

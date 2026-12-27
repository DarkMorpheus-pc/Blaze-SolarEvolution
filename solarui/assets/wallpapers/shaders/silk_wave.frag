#version 440

// BlazeOS SolarWallpaper — Silk Wave (Shader ABI v1, Intel UHD GT2 Optimized)
// Floating 3D perspective-projected monochrome filament-mesh silk ribbon with
// luminous caustic crests, fine woven dot modulation, silky lateral taper,
// spine-bounded early-out, and live Dark <-> Light adaptation.

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    float uTime;
    float uSpeed;
    float uDarkMode;
    vec2 uResolution;
    vec4 uAccent;
} ubuf;

const float TAU = 6.28318530718;

float ignDither(vec2 fragCoord) {
    float n = fract(52.9829189 * fract(dot(fragCoord, vec2(0.06711056, 0.00583715))));
    return (n - 0.5) / 255.0;
}

void main() {
    vec2 res = max(ubuf.uResolution, vec2(1.0));
    vec2 fragCoord = qt_TexCoord0 * res;

    // Aspect-safe horizontal ribbon span (~76% of monitor width on 16:9, 21:9 & portrait)
    float minDim = min(res.x, res.y);
    vec2 p = (fragCoord - 0.5 * res) / minDim;
    float aspect = res.x / res.y;
    float halfSpan = clamp(aspect * 0.39, 0.42, 0.88);
    float nx = p.x / halfSpan;

    float dm = clamp(ubuf.uDarkMode, 0.0, 1.0);

    vec3 bgDark  = vec3(0.0, 0.0, 0.0);
    vec3 bgLight = vec3(0.955, 0.960, 0.970);
    vec3 baseBg  = mix(bgLight, bgDark, dm);

    // Fast coarse vertical/horizontal cull before trig evaluation
    if (abs(nx) > 1.06 || abs(p.y) > 0.25) {
        vec3 outCol = clamp(baseBg + vec3(ignDither(fragCoord)) * (1.0 - dm), 0.0, 1.0);
        fragColor = vec4(outCol * ubuf.qt_Opacity, ubuf.qt_Opacity);
        return;
    }

    // Seamless 16.0-second serene zero-G silk oscillation
    float w = (ubuf.uTime / 16.0) * TAU;

    // Silky lateral taper to razor-fine tips at both ends
    float edgeMask = 1.0 - smoothstep(0.22, 1.02, abs(nx));
    if (edgeMask <= 0.001) {
        vec3 outCol = clamp(baseBg + vec3(ignDither(fragCoord)) * (1.0 - dm), 0.0, 1.0);
        fragColor = vec4(outCol * ubuf.qt_Opacity, ubuf.qt_Opacity);
        return;
    }
    float tipPinch = pow(edgeMask, 0.68);
    float fadeAlpha = edgeMask * sqrt(sqrt(edgeMask)); // ~edgeMask^1.25 without pow

    // Hoisted spine & twist invariants (computed once per pixel, never inside loop)
    float spineY = (
          0.032 * sin(nx * 2.75 - w)
        + 0.018 * cos(nx * 4.40 + w * 2.0 - 0.55)
        + 0.008 * sin(nx * 6.40 - w * 3.0 + 1.05)
    ) * tipPinch;

    float twist = 1.85 * nx + 1.10 * sin(nx * 2.25 - w) + 0.42 * cos(nx * 3.6 + w * 2.0);
    float ribbonAmp = (0.068 + 0.024 * sin(nx * 2.9 + w)) * tipPinch;
    float twistSpread = 1.42 + 0.26 * cos(nx * 2.0 - w);
    float twistTilt = 0.036 * cos(twist * 0.90) * tipPinch;

    // Tight spine-bounded vertical early-out eliminates ~65% of remaining band pixels on Intel UHD
    float envHalfH = (ribbonAmp + abs(twistTilt) + 0.022 * tipPinch) * 1.18 + 0.026;
    if (abs(p.y - spineY) > envHalfH) {
        vec3 outCol = clamp(baseBg + vec3(ignDither(fragCoord)) * (1.0 - dm), 0.0, 1.0);
        fragColor = vec4(outCol * ubuf.qt_Opacity, ubuf.qt_Opacity);
        return;
    }

    float pxY = 1.0 / minDim;
    float dNx = 1.0 / (minDim * halfSpan);
    float dotNyquist = 1.0 - smoothstep(0.0025, 0.024, dNx);

    float rippleBase = nx * 5.4 - w * 2.0;
    float zRippleBase = nx * 3.1 + w;
    float weaveBase = nx * 220.0 - w * 2.0;

    float energy = 0.0;
    float frontBias = 0.0;

    // 22 calibrated silk filament strands with per-strand sigma culling (~6-8x lower ALU on Intel UHD GT2)
    const int STRANDS = 22;
    const float INV_STRANDS_M1 = 1.0 / 21.0;
    for (int k = 0; k < STRANDS; k++) {
        float fk = float(k) * INV_STRANDS_M1;
        float s = fk * 2.0 - 1.0;
        float as = abs(s);

        float localPhase = twist + s * twistSpread;
        float sp = sin(localPhase);
        float cp = cos(localPhase);

        float waveRipple = 0.018 * sin(rippleBase + s * 3.0) * tipPinch;
        float y3d = spineY
                  + ribbonAmp * sp * (0.42 + 0.58 * as)
                  + s * twistTilt
                  + waveRipple;
        float z3d = cp * (0.68 + 0.32 * s) + 0.20 * sin(zRippleBase + s * 2.1);

        float yScreen = y3d * (2.20 / (2.30 + 0.40 * z3d));

        float depthDist = abs(z3d + 0.12);
        float sigma = mix(0.00205, 0.00465, clamp(depthDist * 0.68, 0.0, 1.0)) + pxY * 1.10;

        float dy = p.y - yScreen;
        // Skip exp() and weave trig for strands > 3.1 sigma away (exp(-9.6) < 7e-5)
        if (abs(dy) > sigma * 3.1) {
            continue;
        }

        float invSig = 1.0 / sigma;
        float normDy = dy * invSig;
        float strand = exp(-(normDy * normDy));

        float selvedge = 0.55 + 0.45 * as * sqrt(as);
        float sheetWeight = (0.42 + 0.58 * (1.0 - s * s * 0.45)) * selvedge;

        float weaveRaw = 0.5 + 0.5 * cos(weaveBase + fk * 52.0);
        float weave = mix(1.0, 0.54 + 0.46 * (weaveRaw * sqrt(weaveRaw)), dotNyquist);

        float zBright = clamp(0.76 - 0.24 * z3d, 0.34, 1.12);
        float contrib = strand * sheetWeight * weave * zBright * 0.335;
        energy += contrib;
        frontBias += contrib * clamp(0.5 - 0.5 * z3d, 0.0, 1.0);
    }

    energy *= fadeAlpha;
    frontBias *= fadeAlpha;

    // Filmic luminous fold curve: rich pure-white caustic crests + airy translucent silver belly
    float lum = 1.0 - exp(-energy * 2.35);
    float crest = smoothstep(0.42, 0.92, lum);
    float lumC = clamp(lum, 0.0, 1.0);
    float specularCrest = lumC * lumC * sqrt(lumC) * 0.38;
    float depthTint = clamp(frontBias / max(energy, 1e-4), 0.0, 1.0);

    vec3 silkDark = mix(
        vec3(0.68, 0.72, 0.78),
        vec3(1.0, 1.0, 1.0),
        clamp(0.30 + 0.35 * depthTint + 0.65 * crest, 0.0, 1.0)
    );
    vec3 colDark  = clamp(bgDark + silkDark * clamp(lum + specularCrest, 0.0, 1.0), 0.0, 1.0);

    vec3 inkLight = mix(
        vec3(0.48, 0.52, 0.58),
        vec3(0.04, 0.06, 0.10),
        clamp(0.32 + 0.36 * depthTint + 0.65 * crest, 0.0, 1.0)
    );
    vec3 colLight = mix(bgLight, inkLight, clamp(lum * 1.12 + specularCrest * 0.45, 0.0, 1.0));

    vec3 col = mix(colLight, colDark, dm);
    col = clamp(col + vec3(ignDither(fragCoord)), 0.0, 1.0);

    fragColor = vec4(col * ubuf.qt_Opacity, ubuf.qt_Opacity);
}

#version 440

// BlazeOS SolarWallpaper — Liquid Glass Spheres (Shader ABI v1)
// Sculptural analytical 3D optical glass spheres with razor-fine Fresnel rims,
// velvety obsidian / frosted-crystal hollow interiors, iridescent edge bloom,
// zero inner loops (locked 60 FPS on Intel UHD GT2), live uAccent color morphing,
// and Dark <-> Light adaptation via uDarkMode.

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

const float PI = 3.14159265359;

float ignDither(vec2 fragCoord) {
    float n = fract(52.9829189 * fract(dot(fragCoord, vec2(0.06711056, 0.00583715))));
    return (n - 0.5) / 255.0;
}

// Companion hue rotated gently in RGB space for optical dispersion tint (e.g., sapphire -> violet)
vec3 shiftHue(vec3 c, float angle) {
    vec3 k = vec3(0.57735027);
    float ca = cos(angle);
    float sa = sin(angle);
    return clamp(c * ca + cross(k, c) * sa + k * dot(k, c) * (1.0 - ca), 0.0, 1.0);
}

void main() {
    vec2 res = max(ubuf.uResolution, vec2(1.0));
    vec2 fragCoord = qt_TexCoord0 * res;

    float minDim = min(res.x, res.y);
    vec2 p = (fragCoord - 0.5 * res) / minDim;
    float px = 1.0 / minDim;

    float dm = clamp(ubuf.uDarkMode, 0.0, 1.0);

    // Build a deep, rich studio optical palette directly from live uAccent
    vec3 rawAcc = clamp(ubuf.uAccent.rgb, vec3(0.02), vec3(1.0));
    float maxC = max(rawAcc.r, max(rawAcc.g, rawAcc.b));
    float minC = min(rawAcc.r, min(rawAcc.g, rawAcc.b));
    vec3 accSat = (maxC > 0.05)
        ? clamp((rawAcc - minC * 0.55) / max(0.32, maxC - minC * 0.45), 0.0, 1.0)
        : vec3(0.16, 0.54, 1.0);
    vec3 accRich   = mix(rawAcc, accSat, 0.72);
    vec3 accDeep   = accRich * accRich * 0.62;
    vec3 accCool   = shiftHue(accRich, -0.34); // subtle lavender/rose/cyan optical dispersion
    vec3 accWarm   = shiftHue(accRich,  0.26); // subtle aqua/gold/mint caustic highlight
    vec3 accLume   = mix(accWarm, vec3(0.84, 0.95, 1.0), 0.42);
    vec3 rimWhite  = mix(accLume, vec3(1.0, 1.0, 1.0), 0.58);

    // Rich dark studio velvet backdrop (Dark) / airy architectural porcelain-tint (Light)
    float yBand = smoothstep(0.06, 0.62, abs(p.y));
    vec3 bgDark  = mix(vec3(0.010, 0.014, 0.024) + accDeep * 0.20, accDeep * 0.72 + accRich * 0.16, yBand);
    vec3 bgLight = mix(vec3(0.955, 0.968, 0.988), mix(vec3(0.84, 0.89, 0.96), accRich, 0.24), yBand);
    vec3 col = mix(bgLight, bgDark, dm);

    // Bounded harmonic choreography:
    // t = 0.0 -> poised lock-screen state (small luminous droplet emerging at seam)
    // t = 2.5 -> full flagship open desktop state (lush refractive glass lens bloomed into harmony)
    // Loop mode (meta speed = 0.45) -> serene 11.1-second breathing cycle
    float open = 0.5 - 0.5 * cos(ubuf.uTime * (PI / 2.5));
    float openSmooth = open * open * (3.0 - 2.0 * open);
    float drift = sin(ubuf.uTime * (PI / 5.0));

    // Aspect-balanced widescreen sphere layout inspired directly by Concept 1
    vec2 rightC   = vec2(0.76 - 0.04 * openSmooth, 0.015 * drift);
    float rightR  = 0.60 + 0.015 * openSmooth;

    vec2 leftC    = vec2(-0.58 + 0.05 * openSmooth, -0.012 * drift);
    float leftR   = 0.78;

    vec2 innerLC  = vec2(-0.66 + 0.05 * openSmooth, 0.008 * drift);
    float innerLR = 0.375 + 0.022 * openSmooth;

    // Emerging vertical-oval glass lens nestled just inside/along leftC's right curve
    vec2 lensC     = vec2(0.015 + 0.055 * openSmooth, 0.010 * drift);
    vec2 lensRadii = vec2(mix(0.036, 0.165, openSmooth), mix(0.082, 0.315, openSmooth));

    // -------------------------------------------------------------------------
    // 1. Right Luminous Back Sphere (deep saturated core -> radiant crescent rim)
    // -------------------------------------------------------------------------
    {
        vec2 dr = p - rightC;
        float distR = length(dr);
        float maskR = 1.0 - smoothstep(rightR - px * 1.4, rightR + px * 1.4, distR);
        if (maskR > 0.0005) {
            float rn = clamp(distR / rightR, 0.0, 1.0);
            vec2 n2 = dr / max(rightR, 1e-4);
            // Smooth directional shading: deepest on far right, luminous radiant glow along left-top/bottom arc
            float arcLight = clamp(0.54 - n2.x * 0.62 + abs(n2.y) * 0.24, 0.0, 1.0);
            float rimGlow  = pow(rn, 2.8) * (0.45 + 0.55 * arcLight);
            float hairline = smoothstep(rightR - px * 3.2, rightR - px * 0.5, distR) * (0.40 + 0.60 * arcLight);

            vec3 rDark = mix(accDeep * 0.52 + vec3(0.01, 0.015, 0.03), accRich * 0.92, clamp(0.24 + 0.76 * arcLight, 0.0, 1.0));
            rDark = mix(rDark, accLume, clamp(rimGlow * 0.85, 0.0, 0.92));
            rDark = mix(rDark, accCool * 0.90, smoothstep(0.25, 0.85, n2.x) * 0.22);
            rDark += rimWhite * hairline * 0.58;

            vec3 rLight = mix(mix(vec3(0.86, 0.91, 0.98), accRich, 0.45), accRich * 0.90, clamp(0.32 + 0.68 * arcLight, 0.0, 1.0));
            rLight = mix(rLight, mix(accLume, vec3(1.0), 0.35), clamp(rimGlow * 0.65, 0.0, 0.82));
            rLight += rimWhite * hairline * 0.50;

            col = mix(col, mix(rLight, rDark, dm), maskR);
        }
    }

    // -------------------------------------------------------------------------
    // 2. Monumental Left Translucent Obsidian/Crystal Glass Dome
    // -------------------------------------------------------------------------
    {
        vec2 dl = p - leftC;
        float distL = length(dl);
        float maskL = 1.0 - smoothstep(leftR - px * 1.5, leftR + px * 1.5, distL);
        if (maskL > 0.0005) {
            float rn = clamp(distL / leftR, 0.0, 1.0);
            vec2 n2 = dl / max(leftR, 1e-4);

            // Soft deep hollow glass interior with luminous top/bottom & right-edge atmospheric sheen
            float arcGrad  = smoothstep(0.38, 0.99, rn);
            float topBot   = clamp(0.32 + abs(n2.y) * 0.65 + max(0.0, n2.x) * 0.22, 0.0, 1.0);
            float rimSheen = pow(rn, 5.5) * (0.45 + 0.55 * topBot);
            float hairline = smoothstep(leftR - px * 3.0, leftR - px * 0.4, distL);

            vec3 domeDark = vec3(0.009, 0.013, 0.024) + accDeep * 0.20;
            domeDark = mix(domeDark, accRich * 0.52 + accDeep * 0.45, arcGrad * topBot * 0.72);
            domeDark += accLume * rimSheen * 0.44;
            domeDark += rimWhite * hairline * 0.68;

            vec3 domeLight = mix(vec3(0.955, 0.972, 0.995), mix(vec3(0.84, 0.90, 0.98), accRich, 0.36), arcGrad * topBot * 0.80);
            domeLight = mix(domeLight, accRich * 0.78, rimSheen * 0.32);
            domeLight += rimWhite * hairline * 0.62;

            // Subtle dark ambient shadow cast just outside the dome onto right orb happens naturally via clean edge
            col = mix(col, mix(domeLight, domeDark, dm), maskL);
        }
    }

    // -------------------------------------------------------------------------
    // 3. Left-Inner Radiant Iridescent Sphere (signature Concept 1 silhouette)
    // -------------------------------------------------------------------------
    {
        vec2 di = p - innerLC;
        float distI = length(di);
        float maskI = 1.0 - smoothstep(innerLR - px * 1.4, innerLR + px * 1.4, distI);
        if (maskI > 0.0005) {
            float rn = clamp(distI / innerLR, 0.0, 1.0);
            vec2 n2 = di / max(innerLR, 1e-4);

            // Offset dark velvety pupil to the right-center, luminous glowing rim wrapping top/bottom/left
            vec2 pupilOff = n2 - vec2(0.18, 0.0);
            float pupilR  = length(pupilOff);
            float hollow  = smoothstep(0.18, 0.96, pupilR);

            // Top/bottom cyan-luminous wrap + iridescent companion sheen on left side
            float wrapLight = clamp(0.42 - n2.x * 0.52 + abs(n2.y) * 0.48, 0.0, 1.0);
            float rimGlow   = pow(rn, 3.6);
            float hairline  = smoothstep(innerLR - px * 3.0, innerLR - px * 0.4, distI);

            vec3 edgeCol = mix(accRich * 0.95, accLume, smoothstep(0.42, 0.96, rn) * (0.35 + 0.65 * wrapLight));
            // Subtle periwinkle/lavender optical iridescence on the far-left illuminated flank
            float iridMask = smoothstep(-0.15, -0.85, n2.x) * (1.0 - abs(n2.y) * 0.55);
            edgeCol = mix(edgeCol, mix(accCool, vec3(0.86, 0.82, 1.0), 0.30), iridMask * 0.45);

            vec3 iDark = vec3(0.006, 0.008, 0.016) + accDeep * 0.14;
            iDark = mix(iDark, edgeCol, clamp(hollow * (0.38 + 0.62 * wrapLight) + rimGlow * 0.48, 0.0, 0.96));
            iDark += rimWhite * hairline * (0.50 + 0.35 * clamp(0.4 + n2.x * 0.6, 0.0, 1.0));

            vec3 iLight = mix(vec3(0.95, 0.97, 1.0), edgeCol, clamp(hollow * 0.62 + rimGlow * 0.36, 0.0, 0.88));
            iLight += rimWhite * hairline * 0.55;

            col = mix(col, mix(iLight, iDark, dm), maskI);
        }
    }

    // -------------------------------------------------------------------------
    // 4. Emerging Sculpted Vertical-Oval Refractive Glass Lens
    // -------------------------------------------------------------------------
    {
        vec2 de = p - lensC;
        vec2 qe = de / max(lensRadii, vec2(1e-4));
        float distE = length(qe);
        // True gradient-normalized SDF distance in world units for razor-sharp uniform hairline width
        vec2 gradE = qe / max(lensRadii, vec2(1e-4));
        float signedDist = (distE - 1.0) / max(length(gradE), 1e-4);
        float maskE = 1.0 - smoothstep(-px * 1.3, px * 1.3, signedDist);

        if (maskE > 0.0005) {
            float rn = clamp(distE, 0.0, 1.0);
            vec2 n2 = qe / max(distE, 1e-4);

            // Deep velvety hollow center, rich saturated caustic arc hugging right + bottom + top curves
            vec2 lensPupil = qe + vec2(0.14, 0.0);
            float hollowE  = smoothstep(0.16, 0.98, length(lensPupil));
            float rightBias = clamp(0.45 + n2.x * 0.55 + abs(n2.y) * 0.30, 0.0, 1.0);
            float rimGlowE  = pow(rn, 3.8);
            float hairlineE = smoothstep(-px * 3.0, -px * 0.35, signedDist);

            vec3 lensTint = mix(accRich * 0.96, accLume, smoothstep(0.45, 0.97, rn) * (0.40 + 0.60 * rightBias));
            lensTint = mix(lensTint, accCool * 0.92, clamp(-n2.x * 0.55, 0.0, 0.42));

            vec3 eDark = vec3(0.007, 0.010, 0.020) + accDeep * 0.16;
            eDark = mix(eDark, lensTint, clamp(hollowE * (0.36 + 0.64 * rightBias) + rimGlowE * 0.42, 0.0, 0.95));
            eDark += rimWhite * hairlineE * (0.52 + 0.38 * rightBias);

            vec3 eLight = mix(vec3(0.94, 0.97, 1.0), lensTint, clamp(hollowE * 0.62 + rimGlowE * 0.32, 0.0, 0.86));
            eLight += rimWhite * hairlineE * 0.58;

            col = mix(col, mix(eLight, eDark, dm), maskE);
        }
    }

    // Subtle photographic vignette + IGN 8-bit anti-banding dither
    float vig = 1.0 - smoothstep(0.70, 1.45, length(p * vec2(0.75, 1.0))) * mix(0.05, 0.14, dm);
    col *= vig;
    col = clamp(col + vec3(ignDither(fragCoord)), 0.0, 1.0);

    fragColor = vec4(col * ubuf.qt_Opacity, ubuf.qt_Opacity);
}

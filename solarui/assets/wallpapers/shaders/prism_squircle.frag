#version 440

// BlazeOS SolarWallpaper — Prism Squircle (Shader ABI v1)
// Concentric superellipse optical glass rings with crisp amber-gold / electric-cobalt
// spectral chromatic dispersion, rhythmic optical focus-defocus breathing, and smooth
// live Light (studio matte gray) <-> Dark (obsidian studio glass) adaptation.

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

float squircleRadius(vec2 p, float n) {
    vec2 a = abs(p);
    float m = max(a.x, a.y);
    if (m < 1e-6) return 0.0;
    vec2 q = a / m;
    return m * pow(pow(q.x, n) + pow(q.y, n), 1.0 / n);
}

vec2 squircleNormal(vec2 p, float n) {
    float lenP = length(p);
    if (lenP < 1e-4) return vec2(0.0, 1.0);
    vec2 a = abs(p) / lenP;
    vec2 g = sign(p) * pow(a + vec2(1e-4), vec2(n - 1.0));
    float lenG = length(g);
    return lenG > 1e-6 ? (g / lenG) : vec2(0.0, 1.0);
}

void evalPrismRing(
    float r,
    vec2 nrm,
    float phase,
    float cycleTime,
    float ringIdx,
    float darkMode,
    inout vec3 col
) {
    float R = mix(0.022, 0.94, pow(phase, 0.92));

    float birth = smoothstep(0.0, 0.065, phase);
    float exitFade = 1.0 - smoothstep(0.78, 1.0, phase);
    float life = birth * exitFade;

    // Rhythmic focus <-> defocus wave (sharp crystal bevel alternating with soft optical mist)
    float focusWave = 0.5 + 0.5 * cos(cycleTime * TAU * 0.1666667 + ringIdx * 2.12);
    float defocus = smoothstep(0.18, 0.92, focusWave);

    float bevelW = mix(0.0036, 0.048, defocus * defocus);
    float haloW  = mix(0.016,  0.088, defocus);
    float disp   = mix(0.0055, 0.026, defocus) * (0.45 + 0.55 * smoothstep(0.03, 0.28, R));

    // Smoothly dampen directional term near origin so center stays perfectly clean (no X artifact)
    float centerDamp = smoothstep(0.015, 0.065, r);
    float lAng = cycleTime * 0.20 + ringIdx * 1.65 - 0.65;
    vec2 lightDir = vec2(cos(lAng), sin(lAng));
    float dirBias = dot(nrm, lightDir) * centerDamp;

    float d = r - R;
    float dWarm = d - disp * (0.55 + 0.45 * dirBias);
    float dCool = d + disp * (0.55 - 0.45 * dirBias);

    float sharpCore = exp(-(d * d) / (bevelW * bevelW * 0.48));
    float warmCrest = exp(-(dWarm * dWarm) / (bevelW * bevelW * 1.45));
    float coolCrest = exp(-(dCool * dCool) / (bevelW * bevelW * 1.60));

    float warmAura = exp(-(dWarm * dWarm) / (haloW * haloW * 1.40));
    float coolAura = exp(-(dCool * dCool) / (haloW * haloW * 1.55));

    // Crisp recessed dark refractive bevel trench (smooth C-infinity transition around 360 deg)
    float trenchCenter = d + disp * 0.28 * dirBias;
    float trench = exp(-(trenchCenter * trenchCenter) / (bevelW * bevelW * 1.85));
    float shadowCut = mix(0.72, 0.42, darkMode) * (1.0 - 0.80 * defocus) * life;
    col *= (1.0 - shadowCut * trench);

    // Subtle 3D glass thickness emboss step across the ring wall
    float wallStep = -(d / max(bevelW * 2.0, 0.005)) * exp(-(d * d) / (bevelW * bevelW * 3.8));
    col += vec3(wallStep * dirBias * mix(0.095, 0.065, darkMode) * (1.0 - 0.72 * defocus) * life);

    float warmMask = smoothstep(-0.55, 0.70, dirBias);
    float coolMask = smoothstep(-0.55, 0.70, -dirBias);

    // Deep jewel-saturated amber-orange vs electric royal-cobalt dispersion
    vec3 cWarmLight = mix(vec3(0.98, 0.38, 0.02), vec3(1.00, 0.82, 0.16), 0.48 + 0.52 * sharpCore);
    vec3 cCoolLight = mix(vec3(0.04, 0.24, 0.96), vec3(0.18, 0.56, 1.00), 0.35 + 0.45 * sharpCore);

    vec3 cWarmDark  = mix(vec3(1.00, 0.34, 0.03), vec3(1.00, 0.78, 0.20), 0.48 + 0.52 * sharpCore);
    vec3 cCoolDark  = mix(vec3(0.06, 0.34, 1.00), vec3(0.22, 0.78, 1.00), 0.35 + 0.55 * sharpCore);

    vec3 cWarm = mix(cWarmLight, cWarmDark, darkMode);
    vec3 cCool = mix(cCoolLight, cCoolDark, darkMode);

    float sharpAmt = mix(0.96, 0.28, defocus);
    float auraAmt  = mix(0.14, 0.32, defocus);

    // In Light Mode, blend saturated refraction cleanly over studio gray without washing out to white
    vec3 warmGlow = cWarm * (warmCrest * sharpAmt * (0.35 + 0.82 * warmMask) + warmAura * auraAmt * (0.28 + 0.65 * warmMask));
    vec3 coolGlow = cCool * (coolCrest * sharpAmt * (0.35 + 0.85 * coolMask) + coolAura * auraAmt * (0.28 + 0.68 * coolMask));

    // Subtle deep-indigo optical absorption halo on Light mode so blue edges stay electric, never chalky
    float blueAbsorb = (coolCrest * 0.42 + coolAura * 0.14) * (0.35 + 0.65 * coolMask) * (1.0 - darkMode) * life;
    col = mix(col, vec3(0.10, 0.26, 0.72), clamp(blueAbsorb * 0.62, 0.0, 0.75));

    float warmAbsorb = (warmCrest * 0.36 + warmAura * 0.12) * (0.35 + 0.65 * warmMask) * (1.0 - darkMode) * life;
    col = mix(col, vec3(0.96, 0.54, 0.08), clamp(warmAbsorb * 0.52, 0.0, 0.70));

    float addGain = mix(0.58, 1.12, darkMode);
    col += (warmGlow + coolGlow) * life * addGain;

    // Razor-thin pearlescent highlight on the very crest of sharp rings
    vec3 apexTint = mix(vec3(1.0, 0.96, 0.82), vec3(0.86, 0.96, 1.0), coolMask * 0.55);
    col += apexTint * sharpCore * (1.0 - 0.85 * defocus) * mix(0.32, 0.72, darkMode) * life;
}

void main() {
    vec2 res = max(ubuf.uResolution, vec2(1.0));
    vec2 fragCoord = qt_TexCoord0 * res;
    vec2 p = (fragCoord - 0.5 * res) / min(res.x, res.y);

    float t = ubuf.uTime;
    float dm = clamp(ubuf.uDarkMode, 0.0, 1.0);
    float sqN = 4.35;
    float r = squircleRadius(p, sqN);
    vec2 nrm = squircleNormal(p, sqN);

    // Refined matte neutral gray (Light) <-> deep obsidian glass (Dark)
    float vig = clamp(length(p) * 0.78, 0.0, 1.0);
    vec3 bgLight = mix(vec3(0.565, 0.574, 0.588), vec3(0.478, 0.488, 0.504), vig * vig);
    vec3 bgDark  = mix(vec3(0.062, 0.076, 0.106), vec3(0.022, 0.028, 0.042), vig * vig);

    // Subtle soft warm/cool optical studio scatter
    float ambPulse = 0.5 + 0.5 * sin(t * TAU / 12.0);
    float ambBand = exp(-pow(r - mix(0.24, 0.44, ambPulse), 2.0) * 12.0);
    float ambSide = smoothstep(-0.7, 0.7, p.y / max(length(p), 0.05));
    bgLight += mix(vec3(0.032, 0.022, 0.004), vec3(0.004, 0.014, 0.036), ambSide) * ambBand * 0.45;
    bgDark  += mix(vec3(0.034, 0.018, 0.004), vec3(0.006, 0.022, 0.056), ambSide) * ambBand * 0.65;

    vec3 col = mix(bgLight, bgDark, dm);

    // 3 staggered concentric expanding squircle waves (12.0s seamless cycle)
    const float CYCLE = 12.0;
    for (int i = 0; i < 3; i++) {
        float fi = float(i);
        float ph = fract(t / CYCLE + fi / 3.0);
        evalPrismRing(r, nrm, ph, t, fi, dm, col);
    }

    // Smooth isotropic center seed droplet (pure squircle symmetry, zero diagonal artifact)
    float seedPulse = pow(max(0.0, cos(t * TAU * 3.0 / CYCLE)), 5.0);
    float seedIn = 1.0 - smoothstep(0.006, 0.022, r);
    float seedRing = exp(-pow((r - 0.018) / 0.011, 2.0));
    vec3 seedWarm = mix(vec3(1.0, 0.32, 0.02), vec3(1.0, 0.85, 0.25), smoothstep(-0.016, 0.016, p.y));
    col = mix(col, seedWarm, seedIn * (0.28 + 0.62 * seedPulse));
    col += vec3(0.08, 0.38, 1.0) * seedRing * (0.14 + 0.48 * seedPulse) * mix(0.75, 1.15, dm);

    // Gentle highlight rolloff + banding-free IGN triangular dither
    col = col / (vec3(1.0) + max(col - vec3(0.90), vec3(0.0)) * 0.55);
    col = clamp(col + vec3(ignDither(fragCoord)), 0.0, 1.0);

    fragColor = vec4(col * ubuf.qt_Opacity, ubuf.qt_Opacity);
}

#version 440

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec2 texSize;
    vec2 bgOffset;
    vec2 bgScale;
    float aodMode;
    float pixelScale;
};

layout(binding = 1) uniform sampler2D glyphTex;
layout(binding = 2) uniform sampler2D bevelTex;
layout(binding = 3) uniform sampler2D bgCrispTex;
layout(binding = 4) uniform sampler2D bgSoftTex;

void main() {
    vec2 uv = qt_TexCoord0;
    vec2 invTex = 1.0 / max(texSize, vec2(1.0));
    float sc = max(0.35, pixelScale);

    // 1. Razor-sharp analytical CurveRendering glyph alpha (full 256-level AA, zero stair-stepping)
    float mask = clamp(texture(glyphTex, uv).a, 0.0, 1.0);

    // 2. Delicate floating ambient shadow outside the crystal numerals
    vec2 shadowUv = clamp(uv - vec2(0.0, 5.0 * sc) * invTex, 0.0, 1.0);
    float shadowField = texture(bevelTex, shadowUv).a;
    float shadowAlpha = smoothstep(0.08, 0.68, shadowField) * (1.0 - mask) * mix(0.26, 0.08, aodMode);
    vec4 shadowPremul = vec4(vec3(0.02, 0.04, 0.09) * shadowAlpha, shadowAlpha);

    if (mask <= 0.001) {
        fragColor = shadowPremul * qt_Opacity;
        return;
    }

    // 3. Smooth C-infinity 3D convex crystal bevel normal from Scharr gradient of blurred heightfield
    vec2 stepUv = max(1.2, 1.8 * sc) * invTex;
    float hC  = texture(bevelTex, uv).a;
    float hTL = texture(bevelTex, clamp(uv + vec2(-stepUv.x, -stepUv.y), 0.0, 1.0)).a;
    float hTM = texture(bevelTex, clamp(uv + vec2(     0.0, -stepUv.y), 0.0, 1.0)).a;
    float hTR = texture(bevelTex, clamp(uv + vec2( stepUv.x, -stepUv.y), 0.0, 1.0)).a;
    float hML = texture(bevelTex, clamp(uv + vec2(-stepUv.x,      0.0), 0.0, 1.0)).a;
    float hMR = texture(bevelTex, clamp(uv + vec2( stepUv.x,      0.0), 0.0, 1.0)).a;
    float hBL = texture(bevelTex, clamp(uv + vec2(-stepUv.x,  stepUv.y), 0.0, 1.0)).a;
    float hBM = texture(bevelTex, clamp(uv + vec2(     0.0,  stepUv.y), 0.0, 1.0)).a;
    float hBR = texture(bevelTex, clamp(uv + vec2( stepUv.x,  stepUv.y), 0.0, 1.0)).a;

    float gx = (3.0 * hTR + 10.0 * hMR + 3.0 * hBR - 3.0 * hTL - 10.0 * hML - 3.0 * hBL) / 32.0;
    float gy = (3.0 * hBL + 10.0 * hBM + 3.0 * hBR - 3.0 * hTL - 10.0 * hTM - 3.0 * hTR) / 32.0;

    vec2 outward = -vec2(gx, gy);
    float gradLen = length(outward);
    vec2 dir = gradLen > 1e-4 ? (outward / gradLen) : vec2(0.0);

    // Refined macOS Tahoe crystal geometry:
    // Crisp sculpted bevel right around the outer rim (~15-20% of stroke) with a serene translucent crystal interior
    float bevelZone = clamp(1.0 - smoothstep(0.47, 0.94, hC), 0.0, 1.0);
    float outerRim  = smoothstep(0.45, 0.94, bevelZone);

    float tilt = clamp(pow(bevelZone, 1.05) * 0.90 * smoothstep(0.0015, 0.036, gradLen), 0.0, 0.93);
    vec2 nxy = dir * tilt;
    float nz = sqrt(max(0.10, 1.0 - dot(nxy, nxy)));
    vec3 N = normalize(vec3(nxy, nz));

    // 4. Snell's law optical refraction + subtle prism chromatic dispersion
    vec2 bgUV = bgOffset + uv * bgScale;
    vec2 bgPxToUv = bgScale * invTex;

    // Bend live wallpaper inward along the thick crystal bevel + subtle gentle lens curvature across interior
    float bendMag = (24.0 * sc) * (0.20 + 0.80 * bevelZone);
    vec2 refractUv = (-N.xy * bendMag - dir * (3.5 * sc * smoothstep(0.002, 0.035, gradLen))) * bgPxToUv;

    // Subtle ultra-refined optical dispersion (crystal prism glint without cartoonish rainbow)
    vec2 dispSplit = refractUv * (0.065 * outerRim);
    vec2 uvR = clamp(bgUV + refractUv + dispSplit, vec2(0.002), vec2(0.998));
    vec2 uvG = clamp(bgUV + refractUv,             vec2(0.002), vec2(0.998));
    vec2 uvB = clamp(bgUV + refractUv - dispSplit, vec2(0.002), vec2(0.998));

    vec3 crispSample = vec3(
        texture(bgCrispTex, uvR).r,
        texture(bgCrispTex, uvG).g,
        texture(bgCrispTex, uvB).b
    );

    // Soft internal depth sample (Apple Liquid Glass has a lightly diffused, silky thick crystal clarity)
    vec3 softSample = texture(bgSoftTex, clamp(bgUV + refractUv * 0.65, vec2(0.002), vec2(0.998))).rgb;
    vec3 body = mix(crispSample, softSample, 0.28 + 0.22 * outerRim);

    // Subtle cool-crystal transmission & adaptive legibility lift over very dark backgrounds
    float luma = dot(body, vec3(0.2126, 0.7152, 0.0722));
    body = clamp(mix(vec3(luma), body, 1.12), 0.0, 1.0);
    float darkFloor = mix(0.26, 0.12, smoothstep(0.06, 0.72, luma));
    body = mix(body, vec3(0.86, 0.91, 0.98), darkFloor);

    // 5. Internal dark refraction contour along shadow-facing bevel (gives unmistakable 3D sculpted crystal depth)
    float innerGroove = smoothstep(0.20, 0.56, bevelZone) * (1.0 - smoothstep(0.68, 0.95, bevelZone));
    float shadowSide  = clamp(dot(dir, normalize(vec2(0.55, 0.80))), 0.0, 1.0);
    body *= (1.0 - innerGroove * shadowSide * 0.22);

    // 6. Refined Fresnel + razor-clean directional glass edge highlights (zero white blowout)
    vec3 V = vec3(0.0, 0.0, 1.0);
    vec3 L1 = normalize(vec3(-0.56, -0.74, 0.37));
    vec3 H1 = normalize(L1 + V);
    vec3 L2 = normalize(vec3( 0.56,  0.66, 0.50));
    vec3 H2 = normalize(L2 + V);

    float fresnel = pow(clamp(1.0 - max(N.z, 0.0), 0.0, 1.0), 2.8);
    float specKey = pow(max(dot(N, H1), 0.0), 34.0) * 0.56 * outerRim;
    float sheenKey = pow(max(dot(N, H1), 0.0), 5.0) * 0.14 * (0.25 + 0.75 * bevelZone);
    float specBounce = pow(max(dot(N, H2), 0.0), 26.0) * 0.36 * outerRim;

    // Razor-thin luminous crystal silhouette rim hugging the outer 2-3px bevel
    float rimAngle = 0.42 + 0.58 * abs(dot(dir, normalize(vec2(-0.62, -0.78))));
    float thinEdgeRim = smoothstep(0.76, 0.98, bevelZone) * rimAngle;

    // Gentle top-down cool sky sheen across glass surface
    float skySheen = (1.0 - uv.y) * 0.09;

    // Screen-style soft highlight composition prevents clipping to harsh solid white
    vec3 highlight = vec3(0.95, 0.98, 1.0) * (sheenKey + specKey + specBounce + fresnel * 0.26 + thinEdgeRim * 0.48 + skySheen);
    vec3 glass = 1.0 - (1.0 - clamp(body, 0.0, 1.0)) * (1.0 - clamp(highlight, 0.0, 0.92));

    // Subtle edge definition kiss over very bright snowy areas so glass rim stays sharp
    float brightBg = smoothstep(0.66, 0.94, luma);
    float outerContour = smoothstep(0.60, 0.86, bevelZone) * (1.0 - smoothstep(0.88, 0.99, bevelZone));
    glass = mix(glass, glass * 0.84, brightBg * outerContour * 0.40);

    // AOD subdued mode
    glass = mix(glass, glass * 0.60 + vec3(0.08, 0.10, 0.14), aodMode);
    glass = clamp(glass, 0.0, 1.0);

    vec4 glassPremul = vec4(glass * mask, mask);
    fragColor = (glassPremul + shadowPremul * (1.0 - mask)) * qt_Opacity;
}

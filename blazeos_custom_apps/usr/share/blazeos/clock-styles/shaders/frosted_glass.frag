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
layout(binding = 3) uniform sampler2D bgBlurTex;

float frostHash(vec2 p) {
    vec3 p3 = fract(vec3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

void main() {
    vec2 uv = qt_TexCoord0;
    vec2 invTex = 1.0 / max(texSize, vec2(1.0));
    float sc = max(0.35, pixelScale);

    // 1. Razor-sharp analytical CurveRendering glyph alpha (full 256-level AA)
    float mask = clamp(texture(glyphTex, uv).a, 0.0, 1.0);

    // 2. Subtle floating drop shadow outside the frosted numerals
    vec2 shadowUv = clamp(uv - vec2(0.0, 3.5 * sc) * invTex, 0.0, 1.0);
    float shadowField = texture(bevelTex, shadowUv).a;
    float shadowAlpha = smoothstep(0.10, 0.72, shadowField) * (1.0 - mask) * mix(0.22, 0.06, aodMode);
    vec4 shadowPremul = vec4(vec3(0.02, 0.05, 0.10) * shadowAlpha, shadowAlpha);

    if (mask <= 0.001) {
        fragColor = shadowPremul * qt_Opacity;
        return;
    }

    // 3. Extra 9-tap circular wide blur over pre-blurred live wallpaper for ultra-creamy Sonoma frost
    vec2 bgUV = bgOffset + uv * bgScale;
    vec2 r = (14.0 * sc) * (bgScale * invTex);

    vec3 blur = texture(bgBlurTex, clamp(bgUV, vec2(0.002), vec2(0.998))).rgb * 0.24;
    blur += texture(bgBlurTex, clamp(bgUV + vec2( r.x,  0.0), vec2(0.002), vec2(0.998))).rgb * 0.10;
    blur += texture(bgBlurTex, clamp(bgUV + vec2(-r.x,  0.0), vec2(0.002), vec2(0.998))).rgb * 0.10;
    blur += texture(bgBlurTex, clamp(bgUV + vec2( 0.0,  r.y), vec2(0.002), vec2(0.998))).rgb * 0.10;
    blur += texture(bgBlurTex, clamp(bgUV + vec2( 0.0, -r.y), vec2(0.002), vec2(0.998))).rgb * 0.10;
    vec2 diag = r * 0.7071;
    blur += texture(bgBlurTex, clamp(bgUV + vec2( diag.x,  diag.y), vec2(0.002), vec2(0.998))).rgb * 0.09;
    blur += texture(bgBlurTex, clamp(bgUV + vec2(-diag.x,  diag.y), vec2(0.002), vec2(0.998))).rgb * 0.09;
    blur += texture(bgBlurTex, clamp(bgUV + vec2( diag.x, -diag.y), vec2(0.002), vec2(0.998))).rgb * 0.09;
    blur += texture(bgBlurTex, clamp(bgUV + vec2(-diag.x, -diag.y), vec2(0.002), vec2(0.998))).rgb * 0.09;

    // 4. Apple macOS Sonoma/Sequoia Vibrancy Material Curve:
    //    Boost saturation + luminance lift so blue ridges glow frosted sky-blue & clouds glow luminous white
    float luma = dot(blur, vec3(0.2126, 0.7152, 0.0722));
    vec3 vibrant = clamp(mix(vec3(luma), blur, 1.65), 0.0, 1.0);

    // Lift shadows smoothly into luminous frosted vibrancy (matches Apple 10:55 over dark blue mountains)
    vec3 lifted = pow(max(vibrant, vec3(0.001)), vec3(0.66));
    vec3 frostTint = vec3(0.955, 0.978, 1.0);
    float milkWeight = mix(0.52, 0.34, smoothstep(0.12, 0.80, luma));
    vec3 frosted = mix(lifted, frostTint, milkWeight);

    // Soft top-to-bottom luminous frosted glow
    frosted += vec3(0.06, 0.07, 0.085) * (1.0 - uv.y);

    // 5. Delicate luminous frosted edge sheen
    float hC = texture(bevelTex, uv).a;
    float edgeBand = clamp(1.0 - smoothstep(0.52, 0.84, hC), 0.0, 1.0);
    vec2 stepUv = max(1.2, 1.8 * sc) * invTex;
    float gx = texture(bevelTex, clamp(uv + vec2(stepUv.x, 0.0), 0.0, 1.0)).a
             - texture(bevelTex, clamp(uv - vec2(stepUv.x, 0.0), 0.0, 1.0)).a;
    float gy = texture(bevelTex, clamp(uv + vec2(0.0, stepUv.y), 0.0, 1.0)).a
             - texture(bevelTex, clamp(uv - vec2(0.0, stepUv.y), 0.0, 1.0)).a;
    vec2 edgeDir = length(vec2(gx, gy)) > 1e-4 ? normalize(-vec2(gx, gy)) : vec2(0.0);
    float topLeftSheen = clamp(dot(edgeDir, normalize(vec2(-0.5, -0.86))), 0.0, 1.0);
    frosted += vec3(0.96, 0.985, 1.0) * edgeBand * (0.06 + 0.13 * topLeftSheen);

    // 6. Ultra-fine tactile frosted glass micro-grain
    float grain = (frostHash(floor(uv * texSize)) - 0.5) * 0.022;
    frosted += vec3(grain);

    // AOD subdued mode
    frosted = mix(frosted, frosted * 0.64, aodMode);
    frosted = clamp(frosted, 0.0, 1.0);

    vec4 frostPremul = vec4(frosted * mask, mask);
    fragColor = (frostPremul + shadowPremul * (1.0 - mask)) * qt_Opacity;
}

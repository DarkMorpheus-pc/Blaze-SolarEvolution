#version 440

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec2 texSize;
    float strokeRadius;
    vec4 fillColor;
    vec4 strokeColor;
};

layout(binding = 1) uniform sampler2D glyphTex;

void main() {
    vec2 uv = qt_TexCoord0;
    vec2 invTex = 1.0 / max(texSize, vec2(1.0));
    float inner = clamp(texture(glyphTex, uv).a, 0.0, 1.0);

    // Smooth circular morphological dilation at strokeRadius (24 outer + 12 mid-ring taps)
    float outline = inner;
    float rOuter = max(0.5, strokeRadius);
    float rMid = rOuter * 0.52;

    const float TWO_PI = 6.28318530718;
    for (int i = 0; i < 24; ++i) {
        float ang = float(i) * (TWO_PI / 24.0);
        vec2 off = vec2(cos(ang), sin(ang)) * rOuter * invTex;
        outline = max(outline, texture(glyphTex, clamp(uv + off, 0.0, 1.0)).a);
    }
    for (int i = 0; i < 12; ++i) {
        float ang = (float(i) + 0.5) * (TWO_PI / 12.0);
        vec2 off = vec2(cos(ang), sin(ang)) * rMid * invTex;
        outline = max(outline, texture(glyphTex, clamp(uv + off, 0.0, 1.0)).a);
    }

    outline = clamp(outline, 0.0, 1.0);

    // Porter-Duff source-over: crisp fillColor on top of crisp strokeColor
    vec4 strokePremul = vec4(strokeColor.rgb * strokeColor.a, strokeColor.a) * outline;
    vec4 fillPremul = vec4(fillColor.rgb * fillColor.a, fillColor.a) * inner;
    fragColor = (fillPremul + strokePremul * (1.0 - inner)) * qt_Opacity;
}

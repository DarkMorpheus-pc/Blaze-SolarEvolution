#version 440

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec2 texSize;
    float cutRadius;
};

layout(binding = 1) uniform sampler2D srcTex;
layout(binding = 2) uniform sampler2D cutterTex;

void main() {
    vec2 uv = qt_TexCoord0;
    vec4 src = texture(srcTex, uv);
    if (src.a <= 0.001) {
        fragColor = vec4(0.0);
        return;
    }

    vec2 invTex = 1.0 / max(texSize, vec2(1.0));
    float cut = texture(cutterTex, uv).a;
    float rOuter = max(0.5, cutRadius);
    float rMid = rOuter * 0.52;

    const float TWO_PI = 6.28318530718;
    for (int i = 0; i < 24; ++i) {
        float ang = float(i) * (TWO_PI / 24.0);
        vec2 off = vec2(cos(ang), sin(ang)) * rOuter * invTex;
        cut = max(cut, texture(cutterTex, clamp(uv + off, 0.0, 1.0)).a);
    }
    for (int i = 0; i < 12; ++i) {
        float ang = (float(i) + 0.5) * (TWO_PI / 12.0);
        vec2 off = vec2(cos(ang), sin(ang)) * rMid * invTex;
        cut = max(cut, texture(cutterTex, clamp(uv + off, 0.0, 1.0)).a);
    }

    // Silky antialiased die-cut knockout preserving full 256-level edge smoothness
    float keep = clamp(1.0 - cut, 0.0, 1.0);
    fragColor = src * keep * qt_Opacity;
}

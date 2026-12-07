// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

// Circular reveal: opens a soft-edged hole from the center of the outgoing
// background, uncovering the incoming one underneath.

#version 440

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    float progress;
    float softness;
    float aspectRatio;
};

layout(binding = 1) uniform sampler2D source;

void main()
{
    vec2 extent = vec2(aspectRatio, 1.0);
    // 0 at the center, 1 at the corners
    float distanceFromCenter = length((qt_TexCoord0 - 0.5) * extent) / length(0.5 * extent);
    float radius = progress * (1.0 + softness);
    float keep = smoothstep(radius - softness, radius, distanceFromCenter);

    // The source is premultiplied, so scale all channels
    fragColor = texture(source, qt_TexCoord0) * keep * qt_Opacity;
}

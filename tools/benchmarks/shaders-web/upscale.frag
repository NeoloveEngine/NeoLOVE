#version 450
uniform sampler2D Texture;
uniform vec2 texel;
uniform float sharpness;

void main() {
    vec4 center = texture(Texture, uv);
    vec4 a = texture(Texture, uv + vec2(texel.x, 0.0));
    vec4 b = texture(Texture, uv - vec2(texel.x, 0.0));
    vec4 c = texture(Texture, uv + vec2(0.0, texel.y));
    vec4 d = texture(Texture, uv - vec2(0.0, texel.y));
    vec3 detail = center.rgb * 4.0 - a.rgb - b.rgb - c.rgb - d.rgb;
    gl_FragColor = vec4(clamp(center.rgb + sharpness * detail, 0.0, 1.0), center.a) * color;
}

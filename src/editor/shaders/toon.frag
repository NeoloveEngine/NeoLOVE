// Cartoon light: a few flat steps in place of a smooth fade.
uniform sampler2D Texture;
uniform float Steps = 4.0;    // 2 to 8
uniform float Darkest = 0.15; // 0 to 1

void main() {
    vec4 surface = texture2D(Texture, uv) * base_color;
    vec3 weights = vec3(0.3, 0.6, 0.1);
    float light = dot(color.rgb, weights) / max(dot(base_color.rgb, weights), 0.001);
    float level = floor(min(light, 0.999) * Steps) / max(Steps - 1.0, 1.0);
    gl_FragColor = vec4(surface.rgb * mix(Darkest, 1.0, level), surface.a);
}

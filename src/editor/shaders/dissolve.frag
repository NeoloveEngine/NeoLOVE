// Burns holes in the surface. Raise Amount from 0 to 1 to make it vanish.
uniform sampler2D Texture;
uniform float Amount = 0.4;   // 0 to 1
uniform float Size = 4.0;     // 0.5 to 20
uniform float EdgeWidth = 0.08; // 0 to 0.3
uniform vec4 EdgeColor = vec4(1.0, 0.45, 0.1, 1.0);

float random(vec3 cell) {
    return fract(sin(dot(cell, vec3(12.99, 78.23, 37.72))) * 43758.5);
}

// Random values at the corners of a grid, blended in between.
float noise(vec3 point) {
    vec3 cell = floor(point);
    vec3 blend = fract(point);
    blend = blend * blend * (3.0 - 2.0 * blend);
    vec2 step = vec2(1.0, 0.0);
    float near = mix(
        mix(random(cell), random(cell + step.xyy), blend.x),
        mix(random(cell + step.yxy), random(cell + step.xxy), blend.x), blend.y);
    float far = mix(
        mix(random(cell + step.yyx), random(cell + step.xyx), blend.x),
        mix(random(cell + step.yxx), random(cell + step.xxx), blend.x), blend.y);
    return mix(near, far, blend.z);
}

void main() {
    float left = noise(world_position * Size) - Amount * 1.01;
    if (left < 0.0) discard;
    vec4 surface = texture2D(Texture, uv) * color;
    float burning = Amount > 0.0 ? 1.0 - smoothstep(0.0, max(EdgeWidth, 0.001), left) : 0.0;
    gl_FragColor = vec4(mix(surface.rgb, EdgeColor.rgb, burning), surface.a);
}

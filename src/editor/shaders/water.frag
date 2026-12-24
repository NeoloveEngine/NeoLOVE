// Moving ripples for a flat surface, brighter at a low angle.
uniform vec4 DeepColor = vec4(0.02, 0.18, 0.35, 1.0);
uniform vec4 ShallowColor = vec4(0.25, 0.75, 0.8, 1.0);
uniform float Scale = 1.5;  // 0.1 to 10
uniform float Speed = 1.0;  // 0 to 5
uniform float Ripples = 0.3; // 0 to 1

void main() {
    vec2 point = world_position.xz * Scale;
    float t = time * Speed;
    vec2 slope = vec2(
        cos(point.x * 2.1 + t * 1.3) + cos(point.x * 1.3 + point.y * 1.7 - t),
        cos(point.y * 2.3 - t * 1.1) + cos(point.y * 1.1 - point.x * 1.9 + t * 0.7));
    vec3 normal = normalize(world_normal + vec3(slope.x, 0.0, slope.y) * Ripples * 0.25);
    float facing = max(dot(normal, view_direction), 0.0);
    vec3 water = mix(ShallowColor.rgb, DeepColor.rgb, facing);
    float sparkle = pow(max(dot(normal, normalize(view_direction + vec3(0.4, 0.8, 0.3))), 0.0), 80.0);
    float light = dot(color.rgb, vec3(0.333)) / max(dot(base_color.rgb, vec3(0.333)), 0.001);
    gl_FragColor = vec4(water * mix(0.35, 1.0, light) + sparkle, base_color.a);
}

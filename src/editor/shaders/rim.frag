// A glow along the edges, where the surface turns away from the camera.
uniform sampler2D Texture;
uniform vec4 RimColor = vec4(0.5, 0.8, 1.0, 1.0);
uniform float Width = 3.0;    // 0.5 to 8
uniform float Strength = 1.0; // 0 to 3

void main() {
    vec4 surface = texture2D(Texture, uv) * color;
    float edge = pow(1.0 - max(dot(world_normal, view_direction), 0.0), Width);
    gl_FragColor = vec4(surface.rgb + RimColor.rgb * edge * Strength, surface.a);
}

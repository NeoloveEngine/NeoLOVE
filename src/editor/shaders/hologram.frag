// Scan lines that climb through the world. Give the mesh a Tint with some
// transparency so that what is behind it shows through.
uniform vec4 GlowColor = vec4(0.2, 0.9, 1.0, 1.0);
uniform float LinesPerUnit = 12.0; // 1 to 40
uniform float Speed = 1.0;         // -5 to 5
uniform float Flicker = 0.1;       // 0 to 1

void main() {
    float line = 0.5 + 0.5 * sin((world_position.y - time * Speed * 0.2) * LinesPerUnit * 6.2832);
    float edge = pow(1.0 - max(dot(world_normal, view_direction), 0.0), 2.0);
    float flicker = 1.0 - Flicker * (0.5 + 0.5 * sin(time * 37.0) * sin(time * 23.0));
    float glow = (0.25 + 0.35 * line + edge) * flicker;
    gl_FragColor = vec4(GlowColor.rgb * glow, base_color.a * clamp(glow, 0.0, 1.0));
}

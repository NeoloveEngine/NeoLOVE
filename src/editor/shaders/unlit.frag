// The texture and colour as they are, without light.
uniform sampler2D Texture;
uniform float Brightness = 1.0; // 0 to 2

void main() {
    vec4 surface = texture2D(Texture, uv) * base_color;
    gl_FragColor = vec4(surface.rgb * Brightness, surface.a);
}

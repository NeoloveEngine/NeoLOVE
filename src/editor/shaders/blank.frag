// The colour of one pixel of the surface goes in gl_FragColor.
uniform sampler2D Texture;

void main() {
    gl_FragColor = texture2D(Texture, uv) * color;
}

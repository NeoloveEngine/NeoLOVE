// A periodic longitude keeps the wave continuous across the sphere's UV seam.
uniform float phaseOffset;
void main() {
    float longitude = uv.x * 6.2831853 + phaseOffset;
    float latitude = uv.y * 3.1415927;
    float phase = latitude * 11.0 + sin(longitude * 3.0 + latitude * 4.0) * 1.8
                  + sin(longitude * 5.0 - latitude * 3.0) * 0.65;
    float wave = sin(phase);
    vec3 ink = vec3(0.055, 0.09, 0.27);
    vec3 water = vec3(0.13, 0.78, 0.86);
    vec3 foam = vec3(0.93, 1.0, 0.88);
    vec3 pigment = mix(ink, water, 0.5 + 0.5 * wave);
    pigment = mix(pigment, foam, smoothstep(0.75, 0.99, wave));
    gl_FragColor = vec4(pigment * color.rgb, color.a);
}

# Shader Gallery

![Five shader samples rendered by NeoLOVE](preview.png)

Run these commands from the NeoLOVE repository root with a current build.

```sh
cargo run --release -- run examples/shader-gallery
cargo run --release -- editor examples/shader-gallery
```

During playback, press **1–5** to inspect PBR, Toon, Rim, Unlit or Tide. Press **0** to return to the gallery, **B** to toggle soft bloom and **Space** to pause or resume the waves. The controls are designed for the 1100 × 620 game window.

## Lighting

Warm key casts the directional shadows. Cool fill lights the shaded faces and Edge light separates the spheres from the backdrop. The colored point lights illuminate the stage. Select Twilight for contact occlusion. Deselect all entities for the scene's **Post Process** settings.

## Try a change

In the editor, select **01 PBR** and change **MeshRenderer3D → Surface Shader** to `toon`. Compare the result with **02 Toon**. Set it back to `pbr` and adjust **Fallback Roughness** to change the highlight.

**05 Tide** uses [a custom fragment shader](shaders/tide.frag). Edit the ink, water and foam colors, then restart the sample. The camera script animates the waves through the `phaseOffset` uniform, keeping the geometry stationary. Clear the **Shader** file field to try a built-in mode on that mesh.

[The scene](scene.neoscene) contains the camera, environment, spheres and stands. [The camera script](gallery.luau) handles the labels, camera transitions and wave animation at runtime. The editor shows the static scene until you press Play.

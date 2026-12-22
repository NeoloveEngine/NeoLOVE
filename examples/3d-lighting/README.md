# 3D lighting

A deterministic scene with floating PBR meshes, a directional light, a colored
point light, a spotlight, sky/ground ambient lighting, and a checkerboard
alpha-mask caster. Observe overlapping shadows on the receiving floor.

Run the example with `neolove run examples/3d-lighting`.

The software reference frame exercises all three light types and the cutout
silhouette. To compare it with a built Vulkan engine:

```sh
neolove validate-3d examples/3d-lighting --backend vulkan --width 640 --height 360 --baseline examples/3d-lighting/baseline/software-640x360.png
```

Use `--backend software` for the deterministic same-backend comparison.

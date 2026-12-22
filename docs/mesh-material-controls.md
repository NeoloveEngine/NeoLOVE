# MeshRenderer3D material controls

## Built-in 3D surface shaders

Select an entity with **MeshRenderer3D** and choose **Surface Shader** in the
inspector. The setting applies to every material slot on that renderer. Leave
the separate **Shader** asset empty when using a built-in mode.

| Mode | Appearance |
| --- | --- |
| `pbr` | Default physically based lighting with roughness and metallic response |
| `toon` | Four lighting bands that retain the base texture |
| `rim` | A view-dependent highlight along grazing edges |
| `unlit` | Base color and texture without light, shadows or ambient occlusion |

All four modes retain renderer tint, material alpha, emission and scene fog.
They work in the software Scene View without a custom shader file.
To switch a renderer from Luau, assign `renderer.surface_shader = "toon"`.
An unknown mode falls back to `pbr`.

Scene View and games use the same precedence:

1. `materials` provides per-slot reusable material overrides. If the list is empty,
   `material` supplies the first-slot override.
2. Slots without overrides retain the mesh's imported materials.
3. A mesh with no assigned or imported material uses the component's `metallic`,
   `roughness`, and `normal_texture` settings. The inspector labels these **Fallback**.

Fallback metallic and roughness range from 0 to 1 (defaults 0 and 1). The normal
map uses UV0 and tangent-space normals. Inline materials are cached, and changes
made by scripts or the inspector take effect on subsequent frames. Assigned or
imported material settings are edited on the material itself.

`color` remains a renderer tint. `texture` overrides the base-color texture;
without an authored material it retains texture transparency. To choose explicit
opaque, cutout, or blended behavior, assign a material and set its `alpha_mode`.

These rules apply to the normal runtime update, the static-mesh runtime fast
path, and the visual editor. Software and Vulkan consume the resulting material
handles through their existing PBR rendering paths.

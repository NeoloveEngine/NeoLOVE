# MeshRenderer3D material controls

## Built-in 3D surface shaders

Select an entity with **MeshRenderer3D** and click **Shader** in the Inspector.
The list has every shader file in the project, **New shader** entries that create a
file for you to change, and the four built-in looks below. The built-in looks are
only a starting point: [Write your own shader](manual/recipe-shaders.md) shows how to make any other.

| Mode | Appearance |
| --- | --- |
| `pbr` | Default physically based lighting with roughness and metallic response |
| `toon` | Four lighting bands that retain the base texture |
| `rim` | A view-dependent highlight along grazing edges |
| `unlit` | Base color and texture without light, shadows or ambient occlusion |

All four looks keep the tint, material alpha, emission and scene fog, and apply
to every material slot of the renderer. In code, a look is the `surface_shader` field
and a shader file is the `shader` field. `shader` wins when both are set. An
unknown look falls back to `pbr`.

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

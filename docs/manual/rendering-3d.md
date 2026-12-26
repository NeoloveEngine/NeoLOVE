<!-- page: rendering-3d | 3D Rendering, Animation, and Particles -->
# 3D Rendering, Animation, and Particles

3D entities reuse `x` and `y`, add `position_z`, and use XYZ Euler degrees in
`rotation_x`, `rotation_y`, and `rotation_z`. Per-axis scale is stored in
`scale_x`, `scale_y`, and `scale_z`. These fields are independent from the
legacy 2D `rotation`, uniform `scale`, and draw-order `z` fields.

`entity:getLookVector()`, `entity:lookAt(target)` and `entity:getPose()` save
you the trigonometry. See [Pose and Vec3](pose.md).

## Cameras, lights, and mesh renderers

Each component has its own page: [Camera3D](component-camera3d.md),
[Light3D](component-light3d.md), [MeshRenderer3D](component-meshrenderer3d.md),
[Visibility3D](component-visibility3d.md) and [RenderLayer3D](component-renderlayer3d.md).

### Mixing 3D scenes and screen-space UI

Create a 2D entity hierarchy in a 3D project and add **ScreenSpace** to
its root. Descendant rectangles, sprites, labels, buttons and other 2D
drawables use logical window pixels regardless of the 2D camera. The
hierarchy draws above the scene and bypasses full-frame lighting and
post-processing. Widgets use the matching screen coordinates for input.
Use EntityScaler to anchor a HUD to the window.

In a 3D project's editor, switch to **UI Layout** beside Scene View.
Use **Add UI** to create a screen-space root, panel, text label, button, or
image. A new HUD root fills the project window using EntityScaler. The
canvas previews the authored UI at the project window's dimensions, and
you can move, resize, rotate, select, and frame elements with the same 2D
tools used in 2D projects. The Inspector exposes 2D transforms for HUD
entities even in a 3D scene. Switch to Scene View or Game View for the
combined result.

::: tabs
== Luau
```luau
local hud = ecs.newEntity("HUD", ecs.root, 16, 16)
hud:AddComponent(core.ScreenSpace)
local buttonEntity = ecs.newEntity("Play", hud, 0, 0)
buttonEntity.size_x, buttonEntity.size_y = 120, 42
local button = buttonEntity:AddComponent(core.Button)
button.text = "Play"
```

== Python
```python
from neolove import core, ecs

hud = ecs.newEntity("HUD", ecs.root, 16, 16)
hud.AddComponent(core.ScreenSpace)
button_entity = ecs.newEntity("Play", hud, 0, 0)
button_entity.size_x, button_entity.size_y = 120, 42
button = button_entity.AddComponent(core.Button)
button.text = "Play"
```

== C#
```csharp
var hud = game.Ecs.NewEntity("HUD", game.Ecs.Root, 16, 16);
hud.AddComponent(game.Core.ScreenSpace);
var buttonEntity = game.Ecs.NewEntity("Play", hud, 0, 0);
buttonEntity.SizeX = 120;
buttonEntity.SizeY = 42;
var button = buttonEntity.AddComponent(game.Core.Button);
button.Text = "Play";
```

== JavaScript
```javascript
const hud = ecs.newEntity("HUD", ecs.root, 16, 16);
hud.AddComponent(core.ScreenSpace);
const buttonEntity = ecs.newEntity("Play", hud, 0, 0);
buttonEntity.size_x = 120;
buttonEntity.size_y = 42;
const button = buttonEntity.AddComponent(core.Button);
button.text = "Play";
```

== TypeScript
```typescript
const hud = ecs.newEntity("HUD", ecs.root, 16, 16);
hud.AddComponent(core.ScreenSpace);
const buttonEntity = ecs.newEntity("Play", hud, 0, 0);
buttonEntity.size_x = 120;
buttonEntity.size_y = 42;
const button = buttonEntity.AddComponent(core.Button);
button.text = "Play";
```
:::

`camera:worldToScreen({x, y, z})` returns logical pixel x/y, forward
camera depth z in world units, and a visible boolean. It returns nil for
points behind a perspective camera. `camera:screenToWorld({x, y, z})`
converts those coordinates back to world space. Use these with a
ScreenSpace hierarchy for floating health bars, target markers, and menus
that select world positions. Both perspective and orthographic cameras
are supported. `Viewport2D` can also embed a separate scene inside a
2D interface.

### Constructive solid geometry

Select a closed primitive or static imported mesh in **MeshRenderer3D**.
Set **CSG Operation** to Union, Difference, or Intersection, select
**Brush Shape**, then adjust its local position, Euler rotation, and
positive scale. Difference cuts away the brush volume. The editor and
runtime cache the generated mesh. Set a Collider3D to mesh with no
separate mesh source to use the generated geometry for collisions.

Scripts can combine arbitrary closed, consistently wound static triangle
meshes, including previous boolean results.

::: tabs
== Luau
```luau
local block = assets.primitiveMesh("cube", {size_x = 3, size_y = 2, size_z = 1})
local cutter = assets.primitiveMesh("cylinder")
local result = assets.booleanMesh(block, cutter, "difference", {
    rotation = {x = 90, y = 0, z = 0},
    scale = {x = 1, y = 2, z = 1},
})
renderer.primitive = "none"
renderer.mesh = result
```

== Python
```python
from neolove import assets

block = assets.primitiveMesh("cube", {"size_x": 3, "size_y": 2, "size_z": 1})
cutter = assets.primitiveMesh("cylinder")
result = assets.booleanMesh(block, cutter, "difference", {
    "rotation": {"x": 90, "y": 0, "z": 0},
    "scale": {"x": 1, "y": 2, "z": 1},
})
renderer.primitive = "none"
renderer.mesh = result
```

== C#
```csharp
var block = game.Assets.PrimitiveMesh("cube", new PrimitiveMeshOptions { SizeX = 3, SizeY = 2, SizeZ = 1 });
var cutter = game.Assets.PrimitiveMesh("cylinder");
var result = game.Assets.BooleanMesh(block, cutter, "difference", new CsgTransform
{
    Rotation = new Vec3(90, 0, 0),
    Scale = new Vec3(1, 2, 1),
});
renderer.Primitive = "none";
renderer.Mesh = result;
```

== JavaScript
```javascript
const block = assets.primitiveMesh("cube", { size_x: 3, size_y: 2, size_z: 1 });
const cutter = assets.primitiveMesh("cylinder");
const result = assets.booleanMesh(block, cutter, "difference", {
    rotation: { x: 90, y: 0, z: 0 },
    scale: { x: 1, y: 2, z: 1 },
});
renderer.primitive = "none";
renderer.mesh = result;
```

== TypeScript
```typescript
const block = assets.primitiveMesh("cube", { size_x: 3, size_y: 2, size_z: 1 });
const cutter = assets.primitiveMesh("cylinder");
const result = assets.booleanMesh(block, cutter, "difference", {
    rotation: { x: 90, y: 0, z: 0 },
    scale: { x: 1, y: 2, z: 1 },
});
renderer.primitive = "none";
renderer.mesh = result;
```
:::

The result is a new MeshHandle in the first operand's local coordinates,
with source UVs and materials retained on surviving surfaces. CSG is a
static modeling tool for closed solids. Open surfaces, self-intersecting
geometry, skinned meshes, extreme coordinate scales, and dense brushes
are outside its supported modeling range.

Shadow maps are shared across directional, spot, and point lights on native
Vulkan and the software renderer used by ordinary Web meshes. The primary
perspective directional light receives four nested camera-stabilized views,
with smooth transitions on their edges. Other directional lights and spotlights
use one view each, and point lights have six overlapping cube faces.
The renderer allocates up to twelve views, prioritizing directional and spot
lights before complete six-face point lights. Vulkan uses 1024×1024 atlas tiles
and software uses 512×512 maps. Opaque and alpha-mask materials cast shadows,
including camera-offscreen casters and supported GPU-skinned meshes.
These authoring fields are live:
::: tabs
== Luau
```luau
light.casts_shadows = true
light.shadow_bias = 0.0005
renderer.casts_shadows = true
renderer.receives_shadows = true
```

== Python
```python
import math
import neolove as neo
from neolove import *

light.casts_shadows = True
light.shadow_bias = 0.0005
renderer.casts_shadows = True
renderer.receives_shadows = True
```

== C#
```csharp
light.casts_shadows = true;
light.shadow_bias = 0.0005;
renderer.casts_shadows = true;
renderer.receives_shadows = true;
```

== JavaScript
```javascript
light.casts_shadows = true;
light.shadow_bias = 0.0005;
renderer.casts_shadows = true;
renderer.receives_shadows = true;
```

== TypeScript
```typescript
light.casts_shadows = true;
light.shadow_bias = 0.0005;
renderer.casts_shadows = true;
renderer.receives_shadows = true;
```
:::

- `shadow_bias` controls the depth comparison offset (0–0.1, default 0.0005).
  Raise it slightly if a lit surface develops self-shadowing artifacts.
- `shadow_distance` controls directional coverage in world units (1–10000,
  default 100), capped by the active camera far clip.
- `shadow_strength` controls the shadow opacity (0–1, default 1).
- `shadow_softness` controls the filter radius (0–3, default 1). Zero uses a
  single depth comparison.

Vulkan reuses the atlas when its projections, caster geometry, transforms and
cutout textures are unchanged. Built-in PBR surfaces receive shadows. Custom
fragment shaders continue to receive their projected vertex lighting. The
Scene View shadow-frustum overlay draws the actual allocated shadow views.

For independent ambient fill lighting, set Environment3D's `ambient_sky`,
`ambient_ground`, and `ambient_intensity` fields. Sky and ground colors blend
by the world-space surface/reflection direction in linear light. The component
defaults to intensity zero, and the editor's Add Environment action starts
with 0.35. The same controls are available to code-only scenes:

::: tabs
== Luau
```luau
environment3d.setAmbient(Color4(190, 210, 255), Color4(130, 110, 90), 0.35)
-- environment3d.clearAmbient()
```

== Python
```python
from neolove import *

environment3d.setAmbient(Color4(190, 210, 255), Color4(130, 110, 90), 0.35)
# environment3d.clearAmbient()
```

== C#
```csharp
game.Environment3D.SetAmbient(new Color4Value(190, 210, 255, 255), new Color4Value(130, 110, 90, 255), 0.35);
// game.Environment3D.ClearAmbient();
```

== JavaScript
```javascript
environment3d.setAmbient(Color4(190, 210, 255), Color4(130, 110, 90), 0.35);
// environment3d.clearAmbient();
```

== TypeScript
```typescript
environment3d.setAmbient(Color4(190, 210, 255), Color4(130, 110, 90), 0.35);
// environment3d.clearAmbient();
```
:::

`core.MeshRenderer3D` accepts a `MeshHandle`, `mesh_path`, base texture, tint,
custom mesh shader, reusable `material`/`materials` overrides, and
`double_sided` rendering. An imported `mesh_path` takes
precedence over its generic primitive controls. glTF/GLB base-color images are
resolved from external relative URIs, embedded data URIs, and GLB buffer views,
then selected per material/submesh automatically. An explicit `texture` handle
overrides those imported base images for the complete mesh:

::: tabs
== Luau
```luau
local model = ecs.newEntity("Model", ecs.root, 0, 0)
local renderer = model:AddComponent(core.MeshRenderer3D)
renderer.primitive = "sphere" -- cube, sphere, plane, quad, cylinder, capsule, cone
renderer.primitive_radius = 0.75
renderer.primitive_segments = 32
renderer.primitive_rings = 16
```

== Python
```python
import math
import neolove as neo
from neolove import *

model = ecs.newEntity("Model", ecs.root, 0, 0)
renderer = model.AddComponent(core.MeshRenderer3D)
renderer.primitive = "sphere"
renderer.primitive_radius = 0.75
renderer.primitive_segments = 32
renderer.primitive_rings = 16
```

== C#
```csharp
dynamic model = ecs.newEntity("Model", ecs.root, 0, 0);
dynamic renderer = model.AddComponent(core.MeshRenderer3D);
renderer.primitive = "sphere";
renderer.primitive_radius = 0.75;
renderer.primitive_segments = 32;
renderer.primitive_rings = 16;
```

== JavaScript
```javascript
let model = ecs.newEntity("Model", ecs.root, 0, 0);
let renderer = model.AddComponent(core.MeshRenderer3D);
renderer.primitive = "sphere";
renderer.primitive_radius = 0.75;
renderer.primitive_segments = 32;
renderer.primitive_rings = 16;
```

== TypeScript
```typescript
let model = ecs.newEntity("Model", ecs.root, 0, 0);
let renderer = model.AddComponent(core.MeshRenderer3D);
renderer.primitive = "sphere";
renderer.primitive_radius = 0.75;
renderer.primitive_segments = 32;
renderer.primitive_rings = 16;
```
:::

New visual-editor mesh components default to a cube. A component created
directly with `AddComponent` defaults to `primitive = "none"` so the established
`renderer.mesh = assets.loadMesh(...)` script pattern remains an explicit
manual mesh and is not replaced on its first update.

Scripts can obtain the same cached geometry with
`assets.primitiveMesh(kind, options)`. Options include uniform/axis sizes,
radius, height, segments, and rings. Sizes must be positive; segments are
bounded to `3..1024`, rings to `1..512`, spheres require at least two rings,
and capsule height must be at least twice its radius.

## Built-in 3D surface shaders

Select an entity with **MeshRenderer3D** and click **Shader** in the Inspector.
The list has every shader file in the project, **New shader** entries that create a
file for you to change, and the four built-in looks below. The built-in looks are
only a starting point: [Write your own shader](recipe-shaders.md) shows how to make any other.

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

## Custom 3D material shaders

Choose a shader file in the Inspector, or assign any fragment `ShaderHandle` to
`MeshRenderer3D.shader`. The [tutorial](recipe-shaders.md) explains how to write one,
and [Portable fragment contract](shaders.md#portable-fragment-contract) lists what
it can read: position, normal, view direction, light, time and more. The explicit
`load3DFragment` and `from3DFragmentSource` names are aliases of the shared
fragment constructors, so materials and 2D drawables use one uniform API and
pipeline cache:

::: tabs
== Luau
```luau
local model = ecs.newEntity("Shader model", ecs.root, 0, 0)
local renderer = model:AddComponent(core.MeshRenderer3D)
renderer.mesh = assets.loadMesh("assets/model.glb")
renderer.texture = assets.loadImage("assets/model_albedo.png")

if shaders.supports3DShaders() then
    local material = shaders.load3DFragment("shaders/rim.frag")
    material:setUniformColor("Tint", Color4(160, 210, 255))
    material:setUniform1f("Pulse", 0.35)
    renderer.shader = material
else
    print("This native build uses the software-only shader fallback")
end

app.setAntiAliasing("high")
```

== Python
```python
import math
import neolove as neo
from neolove import *

model = ecs.newEntity("Shader model", ecs.root, 0, 0)
renderer = model.AddComponent(core.MeshRenderer3D)
renderer.mesh = assets.loadMesh("assets/model.glb")
renderer.texture = assets.loadImage("assets/model_albedo.png")
if bool(shaders.supports3DShaders()):
    material = shaders.load3DFragment("shaders/rim.frag")
    material.setUniformColor("Tint", Color4(160, 210, 255))
    material.setUniform1f("Pulse", 0.35)
    renderer.shader = material

else:
    print("This native build uses the software-only shader fallback")
app.setAntiAliasing("high")
```

== C#
```csharp
dynamic model = ecs.newEntity("Shader model", ecs.root, 0, 0);
dynamic renderer = model.AddComponent(core.MeshRenderer3D);
renderer.mesh = assets.loadMesh("assets/model.glb");
renderer.texture = assets.loadImage("assets/model_albedo.png");
if (Engine.Truth(shaders.supports3DShaders())) {
    dynamic material = shaders.load3DFragment("shaders/rim.frag");
    material.setUniformColor("Tint", Color4(160, 210, 255));
    material.setUniform1f("Pulse", 0.35);
    renderer.shader = material;
}
else {
    print("This native build uses the software-only shader fallback");
}
app.setAntiAliasing("high");
```

== JavaScript
```javascript
let model = ecs.newEntity("Shader model", ecs.root, 0, 0);
let renderer = model.AddComponent(core.MeshRenderer3D);
renderer.mesh = assets.loadMesh("assets/model.glb");
renderer.texture = assets.loadImage("assets/model_albedo.png");
if (neolove.truth(shaders.supports3DShaders())) {
    let material = shaders.load3DFragment("shaders/rim.frag");
    material.setUniformColor("Tint", Color4(160, 210, 255));
    material.setUniform1f("Pulse", 0.35);
    renderer.shader = material;
}
else {
    print("This native build uses the software-only shader fallback");
}
app.setAntiAliasing("high");
```

== TypeScript
```typescript
let model = ecs.newEntity("Shader model", ecs.root, 0, 0);
let renderer = model.AddComponent(core.MeshRenderer3D);
renderer.mesh = assets.loadMesh("assets/model.glb");
renderer.texture = assets.loadImage("assets/model_albedo.png");
if (neolove.truth(shaders.supports3DShaders())) {
    let material = shaders.load3DFragment("shaders/rim.frag");
    material.setUniformColor("Tint", Color4(160, 210, 255));
    material.setUniform1f("Pulse", 0.35);
    renderer.shader = material;
}
else {
    print("This native build uses the software-only shader fallback");
}
app.setAntiAliasing("high");
```
:::

The sibling [`3d-shaders-aa`](../../../samples/3d-shaders-aa) sample is a runnable
version with a procedural material, capability fallback, live uniforms, and
keys `1`/`2`/`3` for the three AA modes.

When `texture` and an imported base-color image are both absent, the built-in
`Texture` sampler receives opaque white. Vulkan and the ordinary Web/software
path select imported base images per submesh. The custom WebGL shader bridge
currently uses only the explicit component texture.
Mesh UVs are perspective-correct and the supplied `color` includes current CPU
diffuse lighting, so a fragment shader can preserve it by multiplying its base
sample by `color`. See [Portable fragment contract](shaders.md#portable-fragment-contract)
for the complete input, declaration, uniform-limit, and GLSL rules.

| Backend | 3D shader behavior |
| --- | --- |
| Vulkan-feature desktop | Fragment programs compile lazily, use the existing depth-tested mesh pipeline, and inherit the selected device MSAA sample count. |
| Web export | Portable fragments are normalized for WebGL 1. Projected depth is tested within each mesh command; separate WebGL mesh commands are composited in submission order and do not share depth with software-rendered meshes. |
| Native software-only/fallback | Scene View and native software builds run the portable fragment subset. Custom triangles test opaque depth and blend back to front. Unsupported operations return an error. |

The current programmable stage is fragment-only. Mesh projection and lighting
are prepared before submission, and stored custom vertex sources do not replace
that stage. Use entity transforms, mesh editing, skinning, or particles to
change geometry; use the shader for material/color/texture/depth effects.
Light in `color` is computed per vertex. Custom-shader meshes cast shadows but do not
receive them, and get no fog or reflections.

## 3D antialiasing

`app.setAntiAliasing("off" | "standard" | "high")` applies to meshes,
3D particles, and custom mesh shaders as well as existing 2D drawing. Vulkan
uses supported multisampling, ordinary web meshes use the software 3D path,
and custom web shaders select an antialiased/supersampled WebGL surface. The
software 3D filter uses luminance and depth discontinuities after opaque meshes
and transparent particle billboards, then the normal 2D stream draws on top;
it therefore cannot soften UI overlays. See the backend quality table under
[Anti-aliasing](rendering.md#anti-aliasing).

## Imported and live-edited meshes

`assets.loadMesh` supports OBJ, glTF 2.0 (`.gltf`), binary glTF (`.glb`), and
ASCII/binary FBX geometry. `assets.newMesh(vertices, indices?)` creates a mesh
from one-based Luau tables. `assets.unloadMesh(path)` removes a mesh from the cache;
handles that scripts or components already hold keep working. Mesh handles are
shared, revisioned assets:

::: tabs
== Luau
```luau
local mesh = assets.loadMesh("assets/terrain.glb")
mesh:setPosition(1, -1, 0.5, 0, true)
mesh:setMaterialColor(1, Color4(255, 180, 120))
mesh:setMaterialPbr(1, 0.2, 0.65)
mesh:setMaterialTexture(1, "base_color", assets.loadImage("assets/albedo.png"))
mesh:setMaterialTexture(1, "normal", assets.loadImage("assets/normal.png"))
mesh:setMaterialTexture(1, "metallic_roughness", assets.loadImage("assets/orm.png"))
mesh:setMaterialEmissive(1, Color4(20, 5, 0))
mesh:setMaterialAlpha(1, "mask", 0.5)
renderer.mesh = mesh
```

== Python
```python
import math
import neolove as neo
from neolove import *

mesh = assets.loadMesh("assets/terrain.glb")
mesh.setPosition(1, -(1), 0.5, 0, True)
mesh.setMaterialColor(1, Color4(255, 180, 120))
mesh.setMaterialPbr(1, 0.2, 0.65)
mesh.setMaterialTexture(1, "base_color", assets.loadImage("assets/albedo.png"))
mesh.setMaterialTexture(1, "normal", assets.loadImage("assets/normal.png"))
mesh.setMaterialTexture(1, "metallic_roughness", assets.loadImage("assets/orm.png"))
mesh.setMaterialEmissive(1, Color4(20, 5, 0))
mesh.setMaterialAlpha(1, "mask", 0.5)
renderer.mesh = mesh
```

== C#
```csharp
dynamic mesh = assets.loadMesh("assets/terrain.glb");
mesh.setPosition(1, -(1), 0.5, 0, true);
mesh.setMaterialColor(1, Color4(255, 180, 120));
mesh.setMaterialPbr(1, 0.2, 0.65);
mesh.setMaterialTexture(1, "base_color", assets.loadImage("assets/albedo.png"));
mesh.setMaterialTexture(1, "normal", assets.loadImage("assets/normal.png"));
mesh.setMaterialTexture(1, "metallic_roughness", assets.loadImage("assets/orm.png"));
mesh.setMaterialEmissive(1, Color4(20, 5, 0));
mesh.setMaterialAlpha(1, "mask", 0.5);
renderer.mesh = mesh;
```

== JavaScript
```javascript
let mesh = assets.loadMesh("assets/terrain.glb");
mesh.setPosition(1, -(1), 0.5, 0, true);
mesh.setMaterialColor(1, Color4(255, 180, 120));
mesh.setMaterialPbr(1, 0.2, 0.65);
mesh.setMaterialTexture(1, "base_color", assets.loadImage("assets/albedo.png"));
mesh.setMaterialTexture(1, "normal", assets.loadImage("assets/normal.png"));
mesh.setMaterialTexture(1, "metallic_roughness", assets.loadImage("assets/orm.png"));
mesh.setMaterialEmissive(1, Color4(20, 5, 0));
mesh.setMaterialAlpha(1, "mask", 0.5);
renderer.mesh = mesh;
```

== TypeScript
```typescript
let mesh = assets.loadMesh("assets/terrain.glb");
mesh.setPosition(1, -(1), 0.5, 0, true);
mesh.setMaterialColor(1, Color4(255, 180, 120));
mesh.setMaterialPbr(1, 0.2, 0.65);
mesh.setMaterialTexture(1, "base_color", assets.loadImage("assets/albedo.png"));
mesh.setMaterialTexture(1, "normal", assets.loadImage("assets/normal.png"));
mesh.setMaterialTexture(1, "metallic_roughness", assets.loadImage("assets/orm.png"));
mesh.setMaterialEmissive(1, Color4(20, 5, 0));
mesh.setMaterialAlpha(1, "mask", 0.5);
renderer.mesh = mesh;
```
:::

`getVertex`, `setVertex`, `getIndex`, `setIndex`, `replaceGeometry`, and
`recomputeNormals` update geometry atomically. A failed validation leaves the
previous snapshot intact. Mesh colliders and every renderer using the identity
observe successful revisions. Image handles are revisioned too, so editing the
assigned texture in a script is visible without replacing it.

For glTF/GLB assets, base-color, metallic/roughness, normal, and emissive image
dependencies are decoded once per glTF image and retained by the mesh handle.
OBJ `mtllib`/`usemtl` imports common MTL factors and maps; ASCII and binary FBX
imports common factors, external texture/video links, and ByPolygon/AllSame
material slots. Path-based import is required to resolve external files. The
default Vulkan and software/ordinary Web paths evaluate these bindings with
tangent-space normal mapping and direct-light metallic/roughness PBR shading.
`setMaterialTexture` accepts a live `ImageHandle`, a source-metadata string, or
`nil`; strings do not perform file I/O, so use `assets.loadImage(...)` for a
rendered runtime map. Custom shader paths remain author-controlled, and custom
WebGL currently receives only the explicit component texture.

## Reusable 3D materials

`Material3DHandle` separates appearance from geometry. Bind one handle to
`renderer.material` for slot 1, or populate `renderer.materials` by one-based
submesh material slot. A missing slot falls back to the material imported with
the mesh. Successful setters commit an atomic revision that all bound
renderers observe on the following frame:

::: tabs
== Luau
```luau
local material = assets.newMaterial3D({
    name = "Painted metal",
    color = Color4(80, 130, 210),
    metallic = 0.75,
    roughness = 0.28,
    normal_texture = assets.loadImage("assets/paint-normal.png"),
    metallic_roughness_texture = assets.loadImage("assets/paint-orm.png"),
})
renderer.mesh = assets.primitiveMesh("sphere")
renderer.material = material

material:setColor(Color4(210, 70, 45))
material:setPbr(0.65, 0.4)
material:setTexture("emissive", assets.loadImage("assets/emission.png"))
material:setEmissive(Color4(30, 8, 2))
```

== Python
```python
import math
import neolove as neo
from neolove import *

material = assets.newMaterial3D({"name": "Painted metal", "color": Color4(80, 130, 210), "metallic": 0.75, "roughness": 0.28, "normal_texture": assets.loadImage("assets/paint-normal.png"), "metallic_roughness_texture": assets.loadImage("assets/paint-orm.png")})
renderer.mesh = assets.primitiveMesh("sphere")
renderer.material = material
material.setColor(Color4(210, 70, 45))
material.setPbr(0.65, 0.4)
material.setTexture("emissive", assets.loadImage("assets/emission.png"))
material.setEmissive(Color4(30, 8, 2))
```

== C#
```csharp
dynamic material = assets.newMaterial3D(Engine.Table(("name", "Painted metal"), ("color", Color4(80, 130, 210)), ("metallic", 0.75), ("roughness", 0.28), ("normal_texture", assets.loadImage("assets/paint-normal.png")), ("metallic_roughness_texture", assets.loadImage("assets/paint-orm.png"))));
renderer.mesh = assets.primitiveMesh("sphere");
renderer.material = material;
material.setColor(Color4(210, 70, 45));
material.setPbr(0.65, 0.4);
material.setTexture("emissive", assets.loadImage("assets/emission.png"));
material.setEmissive(Color4(30, 8, 2));
```

== JavaScript
```javascript
let material = assets.newMaterial3D({"name": "Painted metal", "color": Color4(80, 130, 210), "metallic": 0.75, "roughness": 0.28, "normal_texture": assets.loadImage("assets/paint-normal.png"), "metallic_roughness_texture": assets.loadImage("assets/paint-orm.png")});
renderer.mesh = assets.primitiveMesh("sphere");
renderer.material = material;
material.setColor(Color4(210, 70, 45));
material.setPbr(0.65, 0.4);
material.setTexture("emissive", assets.loadImage("assets/emission.png"));
material.setEmissive(Color4(30, 8, 2));
```

== TypeScript
```typescript
let material = assets.newMaterial3D({"name": "Painted metal", "color": Color4(80, 130, 210), "metallic": 0.75, "roughness": 0.28, "normal_texture": assets.loadImage("assets/paint-normal.png"), "metallic_roughness_texture": assets.loadImage("assets/paint-orm.png")});
renderer.mesh = assets.primitiveMesh("sphere");
renderer.material = material;
material.setColor(Color4(210, 70, 45));
material.setPbr(0.65, 0.4);
material.setTexture("emissive", assets.loadImage("assets/emission.png"));
material.setEmissive(Color4(30, 8, 2));
```
:::

`setAlpha`, `setDoubleSided`, `revision`, `identity`, and `get` complete the
live API. `assets.saveMaterial3D(material, path)` writes version 1 JSON with a
`.neomaterial` extension. `assets.loadMaterial3D(path)` caches the handle and
loads texture sources relative to the material file; `loadMaterial`,
`saveMaterial`, and `newMaterial` are concise aliases. A runtime-only image has
no durable source, so export it and bind its path before saving. The scene
editor's MeshRenderer3D inspector includes a Material asset picker and exports
the selected handle assignment. In a 3D project, **Project → New 3D Material**
creates the same versioned contract, and double-clicking a `.neomaterial` opens
its dedicated PBR editor. The editor exposes base RGBA, metallic, roughness,
emissive RGB, alpha mode/cutoff, double-sided state, and base/normal/ORM/
emissive texture sources with UV-set indices. Slot labels make the runtime's
sRGB (base/emissive) versus linear (normal/ORM) interpretation explicit. Its
sphere preview is rendered by the real software PBR rasterizer after passing
through the runtime material loader; the last valid preview remains visible if
an in-progress edit becomes invalid. The same validation blocks a save and
reports corrupt JSON, unsupported values, or the resolved missing texture path.

### The built-in grid material

`assets.loadMaterial3D("builtin:grid")` returns a light-grey material with a
procedural world-space grid: 1-unit cells with a stronger line every 4 cells.
The grid is computed from each surface's world position, so cells stay the
same size however a part is scaled, and lines fade out with distance instead of
shimmering. The grid turns with the part: a rotated block keeps lines parallel
to its edges, measured from the part's origin. It needs no file. New 3D scenes start with a 64 x 1 x 64
**Baseplate** that uses it (its top face is the y = 0 ground). Parts inserted
from the Scene View's right-click menu use it, and so does adding a
`MeshRenderer3D` in the editor. The Material picker lists it first; pick any
other material to replace it.

To make a grid material of your own, add a `grid` object to a `.neomaterial`
file. `cell_size` is in world units, and `line_strength` (0 to 1) sets how much
the lines darken the base colour:

```json
{ "version": 1, "name": "Blue grid", "base_color": [0.3, 0.5, 0.9, 1.0],
  "grid": { "cell_size": 0.5, "line_strength": 0.35 } }
```

Saving a copy of the built-in grid with `assets.saveMaterial3D` writes this
field for you.

### Box-mapped textures

A texture normally follows the mesh's own UVs, so stretching a part stretches
its texture. Add `box_mapping` to a `.neomaterial` to project the texture from
the part's scaled size instead: each face takes the texture along its dominant
axis, and `tile` is the world size of one repeat. A 4 x 1 x 2 part with
`"tile": [2, 2]` shows two repeats along its length, and stretching it adds
repeats rather than stretching them. Both renderers support it.

```json
{ "version": 1, "name": "Bricks", "base_color_texture": "color.jpg",
  "box_mapping": { "tile": [2.5, 2.5] } }
```

### The material picker

The material swatch on the tool strip opens the material picker, which lists the
materials of the project. Click one to apply it to the selected parts.

**Get more…** is there if a plugin has a window for materials, such as
[Get Assets](get-assets.md), and opens it. If parts are selected, the material that you download there is applied to them. Its folder has the
color, normal and roughness/AO textures, and a `.neomaterial` with box mapping that is as
large as the scanned surface was.

### Coming from Roblox Studio

The 3D editor borrows Roblox Studio's building controls: dragging parts onto
surfaces, R and T to turn them, snap steps and anchoring. You can turn the
tool strip off in **Settings → Scene View**.

- **Tool strip.** The slim bar under the toolbar holds, from left to right:
  - the tool switch: Select, Move, Scale, Rotate and Transform. Only the
    active tool shows its name; hover the others for theirs.
  - the snap chip: the grid button turns snapping on and off, followed by the
    move step (units) and the turn step (degrees).
  - Local/World handles and surface snap.
  - a sun and a new script.
  - swatches showing the selected part's material and colour (click either
    to change it), then Group, Lock and Anchor.
  - **Edit mesh**, then **Play** and Settings at the right.
- **Parts.** Right-click the Scene View and pick a shape to insert a part
  where you clicked; a Block is 4 x 1 x 2. Its edges land on grid lines when
  snapping is on. **Simple Plane** is a single flat quad (two triangles);
  **Plane** is a subdivided grid you can deform. Anchor removes or adds a
  `Rigidbody3D`: anchored parts stay put, unanchored parts fall.
- **Select tool dragging.** Drag a part and it slides over whatever is under
  the cursor and rests on top of it, its edges snapping to the grid. A soft
  shadow in the part's shape sits on the surface below it while you move it,
  spreading out as the part rises. While
  dragging, **R** turns it 90° and **T** tilts it towards you. Hold **Shift**
  to ignore snapping; hold **Ctrl** as you start the drag to drag a copy. A
  key card in the corner lists these while you drag (**F1** hides it).
- **Outlines.** The selection gets a thick orange outline and whatever is
  under the cursor a white one, so you can see what a click will pick. Hold
  **Ctrl** to see the technical layer: pivots and the hitboxes (colliders) of
  selected parts. Colliders with no visible mesh always show. A shown
  collider is green (triggers orange) and never gets the selection outline,
  which stays on the mesh.
- **Clicking and dragging.** A click only selects; a part starts moving once
  the cursor travels a few pixels. Dragged parts glide to the cursor and
  through snap steps in a few milliseconds and land exactly on the snapped
  value. Turn this off in **Settings → Scene View → Smooth dragging**.
- **Move, Scale and Rotate.** The amount appears in the top-left while you drag
  (`Move: +4.00`, `Scale: +2.00`, `Rotate: +45.0°`). The Scale tool has a handle at
  both ends of each axis. Each one moves its own face, which stays under the
  cursor, and leaves the opposite face in place; hold **Ctrl** to scale the whole
  part uniformly. **Shift** ignores snapping on every handle.
- **Shortcuts.** 1 to 4 (or Ctrl+1 to Ctrl+4) pick the Select, Move, Scale
  and Rotate tools, and 5 the Transform tool. **Ctrl+R** turns the selection 90° about the vertical axis, **Ctrl+T**
  tilts it, and **Ctrl+L** switches between local and world handles. **F5**
  plays and **Shift+F5** stops. **Settings → Keyboard & Mouse** lists every
  shortcut and is searchable.
- **Camera.** Hold the right mouse button and use WASD to fly, Q and E to go
  down and up relative to the view (looking down, E moves towards the
  horizon rather than straight up), and the wheel (while holding the right button) to change
  speed. The camera stays free while you drag a part, a handle or a mesh
  face: WASD and QE fly without the right button, the right button looks
  around, the middle button pans, and the wheel dollies. The dragged part
  keeps following the cursor. Shift slows the camera for precise framing; switch that off in
  **Settings → Camera** to make Shift speed it up instead.
- **Status bar.** In 3D scenes it shows the tool, the selection count, the
  number of parts, the camera position and the snap steps.
- Scripts use NeoLOVE's own Luau API (`ecs`, `core`, entities and components)
  rather than Roblox's `Instance` and services.

### Editing part meshes

**Edit mesh** on the tool strip (or **Ctrl+E** with a part selected) edits the
part's faces and vertices in the Scene view, much like ProBuilder. A bar at the
top shows what you're editing and the tools. A card at the bottom always says
what to do next.

- **Faces** (press **1**): click a face to select it; Shift+click adds more.
  Each selected face gets an orange arrow. Drag the arrow, or the face itself,
  to push or pull it along the face's direction.
- **Extrude:** hold **Ctrl** as you start dragging to pull out new geometry
  (walls are added around the selected faces), or press **Ctrl+E** /
  **Extrude** to extrude one snap step.
- **Vertices** (press **2**): click or Shift+click corners and drag them.
  They slide in the plane facing the camera.
- **A** or the select-all button selects every face or vertex.
- While dragging, a readout beside the cursor shows the distance
  (`Pull +1.50`). Moves snap to the Move step; hold **Shift** to move freely.
  The camera stays free: WASD flies and the right button looks around.
- **Done** or **Esc** leaves mesh editing.

Each edit is saved as an OBJ in `assets/meshes/edited/` and the part's
`MeshRenderer3D` mesh points at it. The file name gets a new number with each
edit, so Undo brings back the earlier shape as well. Cubes edit as six quads.
Other primitives and imported models edit as polygons merged from their
triangles. Terrain can't be edited this way; use the terrain tools.

### Editor settings

**Settings** (the gear on the tool strip, or **Editor Settings…** in the scene menu) has a
page per area: General, Appearance, Scene View, Snapping & Transform, Camera,
Mobile Preview and Keyboard & Mouse. The search box filters every page at once
and counts matches beside each page name. **Reset page** puts one page back to
its defaults. Theme changes preview immediately. Nothing is saved until
**Save**, and **Cancel** restores the previous theme.

## Mouse look and inverted mouse

Moved to its own page: [MouseLook3D](component-mouselook3d.md).

## Terrain and displacement

### Terrain in the editor

Set a `MeshRenderer3D`'s **Primitive** to `terrain`. It generates a grid
centered on the entity, `terrain_size_x` × `terrain_size_z` world units with
`terrain_resolution` cells per side (1–1024), and raises it by up to
`terrain_height`:

- Leave **Terrain Heightmap** empty for seeded fractal-noise hills. Change
  `terrain_seed` for a different landscape. The advanced
  `terrain_frequency` (features per world unit) and `terrain_octaves` (detail
  layers) fields shape it.
- Or pick a grayscale **Terrain Heightmap** image. Black is the bottom and
  white is `terrain_height`. The image's top-left corner maps to UV (0, 0), so
  a color texture painted over the same image lines up with the hills.
- `displacement_midlevel` sets which height value sits at y = 0. Use `0.5`
  to center the terrain vertically.

To make the terrain solid, add a `Collider3D` with `shape = "mesh"` and leave
its mesh empty. A mesh collider with no mesh of its own uses the entity's
rendered `MeshRenderer3D` mesh, so characters, rigid bodies, and raycasts hit
the terrain exactly as it is drawn.

### Displacing any mesh

Other primitives and imported meshes accept a **Displacement Map** too. Every
vertex moves along its normal by `(height - displacement_midlevel) *
displacement_strength`. Normals and tangents are then rebuilt, which makes it
easy to add rocky detail to a subdivided plane or craters to a sphere. A
strength of `0` turns displacement off. Meshes with hard edges, like the
cube, split apart at those edges because their corners are separate vertices.
Skinned meshes cannot be displaced.

### Painting heights in the editor

Every `MeshRenderer3D` has a **Paint Heights** button. Click it, then paint
in the Scene View:

- **Raise / Lower / Smooth / Flatten** select the brush. Flatten levels the
  ground to the height under the cursor where the stroke started. Hold
  **Shift** to swap Raise and Lower for a moment.
- **Brush Radius** is in world units and **Brush Strength** sets the speed.
  The colored ring shows the brush on the surface.
- Right-drag and Alt-drag still move the camera. Selection and gizmos are
  paused until you click **Done Painting**.
- **Ctrl+Z** (or **Undo Stroke**) undoes the last stroke, up to 24 strokes
  per session, before touching scene history.

Painting edits the image in **Terrain Heightmap** (for terrain) or
**Displacement Map** (for other meshes). If the field is empty, a new image
is created under `assets/heightmaps/`. A noise terrain has its current hills
baked into that image first, so nothing moves when you start. A mesh whose
displacement strength was `0` gets strength `1`, so strokes are visible. The
image is saved at the end of every stroke and is a plain grayscale PNG, so
you can keep editing it in any image editor. Heights are stored with 256
levels. On tall terrain, a pass with the Smooth brush hides small steps.

Generated terrain and displaced meshes are cached by their settings.
Identical entities share one mesh, and the Scene View preview matches the
running game.

### From scripts

::: tabs
== Luau
```luau
-- Procedural hills, 128 m square
local hills = assets.terrainMesh({ size = 128, resolution = 192, height = 12, seed = 42 })

-- From a heightmap (an image path or an Image handle)
local island = assets.terrainMesh({
	heightmap = "assets/island_height.png",
	width = 200, depth = 200, resolution = 256,
	height = 30, midlevel = 0.2,
})

renderer.primitive = "none"
renderer.mesh = hills

-- Displace any mesh by an image or a function(u, v) -> height
local ground = assets.primitiveMesh("plane", { size = 20, segments = 64, rings = 64 }):cloneDetached()
ground:displace(function(u, v)
	return math.sin(u * math.pi * 4) * math.cos(v * math.pi * 4)
end, 0.5)
```

== Python
```python
import math
from neolove import assets

# Procedural hills, 128 m square
hills = assets.terrainMesh({"size": 128, "resolution": 192, "height": 12, "seed": 42})

# From a heightmap (an image path or an Image handle)
island = assets.terrainMesh({
    "heightmap": "assets/island_height.png",
    "width": 200, "depth": 200, "resolution": 256,
    "height": 30, "midlevel": 0.2,
})

renderer.primitive = "none"
renderer.mesh = hills

# Displace any mesh by an image or a function(u, v) -> height
ground = assets.primitiveMesh("plane", {"size": 20, "segments": 64, "rings": 64}).cloneDetached()
ground.displace(lambda u, v: math.sin(u * math.pi * 4) * math.cos(v * math.pi * 4), 0.5)
```

== C#
```csharp
// Procedural hills, 128 m square
var hills = game.Assets.TerrainMesh(new TerrainMeshOptions { Size = 128, Resolution = 192, Height = 12, Seed = 42 });

// From a heightmap (an image path or an Image handle)
var island = game.Assets.TerrainMesh(new TerrainMeshOptions
{
    Heightmap = "assets/island_height.png",
    Width = 200, Depth = 200, Resolution = 256,
    Height = 30, Midlevel = 0.2,
});

renderer.Primitive = "none";
renderer.Mesh = hills;

// Displace any mesh by an image or a function (u, v) => height
var ground = game.Assets.PrimitiveMesh("plane", new PrimitiveMeshOptions { Size = 20, Segments = 64, Rings = 64 }).CloneDetached();
ground.Displace((u, v) => Math.Sin(u * Math.PI * 4) * Math.Cos(v * Math.PI * 4), 0.5);
```

== JavaScript
```javascript
// Procedural hills, 128 m square
const hills = assets.terrainMesh({ size: 128, resolution: 192, height: 12, seed: 42 });

// From a heightmap (an image path or an Image handle)
const island = assets.terrainMesh({
    heightmap: "assets/island_height.png",
    width: 200, depth: 200, resolution: 256,
    height: 30, midlevel: 0.2,
});

renderer.primitive = "none";
renderer.mesh = hills;

// Displace any mesh by an image or a function (u, v) => height
const ground = assets.primitiveMesh("plane", { size: 20, segments: 64, rings: 64 }).cloneDetached();
ground.displace((u, v) => Math.sin(u * Math.PI * 4) * Math.cos(v * Math.PI * 4), 0.5);
```

== TypeScript
```typescript
// Procedural hills, 128 m square
const hills = assets.terrainMesh({ size: 128, resolution: 192, height: 12, seed: 42 });

// From a heightmap (an image path or an Image handle)
const island = assets.terrainMesh({
    heightmap: "assets/island_height.png",
    width: 200, depth: 200, resolution: 256,
    height: 30, midlevel: 0.2,
});

renderer.primitive = "none";
renderer.mesh = hills;

// Displace any mesh by an image or a function (u, v) => height
const ground = assets.primitiveMesh("plane", { size: 20, segments: 64, rings: 64 }).cloneDetached();
ground.displace((u, v) => Math.sin(u * Math.PI * 4) * Math.cos(v * Math.PI * 4), 0.5);
```
:::

`terrainMesh` and `displace` return new, independent geometry. Call `displace`
on a `cloneDetached()` copy when the source is a shared cached primitive.

## Armatures and imported animation

glTF/GLB imports one flattened skin per asset, joint weights, inverse-bind
matrices, and LINEAR/STEP translation, quaternion-rotation, and scale clips.
ASCII FBX supports a practical single-skinned-geometry subset built from
Model/Skin/Cluster objects and XYZ animation curves.

`MeshHandle` exposes `animationNames`, `animationDuration`, `jointCount`,
`sampleAnimation`, `playAnimation`, `updateAnimation`, `pauseAnimation`, and
`stopAnimation`. Cached handles share a pose; call `cloneDetached()` before
manually animating several instances independently.

The `MeshRenderer3D` fields `animation`, `animation_autoplay`,
`animation_looping`, `animation_playing`, and `animation_speed` provide
component-managed playback. Setting `animation` causes the component to take
an independent detached pose automatically. `PlayAnimation(clip?)`,
`PauseAnimation()`, and `StopAnimation()` have lowercase aliases.
Component-managed `animation_speed` must be finite and non-negative; reverse
initialization is not implemented. The lower-level `MeshHandle` methods remain
available when a script needs complete manual sampling control.

### Crossfading between clips

Switching clips normally cuts instantly. To blend, either set
`animation_blend_time` (seconds) so that any change to `animation` during
playback crossfades automatically, or call `CrossFade(clip, duration?)` for a
one-off transition (`duration` defaults to `animation_blend_time`). The
outgoing clip keeps advancing underneath while its weight eases out with a
smoothstep curve; translations and scales interpolate linearly and rotations
use shortest-path quaternion blending. A blend time of `0`, or a crossfade with
nothing currently playing, behaves exactly like `PlayAnimation`.

::: tabs
== Luau
```luau
renderer.animation_blend_time = 0.2      -- every clip change blends over 0.2 s
renderer.animation = "Run"

renderer:CrossFade("Jump", 0.1)          -- or blend explicitly
```

== Python
```python
renderer.animation_blend_time = 0.2  # every clip change blends over 0.2 s
renderer.animation = "Run"

renderer.CrossFade("Jump", 0.1)  # or blend explicitly
```

== C#
```csharp
renderer.AnimationBlendTime = 0.2; // every clip change blends over 0.2 s
renderer.Animation = "Run";

renderer.CrossFade("Jump", 0.1); // or blend explicitly
```

== JavaScript
```javascript
renderer.animation_blend_time = 0.2; // every clip change blends over 0.2 s
renderer.animation = "Run";

renderer.CrossFade("Jump", 0.1); // or blend explicitly
```

== TypeScript
```typescript
renderer.animation_blend_time = 0.2; // every clip change blends over 0.2 s
renderer.animation = "Run";

renderer.CrossFade("Jump", 0.1); // or blend explicitly
```
:::

Manual playback offers the same blending through
`mesh:crossFadeAnimation(name, duration, looped?, speed?)`, and
`mesh:animationBlendWeight()` reports the incoming clip's weight (or `nil`
when no fade is active).

::: tabs
== Luau
```luau
renderer.mesh = assets.loadMesh("assets/character.glb")
renderer.animation = "Walk"
renderer.animation_looping = true
renderer:PlayAnimation()
```

== Python
```python
import math
import neolove as neo
from neolove import *

renderer.mesh = assets.loadMesh("assets/character.glb")
renderer.animation = "Walk"
renderer.animation_looping = True
renderer.PlayAnimation()
```

== C#
```csharp
renderer.mesh = assets.loadMesh("assets/character.glb");
renderer.animation = "Walk";
renderer.animation_looping = true;
renderer.PlayAnimation();
```

== JavaScript
```javascript
renderer.mesh = assets.loadMesh("assets/character.glb");
renderer.animation = "Walk";
renderer.animation_looping = true;
renderer.PlayAnimation();
```

== TypeScript
```typescript
renderer.mesh = assets.loadMesh("assets/character.glb");
renderer.animation = "Walk";
renderer.animation_looping = true;
renderer.PlayAnimation();
```
:::

Pose sampling publishes an immutable CPU-deformed snapshot for bounds and
fallback renderers. The default Vulkan path additionally uploads bind-pose
joint/weight attributes once and applies palettes of up to 256 joints in its
vertex shader. Detached poses share the persistent bind/index buffers, so
animation revisions update uniforms rather than re-uploading geometry. Custom
mesh shaders, software/Web rendering, larger armatures, and skinned meshes whose
vertices were edited after import use the CPU snapshot. Multi-skin flattened
assets, morph targets, glTF CUBICSPLINE, compressed/sparse accessors, and
binary-FBX armature/animation data are not yet supported. Use ASCII FBX 7.x or
glTF 2.0 when animation is required.

## Environment and skybox control

`core.Environment3D` (`core.Skybox3D` alias) renders before depth-tested
geometry. Its modes are `solid`, `gradient`, `sky`, `equirectangular`, and
`cubemap`. `sky` is generated, with a sun, clouds and stars; see
[Generated sky](component-environment3d.md#generated-sky).
A panorama or cubemap follows camera rotation but ignores camera translation.
Panoramas can be [HDR images](component-environment3d.md#hdr-skies).
The component also owns runtime fog through `fog_enabled`, `fog_mode`,
`fog_color`, `fog_start`, `fog_end`, `fog_density`, `fog_height` and
`fog_height_falloff`. Linear fog uses the
authored start/end distances; `exponential` and `exponential_squared` use
density. The last two thin the fog out with height, for mist that lies on the
ground (`height` and `height_falloff` in `setFog`). All distances are measured from the active camera in world units.
Real-time 3D ambient occlusion is authored with `ao_enabled`, `ao_radius`,
`ao_intensity`, and `ao_bias`. Radius and bias are world-unit values; intensity
is clamped to 0–1. Occlusion darkens surfaces facing a nearby part and the
crease where a wall meets a floor, so a block standing on a baseplate shades
its own sides towards the ground as well as the ground around it. A part turned
about Y keeps its own footprint (a diamond, not its larger world box); a tipped
part falls back to the world box.

Two colours tint the darkness. `shadow_color` is what shadowed light fades to:
black (the default) is a full shadow, and a cool blue gives daylight shadows.
`ao_color` does the same for occlusion. Both are under Environment in the
Inspector, and `environment3d.setAmbientOcclusion({ color = ... })` sets the
occlusion colour from a script.

Scripts without an environment entity can use the identical global aliases
`environment3d`, `environment3D`, and `skybox`:

::: tabs
== Luau
```luau
skybox.setGradient(Color4(30, 47, 78), Color4(8, 10, 16))
skybox.setEquirectangular(assets.loadImage("assets/panorama.png"), 20)
skybox.setIntensity(1.2)
skybox.setFog(Color4(110, 125, 145), {
    mode = "linear",
    start_distance = 12,
    end_distance = 90,
})
skybox.setAmbientOcclusion({
    radius = 2.5,
    intensity = 0.65,
    bias = 0.025,
})
skybox.setEnabled(true)
-- skybox.setSky({ clouds = 0.5 }) shows a generated sky.
-- skybox.clearFog() disables fog without changing the sky.
-- skybox.clearAmbientOcclusion() disables AO without changing the sky.
-- skybox.clear() removes the script-owned environment.
```

== Python
```python
import math
import neolove as neo
from neolove import *

skybox.setGradient(Color4(30, 47, 78), Color4(8, 10, 16))
skybox.setEquirectangular(assets.loadImage("assets/panorama.png"), 20)
skybox.setIntensity(1.2)
skybox.setFog(Color4(110, 125, 145), {"mode": "linear", "start_distance": 12, "end_distance": 90})
skybox.setAmbientOcclusion({"radius": 2.5, "intensity": 0.65, "bias": 0.025})
skybox.setEnabled(True)
```

== C#
```csharp
skybox.setGradient(Color4(30, 47, 78), Color4(8, 10, 16));
skybox.setEquirectangular(assets.loadImage("assets/panorama.png"), 20);
skybox.setIntensity(1.2);
skybox.setFog(Color4(110, 125, 145), Engine.Table(("mode", "linear"), ("start_distance", 12), ("end_distance", 90)));
skybox.setAmbientOcclusion(Engine.Table(("radius", 2.5), ("intensity", 0.65), ("bias", 0.025)));
skybox.setEnabled(true);
```

== JavaScript
```javascript
skybox.setGradient(Color4(30, 47, 78), Color4(8, 10, 16));
skybox.setEquirectangular(assets.loadImage("assets/panorama.png"), 20);
skybox.setIntensity(1.2);
skybox.setFog(Color4(110, 125, 145), {"mode": "linear", "start_distance": 12, "end_distance": 90});
skybox.setAmbientOcclusion({"radius": 2.5, "intensity": 0.65, "bias": 0.025});
skybox.setEnabled(true);
```

== TypeScript
```typescript
skybox.setGradient(Color4(30, 47, 78), Color4(8, 10, 16));
skybox.setEquirectangular(assets.loadImage("assets/panorama.png"), 20);
skybox.setIntensity(1.2);
skybox.setFog(Color4(110, 125, 145), {"mode": "linear", "start_distance": 12, "end_distance": 90});
skybox.setAmbientOcclusion({"radius": 2.5, "intensity": 0.65, "bias": 0.025});
skybox.setEnabled(true);
```
:::

A six-face cubemap uses explicit axis names and can be assigned to the global
environment without flattening it into a panorama:

::: tabs
== Luau
```luau
local studio = assets.loadCubemap({
    positive_x = "assets/studio/px.png",
    negative_x = "assets/studio/nx.png",
    positive_y = "assets/studio/py.png",
    negative_y = "assets/studio/ny.png",
    positive_z = "assets/studio/pz.png",
    negative_z = "assets/studio/nz.png",
})
skybox.setCubemap(studio, 15)
```

== Python
```python
import math
import neolove as neo
from neolove import *

studio = assets.loadCubemap({"positive_x": "assets/studio/px.png", "negative_x": "assets/studio/nx.png", "positive_y": "assets/studio/py.png", "negative_y": "assets/studio/ny.png", "positive_z": "assets/studio/pz.png", "negative_z": "assets/studio/nz.png"})
skybox.setCubemap(studio, 15)
```

== C#
```csharp
dynamic studio = assets.loadCubemap(Engine.Table(("positive_x", "assets/studio/px.png"), ("negative_x", "assets/studio/nx.png"), ("positive_y", "assets/studio/py.png"), ("negative_y", "assets/studio/ny.png"), ("positive_z", "assets/studio/pz.png"), ("negative_z", "assets/studio/nz.png")));
skybox.setCubemap(studio, 15);
```

== JavaScript
```javascript
let studio = assets.loadCubemap({"positive_x": "assets/studio/px.png", "negative_x": "assets/studio/nx.png", "positive_y": "assets/studio/py.png", "negative_y": "assets/studio/ny.png", "positive_z": "assets/studio/pz.png", "negative_z": "assets/studio/nz.png"});
skybox.setCubemap(studio, 15);
```

== TypeScript
```typescript
let studio = assets.loadCubemap({"positive_x": "assets/studio/px.png", "negative_x": "assets/studio/nx.png", "positive_y": "assets/studio/py.png", "negative_y": "assets/studio/ny.png", "positive_z": "assets/studio/pz.png", "negative_z": "assets/studio/nz.png"});
skybox.setCubemap(studio, 15);
```
:::

All six faces must be square and have identical dimensions. `newCubemap`
accepts live `ImageHandle` faces; `loadCubemap` resolves six image paths.
Cubemap face revisions propagate to the visible background and built-in PBR
lighting without replacing the `CubemapHandle`.

Fog is evaluated per pixel by the software/Web runtime and per fragment by the
native Vulkan PBR path. Scene View uses the same sanitized distance function;
particles and projected custom-mesh streams receive fogged vertex colors while
the embedded Game View remains the exact runtime authority.

Ambient occlusion uses conservative transformed world-space mesh bounds rather
than a screen-space depth approximation. Vulkan considers every eligible
bound within `ao_radius` of a pixel; Software and Web choose the nearest 32 for
each receiving mesh. The renderer evaluates contact distance, surface
hemisphere, apparent extent, radius, bias, and authored intensity, and applies
the resulting visibility in linear light before emissive and fog. A renderer
with `casts_shadows = false` is not an AO occluder; one with
`receives_shadows = false` is not darkened by AO. Software and ordinary Web
meshes evaluate it per pixel, Vulkan built-in PBR evaluates it per fragment,
and projected custom meshes receive vertex-sampled AO. Scene View uses the same
policy with triangle-averaged preview values. This provides backend-stable
contact and crease shading, but it is not mesh-exact ray-traced AO or
depth-buffer SSAO; unusually interleaved custom WebGL/2D command chunks also do
not share occluders with separate software chunks.

The same equirectangular panorama or six-face cubemap supplies built-in PBR
environment lighting on Vulkan, software, and the ordinary Web mesh path. It
contributes bounded diffuse and roughness-aware specular samples using the
visible sky's image revisions, rotation, and intensity; the legacy synthetic
headlight is disabled while IBL is active. Software/Web representations and
native Vulkan cubemap uploads are revision-aware.

A panorama from a `.hdr` or `.exr` file is lit with differently. It stays light
rather than display colors, as shared-exponent texels on the GPU too. The first
use as a sky makes its irradiance and specular levels filtered for four
roughnesses, which every renderer then samples, weighted by an analytic fit of
the BRDF. See [HDR skies](component-environment3d.md#hdr-skies).

## `core.ReflectionProbe3D`

See [ReflectionProbe3D](component-reflectionprobe3d.md).

## `core.ParticleSystem3D`

See [ParticleSystem3D](component-particlesystem3d.md).

## `core.Raycast3D`

See [Raycast3D](component-raycast3d.md).

## `core.Collider3D`, `core.Trigger3D`, and physics materials

Moved to their own pages: [Collider3D](component-collider3d.md) (including
physics materials), [Trigger3D](component-trigger3d.md) and
[Rigidbody3D](component-rigidbody3d.md).

## `core.CharacterController3D`

Moved to its own page: [CharacterController3D](component-charactercontroller3d.md).

## `core.LODGroup3D`

See [LODGroup3D](component-lodgroup3d.md).

## Backend and resolution behavior

The software renderer lazily allocates depth and 3D-AA scratch surfaces only
when needed and samples textures from immutable copy-on-write snapshots. Its
3D edge pass runs before 2D overlays. Vulkan uses a depth-tested, configurable
MSAA GPU raster path. Default-shader meshes retain revision-keyed indexed
device-local buffers, apply model/normal transforms and direct-light PBR on the
GPU, automatically instance compatible opaque submissions, and GPU-skin
supported armatures from per-draw palettes. Custom mesh shaders retain a
CPU-projected fallback. Vulkan also renders up to twelve shadow maps into
one atlas before the main pass. The main pass writes and optionally MSAA-resolves to
a persistent linear RGBA16F image. A second fullscreen GPU pass applies the
last enabled exposure-tonemap configuration (None, Reinhard, or ACES plus
gamma) and writes the swapchain. Clear colors, ordinary RGBA images/UI,
equirectangular environments, and portable custom fragments are decoded into
linear space before blending; default PBR output remains unclamped until this
presentation pass. Default PBR meshes also bind an active equirectangular
environment and evaluate bounded diffuse/specular IBL in linear space; the
software and ordinary Web paths use the same orientation and lobe contract on
their RGBA8 reference framebuffer. Native bloom uses two reusable half-resolution RGBA16F
targets for threshold/downsample and bounded separable blur, then adds the
bloom image before tone mapping. Disabled or zero-radius/intensity bloom
performs no extra draws. Other ordered native effects still require GPU
ping-pong passes. WebAssembly composites ordinary meshes through the
antialiased software path and depth-tested custom-shader meshes through WebGL;
high-quality WebGL shader AA uses bounded 2× supersampling when device limits
permit it.

Native editor/runtime framebuffers use logical pixels at high-DPI scale factors
and expand once for presentation. Lighting quality tiers enforce bounded,
monotonic light-map texel budgets at 4K and 8K. These changes reduce resolution
scaling costs, but they are not a claim of universal performance superiority
over other engines; project-specific profiling is still required.

<!-- page: component-meshrenderer3d | MeshRenderer3D -->
# MeshRenderer3D

Draws a 3D mesh at its entity's position, rotation and scale. The mesh comes from
one of three sources, checked in this order:

1. **An imported file**: `mesh_path` (`.glb`, `.gltf`, `.obj`, ...).
2. **A built-in primitive**: `primitive` (`"cube"`, `"sphere"`, ...), or
   `"terrain"` for generated terrain.
3. **A mesh made in code**: assign `mesh` and set `primitive = "none"`.

How it looks comes from a [material](rendering-3d.md#reusable-3d-materials) if one is assigned,
otherwise from the fallback fields `color`, `texture` and `surface_shader`.

## Example

::: tabs
== Luau

```luau
-- A red 2 x 1 x 1 box.
local brick = ecs.newEntity("Brick", ecs.root)
brick.x = -1.5
local brickMesh = brick:AddComponent(core.MeshRenderer3D)
brickMesh.primitive = "cube"
brickMesh.primitive_size_x = 2
brickMesh.color = Color4(220, 60, 50)

-- A smooth sphere with cartoon shading that casts no shadow.
local ball = ecs.newEntity("Ball", ecs.root)
ball.x = 1.5
local ballMesh = ball:AddComponent(core.MeshRenderer3D)
ballMesh.primitive = "sphere"
ballMesh.primitive_radius = 0.75
ballMesh.primitive_segments = 48
ballMesh.primitive_rings = 24
ballMesh.surface_shader = "toon"
ballMesh.casts_shadows = false

local sun = ecs.newEntity("Sun", ecs.root)
sun.rotation_x = -50
local light = sun:AddComponent(core.Light3D)
light.kind = "directional"
local cameraEntity = ecs.newEntity("Camera", ecs.root)
cameraEntity.y = 1
cameraEntity.position_z = 5
cameraEntity:AddComponent(core.Camera3D)
```

== Python

```python
from neolove import Color4, core, ecs

# A red 2 x 1 x 1 box.
brick = ecs.newEntity("Brick", ecs.root)
brick.x = -1.5
brick_mesh = brick.AddComponent(core.MeshRenderer3D)
brick_mesh.primitive = "cube"
brick_mesh.primitive_size_x = 2
brick_mesh.color = Color4(220, 60, 50)

# A smooth sphere with cartoon shading that casts no shadow.
ball = ecs.newEntity("Ball", ecs.root)
ball.x = 1.5
ball_mesh = ball.AddComponent(core.MeshRenderer3D)
ball_mesh.primitive = "sphere"
ball_mesh.primitive_radius = 0.75
ball_mesh.primitive_segments = 48
ball_mesh.primitive_rings = 24
ball_mesh.surface_shader = "toon"
ball_mesh.casts_shadows = False

sun = ecs.newEntity("Sun", ecs.root)
sun.rotation_x = -50
light = sun.AddComponent(core.Light3D)
light.kind = "directional"
camera_entity = ecs.newEntity("Camera", ecs.root)
camera_entity.y = 1
camera_entity.position_z = 5
camera_entity.AddComponent(core.Camera3D)
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        // A red 2 x 1 x 1 box.
        Entity brick = game.Ecs.NewEntity("Brick", game.Ecs.Root);
        brick.X = -1.5;
        MeshRenderer3D brickMesh = brick.AddComponent(game.Core.MeshRenderer3D);
        brickMesh.Primitive = "cube";
        brickMesh.PrimitiveSizeX = 2;
        brickMesh.Color = new Color4Value(220, 60, 50, 255);

        // A smooth sphere with cartoon shading that casts no shadow.
        Entity ball = game.Ecs.NewEntity("Ball", game.Ecs.Root);
        ball.X = 1.5;
        MeshRenderer3D ballMesh = ball.AddComponent(game.Core.MeshRenderer3D);
        ballMesh.Primitive = "sphere";
        ballMesh.PrimitiveRadius = 0.75;
        ballMesh.PrimitiveSegments = 48;
        ballMesh.PrimitiveRings = 24;
        ballMesh.SurfaceShader = "toon";
        ballMesh.CastsShadows = false;

        Entity sun = game.Ecs.NewEntity("Sun", game.Ecs.Root);
        sun.RotationX = -50;
        Light3D light = sun.AddComponent(game.Core.Light3D);
        light.Kind = "directional";
        Entity cameraEntity = game.Ecs.NewEntity("Camera", game.Ecs.Root);
        cameraEntity.Y = 1;
        cameraEntity.PositionZ = 5;
        cameraEntity.AddComponent(game.Core.Camera3D);
    }
}
```

== JavaScript

```javascript
// A red 2 x 1 x 1 box.
const brick = ecs.newEntity("Brick", ecs.root);
brick.x = -1.5;
const brickMesh = brick.AddComponent(core.MeshRenderer3D);
brickMesh.primitive = "cube";
brickMesh.primitive_size_x = 2;
brickMesh.color = Color4(220, 60, 50);

// A smooth sphere with cartoon shading that casts no shadow.
const ball = ecs.newEntity("Ball", ecs.root);
ball.x = 1.5;
const ballMesh = ball.AddComponent(core.MeshRenderer3D);
ballMesh.primitive = "sphere";
ballMesh.primitive_radius = 0.75;
ballMesh.primitive_segments = 48;
ballMesh.primitive_rings = 24;
ballMesh.surface_shader = "toon";
ballMesh.casts_shadows = false;

const sun = ecs.newEntity("Sun", ecs.root);
sun.rotation_x = -50;
const light = sun.AddComponent(core.Light3D);
light.kind = "directional";
const cameraEntity = ecs.newEntity("Camera", ecs.root);
cameraEntity.y = 1;
cameraEntity.position_z = 5;
cameraEntity.AddComponent(core.Camera3D);
```

== TypeScript

```typescript
// A red 2 x 1 x 1 box.
const brick = ecs.newEntity("Brick", ecs.root);
brick.x = -1.5;
const brickMesh = brick.AddComponent(core.MeshRenderer3D);
brickMesh.primitive = "cube";
brickMesh.primitive_size_x = 2;
brickMesh.color = Color4(220, 60, 50);

// A smooth sphere with cartoon shading that casts no shadow.
const ball = ecs.newEntity("Ball", ecs.root);
ball.x = 1.5;
const ballMesh = ball.AddComponent(core.MeshRenderer3D);
ballMesh.primitive = "sphere";
ballMesh.primitive_radius = 0.75;
ballMesh.primitive_segments = 48;
ballMesh.primitive_rings = 24;
ballMesh.surface_shader = "toon";
ballMesh.casts_shadows = false;

const sun = ecs.newEntity("Sun", ecs.root);
sun.rotation_x = -50;
const light = sun.AddComponent(core.Light3D);
light.kind = "directional";
const cameraEntity = ecs.newEntity("Camera", ecs.root);
cameraEntity.y = 1;
cameraEntity.position_z = 5;
cameraEntity.AddComponent(core.Camera3D);
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let ecs = ecs()?;
    // A red 2 x 1 x 1 box.
    let brick = ecs.new_entity("Brick", Some(&ecs.root()?), None, None)?;
    brick.set_x(-1.5)?;
    let brick_mesh = brick.add_component(&core()?.mesh_renderer_3d()?)?;
    brick_mesh.set_primitive("cube")?;
    brick_mesh.set_primitive_size_x(2.0)?;
    brick_mesh.set_color(&Color4Value { r: 220.0, g: 60.0, b: 50.0, a: 255.0 })?;

    // A smooth sphere with cartoon shading that casts no shadow.
    let ball = ecs.new_entity("Ball", Some(&ecs.root()?), None, None)?;
    ball.set_x(1.5)?;
    let ball_mesh = ball.add_component(&core()?.mesh_renderer_3d()?)?;
    ball_mesh.set_primitive("sphere")?;
    ball_mesh.set_primitive_radius(0.75)?;
    ball_mesh.set_primitive_segments(48.0)?;
    ball_mesh.set_primitive_rings(24.0)?;
    ball_mesh.set_surface_shader("toon")?;
    ball_mesh.set_casts_shadows(false)?;

    let sun = ecs.new_entity("Sun", Some(&ecs.root()?), None, None)?;
    sun.set_rotation_x(-50.0)?;
    let light = sun.add_component(&core()?.light_3d()?)?;
    light.set_kind("directional")?;
    let camera_entity = ecs.new_entity("Camera", Some(&ecs.root()?), None, None)?;
    camera_entity.set_y(1.0)?;
    camera_entity.set_position_z(5.0)?;
    camera_entity.add_component(&core()?.camera_3d()?)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule ecs = neo_api_ecs();
    NeoApiOptionalNumber none = neo_api_optional_number_none();
    /* A red 2 x 1 x 1 box. */
    NeoApiEntity brick = neo_api_ecs_module_new_entity(ecs, "Brick", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_x(brick, -1.5);
    NeoApiMeshRenderer3D brick_mesh = neo_api_entity_add_mesh_renderer_3d(brick);
    neo_api_mesh_renderer_3d_set_primitive(brick_mesh, "cube");
    neo_api_mesh_renderer_3d_set_primitive_size_x(brick_mesh, 2);
    neo_api_mesh_renderer_3d_set_color(brick_mesh, (NeoApiColor4Value){220, 60, 50, 255});

    /* A smooth sphere with cartoon shading that casts no shadow. */
    NeoApiEntity ball = neo_api_ecs_module_new_entity(ecs, "Ball", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_x(ball, 1.5);
    NeoApiMeshRenderer3D ball_mesh = neo_api_entity_add_mesh_renderer_3d(ball);
    neo_api_mesh_renderer_3d_set_primitive(ball_mesh, "sphere");
    neo_api_mesh_renderer_3d_set_primitive_radius(ball_mesh, 0.75);
    neo_api_mesh_renderer_3d_set_primitive_segments(ball_mesh, 48);
    neo_api_mesh_renderer_3d_set_primitive_rings(ball_mesh, 24);
    neo_api_mesh_renderer_3d_set_surface_shader(ball_mesh, "toon");
    neo_api_mesh_renderer_3d_set_casts_shadows(ball_mesh, false);

    NeoApiEntity sun = neo_api_ecs_module_new_entity(ecs, "Sun", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_rotation_x(sun, -50);
    NeoApiLight3D light = neo_api_entity_add_light_3d(sun);
    neo_api_light_3d_set_kind(light, NEO_API_LIGHT_3D_KIND_DIRECTIONAL);
    NeoApiEntity camera_entity = neo_api_ecs_module_new_entity(ecs, "Camera", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_y(camera_entity, 1);
    neo_api_entity_set_position_z(camera_entity, 5);
    neo_api_entity_add_camera_3d(camera_entity);
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    EcsModule world = ecs();
    // A red 2 x 1 x 1 box.
    Entity brick = world.new_entity("Brick", world.root());
    brick.set_x(-1.5);
    auto brick_mesh = brick.add_component(core().mesh_renderer_3d());
    brick_mesh.set_primitive("cube");
    brick_mesh.set_primitive_size_x(2);
    brick_mesh.set_color(Color4Value{220, 60, 50, 255});

    // A smooth sphere with cartoon shading that casts no shadow.
    Entity ball = world.new_entity("Ball", world.root());
    ball.set_x(1.5);
    auto ball_mesh = ball.add_component(core().mesh_renderer_3d());
    ball_mesh.set_primitive("sphere");
    ball_mesh.set_primitive_radius(0.75);
    ball_mesh.set_primitive_segments(48);
    ball_mesh.set_primitive_rings(24);
    ball_mesh.set_surface_shader("toon");
    ball_mesh.set_casts_shadows(false);

    Entity sun = world.new_entity("Sun", world.root());
    sun.set_rotation_x(-50);
    auto light = sun.add_component(core().light_3d());
    light.set_kind("directional");
    Entity camera_entity = world.new_entity("Camera", world.root());
    camera_entity.set_y(1);
    camera_entity.set_position_z(5);
    camera_entity.add_component(core().camera_3d());
}
```

:::

## Fields

### Mesh source

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `mesh_path` | `string` | `""` | Project-relative mesh file. When not empty it wins over `primitive`. |
| `primitive` | `"cube"` \| `"sphere"` \| `"plane"` \| `"quad"` \| `"cylinder"` \| `"capsule"` \| `"cone"` \| `"terrain"` \| `"none"` | `"none"` from scripts, `"cube"` in the editor | Built-in shape. Case, `-`, `_` and spaces are ignored. `"box"` means cube; `"uvsphere"` means sphere; `""`, `"none"` and `"off"` draw no primitive. |
| `mesh` | `MeshHandle?` | `nil` | A mesh from `assets.newMesh(...)` or a loader. Used when `mesh_path` is empty and `primitive` is `"none"`. |

### Primitive size

Each primitive reads only its own fields; the others are ignored.

| Primitive | Fields used |
| --- | --- |
| `cube` | `primitive_size_x`, `primitive_size_y`, `primitive_size_z` |
| `plane` | `primitive_size_x`, `primitive_size_z` (it is flat, facing +Y), `primitive_segments`, `primitive_rings` (grid subdivisions) |
| `quad` | `primitive_size_x`, `primitive_size_z`; always a single face |
| `sphere` | `primitive_radius`, `primitive_segments` (around), `primitive_rings` (top to bottom) |
| `capsule` | `primitive_radius`, `primitive_height` (total, both caps included), `primitive_segments`, `primitive_rings` |
| `cylinder`, `cone` | `primitive_radius`, `primitive_height`, `primitive_segments` |

| Field | Type | Default | Rule |
| --- | --- | --- | --- |
| `primitive_size_x/y/z` | `number` | `1` | Must be finite and greater than `0`. |
| `primitive_radius` | `number` | `0.5` | Must be finite and greater than `0`. |
| `primitive_height` | `number` | `1` | Must be finite and greater than `0`. Capsule: at least `2 × primitive_radius`. |
| `primitive_segments` | `number` | `24` | `3..1024` (plane: `1..1024`). |
| `primitive_rings` | `number` | `12` | `1..512`; sphere needs at least `2`. |

Sizes are in the entity's local units, so entity `scale_x/y/z` multiplies them.

### Appearance

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `material` | `Material3DHandle?` | `nil` | Overrides material slot 1. See [Reusable 3D materials](rendering-3d.md#reusable-3d-materials). |
| `materials` | `{ Material3DHandle? }` | `{}` | Per-slot overrides for meshes with several parts (index 1 = first part). `nil` entries keep the mesh's own material. |
| `color` | `Color4Value` | `Color4(255, 255, 255)` | Tint. Used when no material is assigned or imported. |
| `texture` | `ImageHandle?` | `nil` | Colour texture used when no material is assigned. |
| `filter` | `"inherit"` \| `"nearest"` \| `"linear"` \| `"smooth"` | `nil` (inherit) | Texture filtering. `"nearest"` gives a pixel-art look. |
| `surface_shader` | `"pbr"` \| `"toon"` \| `"rim"` \| `"unlit"` | `"pbr"` | Built-in lighting model. See [Built-in 3D surface shaders](rendering-3d.md#built-in-3d-surface-shaders). |
| `shader` | `ShaderHandle?` | `nil` | A shader of your own, which replaces the built-in look. See the tutorial, [Write your own shader](recipe-shaders.md). |
| `double_sided` | `boolean` | `false` | Draw the back faces too (for leaves, flat cards, open meshes). |
| `visible` | `boolean` | `true` | `false` stops drawing. The collider, scripts and animation keep running. |
| `casts_shadows` | `boolean` | `true` | Whether the mesh throws shadows. |
| `receives_shadows` | `boolean` | `true` | Whether shadows fall on it. |
| `metallic`, `roughness`, `normal_texture` | | `0`, `1`, `nil` | Legacy fallback values. Set these on a material instead. |

### Terrain and displacement

`primitive = "terrain"` generates a heightfield; `displacement_map` pushes any
other managed mesh along its normals. The fields `terrain_size_x/z` (`64`),
`terrain_resolution` (`128`), `terrain_height` (`8`), `terrain_heightmap`,
`terrain_seed` (`1`), `terrain_frequency` (`0.05`), `terrain_octaves` (`5`),
`displacement_map`, `displacement_strength` (`0`) and `displacement_midlevel`
(`0`) are covered in [Terrain and displacement](#terrain-and-displacement).

### Constructive solid geometry

`csg_operation`, `csg_primitive`, `csg_position_x/y/z`, `csg_rotation_x/y/z` and
`csg_scale_x/y/z` cut or merge a second primitive into this one. See
[Constructive solid geometry](#constructive-solid-geometry).

### Animation

For meshes imported with animation clips.

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `animation` | `string` | `""` | Clip name to play. Changing it during playback crossfades over `animation_blend_time`. |
| `animation_autoplay` | `boolean` | `true` | Start playing when the mesh loads. |
| `animation_looping` | `boolean` | `true` | Repeat the clip. |
| `animation_playing` | `boolean` | `true` | Playback state. |
| `animation_speed` | `number` | `1` | Playback rate. Must be finite and not negative. |
| `animation_blend_time` | `number` | `0` | Default crossfade seconds; `0` cuts instantly. |

| Method | Behaviour |
| --- | --- |
| `playAnimation(clip?)` (`PlayAnimation`) | Plays `clip`, or the current `animation` when omitted. |
| `crossFade(clip, duration?)` (`CrossFade`) | Blends into `clip` over `duration` seconds (default `animation_blend_time`). |
| `pauseAnimation()` (`PauseAnimation`) | Pauses at the current time. |
| `stopAnimation()` (`StopAnimation`) | Stops and rewinds. |

More in [Armatures and imported animation](rendering-3d.md#armatures-and-imported-animation).

## Edge cases

- **Nothing appears after `AddComponent` in a script.** The scripted default is
  `primitive = "none"`. Set `primitive` (or `mesh_path`, or `mesh`). Entities
  created in the editor default to `"cube"`.
- **An unknown primitive name or an invalid size stops the game** with an error
  such as `unknown primitive mesh 'banana'` or
  `primitive dimensions must be finite positive numbers`. The assignment itself
  succeeds; the error is raised when the component next draws, during the
  following frame.
- **`mesh` is ignored** while `mesh_path` is set or `primitive` is not `"none"`.
- **Primitives are cached by shape and size**, so many identical primitives share
  one mesh. Changing a size builds (or reuses) another mesh; it is cheap to reuse
  sizes and costly to animate them every frame.
- **Rendering is not collision.** Add a [Collider3D](component-collider3d.md) to
  make the mesh solid. In the editor, colliders can follow the primitive's size
  automatically.
- **`visible = false` vs hiding a hierarchy.** `visible` affects only this
  component. To hide an entity and its children, use
  [Visibility3D](component-visibility3d.md).
- **Exported 2D games** are built without the 3D runtime, so MeshRenderer3D and
  the other 3D components are unavailable there. Create the project as 3D to use them.

## Related pages

- [Light3D](component-light3d.md) and [Environment3D](component-environment3d.md): lighting.
- [Reusable 3D materials](rendering-3d.md#reusable-3d-materials), [Imported and live-edited meshes](rendering-3d.md#imported-and-live-edited-meshes).
- [LODGroup3D](component-lodgroup3d.md): swap meshes by distance.

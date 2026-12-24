<!-- page: component-camera3d | Camera3D -->
# Camera3D

The viewpoint a 3D scene is rendered from. The camera sits at its entity's world
position and looks along the entity's local **-Z** axis, with **+Y** up. It
supports perspective and orthographic projection and can convert between world
points and screen pixels.

## Example

::: tabs
== Luau

```luau
local cube = ecs.newEntity("Cube", ecs.root)
local mesh = cube:AddComponent(core.MeshRenderer3D)
mesh.primitive = "cube"

-- 6 units behind the cube (+Z), 2 units up, tilted 15 degrees down.
local cameraEntity = ecs.newEntity("Camera", ecs.root)
cameraEntity.y = 2
cameraEntity.position_z = 6
cameraEntity.rotation_x = -15
local camera = cameraEntity:AddComponent(core.Camera3D)
camera.fov = 70
camera.far_clip = 500

-- Where does the cube's centre appear on screen?
local point = camera:worldToScreen({ x = 0, y = 0, z = 0 })
if point then
    print("cube at pixel", point.x, point.y, "depth", point.z, "visible", point.visible)
end
```

== Python

```python
from neolove import core, ecs

cube = ecs.newEntity("Cube", ecs.root)
mesh = cube.AddComponent(core.MeshRenderer3D)
mesh.primitive = "cube"

# 6 units behind the cube (+Z), 2 units up, tilted 15 degrees down.
camera_entity = ecs.newEntity("Camera", ecs.root)
camera_entity.y = 2
camera_entity.position_z = 6
camera_entity.rotation_x = -15
camera = camera_entity.AddComponent(core.Camera3D)
camera.fov = 70
camera.far_clip = 500

# Where does the cube's centre appear on screen?
point = camera.worldToScreen({"x": 0, "y": 0, "z": 0})
if point is not None:
    print("cube at pixel", point.x, point.y, "depth", point.z, "visible", point.visible)
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        Entity cube = game.Ecs.NewEntity("Cube", game.Ecs.Root);
        MeshRenderer3D mesh = cube.AddComponent(game.Core.MeshRenderer3D);
        mesh.Primitive = "cube";

        // 6 units behind the cube (+Z), 2 units up, tilted 15 degrees down.
        Entity cameraEntity = game.Ecs.NewEntity("Camera", game.Ecs.Root);
        cameraEntity.Y = 2;
        cameraEntity.PositionZ = 6;
        cameraEntity.RotationX = -15;
        Camera3D camera = cameraEntity.AddComponent(game.Core.Camera3D);
        camera.Fov = 70;
        camera.FarClip = 500;

        // Where does the cube's centre appear on screen?
        ScreenPoint3D point = camera.WorldToScreen(new Vec3(0, 0, 0));
        if (point != null)
            game.Print("cube at pixel", point.X, point.Y, "depth", point.Z, "visible", point.Visible);
    }
}
```

== JavaScript

```javascript
const cube = ecs.newEntity("Cube", ecs.root);
const mesh = cube.AddComponent(core.MeshRenderer3D);
mesh.primitive = "cube";

// 6 units behind the cube (+Z), 2 units up, tilted 15 degrees down.
const cameraEntity = ecs.newEntity("Camera", ecs.root);
cameraEntity.y = 2;
cameraEntity.position_z = 6;
cameraEntity.rotation_x = -15;
const camera = cameraEntity.AddComponent(core.Camera3D);
camera.fov = 70;
camera.far_clip = 500;

// Where does the cube's centre appear on screen?
const point = camera.worldToScreen({ x: 0, y: 0, z: 0 });
if (point) {
    print("cube at pixel", point.x, point.y, "depth", point.z, "visible", point.visible);
}
```

== TypeScript

```typescript
const cube = ecs.newEntity("Cube", ecs.root);
const mesh = cube.AddComponent(core.MeshRenderer3D);
mesh.primitive = "cube";

// 6 units behind the cube (+Z), 2 units up, tilted 15 degrees down.
const cameraEntity = ecs.newEntity("Camera", ecs.root);
cameraEntity.y = 2;
cameraEntity.position_z = 6;
cameraEntity.rotation_x = -15;
const camera = cameraEntity.AddComponent(core.Camera3D);
camera.fov = 70;
camera.far_clip = 500;

// Where does the cube's centre appear on screen?
const point = camera.worldToScreen({ x: 0, y: 0, z: 0 });
if (point) {
    print("cube at pixel", point.x, point.y, "depth", point.z, "visible", point.visible);
}
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let ecs = ecs()?;
    let cube = ecs.new_entity("Cube", Some(&ecs.root()?), None, None)?;
    let mesh = cube.add_component(&core()?.mesh_renderer_3d()?)?;
    mesh.set_primitive("cube")?;

    // 6 units behind the cube (+Z), 2 units up, tilted 15 degrees down.
    let camera_entity = ecs.new_entity("Camera", Some(&ecs.root()?), None, None)?;
    camera_entity.set_y(2.0)?;
    camera_entity.set_position_z(6.0)?;
    camera_entity.set_rotation_x(-15.0)?;
    let camera = camera_entity.add_component(&core()?.camera_3d()?)?;
    camera.set_fov(70.0)?;
    camera.set_far_clip(500.0)?;

    // Where does the cube's centre appear on screen?
    if let Some(point) = camera.world_to_screen(&Vec3 { x: 0.0, y: 0.0, z: 0.0 })? {
        neolove::print(format!("cube at pixel {} {} depth {} visible {}", point.x, point.y, point.z, point.visible));
    }
    Ok(())
}
```

== C

```c
#include <stdio.h>
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule ecs = neo_api_ecs();
    NeoApiOptionalNumber none = neo_api_optional_number_none();
    NeoApiEntity cube = neo_api_ecs_module_new_entity(ecs, "Cube", neo_api_ecs_module_get_root(ecs), none, none);
    NeoApiMeshRenderer3D mesh = neo_api_entity_add_mesh_renderer_3d(cube);
    neo_api_mesh_renderer_3d_set_primitive(mesh, "cube");

    /* 6 units behind the cube (+Z), 2 units up, tilted 15 degrees down. */
    NeoApiEntity camera_entity = neo_api_ecs_module_new_entity(ecs, "Camera", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_y(camera_entity, 2);
    neo_api_entity_set_position_z(camera_entity, 6);
    neo_api_entity_set_rotation_x(camera_entity, -15);
    NeoApiCamera3D camera = neo_api_entity_add_camera_3d(camera_entity);
    neo_api_camera_3d_set_fov(camera, 70);
    neo_api_camera_3d_set_far_clip(camera, 500);

    /* Where does the cube's centre appear on screen? */
    NeoApiOptionalScreenPoint3D point = neo_api_camera_3d_world_to_screen(camera, (NeoApiVec3){0, 0, 0});
    if (point.has_value) {
        char text[128];
        snprintf(text, sizeof text, "cube at pixel %g %g depth %g visible %d",
                 point.value.x, point.value.y, point.value.z, point.value.visible);
        neo_print(text);
    }
}
```

== C++

```cpp
#include <string>
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    EcsModule world = ecs();
    Entity cube = world.new_entity("Cube", world.root());
    auto mesh = cube.add_component(core().mesh_renderer_3d());
    mesh.set_primitive("cube");

    // 6 units behind the cube (+Z), 2 units up, tilted 15 degrees down.
    Entity camera_entity = world.new_entity("Camera", world.root());
    camera_entity.set_y(2);
    camera_entity.set_position_z(6);
    camera_entity.set_rotation_x(-15);
    auto camera = camera_entity.add_component(core().camera_3d());
    camera.set_fov(70);
    camera.set_far_clip(500);

    // Where does the cube's centre appear on screen?
    if (auto point = camera.world_to_screen(Vec3{0, 0, 0})) {
        neo::print("cube at pixel " + std::to_string(point->x) + " " + std::to_string(point->y) +
                   " depth " + std::to_string(point->z) + " visible " + std::to_string(point->visible));
    }
}
```

:::

Prints `cube at pixel 480 293.1 depth 6.31 visible true` in a 960 × 540 window:
the cube is centred horizontally and slightly below the middle, because the
camera looks 15° down while the cube is about 18° below it.

## Orientation

Rotation comes from the entity's `rotation_x`, `rotation_y`, `rotation_z` in
degrees, including parents:

| Change | Effect |
| --- | --- |
| `rotation_y` increases | Turns left (counter-clockwise seen from above). At `0` the camera looks along -Z. |
| `rotation_x` increases | Tilts up. Negative values look down. |
| `rotation_z` | Rolls the view around its forward axis. |

Entity scale is ignored: a camera under a scaled parent is not stretched.

## Which camera renders

1. A camera you selected with `SetActive()` renders while it stays enabled and attached.
2. Otherwise the first enabled Camera3D updated in the frame renders
   (entity/component order).
3. With no enabled Camera3D, the scene renders from a default camera at
   `(0, 0, 5)` looking along -Z with `fov = 60`.

## Fields

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `enabled` | `boolean` | `true` | A disabled camera never renders and cannot be activated. |
| `projection` | `"perspective"` \| `"orthographic"` | `"perspective"` | Any value other than `"orthographic"` (case-insensitive) means perspective. |
| `fov` | `number` | `60` | **Vertical** field of view in degrees. Clamped to `1..179`. The horizontal angle follows the window's aspect ratio. Perspective only. |
| `orthographic_size` | `number` | `10` | **Half** the visible height in world units (the view is `2 × orthographic_size` tall). Orthographic only. Minimum `0.0001`. |
| `near_clip` | `number` | `0.1` | Nearest visible distance. Minimum `0.0001`. |
| `far_clip` | `number` | `1000` | Farthest visible distance. |
| `render_mask` | `number` | `2147483647` | 31-bit layer mask. An entity with [RenderLayer3D](component-renderlayer3d.md) is drawn only if its mask shares a bit with this one. Bit 31 and above are ignored. |

## Methods

| Method | Returns | Behaviour |
| --- | --- | --- |
| `SetActive()` (`setActive`) | `boolean` | Makes this the rendering camera from now on. Returns `false`, changing nothing, if the camera is disabled or not attached. |
| `IsActive()` (`isActive`) | `boolean` | `true` if this camera rendered (or was activated) most recently. |
| `worldToScreen(point)` | `{ x, y, z, visible }` or `nil` | Projects a world point. `x`, `y` are logical window pixels from the top-left. `z` is the distance in front of the camera in world units. `visible` is `true` when the point is inside the view and between the clip planes. Returns `nil` for points behind a perspective camera. |
| `screenToWorld(point)` | `{ x, y, z }` | The inverse: `point.x`, `point.y` in pixels and `point.z` as the distance in front of the camera. Raises an error if any coordinate is not finite. |

`point` is a `Vec3`: a table/dict/object with `x`, `y`, `z` in Luau, Python,
JavaScript and TypeScript; `new Vec3(x, y, z)` in C#; `Vec3 { x, y, z }` in Rust and
C++; `(NeoApiVec3){x, y, z}` in C.

## Edge cases

- **Two enabled cameras without `SetActive`.** The one that comes first in
  update order renders. Order follows entity creation, so call `SetActive()` when
  more than one camera is enabled.
- **Disabling or removing the active camera** falls back to the first enabled
  camera on the next frame, or to the default camera.
- **`IsActive()` right after you add a camera** is `false` until the next frame
  has rendered, unless you call `SetActive()`.
- **`worldToScreen` uses the current window size**, so results change when the
  window is resized. Points on screen but beyond `far_clip` have `visible = false`.
- **Orthographic `screenToWorld`** ignores perspective: `z` only moves the point
  along the view direction.
- **2D projects** use [Camera](component-camera.md) instead. A 3D project can show
  2D UI on top with [ScreenSpace](component-screenspace.md).

## Related pages

- [Pose and Vec3](pose.md): find out where a camera looks, or make it look at something.
- [MouseLook3D](component-mouselook3d.md): rotate a camera with the mouse.
- [RenderLayer3D](component-renderlayer3d.md) and [Visibility3D](component-visibility3d.md): hide entities per camera.
- [First-person controller](recipe-fps-controller.md).

<!-- page: component-light3d | Light3D -->
# Light3D

A light source for 3D scenes: **point** (a bulb, shines in all directions),
**spot** (a cone), or **directional** (the sun: parallel rays, no position). It
lights [MeshRenderer3D](component-meshrenderer3d.md) surfaces with physically
based shading and can cast shadows.

## Example

::: tabs
== Luau

```luau
-- Sunlight: only rotation matters. -60 degrees pitch points it steeply down.
local sun = ecs.newEntity("Sun", ecs.root)
sun.rotation_x = -60
sun.rotation_y = 30
local sunLight = sun:AddComponent(core.Light3D)
sunLight.kind = "directional"
sunLight.intensity = 1.2
sunLight.color = Color4(255, 244, 229)

-- A spotlight 4 units up, pointing straight down, lighting a 10-unit radius.
local lamp = ecs.newEntity("Lamp", ecs.root)
lamp.y = 4
lamp.rotation_x = -90
local spot = lamp:AddComponent(core.Light3D)
spot.kind = "spot"
spot.intensity = 3
spot.range = 10
spot.spot_angle = 50
spot.spot_inner_angle = 30
spot.color = Color4(255, 200, 150)
```

== Python

```python
from neolove import Color4, core, ecs

# Sunlight: only rotation matters. -60 degrees pitch points it steeply down.
sun = ecs.newEntity("Sun", ecs.root)
sun.rotation_x = -60
sun.rotation_y = 30
sun_light = sun.AddComponent(core.Light3D)
sun_light.kind = "directional"
sun_light.intensity = 1.2
sun_light.color = Color4(255, 244, 229)

# A spotlight 4 units up, pointing straight down, lighting a 10-unit radius.
lamp = ecs.newEntity("Lamp", ecs.root)
lamp.y = 4
lamp.rotation_x = -90
spot = lamp.AddComponent(core.Light3D)
spot.kind = "spot"
spot.intensity = 3
spot.range = 10
spot.spot_angle = 50
spot.spot_inner_angle = 30
spot.color = Color4(255, 200, 150)
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        // Sunlight: only rotation matters. -60 degrees pitch points it steeply down.
        Entity sun = game.Ecs.NewEntity("Sun", game.Ecs.Root);
        sun.RotationX = -60;
        sun.RotationY = 30;
        Light3D sunLight = sun.AddComponent(game.Core.Light3D);
        sunLight.Kind = "directional";
        sunLight.Intensity = 1.2;
        sunLight.Color = new Color4Value(255, 244, 229, 255);

        // A spotlight 4 units up, pointing straight down, lighting a 10-unit radius.
        Entity lamp = game.Ecs.NewEntity("Lamp", game.Ecs.Root);
        lamp.Y = 4;
        lamp.RotationX = -90;
        Light3D spot = lamp.AddComponent(game.Core.Light3D);
        spot.Kind = "spot";
        spot.Intensity = 3;
        spot.Range = 10;
        spot.SpotAngle = 50;
        spot.SpotInnerAngle = 30;
        spot.Color = new Color4Value(255, 200, 150, 255);
    }
}
```

== JavaScript

```javascript
// Sunlight: only rotation matters. -60 degrees pitch points it steeply down.
const sun = ecs.newEntity("Sun", ecs.root);
sun.rotation_x = -60;
sun.rotation_y = 30;
const sunLight = sun.AddComponent(core.Light3D);
sunLight.kind = "directional";
sunLight.intensity = 1.2;
sunLight.color = Color4(255, 244, 229);

// A spotlight 4 units up, pointing straight down, lighting a 10-unit radius.
const lamp = ecs.newEntity("Lamp", ecs.root);
lamp.y = 4;
lamp.rotation_x = -90;
const spot = lamp.AddComponent(core.Light3D);
spot.kind = "spot";
spot.intensity = 3;
spot.range = 10;
spot.spot_angle = 50;
spot.spot_inner_angle = 30;
spot.color = Color4(255, 200, 150);
```

== TypeScript

```typescript
// Sunlight: only rotation matters. -60 degrees pitch points it steeply down.
const sun = ecs.newEntity("Sun", ecs.root);
sun.rotation_x = -60;
sun.rotation_y = 30;
const sunLight = sun.AddComponent(core.Light3D);
sunLight.kind = "directional";
sunLight.intensity = 1.2;
sunLight.color = Color4(255, 244, 229);

// A spotlight 4 units up, pointing straight down, lighting a 10-unit radius.
const lamp = ecs.newEntity("Lamp", ecs.root);
lamp.y = 4;
lamp.rotation_x = -90;
const spot = lamp.AddComponent(core.Light3D);
spot.kind = "spot";
spot.intensity = 3;
spot.range = 10;
spot.spot_angle = 50;
spot.spot_inner_angle = 30;
spot.color = Color4(255, 200, 150);
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let ecs = ecs()?;
    // Sunlight: only rotation matters. -60 degrees pitch points it steeply down.
    let sun = ecs.new_entity("Sun", Some(&ecs.root()?), None, None)?;
    sun.set_rotation_x(-60.0)?;
    sun.set_rotation_y(30.0)?;
    let sun_light = sun.add_component(&core()?.light_3d()?)?;
    sun_light.set_kind("directional")?;
    sun_light.set_intensity(1.2)?;
    sun_light.set_color(&Color4Value { r: 255.0, g: 244.0, b: 229.0, a: 255.0 })?;

    // A spotlight 4 units up, pointing straight down, lighting a 10-unit radius.
    let lamp = ecs.new_entity("Lamp", Some(&ecs.root()?), None, None)?;
    lamp.set_y(4.0)?;
    lamp.set_rotation_x(-90.0)?;
    let spot = lamp.add_component(&core()?.light_3d()?)?;
    spot.set_kind("spot")?;
    spot.set_intensity(3.0)?;
    spot.set_range(10.0)?;
    spot.set_spot_angle(50.0)?;
    spot.set_spot_inner_angle(30.0)?;
    spot.set_color(&Color4Value { r: 255.0, g: 200.0, b: 150.0, a: 255.0 })?;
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
    /* Sunlight: only rotation matters. -60 degrees pitch points it steeply down. */
    NeoApiEntity sun = neo_api_ecs_module_new_entity(ecs, "Sun", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_rotation_x(sun, -60);
    neo_api_entity_set_rotation_y(sun, 30);
    NeoApiLight3D sun_light = neo_api_entity_add_light_3d(sun);
    neo_api_light_3d_set_kind(sun_light, NEO_API_LIGHT_3D_KIND_DIRECTIONAL);
    neo_api_light_3d_set_intensity(sun_light, 1.2);
    neo_api_light_3d_set_color(sun_light, (NeoApiColor4Value){255, 244, 229, 255});

    /* A spotlight 4 units up, pointing straight down, lighting a 10-unit radius. */
    NeoApiEntity lamp = neo_api_ecs_module_new_entity(ecs, "Lamp", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_y(lamp, 4);
    neo_api_entity_set_rotation_x(lamp, -90);
    NeoApiLight3D spot = neo_api_entity_add_light_3d(lamp);
    neo_api_light_3d_set_kind(spot, NEO_API_LIGHT_3D_KIND_SPOT);
    neo_api_light_3d_set_intensity(spot, 3);
    neo_api_light_3d_set_range(spot, 10);
    neo_api_light_3d_set_spot_angle(spot, 50);
    neo_api_light_3d_set_spot_inner_angle(spot, 30);
    neo_api_light_3d_set_color(spot, (NeoApiColor4Value){255, 200, 150, 255});
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    EcsModule world = ecs();
    // Sunlight: only rotation matters. -60 degrees pitch points it steeply down.
    Entity sun = world.new_entity("Sun", world.root());
    sun.set_rotation_x(-60);
    sun.set_rotation_y(30);
    auto sun_light = sun.add_component(core().light_3d());
    sun_light.set_kind("directional");
    sun_light.set_intensity(1.2);
    sun_light.set_color(Color4Value{255, 244, 229, 255});

    // A spotlight 4 units up, pointing straight down, lighting a 10-unit radius.
    Entity lamp = world.new_entity("Lamp", world.root());
    lamp.set_y(4);
    lamp.set_rotation_x(-90);
    auto spot = lamp.add_component(core().light_3d());
    spot.set_kind("spot");
    spot.set_intensity(3);
    spot.set_range(10);
    spot.set_spot_angle(50);
    spot.set_spot_inner_angle(30);
    spot.set_color(Color4Value{255, 200, 150, 255});
}
```

:::

## Position and direction

- Point and spot lights shine from the entity's world position.
- Spot and directional lights shine along the entity's local **-Z** axis, the
  same way a [Camera3D](component-camera3d.md) looks. With all rotations `0` they
  shine horizontally toward -Z. `rotation_x = -90` points straight down.
- A directional light ignores position: moving it changes nothing.

## Fields

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `kind` | `"point"` \| `"spot"` \| `"directional"` | `"point"` | Case-insensitive. `"sun"` means directional and `"spotlight"` means spot. Any other text means point. |
| `color` | `Color4Value` | `Color4(255, 255, 255)` | Light colour. Alpha is ignored. |
| `intensity` | `number` | `1` | Brightness multiplier. Negative values are treated as `0`. |
| `range` | `number` | `10` | Point/spot only. Distance in world units at which the light reaches zero. Minimum `0.0001`. |
| `falloff` | `number` | `2` | Point/spot only. Shape of the fade toward `range`; see below. Clamped to `0.1..16`. |
| `spot_angle` | `number` | `45` | Spot only. **Full** cone angle in degrees, edge to edge. Clamped to `0.1..179`. |
| `spot_inner_angle` | `number` | `-1` | Spot only. Full angle of the fully lit centre, in degrees. Between it and `spot_angle` the light fades out. `-1` (any negative value) uses `spot_softness` instead. Clamped to at most `spot_angle`. |
| `spot_softness` | `number` | `0.15` | Spot only, used when `spot_inner_angle < 0`. `0` is a hard edge, values near `1` fade from the centre. Clamped to `0..1`. |
| `specular_strength` | `number` | `1` | Scales the highlights (shiny reflections) only. Clamped to `0..4`. |
| `casts_shadows` | `boolean` | `true` | Whether this light casts shadows. |
| `shadow_strength` | `number` | `1` | `0` = invisible shadows, `1` = full. Clamped to `0..1`. |
| `shadow_softness` | `number` | `1` | Blur of shadow edges. Clamped to `0..3`. |
| `shadow_bias` | `number` | `0.0005` | Depth offset that prevents striped "shadow acne". Raise it if surfaces shadow themselves; lower it if shadows detach from objects. Clamped to `0..0.1`. |
| `shadow_distance` | `number` | `100` | Directional only. How far from the camera shadows are drawn, in world units. Clamped to `1..10000`. |
| `shadow_near_clip` | `number` | `0` | Point/spot only. Near plane of the shadow map in world units. `0` chooses automatically. |
| `visible` | `boolean` | `true` | `false` turns the light off. |

Out-of-range values are clamped when the light is drawn; the field keeps the value
you wrote.

## How brightness fades

For point and spot lights, a surface at distance `d` receives

`intensity × (1 - (d / range)²) ^ falloff`

of the light, which is exactly `0` at `range` and beyond. `falloff = 2` (default)
fades smoothly; higher values keep the light concentrated near the source; values
below `1` keep it bright almost up to `range`. Directional lights do not fade.

## Edge cases

- **No lights at all.** Meshes are drawn with a neutral built-in studio lighting
  so they stay visible. Adding the first Light3D switches to real lighting, so
  scenes can get darker when you add a weak light.
- **Hidden entities.** A light on an entity hidden by
  [Visibility3D](component-visibility3d.md), or excluded by the active camera's
  `render_mask` through [RenderLayer3D](component-renderlayer3d.md), does not light
  anything.
- **Spot cone at 179°** is the widest allowed. For light in every direction use
  a point light.
- **`spot_inner_angle` larger than `spot_angle`** is treated as `spot_angle`: a
  hard-edged cone.
- **Many lights.** On the Vulkan backend at most 64 lights affect one mesh.
- **Light3D has no `enabled` field.** Use `visible = false`, or remove the component.

## Related pages

- [MeshRenderer3D](component-meshrenderer3d.md): `casts_shadows`, `receives_shadows`, materials.
- [Environment3D](component-environment3d.md): ambient light, fog, sky and shadow tint.
- [2D Lighting](lighting.md#2d-lighting): lights for 2D projects.

<!-- page: component-reflectionprobe3d | ReflectionProbe3D -->
# ReflectionProbe3D

Provide local, authored cubemap reflections for builtin PBR meshes.

Assign an existing cubemap handle, or all six image faces, before the probe can contribute.

## Example

Run this in a 3D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("ReflectionProbe3D example", ecs.root, 0, 1)
entity.position_z = -5
local component = entity:AddComponent(core.ReflectionProbe3D)
component.size_x = 12
component.size_y = 5
component.size_z = 9
component.blend_distance = 1.5
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("ReflectionProbe3D example", ecs.root, 0, 1)
entity.position_z = -5
component = entity.AddComponent(core.ReflectionProbe3D)
component.size_x = 12
component.size_y = 5
component.size_z = 9
component.blend_distance = 1.5
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("ReflectionProbe3D example", game.Ecs.Root, 0, 1);
        entity.PositionZ = -5;
        var component = entity.AddComponent(game.Core.ReflectionProbe3D);
        component.SizeX = 12;
        component.SizeY = 5;
        component.SizeZ = 9;
        component.BlendDistance = 1.5;
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("ReflectionProbe3D example", ecs.root, 0, 1);
entity.position_z = -5;
const component = entity.AddComponent(core.ReflectionProbe3D);
component.size_x = 12;
component.size_y = 5;
component.size_z = 9;
component.blend_distance = 1.5;
```

== TypeScript

```typescript
const entity = ecs.newEntity("ReflectionProbe3D example", ecs.root, 0, 1);
entity.position_z = -5;
const component = entity.AddComponent(core.ReflectionProbe3D);
component.size_x = 12;
component.size_y = 5;
component.size_z = 9;
component.blend_distance = 1.5;
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("ReflectionProbe3D example", Some(&world.root()?), Some(0.0), Some(1.0))?;
    entity.set_position_z(-5.0)?;
    let component = entity.add_component(&core()?.reflection_probe_3d()?)?;
    component.set("size_x", 12.0)?;
    component.set("size_y", 5.0)?;
    component.set("size_z", 9.0)?;
    component.set("blend_distance", 1.5)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "ReflectionProbe3D example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(0), neo_api_optional_number_some(1));
    neo_api_entity_set_position_z(entity, -5);
    NeoApiReflectionProbe3D component = neo_api_entity_add_reflection_probe_3d(entity);
    neo_set(component.raw, "size_x", neo_number(12));
    neo_set(component.raw, "size_y", neo_number(5));
    neo_set(component.raw, "size_z", neo_number(9));
    neo_set(component.raw, "blend_distance", neo_number(1.5));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("ReflectionProbe3D example", world.root(), 0, 1);
    entity.set_position_z(-5);
    auto component = entity.add_component(core().reflection_probe_3d());
    component.set("size_x", 12);
    component.set("size_y", 5);
    component.set("size_z", 9);
    component.set("blend_distance", 1.5);
}
```
:::

## Fields and behavior

| Fields | Default | Meaning |
| --- | --- | --- |
| `enabled`, `visible` | true | Whether the probe participates. |
| `cubemap` | nil | Assigned cubemap handle. |
| `positive_x`, `negative_x`, `positive_y`, `negative_y`, `positive_z`, `negative_z` | nil | The six cubemap face images. |
| `size_x/y/z` | 10 each | Local influence volume dimensions. |
| `blend_distance` | 1 | World-space edge fade distance. |
| `intensity` | 1 | Local environment strength. |
| `rotation` | 0 | Cubemap rotation in degrees. |
| `priority` | 0 | Signed integer priority, clamped to the 32-bit range. |

The component has no public methods or callback events. A probe without an assigned cubemap is inactive. See the reference for partial face handling, overlapping volumes and renderer support.

## Reference

`ReflectionProbe3D` supplies an authored local cubemap to built-in PBR meshes
inside a finite influence volume. Assign either a live `cubemap` handle in a
script or all six face properties (`positive_x`, `negative_x`, `positive_y`,
`negative_y`, `positive_z`, and `negative_z`) through the Inspector. Supplying
only some faces raises an actionable missing-face error; no faces leaves the
probe inactive.

The entity's hierarchy-resolved transform moves, rotates, and scales the
authored volume. Runtime selection tests the center of each receiving mesh's
transformed bounds against the conservative world AABB. Higher `priority`
wins overlapping volumes; ties prefer the greatest interior blend weight,
then nearest probe center and a stable source id. `blend_distance` fades local
lighting into the global `Environment3D` at volume edges. Visibility ancestry,
`visible`, `enabled`, `RenderLayer3D`, and the active camera mask are applied
before a probe is queued, so unloading or hiding it cannot leave stale light.

Software, ordinary Web, and native Vulkan built-in PBR paths share this
selection and blend policy. The Scene lighting panel can add/select a probe,
its Inspector persists all six image paths and settings, and the editor-only
**Reflection Probe Volumes** diagnostic shows the transformed influence box.
Embedded Game View remains the exact runtime visual authority; Scene View
currently visualizes the volume rather than duplicating the runtime IBL pass.

Probes currently consume assigned cubemaps. Current limits include assigned cubemaps only. Runtime scene capture/baking,
irradiance/specular filtering, float-HDR faces, parallax-corrected box
projection, per-pixel volume selection and built-in probe bindings for custom
shaders are unsupported. A rotated probe's conservative AABB can influence corners
outside the authored oriented box.

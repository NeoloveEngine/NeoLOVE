<!-- page: component-lodgroup3d | LODGroup3D -->
# LODGroup3D

Switch an entity’s mesh detail by distance from the active camera.

Attach this to the same entity as a MeshRenderer3D. Assign mesh paths for the desired levels.

## Example

Run this in a 3D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("LODGroup3D example", ecs.root, 0, 1)
entity.position_z = -5
local component = entity:AddComponent(core.LODGroup3D)
component.lod1_distance = 20
component.lod2_distance = 50
component.cull_distance = 100
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("LODGroup3D example", ecs.root, 0, 1)
entity.position_z = -5
component = entity.AddComponent(core.LODGroup3D)
component.lod1_distance = 20
component.lod2_distance = 50
component.cull_distance = 100
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("LODGroup3D example", game.Ecs.Root, 0, 1);
        entity.PositionZ = -5;
        var component = entity.AddComponent(game.Core.LODGroup3D);
        component.Lod1Distance = 20;
        component.Lod2Distance = 50;
        component.CullDistance = 100;
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("LODGroup3D example", ecs.root, 0, 1);
entity.position_z = -5;
const component = entity.AddComponent(core.LODGroup3D);
component.lod1_distance = 20;
component.lod2_distance = 50;
component.cull_distance = 100;
```

== TypeScript

```typescript
const entity = ecs.newEntity("LODGroup3D example", ecs.root, 0, 1);
entity.position_z = -5;
const component = entity.AddComponent(core.LODGroup3D);
component.lod1_distance = 20;
component.lod2_distance = 50;
component.cull_distance = 100;
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("LODGroup3D example", Some(&world.root()?), Some(0.0), Some(1.0))?;
    entity.set_position_z(-5.0)?;
    let component = entity.add_component(&core()?.lod_group_3d()?)?;
    component.set("lod1_distance", 20.0)?;
    component.set("lod2_distance", 50.0)?;
    component.set("cull_distance", 100.0)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "LODGroup3D example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(0), neo_api_optional_number_some(1));
    neo_api_entity_set_position_z(entity, -5);
    NeoApiLODGroup3D component = neo_api_entity_add_lod_group_3d(entity);
    neo_set(component.raw, "lod1_distance", neo_number(20));
    neo_set(component.raw, "lod2_distance", neo_number(50));
    neo_set(component.raw, "cull_distance", neo_number(100));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("LODGroup3D example", world.root(), 0, 1);
    entity.set_position_z(-5);
    auto component = entity.add_component(core().lod_group_3d());
    component.set("lod1_distance", 20);
    component.set("lod2_distance", 50);
    component.set("cull_distance", 100);
}
```
:::

## Fields and behavior

| Field | Default | Meaning |
| --- | --- | --- |
| `enabled` | true | Enables distance-based selection for the sibling mesh. |
| `lod0_mesh`, `lod1_mesh`, `lod2_mesh` | empty | Project-relative mesh files. |
| `lod1_distance`, `lod2_distance`, `cull_distance` | 20, 50, 100 | Thresholds in world units. |
| `force_level` | automatic | automatic, lod0, lod1, lod2 or culled. |
| `active_level`, `camera_distance` | 0, 0 | Computed selected level and distance. |

There are no public methods or callbacks. The renderer resolves LOD membership each frame.

## Reference

Attach `LODGroup3D` to an entity with `MeshRenderer3D` to select geometry using
distance from the active runtime camera:

The ranges are `[0, lod1)`, `[lod1, lod2)`, `[lod2, cull)`, then culled.
Non-finite values use defaults; negative and reversed thresholds are normalized
to a non-negative monotonic sequence. Empty mesh slots fall back toward LOD 0,
and an empty LOD 0 inherits `MeshRenderer3D.mesh_path`. `force_level` is a live
runtime override and bypasses distance selection, including forced culling.
After `MeshRenderer3D.update`, `active_level` reports the resolved populated
level (`-1` while culled) and `camera_distance` reports the measured distance.

The Scene View uses the same selector, fallback rules, entity world transform,
and camera distance as the runtime. Its editor-only **LOD State** diagnostic
draws the sanitized range spheres and resolved level. Preview rendering and the
diagnostic never serialize the runtime-observed fields or dirty the scene.
Because LOD selection is camera-dependent, an enabled group bypasses the
static-mesh preparation shortcut and is evaluated on every runtime frame.

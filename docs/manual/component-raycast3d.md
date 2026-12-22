<!-- page: component-raycast3d | Raycast3D -->
# Raycast3D

Perform a local-space ray query against 3D colliders and expose hit results.

Place this entity above a floor with a Collider3D to query the ground.

## Example

Run this in a 3D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("Raycast3D example", ecs.root, 0, 1)
entity.position_z = -5
local component = entity:AddComponent(core.Raycast3D)
component.direction_y = -1
component.direction_z = 0
component.max_distance = 2.5
component.include_triggers = false
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("Raycast3D example", ecs.root, 0, 1)
entity.position_z = -5
component = entity.AddComponent(core.Raycast3D)
component.direction_y = -1
component.direction_z = 0
component.max_distance = 2.5
component.include_triggers = False
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("Raycast3D example", game.Ecs.Root, 0, 1);
        entity.PositionZ = -5;
        var component = entity.AddComponent(game.Core.Raycast3D);
        component.DirectionY = -1;
        component.DirectionZ = 0;
        component.MaxDistance = 2.5;
        component.IncludeTriggers = false;
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("Raycast3D example", ecs.root, 0, 1);
entity.position_z = -5;
const component = entity.AddComponent(core.Raycast3D);
component.direction_y = -1;
component.direction_z = 0;
component.max_distance = 2.5;
component.include_triggers = false;
```

== TypeScript

```typescript
const entity = ecs.newEntity("Raycast3D example", ecs.root, 0, 1);
entity.position_z = -5;
const component = entity.AddComponent(core.Raycast3D);
component.direction_y = -1;
component.direction_z = 0;
component.max_distance = 2.5;
component.include_triggers = false;
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("Raycast3D example", Some(&world.root()?), Some(0.0), Some(1.0))?;
    entity.set_position_z(-5.0)?;
    let component = entity.add_component(&core()?.raycast_3d()?)?;
    component.set("direction_y", -1.0)?;
    component.set("direction_z", 0.0)?;
    component.set("max_distance", 2.5)?;
    component.set("include_triggers", false)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "Raycast3D example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(0), neo_api_optional_number_some(1));
    neo_api_entity_set_position_z(entity, -5);
    NeoApiRaycast3D component = neo_api_entity_add_raycast_3d(entity);
    neo_set(component.raw, "direction_y", neo_number(-1));
    neo_set(component.raw, "direction_z", neo_number(0));
    neo_set(component.raw, "max_distance", neo_number(2.5));
    neo_set(component.raw, "include_triggers", neo_bool(false));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("Raycast3D example", world.root(), 0, 1);
    entity.set_position_z(-5);
    auto component = entity.add_component(core().raycast_3d());
    component.set("direction_y", -1);
    component.set("direction_z", 0);
    component.set("max_distance", 2.5);
    component.set("include_triggers", false);
}
```
:::

## Fields and behavior

| Field | Default | Meaning |
| --- | --- | --- |
| `enabled` | true | Query on update. |
| `offset_x/y/z` | 0,0,0 | Local origin offset. |
| `direction_x/y/z` | 0,0,-1 | Local direction; transformed and normalized before casting. |
| `max_distance` | 100 | Maximum travel distance in world units. |
| `layer`, `mask` | 1, 4294967295 | Collision layer and allowed mask bits. |
| `include_triggers`, `exclude_self` | true, true | Include trigger colliders; ignore the owning entity. |
| `hit`, `hit_entity_id`, `hit_distance` | false, nil, 0 | Whether a hit occurred, entity ID and distance. |
| `hit_x/y/z`, `normal_x/y/z` | 0 each | Last hit position and world normal. |

`cast()` returns a Physics3DRaycastHit or nil and updates these fields immediately.
`setOnHit(callback)` registers a callback with the hit record, or clears it with
nil. A hit callback fires on each successful cast, including automatic updates.
The component and the global `physics3d.raycast` both default `include_triggers` to `true`. For `physics3d.raycast`, that default applies when the options argument is omitted and when an options table leaves out `include_triggers`.

On a miss or disabled cast, hit becomes false, ID becomes nil and distance resets
to zero. Position and normal fields retain their last values, so check hit first.

## Reference

`Raycast3D` is an authorable local-space query component backed by the same
native collider registry as `physics3d.raycast`. The Inspector exposes origin
offset, direction, maximum distance, layer/mask, trigger inclusion, and
self-exclusion. Each runtime update refreshes `hit`, `hit_entity_id`, hit
position, distance, and normal; `cast()` performs the same query immediately.

The independently switchable Raycasts Scene View overlay draws the authored
world-space query without changing the component or simulating runtime state.

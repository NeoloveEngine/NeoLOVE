<!-- page: component-renderlayer3d | RenderLayer3D -->
# RenderLayer3D

Assign 3D render membership bits for camera filtering.

Attach to a rendered 3D entity, and configure the active Camera3D.render_mask to include the chosen bit.

## Example

Run this in a 3D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("RenderLayer3D example", ecs.root, 0, 1)
entity.position_z = -5
local component = entity:AddComponent(core.RenderLayer3D)
component.mask = 2
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("RenderLayer3D example", ecs.root, 0, 1)
entity.position_z = -5
component = entity.AddComponent(core.RenderLayer3D)
component.mask = 2
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("RenderLayer3D example", game.Ecs.Root, 0, 1);
        entity.PositionZ = -5;
        var component = entity.AddComponent(game.Core.RenderLayer3D);
        component.Mask = 2;
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("RenderLayer3D example", ecs.root, 0, 1);
entity.position_z = -5;
const component = entity.AddComponent(core.RenderLayer3D);
component.mask = 2;
```

== TypeScript

```typescript
const entity = ecs.newEntity("RenderLayer3D example", ecs.root, 0, 1);
entity.position_z = -5;
const component = entity.AddComponent(core.RenderLayer3D);
component.mask = 2;
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("RenderLayer3D example", Some(&world.root()?), Some(0.0), Some(1.0))?;
    entity.set_position_z(-5.0)?;
    let component = entity.add_component(&core()?.render_layer_3d()?)?;
    component.set("mask", 2.0)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "RenderLayer3D example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(0), neo_api_optional_number_some(1));
    neo_api_entity_set_position_z(entity, -5);
    NeoApiRenderLayer3D component = neo_api_entity_add_render_layer_3d(entity);
    neo_set(component.raw, "mask", neo_number(2));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("RenderLayer3D example", world.root(), 0, 1);
    entity.set_position_z(-5);
    auto component = entity.add_component(core().render_layer_3d());
    component.set("mask", 2);
}
```
:::

## Fields and behavior

| Field | Default | Meaning |
| --- | --- | --- |
| `enabled` | true | Apply membership. |
| `mask` | 1 | Render membership bitmask. |

`matchesMask(cameraOrMask)` (alias `MatchesMask`) returns whether any membership
bit overlaps the specified camera's render_mask or a numeric mask. Masks use
31 bits. A mask of zero overlaps nothing; multiple selected bits match any
shared bit. Invalid argument types raise an error. A camera table without a
render_mask uses all supported layers.

The engine applies visibility and render masks to 3D visuals, independently of
logical Layer metadata and physics collision layers. Disabling the component
removes its filtering rule. See [Visibility3D](component-visibility3d.md) and
[Camera3D](component-camera3d.md).

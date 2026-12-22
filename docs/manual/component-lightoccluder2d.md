<!-- page: component-lightoccluder2d | LightOccluder2D -->
# LightOccluder2D

Use entity bounds as a light-blocking shape for shadows and ambient occlusion.

Enable 2D lighting and shadows, add a light, and attach the component to an obstacle.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("LightOccluder2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
local component = entity:AddComponent(core.LightOccluder2D)
component.visible = true
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("LightOccluder2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
component = entity.AddComponent(core.LightOccluder2D)
component.visible = True
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("LightOccluder2D example", game.Ecs.Root, 80, 80);
        entity.SizeX = 200;
        entity.SizeY = 80;
        var component = entity.AddComponent(game.Core.LightOccluder2D);
        component.Visible = true;
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("LightOccluder2D example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.LightOccluder2D);
component.visible = true;
```

== TypeScript

```typescript
const entity = ecs.newEntity("LightOccluder2D example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.LightOccluder2D);
component.visible = true;
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("LightOccluder2D example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(200.0)?;
    entity.set_size_y(80.0)?;
    let component = entity.add_component(&core()?.light_occluder_2d()?)?;
    component.set("visible", true)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "LightOccluder2D example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 200);
    neo_api_entity_set_size_y(entity, 80);
    NeoApiLightOccluder2D component = neo_api_entity_add_light_occluder_2d(entity);
    neo_set(component.raw, "visible", neo_bool(true));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("LightOccluder2D example", world.root(), 80, 80);
    entity.set_size_x(200);
    entity.set_size_y(80);
    auto component = entity.add_component(core().light_occluder_2d());
    component.set("visible", true);
}
```
:::

## Reference

`core.LightOccluder2D` marks an entity as a shadow caster. It uses the entity's
bounds (position, size, and rotation) as an occluder that blocks lights and
contributes to ambient occlusion. It works on any entity, including one drawn
with a `Sprite2D`, `Shape2D`, or `Spritebox2D`.

| Field | Default | Meaning |
| --- | --- | --- |
| `shape` | `"box"` | `"box"` uses the rotated rectangle; `"circle"` treats the bounds as an ellipse. |
| `visible` | `true` | When `false`, the entity stops casting. |

See [Core Components](core.md#core-components) for component attachment and shared fields.

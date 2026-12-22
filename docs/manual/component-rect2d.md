<!-- page: component-rect2d | Rect2D -->
# Rect2D

Draw a solid rectangle using the owning entity’s transformed 2D bounds.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("Rect2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
local component = entity:AddComponent(core.Rect2D)
component.color = Color4(64, 150, 230)
```

== Python

```python
from neolove import core, ecs, Color4

entity = ecs.newEntity("Rect2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
component = entity.AddComponent(core.Rect2D)
component.color = Color4(64, 150, 230)
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("Rect2D example", game.Ecs.Root, 80, 80);
        entity.SizeX = 200;
        entity.SizeY = 80;
        var component = entity.AddComponent(game.Core.Rect2D);
        component.Color = game.Color4(64, 150, 230);
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("Rect2D example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.Rect2D);
component.color = Color4(64, 150, 230);
```

== TypeScript

```typescript
const entity = ecs.newEntity("Rect2D example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.Rect2D);
component.color = Color4(64, 150, 230);
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("Rect2D example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(200.0)?;
    entity.set_size_y(80.0)?;
    let component = entity.add_component(&core()?.rect_2d()?)?;
    component.set("color", color4(64.0, 150.0, 230.0, None)?)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "Rect2D example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 200);
    neo_api_entity_set_size_y(entity, 80);
    NeoApiBaseDrawableComponent component = neo_api_entity_add_rect_2d(entity);
    neo_set(component.raw, "color", neo_api_color4_value_to_value((NeoApiColor4Value){64, 150, 230, 255}));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("Rect2D example", world.root(), 80, 80);
    entity.set_size_x(200);
    entity.set_size_y(80);
    auto component = entity.add_component(core().rect_2d());
    component.set_color(color4(64, 150, 230));
}
```
:::

## Behavior

### Fields

| Field | Type | Default | Behavior |
| --- | --- | --- | --- |
| `color` | `Color4Value` | Opaque white | Tint the rectangle. Alpha 0 skips visible drawing. |
| `visible` | `boolean` | true | Disable drawing when false. |
| `shader` | `ShaderHandle?` | nil | Optional custom shader. |

There are no rectangle-specific methods or events. The entity supplies position, rotation, scale, pivot and dimensions. Non-positive bounds skip rendering. Use Collider2D for collision behavior.

## Reference

**Shared API contract (Luau type notation):**

```luau
export type Rect2D = BaseDrawableComponent
```

Draws a rectangle over the entity's full transformed size. Defaults are the
shared drawable defaults.

See [Core Components](core.md#core-components) for component attachment and shared fields.

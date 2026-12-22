<!-- page: component-entityscaler | EntityScaler -->
# EntityScaler

Lay out an entity relative to its parent using percentage anchors, pivots and pixel offsets.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("EntityScaler example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
local component = entity:AddComponent(core.EntityScaler)
component.x_percent = 0.5
component.y_percent = 0.5
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("EntityScaler example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
component = entity.AddComponent(core.EntityScaler)
component.x_percent = 0.5
component.y_percent = 0.5
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("EntityScaler example", game.Ecs.Root, 80, 80);
        entity.SizeX = 200;
        entity.SizeY = 80;
        var component = entity.AddComponent(game.Core.EntityScaler);
        component.XPercent = 0.5;
        component.YPercent = 0.5;
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("EntityScaler example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.EntityScaler);
component.x_percent = 0.5;
component.y_percent = 0.5;
```

== TypeScript

```typescript
const entity = ecs.newEntity("EntityScaler example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.EntityScaler);
component.x_percent = 0.5;
component.y_percent = 0.5;
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("EntityScaler example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(200.0)?;
    entity.set_size_y(80.0)?;
    let component = entity.add_component(&core()?.entity_scaler()?)?;
    component.set("x_percent", 0.5)?;
    component.set("y_percent", 0.5)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "EntityScaler example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 200);
    neo_api_entity_set_size_y(entity, 80);
    NeoApiEntityScaler component = neo_api_entity_add_entity_scaler(entity);
    neo_set(component.raw, "x_percent", neo_number(0.5));
    neo_set(component.raw, "y_percent", neo_number(0.5));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("EntityScaler example", world.root(), 80, 80);
    entity.set_size_x(200);
    entity.set_size_y(80);
    auto component = entity.add_component(core().entity_scaler());
    component.set("x_percent", 0.5);
    component.set("y_percent", 0.5);
}
```
:::

## Behavior

The percentages are fractions: `0.5` means 50%. Attach before configuring fields and keep a parent entity of the desired size. Every enabled update rewrites transform fields, so scripts that also set those transforms may be overridden.

## Reference

**Shared API contract (Luau type notation):**

```luau
export type EntityScaler = ComponentInstance & {
    enabled: boolean,
    edit_with_percent: boolean,
    editWithPercent: boolean?,
    x_percent: number,
    y_percent: number,
    size_x_percent: number,
    size_y_percent: number,
    xPercent: number?, yPercent: number?,
    sizeXPercent: number?, sizeYPercent: number?,
    percent_x: number?, percent_y: number?,
    percentX: number?, percentY: number?,
    offset_x: number, offset_y: number,
    offsetX: number?, offsetY: number?,
    pivot_x: number, pivot_y: number,
    pivotX: number?, pivotY: number?,
}
```

Every update, when enabled, this layout helper writes the owning entity's
anchors, position, pivots, and optional parent-relative size:

- x/y percentages and pivots are clamped to `0..1`;
- `x_percent` and `y_percent` become entity anchors;
- `offset_x` and `offset_y` become entity local position;
- a positive size percentage multiplies the direct parent's unscaled size;
- a size percentage of zero leaves that dimension unchanged.

Snake case is canonical. Camel aliases and `percent_x`/`percent_y` are read as
fallbacks. Defaults are enabled, percent editing enabled, and all numbers zero.
`edit_with_percent` is editor metadata and does not change the calculation.

See [Core Components](core.md#core-components) for component attachment and shared fields.

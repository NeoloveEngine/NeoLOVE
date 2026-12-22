<!-- page: component-panel | Panel -->
# Panel

Draw a rounded or image-backed panel to organize a 2D interface.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("Panel example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
local component = entity:AddComponent(core.Panel)
component.corner_radius = 12
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("Panel example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
component = entity.AddComponent(core.Panel)
component.corner_radius = 12
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("Panel example", game.Ecs.Root, 80, 80);
        entity.SizeX = 200;
        entity.SizeY = 80;
        var component = entity.AddComponent(game.Core.Panel);
        component.CornerRadius = 12;
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("Panel example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.Panel);
component.corner_radius = 12;
```

== TypeScript

```typescript
const entity = ecs.newEntity("Panel example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.Panel);
component.corner_radius = 12;
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("Panel example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(200.0)?;
    entity.set_size_y(80.0)?;
    let component = entity.add_component(&core()?.panel()?)?;
    component.set("corner_radius", 12.0)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "Panel example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 200);
    neo_api_entity_set_size_y(entity, 80);
    NeoApiPanel component = neo_api_entity_add_panel(entity);
    neo_set(component.raw, "corner_radius", neo_number(12));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("Panel example", world.root(), 80, 80);
    entity.set_size_x(200);
    entity.set_size_y(80);
    auto component = entity.add_component(core().panel());
    component.set("corner_radius", 12);
}
```
:::

## Behavior

See [panel image fields](ui-components.md#panel-image-fields) for nine-slice background behavior.

## Reference

**Shared API contract (Luau type notation):**

```luau
export type Panel = BaseDrawableComponent & {
    background_color: Color4Value,
    border_color: Color4Value,
    border_width: number,
    corner_radius: number,
    background_image: ImageHandle?,
    slice_left: number,
    slice_right: number,
    slice_top: number,
    slice_bottom: number,
    borderWidth: number?,
    cornerRadius: number?,
    sliceLeft: number?,
    sliceRight: number?,
    sliceTop: number?,
    sliceBottom: number?,
}
export type Frame = Panel
```

Defaults: background `[37,37,38,255]`, border `[69,69,69,255]`, border width
`1`, radius `4`, no image, and zero slices. `Frame` is the same prototype.

See [Core Components](core.md#core-components) for component attachment and shared fields.

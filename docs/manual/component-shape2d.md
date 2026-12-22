<!-- page: component-shape2d | Shape2D -->
# Shape2D

Draw a filled rectangle, ellipse/circle or right triangle, independently of physics colliders.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("Shape2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
local component = entity:AddComponent(core.Shape2D)
component.shape = "circle"
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("Shape2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
component = entity.AddComponent(core.Shape2D)
component.shape = "circle"
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("Shape2D example", game.Ecs.Root, 80, 80);
        entity.SizeX = 200;
        entity.SizeY = 80;
        var component = entity.AddComponent(game.Core.Shape2D);
        component.Shape = "circle";
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("Shape2D example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.Shape2D);
component.shape = "circle";
```

== TypeScript

```typescript
const entity = ecs.newEntity("Shape2D example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.Shape2D);
component.shape = "circle";
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("Shape2D example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(200.0)?;
    entity.set_size_y(80.0)?;
    let component = entity.add_component(&core()?.shape_2d()?)?;
    component.set("shape", "circle")?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "Shape2D example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 200);
    neo_api_entity_set_size_y(entity, 80);
    NeoApiShape2D component = neo_api_entity_add_shape_2d(entity);
    neo_set(component.raw, "shape", neo_string("circle"));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("Shape2D example", world.root(), 80, 80);
    entity.set_size_x(200);
    entity.set_size_y(80);
    auto component = entity.add_component(core().shape_2d());
    component.set("shape", "circle");
}
```
:::

## Reference

**Shared API contract (Luau type notation):**

```luau
export type Shape2DShape = "box" | "circle" | "triangle" | "right_triangle"
    | "righttriangle" | "rightangledtriangle"
export type TriangleCorner = "bl" | "br" | "tl" | "tr" | "bottomright"
    | "rightbottom" | "topleft" | "lefttop" | "topright" | "righttop"

export type Shape2D = BaseDrawableComponent & {
    shape: Shape2DShape,
    triangle_corner: TriangleCorner,
    offset_x: number,
    offset_y: number,
    size_x: number,
    size_y: number,
}
```

Defaults: box, bottom-left triangle corner, zero offset, and zero component
size. A non-positive component dimension falls back to the entity dimension.
Circle radius is half the smaller effective dimension. `triangle` and all
triangle aliases select a right triangle.

See [Core Components](core.md#core-components) for component attachment and shared fields.

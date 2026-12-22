<!-- page: component-screenspace | ScreenSpace -->
# ScreenSpace

Make a 2D HUD or menu hierarchy ignore the scene camera transform.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("ScreenSpace example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
local component = entity:AddComponent(core.ScreenSpace)
entity:AddComponent(core.Rect2D)
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("ScreenSpace example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
component = entity.AddComponent(core.ScreenSpace)
entity.AddComponent(core.Rect2D)
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("ScreenSpace example", game.Ecs.Root, 80, 80);
        entity.SizeX = 200;
        entity.SizeY = 80;
        var component = entity.AddComponent(game.Core.ScreenSpace);
        entity.AddComponent(game.Core.Rect2D);
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("ScreenSpace example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.ScreenSpace);
entity.AddComponent(core.Rect2D);
```

== TypeScript

```typescript
const entity = ecs.newEntity("ScreenSpace example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.ScreenSpace);
entity.AddComponent(core.Rect2D);
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("ScreenSpace example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(200.0)?;
    entity.set_size_y(80.0)?;
    entity.add_component(&core()?.screen_space()?)?;
    entity.add_component(&core()?.rect_2d()?)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "ScreenSpace example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 200);
    neo_api_entity_set_size_y(entity, 80);
    NeoApiScreenSpace component = neo_api_entity_add_screen_space(entity);
    neo_api_entity_add_rect_2d(entity);
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("ScreenSpace example", world.root(), 80, 80);
    entity.set_size_x(200);
    entity.set_size_y(80);
    auto component = entity.add_component(core().screen_space());
    entity.add_component(core().rect_2d());
}
```
:::

## Behavior

The component has no configurable public fields or methods. Adding it sets the entity’s `screen_space` flag. Removing it clears the flag. A 2D drawable under a marked ancestor is rendered in screen coordinates, independent of the active scene camera. Keep the root of the HUD hierarchy marked and use local transforms for its children. In a 3D scene, 2D screen-space drawables are composited as a HUD. For labels anchored to 3D points, project their coordinates using Camera3D.worldToScreen.

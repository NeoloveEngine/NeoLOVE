<!-- page: component-skybox3d | Skybox3D -->
# Skybox3D

Skybox3D is the compatibility alias for Environment3D. It configures the scene sky, ambient lighting, fog, shadows and ambient occlusion using the same implementation. See [Environment3D](component-environment3d.md) for the complete fields, defaults and edge cases.

## Example

Create a 3D project and add the following to the entry script. The solid mode displays the configured environment color.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("Skybox3D example", ecs.root)
local component = entity:AddComponent(core.Skybox3D)
component.mode = "solid"
component.intensity = 0.8
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("Skybox3D example", ecs.root)
component = entity.AddComponent(core.Skybox3D)
component.mode = "solid"
component.intensity = 0.8
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("Skybox3D example", game.Ecs.Root);
        var component = entity.AddComponent(game.Core.Skybox3D);
        component.Mode = "solid";
        component.Intensity = 0.8;
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("Skybox3D example", ecs.root);
const component = entity.AddComponent(core.Skybox3D);
component.mode = "solid";
component.intensity = 0.8;
```

== TypeScript

```typescript
const entity = ecs.newEntity("Skybox3D example", ecs.root);
const component = entity.AddComponent(core.Skybox3D);
component.mode = "solid";
component.intensity = 0.8;
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("Skybox3D example", Some(&world.root()?), None, None)?;
    let component = entity.add_component(&core()?.skybox_3d()?)?;
    component.set("mode", "solid")?;
    component.set("intensity", 0.8)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "Skybox3D example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_none(), neo_api_optional_number_none());
    NeoApiEnvironment3D component = neo_api_entity_add_skybox_3d(entity);
    neo_set(component.raw, "mode", neo_string("solid"));
    neo_set(component.raw, "intensity", neo_number(0.8));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("Skybox3D example", world.root());
    auto component = entity.add_component(core().skybox_3d());
    component.set("mode", "solid");
    component.set("intensity", 0.8);
}
```
:::

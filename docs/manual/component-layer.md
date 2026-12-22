<!-- page: component-layer | Layer -->
# Layer

Attach a searchable logical layer number and optional display name to an entity.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("Layer example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
local component = entity:AddComponent(core.Layer)
component.layer = 2
component.name = "Enemies"
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("Layer example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
component = entity.AddComponent(core.Layer)
component.layer = 2
component.name = "Enemies"
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("Layer example", game.Ecs.Root, 80, 80);
        entity.SizeX = 200;
        entity.SizeY = 80;
        var component = entity.AddComponent(game.Core.Layer);
        component.LayerValue = 2;
        component.Name = "Enemies";
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("Layer example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.Layer);
component.layer = 2;
component.name = "Enemies";
```

== TypeScript

```typescript
const entity = ecs.newEntity("Layer example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.Layer);
component.layer = 2;
component.name = "Enemies";
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("Layer example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(200.0)?;
    entity.set_size_y(80.0)?;
    let component = entity.add_component(&core()?.layer()?)?;
    component.set("layer", 2.0)?;
    component.set("name", "Enemies")?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "Layer example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 200);
    neo_api_entity_set_size_y(entity, 80);
    NeoApiLayer component = neo_api_entity_add_layer(entity);
    neo_set(component.raw, "layer", neo_number(2));
    neo_set(component.raw, "name", neo_string("Enemies"));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("Layer example", world.root(), 80, 80);
    entity.set_size_x(200);
    entity.set_size_y(80);
    auto component = entity.add_component(core().layer());
    component.set("layer", 2);
    component.set("name", "Enemies");
}
```
:::

## Behavior

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `enabled` | `boolean` | true | Whether logical layer queries include this component. |
| `layer` | `number` | 0 | Logical layer number. |
| `name` | `string` | `"Default"` | Optional display name. |

`matches(layer)` returns whether this component matches the given integer logical layer. This direct method ignores enabled; ECS layer queries respect it. Layer3D is a compatibility alias. These layers are independent of camera render masks and collider collision filters. See [Transform and Query API](transforms.md#transform-and-query-api).

<!-- page: component-tag | Tag -->
# Tag

Attach a searchable string label to a 2D or 3D entity.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("Tag example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
local component = entity:AddComponent(core.Tag)
component.tag = "Enemy"
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("Tag example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
component = entity.AddComponent(core.Tag)
component.tag = "Enemy"
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("Tag example", game.Ecs.Root, 80, 80);
        entity.SizeX = 200;
        entity.SizeY = 80;
        var component = entity.AddComponent(game.Core.Tag);
        component.TagValue = "Enemy";
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("Tag example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.Tag);
component.tag = "Enemy";
```

== TypeScript

```typescript
const entity = ecs.newEntity("Tag example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.Tag);
component.tag = "Enemy";
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("Tag example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(200.0)?;
    entity.set_size_y(80.0)?;
    let component = entity.add_component(&core()?.tag()?)?;
    component.set("tag", "Enemy")?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "Tag example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 200);
    neo_api_entity_set_size_y(entity, 80);
    NeoApiTag component = neo_api_entity_add_tag(entity);
    neo_set(component.raw, "tag", neo_string("Enemy"));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("Tag example", world.root(), 80, 80);
    entity.set_size_x(200);
    entity.set_size_y(80);
    auto component = entity.add_component(Tag(core().get("Tag")));
    component.set("tag", "Enemy");
}
```
:::

## Behavior

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `enabled` | `boolean` | true | Whether tag queries include this component. |
| `tag` | `string` | `"Untagged"` | Query label. |

`matches(tag)` compares the supplied tag string after trimming whitespace; empty queries return false. This direct method ignores enabled; ECS tag queries respect it. Tag3D is a compatibility alias. Tag is dimension-independent and has no rendering or physics behavior. See [Transform and Query API](transforms.md#transform-and-query-api) for tag queries.

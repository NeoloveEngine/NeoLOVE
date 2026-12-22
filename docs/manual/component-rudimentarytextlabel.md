<!-- page: component-rudimentarytextlabel | RudimentaryTextLabel -->
# RudimentaryTextLabel

Use the legacy text-label component with the TextBox field contract.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("RudimentaryTextLabel example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
local component = entity:AddComponent(core.RudimentaryTextLabel)
component.text = "Ready"
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("RudimentaryTextLabel example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
component = entity.AddComponent(core.RudimentaryTextLabel)
component.text = "Ready"
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("RudimentaryTextLabel example", game.Ecs.Root, 80, 80);
        entity.SizeX = 200;
        entity.SizeY = 80;
        var component = entity.AddComponent(game.Core.RudimentaryTextLabel);
        component.Text = "Ready";
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("RudimentaryTextLabel example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.RudimentaryTextLabel);
component.text = "Ready";
```

== TypeScript

```typescript
const entity = ecs.newEntity("RudimentaryTextLabel example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.RudimentaryTextLabel);
component.text = "Ready";
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("RudimentaryTextLabel example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(200.0)?;
    entity.set_size_y(80.0)?;
    let component = entity.add_component(&core()?.rudimentary_text_label()?)?;
    component.set("text", "Ready")?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "RudimentaryTextLabel example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 200);
    neo_api_entity_set_size_y(entity, 80);
    NeoApiTextBox component = neo_api_entity_add_rudimentary_text_label(entity);
    neo_set(component.raw, "text", neo_string("Ready"));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("RudimentaryTextLabel example", world.root(), 80, 80);
    entity.set_size_x(200);
    entity.set_size_y(80);
    auto component = entity.add_component(core().rudimentary_text_label());
    component.set("text", "Ready");
}
```
:::

## Behavior

See [TextBox](component-textbox.md) for fields, formatting, layout defaults and methods.

See [Core Components](core.md#core-components) for component attachment and shared fields.

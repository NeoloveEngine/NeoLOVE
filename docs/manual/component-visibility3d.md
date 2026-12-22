<!-- page: component-visibility3d | Visibility3D -->
# Visibility3D

Control hierarchy-aware 3D rendering visibility without changing simulation state.

Attach to a MeshRenderer3D entity, or a parent of rendered descendants.

## Example

Run this in a 3D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("Visibility3D example", ecs.root, 0, 1)
entity.position_z = -5
local component = entity:AddComponent(core.Visibility3D)
component.visible = false
component.inherit_parent = true
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("Visibility3D example", ecs.root, 0, 1)
entity.position_z = -5
component = entity.AddComponent(core.Visibility3D)
component.visible = False
component.inherit_parent = True
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("Visibility3D example", game.Ecs.Root, 0, 1);
        entity.PositionZ = -5;
        var component = entity.AddComponent(game.Core.Visibility3D);
        component.Visible = false;
        component.InheritParent = true;
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("Visibility3D example", ecs.root, 0, 1);
entity.position_z = -5;
const component = entity.AddComponent(core.Visibility3D);
component.visible = false;
component.inherit_parent = true;
```

== TypeScript

```typescript
const entity = ecs.newEntity("Visibility3D example", ecs.root, 0, 1);
entity.position_z = -5;
const component = entity.AddComponent(core.Visibility3D);
component.visible = false;
component.inherit_parent = true;
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("Visibility3D example", Some(&world.root()?), Some(0.0), Some(1.0))?;
    entity.set_position_z(-5.0)?;
    let component = entity.add_component(&core()?.visibility_3d()?)?;
    component.set("visible", false)?;
    component.set("inherit_parent", true)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "Visibility3D example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(0), neo_api_optional_number_some(1));
    neo_api_entity_set_position_z(entity, -5);
    NeoApiVisibility3D component = neo_api_entity_add_visibility_3d(entity);
    neo_set(component.raw, "visible", neo_bool(false));
    neo_set(component.raw, "inherit_parent", neo_bool(true));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("Visibility3D example", world.root(), 0, 1);
    entity.set_position_z(-5);
    auto component = entity.add_component(core().visibility_3d());
    component.set("visible", false);
    component.set("inherit_parent", true);
}
```
:::

## Fields and behavior

| Field | Default | Meaning |
| --- | --- | --- |
| `enabled` | true | Apply this visibility rule. |
| `visible` | true | Local visibility preference. |
| `inherit_parent` | true | Inherit resolved ancestors’ visibility; false creates a boundary. |
| `effective_visible` | resolved | Computed visibility during updates. |

`isVisible()` (alias `IsVisible`) returns the current resolved visibility.
It returns false when the component is detached. This policy applies to 3D
rendering, including meshes, lights, environments and particles. Scripts and
physics continue running; hidden particles can still simulate. Use the
entity's enabled field to control its lifecycle.

See [RenderLayer3D](component-renderlayer3d.md) for camera-mask filtering.

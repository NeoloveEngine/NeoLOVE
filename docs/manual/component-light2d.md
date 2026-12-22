<!-- page: component-light2d | Light2D -->
# Light2D

Emit 2D light into the lighting compositor.

Enable the [2D lighting system](lighting.md#2d-lighting) before expecting illumination.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("Light2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
local component = entity:AddComponent(core.Light2D)
component.radius = 220
component.intensity = 1.4
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("Light2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
component = entity.AddComponent(core.Light2D)
component.radius = 220
component.intensity = 1.4
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("Light2D example", game.Ecs.Root, 80, 80);
        entity.SizeX = 200;
        entity.SizeY = 80;
        var component = entity.AddComponent(game.Core.Light2D);
        component.Radius = 220;
        component.Intensity = 1.4;
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("Light2D example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.Light2D);
component.radius = 220;
component.intensity = 1.4;
```

== TypeScript

```typescript
const entity = ecs.newEntity("Light2D example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.Light2D);
component.radius = 220;
component.intensity = 1.4;
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("Light2D example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(200.0)?;
    entity.set_size_y(80.0)?;
    let component = entity.add_component(&core()?.light_2d()?)?;
    component.set("radius", 220.0)?;
    component.set("intensity", 1.4)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "Light2D example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 200);
    neo_api_entity_set_size_y(entity, 80);
    NeoApiLight2D component = neo_api_entity_add_light_2d(entity);
    neo_set(component.raw, "radius", neo_number(220));
    neo_set(component.raw, "intensity", neo_number(1.4));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("Light2D example", world.root(), 80, 80);
    entity.set_size_x(200);
    entity.set_size_y(80);
    auto component = entity.add_component(core().light_2d());
    component.set("radius", 220);
    component.set("intensity", 1.4);
}
```
:::

## Reference

`core.Light2D` emits light. Its position comes from the entity transform, and
for spot and directional lights the aim follows the entity rotation plus
`angleOffset`.

| Field | Default | Meaning |
| --- | --- | --- |
| `kind` | `"point"` | `"point"`, `"spot"`, or `"directional"`. |
| `color` | `Color4(255,255,255)` | Light color. |
| `intensity` | `1.0` | Brightness multiplier. |
| `radius` | `256` | Reach in pixels for point/spot lights. |
| `falloff` | `2.0` | Distance-attenuation exponent (1 linear, 2 quadratic). |
| `angleOffset` | `0` | Degrees added to the entity rotation for the aim. |
| `coneAngle` | `60` | Full cone width in degrees for spot lights. |
| `coneSoftness` | `0.35` | `0` is a hard cone edge, `1` fades across the whole cone. |
| `castsShadows` | `true` | Whether occluders shadow this light. |
| `shadowSoftness` | `-1` | Per-light penumbra in pixels. Negative uses the global `lighting.setShadows` softness. |
| `visible` | `true` | When `false`, the light is skipped. |

See [Core Components](core.md#core-components) for component attachment and shared fields.

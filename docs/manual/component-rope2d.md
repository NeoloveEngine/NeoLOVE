<!-- page: component-rope2d | Rope2D -->
# Rope2D

Constrain the distance between two 2D entities using optional break force.

Link both endpoints before the physics step.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("Rope2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 32, 32
local component = entity:AddComponent(core.Rope2D)
component.min_length = 40
component.max_length = 180
component.break_force = 900
entity:AddComponent(core.Rect2D)
entity:AddComponent(core.Collider2D)
entity:AddComponent(core.Rigidbody2D)
local target = ecs.newEntity("Anchor", ecs.root, 80, 40)
target:AddComponent(core.Rect2D)
target:AddComponent(core.Collider2D)
component:link(target, entity)
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("Rope2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 32, 32
component = entity.AddComponent(core.Rope2D)
component.min_length = 40
component.max_length = 180
component.break_force = 900
entity.AddComponent(core.Rect2D)
entity.AddComponent(core.Collider2D)
entity.AddComponent(core.Rigidbody2D)
target = ecs.newEntity("Anchor", ecs.root, 80, 40)
target.AddComponent(core.Rect2D)
target.AddComponent(core.Collider2D)
component.link(target, entity)
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("Rope2D example", game.Ecs.Root, 80, 80);
        entity.SizeX = 32;
        entity.SizeY = 32;
        var component = entity.AddComponent(game.Core.Rope2D);
        component.MinLength = 40;
        component.MaxLength = 180;
        component.BreakForce = 900;
        entity.AddComponent(game.Core.Rect2D);
        entity.AddComponent(game.Core.Collider2D);
        entity.AddComponent(game.Core.Rigidbody2D);
        var target = game.Ecs.NewEntity("Anchor", game.Ecs.Root, 80, 40);
        target.AddComponent(game.Core.Rect2D);
        target.AddComponent(game.Core.Collider2D);
        component.Link(target, entity);
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("Rope2D example", ecs.root, 80, 80);
entity.size_x = 32;
entity.size_y = 32;
const component = entity.AddComponent(core.Rope2D);
component.min_length = 40;
component.max_length = 180;
component.break_force = 900;
entity.AddComponent(core.Rect2D);
entity.AddComponent(core.Collider2D);
entity.AddComponent(core.Rigidbody2D);
const target = ecs.newEntity("Anchor", ecs.root, 80, 40);
target.AddComponent(core.Rect2D);
target.AddComponent(core.Collider2D);
component.link(target, entity);
```

== TypeScript

```typescript
const entity = ecs.newEntity("Rope2D example", ecs.root, 80, 80);
entity.size_x = 32;
entity.size_y = 32;
const component = entity.AddComponent(core.Rope2D);
component.min_length = 40;
component.max_length = 180;
component.break_force = 900;
entity.AddComponent(core.Rect2D);
entity.AddComponent(core.Collider2D);
entity.AddComponent(core.Rigidbody2D);
const target = ecs.newEntity("Anchor", ecs.root, 80, 40);
target.AddComponent(core.Rect2D);
target.AddComponent(core.Collider2D);
component.link(target, entity);
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("Rope2D example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(32.0)?;
    entity.set_size_y(32.0)?;
    let component = entity.add_component(&core()?.rope_2d()?)?;
    component.set("min_length", 40.0)?;
    component.set("max_length", 180.0)?;
    component.set("break_force", 900.0)?;
    entity.add_component(&core()?.rect_2d()?)?;
    entity.add_component(&core()?.collider_2d()?)?;
    entity.add_component(&core()?.rigidbody_2d()?)?;
    let target = world.new_entity("Anchor", Some(&world.root()?), Some(80.0), Some(40.0))?;
    target.add_component(&core()?.rect_2d()?)?;
    target.add_component(&core()?.collider_2d()?)?;
    component.link(&target, &entity)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "Rope2D example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 32);
    neo_api_entity_set_size_y(entity, 32);
    NeoApiRope2D component = neo_api_entity_add_rope_2d(entity);
    neo_set(component.raw, "min_length", neo_number(40));
    neo_set(component.raw, "max_length", neo_number(180));
    neo_set(component.raw, "break_force", neo_number(900));
    neo_api_entity_add_rect_2d(entity);
    neo_api_entity_add_collider_2d(entity);
    neo_api_entity_add_rigidbody_2d(entity);
    NeoApiEntity target = neo_api_ecs_module_new_entity(world, "Anchor", neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(40));
    neo_api_entity_add_rect_2d(target);
    neo_api_entity_add_collider_2d(target);
    neo_api_rope_2d_link(component, target, entity);
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("Rope2D example", world.root(), 80, 80);
    entity.set_size_x(32);
    entity.set_size_y(32);
    auto component = entity.add_component(core().rope_2d());
    component.set("min_length", 40);
    component.set("max_length", 180);
    component.set("break_force", 900);
    entity.add_component(core().rect_2d());
    entity.add_component(core().collider_2d());
    entity.add_component(core().rigidbody_2d());
    auto target = world.new_entity("Anchor", world.root(), 80, 40);
    target.add_component(core().rect_2d());
    target.add_component(core().collider_2d());
    component.link(target, entity);
}
```
:::

## Reference

**Shared API contract (Luau type notation):**

```luau
export type Rope2D = ComponentInstance & {
    enabled: boolean,
    entity_a: Entity?,
    entity_b: Entity?,
    min_length: number,
    max_length: number,
    stiffness: number,
    damping: number,
    break_force: number,
    current_length: number,
    tension: number,
    snapped: boolean,
    link: (self: Rope2D, entityA: Entity, entityB: Entity) -> (),
}
```

Defaults: enabled, no endpoints, minimum `0`, maximum `160`, stiffness `1`,
damping `0`, no break threshold, and zero derived state. `link` assigns
endpoints and clears `snapped`. The physics step keeps the ends between
`min_length` and `max_length` apart. With a `stiffness` below `1` the rope is
elastic: it stretches beyond `max_length` and pulls back, and `damping` from `0`
to `1` calms it. `break_force = 0` means unbreakable; exceeding a positive threshold
disables and snaps the rope. `String2D` is the same prototype.

## `rope:link(entityA, entityB) -> ()`

Both parameters must be live endpoint entities. The method assigns
`entity_a`/`entity_b`, clears `snapped`, and returns nothing. It preserves the
current lengths, stiffness, damping, break threshold, and `enabled` flag—set
`enabled = true` yourself when relinking a rope that broke. Linking an entity to
itself yields a zero-distance constraint and is rarely useful. Deleting an
endpoint makes solving skip/invalidates that link until relinked.

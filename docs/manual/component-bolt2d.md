<!-- page: component-bolt2d | Bolt2D -->
# Bolt2D

Pin the body of a 2D entity to a local point on another entity.

Attach to the moving entity and link a separate target entity.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("Bolt2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 32, 32
local component = entity:AddComponent(core.Bolt2D)
component.offset_x = 24
component.strength = 0.8
entity:AddComponent(core.Rect2D)
entity:AddComponent(core.Collider2D)
entity:AddComponent(core.Rigidbody2D)
local target = ecs.newEntity("Anchor", ecs.root, 80, 40)
target:AddComponent(core.Rect2D)
target:AddComponent(core.Collider2D)
component:attach(target)
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("Bolt2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 32, 32
component = entity.AddComponent(core.Bolt2D)
component.offset_x = 24
component.strength = 0.8
entity.AddComponent(core.Rect2D)
entity.AddComponent(core.Collider2D)
entity.AddComponent(core.Rigidbody2D)
target = ecs.newEntity("Anchor", ecs.root, 80, 40)
target.AddComponent(core.Rect2D)
target.AddComponent(core.Collider2D)
component.attach(target)
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("Bolt2D example", game.Ecs.Root, 80, 80);
        entity.SizeX = 32;
        entity.SizeY = 32;
        var component = entity.AddComponent(game.Core.Bolt2D);
        component.OffsetX = 24;
        component.Strength = 0.8;
        entity.AddComponent(game.Core.Rect2D);
        entity.AddComponent(game.Core.Collider2D);
        entity.AddComponent(game.Core.Rigidbody2D);
        var target = game.Ecs.NewEntity("Anchor", game.Ecs.Root, 80, 40);
        target.AddComponent(game.Core.Rect2D);
        target.AddComponent(game.Core.Collider2D);
        component.Attach(target);
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("Bolt2D example", ecs.root, 80, 80);
entity.size_x = 32;
entity.size_y = 32;
const component = entity.AddComponent(core.Bolt2D);
component.offset_x = 24;
component.strength = 0.8;
entity.AddComponent(core.Rect2D);
entity.AddComponent(core.Collider2D);
entity.AddComponent(core.Rigidbody2D);
const target = ecs.newEntity("Anchor", ecs.root, 80, 40);
target.AddComponent(core.Rect2D);
target.AddComponent(core.Collider2D);
component.attach(target);
```

== TypeScript

```typescript
const entity = ecs.newEntity("Bolt2D example", ecs.root, 80, 80);
entity.size_x = 32;
entity.size_y = 32;
const component = entity.AddComponent(core.Bolt2D);
component.offset_x = 24;
component.strength = 0.8;
entity.AddComponent(core.Rect2D);
entity.AddComponent(core.Collider2D);
entity.AddComponent(core.Rigidbody2D);
const target = ecs.newEntity("Anchor", ecs.root, 80, 40);
target.AddComponent(core.Rect2D);
target.AddComponent(core.Collider2D);
component.attach(target);
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("Bolt2D example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(32.0)?;
    entity.set_size_y(32.0)?;
    let component = entity.add_component(&core()?.bolt_2d()?)?;
    component.set("offset_x", 24.0)?;
    component.set("strength", 0.8)?;
    entity.add_component(&core()?.rect_2d()?)?;
    entity.add_component(&core()?.collider_2d()?)?;
    entity.add_component(&core()?.rigidbody_2d()?)?;
    let target = world.new_entity("Anchor", Some(&world.root()?), Some(80.0), Some(40.0))?;
    target.add_component(&core()?.rect_2d()?)?;
    target.add_component(&core()?.collider_2d()?)?;
    component.attach(&target)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "Bolt2D example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 32);
    neo_api_entity_set_size_y(entity, 32);
    NeoApiBolt2D component = neo_api_entity_add_bolt_2d(entity);
    neo_set(component.raw, "offset_x", neo_number(24));
    neo_set(component.raw, "strength", neo_number(0.8));
    neo_api_entity_add_rect_2d(entity);
    neo_api_entity_add_collider_2d(entity);
    neo_api_entity_add_rigidbody_2d(entity);
    NeoApiEntity target = neo_api_ecs_module_new_entity(world, "Anchor", neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(40));
    neo_api_entity_add_rect_2d(target);
    neo_api_entity_add_collider_2d(target);
    neo_api_bolt_2d_attach(component, target);
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("Bolt2D example", world.root(), 80, 80);
    entity.set_size_x(32);
    entity.set_size_y(32);
    auto component = entity.add_component(core().bolt_2d());
    component.set("offset_x", 24);
    component.set("strength", 0.8);
    entity.add_component(core().rect_2d());
    entity.add_component(core().collider_2d());
    entity.add_component(core().rigidbody_2d());
    auto target = world.new_entity("Anchor", world.root(), 80, 40);
    target.add_component(core().rect_2d());
    target.add_component(core().collider_2d());
    component.attach(target);
}
```
:::

## Reference

**Shared API contract (Luau type notation):**

```luau
export type Bolt2D = ComponentInstance & {
    enabled: boolean,
    target_entity: Entity?,
    target: Entity?,
    x: number, y: number,
    offset_x: number, offset_y: number,
    strength: number,
    contacts_enabled: boolean,
    current_force: number,
    force: number,
    attach: (self: Bolt2D, targetEntity: Entity) -> (),
    link: (self: Bolt2D, targetEntity: Entity) -> (),
}
export type LegacyBolt2D = Bolt2D
```

Defaults: enabled, no target, zero target-local offset, strength `1`, contacts
enabled, and zero derived force. `target_entity` and `target` are aliases;
`x/y` and `offset_x/y` are aliases. `attach` and `link` set both target fields.
Strength clamps to `0..1`.

Bolt2D pins the owner's rotation pivot to an offset from the target rotation
pivot. Low non-zero strength preserves the point while allowing rotation;
higher strength increasingly resists relative rotation, and `1` locks it.
LegacyBolt2D instead uses the previous spring-like positional motor where
intermediate strength may lag. `current_force` and `force` are derived aliases.

## `bolt:attach(targetEntity) -> ()` (`link` alias)

`targetEntity` must be a live entity table. The method stores it in both
`target_entity` and compatibility field `target` and returns nothing. It does
not change offsets, strength, enabled state, or the target's hierarchy. A stale
target later makes the constraint ineffective; reattach to a live entity.

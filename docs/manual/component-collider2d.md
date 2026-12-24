<!-- page: component-collider2d | Collider2D -->
# Collider2D

Define a 2D collision or trigger shape using the entity transform.

Without a Rigidbody2D, a physical collider is static. `collision_layer` defaults to 1 and `collision_mask` permits all 32 bits (4294967295). Two colliders interact when both masks accept the other layer. The editor uses -1 to represent all bits.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("Collider2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 32, 32
local component = entity:AddComponent(core.Collider2D)
component.shape = "box"
component.is_trigger = false
entity:AddComponent(core.Rect2D)
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("Collider2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 32, 32
component = entity.AddComponent(core.Collider2D)
component.shape = "box"
component.is_trigger = False
entity.AddComponent(core.Rect2D)
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("Collider2D example", game.Ecs.Root, 80, 80);
        entity.SizeX = 32;
        entity.SizeY = 32;
        var component = entity.AddComponent(game.Core.Collider2D);
        component.Shape = "box";
        component.IsTrigger = false;
        entity.AddComponent(game.Core.Rect2D);
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("Collider2D example", ecs.root, 80, 80);
entity.size_x = 32;
entity.size_y = 32;
const component = entity.AddComponent(core.Collider2D);
component.shape = "box";
component.is_trigger = false;
entity.AddComponent(core.Rect2D);
```

== TypeScript

```typescript
const entity = ecs.newEntity("Collider2D example", ecs.root, 80, 80);
entity.size_x = 32;
entity.size_y = 32;
const component = entity.AddComponent(core.Collider2D);
component.shape = "box";
component.is_trigger = false;
entity.AddComponent(core.Rect2D);
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("Collider2D example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(32.0)?;
    entity.set_size_y(32.0)?;
    let component = entity.add_component(&core()?.collider_2d()?)?;
    component.set("shape", "box")?;
    component.set("is_trigger", false)?;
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
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "Collider2D example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 32);
    neo_api_entity_set_size_y(entity, 32);
    NeoApiCollider2D component = neo_api_entity_add_collider_2d(entity);
    neo_set(component.raw, "shape", neo_string("box"));
    neo_set(component.raw, "is_trigger", neo_bool(false));
    neo_api_entity_add_rect_2d(entity);
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("Collider2D example", world.root(), 80, 80);
    entity.set_size_x(32);
    entity.set_size_y(32);
    auto component = entity.add_component(core().collider_2d());
    component.set("shape", "box");
    component.set("is_trigger", false);
    entity.add_component(core().rect_2d());
}
```
:::

## Reference

**Shared API contract (Luau type notation):**

```luau
export type CollisionCallback = (
    selfEntity: Entity,
    selfCollider: Collider2D,
    otherEntity: Entity?,
    otherCollider: Collider2D?,
    otherId: number
) -> ()

export type Collider2D = ComponentInstance & {
    enabled: boolean,
    is_trigger: boolean,
    non_physics: boolean,
    one_way: boolean,
    offset_x: number,
    offset_y: number,
    size_x: number,
    size_y: number,
    shape: "box" | "circle" | "capsule" | "triangle" | "right_triangle" | "righttriangle" | "rightangledtriangle" | string,
    triangle_corner: TriangleCorner,
    restitution: number,
    friction: number,
    touching: boolean,
    last_hit_id: number,
    onCollisionEnter: CollisionCallback?,
    onCollisionStay: CollisionCallback?,
    onCollisionExit: CollisionCallback?,
    onTriggerEnter: CollisionCallback?,
    onTriggerStay: CollisionCallback?,
    onTriggerExit: CollisionCallback?,
    on_collision_enter: CollisionCallback?,
    on_collision_stay: CollisionCallback?,
    on_collision_exit: CollisionCallback?,
    on_trigger_enter: CollisionCallback?,
    on_trigger_stay: CollisionCallback?,
    on_trigger_exit: CollisionCallback?,
    setOnCollisionEnter: (self: Collider2D, callback: CollisionCallback?) -> (),
    setOnCollisionStay: (self: Collider2D, callback: CollisionCallback?) -> (),
    setOnCollisionExit: (self: Collider2D, callback: CollisionCallback?) -> (),
    setOnTriggerEnter: (self: Collider2D, callback: CollisionCallback?) -> (),
    setOnTriggerStay: (self: Collider2D, callback: CollisionCallback?) -> (),
    setOnTriggerExit: (self: Collider2D, callback: CollisionCallback?) -> (),
}
```

Defaults: enabled, non-trigger, physical, zero offset/size, box, bottom-left
corner, restitution `-1`, friction `-1`, not touching, hit id `0`. A
non-positive component dimension uses entity size. Circle uses half the smaller
dimension. Unknown shapes fall back to box.

Every field, and the size, scale and pivot of the entity, can change while the
game runs. The next physics step uses the new value.

`one_way = true` makes a platform that bodies jump through from below and stand
on. Its top is the side that carries, also when the entity is rotated. Passing
through calls no collision callbacks. To let a body drop through, set `enabled`
to `false` until it is below.

Restitution and friction of `-1` (any negative value) inherit the owning
Rigidbody2D's value (defaults `0.25` and `0.45`). A collider with no Rigidbody2D
inherits those defaults. Non-negative values override the body: restitution
clamps to `0..1`, friction to `>= 0`. Rapier averages the frictions of two
touching colliders. Frictionless sliding therefore needs a combined value of 0:
set friction to 0 on both sides, on the body or on the collider. `is_trigger` and `non_physics` both create a
sensor with no physical response; trigger-vs-collision callback choice follows
whether either collider is a trigger.

`touching` and `last_hit_id` reset each update and reflect the most recent
active pair. Enter fires for a new pair, stay for an existing pair, and exit
after separation. Camel callback fields take precedence; snake fields are
fallback aliases. The setter methods assign camel fields.

Each setter takes either a `CollisionCallback` or `nil`, returns nothing, and
replaces only its matching camel-case field:

| Method | Callback phase |
| --- | --- |
| `collider:setOnCollisionEnter(callback?)` | First frame of a non-trigger contact pair. |
| `collider:setOnCollisionStay(callback?)` | Later frames while that collision pair persists. |
| `collider:setOnCollisionExit(callback?)` | First update after that collision pair ends/disables. |
| `collider:setOnTriggerEnter(callback?)` | First frame where either member of a sensor/trigger pair overlaps. |
| `collider:setOnTriggerStay(callback?)` | Later overlapping trigger frames. |
| `collider:setOnTriggerExit(callback?)` | First update after trigger overlap ends/disables. |

Passing nil clears the callback. Every callback receives the owning entity and
collider, then the other entity/collider when still resolvable, plus `otherId`
which remains available for exit/stale-partner correlation. `otherEntity` and
`otherCollider` can be nil on an exit after deletion. Callback returns are
ignored; callback errors are reported during physics event delivery and may
interrupt later callbacks that frame.

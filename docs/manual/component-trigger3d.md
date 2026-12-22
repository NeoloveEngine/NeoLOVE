<!-- page: component-trigger3d | Trigger3D -->
# Trigger3D

An invisible 3D volume that reports what enters, stays in and leaves it, and
never blocks or pushes anything. Use it for checkpoints, pickups, damage zones,
doors that open when approached, and level-end areas.

Trigger3D has the same shape fields as [Collider3D](component-collider3d.md), and
it always has `is_trigger = true` and `non_physics = true`. Setting them to
`false` has no effect: they are reset every frame.

## Example

::: tabs
== Luau

```luau
local floor = ecs.newEntity("Floor", ecs.root)
floor.y = -0.5
local floorCollider = floor:AddComponent(core.Collider3D)
floorCollider.size_x = 20
floorCollider.size_z = 20

-- A 4 x 2 x 4 volume from y = 0.5 to y = 2.5. It detects, it never blocks.
local zoneEntity = ecs.newEntity("Zone", ecs.root)
zoneEntity.y = 1.5
local zone = zoneEntity:AddComponent(core.Trigger3D)
zone.size_x = 4
zone.size_y = 2
zone.size_z = 4
zone:setOnEnter(function(overlap)
    print("entered by", overlap.entity_id)
end)
zone:setOnExit(function(overlap)
    print("left by", overlap.entity_id)
end)

-- Something to detect: a falling ball. Its Collider3D is what the trigger sees.
local ball = ecs.newEntity("Ball", ecs.root)
ball.y = 5
local ballCollider = ball:AddComponent(core.Collider3D)
ballCollider.shape = "sphere"
ballCollider.radius = 0.5
local body = ball:AddComponent(core.Rigidbody3D)
```

== Python

```python
from neolove import core, ecs

floor = ecs.newEntity("Floor", ecs.root)
floor.y = -0.5
floor_collider = floor.AddComponent(core.Collider3D)
floor_collider.size_x = 20
floor_collider.size_z = 20

# A 4 x 2 x 4 volume from y = 0.5 to y = 2.5. It detects, it never blocks.
zone_entity = ecs.newEntity("Zone", ecs.root)
zone_entity.y = 1.5
zone = zone_entity.AddComponent(core.Trigger3D)
zone.size_x = 4
zone.size_y = 2
zone.size_z = 4
def on_enter(overlap):
    print("entered by", overlap.entity_id)

zone.setOnEnter(on_enter)
def on_exit(overlap):
    print("left by", overlap.entity_id)

zone.setOnExit(on_exit)

# Something to detect: a falling ball. Its Collider3D is what the trigger sees.
ball = ecs.newEntity("Ball", ecs.root)
ball.y = 5
ball_collider = ball.AddComponent(core.Collider3D)
ball_collider.shape = "sphere"
ball_collider.radius = 0.5
body = ball.AddComponent(core.Rigidbody3D)
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        Entity floor = game.Ecs.NewEntity("Floor", game.Ecs.Root);
        floor.Y = -0.5;
        Collider3D floorCollider = floor.AddComponent(game.Core.Collider3D);
        floorCollider.SizeX = 20;
        floorCollider.SizeZ = 20;

        // A 4 x 2 x 4 volume from y = 0.5 to y = 2.5. It detects, it never blocks.
        Entity zoneEntity = game.Ecs.NewEntity("Zone", game.Ecs.Root);
        zoneEntity.Y = 1.5;
        Trigger3D zone = zoneEntity.AddComponent(game.Core.Trigger3D);
        zone.SizeX = 4;
        zone.SizeY = 2;
        zone.SizeZ = 4;
        zone.SetOnEnter(overlap => game.Print("entered by", overlap.EntityId));
        zone.SetOnExit(overlap => game.Print("left by", overlap.EntityId));

        // Something to detect: a falling ball. Its Collider3D is what the trigger sees.
        Entity ball = game.Ecs.NewEntity("Ball", game.Ecs.Root);
        ball.Y = 5;
        Collider3D ballCollider = ball.AddComponent(game.Core.Collider3D);
        ballCollider.Shape = "sphere";
        ballCollider.Radius = 0.5;
        Rigidbody3D body = ball.AddComponent(game.Core.Rigidbody3D);
    }
}
```

== JavaScript

```javascript
const floor = ecs.newEntity("Floor", ecs.root);
floor.y = -0.5;
const floorCollider = floor.AddComponent(core.Collider3D);
floorCollider.size_x = 20;
floorCollider.size_z = 20;

// A 4 x 2 x 4 volume from y = 0.5 to y = 2.5. It detects, it never blocks.
const zoneEntity = ecs.newEntity("Zone", ecs.root);
zoneEntity.y = 1.5;
const zone = zoneEntity.AddComponent(core.Trigger3D);
zone.size_x = 4;
zone.size_y = 2;
zone.size_z = 4;
zone.setOnEnter((overlap) => {
    print("entered by", overlap.entity_id);
});
zone.setOnExit((overlap) => {
    print("left by", overlap.entity_id);
});

// Something to detect: a falling ball. Its Collider3D is what the trigger sees.
const ball = ecs.newEntity("Ball", ecs.root);
ball.y = 5;
const ballCollider = ball.AddComponent(core.Collider3D);
ballCollider.shape = "sphere";
ballCollider.radius = 0.5;
const body = ball.AddComponent(core.Rigidbody3D);
```

== TypeScript

```typescript
const floor = ecs.newEntity("Floor", ecs.root);
floor.y = -0.5;
const floorCollider = floor.AddComponent(core.Collider3D);
floorCollider.size_x = 20;
floorCollider.size_z = 20;

// A 4 x 2 x 4 volume from y = 0.5 to y = 2.5. It detects, it never blocks.
const zoneEntity = ecs.newEntity("Zone", ecs.root);
zoneEntity.y = 1.5;
const zone = zoneEntity.AddComponent(core.Trigger3D);
zone.size_x = 4;
zone.size_y = 2;
zone.size_z = 4;
zone.setOnEnter((overlap) => {
    print("entered by", overlap.entity_id);
});
zone.setOnExit((overlap) => {
    print("left by", overlap.entity_id);
});

// Something to detect: a falling ball. Its Collider3D is what the trigger sees.
const ball = ecs.newEntity("Ball", ecs.root);
ball.y = 5;
const ballCollider = ball.AddComponent(core.Collider3D);
ballCollider.shape = "sphere";
ballCollider.radius = 0.5;
const body = ball.AddComponent(core.Rigidbody3D);
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let ecs = ecs()?;
    let floor = ecs.new_entity("Floor", Some(&ecs.root()?), None, None)?;
    floor.set_y(-0.5)?;
    let floor_collider = floor.add_component(&core()?.collider_3d()?)?;
    floor_collider.set_size_x(20.0)?;
    floor_collider.set_size_z(20.0)?;

    // A 4 x 2 x 4 volume from y = 0.5 to y = 2.5. It detects, it never blocks.
    let zone_entity = ecs.new_entity("Zone", Some(&ecs.root()?), None, None)?;
    zone_entity.set_y(1.5)?;
    let zone = zone_entity.add_component(&core()?.trigger_3d()?)?;
    zone.set_size_x(4.0)?;
    zone.set_size_y(2.0)?;
    zone.set_size_z(4.0)?;
    zone.set_on_enter(|overlap: Trigger3DOverlap| {
        neolove::print(format!("entered by {}", overlap.entity_id));
        Ok(())
    })?;
    zone.set_on_exit(|overlap: Trigger3DOverlap| {
        neolove::print(format!("left by {}", overlap.entity_id));
        Ok(())
    })?;

    // Something to detect: a falling ball. Its Collider3D is what the trigger sees.
    let ball = ecs.new_entity("Ball", Some(&ecs.root()?), None, None)?;
    ball.set_y(5.0)?;
    let ball_collider = ball.add_component(&core()?.collider_3d()?)?;
    ball_collider.set_shape("sphere")?;
    ball_collider.set_radius(0.5)?;
    let body = ball.add_component(&core()?.rigidbody_3d()?)?;
    Ok(())
}
```

== C

```c
#include <stdio.h>
#include "neolove_api.h"

static void on_enter(NeoApiTrigger3DOverlap overlap, void *user) {
    (void)user;
    char text[64];
    snprintf(text, sizeof text, "entered by %.0f", overlap.entity_id);
    neo_print(text);
}

static void on_exit(NeoApiTrigger3DOverlap overlap, void *user) {
    (void)user;
    char text[64];
    snprintf(text, sizeof text, "left by %g", overlap.entity_id);
    neo_print(text);
}

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule ecs = neo_api_ecs();
    NeoApiOptionalNumber none = neo_api_optional_number_none();
    NeoApiEntity floor = neo_api_ecs_module_new_entity(ecs, "Floor", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_y(floor, -0.5);
    NeoApiCollider3D floor_collider = neo_api_entity_add_collider_3d(floor);
    neo_api_collider_3d_set_size_x(floor_collider, 20);
    neo_api_collider_3d_set_size_z(floor_collider, 20);

    /* A 4 x 2 x 4 volume from y = 0.5 to y = 2.5. It detects, it never blocks. */
    NeoApiEntity zone_entity = neo_api_ecs_module_new_entity(ecs, "Zone", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_y(zone_entity, 1.5);
    NeoApiTrigger3D zone = neo_api_entity_add_trigger_3d(zone_entity);
    neo_api_trigger_3d_set_size_x(zone, 4);
    neo_api_trigger_3d_set_size_y(zone, 2);
    neo_api_trigger_3d_set_size_z(zone, 4);
    neo_api_trigger_3d_set_on_enter(zone, neo_api_trigger_3d_callback_callback_make(on_enter, NULL));
    neo_api_trigger_3d_set_on_exit(zone, neo_api_trigger_3d_callback_callback_make(on_exit, NULL));

    /* Something to detect: a falling ball. Its Collider3D is what the trigger sees. */
    NeoApiEntity ball = neo_api_ecs_module_new_entity(ecs, "Ball", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_y(ball, 5);
    NeoApiCollider3D ball_collider = neo_api_entity_add_collider_3d(ball);
    neo_api_collider_3d_set_shape(ball_collider, NEO_API_COLLIDER_3D_SHAPE_SPHERE);
    neo_api_collider_3d_set_radius(ball_collider, 0.5);
    NeoApiRigidbody3D body = neo_api_entity_add_rigidbody_3d(ball);
}
```

== C++

```cpp
#include <string>
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    EcsModule world = ecs();
    Entity floor = world.new_entity("Floor", world.root());
    floor.set_y(-0.5);
    auto floor_collider = floor.add_component(core().collider_3d());
    floor_collider.set_size_x(20);
    floor_collider.set_size_z(20);

    // A 4 x 2 x 4 volume from y = 0.5 to y = 2.5. It detects, it never blocks.
    Entity zone_entity = world.new_entity("Zone", world.root());
    zone_entity.set_y(1.5);
    auto zone = zone_entity.add_component(core().trigger_3d());
    zone.set_size_x(4);
    zone.set_size_y(2);
    zone.set_size_z(4);
    zone.set_on_enter([](Trigger3DOverlap overlap) {
        neo::print("entered by " + std::to_string(static_cast<long long>(overlap.entity_id)));
    });
    zone.set_on_exit([](Trigger3DOverlap overlap) {
        neo::print("left by " + std::to_string(static_cast<long long>(overlap.entity_id)));
    });

    // Something to detect: a falling ball. Its Collider3D is what the trigger sees.
    Entity ball = world.new_entity("Ball", world.root());
    ball.set_y(5);
    auto ball_collider = ball.add_component(core().collider_3d());
    ball_collider.set_shape("sphere");
    ball_collider.set_radius(0.5);
    auto body = ball.add_component(core().rigidbody_3d());
}
```

:::

## Fields

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `enabled` | `boolean` | `true` | `false` stops detection. |
| `shape` | `"box"` \| `"sphere"` \| `"capsule"` \| `"mesh"` | `"box"` | As in [Collider3D](component-collider3d.md). |
| `size_x/y/z`, `radius`, `height` | `number` | `1`, `0.5`, `1` | As in Collider3D. Capsule `height` is the straight part only. |
| `mesh`, `mesh_path` | | `nil`, `""` | For `shape = "mesh"`. |
| `offset_x/y/z` | `number` | `0` | Shape offset in local units. |
| `layer`, `mask` | `number` | `1`, all bits | Which colliders it detects; both sides must accept each other. See [layers and masks](component-collider3d.md#layers-and-masks). |
| `overlap_count` | `number` | `0` | Read-only. Number of entities inside now. |
| `overlapping_entity_ids` | `{ number }` | `{}` | Read-only. Their entity ids, sorted ascending. |

## Events

| Method | Called |
| --- | --- |
| `setOnEnter(callback)` | Once, the first frame an entity overlaps. |
| `setOnStay(callback)` | Every frame for every entity inside, including the entering frame. |
| `setOnExit(callback)` | Once, the first frame an entity no longer overlaps. |

Order within a frame: for each entity inside, enter (if new) then stay; then
exit for each entity that left.

The callback receives one overlap value:

| Field | Meaning |
| --- | --- |
| `entity_id` | The other entity's id. Compare it with `entity.id` of entities you keep references to; there is no lookup by id. |
| `is_trigger` | Always `true`. |
| `quality`, `exact` | `"exact"` or `"bounds"` precision of the test. Absent on exit. |

Trigger3D carries `convex` (false), `friction` (0.5) and `restitution` (0) fields from its collider shape contract. They do not create physical response for a trigger.

## What it detects

- Every enabled **Collider3D**, **Trigger3D** and
  **CharacterController3D** whose layer and mask match, with or without a
  Rigidbody3D: moving bodies, players, static geometry and other triggers.
- One event per **entity**, even if that entity has several colliders.
- Its own entity's colliders are ignored.

## Edge cases

- **Static geometry counts.** A trigger touching the floor reports the floor.
  Keep triggers clear of level geometry, or filter it with layers.
- **Events fire during the trigger's own update**, after the bodies that
  updated earlier in the frame moved. A body may be reported one frame late.
- **Fast objects can skip a thin trigger** between frames. Make triggers thicker
  than the distance an object moves per frame, or use a raycast.
- **Removing a collider** (`RemoveComponent`), setting its `enabled = false`, or
  deleting its entity (`entity:delete()`, including a parent's deletion or a
  scene switch) produces an exit on the trigger's next update.
- **A Rigidbody3D also hears triggers** through its own `setOnTrigger`, every
  frame it overlaps. Use whichever side owns the logic.

## Related pages

- [Collider3D](component-collider3d.md), [Rigidbody3D](component-rigidbody3d.md),
  [Raycast3D](component-raycast3d.md).

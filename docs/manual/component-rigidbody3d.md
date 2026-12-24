<!-- page: component-rigidbody3d | Rigidbody3D -->
# Rigidbody3D

Makes an entity a moving physics object: gravity pulls it, forces and impulses
push it, and it bounces, slides, rolls and tips over when it hits other colliders. The shape comes
from a [Collider3D](component-collider3d.md) **on the same entity**; without one
the body still falls but passes through everything.

For a player character, use
[CharacterController3D](component-charactercontroller3d.md) instead: it gives
exact, non-bouncy movement with steps and slopes.

## Example

::: tabs
== Luau

```luau
-- Floor: a static 20 x 1 x 20 box. A Collider3D without a Rigidbody3D never moves.
local floor = ecs.newEntity("Floor", ecs.root)
floor.y = -0.5
local floorCollider = floor:AddComponent(core.Collider3D)
floorCollider.size_x = 20
floorCollider.size_z = 20

-- Ball: the Collider3D gives it a shape, the Rigidbody3D makes it fall and bounce.
local ball = ecs.newEntity("Ball", ecs.root)
ball.y = 3
local ballCollider = ball:AddComponent(core.Collider3D)
ballCollider.shape = "sphere"
ballCollider.radius = 0.5
ballCollider.restitution = 0.5
local body = ball:AddComponent(core.Rigidbody3D)
body.mass = 2

-- Push it along +X: velocity_x becomes 4 / mass = 2 units per second.
body:addImpulse({ x = 4, y = 0, z = 0 })

-- Runs once per touching collider, every frame the contact lasts.
body:setOnContact(function(contact)
    if contact.normal_y < -0.5 then
        print("resting on entity", contact.other_id)
    end
end)
```

== Python

```python
from neolove import core, ecs

# Floor: a static 20 x 1 x 20 box. A Collider3D without a Rigidbody3D never moves.
floor = ecs.newEntity("Floor", ecs.root)
floor.y = -0.5
floor_collider = floor.AddComponent(core.Collider3D)
floor_collider.size_x = 20
floor_collider.size_z = 20

# Ball: the Collider3D gives it a shape, the Rigidbody3D makes it fall and bounce.
ball = ecs.newEntity("Ball", ecs.root)
ball.y = 3
ball_collider = ball.AddComponent(core.Collider3D)
ball_collider.shape = "sphere"
ball_collider.radius = 0.5
ball_collider.restitution = 0.5
body = ball.AddComponent(core.Rigidbody3D)
body.mass = 2

# Push it along +X: velocity_x becomes 4 / mass = 2 units per second.
body.addImpulse({"x": 4, "y": 0, "z": 0})

# Runs once per touching collider, every frame the contact lasts.
def on_contact(contact):
    if contact.normal_y < -0.5:
        print("resting on entity", contact.other_id)

body.setOnContact(on_contact)
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        // Floor: a static 20 x 1 x 20 box. A Collider3D without a Rigidbody3D never moves.
        Entity floor = game.Ecs.NewEntity("Floor", game.Ecs.Root);
        floor.Y = -0.5;
        Collider3D floorCollider = floor.AddComponent(game.Core.Collider3D);
        floorCollider.SizeX = 20;
        floorCollider.SizeZ = 20;

        // Ball: the Collider3D gives it a shape, the Rigidbody3D makes it fall and bounce.
        Entity ball = game.Ecs.NewEntity("Ball", game.Ecs.Root);
        ball.Y = 3;
        Collider3D ballCollider = ball.AddComponent(game.Core.Collider3D);
        ballCollider.Shape = "sphere";
        ballCollider.Radius = 0.5;
        ballCollider.Restitution = 0.5;
        Rigidbody3D body = ball.AddComponent(game.Core.Rigidbody3D);
        body.Mass = 2;

        // Push it along +X: velocity_x becomes 4 / mass = 2 units per second.
        body.AddImpulse(new Vec3(4, 0, 0));

        // Runs once per touching collider, every frame the contact lasts.
        body.SetOnContact(contact =>
        {
            if (contact.NormalY < -0.5) game.Print("resting on entity", contact.OtherId);
        });
    }
}
```

== JavaScript

```javascript
// Floor: a static 20 x 1 x 20 box. A Collider3D without a Rigidbody3D never moves.
const floor = ecs.newEntity("Floor", ecs.root);
floor.y = -0.5;
const floorCollider = floor.AddComponent(core.Collider3D);
floorCollider.size_x = 20;
floorCollider.size_z = 20;

// Ball: the Collider3D gives it a shape, the Rigidbody3D makes it fall and bounce.
const ball = ecs.newEntity("Ball", ecs.root);
ball.y = 3;
const ballCollider = ball.AddComponent(core.Collider3D);
ballCollider.shape = "sphere";
ballCollider.radius = 0.5;
ballCollider.restitution = 0.5;
const body = ball.AddComponent(core.Rigidbody3D);
body.mass = 2;

// Push it along +X: velocity_x becomes 4 / mass = 2 units per second.
body.addImpulse({ x: 4, y: 0, z: 0 });

// Runs once per touching collider, every frame the contact lasts.
body.setOnContact((contact) => {
    if (contact.normal_y < -0.5) {
        print("resting on entity", contact.other_id);
    }
});
```

== TypeScript

```typescript
// Floor: a static 20 x 1 x 20 box. A Collider3D without a Rigidbody3D never moves.
const floor = ecs.newEntity("Floor", ecs.root);
floor.y = -0.5;
const floorCollider = floor.AddComponent(core.Collider3D);
floorCollider.size_x = 20;
floorCollider.size_z = 20;

// Ball: the Collider3D gives it a shape, the Rigidbody3D makes it fall and bounce.
const ball = ecs.newEntity("Ball", ecs.root);
ball.y = 3;
const ballCollider = ball.AddComponent(core.Collider3D);
ballCollider.shape = "sphere";
ballCollider.radius = 0.5;
ballCollider.restitution = 0.5;
const body = ball.AddComponent(core.Rigidbody3D);
body.mass = 2;

// Push it along +X: velocity_x becomes 4 / mass = 2 units per second.
body.addImpulse({ x: 4, y: 0, z: 0 });

// Runs once per touching collider, every frame the contact lasts.
body.setOnContact((contact) => {
    if (contact.normal_y < -0.5) {
        print("resting on entity", contact.other_id);
    }
});
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let ecs = ecs()?;
    // Floor: a static 20 x 1 x 20 box. A Collider3D without a Rigidbody3D never moves.
    let floor = ecs.new_entity("Floor", Some(&ecs.root()?), None, None)?;
    floor.set_y(-0.5)?;
    let floor_collider = floor.add_component(&core()?.collider_3d()?)?;
    floor_collider.set_size_x(20.0)?;
    floor_collider.set_size_z(20.0)?;

    // Ball: the Collider3D gives it a shape, the Rigidbody3D makes it fall and bounce.
    let ball = ecs.new_entity("Ball", Some(&ecs.root()?), None, None)?;
    ball.set_y(3.0)?;
    let ball_collider = ball.add_component(&core()?.collider_3d()?)?;
    ball_collider.set_shape("sphere")?;
    ball_collider.set_radius(0.5)?;
    ball_collider.set_restitution(0.5)?;
    let body = ball.add_component(&core()?.rigidbody_3d()?)?;
    body.set_mass(2.0)?;

    // Push it along +X: velocity_x becomes 4 / mass = 2 units per second.
    body.add_impulse(&Vec3 { x: 4.0, y: 0.0, z: 0.0 })?;

    // Runs once per touching collider, every frame the contact lasts.
    body.set_on_contact(|contact: Physics3DBodyContact| {
        if contact.normal_y < -0.5 {
            neolove::print(format!("resting on entity {}", contact.other_id));
        }
        Ok(())
    })?;
    Ok(())
}
```

== C

```c
#include <stdio.h>
#include "neolove_api.h"

static void on_contact(NeoApiPhysics3DBodyContact contact, void *user) {
    (void)user;
    if (contact.normal_y < -0.5) {
        char text[64];
        snprintf(text, sizeof text, "resting on entity %.0f", contact.other_id);
        neo_print(text);
    }
}

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule ecs = neo_api_ecs();
    NeoApiOptionalNumber none = neo_api_optional_number_none();
    /* Floor: a static 20 x 1 x 20 box. A Collider3D without a Rigidbody3D never moves. */
    NeoApiEntity floor = neo_api_ecs_module_new_entity(ecs, "Floor", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_y(floor, -0.5);
    NeoApiCollider3D floor_collider = neo_api_entity_add_collider_3d(floor);
    neo_api_collider_3d_set_size_x(floor_collider, 20);
    neo_api_collider_3d_set_size_z(floor_collider, 20);

    /* Ball: the Collider3D gives it a shape, the Rigidbody3D makes it fall and bounce. */
    NeoApiEntity ball = neo_api_ecs_module_new_entity(ecs, "Ball", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_y(ball, 3);
    NeoApiCollider3D ball_collider = neo_api_entity_add_collider_3d(ball);
    neo_api_collider_3d_set_shape(ball_collider, NEO_API_COLLIDER_3D_SHAPE_SPHERE);
    neo_api_collider_3d_set_radius(ball_collider, 0.5);
    neo_api_collider_3d_set_restitution(ball_collider, 0.5);
    NeoApiRigidbody3D body = neo_api_entity_add_rigidbody_3d(ball);
    neo_api_rigidbody_3d_set_mass(body, 2);

    /* Push it along +X: velocity_x becomes 4 / mass = 2 units per second. */
    neo_api_rigidbody_3d_add_impulse(body, (NeoApiVec3){4, 0, 0});

    /* Runs once per touching collider, every frame the contact lasts. */
    neo_api_rigidbody_3d_set_on_contact(
        body, neo_api_physics_3d_contact_callback_callback_make(on_contact, NULL));
}
```

== C++

```cpp
#include <string>
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    EcsModule world = ecs();
    // Floor: a static 20 x 1 x 20 box. A Collider3D without a Rigidbody3D never moves.
    Entity floor = world.new_entity("Floor", world.root());
    floor.set_y(-0.5);
    auto floor_collider = floor.add_component(core().collider_3d());
    floor_collider.set_size_x(20);
    floor_collider.set_size_z(20);

    // Ball: the Collider3D gives it a shape, the Rigidbody3D makes it fall and bounce.
    Entity ball = world.new_entity("Ball", world.root());
    ball.set_y(3);
    auto ball_collider = ball.add_component(core().collider_3d());
    ball_collider.set_shape("sphere");
    ball_collider.set_radius(0.5);
    ball_collider.set_restitution(0.5);
    auto body = ball.add_component(core().rigidbody_3d());
    body.set_mass(2);

    // Push it along +X: velocity_x becomes 4 / mass = 2 units per second.
    body.add_impulse(Vec3{4, 0, 0});

    // Runs once per touching collider, every frame the contact lasts.
    body.set_on_contact([](Physics3DBodyContact contact) {
        if (contact.normal_y < -0.5) {
            neo::print("resting on entity " + std::to_string(static_cast<long long>(contact.other_id)));
        }
    });
}
```

:::

## Body type

| Setting | Gravity and forces | Moves | Pushed by others |
| --- | --- | --- | --- |
| Dynamic (default) | yes | by its velocity | yes |
| `is_kinematic = true` | no | by its velocity (set by you) | no; it pushes dynamic bodies |
| `is_static = true` | no | no | no |
| `enabled = false` | no | no | no |

Kinematic bodies suit moving platforms and doors. Set `velocity_x/y/z`, or move
the entity a little every frame; both carry and push what the body touches. Forces and
impulses on a static, kinematic or disabled body are ignored.

## Fields

### Motion

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `mass` | `number` | `1` | Used by forces, impulses and collisions between bodies. Values ≤ 0 or not finite mean `1`. |
| `velocity_x/y/z` | `number` | `0` | World-space units per second. Read or write at any time. |
| `angular_velocity_x/y/z` | `number` | `0` | Degrees per second around the world axes. |
| `gravity_x/y/z` | `number` | `0`, `-9.81`, `0` | This body's gravity, in units/s². There is no global 3D gravity setting. |
| `gravity_scale` | `number` | `1` | Multiplies the gravity vector. `0` floats. |
| `linear_damping` | `number` | `0` | Air drag; velocity decays by `e^(-damping × seconds)`. Negative values mean `0`. |
| `angular_damping` | `number` | `0` | The same for spin. |
| `angular_inertia` | `number` | `0` | Resistance to torque. `0` works it out from `mass` and the shape of the collider. |
| `max_linear_speed` | `number` | `0` | Speed limit in units/s. `0` (or less) means no limit. |
| `max_angular_speed` | `number` | `0` | Spin limit in degrees/s. `0` means no limit. |
| `freeze_x/y/z` | `boolean` | `false` | Lock movement along a world axis. |
| `freeze_rotation_x/y/z` | `boolean` | `false` | Lock rotation around an axis. |

### Collision

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `auto_resolve` | `boolean` | `true` | Simulate the body with all others. With `false` it only moves by its velocity, and you call `physics3d.resolveBody(entity, body)` yourself, which never spins it. |
| `contact_slop` | `number` | `0.001` | Overlap that `physics3d.resolveBody` leaves. Only for `auto_resolve = false`. |
| `continuous_collision` | `boolean` | `false` | Keep a fast body from passing through thin colliders. |

Read-only results of the last sweep (only with `continuous_collision`):
`ccd_hit`, `ccd_hit_count`, `ccd_entity_id`, `ccd_distance`,
`ccd_time_fraction`, `ccd_normal_x/y/z`, `ccd_quality`.

## Methods

| Method | Effect |
| --- | --- |
| `addForce(force)` | Adds `force / mass` acceleration during the **next** physics update, then clears. Call it every frame for a continuous push. |
| `addImpulse(impulse)` | Changes velocity **now** by `impulse / mass`. For jumps, hits and explosions. |
| `addTorque(torque)` | Like `addForce`, for spin, in N·m. |
| `addAngularImpulse(impulse)` | Like `addImpulse`, for spin. |
| `setOnContact(callback)` | Called for every solid contact, every frame it lasts. |
| `setOnTrigger(callback)` | Called for every trigger collider the body overlaps, every frame. |

Vectors are `{ x, y, z }` tables, or `Vec3` in typed languages. Non-finite
values raise an error. Frozen axes ignore the matching component.

### Contact data

| Field | Meaning |
| --- | --- |
| `self_id`, `other_id` | Entity ids of this body and the other body, or of the other collider if it has no body. |
| `collider_id` | Entity id of the other collider. It differs from `other_id` when the collider is on a child of the body. |
| `normal_x/y/z` | Unit vector **from this body toward the other**. Resting on a floor gives `normal_y = -1`. |
| `penetration` | Overlap depth in units; `0` for swept hits. |
| `x`, `y`, `z` | Contact point in world space. |
| `is_trigger` | Whether the other collider is a trigger. |
| `quality`, `exact` | `"exact"` for exact shape tests, `"bounds"` for bounding-box approximations. Only exact contacts push bodies apart. |
| `can_resolve` | Whether the solver can resolve this contact. This flag is set before applying the response; constrained bodies may still remain stationary. |
| `continuous` | `true` for a hit found by the continuous sweep. Those also carry `distance` and `time_fraction`. |

## How collisions behave

- **Bounce** uses the larger `restitution` of the two colliders; **friction**
  uses `sqrt(frictionA × frictionB)`. See [Collider3D](component-collider3d.md).
- **Two dynamic bodies** exchange momentum by mass: a body hitting an equal mass
  at rest with restitution `0` leaves both moving at half the speed.
- **Static colliders** (no Rigidbody3D, or `is_static`) never move.
- **Collisions spin bodies.** Balls roll and boxes tip over. To keep a body
  upright, set `freeze_rotation_x`, `freeze_rotation_y` and `freeze_rotation_z`.
- **Every property can change while the game runs**, on the body, its collider
  and its entity. The next frame uses the new value.
- **Meshes of dynamic bodies collide as their convex hull**, the shape of a cloth
  pulled tight around them. Static meshes keep their exact triangles.
- **Fixed steps.** The simulation runs 60 times a second at every frame rate, and
  frames in between show the place in between.

## Edge cases

- **No Collider3D on the entity or its children:** no collisions and no contact
  callbacks.
- **Colliders of children are parts of the body**, at any depth, and their shapes
  count for its weight and balance. A child with a Rigidbody3D of its own is a
  separate body. Moving a child moves its shape on the body. A child's trigger
  reports overlaps on its own.
- **`onContact` runs every frame while touching**, once per touching collider.
  To run something once on impact, keep a flag and reset it when contacts stop,
  or compare with the previous frame's velocity.
- **`addForce` is per frame.** A force added once moves the body for one frame
  only; the next update clears it.
- **Large time steps are capped at 0.25 s** per update, so a long stall does not
  launch bodies.
- **Teleporting.** Setting `x`/`y`/`position_z` moves the body instantly; set
  `velocity_*` to `0` too if it should stop.
- **Resting bodies sleep** after two seconds and cost almost nothing until
  something touches or changes them.
- **Fast thin objects** pass through walls between frames unless
  `continuous_collision = true`.
- **Bodies and CharacterController3D.** A character controller is blocked by
  bodies and pushes them with up to its `push_force`.
- **To hold bodies together**, use [Joint3D](component-joint3d.md).

## Related pages

- [Collider3D](component-collider3d.md), [Trigger3D](component-trigger3d.md),
  [CharacterController3D](component-charactercontroller3d.md),
  [Physics runtime](physics-runtime.md).

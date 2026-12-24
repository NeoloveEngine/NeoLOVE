<!-- page: component-charactercontroller3d | CharacterController3D -->
# CharacterController3D

An upright capsule that walks: it moves by a velocity you set, falls under
gravity, slides along walls, climbs steps and walkable slopes, and rides moving
platforms. It is kinematic. Nothing pushes it. It stops against colliders,
and pushes bodies that are light enough.

Use it for players and walking NPCs. For objects that tumble, bounce, or get
pushed, use [Rigidbody3D](component-rigidbody3d.md) with a
[Collider3D](component-collider3d.md) instead.

## Example

A capsule dropped onto a floor. It reports when it lands.

::: tabs
== Luau

```luau
-- A floor whose top face is at y = 0.
local floor = ecs.newEntity("Floor", ecs.root)
floor.y = -0.5
local floorCollider = floor:AddComponent(core.Collider3D)
floorCollider.shape = "box"
floorCollider.size_x = 20
floorCollider.size_y = 1
floorCollider.size_z = 20

-- A 1.8-unit capsule that starts 2 units above the floor and falls.
local player = ecs.newEntity("Player", ecs.root)
player.y = 2
local controller = player:AddComponent(core.CharacterController3D)
controller.radius = 0.4
controller.height = 1.8
controller.step_height = 0.35
controller.max_slope_degrees = 45
controller:setOnGrounded(function(ground)
    print("landed on entity", ground.entity_id)
end)
```

== Python

```python
from neolove import core, ecs

# A floor whose top face is at y = 0.
floor = ecs.newEntity("Floor", ecs.root)
floor.y = -0.5
floor_collider = floor.AddComponent(core.Collider3D)
floor_collider.shape = "box"
floor_collider.size_x = 20
floor_collider.size_y = 1
floor_collider.size_z = 20

# A 1.8-unit capsule that starts 2 units above the floor and falls.
player = ecs.newEntity("Player", ecs.root)
player.y = 2
controller = player.AddComponent(core.CharacterController3D)
controller.radius = 0.4
controller.height = 1.8
controller.step_height = 0.35
controller.max_slope_degrees = 45
def on_grounded(ground):
    print("landed on entity", ground.entity_id)

controller.setOnGrounded(on_grounded)
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        // A floor whose top face is at y = 0.
        Entity floor = game.Ecs.NewEntity("Floor", game.Ecs.Root);
        floor.Y = -0.5;
        Collider3D floorCollider = floor.AddComponent(game.Core.Collider3D);
        floorCollider.Shape = "box";
        floorCollider.SizeX = 20;
        floorCollider.SizeY = 1;
        floorCollider.SizeZ = 20;

        // A 1.8-unit capsule that starts 2 units above the floor and falls.
        Entity player = game.Ecs.NewEntity("Player", game.Ecs.Root);
        player.Y = 2;
        CharacterController3D controller = player.AddComponent(game.Core.CharacterController3D);
        controller.Radius = 0.4;
        controller.Height = 1.8;
        controller.StepHeight = 0.35;
        controller.MaxSlopeDegrees = 45;
        controller.SetOnGrounded(ground => game.Print("landed on entity", ground.EntityId));
    }
}
```

== JavaScript

```javascript
// A floor whose top face is at y = 0.
const floor = ecs.newEntity("Floor", ecs.root);
floor.y = -0.5;
const floorCollider = floor.AddComponent(core.Collider3D);
floorCollider.shape = "box";
floorCollider.size_x = 20;
floorCollider.size_y = 1;
floorCollider.size_z = 20;

// A 1.8-unit capsule that starts 2 units above the floor and falls.
const player = ecs.newEntity("Player", ecs.root);
player.y = 2;
const controller = player.AddComponent(core.CharacterController3D);
controller.radius = 0.4;
controller.height = 1.8;
controller.step_height = 0.35;
controller.max_slope_degrees = 45;
controller.setOnGrounded((ground) => {
    print("landed on entity", ground.entity_id);
});
```

== TypeScript

```typescript
// A floor whose top face is at y = 0.
const floor = ecs.newEntity("Floor", ecs.root);
floor.y = -0.5;
const floorCollider = floor.AddComponent(core.Collider3D);
floorCollider.shape = "box";
floorCollider.size_x = 20;
floorCollider.size_y = 1;
floorCollider.size_z = 20;

// A 1.8-unit capsule that starts 2 units above the floor and falls.
const player = ecs.newEntity("Player", ecs.root);
player.y = 2;
const controller = player.AddComponent(core.CharacterController3D);
controller.radius = 0.4;
controller.height = 1.8;
controller.step_height = 0.35;
controller.max_slope_degrees = 45;
controller.setOnGrounded((ground) => {
    print("landed on entity", ground.entity_id);
});
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let ecs = ecs()?;
    // A floor whose top face is at y = 0.
    let floor = ecs.new_entity("Floor", Some(&ecs.root()?), None, None)?;
    floor.set_y(-0.5)?;
    let floor_collider = floor.add_component(&core()?.collider_3d()?)?;
    floor_collider.set_shape("box")?;
    floor_collider.set_size_x(20.0)?;
    floor_collider.set_size_y(1.0)?;
    floor_collider.set_size_z(20.0)?;

    // A 1.8-unit capsule that starts 2 units above the floor and falls.
    let player = ecs.new_entity("Player", Some(&ecs.root()?), None, None)?;
    player.set_y(2.0)?;
    let controller = player.add_component(&core()?.character_controller_3d()?)?;
    controller.set_radius(0.4)?;
    controller.set_height(1.8)?;
    controller.set_step_height(0.35)?;
    controller.set_max_slope_degrees(45.0)?;
    controller.set_on_grounded(|ground: Physics3DGroundHit| {
        neolove::print(format!("landed on entity {:?}", ground.entity_id));
        Ok(())
    })?;
    Ok(())
}
```

== C

```c
#include <stdio.h>
#include "neolove_api.h"

static void on_grounded(NeoApiPhysics3DGroundHit ground, void *user) {
    (void)user;
    char text[64];
    snprintf(text, sizeof text, "landed on entity %g", ground.entity_id.value);
    neo_print(text);
}

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule ecs = neo_api_ecs();
    NeoApiOptionalNumber none = neo_api_optional_number_none();
    /* A floor whose top face is at y = 0. */
    NeoApiEntity floor = neo_api_ecs_module_new_entity(ecs, "Floor", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_y(floor, -0.5);
    NeoApiCollider3D floor_collider = neo_api_entity_add_collider_3d(floor);
    neo_api_collider_3d_set_shape(floor_collider, NEO_API_COLLIDER_3D_SHAPE_BOX);
    neo_api_collider_3d_set_size_x(floor_collider, 20);
    neo_api_collider_3d_set_size_y(floor_collider, 1);
    neo_api_collider_3d_set_size_z(floor_collider, 20);

    /* A 1.8-unit capsule that starts 2 units above the floor and falls. */
    NeoApiEntity player = neo_api_ecs_module_new_entity(ecs, "Player", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_y(player, 2);
    NeoApiCharacterController3D controller = neo_api_entity_add_character_controller_3d(player);
    neo_api_character_controller_3d_set_radius(controller, 0.4);
    neo_api_character_controller_3d_set_height(controller, 1.8);
    neo_api_character_controller_3d_set_step_height(controller, 0.35);
    neo_api_character_controller_3d_set_max_slope_degrees(controller, 45);
    neo_api_character_controller_3d_set_on_grounded(
        controller, neo_api_character_controller_3d_on_grounded_callback_make(on_grounded, NULL));
}
```

== C++

```cpp
#include <string>
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    EcsModule world = ecs();
    // A floor whose top face is at y = 0.
    Entity floor = world.new_entity("Floor", world.root());
    floor.set_y(-0.5);
    auto floor_collider = floor.add_component(core().collider_3d());
    floor_collider.set_shape("box");
    floor_collider.set_size_x(20);
    floor_collider.set_size_y(1);
    floor_collider.set_size_z(20);

    // A 1.8-unit capsule that starts 2 units above the floor and falls.
    Entity player = world.new_entity("Player", world.root());
    player.set_y(2);
    auto controller = player.add_component(core().character_controller_3d());
    controller.set_radius(0.4);
    controller.set_height(1.8);
    controller.set_step_height(0.35);
    controller.set_max_slope_degrees(45);
    controller.set_on_grounded([](Physics3DGroundHit ground) {
        neo::print("landed on entity " + std::to_string(ground.entity_id.value_or(-1)));
    });
}
```

:::

For a complete player with mouse look, see the
[first-person controller recipe](recipe-fps-controller.md).

## How it moves each frame

While `enabled` is `true`, the component's update (after scripts, see
[Runtime Model](runtime-model.md)) does the following:

1. If grounded on a collider that moved since last frame, adds that collider's
   movement (translation only, not rotation) to this frame's motion.
2. Subtracts `gravity × dt` from `velocity_y` if `use_gravity` is `true`.
3. Moves by `(velocity_x, velocity_y, velocity_z) × dt` plus the platform motion,
   using the same sweep as `Move` (below).
4. If the move ended grounded and `velocity_y` was negative, sets `velocity_y`
   to `0`. An upward `velocity_y` (a jump) is kept.

`dt` is clamped to `0..0.1` seconds. Below 10 frames per second the controller
moves less than real time.

The sweep is continuous, so fast motion cannot tunnel through thin walls. It
casts the capsule along the motion, stops at the first hit, removes only the part
of the motion that goes into the surface, and repeats with what is left (up to
`max_iterations` times). Sliding along a wall therefore keeps the sideways part
of the motion. A step succeeds when there is headroom above it, the rest of
the horizontal motion fits on top of it, and the top is no higher than
`step_height` and no steeper than `max_slope_degrees`. Only a capsule that stood
on the ground steps up. On ground that is too steep it slides down. When walking downhill, the capsule follows the slope, so
it stays grounded instead of bouncing. It is never pulled down in the air: a jump
ends when the feet arrive, and walking off a ledge is a fall.

## Fields

All lengths are world units, angles are degrees, velocities are units per second.

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `enabled` | `boolean` | `true` | `false` stops all movement. The capsule still blocks other queries at its current place. |
| `radius` | `number` | `0.5` | Capsule radius. Clamped to `0.01..1000`. |
| `height` | `number` | `2` | Total capsule height, both rounded ends included. Clamped to at least `2 × radius`. |
| `center_x`, `center_y`, `center_z` | `number` | `0` | Capsule centre offset from the entity, in the entity's local axes. |
| `skin_width` | `number` | `0.02` | Gap kept between the capsule and surfaces, so it never rests at exactly zero distance. Clamped to `0..radius/2`. |
| `max_slope_degrees` | `number` | `50` | Steepest ground that counts as floor. Clamped to `0..89.9`. Steeper surfaces act as walls. |
| `step_height` | `number` | `0.3` | Tallest ledge climbed without jumping. `0` disables stepping. |
| `ground_snap_distance` | `number` | `0.2` | The most the capsule moves down in one move to follow a slope it walks down, and never more than a slope of `max_slope_degrees` would drop. `0` turns it off, so it hops down slopes. Not used in the air. |
| `max_iterations` | `number` | `6` | Slide iterations per move. Clamped to `1..16`. |
| `push_force` | `number` | `100` | The most force it pushes a [Rigidbody3D](component-rigidbody3d.md) with. `0` pushes nothing. |
| `layer` | `number` | `1` | Bitmask of the layers this capsule is on. |
| `mask` | `number` | `4294967295` (editor: `2147483647`) | Bitmask of layers it collides with. A collider blocks it only if `mask & other.layer ≠ 0` **and** `other.mask & layer ≠ 0`. |
| `include_triggers` | `boolean` | `false` | `true` makes [Trigger3D](component-trigger3d.md) volumes block movement. |
| `use_gravity` | `boolean` | `true` | Apply `gravity` to `velocity_y` each frame. |
| `gravity` | `number` | `9.81` | Downward acceleration. Negative values are treated as `0`. |
| `velocity_x`, `velocity_y`, `velocity_z` | `number` | `0` | World-space velocity applied every frame. Persists until you change it. |
| `grounded` | `boolean` | `false` | Read-only in practice: set by every move. |
| `ground_entity_id` | `number?` | `nil` | Id of the entity standing on, or `nil` in the air. |
| `ground_normal_x`, `ground_normal_y`, `ground_normal_z` | `number` | `0`, `1`, `0` | Normal of the ground under the capsule. |
| `collision_count` | `number` | `0` | Number of blocking hits in the last move. |
| `onCollision` | `((hit) -> ())?` | `nil` | Called for each blocking hit. Set it with `setOnCollision`. |
| `onGrounded` | `((ground) -> ())?` | `nil` | Called when the capsule lands. Set it with `setOnGrounded`. |

Fields are read each frame, so changes take effect on the next update.

## Methods

| Method | Returns | Behaviour |
| --- | --- | --- |
| `Move(x, y, z)` (`move` alias) | Move result | Moves by one world-space displacement **now**, with the sweep described above. Does not apply gravity or velocity, and does not scale by `dt`. |
| `setOnCollision(callback?)` | `()` | Sets `onCollision`. `nil`/`null` clears it. |
| `setOnGrounded(callback?)` | `()` | Sets `onGrounded`. `nil`/`null` clears it. |

Spellings: `controller:Move(x, y, z)` in Luau; `controller.Move(x, y, z)` in
Python, JavaScript, TypeScript and C# (C# also `SetOnGrounded`,
`SetOnCollision`); `controller.r#move(x, y, z)?` in Rust (`move` is a Rust
keyword); `controller.move(x, y, z)` in C++;
`neo_api_character_controller_3d_move(controller, x, y, z)` in C.

**Move result:**

| Field | Type | Meaning |
| --- | --- | --- |
| `moved_x`, `moved_y`, `moved_z` | `number` | Displacement actually applied, after collisions. |
| `grounded` | `boolean` | Grounded after the move. |
| `ground_entity_id` | `number?` | Ground entity id, or `nil`. |
| `ground_normal_x/y/z` | `number` | Ground normal. |
| `collisions` | `{ hit }` | Blocking hits in order (1-based in every language). |

**Collision hit** (`onCollision` argument and `collisions` items):

| Field | Type | Meaning |
| --- | --- | --- |
| `entity_id` | `number` | Id of the entity owning the collider that was hit. |
| `distance` | `number` | Distance travelled along the sweep before the hit. |
| `x`, `y`, `z` | `number` | World-space contact point. |
| `normal_x/y/z` | `number` | Surface normal at the contact, pointing toward the capsule. |
| `is_trigger` | `boolean` | `true` if the hit was a trigger (only with `include_triggers`). |

**Ground** (`onGrounded` argument): `entity_id` (`number?`) and
`normal_x/y/z`.

## Edge cases

- **Calling `Move` and also setting velocity moves twice.** The component's own
  update always applies the velocity fields. Use one or the other per axis, or
  set `use_gravity = false` and all velocities to `0` to drive it only with `Move`.
- **`Move` before attachment** raises
  `CharacterController3D must be attached before Move is called`.
- **`Move` with a non-finite number** (`NaN`, infinity) raises an error.
  Non-finite field values are treated as `0` instead.
- **Disabled.** `Move` returns zero motion and `grounded = false`, and calls no
  callbacks.
- **`onGrounded` fires on the transition only**: from not grounded to grounded.
  Spawning on the floor fires it on the first update. Standing still does not
  fire it again.
- **`onCollision` fires during the move**, before the move result is returned.
  Every hit fires it, including the floor while walking, so it can fire every
  frame.
- **Errors in callbacks** propagate out of the update (or out of `Move`) and are
  reported like any script error.
- **Moving platforms** carry the capsule by their translation only. A rotating
  platform does not turn or orbit the capsule.
- **Rotating the entity** turns the `center_*` offset with it, but the capsule
  itself always stays upright. Arbitrary capsule orientation is not supported.
- **A Collider3D on a child entity blocks its own controller.** The sweep skips
  only the controller's own entity, so a child collider (a hand, a weapon) traps
  the capsule in place. Use [Trigger3D](component-trigger3d.md) for children, or
  give the child a `layer` that is not in the controller's `mask`.
- **Teleporting.** Set the entity's `x`, `y`, `position_z` directly; the next move
  starts from there. Also set `velocity_y = 0` to drop leftover fall speed.
- **Layers are bitmasks**, not indexes: layer `1` is bit 0, layer `2` is bit 1,
  layer `4` is bit 2. Use `1 << n` (or `2^n`) to build them.
- **Bodies are pushed sideways only**, up to the character's own speed. A body
  that is too heavy, or has too much friction, for `push_force` stays where it is.
  A force of `100` moves about 20 kg over a floor with the default friction. What
  the character stands on isn't pushed.

## Related pages

- [First-person controller](recipe-fps-controller.md): a full player built on this component.
- [Collider3D](component-collider3d.md) and [Trigger3D](component-trigger3d.md): what it collides with.
- [MouseLook3D](component-mouselook3d.md): turning the player with the mouse.
- [Physics runtime](physics-runtime.md): `physics3d.sweepCapsule` runs the same sweep without moving anything.

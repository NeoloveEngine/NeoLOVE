<!-- page: component-joint3d | Joint3D -->
# Joint3D

Holds a [Rigidbody3D](component-rigidbody3d.md) to another one, or to a fixed
place in the world. Use it for doors, wheels, chains, pendulums, lifts,
suspension, grappling hooks and things that break off.

Put Joint3D on the entity with the Rigidbody3D, or on one of its children. An
entity can have several joints.

## Example

A door that swings on a hinge, stops at 100 degrees and closes itself. A hard
enough hit tears it off. Run this in a 3D project's entry script. Native projects
use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local door = ecs.newEntity("Door", ecs.root)
door.y = 1
local shape = door:AddComponent(core.Collider3D)
shape.size_x, shape.size_y, shape.size_z = 1, 2, 0.1
local body = door:AddComponent(core.Rigidbody3D)
body.mass = 10

-- The hinge is at the door's left edge and turns around the y axis.
local hinge = door:AddComponent(core.Joint3D)
hinge.kind = "hinge"
hinge.anchor_x = -0.5
hinge.use_limits = true
hinge.lower_limit = 0
hinge.upper_limit = 100

-- Pull it back to 0 degrees.
hinge.use_spring = true
hinge.stiffness = 5
hinge.damping = 2

hinge.break_force = 5000
hinge:setOnBreak(function()
    print("the door came off")
end)

body:addAngularImpulse({ x = 0, y = 10, z = 0 })
```

== Python

```python
from neolove import core, ecs

door = ecs.newEntity("Door", ecs.root)
door.y = 1
shape = door.AddComponent(core.Collider3D)
shape.size_x, shape.size_y, shape.size_z = 1, 2, 0.1
body = door.AddComponent(core.Rigidbody3D)
body.mass = 10

# The hinge is at the door's left edge and turns around the y axis.
hinge = door.AddComponent(core.Joint3D)
hinge.kind = "hinge"
hinge.anchor_x = -0.5
hinge.use_limits = True
hinge.lower_limit = 0
hinge.upper_limit = 100

# Pull it back to 0 degrees.
hinge.use_spring = True
hinge.stiffness = 5
hinge.damping = 2

hinge.break_force = 5000
hinge.setOnBreak(lambda joint: print("the door came off"))

body.addAngularImpulse({"x": 0, "y": 10, "z": 0})
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        Entity door = game.Ecs.NewEntity("Door", game.Ecs.Root);
        door.Y = 1;
        Collider3D shape = door.AddComponent(game.Core.Collider3D);
        shape.SizeX = 1;
        shape.SizeY = 2;
        shape.SizeZ = 0.1;
        Rigidbody3D body = door.AddComponent(game.Core.Rigidbody3D);
        body.Mass = 10;

        // The hinge is at the door's left edge and turns around the y axis.
        Joint3D hinge = door.AddComponent(game.Core.Joint3D);
        hinge.Kind = "hinge";
        hinge.AnchorX = -0.5;
        hinge.UseLimits = true;
        hinge.LowerLimit = 0;
        hinge.UpperLimit = 100;

        // Pull it back to 0 degrees.
        hinge.UseSpring = true;
        hinge.Stiffness = 5;
        hinge.Damping = 2;

        hinge.BreakForce = 5000;
        hinge.SetOnBreak(joint => game.Print("the door came off"));

        body.AddAngularImpulse(new Vec3(0, 10, 0));
    }
}
```

== JavaScript

```javascript
const door = ecs.newEntity("Door", ecs.root);
door.y = 1;
const shape = door.AddComponent(core.Collider3D);
shape.size_x = 1;
shape.size_y = 2;
shape.size_z = 0.1;
const body = door.AddComponent(core.Rigidbody3D);
body.mass = 10;

// The hinge is at the door's left edge and turns around the y axis.
const hinge = door.AddComponent(core.Joint3D);
hinge.kind = "hinge";
hinge.anchor_x = -0.5;
hinge.use_limits = true;
hinge.lower_limit = 0;
hinge.upper_limit = 100;

// Pull it back to 0 degrees.
hinge.use_spring = true;
hinge.stiffness = 5;
hinge.damping = 2;

hinge.break_force = 5000;
hinge.setOnBreak(() => print("the door came off"));

body.addAngularImpulse({ x: 0, y: 10, z: 0 });
```

== TypeScript

```typescript
const door = ecs.newEntity("Door", ecs.root);
door.y = 1;
const shape = door.AddComponent(core.Collider3D);
shape.size_x = 1;
shape.size_y = 2;
shape.size_z = 0.1;
const body = door.AddComponent(core.Rigidbody3D);
body.mass = 10;

// The hinge is at the door's left edge and turns around the y axis.
const hinge = door.AddComponent(core.Joint3D);
hinge.kind = "hinge";
hinge.anchor_x = -0.5;
hinge.use_limits = true;
hinge.lower_limit = 0;
hinge.upper_limit = 100;

// Pull it back to 0 degrees.
hinge.use_spring = true;
hinge.stiffness = 5;
hinge.damping = 2;

hinge.break_force = 5000;
hinge.setOnBreak(() => print("the door came off"));

body.addAngularImpulse({ x: 0, y: 10, z: 0 });
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let ecs = ecs()?;
    let door = ecs.new_entity("Door", Some(&ecs.root()?), None, None)?;
    door.set_y(1.0)?;
    let shape = door.add_component(&core()?.collider_3d()?)?;
    shape.set_size_x(1.0)?;
    shape.set_size_y(2.0)?;
    shape.set_size_z(0.1)?;
    let body = door.add_component(&core()?.rigidbody_3d()?)?;
    body.set_mass(10.0)?;

    // The hinge is at the door's left edge and turns around the y axis.
    let hinge = door.add_component(&core()?.joint_3d()?)?;
    hinge.set_kind("hinge")?;
    hinge.set_anchor_x(-0.5)?;
    hinge.set_use_limits(true)?;
    hinge.set_lower_limit(0.0)?;
    hinge.set_upper_limit(100.0)?;

    // Pull it back to 0 degrees.
    hinge.set_use_spring(true)?;
    hinge.set_stiffness(5.0)?;
    hinge.set_damping(2.0)?;

    hinge.set_break_force(5000.0)?;
    hinge.set_on_break(|_joint: Joint3D| {
        neolove::print("the door came off");
        Ok(())
    })?;

    body.add_angular_impulse(&Vec3 { x: 0.0, y: 10.0, z: 0.0 })?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

static void on_break(NeoApiJoint3D joint, void *user) {
    (void)joint;
    (void)user;
    neo_print("the door came off");
}

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule ecs = neo_api_ecs();
    NeoApiOptionalNumber none = neo_api_optional_number_none();
    NeoApiEntity door = neo_api_ecs_module_new_entity(ecs, "Door", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_y(door, 1);
    NeoApiCollider3D shape = neo_api_entity_add_collider_3d(door);
    neo_api_collider_3d_set_size_x(shape, 1);
    neo_api_collider_3d_set_size_y(shape, 2);
    neo_api_collider_3d_set_size_z(shape, 0.1);
    NeoApiRigidbody3D body = neo_api_entity_add_rigidbody_3d(door);
    neo_api_rigidbody_3d_set_mass(body, 10);

    /* The hinge is at the door's left edge and turns around the y axis. */
    NeoApiJoint3D hinge = neo_api_entity_add_joint_3d(door);
    neo_api_joint_3d_set_kind(hinge, NEO_API_JOINT_3D_KIND_HINGE);
    neo_api_joint_3d_set_anchor_x(hinge, -0.5);
    neo_api_joint_3d_set_use_limits(hinge, true);
    neo_api_joint_3d_set_lower_limit(hinge, 0);
    neo_api_joint_3d_set_upper_limit(hinge, 100);

    /* Pull it back to 0 degrees. */
    neo_api_joint_3d_set_use_spring(hinge, true);
    neo_api_joint_3d_set_stiffness(hinge, 5);
    neo_api_joint_3d_set_damping(hinge, 2);

    neo_api_joint_3d_set_break_force(hinge, 5000);
    neo_api_joint_3d_set_on_break(hinge, neo_api_joint_3d_on_break_callback_make(on_break, NULL));

    neo_api_rigidbody_3d_add_angular_impulse(body, (NeoApiVec3){0, 10, 0});
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    EcsModule world = ecs();
    Entity door = world.new_entity("Door", world.root());
    door.set_y(1);
    auto shape = door.add_component(core().collider_3d());
    shape.set_size_x(1);
    shape.set_size_y(2);
    shape.set_size_z(0.1);
    auto body = door.add_component(core().rigidbody_3d());
    body.set_mass(10);

    // The hinge is at the door's left edge and turns around the y axis.
    auto hinge = door.add_component(core().joint_3d());
    hinge.set_kind("hinge");
    hinge.set_anchor_x(-0.5);
    hinge.set_use_limits(true);
    hinge.set_lower_limit(0);
    hinge.set_upper_limit(100);

    // Pull it back to 0 degrees.
    hinge.set_use_spring(true);
    hinge.set_stiffness(5);
    hinge.set_damping(2);

    hinge.set_break_force(5000);
    hinge.set_on_break([](Joint3D) { neo::print("the door came off"); });

    body.add_angular_impulse(Vec3{0, 10, 0});
}
```
:::

## Kinds

| `kind` | What the body can still do | Use it for |
| --- | --- | --- |
| `"ball"` | Turn every way around the anchor. | Chains, pendulums, limbs. |
| `"hinge"` | Turn around the axis through the anchor. | Doors, wheels, levers. |
| `"slider"` | Move along the axis, without turning. | Lifts, drawers, pistons. |
| `"fixed"` | Nothing. | Parts that break off. |
| `"rope"` | Everything, up to `length` from the far end. | Ropes, leashes, grappling hooks. |
| `"spring"` | Everything, but it is pulled or pushed to `length` from the far end. | Suspension, bungees. |

## Fields

### Where it is

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `enabled` | `boolean` | `true` | Turning it off lets go. |
| `kind` | `string` | `"ball"` | See [Kinds](#kinds). |
| `connected_entity` | `Entity?` | `nil` | What it is joined to: this entity's body, or that of its nearest parent with one. An entity without a body stands for the parent body of the joint's own body, or the world. |
| `connected_name` | `string` | `""` | The name of the entity to use while `connected_entity` is `nil`. Set it in the Inspector. It looks below the joint's entity first, then below each parent. |
| `anchor_x/y/z` | `number` | `0` | Where the joint is, from the entity's origin along its own axes. |
| `axis_x/y/z` | `number` | `0, 1, 0` | The entity's own direction to turn around or slide along. For a ball with limits, the direction that stays inside the cone. |
| `connected_anchor_x/y/z` | `number` | `0` | The far end of a rope or spring, from the connected entity's origin. In the world when it is joined to that. Other kinds ignore it. |

The two bodies keep the position and rotation that they had to each other when the
joint started. A change to any field of this table, or of the connected entity,
starts the joint again from where the bodies are then.

### How it behaves

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `use_limits` | `boolean` | `false` | Keep hinges and sliders between the limits, and balls in a cone. |
| `lower_limit`, `upper_limit` | `number` | `0` | Degrees of a hinge (`-179..179`), units of a slider. A ball leans at most `upper_limit` degrees. |
| `motor_speed` | `number` | `0` | Degrees or units per second a hinge or slider drives at. |
| `max_motor_force` | `number` | `0` | The most force (or torque) the motor has. `0` turns the motor off. |
| `use_spring` | `boolean` | `false` | Pull a hinge or slider to `target`. It replaces `motor_speed`, and a `max_motor_force` above `0` limits it. |
| `target` | `number` | `0` | Where the spring pulls to, in degrees or units. |
| `stiffness` | `number` | `50` | Force for each unit away, or torque for each radian. |
| `damping` | `number` | `5` | Force against each unit per second. Too little keeps it bouncing. |
| `length` | `number` | `0` | The longest a rope gets, or the length a spring rests at. `0` uses the distance at the start. |
| `contacts_enabled` | `boolean` | `false` | Let the two joined bodies collide with each other. |
| `break_force` | `number` | `0` | Break when `force` is above this. `0` never breaks. |

### What it reports

| Field | Type | Meaning |
| --- | --- | --- |
| `position` | `number` | Degrees a hinge turned (`-180..180`), units a slider moved, or the length of a rope or spring. |
| `force` | `number` | How hard it held on in the last step. A resting body of 1 kg needs `9.81`. |
| `broken` | `boolean` | Whether it broke. Set it to `false` to join the bodies again where they are. |
| `onBreak` | `((joint) -> ())?` | Called once when it breaks. |

## Methods

| Method | Effect |
| --- | --- |
| `connect(entity?)` | Sets `connected_entity`, clears `connected_name` and repairs a broken joint. `nil` joins it to the world. |
| `setOnBreak(callback?)` | Sets `onBreak`. `nil` clears it. |

## Recipes

- **Chain:** give each link a `"ball"` joint with its anchor at the end that
  touches the link before, connected to that link. Leave out the connection of the
  first to hang it up.
- **Wheel:** connect a `"hinge"` on the wheel to the car, with the axis along the
  axle. Drive with `motor_speed` and `max_motor_force`.
- **Grappling hook:** add a `"rope"` when the hook hits. Set `connected_anchor_*`
  to the hit point and `length` to the distance, and shorten `length` to pull.

## Edge cases

- **A joint needs a body that is simulated:** a Rigidbody3D on its entity or a
  parent, enabled, not static, and with `auto_resolve`. Without one, it does nothing.
- **Deleting the connected entity** lets go.
- **The other body can be static, kinematic, or a child or parent.**
- **An unknown `kind`, or a `connected_name` that no entity has,** raises an error.
- **Heavy things on light ones stretch.** Joints between bodies whose masses differ
  by more than about ten times are soft. Bring the masses closer.
- **Hinge limits work within half a turn** either way.
- **Teleporting** a joined body makes the joint pull it back.

## Related pages

- [Rigidbody3D](component-rigidbody3d.md)
- [Collider3D](component-collider3d.md)
- [Bolt2D](component-bolt2d.md) and [Rope2D](component-rope2d.md): joints in 2D.
- [Physics runtime](physics-runtime.md)

<!-- page: pose | Pose and Vec3 -->
# Pose and Vec3

Globals: `Pose`, `Vec3`

A `Pose` is a place and a rotation in 3D, together. It knows where it looks and
which way is up, so aiming, following and moving forward need no sines and
cosines. A `Vec3` is a point or a direction that you can calculate with.

If you know Roblox: a `Pose` does the job of a `CFrame`.

An entity faces **-Z** when it isn't turned. Its right is **+X** and up is
**+Y**. All angles are in **degrees**, like `rotation_x`, `rotation_y` and
`rotation_z`.

## Entities

These work on any entity and include everything that its parents do to it.

| Method | What it does |
| --- | --- |
| `entity:getLookVector()` | The direction it faces in the world, with length 1. |
| `entity:getRightVector()` | The direction to its right. |
| `entity:getUpVector()` | The direction of its top. |
| `entity:lookAt(target, up?)` | Turns it to face another entity or a point in the world. |
| `entity:getPose()` | Its place and rotation in the world. |
| `entity:setPose(pose)` | Puts it there. Scale stays as it is. |
| `entity:getLocalPose()`, `entity:setLocalPose(pose)` | The same, relative to its parent. |

`setPose` and `lookAt` write `x`, `y`, `position_z` and the three rotations. Of
all angles that mean the same they take those nearest to the current ones, so an
entity that keeps turning goes on past 180 instead of jumping to -180.

These methods are for 3D. In 2D, use `rotation` and
[`transform.lookAt`](transforms.md).

## Example

Run this in a project's entry script. Native projects use the corresponding
`native/src/game.*` file.

::: tabs
== Luau

```luau
local turret = ecs.newEntity("Turret", ecs.root)
turret:setPose(Pose.new(0, 2, 0))

-- Face a point. The look vector points there.
turret:lookAt(Vec3(10, 2, 0))
local look = turret:getLookVector()
print("looks along", look.x, look.y, look.z)

-- Put a shell 3 units in front of the barrel, turned the same way.
local shell = ecs.newEntity("Shell", ecs.root)
shell:setPose(turret:getPose():offset(0, 0, -3))
print("shell at", shell.x, shell.y, shell.position_z)

-- Move forward at 20 units per second for half a second.
shell:setPose(shell:getPose() + look * 20 * 0.5)
print("shell flew to", shell.x, shell.y, shell.position_z)

-- Where is the shell, seen from the turret? 13 in front of it.
local seen = turret:getPose():pointToLocal(shell:getPose().position)
print("in front", -seen.z)

-- Halfway between two poses.
local left = Pose.new(0, 0, 0):turn(0, 90, 0)
local middle = Pose.identity:lerp(left, 0.5)
print("turned", middle.rotation.y)
```

== Python

```python
from neolove import Pose, Vec3, ecs

turret = ecs.newEntity("Turret", ecs.root)
turret.setPose(Pose.new(0, 2, 0))

# Face a point. The look vector points there.
turret.lookAt(Vec3(10, 2, 0))
look = turret.getLookVector()
print("looks along", look.x, look.y, look.z)

# Put a shell 3 units in front of the barrel, turned the same way.
shell = ecs.newEntity("Shell", ecs.root)
shell.setPose(turret.getPose().offset(0, 0, -3))
print("shell at", shell.x, shell.y, shell.position_z)

# Move forward at 20 units per second for half a second.
shell.setPose(shell.getPose() + look * 20 * 0.5)
print("shell flew to", shell.x, shell.y, shell.position_z)

# Where is the shell, seen from the turret? 13 in front of it.
seen = turret.getPose().pointToLocal(shell.getPose().position)
print("in front", -seen.z)

# Halfway between two poses.
left = Pose.new(0, 0, 0).turn(0, 90, 0)
middle = Pose.identity.lerp(left, 0.5)
print("turned", middle.rotation.y)
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        Entity turret = game.Ecs.NewEntity("Turret", game.Ecs.Root);
        turret.SetPose(Pose.New(0, 2, 0));

        // Face a point. The look vector points there.
        turret.LookAt(new Vec3(10, 2, 0));
        Vec3 look = turret.GetLookVector();
        game.Print("looks along", look.X, look.Y, look.Z);

        // Put a shell 3 units in front of the barrel, turned the same way.
        Entity shell = game.Ecs.NewEntity("Shell", game.Ecs.Root);
        shell.SetPose(turret.GetPose().Offset(0, 0, -3));
        game.Print("shell at", shell.X, shell.Y, shell.PositionZ);

        // Move forward at 20 units per second for half a second.
        shell.SetPose(shell.GetPose() + look * 20 * 0.5);
        game.Print("shell flew to", shell.X, shell.Y, shell.PositionZ);

        // Where is the shell, seen from the turret? 13 in front of it.
        Vec3 seen = turret.GetPose().PointToLocal(shell.GetPose().Position);
        game.Print("in front", -seen.Z);

        // Halfway between two poses.
        Pose left = Pose.New(0, 0, 0).Turn(0, 90, 0);
        Pose middle = Pose.Identity.Lerp(left, 0.5);
        game.Print("turned", middle.Rotation.Y);
    }
}
```

== JavaScript

```javascript
const turret = ecs.newEntity("Turret", ecs.root);
turret.setPose(Pose.new(0, 2, 0));

// Face a point. The look vector points there.
turret.lookAt(Vec3(10, 2, 0));
const look = turret.getLookVector();
print("looks along", look.x, look.y, look.z);

// Put a shell 3 units in front of the barrel, turned the same way.
const shell = ecs.newEntity("Shell", ecs.root);
shell.setPose(turret.getPose().offset(0, 0, -3));
print("shell at", shell.x, shell.y, shell.position_z);

// Move forward at 20 units per second for half a second.
shell.setPose(shell.getPose().moveBy(look.mul(20 * 0.5)));
print("shell flew to", shell.x, shell.y, shell.position_z);

// Where is the shell, seen from the turret? 13 in front of it.
const seen = turret.getPose().pointToLocal(shell.getPose().position);
print("in front", -seen.z);

// Halfway between two poses.
const left = Pose.new(0, 0, 0).turn(0, 90, 0);
const middle = Pose.identity.lerp(left, 0.5);
print("turned", middle.rotation.y);
```

== TypeScript

```typescript
const turret = ecs.newEntity("Turret", ecs.root);
turret.setPose(Pose.new(0, 2, 0));

// Face a point. The look vector points there.
turret.lookAt(Vec3(10, 2, 0));
const look = turret.getLookVector();
print("looks along", look.x, look.y, look.z);

// Put a shell 3 units in front of the barrel, turned the same way.
const shell = ecs.newEntity("Shell", ecs.root);
shell.setPose(turret.getPose().offset(0, 0, -3));
print("shell at", shell.x, shell.y, shell.position_z);

// Move forward at 20 units per second for half a second.
shell.setPose(shell.getPose().moveBy(look.mul(20 * 0.5)));
print("shell flew to", shell.x, shell.y, shell.position_z);

// Where is the shell, seen from the turret? 13 in front of it.
const seen = turret.getPose().pointToLocal(shell.getPose().position);
print("in front", -seen.z);

// Halfway between two poses.
const left = Pose.new(0, 0, 0).turn(0, 90, 0);
const middle = Pose.identity.lerp(left, 0.5);
print("turned", middle.rotation.y);
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let (ecs, pose) = (ecs()?, pose()?);
    let turret = ecs.new_entity("Turret", Some(&ecs.root()?), None, None)?;
    turret.set_pose(&pose.new(Some(0.0), Some(2.0), Some(0.0))?)?;

    // Face a point. The look vector points there.
    turret.look_at(vec3(10.0, 2.0, 0.0), None)?;
    let look = turret.get_look_vector()?;
    neolove::print(format!("looks along {:.2} {:.2} {:.2}", look.x, look.y, look.z));

    // Put a shell 3 units in front of the barrel, turned the same way.
    let shell = ecs.new_entity("Shell", Some(&ecs.root()?), None, None)?;
    shell.set_pose(&turret.get_pose()?.offset(0.0, 0.0, -3.0)?)?;
    neolove::print(format!("shell at {:.2} {:.2} {:.2}", shell.x()?, shell.y()?, shell.position_z()?));

    // Move forward at 20 units per second for half a second.
    shell.set_pose(&shell.get_pose()?.move_by(&(look * 20.0 * 0.5))?)?;
    neolove::print(format!("shell flew to {:.2} {:.2} {:.2}", shell.x()?, shell.y()?, shell.position_z()?));

    // Where is the shell, seen from the turret? 13 in front of it.
    let seen = turret.get_pose()?.point_to_local(&shell.get_pose()?.position()?)?;
    neolove::print(format!("in front {:.2}", -seen.z));

    // Halfway between two poses.
    let left = pose.identity()?.turn(0.0, 90.0, 0.0)?;
    let middle = pose.identity()?.lerp(&left, 0.5)?;
    neolove::print(format!("turned {:.2}", middle.rotation()?.y));
    Ok(())
}
```

== C

```c
#include <stdio.h>
#include "neolove_api.h"

static void say(const char *what, NeoApiVec3 where) {
    char text[96];
    snprintf(text, sizeof text, "%s %.2f %.2f %.2f", what, where.x, where.y, where.z);
    neo_print(text);
}

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule ecs = neo_api_ecs();
    NeoApiPose identity = neo_api_pose_module_get_identity(neo_api_pose());
    NeoApiOptionalNumber none = neo_api_optional_number_none();
    NeoApiOptionalVec3 up = neo_api_optional_vec3_none();
    NeoApiEntity turret = neo_api_ecs_module_new_entity(ecs, "Turret", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_pose(turret, neo_api_pose_offset(identity, 0, 2, 0));

    /* Face a point. The look vector points there. */
    neo_api_entity_look_at(turret, neo_api_vec3_to_value(neo_api_vec3(10, 2, 0)), up);
    NeoApiVec3 look = neo_api_entity_get_look_vector(turret);
    say("looks along", look);

    /* Put a shell 3 units in front of the barrel, turned the same way. */
    NeoApiEntity shell = neo_api_ecs_module_new_entity(ecs, "Shell", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_pose(shell, neo_api_pose_offset(neo_api_entity_get_pose(turret), 0, 0, -3));
    say("shell at", neo_api_pose_get_position(neo_api_entity_get_pose(shell)));

    /* Move forward at 20 units per second for half a second. */
    NeoApiVec3 movement = neo_api_vec3_mul(look, 20 * 0.5);
    neo_api_entity_set_pose(shell, neo_api_pose_move_by(neo_api_entity_get_pose(shell), movement));
    NeoApiVec3 place = neo_api_pose_get_position(neo_api_entity_get_pose(shell));
    say("shell flew to", place);

    /* Where is the shell, seen from the turret? 13 in front of it. */
    say("seen", neo_api_pose_point_to_local(neo_api_entity_get_pose(turret), place));

    /* Halfway between two poses. */
    NeoApiPose left = neo_api_pose_turn(identity, 0, 90, 0);
    say("turned", neo_api_pose_get_rotation(neo_api_pose_lerp(identity, left, 0.5)));
}
```

== C++

```cpp
#include <string>
#include "neolove_api.hpp"
using namespace neo::api;

static void say(const std::string &what, Vec3 where) {
    neo::print(what + " " + std::to_string(where.x) + " " + std::to_string(where.y) + " " + std::to_string(where.z));
}

extern "C" void game_start(void *) {
    Pose identity = pose().identity();
    Entity turret = ecs().new_entity("Turret", ecs().root());
    turret.set_pose(identity.offset(0, 2, 0));

    // Face a point. The look vector points there.
    turret.look_at(Vec3{10, 2, 0});
    Vec3 look = turret.get_look_vector();
    say("looks along", look);

    // Put a shell 3 units in front of the barrel, turned the same way.
    Entity shell = ecs().new_entity("Shell", ecs().root());
    shell.set_pose(turret.get_pose().offset(0, 0, -3));
    say("shell at", shell.get_pose().position());

    // Move forward at 20 units per second for half a second.
    shell.set_pose(shell.get_pose().move_by(look * 20 * 0.5));
    Vec3 place = shell.get_pose().position();
    say("shell flew to", place);

    // Where is the shell, seen from the turret? 13 in front of it.
    say("seen", turret.get_pose().point_to_local(place));

    // Halfway between two poses.
    Pose left = identity.turn(0, 90, 0);
    say("turned", identity.lerp(left, 0.5).rotation());
}
```

:::

## Make a pose

| Function | Result |
| --- | --- |
| `Pose.new(x?, y?, z?)` | At a place, not turned. |
| `Pose.at(position, rotation?)` | At a place, turned by a `Vec3` of degrees. |
| `Pose.lookAt(from, target, up?)` | At `from`, facing `target`. |
| `Pose.lookAlong(from, direction, up?)` | At `from`, facing a direction. |
| `Pose.fromRotation(x, y, z)` | At the origin, turned like an entity with these angles. |
| `Pose.fromAxisAngle(axis, degrees)` | At the origin, turned around an axis. |
| `Pose.identity` | At the origin, not turned. |

`up` is the direction that the top should lean to. It is `Vec3(0, 1, 0)` unless
you say otherwise, and has no say when you look exactly along it. Looking from a
place at itself keeps the rotation.

## Read a pose

| Field | Meaning |
| --- | --- |
| `x`, `y`, `z`, `position` | The place. |
| `rotation` | The angles in degrees, as a `Vec3`. |
| `lookVector`, `rightVector`, `upVector` | Where it faces, its right and its top, with length 1. |

## Change a pose

A pose never changes. These return a new one, so remember to use the result.

| Method | Result |
| --- | --- |
| `pose:offset(x, y, z)` | Moved along its own axes. `offset(0, 0, -5)` is 5 forward. |
| `pose:turn(x, y, z)` | Turned around its own axes, in degrees. `turn(0, 90, 0)` turns left. |
| `pose:moveBy(vector)`, `pose + vector`, `pose - vector` | Moved along the world's axes. |
| `pose:moveTo(position)` | At another place with the same rotation. |
| `pose:face(target, up?)` | At the same place, facing a point. |
| `pose:lerp(goal, alpha)` | Between this pose (0) and the goal (1). It turns the short way at an even speed. |
| `pose:mul(other)`, `pose * other` | `other` is relative to `pose`. The result is where that is in the world. |
| `pose:toLocal(other)` | The opposite: where `other` is, seen from `pose`. |
| `pose:inverse()` | The pose that undoes this one. |

| Method | Result |
| --- | --- |
| `pose:pointToWorld(point)`, `pose * point` | A point relative to the pose, in the world. |
| `pose:pointToLocal(point)` | A point in the world, relative to the pose. |
| `pose:directionToWorld(direction)`, `pose:directionToLocal(direction)` | The same for directions, which turn but don't move. |
| `pose:angleTo(other)` | How far apart the rotations are, in degrees. |

## Calculate with Vec3

`Vec3(x?, y?, z?)` makes a vector. Every function of the engine that takes one
also takes a plain table with `x`, `y` and `z`, such as `{ x = 0, y = 1, z = 0 }`.

| Member | Result |
| --- | --- |
| `a + b`, `a - b`, `-a`, `a * 2`, `a / 2` | The same as `a:add(b)`, `a:sub(b)` and `a:mul(2)`. |
| `a.magnitude` | Its length. |
| `a.unit` | The same direction with length 1. The zero vector stays zero. |
| `a:distanceTo(b)` | The distance between two points. |
| `a:dot(b)` | For unit vectors: 1 when they point the same way, 0 at a right angle, -1 for opposites. |
| `a:cross(b)` | A direction at a right angle to both. |
| `a:angleTo(b)` | The angle between two directions, in degrees. |
| `a:lerp(b, alpha)` | Between `a` (0) and `b` (1). |

## In each language

- **Luau, Python** and **C#** have the operators. In C#, write
  `new Vec3(1, 2, 3)` and call the functions of `Pose` on the class, such as
  `Pose.LookAt(from, target)`.
- **JavaScript** and **TypeScript** have no operators for objects. Use the
  methods, such as `a.add(b)` and `pose.mul(other)`.
- **Rust** and **C++** have the operators on `Vec3`. Poses use methods. Make a
  vector with `vec3(1.0, 2.0, 3.0)` in Rust and `Vec3{1, 2, 3}` in C++, and a pose
  with `pose()?.look_at(...)` or `pose().look_at(...)`.
- **C** has functions, such as `neo_api_vec3_add(a, b)` and
  `neo_api_pose_offset(pose, 0, 0, -5)`.

In C#, Rust, C and C++ a `Vec3` is a copy that calculates without asking the
engine.

## Edge cases

- Numbers that aren't finite, and values that aren't vectors or poses, raise an
  error that says which argument is wrong.
- A parent with a scale of 0 has no inside, so `setPose` on its child writes 0 on
  that axis.
- Scale isn't part of a pose. `offset` and `pointToWorld` measure in world units.

## Related pages

- [3D rendering](rendering-3d.md)
- [Rigidbody3D](component-rigidbody3d.md)
- [First-person controller](recipe-fps-controller.md)
- [Raycast shooting](recipe-raycast-shooting.md)
- [Transform and Query API](transforms.md)

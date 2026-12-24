<!-- page: component-rigidbody2d | Rigidbody2D -->
# Rigidbody2D

Simulate force, velocity, gravity and contacts for a 2D entity.

A dynamic body can move without a Collider2D. Attach one to participate in shape collision. Runtime fields can_sleep and continuous_collision default true, is_sleeping is a computed Boolean initially false.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("Rigidbody2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 32, 32
local component = entity:AddComponent(core.Rigidbody2D)
component.mass = 1
component.gravity_scale = 1
entity:AddComponent(core.Rect2D)
entity:AddComponent(core.Collider2D)
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("Rigidbody2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 32, 32
component = entity.AddComponent(core.Rigidbody2D)
component.mass = 1
component.gravity_scale = 1
entity.AddComponent(core.Rect2D)
entity.AddComponent(core.Collider2D)
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("Rigidbody2D example", game.Ecs.Root, 80, 80);
        entity.SizeX = 32;
        entity.SizeY = 32;
        var component = entity.AddComponent(game.Core.Rigidbody2D);
        component.Mass = 1;
        component.GravityScale = 1;
        entity.AddComponent(game.Core.Rect2D);
        entity.AddComponent(game.Core.Collider2D);
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("Rigidbody2D example", ecs.root, 80, 80);
entity.size_x = 32;
entity.size_y = 32;
const component = entity.AddComponent(core.Rigidbody2D);
component.mass = 1;
component.gravity_scale = 1;
entity.AddComponent(core.Rect2D);
entity.AddComponent(core.Collider2D);
```

== TypeScript

```typescript
const entity = ecs.newEntity("Rigidbody2D example", ecs.root, 80, 80);
entity.size_x = 32;
entity.size_y = 32;
const component = entity.AddComponent(core.Rigidbody2D);
component.mass = 1;
component.gravity_scale = 1;
entity.AddComponent(core.Rect2D);
entity.AddComponent(core.Collider2D);
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("Rigidbody2D example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(32.0)?;
    entity.set_size_y(32.0)?;
    let component = entity.add_component(&core()?.rigidbody_2d()?)?;
    component.set("mass", 1.0)?;
    component.set("gravity_scale", 1.0)?;
    entity.add_component(&core()?.rect_2d()?)?;
    entity.add_component(&core()?.collider_2d()?)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "Rigidbody2D example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 32);
    neo_api_entity_set_size_y(entity, 32);
    NeoApiRigidbody2D component = neo_api_entity_add_rigidbody_2d(entity);
    neo_set(component.raw, "mass", neo_number(1));
    neo_set(component.raw, "gravity_scale", neo_number(1));
    neo_api_entity_add_rect_2d(entity);
    neo_api_entity_add_collider_2d(entity);
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("Rigidbody2D example", world.root(), 80, 80);
    entity.set_size_x(32);
    entity.set_size_y(32);
    auto component = entity.add_component(core().rigidbody_2d());
    component.set("mass", 1);
    component.set("gravity_scale", 1);
    entity.add_component(core().rect_2d());
    entity.add_component(core().collider_2d());
}
```
:::

## Reference

**Shared API contract (Luau type notation):**

```luau
export type RigidbodyBoundsMode = "none" | "window"

export type Rigidbody2D = ComponentInstance & {
    velocity_x: number, velocity_y: number,
    force_x: number, force_y: number,
    acceleration_x: number, acceleration_y: number,
    gravity_x: number, gravity_y: number,
    gravity_scale: number,
    mass: number,
    inertia: number,
    linear_damping: number,
    angular_damping: number,
    restitution: number,
    friction: number,
    sleep_epsilon: number,
    bounds_mode: RigidbodyBoundsMode | string,
    freeze_x: boolean,
    freeze_y: boolean,
    freeze_rotation: boolean,
    is_static: boolean,
    is_kinematic: boolean,
    collision_enabled: boolean,
    grounded: boolean,
    max_speed: number,
    max_angular_speed: number,
    angular_velocity: number,
    torque: number,
    addForce: (self: Rigidbody2D, fx: number, fy: number) -> (),
    addImpulse: (self: Rigidbody2D, ix: number, iy: number) -> (),
    addTorque: (self: Rigidbody2D, torque: number) -> (),
    addAngularImpulse: (self: Rigidbody2D, impulse: number) -> (),
    setVelocity: (self: Rigidbody2D, vx: number, vy: number) -> (),
    getVelocity: (self: Rigidbody2D) -> (number, number),
    setAngularVelocity: (self: Rigidbody2D, omega: number) -> (),
    getAngularVelocity: (self: Rigidbody2D) -> number,
    setGravity: (self: Rigidbody2D, gx: number, gy: number) -> (),
}
```

## Defaults

| Group | Defaults |
| --- | --- |
| Linear state | velocity, force, acceleration `0,0` |
| Gravity | `0,980`, scale `1` |
| Mass/inertia | `1`, `0` (automatic inertia) |
| Damping | linear `0`, angular `0.5` |
| Material | restitution `0.25`, friction `0.45` |
| Sleep | epsilon `1` |
| Constraints | bounds `none`; all freeze flags `false` |
| Body mode | dynamic, collisions enabled, not grounded |
| Limits | max linear/angular speed `0` (unlimited) |
| Angular state | velocity and torque `0` |

A Collider2D's `friction` and `restitution` default to `-1`, which uses these body values. A non-negative collider value overrides them for that collider. Rapier averages the two surfaces' friction, so frictionless wall sliding needs zero friction on both the moving body and the wall.

Forces and torque accumulate until the physics step, then reset. Impulses change
velocity immediately using body mass/inertia. `set...` methods overwrite state.
Acceleration and scaled gravity are continuous. Static bodies force velocities
to zero. Freeze flags constrain axes. Positive speed limits clamp motion;
zero disables a limit. `grounded` is derived from contact normal. Window bounds
mode keeps the body's bounds inside the current logical window.

`collision_enabled = false` omits its collider from solving. A Collider without
a Rigidbody is represented as a static body. A Rigidbody may exist without a
Collider and still integrate motion.

`is_kinematic = true` makes a non-static body that only scripts move. Set
`velocity_x/y` and `angular_velocity`, and it keeps moving until they change, or
set the entity's position/rotation each update. Both push and carry dynamic
objects through collision and friction. After a move by position, the velocity
fields report how fast it was. Moving faster than 20,000 pixels per second is a
jump and pushes nothing. Freeze flags and speed limits apply to the velocities;
gravity, forces and damping don't. Static mode takes precedence. Kinematic bodies are not displaced by
collisions, including walls or other kinematic bodies. Add a kinematic Rigidbody
to each moving child hitbox: colliders do not inherit a parent's Rigidbody.
Static and kinematic poses stay under hierarchy/script control; only dynamic
poses are written back from the simulation.

Every field can change while the game runs, `is_static` and `is_kinematic`
included. A body that becomes kinematic stops until a script sets a velocity.

## Rigidbody method reference

All force, impulse, velocity, gravity, torque, and angular values are in the
engine's world-unit/second convention and return no status unless stated.

| Method | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `body:addForce(fx, fy)` | Force components. | `()` | Adds to `force_x/y`; multiple calls accumulate until the physics step consumes/resets them. Static/frozen axes may prevent resulting movement, but the call still updates stored force before stepping. |
| `body:addImpulse(ix, iy)` | Linear impulse components. | `()` | Immediately adds impulse divided by `max(mass, 0.0001)` to velocity. Speed limits/freeze/static constraints are enforced by the physics update, not necessarily by this immediate write. |
| `body:addTorque(torque)` | Scalar torque. | `()` | Accumulates into `torque` until the next step. Positive direction follows entity rotation convention. |
| `body:addAngularImpulse(impulse)` | Scalar angular impulse. | `()` | Immediately adds impulse divided by inertia; non-positive automatic inertia falls back to mass, each floored at `0.0001`. Later freeze/static/speed limits can suppress it. |
| `body:setVelocity(vx, vy)` | Linear velocity components. | `()` | Directly overwrites both fields. Does not clear force/acceleration. Non-finite values are invalid physics input. |
| `body:getVelocity()` | None. | Current `vx, vy`; missing/malformed fields fall back to zero internally. | Snapshot before the next integration/contact correction. |
| `body:setAngularVelocity(omega)` | Angular radians-per-second value. | `()` | Overwrites angular velocity without clearing torque. |
| `body:getAngularVelocity()` | None. | Current angular velocity number, falling back to zero for a missing field. | Snapshot only. |
| `body:setGravity(gx, gy)` | Gravity acceleration components. | `()` | Overwrites per-body gravity before `gravity_scale`; does not modify other bodies or current velocity. |

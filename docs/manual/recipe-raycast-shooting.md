<!-- page: recipe-raycast-shooting | Raycast shooting -->
# Raycast shooting

A hitscan weapon: when the left mouse button is pressed, cast a ray from the
camera along the view direction, report what it hit, and push the target with
an impulse. "Hitscan" means the shot arrives instantly; there is no bullet
object.

This recipe extends the [first-person controller](recipe-fps-controller.md). It
assumes that recipe's `player` entity (with CharacterController3D and yaw
MouseLook3D) and its `head` child entity (with Camera3D and pitch MouseLook3D).

## 1. The gun component

Create this file next to the controller's component file. It goes on the
**head** entity, because the head carries both the camera position and the
pitch.

::: tabs
== Luau

`hitscan_gun.luau`:

```luau
local HitscanGun = {
    range = Inspector(100),
    force = Inspector(6),
    player = Inspector(IEntity), -- excluded so the ray does not hit the shooter
    target = Inspector(IComponent), -- the Rigidbody3D to push when hit
}

function HitscanGun.update(entity, self, dt)
    if not input.isMousePressed("left") then
        return
    end
    -- World position and rotation include the parent's yaw and this entity's pitch.
    local x, y, z = entity:getWorldPosition3D()
    local pitch, yaw = entity:getWorldRotation3D()
    pitch, yaw = math.rad(pitch), math.rad(yaw)
    -- Forward is -Z at yaw 0; negative pitch looks down.
    local dx = -math.sin(yaw) * math.cos(pitch)
    local dy = math.sin(pitch)
    local dz = -math.cos(yaw) * math.cos(pitch)
    local hit = physics3d.raycast(x, y, z, dx, dy, dz, self.range, {
        exclude_entity_id = self.player.id,
        include_triggers = false, -- pass through Trigger3D volumes
    })
    if hit == nil then
        print("miss")
        return
    end
    print("hit entity", hit.entity_id, "at distance", hit.distance)
    if hit.entity_id == self.target:getEntity().id then
        self.target:addImpulse({ x = dx * self.force, y = dy * self.force, z = dz * self.force })
    end
end

return HitscanGun
```

== Python

`hitscan_gun.py`:

```python
import math
from neolove import Entity, IComponent, IEntity, Inspector, Rigidbody3D, component, input, physics3d


@component
class HitscanGun:
    entity: Entity  # supplied by NeoLOVE
    range = Inspector(100.0)
    force = Inspector(6.0)
    player: Entity = Inspector(IEntity)  # excluded so the ray does not hit the shooter
    target: Rigidbody3D = Inspector(IComponent)  # the body to push when hit

    def update(self, dt: float) -> None:
        if not input.isMousePressed("left"):
            return
        # World position and rotation include the parent's yaw and this entity's pitch.
        x, y, z = self.entity.getWorldPosition3D()
        pitch, yaw, _ = self.entity.getWorldRotation3D()
        pitch, yaw = math.radians(pitch), math.radians(yaw)
        # Forward is -Z at yaw 0; negative pitch looks down.
        dx = -math.sin(yaw) * math.cos(pitch)
        dy = math.sin(pitch)
        dz = -math.cos(yaw) * math.cos(pitch)
        hit = physics3d.raycast(x, y, z, dx, dy, dz, self.range,
                                {"exclude_entity_id": self.player.id, "include_triggers": False})
        if hit is None:
            print("miss")
            return
        print("hit entity", hit.entity_id, "at distance", hit.distance)
        target_entity = self.target.getEntity()
        if target_entity is not None and hit.entity_id == target_entity.id:
            self.target.addImpulse({"x": dx * self.force, "y": dy * self.force, "z": dz * self.force})
```

== C#

`HitscanGun.cs`:

```csharp
using System;
using NeoLOVE;

public class HitscanGun : ScriptComponent
{
    public HitscanGun(GameContext game) : base(game) { }

    [Inspector] public double Range => Field(100.0);
    [Inspector] public double Force => Field(6.0);

    protected override void OnUpdate(double dt)
    {
        if (!Game.Input.IsMousePressed("left")) return;
        var player = State.Get<Entity>("player"); // excluded so the ray does not hit the shooter
        var target = State.Get<Rigidbody3D>("target"); // the body to push when hit
        // World position and rotation include the parent's yaw and this entity's pitch.
        var (x, y, z) = Entity.GetWorldPosition3D();
        var (pitchDegrees, yawDegrees, _) = Entity.GetWorldRotation3D();
        double pitch = pitchDegrees * Math.PI / 180, yaw = yawDegrees * Math.PI / 180;
        // Forward is -Z at yaw 0; negative pitch looks down.
        double dx = -Math.Sin(yaw) * Math.Cos(pitch);
        double dy = Math.Sin(pitch);
        double dz = -Math.Cos(yaw) * Math.Cos(pitch);
        Physics3DRaycastHit hit = Game.Physics3D.Raycast(x, y, z, dx, dy, dz, Range,
            new Physics3DRaycastOptions { ExcludeEntityId = player.Id, IncludeTriggers = false });
        if (hit == null)
        {
            Game.Print("miss");
            return;
        }
        Game.Print("hit entity", hit.EntityId, "at distance", hit.Distance);
        if (hit.EntityId == target.GetEntity()?.Id)
            target.AddImpulse(new Vec3(dx * Force, dy * Force, dz * Force));
    }
}
```

== JavaScript

`hitscan_gun.js`:

```javascript
module.exports = neolove.component({
    range: Inspector(100),
    force: Inspector(6),
    player: Inspector(IEntity), // excluded so the ray does not hit the shooter
    target: Inspector(IComponent), // the Rigidbody3D to push when hit

    update(dt) {
        if (!input.isMousePressed("left")) return;
        // World position and rotation include the parent's yaw and this entity's pitch.
        const [x, y, z] = this.entity.getWorldPosition3D();
        const [pitchDegrees, yawDegrees] = this.entity.getWorldRotation3D();
        const pitch = pitchDegrees * Math.PI / 180;
        const yaw = yawDegrees * Math.PI / 180;
        // Forward is -Z at yaw 0; negative pitch looks down.
        const dx = -Math.sin(yaw) * Math.cos(pitch);
        const dy = Math.sin(pitch);
        const dz = -Math.cos(yaw) * Math.cos(pitch);
        const hit = physics3d.raycast(x, y, z, dx, dy, dz, this.range, {
            exclude_entity_id: this.player.id,
            include_triggers: false, // pass through Trigger3D volumes
        });
        if (!hit) {
            print("miss");
            return;
        }
        print("hit entity", hit.entity_id, "at distance", hit.distance);
        if (hit.entity_id === this.target.getEntity()?.id) {
            this.target.addImpulse({ x: dx * this.force, y: dy * this.force, z: dz * this.force });
        }
    },
});
```

== TypeScript

`hitscan_gun.ts`:

```typescript
export default neolove.component({
    range: Inspector(100),
    force: Inspector(6),
    player: Inspector(IEntity) as Entity, // excluded so the ray does not hit the shooter
    target: Inspector(IComponent) as Rigidbody3D, // the Rigidbody3D to push when hit

    update(dt: number) {
        if (!input.isMousePressed("left")) return;
        // World position and rotation include the parent's yaw and this entity's pitch.
        const [x, y, z] = this.entity.getWorldPosition3D();
        const [pitchDegrees, yawDegrees] = this.entity.getWorldRotation3D();
        const pitch = pitchDegrees * Math.PI / 180;
        const yaw = yawDegrees * Math.PI / 180;
        // Forward is -Z at yaw 0; negative pitch looks down.
        const dx = -Math.sin(yaw) * Math.cos(pitch);
        const dy = Math.sin(pitch);
        const dz = -Math.cos(yaw) * Math.cos(pitch);
        const hit = physics3d.raycast(x, y, z, dx, dy, dz, this.range, {
            exclude_entity_id: this.player.id,
            include_triggers: false, // pass through Trigger3D volumes
        });
        if (!hit) {
            print("miss");
            return;
        }
        print("hit entity", hit.entity_id, "at distance", hit.distance);
        if (hit.entity_id === this.target.getEntity()?.id) {
            this.target.addImpulse({ x: dx * this.force, y: dy * this.force, z: dz * this.force });
        }
    },
});
```

== Rust

`native/src/hitscan_gun.rs`:

```rust
use neolove::api::*;
use neolove::{Component, FromValue};

pub fn component(script: &mut Component) {
    script.field("range", 100.0);
    script.field("force", 6.0);
    // `player` (Entity, excluded from the ray) and `target` (Rigidbody3D) are set by game.rs.
    script.on_update(|entity, state, _dt| {
        if !input()?.is_mouse_pressed(Some("left"))? {
            return Ok(());
        }
        // World position and rotation include the parent's yaw and this entity's pitch.
        let (x, y, z) = entity.get_world_position_3d()?;
        let (pitch, yaw, _) = entity.get_world_rotation_3d()?;
        let (pitch, yaw) = (pitch.to_radians(), yaw.to_radians());
        // Forward is -Z at yaw 0; negative pitch looks down.
        let dx = -yaw.sin() * pitch.cos();
        let dy = pitch.sin();
        let dz = -yaw.cos() * pitch.cos();
        let player = Entity::from_value(state.get("player")?)?;
        let options = Physics3DRaycastOptions {
            exclude_entity_id: Some(player.id()?),
            include_triggers: Some(false), // pass through Trigger3D volumes
            ..Default::default()
        };
        let range = state.get("range")?.as_f64();
        let Some(hit) = physics_3d()?.raycast(x, y, z, dx, dy, dz, Some(range), Some(&options))? else {
            neolove::print("miss");
            return Ok(());
        };
        neolove::print(format!("hit entity {} at distance {}", hit.entity_id, hit.distance));
        let target = Rigidbody3D::from_value(state.get("target")?)?;
        if let Some(target_entity) = target.get_entity()? {
            if hit.entity_id == target_entity.id()? {
                let force = state.get("force")?.as_f64();
                target.add_impulse(&Vec3 { x: dx * force, y: dy * force, z: dz * force })?;
            }
        }
        Ok(())
    });
}
```

== C

`native/src/hitscan_gun.c`:

```c
#include <math.h>
#include <stdio.h>
#include "neolove_api.h"

#define DEGREES_TO_RADIANS 0.017453292519943295 /* M_PI is not part of C11 */

/* `player` (Entity, excluded from the ray) and `target` (Rigidbody3D) are set by game.c. */
NEO_TYPED_UPDATE(update) {
    (void)dt;
    if (!neo_api_input_module_is_mouse_pressed(neo_api_input(), "left")) return;
    /* World position and rotation include the parent's yaw and this entity's pitch. */
    NeoApiResultNumberNumberNumber position = neo_api_entity_get_world_position_3d(entity);
    NeoApiResultNumberNumberNumber rotation = neo_api_entity_get_world_rotation_3d(entity);
    double pitch = rotation.item_1 * DEGREES_TO_RADIANS;
    double yaw = rotation.item_2 * DEGREES_TO_RADIANS;
    /* Forward is -Z at yaw 0; negative pitch looks down. */
    double dx = -sin(yaw) * cos(pitch);
    double dy = sin(pitch);
    double dz = -cos(yaw) * cos(pitch);
    NeoApiEntity player = neo_api_entity_from_value(neo_get(state.raw, "player"));
    NeoApiPhysics3DRaycastOptions options = {
        .exclude_entity_id = neo_api_optional_number_some(neo_api_entity_get_id(player)),
        .include_triggers = neo_api_optional_boolean_some(false), /* pass through Trigger3D volumes */
    };
    NeoApiOptionalPhysics3DRaycastHit hit = neo_api_physics_3d_module_raycast(
        neo_api_physics_3d(), position.item_1, position.item_2, position.item_3, dx, dy, dz,
        neo_api_optional_number_some(neo_api_component_field_number(state, "range")),
        neo_api_optional_physics_3d_raycast_options_some(options));
    if (!hit.has_value) {
        neo_print("miss");
        return;
    }
    char text[96];
    snprintf(text, sizeof text, "hit entity %.0f at distance %g", hit.value.entity_id, hit.value.distance);
    neo_print(text);
    NeoApiRigidbody3D target = neo_api_rigidbody_3d_from_value(neo_get(state.raw, "target"));
    NeoApiEntity target_entity = neo_api_rigidbody_3d_get_entity(target);
    if (hit.value.entity_id == neo_api_entity_get_id(target_entity)) {
        double force = neo_api_component_field_number(state, "force");
        neo_api_rigidbody_3d_add_impulse(target, (NeoApiVec3){dx * force, dy * force, dz * force});
    }
}

NEO_COMPONENT(hitscan_gun) {
    neo_api_define_number_field("range", 100);
    neo_api_define_number_field("force", 6);
    neo_module_function("update", update, NULL);
}
```

== C++

`native/src/hitscan_gun.cpp`:

```cpp
#include <cmath>
#include <string>
#include "neolove_api.hpp"
using namespace neo::api;

NEO_COMPONENT(hitscan_gun) {
    neo::field("range", 100.0);
    neo::field("force", 6.0);
    // `player` (Entity, excluded from the ray) and `target` (Rigidbody3D) are set by game.cpp.
    on_update([](Entity entity, ComponentInstance state, double) {
        if (!input().is_mouse_pressed("left")) return;
        // World position and rotation include the parent's yaw and this entity's pitch.
        auto [x, y, z] = entity.get_world_position_3d();
        auto [pitch_degrees, yaw_degrees, roll] = entity.get_world_rotation_3d();
        (void)roll;
        const double to_radians = 3.14159265358979323846 / 180.0;
        double pitch = pitch_degrees * to_radians, yaw = yaw_degrees * to_radians;
        // Forward is -Z at yaw 0; negative pitch looks down.
        double dx = -std::sin(yaw) * std::cos(pitch);
        double dy = std::sin(pitch);
        double dz = -std::cos(yaw) * std::cos(pitch);
        Physics3DRaycastOptions options;
        options.exclude_entity_id = Entity(state["player"]).id();
        options.include_triggers = false; // pass through Trigger3D volumes
        auto hit = physics_3d().raycast(x, y, z, dx, dy, dz, state["range"].number(), options);
        if (!hit) {
            neo::print("miss");
            return;
        }
        neo::print("hit entity " + std::to_string(static_cast<long long>(hit->entity_id))
                   + " at distance " + std::to_string(hit->distance));
        Rigidbody3D target(state["target"]);
        auto target_entity = target.get_entity();
        if (target_entity && hit->entity_id == target_entity->id()) {
            double force = state["force"].number();
            target.add_impulse(Vec3{dx * force, dy * force, dz * force});
        }
    });
}
```

:::

| Field | Default | Meaning |
| --- | --- | --- |
| `range` | `100` | Longest shot, in world units. |
| `force` | `6` | Impulse applied to the target along the shot direction. Velocity change is `force / mass`. |
| `player` | none | The shooter's entity, excluded from the ray. **Required.** |
| `target` | none | The Rigidbody3D to push when it is hit. **Required** in this recipe. |

## 2. Add a target and attach the gun

Add these lines to the entry file from the first-person recipe. Native
languages: edit `native/src/game.*` only; the generated registration files
stay as they are.

::: tabs
== Luau

`main.luau`:

```luau
-- At the top of the file:
local HitscanGun = require("./hitscan_gun")

-- After the head entity is created:
-- Something to shoot: a 1 x 2 x 1 crate 6 units in front of the player, at eye height.
local crate = ecs.newEntity("Crate", ecs.root)
crate.y, crate.position_z = 1, -6
local crateMesh = crate:AddComponent(core.MeshRenderer3D)
crateMesh.primitive = "cube"
crateMesh.primitive_size_y = 2
crate:AddComponent(core.Collider3D).size_y = 2
local crateBody = crate:AddComponent(core.Rigidbody3D)

local gun = head:AddComponent(HitscanGun)
gun.player = player
gun.target = crateBody
```

== Python

`main.py`:

```python
# At the top of the file:
from hitscan_gun import HitscanGun

# After the head entity is created:
# Something to shoot: a 1 x 2 x 1 crate 6 units in front of the player, at eye height.
crate = ecs.newEntity("Crate", ecs.root)
crate.y, crate.position_z = 1, -6
crate_mesh = crate.AddComponent(core.MeshRenderer3D)
crate_mesh.primitive = "cube"
crate_mesh.primitive_size_y = 2
crate.AddComponent(core.Collider3D).size_y = 2
crate_body = crate.AddComponent(core.Rigidbody3D)

gun = head.AddComponent(HitscanGun)
gun.player = player
gun.target = crate_body
```

== C#

`main.cs`:

```csharp
// At the end of Start, after the head entity is created:
// Something to shoot: a 1 x 2 x 1 crate 6 units in front of the player, at eye height.
Entity crate = game.Ecs.NewEntity("Crate", game.Ecs.Root);
(crate.Y, crate.PositionZ) = (1, -6);
MeshRenderer3D crateMesh = crate.AddComponent(game.Core.MeshRenderer3D);
crateMesh.Primitive = "cube";
crateMesh.PrimitiveSizeY = 2;
crate.AddComponent(game.Core.Collider3D).SizeY = 2;
Rigidbody3D crateBody = crate.AddComponent(game.Core.Rigidbody3D);

ComponentState gun = head.AddComponent(new HitscanGun(game));
gun.Set("player", player);
gun.Set("target", crateBody);
```

== JavaScript

`main.js`:

```javascript
// At the top of the file:
const HitscanGun = require("./hitscan_gun");

// After the head entity is created:
// Something to shoot: a 1 x 2 x 1 crate 6 units in front of the player, at eye height.
const crate = ecs.newEntity("Crate", ecs.root);
crate.y = 1;
crate.position_z = -6;
const crateMesh = crate.AddComponent(core.MeshRenderer3D);
crateMesh.primitive = "cube";
crateMesh.primitive_size_y = 2;
crate.AddComponent(core.Collider3D).size_y = 2;
const crateBody = crate.AddComponent(core.Rigidbody3D);

const gun = head.AddComponent(HitscanGun);
gun.player = player;
gun.target = crateBody;
```

== TypeScript

`main.ts`:

```typescript
// At the top of the file:
import HitscanGun from "./hitscan_gun.ts";

// After the head entity is created:
// Something to shoot: a 1 x 2 x 1 crate 6 units in front of the player, at eye height.
const crate = ecs.newEntity("Crate", ecs.root);
crate.y = 1;
crate.position_z = -6;
const crateMesh = crate.AddComponent(core.MeshRenderer3D);
crateMesh.primitive = "cube";
crateMesh.primitive_size_y = 2;
crate.AddComponent(core.Collider3D).size_y = 2;
const crateBody = crate.AddComponent(core.Rigidbody3D);

const gun = head.AddComponent(HitscanGun);
gun.player = player;
gun.target = crateBody;
```

== Rust

`main.rs`:

```rust
// At the end of start, after the head entity is created:
// Something to shoot: a 1 x 2 x 1 crate 6 units in front of the player, at eye height.
let crate_entity = ecs.new_entity("Crate", Some(&root), None, None)?;
crate_entity.set_y(1.0)?;
crate_entity.set_position_z(-6.0)?;
let crate_mesh = crate_entity.add_component(&core.mesh_renderer_3d()?)?;
crate_mesh.set_primitive("cube")?;
crate_mesh.set_primitive_size_y(2.0)?;
crate_entity.add_component(&core.collider_3d()?)?.set_size_y(2.0)?;
let crate_body = crate_entity.add_component(&core.rigidbody_3d()?)?;

let gun = head.add_component_value(require_native("native/src/hitscan_gun.rs", None)?)?;
gun.set("player", &player)?;
gun.set("target", &crate_body)?;
```

== C

`main.c`:

```c
/* At the end of game_start, after the head entity is created: */
/* Something to shoot: a 1 x 2 x 1 crate 6 units in front of the player, at eye height. */
NeoApiEntity crate = neo_api_ecs_module_new_entity(ecs, "Crate", root, none, none);
neo_api_entity_set_y(crate, 1);
neo_api_entity_set_position_z(crate, -6);
NeoApiMeshRenderer3D crate_mesh = neo_api_entity_add_mesh_renderer_3d(crate);
neo_api_mesh_renderer_3d_set_primitive(crate_mesh, "cube");
neo_api_mesh_renderer_3d_set_primitive_size_y(crate_mesh, 2);
neo_api_collider_3d_set_size_y(neo_api_entity_add_collider_3d(crate), 2);
NeoApiRigidbody3D crate_body = neo_api_entity_add_rigidbody_3d(crate);

NeoValue gun_module = neo_api_require_native("native/src/hitscan_gun.c",
                                             neo_api_optional_native_options_none());
NeoApiComponentInstance gun =
    neo_api_entity_add_component(head, neo_api_component_from_value(gun_module));
neo_set(gun.raw, "player", player.raw);
neo_set(gun.raw, "target", crate_body.raw);
```

== C++

`main.cpp`:

```cpp
// At the end of game_start, after the head entity is created:
// Something to shoot: a 1 x 2 x 1 crate 6 units in front of the player, at eye height.
Entity crate = world.new_entity("Crate", root);
crate.set_y(1);
crate.set_position_z(-6);
auto crate_mesh = crate.add_component(components.mesh_renderer_3d());
crate_mesh.set_primitive("cube");
crate_mesh.set_primitive_size_y(2);
crate.add_component(components.collider_3d()).set_size_y(2);
Rigidbody3D crate_body = crate.add_component(components.rigidbody_3d());

neo::Value gun = head.invoke("AddComponent", require_native("native/src/hitscan_gun.cpp"));
gun.set("player", player);
gun.set("target", crate_body);
```

:::

Run the game, look at the crate and click: the log shows
`hit entity <id> at distance 5.5` and the crate slides away until floor
friction stops it.

## How it works

1. **Aim.** `getWorldPosition3D()` returns where the camera is in the world.
   `getWorldRotation3D()` returns `(pitch, yaw, roll)` in degrees, with the
   parent's yaw already added. The view direction is:

   ```text
   dx = -sin(yaw) × cos(pitch)
   dy =  sin(pitch)
   dz = -cos(yaw) × cos(pitch)
   ```

   This follows the engine's conventions: at yaw 0 the camera looks along -Z,
   positive yaw turns left, and negative pitch looks down.
2. **Cast.** `physics3d.raycast(x, y, z, dx, dy, dz, range, options)` returns
   the nearest hit, or nothing (`nil` / `None` / `null` / an empty optional).
3. **React.** The hit carries the other entity's id. The gun compares it with
   the target's entity id and calls `addImpulse` on the match.

## `physics3d.raycast` reference

| Argument | Meaning |
| --- | --- |
| `origin_x, origin_y, origin_z` | Start point in world space. |
| `dir_x, dir_y, dir_z` | Direction. Any length except zero; it is normalised. A zero vector raises `invalid 3D ray: direction must have non-zero length`. |
| `max_distance` | Optional. Default `1000000`; negative values are clamped to zero. |
| `options.exclude_entity_id` | Ignore every collider of this entity. |
| `options.layer`, `options.mask` | The ray's own layer (default `1`) and mask (default all). The ray and a collider must accept each other, as with [Collider3D layers](component-collider3d.md#layers-and-masks). |
| `options.include_triggers` | Whether trigger colliders and Trigger3D volumes can be hit. See the edge case below. |

| Hit field | Meaning |
| --- | --- |
| `entity_id` | Entity that owns the hit collider. |
| `distance` | From the origin to the hit point, in world units. |
| `x`, `y`, `z` | Hit point in world space. |
| `normal_x/y/z` | Outward surface normal at the hit point. For a normal hit it points back toward the ray. |
| `front_face` | True when the outward geometric normal points against the ray (negative dot product). An inside-to-outside hit or an authored mesh back-face hit can return false. |
| `is_trigger` | Whether the hit collider is a trigger. |
| `triangle_index`, `barycentric` | Mesh colliders only. `triangle_index` is 1-based in Luau. |

## Edge cases

- **The ray hits the shooter.** The camera sits inside the player's
  CharacterController3D capsule, so without `exclude_entity_id` every shot
  reports the player at a distance of about 0.5. Exclude the player entity.
  `exclude_entity_id` takes a single id. To skip more entities, put them on a
  layer that the ray's `mask` leaves out.
- **Triggers are hit by default.** `include_triggers` defaults to `true`,
  whether the options argument is omitted or passed without that field. This
  recipe sets it to `false` so Trigger3D volumes do not absorb shots.
- **No hits before the first frame.** Colliders join the physics world during
  their first update, so a raycast in the entry script, right after creating
  them, finds nothing. Cast from a component's `update`.
- **Click to lock the mouse.** With MouseLook3D's `lock_cursor`, the first
  click also locks the cursor. That click still fires the gun, since
  `isMousePressed` sees it.
- **One shot per click.** `isMousePressed` is true for one frame per press.
  Use `isMouseDown` with a cooldown timer for automatic fire.
- **Several targets.** There is no lookup from an entity id to its components.
  Keep your own map from `entity.id` to whatever needs to react (a Rigidbody3D,
  a health value), filled when you create each target, and read it with
  `hit.entity_id`.
- **Pushing static objects.** `addImpulse` does nothing on a body with
  `is_static` or `is_kinematic`, and colliders without a Rigidbody3D cannot be
  pushed at all.
- **Deleting a shot target** with `entity:delete()` removes its collider at
  once; the next raycast cannot hit it.

## Related pages

- [Raycast3D](component-raycast3d.md): a component that casts a ray every frame.
- [Rigidbody3D](component-rigidbody3d.md), [Collider3D](component-collider3d.md),
  [Camera3D](component-camera3d.md).

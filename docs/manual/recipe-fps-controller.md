<!-- page: recipe-fps-controller | First-person controller -->
# First-person controller

A walking first-person player for a 3D project: mouse look, WASD movement,
sprint, jump, gravity, slopes, steps, and wall sliding. The engine components do
the physics; your script only turns keys into a velocity.

**You need:** a 3D project (`neolove new --3d ...`). Every sample on this page
was run headless in all eight languages.

## How it works

The player is two entities:

| Entity | Components | Role |
| --- | --- | --- |
| `Player` | [CharacterController3D](component-charactercontroller3d.md), [MouseLook3D](component-mouselook3d.md) with `axes = "yaw"`, `FirstPersonMovement` (your script) | The body. Turns left and right, collides, falls. |
| `Head` (child of `Player`) | [Camera3D](component-camera3d.md), [MouseLook3D](component-mouselook3d.md) with `axes = "pitch"` | The eyes. Tilts up and down. |

Splitting yaw and pitch keeps the body upright: looking at the floor tilts only
the camera, so the walking direction stays horizontal.

Each frame, `FirstPersonMovement.update`:

1. Reads two axes from the keyboard, each `-1`, `0` or `1`:
   `forward = W - S` and `right = D - A`.
2. Rotates them by the body's yaw. In NeoLOVE, at `rotation_y = 0` the camera
   looks along **-Z** and its right is **+X**; increasing `rotation_y` turns
   left (counter-clockwise seen from above). Rotation is in **degrees**. So, with
   `yaw` in radians:
   - forward direction = `(-sin yaw, 0, -cos yaw)`
   - right direction = `(cos yaw, 0, -sin yaw)`
   - `x = right·cos(yaw) - forward·sin(yaw)`, `z = -right·sin(yaw) - forward·cos(yaw)`
3. Scales the vector to length 1 if it is longer (holding W and D together
   would otherwise move √2 ≈ 1.41 times faster).
4. Writes `velocity_x` and `velocity_z` in world units per second. The
   controller moves by `velocity × dt` itself, after scripts run, and slides
   along anything it hits.
5. On the frame Space goes down, and only while `grounded` is true, sets
   `velocity_y` to `jump_speed`. Gravity (`use_gravity = true`,
   `gravity = 9.81` by default) pulls it back down.

## Scene setup

The entry file builds a floor, a light, and the player. The floor needs both a
`MeshRenderer3D` (to be seen) and a `Collider3D` (to be stood on). The first
enabled Camera3D becomes the active camera, so `Head` needs no extra call.

Replace the entry file shown in each tab. Native languages: replace
`native/src/game.*` only and keep the generated `lib.rs` / `main.c` /
`main.cpp`. They register every component file in `native/src/` when the library
loads (Rust: any `src/*.rs` with `pub fn component`; C/C++: `NEO_COMPONENT`).

::: tabs
== Luau

`main.luau`:

```luau
local FirstPersonMovement = require("./first_person_movement")

-- Ground: a 40 x 1 x 40 box whose top face is at y = 0.
local ground = ecs.newEntity("Ground", ecs.root)
ground.y = -0.5
local groundMesh = ground:AddComponent(core.MeshRenderer3D)
groundMesh.primitive = "cube"
groundMesh.primitive_size_x, groundMesh.primitive_size_y, groundMesh.primitive_size_z = 40, 1, 40
local groundCollider = ground:AddComponent(core.Collider3D)
groundCollider.shape = "box"
groundCollider.size_x, groundCollider.size_y, groundCollider.size_z = 40, 1, 40

local sun = ecs.newEntity("Sun", ecs.root)
sun.rotation_x = -50
sun:AddComponent(core.Light3D).kind = "directional"

local player = ecs.newEntity("Player", ecs.root)
player.y = 1
local controller = player:AddComponent(core.CharacterController3D)
controller.radius, controller.height = 0.4, 1.8
player:AddComponent(core.MouseLook3D).axes = "yaw"
player:AddComponent(FirstPersonMovement).controller = controller

local head = ecs.newEntity("Head", player)
head.y = 0.7
head:AddComponent(core.Camera3D).fov = 75
head:AddComponent(core.MouseLook3D).axes = "pitch"
```

== Python

`main.py`:

```python
from neolove import core, ecs
from first_person_movement import FirstPersonMovement

# Ground: a 40 x 1 x 40 box whose top face is at y = 0.
ground = ecs.newEntity("Ground", ecs.root)
ground.y = -0.5
ground_mesh = ground.AddComponent(core.MeshRenderer3D)
ground_mesh.primitive = "cube"
ground_mesh.primitive_size_x, ground_mesh.primitive_size_y, ground_mesh.primitive_size_z = 40, 1, 40
ground_collider = ground.AddComponent(core.Collider3D)
ground_collider.shape = "box"
ground_collider.size_x, ground_collider.size_y, ground_collider.size_z = 40, 1, 40

sun = ecs.newEntity("Sun", ecs.root)
sun.rotation_x = -50
sun.AddComponent(core.Light3D).kind = "directional"

player = ecs.newEntity("Player", ecs.root)
player.y = 1
controller = player.AddComponent(core.CharacterController3D)
controller.radius, controller.height = 0.4, 1.8
player.AddComponent(core.MouseLook3D).axes = "yaw"
player.AddComponent(FirstPersonMovement).controller = controller

head = ecs.newEntity("Head", player)
head.y = 0.7
head.AddComponent(core.Camera3D).fov = 75
head.AddComponent(core.MouseLook3D).axes = "pitch"
```

== C#

`main.cs`:

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        // Ground: a 40 x 1 x 40 box whose top face is at y = 0.
        Entity ground = game.Ecs.NewEntity("Ground", game.Ecs.Root);
        ground.Y = -0.5;
        MeshRenderer3D groundMesh = ground.AddComponent(game.Core.MeshRenderer3D);
        groundMesh.Primitive = "cube";
        (groundMesh.PrimitiveSizeX, groundMesh.PrimitiveSizeY, groundMesh.PrimitiveSizeZ) = (40, 1, 40);
        Collider3D groundCollider = ground.AddComponent(game.Core.Collider3D);
        groundCollider.Shape = "box";
        (groundCollider.SizeX, groundCollider.SizeY, groundCollider.SizeZ) = (40, 1, 40);

        Entity sun = game.Ecs.NewEntity("Sun", game.Ecs.Root);
        sun.RotationX = -50;
        sun.AddComponent(game.Core.Light3D).Kind = "directional";

        Entity player = game.Ecs.NewEntity("Player", game.Ecs.Root);
        player.Y = 1;
        CharacterController3D controller = player.AddComponent(game.Core.CharacterController3D);
        (controller.Radius, controller.Height) = (0.4, 1.8);
        player.AddComponent(game.Core.MouseLook3D).Axes = "yaw";
        player.AddComponent(new FirstPersonMovement(game)).Set("controller", controller);

        Entity head = game.Ecs.NewEntity("Head", player);
        head.Y = 0.7;
        head.AddComponent(game.Core.Camera3D).Fov = 75;
        head.AddComponent(game.Core.MouseLook3D).Axes = "pitch";
    }
}
```

== JavaScript

`main.js`:

```javascript
const FirstPersonMovement = require("./first_person_movement");

// Ground: a 40 x 1 x 40 box whose top face is at y = 0.
const ground = ecs.newEntity("Ground", ecs.root);
ground.y = -0.5;
const groundMesh = ground.AddComponent(core.MeshRenderer3D);
groundMesh.primitive = "cube";
groundMesh.primitive_size_x = 40;
groundMesh.primitive_size_y = 1;
groundMesh.primitive_size_z = 40;
const groundCollider = ground.AddComponent(core.Collider3D);
groundCollider.shape = "box";
groundCollider.size_x = 40;
groundCollider.size_y = 1;
groundCollider.size_z = 40;

const sun = ecs.newEntity("Sun", ecs.root);
sun.rotation_x = -50;
sun.AddComponent(core.Light3D).kind = "directional";

const player = ecs.newEntity("Player", ecs.root);
player.y = 1;
const controller = player.AddComponent(core.CharacterController3D);
controller.radius = 0.4;
controller.height = 1.8;
player.AddComponent(core.MouseLook3D).axes = "yaw";
player.AddComponent(FirstPersonMovement).controller = controller;

const head = ecs.newEntity("Head", player);
head.y = 0.7;
head.AddComponent(core.Camera3D).fov = 75;
head.AddComponent(core.MouseLook3D).axes = "pitch";
```

== TypeScript

`main.ts`:

```typescript
import FirstPersonMovement from "./first_person_movement.ts";

// Ground: a 40 x 1 x 40 box whose top face is at y = 0.
const ground = ecs.newEntity("Ground", ecs.root);
ground.y = -0.5;
const groundMesh = ground.AddComponent(core.MeshRenderer3D);
groundMesh.primitive = "cube";
groundMesh.primitive_size_x = 40;
groundMesh.primitive_size_y = 1;
groundMesh.primitive_size_z = 40;
const groundCollider = ground.AddComponent(core.Collider3D);
groundCollider.shape = "box";
groundCollider.size_x = 40;
groundCollider.size_y = 1;
groundCollider.size_z = 40;

const sun = ecs.newEntity("Sun", ecs.root);
sun.rotation_x = -50;
sun.AddComponent(core.Light3D).kind = "directional";

const player = ecs.newEntity("Player", ecs.root);
player.y = 1;
const controller = player.AddComponent(core.CharacterController3D);
controller.radius = 0.4;
controller.height = 1.8;
player.AddComponent(core.MouseLook3D).axes = "yaw";
player.AddComponent(FirstPersonMovement).controller = controller;

const head = ecs.newEntity("Head", player);
head.y = 0.7;
head.AddComponent(core.Camera3D).fov = 75;
head.AddComponent(core.MouseLook3D).axes = "pitch";
```

== Rust

`native/src/game.rs`:

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let ecs = ecs()?;
    let core = core()?;
    let root = ecs.root()?;

    // Ground: a 40 x 1 x 40 box whose top face is at y = 0.
    let ground = ecs.new_entity("Ground", Some(&root), None, None)?;
    ground.set_y(-0.5)?;
    let ground_mesh = ground.add_component(&core.mesh_renderer_3d()?)?;
    ground_mesh.set_primitive("cube")?;
    ground_mesh.set_primitive_size_x(40.0)?;
    ground_mesh.set_primitive_size_y(1.0)?;
    ground_mesh.set_primitive_size_z(40.0)?;
    let ground_collider = ground.add_component(&core.collider_3d()?)?;
    ground_collider.set_shape("box")?;
    ground_collider.set_size_x(40.0)?;
    ground_collider.set_size_y(1.0)?;
    ground_collider.set_size_z(40.0)?;

    let sun = ecs.new_entity("Sun", Some(&root), None, None)?;
    sun.set_rotation_x(-50.0)?;
    sun.add_component(&core.light_3d()?)?.set_kind("directional")?;

    let player = ecs.new_entity("Player", Some(&root), None, None)?;
    player.set_y(1.0)?;
    let controller = player.add_component(&core.character_controller_3d()?)?;
    controller.set_radius(0.4)?;
    controller.set_height(1.8)?;
    player.add_component(&core.mouse_look_3d()?)?.set_axes("yaw")?;
    let movement_module = require_native("native/src/first_person_movement.rs", None)?;
    let movement = player.add_component_value(movement_module)?;
    movement.set("controller", &controller)?;

    let head = ecs.new_entity("Head", Some(&player), None, None)?;
    head.set_y(0.7)?;
    head.add_component(&core.camera_3d()?)?.set_fov(75.0)?;
    head.add_component(&core.mouse_look_3d()?)?.set_axes("pitch")?;
    Ok(())
}
```

== C

`native/src/game.c`:

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule ecs = neo_api_ecs();
    NeoApiEntity root = neo_api_ecs_module_get_root(ecs);
    NeoApiOptionalNumber none = neo_api_optional_number_none();

    /* Ground: a 40 x 1 x 40 box whose top face is at y = 0. */
    NeoApiEntity ground = neo_api_ecs_module_new_entity(ecs, "Ground", root, none, none);
    neo_api_entity_set_y(ground, -0.5);
    NeoApiMeshRenderer3D ground_mesh = neo_api_entity_add_mesh_renderer_3d(ground);
    neo_api_mesh_renderer_3d_set_primitive(ground_mesh, "cube");
    neo_api_mesh_renderer_3d_set_primitive_size_x(ground_mesh, 40);
    neo_api_mesh_renderer_3d_set_primitive_size_y(ground_mesh, 1);
    neo_api_mesh_renderer_3d_set_primitive_size_z(ground_mesh, 40);
    NeoApiCollider3D ground_collider = neo_api_entity_add_collider_3d(ground);
    neo_api_collider_3d_set_shape(ground_collider, NEO_API_COLLIDER_3D_SHAPE_BOX);
    neo_api_collider_3d_set_size_x(ground_collider, 40);
    neo_api_collider_3d_set_size_y(ground_collider, 1);
    neo_api_collider_3d_set_size_z(ground_collider, 40);

    NeoApiEntity sun = neo_api_ecs_module_new_entity(ecs, "Sun", root, none, none);
    neo_api_entity_set_rotation_x(sun, -50);
    neo_api_light_3d_set_kind(neo_api_entity_add_light_3d(sun), NEO_API_LIGHT_3D_KIND_DIRECTIONAL);

    NeoApiEntity player = neo_api_ecs_module_new_entity(ecs, "Player", root, none, none);
    neo_api_entity_set_y(player, 1);
    NeoApiCharacterController3D controller = neo_api_entity_add_character_controller_3d(player);
    neo_api_character_controller_3d_set_radius(controller, 0.4);
    neo_api_character_controller_3d_set_height(controller, 1.8);
    neo_api_mouse_look_3d_set_axes(neo_api_entity_add_mouse_look_3d(player), "yaw");
    NeoValue movement_module = neo_api_require_native("native/src/first_person_movement.c",
                                                      neo_api_optional_native_options_none());
    NeoApiComponentInstance movement =
        neo_api_entity_add_component(player, neo_api_component_from_value(movement_module));
    neo_set(movement.raw, "controller", controller.raw);

    NeoApiEntity head = neo_api_ecs_module_new_entity(ecs, "Head", player, none, none);
    neo_api_entity_set_y(head, 0.7);
    neo_api_camera_3d_set_fov(neo_api_entity_add_camera_3d(head), 75);
    neo_api_mouse_look_3d_set_axes(neo_api_entity_add_mouse_look_3d(head), "pitch");
}
```

== C++

`native/src/game.cpp`:

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    EcsModule world = ecs();
    CoreModule components = core();
    Entity root = world.root();

    // Ground: a 40 x 1 x 40 box whose top face is at y = 0.
    Entity ground = world.new_entity("Ground", root);
    ground.set_y(-0.5);
    MeshRenderer3D ground_mesh = ground.add_component(components.mesh_renderer_3d());
    ground_mesh.set_primitive("cube");
    ground_mesh.set_primitive_size_x(40);
    ground_mesh.set_primitive_size_y(1);
    ground_mesh.set_primitive_size_z(40);
    Collider3D ground_collider = ground.add_component(components.collider_3d());
    ground_collider.set_shape("box");
    ground_collider.set_size_x(40);
    ground_collider.set_size_y(1);
    ground_collider.set_size_z(40);

    Entity sun = world.new_entity("Sun", root);
    sun.set_rotation_x(-50);
    sun.add_component(components.light_3d()).set_kind("directional");

    Entity player = world.new_entity("Player", root);
    player.set_y(1);
    CharacterController3D controller = player.add_component(components.character_controller_3d());
    controller.set_radius(0.4);
    controller.set_height(1.8);
    player.add_component(components.mouse_look_3d()).set_axes("yaw");
    neo::Value movement = player.invoke("AddComponent", require_native("native/src/first_person_movement.cpp"));
    movement.set("controller", controller);

    Entity head = world.new_entity("Head", player);
    head.set_y(0.7);
    head.add_component(components.camera_3d()).set_fov(75);
    head.add_component(components.mouse_look_3d()).set_axes("pitch");
}
```

:::

## The movement component

Put this file next to the entry file (native languages: in `native/src/`).

::: tabs
== Luau

`first_person_movement.luau`:

```luau
local FirstPersonMovement = {
    walk_speed = Inspector(5),
    sprint_speed = Inspector(8),
    jump_speed = Inspector(5),
    controller = Inspector(IComponent), -- the Player's CharacterController3D
}

function FirstPersonMovement.update(entity, self, dt)
    local controller = self.controller
    if not controller then
        if not self.warned then print(entity.name .. ": assign 'controller' in the Inspector") end
        self.warned = true
        return
    end
    local forward = (input.isKeyDown("w") and 1 or 0) - (input.isKeyDown("s") and 1 or 0)
    local right = (input.isKeyDown("d") and 1 or 0) - (input.isKeyDown("a") and 1 or 0)
    local yaw = math.rad(entity.rotation_y)
    local x = right * math.cos(yaw) - forward * math.sin(yaw)
    local z = -right * math.sin(yaw) - forward * math.cos(yaw)
    local length = math.sqrt(x * x + z * z)
    if length > 1 then x, z = x / length, z / length end
    local speed = input.isKeyDown("leftshift") and self.sprint_speed or self.walk_speed
    controller.velocity_x, controller.velocity_z = x * speed, z * speed
    if controller.grounded and input.isKeyPressed("space") then
        controller.velocity_y = self.jump_speed
    end
end

return FirstPersonMovement
```

== Python

`first_person_movement.py`:

```python
import math
from neolove import CharacterController3D, Entity, IComponent, Inspector, component, input


@component
class FirstPersonMovement:
    entity: Entity  # supplied by NeoLOVE
    walk_speed = Inspector(5.0)
    sprint_speed = Inspector(8.0)
    jump_speed = Inspector(5.0)
    controller: CharacterController3D = Inspector(IComponent)  # the Player's
    warned = False

    def update(self, dt: float) -> None:
        if not self.controller:
            if not self.warned:
                print(f"{self.entity.name}: assign 'controller' in the Inspector")
            self.warned = True
            return
        forward = input.isKeyDown("w") - input.isKeyDown("s")
        right = input.isKeyDown("d") - input.isKeyDown("a")
        yaw = math.radians(self.entity.rotation_y)
        x = right * math.cos(yaw) - forward * math.sin(yaw)
        z = -right * math.sin(yaw) - forward * math.cos(yaw)
        length = math.hypot(x, z)
        if length > 1:
            x, z = x / length, z / length
        speed = self.sprint_speed if input.isKeyDown("leftshift") else self.walk_speed
        self.controller.velocity_x = x * speed
        self.controller.velocity_z = z * speed
        if self.controller.grounded and input.isKeyPressed("space"):
            self.controller.velocity_y = self.jump_speed
```

== C#

`FirstPersonMovement.cs`:

```csharp
using System;
using NeoLOVE;

public class FirstPersonMovement : ScriptComponent
{
    public FirstPersonMovement(GameContext game) : base(game) { }

    [Inspector] public double WalkSpeed => Field(5.0);
    [Inspector] public double SprintSpeed => Field(8.0);
    [Inspector] public double JumpSpeed => Field(5.0);

    protected override void OnUpdate(double dt)
    {
        var controller = State.Get<CharacterController3D>("controller");
        InputModule input = Game.Input;
        double forward = (input.IsKeyDown("w") ? 1 : 0) - (input.IsKeyDown("s") ? 1 : 0);
        double right = (input.IsKeyDown("d") ? 1 : 0) - (input.IsKeyDown("a") ? 1 : 0);
        double yaw = Entity.RotationY * Math.PI / 180;
        double x = right * Math.Cos(yaw) - forward * Math.Sin(yaw);
        double z = -right * Math.Sin(yaw) - forward * Math.Cos(yaw);
        double length = Math.Sqrt(x * x + z * z);
        if (length > 1) { x /= length; z /= length; }
        double speed = input.IsKeyDown("leftshift") ? SprintSpeed : WalkSpeed;
        controller.VelocityX = x * speed;
        controller.VelocityZ = z * speed;
        if (controller.Grounded && input.IsKeyPressed("space"))
            controller.VelocityY = JumpSpeed;
    }
}
```

== JavaScript

`first_person_movement.js`:

```javascript
module.exports = neolove.component({
    walk_speed: Inspector(5),
    sprint_speed: Inspector(8),
    jump_speed: Inspector(5),
    controller: Inspector(IComponent), // the Player's CharacterController3D
    warned: false,

    update(dt) {
        if (!this.controller) {
            if (!this.warned) print(`${this.entity.name}: assign 'controller' in the Inspector`);
            this.warned = true;
            return;
        }
        const forward = Number(input.isKeyDown("w")) - Number(input.isKeyDown("s"));
        const right = Number(input.isKeyDown("d")) - Number(input.isKeyDown("a"));
        const yaw = this.entity.rotation_y * Math.PI / 180;
        let x = right * Math.cos(yaw) - forward * Math.sin(yaw);
        let z = -right * Math.sin(yaw) - forward * Math.cos(yaw);
        const length = Math.hypot(x, z);
        if (length > 1) { x /= length; z /= length; }
        const speed = input.isKeyDown("leftshift") ? this.sprint_speed : this.walk_speed;
        this.controller.velocity_x = x * speed;
        this.controller.velocity_z = z * speed;
        if (this.controller.grounded && input.isKeyPressed("space")) {
            this.controller.velocity_y = this.jump_speed;
        }
    },
});
```

== TypeScript

`first_person_movement.ts`:

```typescript
export default neolove.component({
    walk_speed: Inspector(5),
    sprint_speed: Inspector(8),
    jump_speed: Inspector(5),
    controller: Inspector(IComponent) as CharacterController3D, // the Player's
    warned: false,

    update(dt: number) {
        if (!this.controller) {
            if (!this.warned) print(`${this.entity.name}: assign 'controller' in the Inspector`);
            this.warned = true;
            return;
        }
        const forward = Number(input.isKeyDown("w")) - Number(input.isKeyDown("s"));
        const right = Number(input.isKeyDown("d")) - Number(input.isKeyDown("a"));
        const yaw = this.entity.rotation_y * Math.PI / 180;
        let x = right * Math.cos(yaw) - forward * Math.sin(yaw);
        let z = -right * Math.sin(yaw) - forward * Math.cos(yaw);
        const length = Math.hypot(x, z);
        if (length > 1) { x /= length; z /= length; }
        const speed = input.isKeyDown("leftshift") ? this.sprint_speed : this.walk_speed;
        this.controller.velocity_x = x * speed;
        this.controller.velocity_z = z * speed;
        if (this.controller.grounded && input.isKeyPressed("space")) {
            this.controller.velocity_y = this.jump_speed;
        }
    },
});
```

== Rust

`native/src/first_person_movement.rs`:

```rust
use neolove::api::*;
use neolove::{Component, FromValue};

pub fn component(script: &mut Component) {
    script.field("walk_speed", 5.0);
    script.field("sprint_speed", 8.0);
    script.field("jump_speed", 5.0);
    script.on_update(|entity, state, _dt| {
        let input = input()?;
        let key = |name: &str| -> neolove::Result<f64> { Ok(if input.is_key_down(name)? { 1.0 } else { 0.0 }) };
        let forward = key("w")? - key("s")?;
        let right = key("d")? - key("a")?;
        let yaw = entity.rotation_y()?.to_radians();
        let mut x = right * yaw.cos() - forward * yaw.sin();
        let mut z = -right * yaw.sin() - forward * yaw.cos();
        let length = x.hypot(z);
        if length > 1.0 {
            x /= length;
            z /= length;
        }
        let speed_field = if input.is_key_down("leftshift")? { "sprint_speed" } else { "walk_speed" };
        let speed = state.get(speed_field)?.as_f64();
        let controller = CharacterController3D::from_value(state.get("controller")?)?;
        controller.set_velocity_x(x * speed)?;
        controller.set_velocity_z(z * speed)?;
        if controller.grounded()? && input.is_key_pressed("space")? {
            controller.set_velocity_y(state.get("jump_speed")?.as_f64())?;
        }
        Ok(())
    });
}
```

== C

`native/src/first_person_movement.c`:

```c
#include <math.h>
#include "neolove_api.h"

#define DEGREES_TO_RADIANS 0.017453292519943295 /* M_PI is not part of C11 */

static double key(NeoApiInputModule input, const char *name) {
    return neo_api_input_module_is_key_down(input, name) ? 1.0 : 0.0;
}

NEO_TYPED_UPDATE(update) {
    (void)dt;
    NeoApiInputModule input = neo_api_input();
    double forward = key(input, "w") - key(input, "s");
    double right = key(input, "d") - key(input, "a");
    double yaw = neo_api_entity_get_rotation_y(entity) * DEGREES_TO_RADIANS;
    double x = right * cos(yaw) - forward * sin(yaw);
    double z = -right * sin(yaw) - forward * cos(yaw);
    double length = sqrt(x * x + z * z);
    if (length > 1.0) { x /= length; z /= length; }
    double speed = neo_api_component_field_number(state,
        neo_api_input_module_is_key_down(input, "leftshift") ? "sprint_speed" : "walk_speed");
    NeoApiCharacterController3D controller =
        neo_api_character_controller_3d_from_value(neo_get(state.raw, "controller"));
    neo_api_character_controller_3d_set_velocity_x(controller, x * speed);
    neo_api_character_controller_3d_set_velocity_z(controller, z * speed);
    if (neo_api_character_controller_3d_get_grounded(controller)
        && neo_api_input_module_is_key_pressed(input, "space")) {
        neo_api_character_controller_3d_set_velocity_y(
            controller, neo_api_component_field_number(state, "jump_speed"));
    }
}

NEO_COMPONENT(first_person_movement) {
    neo_api_define_number_field("walk_speed", 5);
    neo_api_define_number_field("sprint_speed", 8);
    neo_api_define_number_field("jump_speed", 5);
    neo_module_function("update", update, NULL);
}
```

== C++

`native/src/first_person_movement.cpp`:

```cpp
#include <cmath>
#include "neolove_api.hpp"
using namespace neo::api;

NEO_COMPONENT(first_person_movement) {
    neo::field("walk_speed", 5.0);
    neo::field("sprint_speed", 8.0);
    neo::field("jump_speed", 5.0);
    on_update([](Entity entity, ComponentInstance state, double) {
        InputModule keys = input();
        auto key = [&](const char *name) { return keys.is_key_down(name) ? 1.0 : 0.0; };
        double forward = key("w") - key("s");
        double right = key("d") - key("a");
        double yaw = entity.rotation_y() * 3.14159265358979323846 / 180.0;
        double x = right * std::cos(yaw) - forward * std::sin(yaw);
        double z = -right * std::sin(yaw) - forward * std::cos(yaw);
        double length = std::hypot(x, z);
        if (length > 1.0) { x /= length; z /= length; }
        double speed = state[keys.is_key_down("leftshift") ? "sprint_speed" : "walk_speed"].number();
        CharacterController3D controller(state["controller"]);
        controller.set_velocity_x(x * speed);
        controller.set_velocity_z(z * speed);
        if (controller.grounded() && keys.is_key_pressed("space"))
            controller.set_velocity_y(state["jump_speed"].number());
    });
}
```

:::

The speed fields appear in the Inspector when the component is attached in the
editor. C# uses the property names (`WalkSpeed`, ...) as field names; every other
language uses `walk_speed`, `sprint_speed`, `jump_speed`.

`controller` differs by language. Luau, Python, JavaScript and TypeScript declare
it with `Inspector(IComponent)`, an editor reference field. C# reads a plain
state field with `State.Get<CharacterController3D>("controller")`, and Rust, C and
C++ read it with `state.get`/`neo_get`/`state[...]`. Those four have no Inspector
reference field, so the entry file must assign it.

## Result

Run the project. The cursor locks and hides on the first frame.

| Input | Effect |
| --- | --- |
| Mouse | Look around. Pitch stops at ±89°. |
| W A S D | Walk at 5 units/s, in the direction the body faces. |
| Left Shift (held) | Sprint at 8 units/s. |
| Space | Jump; the peak is roughly 1.2 units above the start. |

The player rests with its entity `y` at `0.92`: the capsule centre is half its
height (`0.9`) above the floor plus `skin_width` (`0.02`).

## Building it in the editor instead

1. Add a `Ground` entity with **MeshRenderer3D** and **Collider3D** (Shape: *box*),
   sized to match each other, with its top face below the player.
2. Add a `Player` entity with **CharacterController3D** (Radius `0.4`,
   Total Height `1.8`), **MouseLook3D** (Axes: *yaw*) and your movement script.
   Add the script once: the editor marks a script that is on an entity twice.
3. Add a child `Head` at Y `0.7` with **Camera3D** and **MouseLook3D** (Axes: *pitch*).
   Keep it the only enabled camera, or call `SetActive()` on it.
4. Luau, Python, JavaScript, TypeScript: drag the Player's CharacterController3D
   onto the script's **controller** field.
   C# and native components have no component-reference field, so set
   `controller` from the entry file as shown above.

## Tuning

- **Jump height.** Peak height is about `jump_speed² / (2 · gravity)`. For a
  target height `h`, start from `jump_speed = sqrt(2 · gravity · h)`. The real
  peak is slightly lower: gravity is applied in whole frames, and a ceiling stops
  the jump early.
- **Eye height.** `Head.y` is relative to the capsule centre. For a capsule of
  height `H`, eyes at `0.4 · H` above the centre sit about 90% of the way up.
- **Steps and slopes.** `step_height` (default `0.3`) is the tallest ledge the
  player walks up; `max_slope_degrees` (default `50`) is the steepest walkable
  ground. See [CharacterController3D](component-charactercontroller3d.md).
- **Look speed.** `MouseLook3D.sensitivity` is degrees per pixel (default `0.15`).
  For a player-facing invert option use `input.setInvertMouse(invertX, invertY)`,
  which flips every MouseLook3D at once.

## Edge cases

- **`controller` not set.** Luau, Python, JavaScript and TypeScript print a
  message once and the player stands still. In C#, Rust, C and C++ the first
  `update` fails. Assign it before the first frame, as the entry file does.
- **The script is on the Player twice.** Each copy has its own `controller`
  field, and the message above comes from the copy that is empty. Remove it.
- **Finding the controller instead.** `self.entity`'s
  [`GetComponent`](ecs.md#finding-components) finds it too, so the script works
  without the entry file setting `controller`.
- **Jump only fires on the press frame.** `isKeyPressed` is true for one frame
  per press, so holding Space does not bunny-hop. Use `isKeyDown` if you want
  auto-repeat jumps on landing.
- **`grounded` is false in the air and on ground steeper than
  `max_slope_degrees`.** The jump check therefore also blocks jumping off walls.
- **`velocity_y` is reset to `0` while grounded.** Falling off a ledge starts
  from zero vertical speed, not from accumulated gravity.
- **`velocity_x`/`velocity_z` persist.** The controller keeps moving with the last
  value you wrote. Write them every frame (as here), or set them to `0` when
  disabling the script, or the player keeps sliding.
- **The cursor lock frame.** The MouseLook3D that locks the cursor ignores mouse
  motion on that frame, so its view does not jump. Another MouseLook3D updated
  later in the same frame still applies that frame's motion.
- **Pausing (menus).** Set `enabled = false` on **both** MouseLook3D components.
  That frees the cursor and stops looking. `lock_cursor = false` alone frees the
  cursor but the view keeps turning as the mouse moves. Disabling only one
  component frees the cursor for one frame, then the other locks it again.
  Also set the movement script's velocities to `0`.
- **Browsers** may refuse pointer lock until the player clicks the page; mouse
  look starts after that click.
- **Language notes.** Luau `require` paths need a `./`, `../` or `@` prefix.
  TypeScript imports need the `.ts` extension. C11 has no `M_PI`, so the C
  sample defines its own constant. In C, `Collider3D.shape` and `Light3D.kind`
  take enum constants (`NEO_API_COLLIDER_3D_SHAPE_BOX`); Rust and C++ take strings.

## Related pages

- [CharacterController3D](component-charactercontroller3d.md): every field, `Move`, callbacks.
- [MouseLook3D](component-mouselook3d.md) and [Camera3D](component-camera3d.md).
- [Input API](input.md#input-api): key names and pressed/down/released semantics.
- [Raycast shooting](recipe-raycast-shooting.md): add a weapon to this controller.

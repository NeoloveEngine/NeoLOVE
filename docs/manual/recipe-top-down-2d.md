<!-- page: recipe-top-down-2d | 2D top-down movement -->
# 2D top-down movement

A character seen from above that moves in eight directions with **W A S D** at
the same speed in every direction, slides along walls instead of stopping
dead, and is followed by the camera. It uses
[Rigidbody2D](component-rigidbody2d.md) with gravity switched off, so collisions
with walls are handled by the physics engine.

Create a **2D** project. For entities directly under the root with the default
pivot, `x`/`y` are the top-left corner in pixels, and **+Y points down**, so moving up means a negative `velocity_y`.

## 1. The movement component

::: tabs
== Luau

`top_down_movement.luau`:

```luau
local TopDownMovement = {
    speed = Inspector(200), -- pixels per second, in any direction
    body = Inspector(IComponent), -- the player's Rigidbody2D
}

function TopDownMovement.update(entity, self, dt)
    -- +X is right and +Y is DOWN, so W (up) is negative y.
    local x = (input.isKeyDown("d") and 1 or 0) - (input.isKeyDown("a") and 1 or 0)
    local y = (input.isKeyDown("s") and 1 or 0) - (input.isKeyDown("w") and 1 or 0)
    -- Normalise so diagonal movement is not 1.41 times faster.
    local length = math.sqrt(x * x + y * y)
    if length > 0 then
        x, y = x / length, y / length
    end
    self.body.velocity_x = x * self.speed
    self.body.velocity_y = y * self.speed
end

return TopDownMovement
```

== Python

`top_down_movement.py`:

```python
import math
from neolove import Entity, IComponent, Inspector, Rigidbody2D, component, input


@component
class TopDownMovement:
    entity: Entity  # supplied by NeoLOVE
    speed = Inspector(200.0)  # pixels per second, in any direction
    body: Rigidbody2D = Inspector(IComponent)  # the player's Rigidbody2D

    def update(self, dt: float) -> None:
        # +X is right and +Y is DOWN, so W (up) is negative y.
        x = input.isKeyDown("d") - input.isKeyDown("a")
        y = input.isKeyDown("s") - input.isKeyDown("w")
        # Normalise so diagonal movement is not 1.41 times faster.
        length = math.hypot(x, y)
        if length > 0:
            x, y = x / length, y / length
        self.body.velocity_x = x * self.speed
        self.body.velocity_y = y * self.speed
```

== C#

`TopDownMovement.cs`:

```csharp
using System;
using NeoLOVE;

public class TopDownMovement : ScriptComponent
{
    public TopDownMovement(GameContext game) : base(game) { }

    [Inspector] public double Speed => Field(200.0); // pixels per second, in any direction

    protected override void OnUpdate(double dt)
    {
        var body = State.Get<Rigidbody2D>("body"); // set by main.cs
        InputModule input = Game.Input;
        // +X is right and +Y is DOWN, so W (up) is negative y.
        double x = (input.IsKeyDown("d") ? 1 : 0) - (input.IsKeyDown("a") ? 1 : 0);
        double y = (input.IsKeyDown("s") ? 1 : 0) - (input.IsKeyDown("w") ? 1 : 0);
        // Normalise so diagonal movement is not 1.41 times faster.
        double length = Math.Sqrt(x * x + y * y);
        if (length > 0) { x /= length; y /= length; }
        body.VelocityX = x * Speed;
        body.VelocityY = y * Speed;
    }
}
```

== JavaScript

`top_down_movement.js`:

```javascript
module.exports = neolove.component({
    speed: Inspector(200), // pixels per second, in any direction
    body: Inspector(IComponent), // the player's Rigidbody2D

    update(dt) {
        // +X is right and +Y is DOWN, so W (up) is negative y.
        let x = Number(input.isKeyDown("d")) - Number(input.isKeyDown("a"));
        let y = Number(input.isKeyDown("s")) - Number(input.isKeyDown("w"));
        // Normalise so diagonal movement is not 1.41 times faster.
        const length = Math.hypot(x, y);
        if (length > 0) { x /= length; y /= length; }
        this.body.velocity_x = x * this.speed;
        this.body.velocity_y = y * this.speed;
    },
});
```

== TypeScript

`top_down_movement.ts`:

```typescript
export default neolove.component({
    speed: Inspector(200), // pixels per second, in any direction
    body: Inspector(IComponent) as Rigidbody2D, // the player's Rigidbody2D

    update(dt: number) {
        // +X is right and +Y is DOWN, so W (up) is negative y.
        let x = Number(input.isKeyDown("d")) - Number(input.isKeyDown("a"));
        let y = Number(input.isKeyDown("s")) - Number(input.isKeyDown("w"));
        // Normalise so diagonal movement is not 1.41 times faster.
        const length = Math.hypot(x, y);
        if (length > 0) { x /= length; y /= length; }
        this.body.velocity_x = x * this.speed;
        this.body.velocity_y = y * this.speed;
    },
});
```

== Rust

`native/src/top_down_movement.rs`:

```rust
use neolove::api::*;
use neolove::{Component, FromValue};

pub fn component(script: &mut Component) {
    script.field("speed", 200.0); // pixels per second, in any direction
    // `body` (the player's Rigidbody2D) is set by game.rs.
    script.on_update(|_entity, state, _dt| {
        let input = input()?;
        let key = |name: &str| -> neolove::Result<f64> { Ok(if input.is_key_down(name)? { 1.0 } else { 0.0 }) };
        // +X is right and +Y is DOWN, so W (up) is negative y.
        let mut x = key("d")? - key("a")?;
        let mut y = key("s")? - key("w")?;
        // Normalise so diagonal movement is not 1.41 times faster.
        let length = x.hypot(y);
        if length > 0.0 {
            x /= length;
            y /= length;
        }
        let speed = state.get("speed")?.as_f64();
        let body = Rigidbody2D::from_value(state.get("body")?)?;
        body.set_velocity_x(x * speed)?;
        body.set_velocity_y(y * speed)?;
        Ok(())
    });
}
```

== C

`native/src/top_down_movement.c`:

```c
#include <math.h>
#include "neolove_api.h"

static double key(NeoApiInputModule input, const char *name) {
    return neo_api_input_module_is_key_down(input, name) ? 1.0 : 0.0;
}

/* `body` (the player's Rigidbody2D) is set by game.c. */
NEO_TYPED_UPDATE(update) {
    (void)entity;
    (void)dt;
    NeoApiInputModule input = neo_api_input();
    /* +X is right and +Y is DOWN, so W (up) is negative y. */
    double x = key(input, "d") - key(input, "a");
    double y = key(input, "s") - key(input, "w");
    /* Normalise so diagonal movement is not 1.41 times faster. */
    double length = sqrt(x * x + y * y);
    if (length > 0.0) { x /= length; y /= length; }
    double speed = neo_api_component_field_number(state, "speed");
    NeoApiRigidbody2D body = neo_api_rigidbody_2d_from_value(neo_get(state.raw, "body"));
    neo_api_rigidbody_2d_set_velocity_x(body, x * speed);
    neo_api_rigidbody_2d_set_velocity_y(body, y * speed);
}

NEO_COMPONENT(top_down_movement) {
    neo_api_define_number_field("speed", 200); /* pixels per second, in any direction */
    neo_module_function("update", update, NULL);
}
```

== C++

`native/src/top_down_movement.cpp`:

```cpp
#include <cmath>
#include "neolove_api.hpp"
using namespace neo::api;

NEO_COMPONENT(top_down_movement) {
    neo::field("speed", 200.0); // pixels per second, in any direction
    // `body` (the player's Rigidbody2D) is set by game.cpp.
    on_update([](Entity, ComponentInstance state, double) {
        InputModule keys = input();
        auto key = [&](const char *name) { return keys.is_key_down(name) ? 1.0 : 0.0; };
        // +X is right and +Y is DOWN, so W (up) is negative y.
        double x = key("d") - key("a");
        double y = key("s") - key("w");
        // Normalise so diagonal movement is not 1.41 times faster.
        double length = std::hypot(x, y);
        if (length > 0.0) { x /= length; y /= length; }
        double speed = state["speed"].number();
        Rigidbody2D body(state["body"]);
        body.set_velocity_x(x * speed);
        body.set_velocity_y(y * speed);
    });
}
```

:::

| Field | Default | Meaning |
| --- | --- | --- |
| `speed` | `200` | Movement speed in pixels per second, the same diagonally. |
| `body` | none | The player's Rigidbody2D. **Required.** |

## 2. The room, the player and the camera

The entry script (`main.*`; native languages: `native/src/game.*`, keeping the
generated registration files):

::: tabs
== Luau

`main.luau`:

```luau
local TopDownMovement = require("./top_down_movement")

-- Walls: static boxes. A Collider2D without a Rigidbody2D never moves.
local wallTop = ecs.newEntity("WallTop", ecs.root)
wallTop.x = 0
wallTop.y = 0
wallTop.size_x = 1280
wallTop.size_y = 20
wallTop:AddComponent(core.Rect2D)
local wallTopCollider = wallTop:AddComponent(core.Collider2D)
wallTopCollider.shape = "box"
wallTopCollider.friction = 0
local wallBottom = ecs.newEntity("WallBottom", ecs.root)
wallBottom.x = 0
wallBottom.y = 700
wallBottom.size_x = 1280
wallBottom.size_y = 20
wallBottom:AddComponent(core.Rect2D)
local wallBottomCollider = wallBottom:AddComponent(core.Collider2D)
wallBottomCollider.shape = "box"
wallBottomCollider.friction = 0
local wallLeft = ecs.newEntity("WallLeft", ecs.root)
wallLeft.x = 0
wallLeft.y = 0
wallLeft.size_x = 20
wallLeft.size_y = 720
wallLeft:AddComponent(core.Rect2D)
local wallLeftCollider = wallLeft:AddComponent(core.Collider2D)
wallLeftCollider.shape = "box"
wallLeftCollider.friction = 0
local wallRight = ecs.newEntity("WallRight", ecs.root)
wallRight.x = 1260
wallRight.y = 0
wallRight.size_x = 20
wallRight.size_y = 720
wallRight:AddComponent(core.Rect2D)
local wallRightCollider = wallRight:AddComponent(core.Collider2D)
wallRightCollider.shape = "box"
wallRightCollider.friction = 0

-- An obstacle to walk around.
local pillar = ecs.newEntity("Pillar", ecs.root)
pillar.x = 600
pillar.y = 200
pillar.size_x = 80
pillar.size_y = 80
pillar:AddComponent(core.Rect2D)
local pillarCollider = pillar:AddComponent(core.Collider2D)
pillarCollider.shape = "box"
pillarCollider.friction = 0

-- Player: a 32 x 32 box with gravity off. x and y are the top-left corner; +Y is down.
local player = ecs.newEntity("Player", ecs.root)
player.x = 200
player.y = 400
player.size_x = 32
player.size_y = 32
player:AddComponent(core.Rect2D)
local playerCollider = player:AddComponent(core.Collider2D)
playerCollider.shape = "box"
playerCollider.friction = 0
local body = player:AddComponent(core.Rigidbody2D)
body.gravity_scale = 0
body.freeze_rotation = true
body.restitution = 0
player:AddComponent(TopDownMovement).body = body

-- Follow camera: a child at the player's centre. Child x and y are relative to the parent.
local cameraTarget = ecs.newEntity("CameraTarget", player)
cameraTarget.x = 16
cameraTarget.y = 16
cameraTarget:AddComponent(core.Camera)
```

== Python

`main.py`:

```python
from neolove import core, ecs
from top_down_movement import TopDownMovement

# Walls: static boxes. A Collider2D without a Rigidbody2D never moves.
wall_top = ecs.newEntity("WallTop", ecs.root)
wall_top.x = 0
wall_top.y = 0
wall_top.size_x = 1280
wall_top.size_y = 20
wall_top.AddComponent(core.Rect2D)
wall_top_collider = wall_top.AddComponent(core.Collider2D)
wall_top_collider.shape = "box"
wall_top_collider.friction = 0
wall_bottom = ecs.newEntity("WallBottom", ecs.root)
wall_bottom.x = 0
wall_bottom.y = 700
wall_bottom.size_x = 1280
wall_bottom.size_y = 20
wall_bottom.AddComponent(core.Rect2D)
wall_bottom_collider = wall_bottom.AddComponent(core.Collider2D)
wall_bottom_collider.shape = "box"
wall_bottom_collider.friction = 0
wall_left = ecs.newEntity("WallLeft", ecs.root)
wall_left.x = 0
wall_left.y = 0
wall_left.size_x = 20
wall_left.size_y = 720
wall_left.AddComponent(core.Rect2D)
wall_left_collider = wall_left.AddComponent(core.Collider2D)
wall_left_collider.shape = "box"
wall_left_collider.friction = 0
wall_right = ecs.newEntity("WallRight", ecs.root)
wall_right.x = 1260
wall_right.y = 0
wall_right.size_x = 20
wall_right.size_y = 720
wall_right.AddComponent(core.Rect2D)
wall_right_collider = wall_right.AddComponent(core.Collider2D)
wall_right_collider.shape = "box"
wall_right_collider.friction = 0

# An obstacle to walk around.
pillar = ecs.newEntity("Pillar", ecs.root)
pillar.x = 600
pillar.y = 200
pillar.size_x = 80
pillar.size_y = 80
pillar.AddComponent(core.Rect2D)
pillar_collider = pillar.AddComponent(core.Collider2D)
pillar_collider.shape = "box"
pillar_collider.friction = 0

# Player: a 32 x 32 box with gravity off. x and y are the top-left corner; +Y is down.
player = ecs.newEntity("Player", ecs.root)
player.x = 200
player.y = 400
player.size_x = 32
player.size_y = 32
player.AddComponent(core.Rect2D)
player_collider = player.AddComponent(core.Collider2D)
player_collider.shape = "box"
player_collider.friction = 0
body = player.AddComponent(core.Rigidbody2D)
body.gravity_scale = 0
body.freeze_rotation = True
body.restitution = 0
player.AddComponent(TopDownMovement).body = body

# Follow camera: a child at the player's centre. Child x and y are relative to the parent.
camera_target = ecs.newEntity("CameraTarget", player)
camera_target.x = 16
camera_target.y = 16
camera_target.AddComponent(core.Camera)
```

== C#

`main.cs`:

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        // Walls: static boxes. A Collider2D without a Rigidbody2D never moves.
        Entity wallTop = game.Ecs.NewEntity("WallTop", game.Ecs.Root);
        wallTop.X = 0;
        wallTop.Y = 0;
        wallTop.SizeX = 1280;
        wallTop.SizeY = 20;
        wallTop.AddComponent(game.Core.Rect2D);
        Collider2D wallTopCollider = wallTop.AddComponent(game.Core.Collider2D);
        wallTopCollider.Shape = "box";
        wallTopCollider.Friction = 0;
        Entity wallBottom = game.Ecs.NewEntity("WallBottom", game.Ecs.Root);
        wallBottom.X = 0;
        wallBottom.Y = 700;
        wallBottom.SizeX = 1280;
        wallBottom.SizeY = 20;
        wallBottom.AddComponent(game.Core.Rect2D);
        Collider2D wallBottomCollider = wallBottom.AddComponent(game.Core.Collider2D);
        wallBottomCollider.Shape = "box";
        wallBottomCollider.Friction = 0;
        Entity wallLeft = game.Ecs.NewEntity("WallLeft", game.Ecs.Root);
        wallLeft.X = 0;
        wallLeft.Y = 0;
        wallLeft.SizeX = 20;
        wallLeft.SizeY = 720;
        wallLeft.AddComponent(game.Core.Rect2D);
        Collider2D wallLeftCollider = wallLeft.AddComponent(game.Core.Collider2D);
        wallLeftCollider.Shape = "box";
        wallLeftCollider.Friction = 0;
        Entity wallRight = game.Ecs.NewEntity("WallRight", game.Ecs.Root);
        wallRight.X = 1260;
        wallRight.Y = 0;
        wallRight.SizeX = 20;
        wallRight.SizeY = 720;
        wallRight.AddComponent(game.Core.Rect2D);
        Collider2D wallRightCollider = wallRight.AddComponent(game.Core.Collider2D);
        wallRightCollider.Shape = "box";
        wallRightCollider.Friction = 0;

        // An obstacle to walk around.
        Entity pillar = game.Ecs.NewEntity("Pillar", game.Ecs.Root);
        pillar.X = 600;
        pillar.Y = 200;
        pillar.SizeX = 80;
        pillar.SizeY = 80;
        pillar.AddComponent(game.Core.Rect2D);
        Collider2D pillarCollider = pillar.AddComponent(game.Core.Collider2D);
        pillarCollider.Shape = "box";
        pillarCollider.Friction = 0;

        // Player: a 32 x 32 box with gravity off. x and y are the top-left corner; +Y is down.
        Entity player = game.Ecs.NewEntity("Player", game.Ecs.Root);
        player.X = 200;
        player.Y = 400;
        player.SizeX = 32;
        player.SizeY = 32;
        player.AddComponent(game.Core.Rect2D);
        Collider2D playerCollider = player.AddComponent(game.Core.Collider2D);
        playerCollider.Shape = "box";
        playerCollider.Friction = 0;
        Rigidbody2D body = player.AddComponent(game.Core.Rigidbody2D);
        body.GravityScale = 0;
        body.FreezeRotation = true;
        body.Restitution = 0;
        player.AddComponent(new TopDownMovement(game)).Set("body", body);

        // Follow camera: a child at the player's centre. Child x and y are relative to the parent.
        Entity cameraTarget = game.Ecs.NewEntity("CameraTarget", player);
        cameraTarget.X = 16;
        cameraTarget.Y = 16;
        cameraTarget.AddComponent(game.Core.Camera);
    }
}
```

== JavaScript

`main.js`:

```javascript
const TopDownMovement = require("./top_down_movement");

// Walls: static boxes. A Collider2D without a Rigidbody2D never moves.
const wallTop = ecs.newEntity("WallTop", ecs.root);
wallTop.x = 0;
wallTop.y = 0;
wallTop.size_x = 1280;
wallTop.size_y = 20;
wallTop.AddComponent(core.Rect2D);
const wallTopCollider = wallTop.AddComponent(core.Collider2D);
wallTopCollider.shape = "box";
wallTopCollider.friction = 0;
const wallBottom = ecs.newEntity("WallBottom", ecs.root);
wallBottom.x = 0;
wallBottom.y = 700;
wallBottom.size_x = 1280;
wallBottom.size_y = 20;
wallBottom.AddComponent(core.Rect2D);
const wallBottomCollider = wallBottom.AddComponent(core.Collider2D);
wallBottomCollider.shape = "box";
wallBottomCollider.friction = 0;
const wallLeft = ecs.newEntity("WallLeft", ecs.root);
wallLeft.x = 0;
wallLeft.y = 0;
wallLeft.size_x = 20;
wallLeft.size_y = 720;
wallLeft.AddComponent(core.Rect2D);
const wallLeftCollider = wallLeft.AddComponent(core.Collider2D);
wallLeftCollider.shape = "box";
wallLeftCollider.friction = 0;
const wallRight = ecs.newEntity("WallRight", ecs.root);
wallRight.x = 1260;
wallRight.y = 0;
wallRight.size_x = 20;
wallRight.size_y = 720;
wallRight.AddComponent(core.Rect2D);
const wallRightCollider = wallRight.AddComponent(core.Collider2D);
wallRightCollider.shape = "box";
wallRightCollider.friction = 0;

// An obstacle to walk around.
const pillar = ecs.newEntity("Pillar", ecs.root);
pillar.x = 600;
pillar.y = 200;
pillar.size_x = 80;
pillar.size_y = 80;
pillar.AddComponent(core.Rect2D);
const pillarCollider = pillar.AddComponent(core.Collider2D);
pillarCollider.shape = "box";
pillarCollider.friction = 0;

// Player: a 32 x 32 box with gravity off. x and y are the top-left corner; +Y is down.
const player = ecs.newEntity("Player", ecs.root);
player.x = 200;
player.y = 400;
player.size_x = 32;
player.size_y = 32;
player.AddComponent(core.Rect2D);
const playerCollider = player.AddComponent(core.Collider2D);
playerCollider.shape = "box";
playerCollider.friction = 0;
const body = player.AddComponent(core.Rigidbody2D);
body.gravity_scale = 0;
body.freeze_rotation = true;
body.restitution = 0;
player.AddComponent(TopDownMovement).body = body;

// Follow camera: a child at the player's centre. Child x and y are relative to the parent.
const cameraTarget = ecs.newEntity("CameraTarget", player);
cameraTarget.x = 16;
cameraTarget.y = 16;
cameraTarget.AddComponent(core.Camera);
```

== TypeScript

`main.ts`:

```typescript
import TopDownMovement from "./top_down_movement.ts";

// Walls: static boxes. A Collider2D without a Rigidbody2D never moves.
const wallTop = ecs.newEntity("WallTop", ecs.root);
wallTop.x = 0;
wallTop.y = 0;
wallTop.size_x = 1280;
wallTop.size_y = 20;
wallTop.AddComponent(core.Rect2D);
const wallTopCollider = wallTop.AddComponent(core.Collider2D);
wallTopCollider.shape = "box";
wallTopCollider.friction = 0;
const wallBottom = ecs.newEntity("WallBottom", ecs.root);
wallBottom.x = 0;
wallBottom.y = 700;
wallBottom.size_x = 1280;
wallBottom.size_y = 20;
wallBottom.AddComponent(core.Rect2D);
const wallBottomCollider = wallBottom.AddComponent(core.Collider2D);
wallBottomCollider.shape = "box";
wallBottomCollider.friction = 0;
const wallLeft = ecs.newEntity("WallLeft", ecs.root);
wallLeft.x = 0;
wallLeft.y = 0;
wallLeft.size_x = 20;
wallLeft.size_y = 720;
wallLeft.AddComponent(core.Rect2D);
const wallLeftCollider = wallLeft.AddComponent(core.Collider2D);
wallLeftCollider.shape = "box";
wallLeftCollider.friction = 0;
const wallRight = ecs.newEntity("WallRight", ecs.root);
wallRight.x = 1260;
wallRight.y = 0;
wallRight.size_x = 20;
wallRight.size_y = 720;
wallRight.AddComponent(core.Rect2D);
const wallRightCollider = wallRight.AddComponent(core.Collider2D);
wallRightCollider.shape = "box";
wallRightCollider.friction = 0;

// An obstacle to walk around.
const pillar = ecs.newEntity("Pillar", ecs.root);
pillar.x = 600;
pillar.y = 200;
pillar.size_x = 80;
pillar.size_y = 80;
pillar.AddComponent(core.Rect2D);
const pillarCollider = pillar.AddComponent(core.Collider2D);
pillarCollider.shape = "box";
pillarCollider.friction = 0;

// Player: a 32 x 32 box with gravity off. x and y are the top-left corner; +Y is down.
const player = ecs.newEntity("Player", ecs.root);
player.x = 200;
player.y = 400;
player.size_x = 32;
player.size_y = 32;
player.AddComponent(core.Rect2D);
const playerCollider = player.AddComponent(core.Collider2D);
playerCollider.shape = "box";
playerCollider.friction = 0;
const body = player.AddComponent(core.Rigidbody2D);
body.gravity_scale = 0;
body.freeze_rotation = true;
body.restitution = 0;
player.AddComponent(TopDownMovement).body = body;

// Follow camera: a child at the player's centre. Child x and y are relative to the parent.
const cameraTarget = ecs.newEntity("CameraTarget", player);
cameraTarget.x = 16;
cameraTarget.y = 16;
cameraTarget.AddComponent(core.Camera);
```

== Rust

`native/src/game.rs`:

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let ecs = ecs()?;
    // Walls: static boxes. A Collider2D without a Rigidbody2D never moves.
    let wall_top = ecs.new_entity("WallTop", Some(&ecs.root()?), None, None)?;
    wall_top.set_x(0.0)?;
    wall_top.set_y(0.0)?;
    wall_top.set_size_x(1280.0)?;
    wall_top.set_size_y(20.0)?;
    wall_top.add_component(&core()?.rect_2d()?)?;
    let wall_top_collider = wall_top.add_component(&core()?.collider_2d()?)?;
    wall_top_collider.set_shape("box")?;
    wall_top_collider.set_friction(0.0)?;
    let wall_bottom = ecs.new_entity("WallBottom", Some(&ecs.root()?), None, None)?;
    wall_bottom.set_x(0.0)?;
    wall_bottom.set_y(700.0)?;
    wall_bottom.set_size_x(1280.0)?;
    wall_bottom.set_size_y(20.0)?;
    wall_bottom.add_component(&core()?.rect_2d()?)?;
    let wall_bottom_collider = wall_bottom.add_component(&core()?.collider_2d()?)?;
    wall_bottom_collider.set_shape("box")?;
    wall_bottom_collider.set_friction(0.0)?;
    let wall_left = ecs.new_entity("WallLeft", Some(&ecs.root()?), None, None)?;
    wall_left.set_x(0.0)?;
    wall_left.set_y(0.0)?;
    wall_left.set_size_x(20.0)?;
    wall_left.set_size_y(720.0)?;
    wall_left.add_component(&core()?.rect_2d()?)?;
    let wall_left_collider = wall_left.add_component(&core()?.collider_2d()?)?;
    wall_left_collider.set_shape("box")?;
    wall_left_collider.set_friction(0.0)?;
    let wall_right = ecs.new_entity("WallRight", Some(&ecs.root()?), None, None)?;
    wall_right.set_x(1260.0)?;
    wall_right.set_y(0.0)?;
    wall_right.set_size_x(20.0)?;
    wall_right.set_size_y(720.0)?;
    wall_right.add_component(&core()?.rect_2d()?)?;
    let wall_right_collider = wall_right.add_component(&core()?.collider_2d()?)?;
    wall_right_collider.set_shape("box")?;
    wall_right_collider.set_friction(0.0)?;

    // An obstacle to walk around.
    let pillar = ecs.new_entity("Pillar", Some(&ecs.root()?), None, None)?;
    pillar.set_x(600.0)?;
    pillar.set_y(200.0)?;
    pillar.set_size_x(80.0)?;
    pillar.set_size_y(80.0)?;
    pillar.add_component(&core()?.rect_2d()?)?;
    let pillar_collider = pillar.add_component(&core()?.collider_2d()?)?;
    pillar_collider.set_shape("box")?;
    pillar_collider.set_friction(0.0)?;

    // Player: a 32 x 32 box with gravity off. x and y are the top-left corner; +Y is down.
    let player = ecs.new_entity("Player", Some(&ecs.root()?), None, None)?;
    player.set_x(200.0)?;
    player.set_y(400.0)?;
    player.set_size_x(32.0)?;
    player.set_size_y(32.0)?;
    player.add_component(&core()?.rect_2d()?)?;
    let player_collider = player.add_component(&core()?.collider_2d()?)?;
    player_collider.set_shape("box")?;
    player_collider.set_friction(0.0)?;
    let body = player.add_component(&core()?.rigidbody_2d()?)?;
    body.set_gravity_scale(0.0)?;
    body.set_freeze_rotation(true)?;
    body.set_restitution(0.0)?;
    let movement = player.add_component_value(require_native("native/src/top_down_movement.rs", None)?)?;
    movement.set("body", &body)?;

    // Follow camera: a child at the player's centre. Child x and y are relative to the parent.
    let camera_target = ecs.new_entity("CameraTarget", Some(&player), None, None)?;
    camera_target.set_x(16.0)?;
    camera_target.set_y(16.0)?;
    camera_target.add_component(&core()?.camera()?)?;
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
    NeoApiOptionalNumber none = neo_api_optional_number_none();
    /* Walls: static boxes. A Collider2D without a Rigidbody2D never moves. */
    NeoApiEntity wall_top = neo_api_ecs_module_new_entity(ecs, "WallTop", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_x(wall_top, 0);
    neo_api_entity_set_y(wall_top, 0);
    neo_api_entity_set_size_x(wall_top, 1280);
    neo_api_entity_set_size_y(wall_top, 20);
    neo_api_entity_add_rect_2d(wall_top);
    NeoApiCollider2D wall_top_collider = neo_api_entity_add_collider_2d(wall_top);
    neo_api_collider_2d_set_shape(wall_top_collider, "box");
    neo_api_collider_2d_set_friction(wall_top_collider, 0);
    NeoApiEntity wall_bottom = neo_api_ecs_module_new_entity(ecs, "WallBottom", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_x(wall_bottom, 0);
    neo_api_entity_set_y(wall_bottom, 700);
    neo_api_entity_set_size_x(wall_bottom, 1280);
    neo_api_entity_set_size_y(wall_bottom, 20);
    neo_api_entity_add_rect_2d(wall_bottom);
    NeoApiCollider2D wall_bottom_collider = neo_api_entity_add_collider_2d(wall_bottom);
    neo_api_collider_2d_set_shape(wall_bottom_collider, "box");
    neo_api_collider_2d_set_friction(wall_bottom_collider, 0);
    NeoApiEntity wall_left = neo_api_ecs_module_new_entity(ecs, "WallLeft", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_x(wall_left, 0);
    neo_api_entity_set_y(wall_left, 0);
    neo_api_entity_set_size_x(wall_left, 20);
    neo_api_entity_set_size_y(wall_left, 720);
    neo_api_entity_add_rect_2d(wall_left);
    NeoApiCollider2D wall_left_collider = neo_api_entity_add_collider_2d(wall_left);
    neo_api_collider_2d_set_shape(wall_left_collider, "box");
    neo_api_collider_2d_set_friction(wall_left_collider, 0);
    NeoApiEntity wall_right = neo_api_ecs_module_new_entity(ecs, "WallRight", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_x(wall_right, 1260);
    neo_api_entity_set_y(wall_right, 0);
    neo_api_entity_set_size_x(wall_right, 20);
    neo_api_entity_set_size_y(wall_right, 720);
    neo_api_entity_add_rect_2d(wall_right);
    NeoApiCollider2D wall_right_collider = neo_api_entity_add_collider_2d(wall_right);
    neo_api_collider_2d_set_shape(wall_right_collider, "box");
    neo_api_collider_2d_set_friction(wall_right_collider, 0);

    /* An obstacle to walk around. */
    NeoApiEntity pillar = neo_api_ecs_module_new_entity(ecs, "Pillar", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_x(pillar, 600);
    neo_api_entity_set_y(pillar, 200);
    neo_api_entity_set_size_x(pillar, 80);
    neo_api_entity_set_size_y(pillar, 80);
    neo_api_entity_add_rect_2d(pillar);
    NeoApiCollider2D pillar_collider = neo_api_entity_add_collider_2d(pillar);
    neo_api_collider_2d_set_shape(pillar_collider, "box");
    neo_api_collider_2d_set_friction(pillar_collider, 0);

    /* Player: a 32 x 32 box with gravity off. x and y are the top-left corner; +Y is down. */
    NeoApiEntity player = neo_api_ecs_module_new_entity(ecs, "Player", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_x(player, 200);
    neo_api_entity_set_y(player, 400);
    neo_api_entity_set_size_x(player, 32);
    neo_api_entity_set_size_y(player, 32);
    neo_api_entity_add_rect_2d(player);
    NeoApiCollider2D player_collider = neo_api_entity_add_collider_2d(player);
    neo_api_collider_2d_set_shape(player_collider, "box");
    neo_api_collider_2d_set_friction(player_collider, 0);
    NeoApiRigidbody2D body = neo_api_entity_add_rigidbody_2d(player);
    neo_api_rigidbody_2d_set_gravity_scale(body, 0);
    neo_api_rigidbody_2d_set_freeze_rotation(body, true);
    neo_api_rigidbody_2d_set_restitution(body, 0);
    NeoValue movement_module = neo_api_require_native("native/src/top_down_movement.c",
                                                      neo_api_optional_native_options_none());
    NeoApiComponentInstance movement =
        neo_api_entity_add_component(player, neo_api_component_from_value(movement_module));
    neo_set(movement.raw, "body", body.raw);

    /* Follow camera: a child at the player's centre. Child x and y are relative to the parent. */
    NeoApiEntity camera_target = neo_api_ecs_module_new_entity(ecs, "CameraTarget", player, none, none);
    neo_api_entity_set_x(camera_target, 16);
    neo_api_entity_set_y(camera_target, 16);
    neo_api_entity_add_camera(camera_target);
}
```

== C++

`native/src/game.cpp`:

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    EcsModule world = ecs();
    // Walls: static boxes. A Collider2D without a Rigidbody2D never moves.
    Entity wall_top = world.new_entity("WallTop", world.root());
    wall_top.set_x(0);
    wall_top.set_y(0);
    wall_top.set_size_x(1280);
    wall_top.set_size_y(20);
    wall_top.add_component(core().rect_2d());
    auto wall_top_collider = wall_top.add_component(core().collider_2d());
    wall_top_collider.set_shape("box");
    wall_top_collider.set_friction(0);
    Entity wall_bottom = world.new_entity("WallBottom", world.root());
    wall_bottom.set_x(0);
    wall_bottom.set_y(700);
    wall_bottom.set_size_x(1280);
    wall_bottom.set_size_y(20);
    wall_bottom.add_component(core().rect_2d());
    auto wall_bottom_collider = wall_bottom.add_component(core().collider_2d());
    wall_bottom_collider.set_shape("box");
    wall_bottom_collider.set_friction(0);
    Entity wall_left = world.new_entity("WallLeft", world.root());
    wall_left.set_x(0);
    wall_left.set_y(0);
    wall_left.set_size_x(20);
    wall_left.set_size_y(720);
    wall_left.add_component(core().rect_2d());
    auto wall_left_collider = wall_left.add_component(core().collider_2d());
    wall_left_collider.set_shape("box");
    wall_left_collider.set_friction(0);
    Entity wall_right = world.new_entity("WallRight", world.root());
    wall_right.set_x(1260);
    wall_right.set_y(0);
    wall_right.set_size_x(20);
    wall_right.set_size_y(720);
    wall_right.add_component(core().rect_2d());
    auto wall_right_collider = wall_right.add_component(core().collider_2d());
    wall_right_collider.set_shape("box");
    wall_right_collider.set_friction(0);

    // An obstacle to walk around.
    Entity pillar = world.new_entity("Pillar", world.root());
    pillar.set_x(600);
    pillar.set_y(200);
    pillar.set_size_x(80);
    pillar.set_size_y(80);
    pillar.add_component(core().rect_2d());
    auto pillar_collider = pillar.add_component(core().collider_2d());
    pillar_collider.set_shape("box");
    pillar_collider.set_friction(0);

    // Player: a 32 x 32 box with gravity off. x and y are the top-left corner; +Y is down.
    Entity player = world.new_entity("Player", world.root());
    player.set_x(200);
    player.set_y(400);
    player.set_size_x(32);
    player.set_size_y(32);
    player.add_component(core().rect_2d());
    auto player_collider = player.add_component(core().collider_2d());
    player_collider.set_shape("box");
    player_collider.set_friction(0);
    auto body = player.add_component(core().rigidbody_2d());
    body.set_gravity_scale(0);
    body.set_freeze_rotation(true);
    body.set_restitution(0);
    neo::Value movement = player.invoke("AddComponent", require_native("native/src/top_down_movement.cpp"));
    movement.set("body", body);

    // Follow camera: a child at the player's centre. Child x and y are relative to the parent.
    Entity camera_target = world.new_entity("CameraTarget", player);
    camera_target.set_x(16);
    camera_target.set_y(16);
    camera_target.add_component(core().camera());
}
```

:::

Run it and walk into the pillar: the player stops against it, and holding a
diagonal slides it along the pillar's side.

## How it works

- **Normalising.** W + D gives the direction `(1, -1)`, whose length is 1.41.
  Dividing by the length makes it `(0.707, -0.707)`, so diagonal speed is
  `200`, not `283`.
- **Velocity, not position.** The component sets `velocity_x`/`velocity_y`
  and the physics step moves the body and resolves collisions. Writing `x`/`y`
  directly would teleport the player through walls.
- **No gravity.** `gravity_scale = 0` keeps the body from falling toward the
  bottom of the screen.
- **Walls** are a Collider2D with no Rigidbody2D: static geometry that never
  moves.
- **Camera.** A Camera centres the view on its entity's position. The player's
  `x`/`y` is its top-left corner, so the camera sits on a child entity at
  `(16, 16)`, the centre of the 32 × 32 player. A child's `x`/`y` are relative
  to its parent, so the camera follows the player automatically.

## Edge cases

- **Sliding along walls needs zero friction.** `Collider2D.friction` defaults
  to `-1`, which uses the Rigidbody2D's friction (default `0.45`). A collider
  with no Rigidbody2D, like these walls, uses `0.45`. Two touching colliders use
  the average of their frictions, and since velocity is set every frame, any
  friction makes the player stick when pushing diagonally into a wall. Set
  `friction = 0` on the player's collider and the walls' colliders.
- **Fast movement through thin walls.** Rigidbody2D has
  `continuous_collision = true` by default, which greatly reduces the chance of
  a fast body passing through a thin solid collider. It is not a guarantee for
  every speed and thickness, and trigger colliders are not swept at all.
- **Facing direction.** To rotate a sprite toward the movement direction, set
  the sprite entity's `rotation` from `atan2(y, x)` while the length is
  greater than 0. Keep `freeze_rotation = true` on the body, and rotate a child
  sprite rather than the physics entity.
- **Analogue sticks.** For gamepad input, use the stick values as `x` and `y`,
  and normalise only when the length is above 1, so a half-tilted stick walks
  slowly.
- **Mouse positions with a moving camera.** `mouse.x`/`mouse.y` stay in screen
  pixels. Convert to world pixels with
  `worldX = mouse.x - window.x / 2 + cameraWorldX` (and likewise for Y), where
  `window.x` is the logical window width. This holds for the plain Camera, which
  has no zoom or rotation. See [Camera](component-camera.md).
- **Other bodies.** The player pushes dynamic Rigidbody2D objects it walks
  into. Give crates `gravity_scale = 0` too, or they fall off the screen.

## Related pages

- [Rigidbody2D](component-rigidbody2d.md), [Collider2D](component-collider2d.md),
  [Camera](component-camera.md), [Rect2D](component-rect2d.md).
- [2D platformer movement](recipe-platformer-2d.md).
- [Path following](recipe-pathfinding.md): move characters around obstacles automatically.

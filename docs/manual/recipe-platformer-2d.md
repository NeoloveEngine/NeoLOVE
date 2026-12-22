<!-- page: recipe-platformer-2d | 2D platformer movement -->
# 2D platformer movement

A side-view character that runs left and right with **A**/**D**, falls under
gravity, lands on platforms and jumps with **Space** only while standing on
something. It uses [Rigidbody2D](component-rigidbody2d.md) for gravity and
collisions, and reads the body's `grounded` flag to allow jumping.

Create a **2D** project. For entities directly under the root with the default
pivot, `x`/`y` are the top-left corner in pixels, and **+Y points down**: gravity is `(0, 980)`, and jumping means a
negative `velocity_y`.

## 1. The movement component

::: tabs
== Luau

`platformer_movement.luau`:

```luau
local PlatformerMovement = {
    run_speed = Inspector(300), -- pixels per second
    jump_speed = Inspector(620), -- pixels per second, upward
    body = Inspector(IComponent), -- the player's Rigidbody2D
}

function PlatformerMovement.update(entity, self, dt)
    -- 2D +X is right and +Y is DOWN, so jumping sets a negative velocity_y.
    local direction = (input.isKeyDown("d") and 1 or 0) - (input.isKeyDown("a") and 1 or 0)
    self.body.velocity_x = direction * self.run_speed
    if self.body.grounded and input.isKeyPressed("space") then
        self.body.velocity_y = -self.jump_speed
    end
end

return PlatformerMovement
```

== Python

`platformer_movement.py`:

```python
from neolove import Entity, IComponent, Inspector, Rigidbody2D, component, input


@component
class PlatformerMovement:
    entity: Entity  # supplied by NeoLOVE
    run_speed = Inspector(300.0)  # pixels per second
    jump_speed = Inspector(620.0)  # pixels per second, upward
    body: Rigidbody2D = Inspector(IComponent)  # the player's Rigidbody2D

    def update(self, dt: float) -> None:
        # 2D +X is right and +Y is DOWN, so jumping sets a negative velocity_y.
        direction = input.isKeyDown("d") - input.isKeyDown("a")
        self.body.velocity_x = direction * self.run_speed
        if self.body.grounded and input.isKeyPressed("space"):
            self.body.velocity_y = -self.jump_speed
```

== C#

`PlatformerMovement.cs`:

```csharp
using NeoLOVE;

public class PlatformerMovement : ScriptComponent
{
    public PlatformerMovement(GameContext game) : base(game) { }

    [Inspector] public double RunSpeed => Field(300.0); // pixels per second
    [Inspector] public double JumpSpeed => Field(620.0); // pixels per second, upward

    protected override void OnUpdate(double dt)
    {
        var body = State.Get<Rigidbody2D>("body"); // set by main.cs
        InputModule input = Game.Input;
        // 2D +X is right and +Y is DOWN, so jumping sets a negative velocity.
        double direction = (input.IsKeyDown("d") ? 1 : 0) - (input.IsKeyDown("a") ? 1 : 0);
        body.VelocityX = direction * RunSpeed;
        if (body.Grounded && input.IsKeyPressed("space"))
            body.VelocityY = -JumpSpeed;
    }
}
```

== JavaScript

`platformer_movement.js`:

```javascript
module.exports = neolove.component({
    run_speed: Inspector(300), // pixels per second
    jump_speed: Inspector(620), // pixels per second, upward
    body: Inspector(IComponent), // the player's Rigidbody2D

    update(dt) {
        // 2D +X is right and +Y is DOWN, so jumping sets a negative velocity_y.
        const direction = Number(input.isKeyDown("d")) - Number(input.isKeyDown("a"));
        this.body.velocity_x = direction * this.run_speed;
        if (this.body.grounded && input.isKeyPressed("space")) {
            this.body.velocity_y = -this.jump_speed;
        }
    },
});
```

== TypeScript

`platformer_movement.ts`:

```typescript
export default neolove.component({
    run_speed: Inspector(300), // pixels per second
    jump_speed: Inspector(620), // pixels per second, upward
    body: Inspector(IComponent) as Rigidbody2D, // the player's Rigidbody2D

    update(dt: number) {
        // 2D +X is right and +Y is DOWN, so jumping sets a negative velocity_y.
        const direction = Number(input.isKeyDown("d")) - Number(input.isKeyDown("a"));
        this.body.velocity_x = direction * this.run_speed;
        if (this.body.grounded && input.isKeyPressed("space")) {
            this.body.velocity_y = -this.jump_speed;
        }
    },
});
```

== Rust

`native/src/platformer_movement.rs`:

```rust
use neolove::api::*;
use neolove::{Component, FromValue};

pub fn component(script: &mut Component) {
    script.field("run_speed", 300.0); // pixels per second
    script.field("jump_speed", 620.0); // pixels per second, upward
    // `body` (the player's Rigidbody2D) is set by game.rs.
    script.on_update(|_entity, state, _dt| {
        let input = input()?;
        let key = |name: &str| -> neolove::Result<f64> { Ok(if input.is_key_down(name)? { 1.0 } else { 0.0 }) };
        // 2D +X is right and +Y is DOWN, so jumping sets a negative velocity_y.
        let direction = key("d")? - key("a")?;
        let body = Rigidbody2D::from_value(state.get("body")?)?;
        body.set_velocity_x(direction * state.get("run_speed")?.as_f64())?;
        if body.grounded()? && input.is_key_pressed("space")? {
            body.set_velocity_y(-state.get("jump_speed")?.as_f64())?;
        }
        Ok(())
    });
}
```

== C

`native/src/platformer_movement.c`:

```c
#include "neolove_api.h"

/* `body` (the player's Rigidbody2D) is set by game.c. */
NEO_TYPED_UPDATE(update) {
    (void)entity;
    (void)dt;
    NeoApiInputModule input = neo_api_input();
    /* 2D +X is right and +Y is DOWN, so jumping sets a negative velocity_y. */
    double direction = (neo_api_input_module_is_key_down(input, "d") ? 1.0 : 0.0)
                     - (neo_api_input_module_is_key_down(input, "a") ? 1.0 : 0.0);
    NeoApiRigidbody2D body = neo_api_rigidbody_2d_from_value(neo_get(state.raw, "body"));
    neo_api_rigidbody_2d_set_velocity_x(body, direction * neo_api_component_field_number(state, "run_speed"));
    if (neo_api_rigidbody_2d_get_grounded(body) && neo_api_input_module_is_key_pressed(input, "space")) {
        neo_api_rigidbody_2d_set_velocity_y(body, -neo_api_component_field_number(state, "jump_speed"));
    }
}

NEO_COMPONENT(platformer_movement) {
    neo_api_define_number_field("run_speed", 300); /* pixels per second */
    neo_api_define_number_field("jump_speed", 620); /* pixels per second, upward */
    neo_module_function("update", update, NULL);
}
```

== C++

`native/src/platformer_movement.cpp`:

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

NEO_COMPONENT(platformer_movement) {
    neo::field("run_speed", 300.0); // pixels per second
    neo::field("jump_speed", 620.0); // pixels per second, upward
    // `body` (the player's Rigidbody2D) is set by game.cpp.
    on_update([](Entity, ComponentInstance state, double) {
        InputModule keys = input();
        // 2D +X is right and +Y is DOWN, so jumping sets a negative velocity_y.
        double direction = (keys.is_key_down("d") ? 1.0 : 0.0) - (keys.is_key_down("a") ? 1.0 : 0.0);
        Rigidbody2D body(state["body"]);
        body.set_velocity_x(direction * state["run_speed"].number());
        if (body.grounded() && keys.is_key_pressed("space"))
            body.set_velocity_y(-state["jump_speed"].number());
    });
}
```

:::

| Field | Default | Meaning |
| --- | --- | --- |
| `run_speed` | `300` | Horizontal speed in pixels per second. |
| `jump_speed` | `620` | Upward launch speed in pixels per second. Jump height is `jump_speed² / (2 × 980)`: about 196 px. |
| `body` | none | The player's Rigidbody2D. **Required.** |

## 2. The level and the player

The entry script (`main.*`; native languages: `native/src/game.*`, keeping the
generated registration files):

::: tabs
== Luau

`main.luau`:

```luau
local PlatformerMovement = require("./platformer_movement")

-- Ground: a 900 x 40 static box. For root entities x and y are the top-left corner, in pixels; +Y is down.
-- Friction 0 on every collider the player touches stops it sticking to walls; restitution 0 stops bounces.
local ground = ecs.newEntity("Ground", ecs.root)
ground.x = 30
ground.y = 480
ground.size_x = 900
ground.size_y = 40
ground:AddComponent(core.Rect2D)
local groundCollider = ground:AddComponent(core.Collider2D)
groundCollider.shape = "box"
groundCollider.friction = 0
groundCollider.restitution = 0
local groundBody = ground:AddComponent(core.Rigidbody2D)
groundBody.is_static = true

-- A ledge to jump onto.
local ledge = ecs.newEntity("Ledge", ecs.root)
ledge.x = 500
ledge.y = 360
ledge.size_x = 200
ledge.size_y = 24
ledge:AddComponent(core.Rect2D)
local ledgeCollider = ledge:AddComponent(core.Collider2D)
ledgeCollider.shape = "box"
ledgeCollider.friction = 0
ledgeCollider.restitution = 0
local ledgeBody = ledge:AddComponent(core.Rigidbody2D)
ledgeBody.is_static = true

-- Player: a 32 x 48 box that falls, collides and never tips over.
local player = ecs.newEntity("Player", ecs.root)
player.x = 100
player.y = 300
player.size_x = 32
player.size_y = 48
player:AddComponent(core.Rect2D)
local playerCollider = player:AddComponent(core.Collider2D)
playerCollider.shape = "box"
playerCollider.friction = 0
playerCollider.restitution = 0
local body = player:AddComponent(core.Rigidbody2D)
body.freeze_rotation = true
player:AddComponent(PlatformerMovement).body = body
```

== Python

`main.py`:

```python
from neolove import core, ecs
from platformer_movement import PlatformerMovement

# Ground: a 900 x 40 static box. For root entities x and y are the top-left corner, in pixels; +Y is down.
# Friction 0 on every collider the player touches stops it sticking to walls; restitution 0 stops bounces.
ground = ecs.newEntity("Ground", ecs.root)
ground.x = 30
ground.y = 480
ground.size_x = 900
ground.size_y = 40
ground.AddComponent(core.Rect2D)
ground_collider = ground.AddComponent(core.Collider2D)
ground_collider.shape = "box"
ground_collider.friction = 0
ground_collider.restitution = 0
ground_body = ground.AddComponent(core.Rigidbody2D)
ground_body.is_static = True

# A ledge to jump onto.
ledge = ecs.newEntity("Ledge", ecs.root)
ledge.x = 500
ledge.y = 360
ledge.size_x = 200
ledge.size_y = 24
ledge.AddComponent(core.Rect2D)
ledge_collider = ledge.AddComponent(core.Collider2D)
ledge_collider.shape = "box"
ledge_collider.friction = 0
ledge_collider.restitution = 0
ledge_body = ledge.AddComponent(core.Rigidbody2D)
ledge_body.is_static = True

# Player: a 32 x 48 box that falls, collides and never tips over.
player = ecs.newEntity("Player", ecs.root)
player.x = 100
player.y = 300
player.size_x = 32
player.size_y = 48
player.AddComponent(core.Rect2D)
player_collider = player.AddComponent(core.Collider2D)
player_collider.shape = "box"
player_collider.friction = 0
player_collider.restitution = 0
body = player.AddComponent(core.Rigidbody2D)
body.freeze_rotation = True
player.AddComponent(PlatformerMovement).body = body
```

== C#

`main.cs`:

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        // Ground: a 900 x 40 static box. For root entities x and y are the top-left corner, in pixels; +Y is down.
        // Friction 0 on every collider the player touches stops it sticking to walls; restitution 0 stops bounces.
        Entity ground = game.Ecs.NewEntity("Ground", game.Ecs.Root);
        ground.X = 30;
        ground.Y = 480;
        ground.SizeX = 900;
        ground.SizeY = 40;
        ground.AddComponent(game.Core.Rect2D);
        Collider2D groundCollider = ground.AddComponent(game.Core.Collider2D);
        groundCollider.Shape = "box";
        groundCollider.Friction = 0;
        groundCollider.Restitution = 0;
        Rigidbody2D groundBody = ground.AddComponent(game.Core.Rigidbody2D);
        groundBody.IsStatic = true;

        // A ledge to jump onto.
        Entity ledge = game.Ecs.NewEntity("Ledge", game.Ecs.Root);
        ledge.X = 500;
        ledge.Y = 360;
        ledge.SizeX = 200;
        ledge.SizeY = 24;
        ledge.AddComponent(game.Core.Rect2D);
        Collider2D ledgeCollider = ledge.AddComponent(game.Core.Collider2D);
        ledgeCollider.Shape = "box";
        ledgeCollider.Friction = 0;
        ledgeCollider.Restitution = 0;
        Rigidbody2D ledgeBody = ledge.AddComponent(game.Core.Rigidbody2D);
        ledgeBody.IsStatic = true;

        // Player: a 32 x 48 box that falls, collides and never tips over.
        Entity player = game.Ecs.NewEntity("Player", game.Ecs.Root);
        player.X = 100;
        player.Y = 300;
        player.SizeX = 32;
        player.SizeY = 48;
        player.AddComponent(game.Core.Rect2D);
        Collider2D playerCollider = player.AddComponent(game.Core.Collider2D);
        playerCollider.Shape = "box";
        playerCollider.Friction = 0;
        playerCollider.Restitution = 0;
        Rigidbody2D body = player.AddComponent(game.Core.Rigidbody2D);
        body.FreezeRotation = true;
        player.AddComponent(new PlatformerMovement(game)).Set("body", body);
    }
}
```

== JavaScript

`main.js`:

```javascript
const PlatformerMovement = require("./platformer_movement");

// Ground: a 900 x 40 static box. For root entities x and y are the top-left corner, in pixels; +Y is down.
// Friction 0 on every collider the player touches stops it sticking to walls; restitution 0 stops bounces.
const ground = ecs.newEntity("Ground", ecs.root);
ground.x = 30;
ground.y = 480;
ground.size_x = 900;
ground.size_y = 40;
ground.AddComponent(core.Rect2D);
const groundCollider = ground.AddComponent(core.Collider2D);
groundCollider.shape = "box";
groundCollider.friction = 0;
groundCollider.restitution = 0;
const groundBody = ground.AddComponent(core.Rigidbody2D);
groundBody.is_static = true;

// A ledge to jump onto.
const ledge = ecs.newEntity("Ledge", ecs.root);
ledge.x = 500;
ledge.y = 360;
ledge.size_x = 200;
ledge.size_y = 24;
ledge.AddComponent(core.Rect2D);
const ledgeCollider = ledge.AddComponent(core.Collider2D);
ledgeCollider.shape = "box";
ledgeCollider.friction = 0;
ledgeCollider.restitution = 0;
const ledgeBody = ledge.AddComponent(core.Rigidbody2D);
ledgeBody.is_static = true;

// Player: a 32 x 48 box that falls, collides and never tips over.
const player = ecs.newEntity("Player", ecs.root);
player.x = 100;
player.y = 300;
player.size_x = 32;
player.size_y = 48;
player.AddComponent(core.Rect2D);
const playerCollider = player.AddComponent(core.Collider2D);
playerCollider.shape = "box";
playerCollider.friction = 0;
playerCollider.restitution = 0;
const body = player.AddComponent(core.Rigidbody2D);
body.freeze_rotation = true;
player.AddComponent(PlatformerMovement).body = body;
```

== TypeScript

`main.ts`:

```typescript
import PlatformerMovement from "./platformer_movement.ts";

// Ground: a 900 x 40 static box. For root entities x and y are the top-left corner, in pixels; +Y is down.
// Friction 0 on every collider the player touches stops it sticking to walls; restitution 0 stops bounces.
const ground = ecs.newEntity("Ground", ecs.root);
ground.x = 30;
ground.y = 480;
ground.size_x = 900;
ground.size_y = 40;
ground.AddComponent(core.Rect2D);
const groundCollider = ground.AddComponent(core.Collider2D);
groundCollider.shape = "box";
groundCollider.friction = 0;
groundCollider.restitution = 0;
const groundBody = ground.AddComponent(core.Rigidbody2D);
groundBody.is_static = true;

// A ledge to jump onto.
const ledge = ecs.newEntity("Ledge", ecs.root);
ledge.x = 500;
ledge.y = 360;
ledge.size_x = 200;
ledge.size_y = 24;
ledge.AddComponent(core.Rect2D);
const ledgeCollider = ledge.AddComponent(core.Collider2D);
ledgeCollider.shape = "box";
ledgeCollider.friction = 0;
ledgeCollider.restitution = 0;
const ledgeBody = ledge.AddComponent(core.Rigidbody2D);
ledgeBody.is_static = true;

// Player: a 32 x 48 box that falls, collides and never tips over.
const player = ecs.newEntity("Player", ecs.root);
player.x = 100;
player.y = 300;
player.size_x = 32;
player.size_y = 48;
player.AddComponent(core.Rect2D);
const playerCollider = player.AddComponent(core.Collider2D);
playerCollider.shape = "box";
playerCollider.friction = 0;
playerCollider.restitution = 0;
const body = player.AddComponent(core.Rigidbody2D);
body.freeze_rotation = true;
player.AddComponent(PlatformerMovement).body = body;
```

== Rust

`native/src/game.rs`:

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let ecs = ecs()?;
    // Ground: a 900 x 40 static box. For root entities x and y are the top-left corner, in pixels; +Y is down.
    // Friction 0 on every collider the player touches stops it sticking to walls; restitution 0 stops bounces.
    let ground = ecs.new_entity("Ground", Some(&ecs.root()?), None, None)?;
    ground.set_x(30.0)?;
    ground.set_y(480.0)?;
    ground.set_size_x(900.0)?;
    ground.set_size_y(40.0)?;
    ground.add_component(&core()?.rect_2d()?)?;
    let ground_collider = ground.add_component(&core()?.collider_2d()?)?;
    ground_collider.set_shape("box")?;
    ground_collider.set_friction(0.0)?;
    ground_collider.set_restitution(0.0)?;
    let ground_body = ground.add_component(&core()?.rigidbody_2d()?)?;
    ground_body.set_is_static(true)?;

    // A ledge to jump onto.
    let ledge = ecs.new_entity("Ledge", Some(&ecs.root()?), None, None)?;
    ledge.set_x(500.0)?;
    ledge.set_y(360.0)?;
    ledge.set_size_x(200.0)?;
    ledge.set_size_y(24.0)?;
    ledge.add_component(&core()?.rect_2d()?)?;
    let ledge_collider = ledge.add_component(&core()?.collider_2d()?)?;
    ledge_collider.set_shape("box")?;
    ledge_collider.set_friction(0.0)?;
    ledge_collider.set_restitution(0.0)?;
    let ledge_body = ledge.add_component(&core()?.rigidbody_2d()?)?;
    ledge_body.set_is_static(true)?;

    // Player: a 32 x 48 box that falls, collides and never tips over.
    let player = ecs.new_entity("Player", Some(&ecs.root()?), None, None)?;
    player.set_x(100.0)?;
    player.set_y(300.0)?;
    player.set_size_x(32.0)?;
    player.set_size_y(48.0)?;
    player.add_component(&core()?.rect_2d()?)?;
    let player_collider = player.add_component(&core()?.collider_2d()?)?;
    player_collider.set_shape("box")?;
    player_collider.set_friction(0.0)?;
    player_collider.set_restitution(0.0)?;
    let body = player.add_component(&core()?.rigidbody_2d()?)?;
    body.set_freeze_rotation(true)?;
    let movement = player.add_component_value(require_native("native/src/platformer_movement.rs", None)?)?;
    movement.set("body", &body)?;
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
    /* Ground: a 900 x 40 static box. For root entities x and y are the top-left corner, in pixels; +Y is down. */
    /* Friction 0 on every collider the player touches stops it sticking to walls; restitution 0 stops bounces. */
    NeoApiEntity ground = neo_api_ecs_module_new_entity(ecs, "Ground", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_x(ground, 30);
    neo_api_entity_set_y(ground, 480);
    neo_api_entity_set_size_x(ground, 900);
    neo_api_entity_set_size_y(ground, 40);
    neo_api_entity_add_rect_2d(ground);
    NeoApiCollider2D ground_collider = neo_api_entity_add_collider_2d(ground);
    neo_api_collider_2d_set_shape(ground_collider, "box");
    neo_api_collider_2d_set_friction(ground_collider, 0);
    neo_api_collider_2d_set_restitution(ground_collider, 0);
    NeoApiRigidbody2D ground_body = neo_api_entity_add_rigidbody_2d(ground);
    neo_api_rigidbody_2d_set_is_static(ground_body, true);

    /* A ledge to jump onto. */
    NeoApiEntity ledge = neo_api_ecs_module_new_entity(ecs, "Ledge", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_x(ledge, 500);
    neo_api_entity_set_y(ledge, 360);
    neo_api_entity_set_size_x(ledge, 200);
    neo_api_entity_set_size_y(ledge, 24);
    neo_api_entity_add_rect_2d(ledge);
    NeoApiCollider2D ledge_collider = neo_api_entity_add_collider_2d(ledge);
    neo_api_collider_2d_set_shape(ledge_collider, "box");
    neo_api_collider_2d_set_friction(ledge_collider, 0);
    neo_api_collider_2d_set_restitution(ledge_collider, 0);
    NeoApiRigidbody2D ledge_body = neo_api_entity_add_rigidbody_2d(ledge);
    neo_api_rigidbody_2d_set_is_static(ledge_body, true);

    /* Player: a 32 x 48 box that falls, collides and never tips over. */
    NeoApiEntity player = neo_api_ecs_module_new_entity(ecs, "Player", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_x(player, 100);
    neo_api_entity_set_y(player, 300);
    neo_api_entity_set_size_x(player, 32);
    neo_api_entity_set_size_y(player, 48);
    neo_api_entity_add_rect_2d(player);
    NeoApiCollider2D player_collider = neo_api_entity_add_collider_2d(player);
    neo_api_collider_2d_set_shape(player_collider, "box");
    neo_api_collider_2d_set_friction(player_collider, 0);
    neo_api_collider_2d_set_restitution(player_collider, 0);
    NeoApiRigidbody2D body = neo_api_entity_add_rigidbody_2d(player);
    neo_api_rigidbody_2d_set_freeze_rotation(body, true);
    NeoValue movement_module = neo_api_require_native("native/src/platformer_movement.c",
                                                      neo_api_optional_native_options_none());
    NeoApiComponentInstance movement =
        neo_api_entity_add_component(player, neo_api_component_from_value(movement_module));
    neo_set(movement.raw, "body", body.raw);
}
```

== C++

`native/src/game.cpp`:

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    EcsModule world = ecs();
    // Ground: a 900 x 40 static box. For root entities x and y are the top-left corner, in pixels; +Y is down.
    // Friction 0 on every collider the player touches stops it sticking to walls; restitution 0 stops bounces.
    Entity ground = world.new_entity("Ground", world.root());
    ground.set_x(30);
    ground.set_y(480);
    ground.set_size_x(900);
    ground.set_size_y(40);
    ground.add_component(core().rect_2d());
    auto ground_collider = ground.add_component(core().collider_2d());
    ground_collider.set_shape("box");
    ground_collider.set_friction(0);
    ground_collider.set_restitution(0);
    auto ground_body = ground.add_component(core().rigidbody_2d());
    ground_body.set_is_static(true);

    // A ledge to jump onto.
    Entity ledge = world.new_entity("Ledge", world.root());
    ledge.set_x(500);
    ledge.set_y(360);
    ledge.set_size_x(200);
    ledge.set_size_y(24);
    ledge.add_component(core().rect_2d());
    auto ledge_collider = ledge.add_component(core().collider_2d());
    ledge_collider.set_shape("box");
    ledge_collider.set_friction(0);
    ledge_collider.set_restitution(0);
    auto ledge_body = ledge.add_component(core().rigidbody_2d());
    ledge_body.set_is_static(true);

    // Player: a 32 x 48 box that falls, collides and never tips over.
    Entity player = world.new_entity("Player", world.root());
    player.set_x(100);
    player.set_y(300);
    player.set_size_x(32);
    player.set_size_y(48);
    player.add_component(core().rect_2d());
    auto player_collider = player.add_component(core().collider_2d());
    player_collider.set_shape("box");
    player_collider.set_friction(0);
    player_collider.set_restitution(0);
    auto body = player.add_component(core().rigidbody_2d());
    body.set_freeze_rotation(true);
    neo::Value movement = player.invoke("AddComponent", require_native("native/src/platformer_movement.cpp"));
    movement.set("body", body);
}
```

:::

Run it: the player drops onto the ground (resting at `y = 432`, because
`480 - 48 = 432`). Hold **D** and press **Space** to jump onto the ledge.

## Why each setting matters

| Setting | Without it |
| --- | --- |
| `freeze_rotation = true` | The box tips over at ledge corners and rolls. |
| `restitution = 0` on every Collider2D | The player bounces on landing. A collider's restitution defaults to `-1`, meaning "use the Rigidbody2D's value", which is `0.25`; touching surfaces average their restitution. |
| `friction = 0` on **every** Collider2D the player touches | Running into the side of a platform while airborne makes the player stick to it instead of falling. |
| `is_static = true` on level bodies | Platforms fall with gravity. A Collider2D with no Rigidbody2D at all also works as static level geometry. |

### Friction details

`Collider2D.friction` defaults to `-1`, which uses the Rigidbody2D's
`friction` (default `0.45`). A non-negative collider value overrides the body.
When two colliders touch, their frictions are averaged. Because the component
sets `velocity_x` every frame, pushing into a wall presses against it hard, and
any non-zero combined friction holds the player in place. Setting 0 on the
player alone is not enough against a wall that keeps the default 0.45. This
recipe sets friction on the colliders. Setting `friction = 0` on each
Rigidbody2D works too, but only while those colliders keep the default `-1`.

## Edge cases

- **`grounded`** is true when, in the last physics step, the body touched a
  surface below it that is at most about 70° from flat. Walls and ceilings do
  not set it, so wall jumps need their own check.
- **One jump per press.** `isKeyPressed` is true only on the frame the key goes
  down. Holding Space does not repeat jumps.
- **Releasing the keys stops the player instantly**, because `velocity_x` is
  overwritten every frame. For gradual acceleration, move `velocity_x` toward
  the target speed by `acceleration × dt` instead of assigning it.
- **Variable jump height.** To make a short tap jump lower, set
  `velocity_y = max(velocity_y, -jump_speed / 2)` on the frame Space is
  released (`input.isKeyReleased("space")`).
- **"Coyote time"** (jumping just after walking off a ledge) needs a timer:
  remember when `grounded` was last true and allow a jump for about 0.1 s after.
- **Frame rate.** Physics advances in steps of at most 1/120 s and caps a frame
  at 0.25 s. This keeps jump height close across frame rates, but not exactly
  equal: the landing frame and contact timing vary slightly.
- **Moving platforms.** Give the platform a Rigidbody2D with
  `is_kinematic = true` and move it by setting `x`/`y`; the engine sweeps it to
  the new position and pushes the player up with it. With friction 0 the
  platform does not drag the player sideways: add the platform's horizontal
  movement to the player's `velocity_x` while standing on it.

## Related pages

- [Rigidbody2D](component-rigidbody2d.md), [Collider2D](component-collider2d.md),
  [Rect2D](component-rect2d.md), [Camera](component-camera.md) (to follow the player).
- [2D top-down movement](recipe-top-down-2d.md).

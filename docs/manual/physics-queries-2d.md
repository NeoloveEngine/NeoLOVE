<!-- page: physics-queries-2d | 2D physics queries -->
# 2D physics queries

`physics2d` asks where [Collider2D](component-collider2d.md) shapes are, without
adding a body: what is below the player, what a laser hits, who is inside an
explosion. `physics2D` is the same module.

Positions and distances are world pixels, and **+Y points down**. Answers are as
of the last physics step, so an entity that was moved or spawned this frame is
found where it is from the next frame on. Queries also work inside collision
callbacks. Disabled colliders are never found.

## Example

A character that walks back and forth, and turns around at ledges. The entity
has a Collider2D and a Rigidbody2D with `freeze_rotation = true`, and is directly
under the root, so `x`/`y` are its top left corner in the world.

::: tabs
== Luau

`ledge_walker.luau`:

```luau
local LedgeWalker = {
    speed = Inspector(80), -- pixels per second
    body = Inspector(IComponent), -- this entity's Rigidbody2D
    direction = 1,
}

function LedgeWalker.update(entity, self, dt)
    -- Look down from just beyond the front foot.
    local front = if self.direction > 0 then entity.x + entity.size_x + 2 else entity.x - 2
    local feet = entity.y + entity.size_y - 1
    local floor = physics2d.raycast(front, feet, 0, 1, 20, {
        exclude_entity_id = entity.id,
        include_triggers = false,
    })
    if not floor then
        self.direction = -self.direction
    end
    self.body.velocity_x = self.direction * self.speed
end

return LedgeWalker
```

== Python

`ledge_walker.py`:

```python
from neolove import Entity, IComponent, Inspector, Rigidbody2D, component, physics2d


@component
class LedgeWalker:
    entity: Entity  # supplied by NeoLOVE
    speed = Inspector(80.0)  # pixels per second
    body: Rigidbody2D = Inspector(IComponent)  # this entity's Rigidbody2D
    direction = 1

    def update(self, dt: float) -> None:
        # Look down from just beyond the front foot.
        entity = self.entity
        front = entity.x + entity.size_x + 2 if self.direction > 0 else entity.x - 2
        feet = entity.y + entity.size_y - 1
        floor = physics2d.raycast(front, feet, 0, 1, 20,
                                  {"exclude_entity_id": entity.id, "include_triggers": False})
        if floor is None:
            self.direction = -self.direction
        self.body.velocity_x = self.direction * self.speed
```

== C#

`LedgeWalker.cs`:

```csharp
using NeoLOVE;

public class LedgeWalker : ScriptComponent
{
    public LedgeWalker(GameContext game) : base(game) { }

    [Inspector] public double Speed => Field(80.0); // pixels per second
    private int direction = 1;

    protected override void OnUpdate(double dt)
    {
        var body = State.Get<Rigidbody2D>("body"); // set by main.cs
        // Look down from just beyond the front foot.
        double front = direction > 0 ? Entity.X + Entity.SizeX + 2 : Entity.X - 2;
        double feet = Entity.Y + Entity.SizeY - 1;
        Physics2DHit floor = Game.Physics2D.Raycast(front, feet, 0, 1, 20,
            new Physics2DQueryOptions { ExcludeEntityId = Entity.Id, IncludeTriggers = false });
        if (floor == null) direction = -direction;
        body.VelocityX = direction * Speed;
    }
}
```

== JavaScript

`ledge_walker.js`:

```javascript
export default neolove.component({
    speed: Inspector(80), // pixels per second
    body: Inspector(IComponent), // this entity's Rigidbody2D
    direction: 1,

    update(dt) {
        // Look down from just beyond the front foot.
        const entity = this.entity;
        const front = this.direction > 0 ? entity.x + entity.size_x + 2 : entity.x - 2;
        const feet = entity.y + entity.size_y - 1;
        const floor = physics2d.raycast(front, feet, 0, 1, 20, {
            exclude_entity_id: entity.id,
            include_triggers: false,
        });
        if (!floor) this.direction = -this.direction;
        this.body.velocity_x = this.direction * this.speed;
    },
});
```

== TypeScript

`ledge_walker.ts`:

```typescript
export default neolove.component({
    speed: Inspector(80), // pixels per second
    body: Inspector(IComponent) as Rigidbody2D, // this entity's Rigidbody2D
    direction: 1,

    update(dt: number) {
        // Look down from just beyond the front foot.
        const entity = this.entity;
        const front = this.direction > 0 ? entity.x + entity.size_x + 2 : entity.x - 2;
        const feet = entity.y + entity.size_y - 1;
        const floor = physics2d.raycast(front, feet, 0, 1, 20, {
            exclude_entity_id: entity.id,
            include_triggers: false,
        });
        if (!floor) this.direction = -this.direction;
        this.body.velocity_x = this.direction * this.speed;
    },
});
```

== Rust

`native/src/ledge_walker.rs`:

```rust
use neolove::api::*;
use neolove::{Component, FromValue};

pub fn component(script: &mut Component) {
    script.field("speed", 80.0); // pixels per second
    script.field("direction", 1.0);
    // `body` (Rigidbody2D) is set by game.rs.
    script.on_update(|entity, state, _dt| {
        let mut direction = state.get("direction")?.as_f64();
        // Look down from just beyond the front foot.
        let front = if direction > 0.0 {
            entity.x()? + entity.size_x()? + 2.0
        } else {
            entity.x()? - 2.0
        };
        let feet = entity.y()? + entity.size_y()? - 1.0;
        let options = Physics2DQueryOptions {
            exclude_entity_id: Some(entity.id()?),
            include_triggers: Some(false),
            ..Default::default()
        };
        let floor = physics_2d()?.raycast(front, feet, 0.0, 1.0, Some(20.0), Some(&options))?;
        if floor.is_none() {
            direction = -direction;
            state.set("direction", direction)?;
        }
        let body = Rigidbody2D::from_value(state.get("body")?)?;
        body.set_velocity_x(direction * state.get("speed")?.as_f64())
    });
}
```

== C

`native/src/ledge_walker.c`:

```c
#include "neolove_api.h"

/* `body` (Rigidbody2D) is set by game.c. */
NEO_TYPED_UPDATE(update) {
    (void)dt;
    double direction = neo_api_component_field_number(state, "direction");
    double x = neo_api_entity_get_x(entity);
    /* Look down from just beyond the front foot. */
    double front = direction > 0 ? x + neo_api_entity_get_size_x(entity) + 2 : x - 2;
    double feet = neo_api_entity_get_y(entity) + neo_api_entity_get_size_y(entity) - 1;
    NeoApiPhysics2DQueryOptions options = {
        .exclude_entity_id = neo_api_optional_number_some(neo_api_entity_get_id(entity)),
        .include_triggers = neo_api_optional_boolean_some(false),
    };
    NeoApiOptionalPhysics2DHit floor = neo_api_physics_2d_module_raycast(
        neo_api_physics_2d(), front, feet, 0, 1, neo_api_optional_number_some(20),
        neo_api_optional_physics_2d_query_options_some(options));
    if (!floor.has_value) {
        direction = -direction;
        neo_set(state.raw, "direction", neo_number(direction));
    }
    NeoApiRigidbody2D body = neo_api_rigidbody_2d_from_value(neo_get(state.raw, "body"));
    neo_api_rigidbody_2d_set_velocity_x(body, direction * neo_api_component_field_number(state, "speed"));
}

NEO_COMPONENT(ledge_walker) {
    neo_api_define_number_field("speed", 80); /* pixels per second */
    neo_api_define_number_field("direction", 1);
    neo_module_function("update", update, NULL);
}
```

== C++

`native/src/ledge_walker.cpp`:

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

NEO_COMPONENT(ledge_walker) {
    neo::field("speed", 80.0); // pixels per second
    neo::field("direction", 1.0);
    // `body` (Rigidbody2D) is set by game.cpp.
    on_update([](Entity entity, ComponentInstance state, double) {
        double direction = state["direction"].number();
        // Look down from just beyond the front foot.
        double front = direction > 0 ? entity.x() + entity.size_x() + 2 : entity.x() - 2;
        double feet = entity.y() + entity.size_y() - 1;
        Physics2DQueryOptions options;
        options.exclude_entity_id = entity.id();
        options.include_triggers = false;
        if (!physics_2d().raycast(front, feet, 0, 1, 20, options)) {
            direction = -direction;
            state.set("direction", direction);
        }
        Rigidbody2D(state["body"]).set_velocity_x(direction * state["speed"].number());
    });
}
```

:::

## Functions

| Function | Returns |
| --- | --- |
| `raycast(x, y, dir_x, dir_y, max_distance?, options?)` | The nearest hit, or `nil`. |
| `raycastAll(x, y, dir_x, dir_y, max_distance?, options?)` | Every hit, nearest first. |
| `circleCast(x, y, radius, dx, dy, options?)` | The first hit of a circle that moves by `dx, dy`, or `nil`. |
| `overlapCircle(x, y, radius, options?)` | Entities whose colliders overlap a circle around `x, y`. |
| `overlapBox(x, y, width, height, rotation?, options?)` | The same for a box. `x, y` is its top left corner, and `rotation` turns it around its middle, in radians. |
| `overlapPoint(x, y, options?)` | Entities whose colliders contain a point. |

The direction of a ray can have any length except zero, which is an error. A ray
without `max_distance` has no end. A ray or circle that starts inside a collider
hits it at distance `0`. Lists of entities are sorted by id. Positions, sizes and
directions that aren't finite are errors.

## Options

| Field | Default | Meaning |
| --- | --- | --- |
| `mask` | all layers | Bits of the `collision_layer`s to find. `-1` is all. |
| `layer` | `1` | Layer of the query. Only colliders whose `collision_mask` has it are found. Used when `mask` or `layer` is set. |
| `include_triggers` | `true` | Whether to find colliders with `is_trigger` or `non_physics`. |
| `exclude_entity_id` | none | Skips the entity with this id, and colliders of children that belong to its body. |

## Hits

| Field | Meaning |
| --- | --- |
| `entity`, `entity_id` | The entity that has the collider. |
| `distance` | How far the ray or circle went, in pixels. |
| `x`, `y` | The point that was hit. |
| `normal_x`, `normal_y` | Direction away from the surface, of length 1. |
| `is_trigger` | Whether the collider is a trigger. |

## Related pages

[Collider2D](component-collider2d.md) · [Rigidbody2D](component-rigidbody2d.md) ·
[Entity ray casts](ecs.md), which use the bounds of entities instead of colliders

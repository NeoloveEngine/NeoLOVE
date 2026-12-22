<!-- page: component-spritebox2d | Spritebox2D -->
# Spritebox2D

Build an opaque-pixel query mask from a sprite on the same entity.

Place a PNG named `assets/sprite.png` in the project. The example attaches a sprite and computes its mask.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("Spritebox2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
local component = entity:AddComponent(core.Spritebox2D)
component.alpha_threshold = 32
local sprite = entity:AddComponent(core.Sprite2D)
sprite.image = assets.loadImage("assets/sprite.png")
assert(component:ComputeSpritebox())
```

== Python

```python
from neolove import core, ecs, assets

entity = ecs.newEntity("Spritebox2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
component = entity.AddComponent(core.Spritebox2D)
component.alpha_threshold = 32
sprite = entity.AddComponent(core.Sprite2D)
sprite.image = assets.loadImage("assets/sprite.png")
assert component.ComputeSpritebox()
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("Spritebox2D example", game.Ecs.Root, 80, 80);
        entity.SizeX = 200;
        entity.SizeY = 80;
        var component = entity.AddComponent(game.Core.Spritebox2D);
        component.AlphaThreshold = 32;
        var sprite = entity.AddComponent(game.Core.Sprite2D);
        sprite.Image = game.Assets.LoadImage("assets/sprite.png");
        game.Print(component.ComputeSpritebox());
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("Spritebox2D example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.Spritebox2D);
component.alpha_threshold = 32;
const sprite = entity.AddComponent(core.Sprite2D);
sprite.image = assets.loadImage("assets/sprite.png");
print(component.ComputeSpritebox());
```

== TypeScript

```typescript
const entity = ecs.newEntity("Spritebox2D example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.Spritebox2D);
component.alpha_threshold = 32;
const sprite = entity.AddComponent(core.Sprite2D);
sprite.image = assets.loadImage("assets/sprite.png");
print(component.ComputeSpritebox());
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("Spritebox2D example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(200.0)?;
    entity.set_size_y(80.0)?;
    let component = entity.add_component(&core()?.spritebox_2d()?)?;
    component.set("alpha_threshold", 32.0)?;
    let sprite = entity.add_component(&core()?.sprite_2d()?)?;
    sprite.set_image(Some(&assets()?.load_image("assets/sprite.png")?))?;
    neolove::print(component.compute_spritebox()?);
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "Spritebox2D example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 200);
    neo_api_entity_set_size_y(entity, 80);
    NeoApiSpritebox2D component = neo_api_entity_add_spritebox_2d(entity);
    neo_set(component.raw, "alpha_threshold", neo_number(32));
    NeoApiSprite2D sprite = neo_api_entity_add_sprite_2d(entity);
    neo_api_sprite_2d_set_image(sprite, neo_api_assets_module_load_image(neo_api_assets(), "assets/sprite.png"));
    neo_print(neo_api_spritebox_2d_compute_spritebox(component) ? "computed" : "failed");
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("Spritebox2D example", world.root(), 80, 80);
    entity.set_size_x(200);
    entity.set_size_y(80);
    auto component = entity.add_component(core().spritebox_2d());
    component.set("alpha_threshold", 32);
    auto sprite = entity.add_component(core().sprite_2d());
    sprite.set_image(assets().load_image("assets/sprite.png"));
    neo::print(component.compute_spritebox() ? "computed" : "failed");
}
```
:::

## Reference

`core.Spritebox2D` builds a cached geometric cover of opaque pixels from a
`Sprite2D`, `Image2D`, or `NineSliceSprite2D` on the same entity.

**Shared API contract (Luau type notation):**

```luau
export type Spritebox2D = ComponentInstance & {
    computed: boolean,
    alpha_threshold: number,
    rect_count: number,
    bounds_x: number,
    bounds_y: number,
    bounds_w: number,
    bounds_h: number,
    ComputeSpritebox: (self: Spritebox2D) -> boolean,
    computeSpritebox: (self: Spritebox2D) -> boolean,
    IsInside: (self: Spritebox2D, x: number, y: number) -> boolean,
    isInside: (self: Spritebox2D, x: number, y: number) -> boolean,
    IsIntersecting: (self: Spritebox2D, other: Entity | Spritebox2D) -> boolean,
    isIntersecting: (self: Spritebox2D, other: Entity | Spritebox2D) -> boolean,
}
```

Defaults: not computed, threshold `0`, zero rectangles and bounds.

| Canonical method | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `spritebox:ComputeSpritebox()` (`computeSpritebox` alias) | None. | `true` after a successful scan. | Reads the supported sibling image/source rectangle, clamps threshold to `0..255`, scans alpha, and merges opaque pixels into normalized rectangles. It raises when detached, no supported source component/live image exists, or pixels cannot be read. An all-transparent image is still a successful empty result (`true`, `computed = true`, `rect_count = 0`). Replaces the previous cache atomically enough for later queries. |
| `spritebox:IsInside(x, y)` (`isInside` alias) | World-space point. | `boolean`. | Tests cached opaque rectangles after current entity hierarchy size/scale/rotation. Returns false when not successfully computed or when the cache is empty. Boundary handling follows polygon containment and can differ at floating-point edges. |
| `spritebox:IsIntersecting(other)` (`isIntersecting` alias) | Another `Spritebox2D` or entity containing one. | `boolean`. | Uses an AABB broad phase then SAT on both cached rectangle sets at their live transforms. Missing/uncomputed/empty other masks return false; malformed targets raise or fail lookup. A nonempty computed mask can intersect itself; exclude self-pairs when testing collisions between distinct entities. |

Recompute after changing the image pixels, source rectangle, alpha threshold,
nine-slice settings, or destination size when exact nine-slice shape matters.
This is a gameplay query shape: it is not used by `transform.raycast`,
`doTheyOverlap`, or Rigidbody physics.

See [Core Components](core.md#core-components) for component attachment and shared fields.

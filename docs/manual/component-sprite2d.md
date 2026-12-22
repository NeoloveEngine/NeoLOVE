<!-- page: component-sprite2d | Sprite2D -->
# Sprite2D

Draw an image or cropped region over the entity’s 2D bounds.

Place a PNG named `assets/sprite.png` in the project.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("Sprite2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
local component = entity:AddComponent(core.Sprite2D)
component.image = assets.loadImage("assets/sprite.png")
```

== Python

```python
from neolove import core, ecs, assets

entity = ecs.newEntity("Sprite2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
component = entity.AddComponent(core.Sprite2D)
component.image = assets.loadImage("assets/sprite.png")
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("Sprite2D example", game.Ecs.Root, 80, 80);
        entity.SizeX = 200;
        entity.SizeY = 80;
        var component = entity.AddComponent(game.Core.Sprite2D);
        component.Image = game.Assets.LoadImage("assets/sprite.png");
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("Sprite2D example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.Sprite2D);
component.image = assets.loadImage("assets/sprite.png");
```

== TypeScript

```typescript
const entity = ecs.newEntity("Sprite2D example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.Sprite2D);
component.image = assets.loadImage("assets/sprite.png");
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("Sprite2D example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(200.0)?;
    entity.set_size_y(80.0)?;
    let component = entity.add_component(&core()?.sprite_2d()?)?;
    component.set("image", assets()?.load_image("assets/sprite.png")?)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "Sprite2D example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 200);
    neo_api_entity_set_size_y(entity, 80);
    NeoApiSprite2D component = neo_api_entity_add_sprite_2d(entity);
    neo_set(component.raw, "image", neo_api_assets_module_load_image(neo_api_assets(), "assets/sprite.png").raw);
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("Sprite2D example", world.root(), 80, 80);
    entity.set_size_x(200);
    entity.set_size_y(80);
    auto component = entity.add_component(core().sprite_2d());
    component.set("image", assets().load_image("assets/sprite.png"));
}
```
:::

## Behavior

The optional `filter` field is `"inherit"`, `"nearest"`, `"linear"` or `"smooth"`. See [source-rectangle convention](image-components.md#source-rectangle-convention).

## Reference

**Shared API contract (Luau type notation):**

```luau
export type Sprite2D = BaseDrawableComponent & {
    image: ImageHandle?,
    source_x: number?, source_y: number?,
    source_w: number?, source_h: number?,
    source_width: number?, source_height: number?,
    sourceX: number?, sourceY: number?,
    sourceW: number?, sourceH: number?,
    sourceWidth: number?, sourceHeight: number?,
}
export type Image2D = Sprite2D
```

Both scale an image/source rectangle to the entity bounds. They are separate
prototype tags with identical rendering behavior. Defaults: no image, opaque
white tint, visible, no shader/source rectangle.

See [Core Components](core.md#core-components) for component attachment and shared fields.

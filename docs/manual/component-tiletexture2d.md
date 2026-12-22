<!-- page: component-tiletexture2d | TileTexture2D -->
# TileTexture2D

Repeat an image across the entity’s rectangle at a specified tile size.

Place a seamless PNG at `assets/sprite.png`.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("TileTexture2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
local component = entity:AddComponent(core.TileTexture2D)
component.image = assets.loadImage("assets/sprite.png")
component.tile_width = 32
component.tile_height = 32
```

== Python

```python
from neolove import core, ecs, assets

entity = ecs.newEntity("TileTexture2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
component = entity.AddComponent(core.TileTexture2D)
component.image = assets.loadImage("assets/sprite.png")
component.tile_width = 32
component.tile_height = 32
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("TileTexture2D example", game.Ecs.Root, 80, 80);
        entity.SizeX = 200;
        entity.SizeY = 80;
        var component = entity.AddComponent(game.Core.TileTexture2D);
        component.Image = game.Assets.LoadImage("assets/sprite.png");
        component.TileWidth = 32;
        component.TileHeight = 32;
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("TileTexture2D example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.TileTexture2D);
component.image = assets.loadImage("assets/sprite.png");
component.tile_width = 32;
component.tile_height = 32;
```

== TypeScript

```typescript
const entity = ecs.newEntity("TileTexture2D example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.TileTexture2D);
component.image = assets.loadImage("assets/sprite.png");
component.tile_width = 32;
component.tile_height = 32;
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("TileTexture2D example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(200.0)?;
    entity.set_size_y(80.0)?;
    let component = entity.add_component(&core()?.tile_texture_2d()?)?;
    component.set("image", assets()?.load_image("assets/sprite.png")?)?;
    component.set("tile_width", 32.0)?;
    component.set("tile_height", 32.0)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "TileTexture2D example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 200);
    neo_api_entity_set_size_y(entity, 80);
    NeoApiTileTexture2D component = neo_api_entity_add_tile_texture_2d(entity);
    neo_set(component.raw, "image", neo_api_assets_module_load_image(neo_api_assets(), "assets/sprite.png").raw);
    neo_set(component.raw, "tile_width", neo_number(32));
    neo_set(component.raw, "tile_height", neo_number(32));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("TileTexture2D example", world.root(), 80, 80);
    entity.set_size_x(200);
    entity.set_size_y(80);
    auto component = entity.add_component(core().tile_texture_2d());
    component.set("image", assets().load_image("assets/sprite.png"));
    component.set("tile_width", 32);
    component.set("tile_height", 32);
}
```
:::

## Reference

**Shared API contract (Luau type notation):**

```luau
export type TileTexture2D = BaseDrawableComponent & {
    image: ImageHandle?,
    tile_width: number,
    tile_height: number,
    offset_x: number,
    offset_y: number,
}
```

Repeats the whole image across entity bounds. Width/height `0` use source image
dimensions; defaults are zero. Tile size and offset scale with the entity. The
phase is anchored to the parent world position when parented, allowing sibling
tiles to align. Partial edge tiles use clipped source rectangles. Iteration is
culled in layer-local space, including rotation.

See [Core Components](core.md#core-components) for component attachment and shared fields.

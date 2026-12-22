<!-- page: component-nineslicesprite2d | NineSliceSprite2D -->
# NineSliceSprite2D

Stretch the centre and edges of a sprite while preserving its corner sizes.

Place an image at `assets/sprite.png` with borders at least 8 pixels wide.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("NineSliceSprite2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
local component = entity:AddComponent(core.NineSliceSprite2D)
component.image = assets.loadImage("assets/sprite.png")
component.slice_left = 8
component.slice_right = 8
component.slice_top = 8
component.slice_bottom = 8
```

== Python

```python
from neolove import core, ecs, assets

entity = ecs.newEntity("NineSliceSprite2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
component = entity.AddComponent(core.NineSliceSprite2D)
component.image = assets.loadImage("assets/sprite.png")
component.slice_left = 8
component.slice_right = 8
component.slice_top = 8
component.slice_bottom = 8
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("NineSliceSprite2D example", game.Ecs.Root, 80, 80);
        entity.SizeX = 200;
        entity.SizeY = 80;
        var component = entity.AddComponent(game.Core.NineSliceSprite2D);
        component.Image = game.Assets.LoadImage("assets/sprite.png");
        component.SliceLeft = 8;
        component.SliceRight = 8;
        component.SliceTop = 8;
        component.SliceBottom = 8;
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("NineSliceSprite2D example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.NineSliceSprite2D);
component.image = assets.loadImage("assets/sprite.png");
component.slice_left = 8;
component.slice_right = 8;
component.slice_top = 8;
component.slice_bottom = 8;
```

== TypeScript

```typescript
const entity = ecs.newEntity("NineSliceSprite2D example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.NineSliceSprite2D);
component.image = assets.loadImage("assets/sprite.png");
component.slice_left = 8;
component.slice_right = 8;
component.slice_top = 8;
component.slice_bottom = 8;
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("NineSliceSprite2D example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(200.0)?;
    entity.set_size_y(80.0)?;
    let component = entity.add_component(&core()?.nine_slice_sprite_2d()?)?;
    component.set("image", assets()?.load_image("assets/sprite.png")?)?;
    component.set("slice_left", 8.0)?;
    component.set("slice_right", 8.0)?;
    component.set("slice_top", 8.0)?;
    component.set("slice_bottom", 8.0)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "NineSliceSprite2D example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 200);
    neo_api_entity_set_size_y(entity, 80);
    NeoApiNineSliceSprite2D component = neo_api_entity_add_nine_slice_sprite_2d(entity);
    neo_set(component.raw, "image", neo_api_assets_module_load_image(neo_api_assets(), "assets/sprite.png").raw);
    neo_set(component.raw, "slice_left", neo_number(8));
    neo_set(component.raw, "slice_right", neo_number(8));
    neo_set(component.raw, "slice_top", neo_number(8));
    neo_set(component.raw, "slice_bottom", neo_number(8));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("NineSliceSprite2D example", world.root(), 80, 80);
    entity.set_size_x(200);
    entity.set_size_y(80);
    auto component = entity.add_component(core().nine_slice_sprite_2d());
    component.set("image", assets().load_image("assets/sprite.png"));
    component.set("slice_left", 8);
    component.set("slice_right", 8);
    component.set("slice_top", 8);
    component.set("slice_bottom", 8);
}
```
:::

## Reference

**Shared API contract (Luau type notation):**

```luau
export type NineSliceSprite2D = BaseDrawableComponent & {
    image: ImageHandle?,
    source_x: number?, source_y: number?,
    source_w: number?, source_h: number?,
    source_width: number?, source_height: number?,
    sourceX: number?, sourceY: number?,
    sourceW: number?, sourceH: number?,
    sourceWidth: number?, sourceHeight: number?,
    slice_left: number,
    slice_right: number,
    slice_top: number,
    slice_bottom: number,
    sliceLeft: number?,
    sliceRight: number?,
    sliceTop: number?,
    sliceBottom: number?,
}
```

The four slice values are source-pixel edge widths. Corners remain fixed, edges
stretch along one axis, and the center stretches in both. When destination
bounds are too small, edge sizes scale down proportionally. All-zero slices
draw a normal sprite. Snake case is canonical with camel fallback.
`core["9SliceSprite2D"]` references the same prototype; dot syntax cannot start
an identifier with a digit.

See [Core Components](core.md#core-components) for component attachment and shared fields.

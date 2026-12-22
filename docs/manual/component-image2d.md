<!-- page: component-image2d | Image2D -->
# Image2D

Draw an image with the same field contract as Sprite2D and a distinct component tag.

Place a PNG named `assets/sprite.png` in the project.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("Image2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
local component = entity:AddComponent(core.Image2D)
component.image = assets.loadImage("assets/sprite.png")
```

== Python

```python
from neolove import core, ecs, assets

entity = ecs.newEntity("Image2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
component = entity.AddComponent(core.Image2D)
component.image = assets.loadImage("assets/sprite.png")
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("Image2D example", game.Ecs.Root, 80, 80);
        entity.SizeX = 200;
        entity.SizeY = 80;
        var component = entity.AddComponent(game.Core.Image2D);
        component.Image = game.Assets.LoadImage("assets/sprite.png");
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("Image2D example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.Image2D);
component.image = assets.loadImage("assets/sprite.png");
```

== TypeScript

```typescript
const entity = ecs.newEntity("Image2D example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.Image2D);
component.image = assets.loadImage("assets/sprite.png");
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("Image2D example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(200.0)?;
    entity.set_size_y(80.0)?;
    let component = entity.add_component(&core()?.image_2d()?)?;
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
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "Image2D example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 200);
    neo_api_entity_set_size_y(entity, 80);
    NeoApiSprite2D component = neo_api_entity_add_image_2d(entity);
    neo_set(component.raw, "image", neo_api_assets_module_load_image(neo_api_assets(), "assets/sprite.png").raw);
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("Image2D example", world.root(), 80, 80);
    entity.set_size_x(200);
    entity.set_size_y(80);
    auto component = entity.add_component(core().image_2d());
    component.set("image", assets().load_image("assets/sprite.png"));
}
```
:::

## Behavior

See [Sprite2D](component-sprite2d.md) for all fields, source rectangles, filtering, defaults and rendering edge cases.

See [Core Components](core.md#core-components) for component attachment and shared fields.

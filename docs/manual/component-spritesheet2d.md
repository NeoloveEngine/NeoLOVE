<!-- page: component-spritesheet2d | SpriteSheet2D -->
# SpriteSheet2D

Draw and animate frames from a regular image atlas.

Place an atlas with 32 × 32 pixel frames at `assets/sprite.png`.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("SpriteSheet2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
local component = entity:AddComponent(core.SpriteSheet2D)
component.image = assets.loadImage("assets/sprite.png")
component.frame_width = 32
component.frame_height = 32
component.fps = 8
```

== Python

```python
from neolove import core, ecs, assets

entity = ecs.newEntity("SpriteSheet2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
component = entity.AddComponent(core.SpriteSheet2D)
component.image = assets.loadImage("assets/sprite.png")
component.frame_width = 32
component.frame_height = 32
component.fps = 8
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("SpriteSheet2D example", game.Ecs.Root, 80, 80);
        entity.SizeX = 200;
        entity.SizeY = 80;
        var component = entity.AddComponent(game.Core.SpriteSheet2D);
        component.Image = game.Assets.LoadImage("assets/sprite.png");
        component.FrameWidth = 32;
        component.FrameHeight = 32;
        component.Fps = 8;
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("SpriteSheet2D example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.SpriteSheet2D);
component.image = assets.loadImage("assets/sprite.png");
component.frame_width = 32;
component.frame_height = 32;
component.fps = 8;
```

== TypeScript

```typescript
const entity = ecs.newEntity("SpriteSheet2D example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.SpriteSheet2D);
component.image = assets.loadImage("assets/sprite.png");
component.frame_width = 32;
component.frame_height = 32;
component.fps = 8;
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("SpriteSheet2D example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(200.0)?;
    entity.set_size_y(80.0)?;
    let component = entity.add_component(&core()?.sprite_sheet_2d()?)?;
    component.set("image", assets()?.load_image("assets/sprite.png")?)?;
    component.set("frame_width", 32.0)?;
    component.set("frame_height", 32.0)?;
    component.set("fps", 8.0)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "SpriteSheet2D example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 200);
    neo_api_entity_set_size_y(entity, 80);
    NeoApiSpriteSheet2D component = neo_api_entity_add_sprite_sheet_2d(entity);
    neo_set(component.raw, "image", neo_api_assets_module_load_image(neo_api_assets(), "assets/sprite.png").raw);
    neo_set(component.raw, "frame_width", neo_number(32));
    neo_set(component.raw, "frame_height", neo_number(32));
    neo_set(component.raw, "fps", neo_number(8));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("SpriteSheet2D example", world.root(), 80, 80);
    entity.set_size_x(200);
    entity.set_size_y(80);
    auto component = entity.add_component(core().sprite_sheet_2d());
    component.set("image", assets().load_image("assets/sprite.png"));
    component.set("frame_width", 32);
    component.set("frame_height", 32);
    component.set("fps", 8);
}
```
:::

## Reference

**Shared API contract (Luau type notation):**

```luau
export type SpriteSheet2D = BaseDrawableComponent & {
    image: ImageHandle?,
    frame_width: number,
    frame_height: number,
    columns: number,
    frame_count: number,
    spacing: number,
    margin: number,
    frame: number,
    fps: number,
    playing: boolean,
    looping: boolean,
    play: (self: SpriteSheet2D) -> (),
    Play: (self: SpriteSheet2D) -> (),
    pause: (self: SpriteSheet2D) -> (),
    Pause: (self: SpriteSheet2D) -> (),
    stop: (self: SpriteSheet2D) -> (),
    Stop: (self: SpriteSheet2D) -> (),
    setFrame: (self: SpriteSheet2D, frame: number) -> (),
    set_frame: (self: SpriteSheet2D, frame: number) -> (),
}
```

Defaults: frame `32x32`, columns/frame count `0` (auto-derived), spacing/margin
`0`, frame `0`, 12 FPS, playing and looping. Frames are zero-based and clipped
to available atlas cells. `columns = 0` derives from image width;
`frame_count <= 0` derives the whole atlas. Positive margin surrounds the
atlas; spacing separates cells.

| Canonical method | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `sheet:play()` (`Play` alias) | None. | `()` | Sets `playing = true` and resumes from the current frame/accumulated time. With no valid image/cells there is nothing to advance, but desired state remains. |
| `sheet:pause()` (`Pause` alias) | None. | `()` | Sets `playing = false` while retaining frame and accumulated fractional-frame time. |
| `sheet:stop()` (`Stop` alias) | None. | `()` | Pauses, resets frame to zero, and clears accumulated time. Safe before an image is assigned. |
| `sheet:setFrame(frame)` (`set_frame` alias) | Desired zero-based whole-number frame. | `()` | Accepts an integer and clamps negative input to zero and resets accumulated time. Effective rendering also clamps to the available/declared atlas range. Setting the final frame does not itself toggle `playing`. |

Non-looping playback stops on the last valid frame. Zero/non-positive FPS does
not produce forward automatic advancement.

See [Core Components](core.md#core-components) for component attachment and shared fields.

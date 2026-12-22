<!-- page: component-viewport2d | Viewport2D -->
# Viewport2D

Display an independent 2D scene inside the owning entity’s rectangle.

Save a 2D scene at `levels/minigame.neoscene` before running the example.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("Viewport2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
local component = entity:AddComponent(core.Viewport2D)
component.scene = "levels/minigame.neoscene"
component.input_enabled = true
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("Viewport2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
component = entity.AddComponent(core.Viewport2D)
component.scene = "levels/minigame.neoscene"
component.input_enabled = True
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("Viewport2D example", game.Ecs.Root, 80, 80);
        entity.SizeX = 200;
        entity.SizeY = 80;
        var component = entity.AddComponent(game.Core.Viewport2D);
        component.Scene = "levels/minigame.neoscene";
        component.InputEnabled = true;
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("Viewport2D example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.Viewport2D);
component.scene = "levels/minigame.neoscene";
component.input_enabled = true;
```

== TypeScript

```typescript
const entity = ecs.newEntity("Viewport2D example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.Viewport2D);
component.scene = "levels/minigame.neoscene";
component.input_enabled = true;
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("Viewport2D example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(200.0)?;
    entity.set_size_y(80.0)?;
    let component = entity.add_component(&core()?.viewport_2d()?)?;
    component.set("scene", "levels/minigame.neoscene")?;
    component.set("input_enabled", true)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "Viewport2D example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 200);
    neo_api_entity_set_size_y(entity, 80);
    NeoApiViewport2D component = neo_api_entity_add_viewport_2d(entity);
    neo_set(component.raw, "scene", neo_string("levels/minigame.neoscene"));
    neo_set(component.raw, "input_enabled", neo_bool(true));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("Viewport2D example", world.root(), 80, 80);
    entity.set_size_x(200);
    entity.set_size_y(80);
    auto component = entity.add_component(core().viewport_2d());
    component.set("scene", "levels/minigame.neoscene");
    component.set("input_enabled", true);
}
```
:::

## Reference

The component owns an isolated scene runtime: entities, scripts, cameras, physics, and input do not replace the host scene. It loads the `.neoscene` directly, without running the project's `main.luau` again. Scene assets and scripts resolve against the same project root. The child uses the project's data directory; it is not a security sandbox. Rendering uses an offscreen software target and works when the host game uses either 2D or 3D rendering.

The scene image fits the entity's rectangle, follows its transform, and clips at the image edges. Render resolution is independent of display size, clamped to 1–2048 pixels per dimension. Each active viewport has its own runtime and render cost. Changing `scene` replaces the child runtime; setting it to an empty string unloads it. Recursive nesting is limited to eight levels.

| Property | Type | Default | Behavior |
| --- | --- | --- | --- |
| `scene` | `string` | empty | Project-relative scene path. Empty unloads the child. |
| `resolution_x/y` | `number` | 320, 180 | Offscreen pixels per dimension. |
| `filter` | `"inherit" \| "nearest" \| "linear" \| "smooth"` | `nearest` | Texture sampling for the displayed scene. |
| `visible` | `boolean` | `true` | When false, stop drawing and updating the child. |
| `paused` | `boolean` | `false` | Keep the last rendered image; initialize/render once if needed. |
| `input_enabled` | `boolean` | `false` | Enable forwarding of host input. |
| `mouse_input` | `boolean` | `true` | Forward buttons and wheel while the pointer is inside; coordinates account for camera, rotation, and resolution. |
| `keyboard_input` | `boolean` | `true` | Forward keyboard and text while focused. |
| `focus_on_click` | `boolean` | `true` | Clicking inside focuses the viewport; clicking outside clears focus. |
| `focused` | `boolean` | `false` | Script-controlled focus when `focus_on_click` is false. |

## Edge cases

Leaving the viewport or disabling forwarding releases held child inputs. Input forwarding does not consume host input; overlapping enabled viewports can receive the same input. Use `input_enabled` and `focused` to control modal or overlapping interfaces. The scene starts with its own app defaults; configure its background and other app settings in its scene scripts.

`scene` defaults to an empty string. `resolution_x` and `resolution_y` default to 320 and 180; `filter` defaults to `nearest`. Resolutions must be finite; fractional values are rounded after clamping. A missing or invalid scene path raises a loading error on the next visible update. A hidden viewport defers loading until visible.

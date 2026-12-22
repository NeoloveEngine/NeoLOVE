<!-- page: component-slider | Slider -->
# Slider

Let the player select a numerical value within a configurable range.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("Slider example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
local component = entity:AddComponent(core.Slider)
component.value = 0.5
component.onChanged = function(e, c, value)
    print(value)
end
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("Slider example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
component = entity.AddComponent(core.Slider)
component.value = 0.5
component.onChanged = lambda e, c, value: print(value)
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("Slider example", game.Ecs.Root, 80, 80);
        entity.SizeX = 200;
        entity.SizeY = 80;
        var component = entity.AddComponent(game.Core.Slider);
        component.Value = 0.5;
        component.OnChanged = (e, c, value) => game.Print(value);
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("Slider example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.Slider);
component.value = 0.5;
component.onChanged = (e, c, value) => print(value);
```

== TypeScript

```typescript
const entity = ecs.newEntity("Slider example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.Slider);
component.value = 0.5;
component.onChanged = (e, c, value) => print(value);
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("Slider example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(200.0)?;
    entity.set_size_y(80.0)?;
    let component = entity.add_component(&core()?.slider()?)?;
    component.set("value", 0.5)?;
    component.set_on_changed(|_entity, _component, value| {
        neolove::print(value);
        Ok(())
    })?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"
#include <stdio.h>

static void slider_callback(NeoApiEntity entity, NeoApiSlider component, double value, void *user) {
    (void)entity; (void)component; (void)user;
    char message[64];
    snprintf(message, sizeof(message), "%g", value);
    neo_print(message);
}

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "Slider example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 200);
    neo_api_entity_set_size_y(entity, 80);
    NeoApiSlider component = neo_api_entity_add_slider(entity);
    neo_set(component.raw, "value", neo_number(0.5));
    neo_api_slider_set_on_changed(component,
        neo_api_slider_on_changed_callback_make(slider_callback, NULL));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("Slider example", world.root(), 80, 80);
    entity.set_size_x(200);
    entity.set_size_y(80);
    auto component = entity.add_component(core().slider());
    component.set("value", 0.5);
    component.set_on_changed([](Entity, Slider, double value) {
        neo::print(std::to_string(value));
    });
}
```
:::

## Reference

**Shared API contract (Luau type notation):**

```luau
export type Slider = BaseDrawableComponent & {
    enabled: boolean,
    hovered: boolean,
    dragging: boolean,
    min: number,
    max: number,
    value: number,
    fraction: number,
    step: number,
    orientation: "horizontal" | "vertical",
    track_thickness: number,
    thumb_size: number,
    thumb_corner_radius: number,
    corner_radius: number,
    border_width: number,
    background_color: Color4Value,
    hover_background_color: Color4Value,
    disabled_background_color: Color4Value,
    border_color: Color4Value,
    hover_border_color: Color4Value,
    disabled_border_color: Color4Value,
    fill_color: Color4Value,
    hover_fill_color: Color4Value,
    disabled_fill_color: Color4Value,
    thumb_color: Color4Value,
    hover_thumb_color: Color4Value,
    disabled_thumb_color: Color4Value,
    background_image: ImageHandle?,
    slice_left: number, slice_right: number, slice_top: number, slice_bottom: number,
    setValue: (self: Slider, value: number) -> (),
    SetValue: (self: Slider, value: number) -> (),
    onChanged: ((entity: Entity, component: Slider, value: number) -> ())?,
}
```

Defaults: enabled, range `0..100`, value/fraction `0`, continuous step `0`,
horizontal, track `6`, thumb `16`, thumb radius `8`, track radius `3`, and no
border/background image. Hover and disabled palettes exist for track, border,
fill, and thumb.

The engine clamps `value` between the lower and upper of `min`/`max`, so
reversed ranges work. Fraction follows the directed range and remains `0..1`.
Positive `step` snaps relative to `min`. Vertical sliders place maximum at the
top.

## `slider:setValue(value) -> ()` (`SetValue` alias)

`value` is the desired numeric value. The method snaps/clamps it against the
current directed range, writes `value`, and recomputes derived `fraction`; it
returns nothing and deliberately does **not** invoke `onChanged`. Equal min/max
produces a stable zero fraction. Non-finite values are rejected/normalized by
numeric validation rather than becoming a useful slider state.

Dragging invokes `onChanged(entity, component, value)` only when the numeric
value actually changes. The callback's returns are ignored; disabled sliders
do not drag or fire. Use the callback for user intent and call your own handler
after `setValue` if programmatic changes should have equivalent effects.

See [Core Components](core.md#core-components) for component attachment and shared fields.

## Focus and keyboard input

`focused` defaults to false. The `focus()` / `Focus()` and `blur()` / `Blur()`
methods request and release exclusive UI focus. Optional `onFocus(entity,
component)` and `onBlur(entity, component)` callbacks run when an update
observes a focus transition. Tab and Shift+Tab navigate widgets. With focus,
Left/Right changes a horizontal slider; Down/Up changes a vertical slider.
Home and End select min/max. Page Up/Down changes ten increments at a time.
The keyboard increment is the positive step, or 1% of range (minimum fallback
1 when that is effectively zero). Keyboard changes fire onChanged on actual
value changes.

<!-- page: component-button | Button -->
# Button

Draw a focusable button and receive press, release and click callbacks.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("Button example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
local component = entity:AddComponent(core.Button)
component.text = "Start game"
component.onClick = function(e, c)
    print("Clicked")
end
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("Button example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
component = entity.AddComponent(core.Button)
component.text = "Start game"
component.onClick = lambda e, c: print("Clicked")
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("Button example", game.Ecs.Root, 80, 80);
        entity.SizeX = 200;
        entity.SizeY = 80;
        var component = entity.AddComponent(game.Core.Button);
        component.Text = "Start game";
        component.OnClick = (e, c) => game.Print("Clicked");
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("Button example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.Button);
component.text = "Start game";
component.onClick = (e, c) => print("Clicked");
```

== TypeScript

```typescript
const entity = ecs.newEntity("Button example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.Button);
component.text = "Start game";
component.onClick = (e, c) => print("Clicked");
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("Button example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(200.0)?;
    entity.set_size_y(80.0)?;
    let component = entity.add_component(&core()?.button()?)?;
    component.set("text", "Start game")?;
    component.set_on_click(|_entity, _component| {
        neolove::print("Clicked");
        Ok(())
    })?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

static void button_callback(NeoApiEntity entity, NeoApiButton component, void *user) {
    (void)entity; (void)component; (void)user;
    neo_print("Clicked");
}

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "Button example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 200);
    neo_api_entity_set_size_y(entity, 80);
    NeoApiButton component = neo_api_entity_add_button(entity);
    neo_set(component.raw, "text", neo_string("Start game"));
    neo_api_button_set_on_click(component,
        neo_api_button_on_click_callback_make(button_callback, NULL));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("Button example", world.root(), 80, 80);
    entity.set_size_x(200);
    entity.set_size_y(80);
    auto component = entity.add_component(core().button());
    component.set("text", "Start game");
    component.set_on_click([](Entity, Button) {
        neo::print("Clicked");
    });
}
```
:::

## Reference

**Shared API contract (Luau type notation):**

```luau
export type Button = BaseDrawableComponent & UiTextStyle & {
    text: string,
    enabled: boolean,
    hovered: boolean,
    pressed: boolean,
    background_color: Color4Value,
    hover_background_color: Color4Value,
    pressed_background_color: Color4Value,
    disabled_background_color: Color4Value,
    border_color: Color4Value,
    hover_border_color: Color4Value,
    pressed_border_color: Color4Value,
    disabled_border_color: Color4Value,
    text_color: Color4Value,
    hover_text_color: Color4Value,
    pressed_text_color: Color4Value,
    disabled_text_color: Color4Value,
    border_width: number,
    corner_radius: number,
    background_image: ImageHandle?,
    icon_image: ImageHandle?,
    icon_color: Color4Value,
    icon_size: number,
    icon_gap: number,
    icon_side: "left" | "right",
    slice_left: number, slice_right: number, slice_top: number, slice_bottom: number,
    onClick: ((entity: Entity, component: Button) -> ())?,
    onPress: ((entity: Entity, component: Button) -> ())?,
    onRelease: ((entity: Entity, component: Button) -> ())?,
    onHoverEnter: ((entity: Entity, component: Button) -> ())?,
    onHoverLeave: ((entity: Entity, component: Button) -> ())?,
}
```

Defaults: text `Button`, enabled, scale `18`/minimum `10`, centered fit text,
padding `8` (`12` horizontal), borderless radius `2`, no images, icon size `0`,
gap `10`, icon left, and zero slices. Colors cover normal, hover, pressed, and
disabled background/border/text states. `hovered` and `pressed` are derived.

Pressing inside calls `onPress`. Releasing a previously pressed button calls
`onRelease`, then `onClick` only if still hovered. Hover transitions call the
corresponding callbacks. Disabled buttons clear pressed state and do not emit.

Each optional callback receives `(entity, component)` and its return values are
ignored. `onPress` runs on a primary press inside; `onRelease` runs when that
captured press is released even if the pointer moved outside; `onClick` then
runs only if the release is still inside. `onHoverEnter`/`onHoverLeave` run once
per derived hover transition. Assigning `nil` disables a callback. Callback
errors are reported during the UI update and can prevent later callbacks in
that same interaction.

See [Core Components](core.md#core-components) for component attachment and shared fields.

## Focus and keyboard input

`focused` defaults to false and reports exclusive UI focus. `focus()` / `Focus()`
requests focus when enabled; `blur()` / `Blur()` releases it. The optional
`onFocus(entity, component)` and `onBlur(entity, component)` callbacks run when
an update observes a focus transition. Tab and Shift+Tab navigate widgets.
Enter or Space activates the focused button, calling press, release and click
in that order during one update. See [shared text style](text.md#shared-text-style)
for layout fields.

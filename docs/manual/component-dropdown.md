<!-- page: component-dropdown | Dropdown -->
# Dropdown

Choose one item from a pop-up list of options.

The list will show three choices.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("Dropdown example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
local component = entity:AddComponent(core.Dropdown)
component.options = {"Easy", "Normal", "Hard"}
component.selected_index = 1
component.onChanged = function(e, c, index, value)
    print(value)
end
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("Dropdown example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
component = entity.AddComponent(core.Dropdown)
component.options = ["Easy", "Normal", "Hard"]
component.selected_index = 1
component.onChanged = lambda e, c, index, value: print(value)
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("Dropdown example", game.Ecs.Root, 80, 80);
        entity.SizeX = 200;
        entity.SizeY = 80;
        var component = entity.AddComponent(game.Core.Dropdown);
        component.Options = new object[] {"Easy", "Normal", "Hard"};
        component.SelectedIndex = 1;
        component.OnChanged = (e, c, index, value) => game.Print(value);
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("Dropdown example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.Dropdown);
component.options = ["Easy", "Normal", "Hard"];
component.selected_index = 1;
component.onChanged = (e, c, index, value) => print(value);
```

== TypeScript

```typescript
const entity = ecs.newEntity("Dropdown example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.Dropdown);
component.options = ["Easy", "Normal", "Hard"];
component.selected_index = 1;
component.onChanged = (e, c, index, value) => print(value);
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("Dropdown example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(200.0)?;
    entity.set_size_y(80.0)?;
    let component = entity.add_component(&core()?.dropdown()?)?;
    component.set("options", neolove::Value::Array(vec!["Easy".into(), "Normal".into(), "Hard".into()]))?;
    component.set("selected_index", 1.0)?;
    component.set_on_changed(|_entity, _component, _index, value| {
        neolove::print(value);
        Ok(())
    })?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

static void dropdown_callback(NeoApiEntity entity, NeoApiDropdown component, double index, const char *value, void *user) {
    (void)entity; (void)component; (void)user; (void)index;
    neo_print(value);
}

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "Dropdown example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 200);
    neo_api_entity_set_size_y(entity, 80);
    NeoApiDropdown component = neo_api_entity_add_dropdown(entity);
    NeoValue options[] = {neo_string("Easy"), neo_string("Normal"), neo_string("Hard")};
    neo_set(component.raw, "options", neo_array(options, 3));
    neo_set(component.raw, "selected_index", neo_number(1));
    neo_api_dropdown_set_on_changed(component,
        neo_api_dropdown_on_changed_callback_make(dropdown_callback, NULL));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("Dropdown example", world.root(), 80, 80);
    entity.set_size_x(200);
    entity.set_size_y(80);
    auto component = entity.add_component(core().dropdown());
    component.set("options", neo::Value::array({"Easy", "Normal", "Hard"}));
    component.set("selected_index", 1);
    component.set_on_changed([](Entity, Dropdown, double, std::string value) {
        neo::print(value);
    });
}
```
:::

## Reference

**Shared API contract (Luau type notation):**

```luau
export type DropdownOption = string | `number` | boolean | {
    text: (string | `number` | boolean)?,
    label: (string | `number` | boolean)?,
    name: (string | `number` | boolean)?,
    value: (string | `number` | boolean)?,
    id: (string | `number` | boolean)?,
    image: ImageHandle?,
    icon: ImageHandle?,
    image_color: Color4Value?,
    icon_color: Color4Value?,
    image_source_x: number?, image_source_y: number?,
    image_source_w: number?, image_source_h: number?,
    image_source_width: number?, image_source_height: number?,
    image_sourceX: number?, image_sourceY: number?,
    image_sourceW: number?, image_sourceH: number?,
    image_sourceWidth: number?, image_sourceHeight: number?,
    icon_source_x: number?, icon_source_y: number?,
    icon_source_w: number?, icon_source_h: number?,
    icon_source_width: number?, icon_source_height: number?,
    icon_sourceX: number?, icon_sourceY: number?,
    icon_sourceW: number?, icon_sourceH: number?,
    icon_sourceWidth: number?, icon_sourceHeight: number?,
    [string]: any,
}

export type Dropdown = BaseDrawableComponent & UiTextStyle & {
    enabled: boolean,
    open: boolean,
    hovered: boolean,
    hover_index: number,
    selected_index: number,
    selected_text: string,
    selected_value: string,
    scroll_index: number,
    wheel_scroll_accumulator: number,
    placeholder: string,
    options: { DropdownOption },
    item_height: number,
    item_corner_radius: number,
    item_icon_size: number,
    item_icon_gap: number,
    menu_gap: number,
    max_visible_items: number,
    open_upwards: boolean,
    background_color: Color4Value,
    hover_background_color: Color4Value,
    open_background_color: Color4Value,
    disabled_background_color: Color4Value,
    border_color: Color4Value,
    hover_border_color: Color4Value,
    open_border_color: Color4Value,
    disabled_border_color: Color4Value,
    text_color: Color4Value,
    disabled_text_color: Color4Value,
    menu_background_color: Color4Value,
    menu_border_color: Color4Value,
    item_background_color: Color4Value,
    item_hover_background_color: Color4Value,
    item_selected_background_color: Color4Value,
    item_text_color: Color4Value,
    item_hover_text_color: Color4Value,
    item_selected_text_color: Color4Value,
    border_width: number,
    corner_radius: number,
    background_image: ImageHandle?,
    icon_image: ImageHandle?,
    icon_color: Color4Value,
    icon_size: number,
    icon_gap: number,
    icon_side: "left" | "right",
    slice_left: number, slice_right: number, slice_top: number, slice_bottom: number,
    onChanged: ((entity: Entity, component: Dropdown, index: number, value: string) -> ())?,
}
```

## Options and selection

Primitive options are converted to text. For table options, display text uses
the first present value among `text`, `label`, `name`, and `value`. Stored value
uses `value`, then `id`, then text. Numbers and booleans become strings. Empty
items are skipped. `image`/`icon` are aliases; so are their tint fields.
Optional source rectangles use `image_source_x/y/w/h` or
`icon_source_x/y/w/h`, including `width`/`height` and camel-case spellings.

Indexes are 1-based, while `0` means no selection when the option list is
empty. With options present, the runtime clamps selection to a valid item.
`selected_text`, `selected_value`, `hover_index`, and `scroll_index` are updated
by the component. `wheel_scroll_accumulator` is engine-managed fractional wheel
state and starts at zero. Clicking a new item calls `onChanged` and closes the
menu.

## Defaults

The dropdown begins enabled/closed, placeholder `Select...`, item height `32`,
item radius `6`, automatic item icon sizing (`0`), icon gap `8`, menu gap `4`,
up to 8 visible items, and downward preference. Text is scale `18`, minimum
`12`, left/center, fit-width, padding `8`/horizontal `10`. Normal, hover, open,
disabled, menu, item hover, and selected colors are all independent.

Wheel scrolling changes the visible zero-based `scroll_index`. `open_upwards`
forces upward opening; otherwise the menu automatically flips when it would
overflow the bottom and space exists above.

`onChanged(entity, component, index, value)` receives a 1-based selected option
index and its normalized **string** value. Its return values are ignored. It
runs only for a user choice that changes selection, not when gameplay assigns
`selected_index`/`options`. Empty or disabled dropdowns do not emit. Callback
errors are reported during the UI update after selection state has changed.

See [Core Components](core.md#core-components) for component attachment and shared fields.

## Focus and keyboard input

`focused` defaults to false. `focus()` / `Focus()` requests exclusive focus
when enabled; `blur()` / `Blur()` releases it. The optional `onFocus(entity,
component)` and `onBlur(entity, component)` callbacks run when an update
observes a focus transition. Tab and Shift+Tab navigate widgets.
With focus, Enter or Space toggles the menu, Escape closes it, and arrow keys
cycle selection with wrapping and call onChanged; Home/End select the first/
last item without calling onChanged in the current implementation. Review
[shared text style](text.md#shared-text-style) for layout fields.

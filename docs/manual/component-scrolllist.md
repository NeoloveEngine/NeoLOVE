<!-- page: component-scrolllist | ScrollList -->
# ScrollList

Display a scrollable list of selectable rows with keyboard navigation and exclusive focus.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("ScrollList example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 150
local component = entity:AddComponent(core.ScrollList)
component.options = {"Easy", "Normal", "Hard"}
component.item_height = 28
component.onChanged = function(e, c, index, value)
    print(value)
end
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("ScrollList example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 150
component = entity.AddComponent(core.ScrollList)
component.options = ["Easy", "Normal", "Hard"]
component.item_height = 28
component.onChanged = lambda e, c, index, value: print(value)
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("ScrollList example", game.Ecs.Root, 80, 80);
        entity.SizeX = 200;
        entity.SizeY = 150;
        var component = entity.AddComponent(game.Core.ScrollList);
        component.Options = new object[] {"Easy", "Normal", "Hard"};
        component.ItemHeight = 28;
        component.OnChanged = (e, c, index, value) => game.Print(value);
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("ScrollList example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 150;
const component = entity.AddComponent(core.ScrollList);
component.options = ["Easy", "Normal", "Hard"];
component.item_height = 28;
component.onChanged = (e, c, index, value) => print(value);
```

== TypeScript

```typescript
const entity = ecs.newEntity("ScrollList example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 150;
const component = entity.AddComponent(core.ScrollList);
component.options = ["Easy", "Normal", "Hard"];
component.item_height = 28;
component.onChanged = (e, c, index, value) => print(value);
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("ScrollList example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(200.0)?;
    entity.set_size_y(150.0)?;
    let component = entity.add_component(&core()?.scroll_list()?)?;
    component.set("options", neolove::Value::Array(vec!["Easy".into(), "Normal".into(), "Hard".into()]))?;
    component.set("item_height", 28.0)?;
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

static void scrolllist_callback(NeoApiEntity entity, NeoApiScrollList component, double index, const char *value, void *user) {
    (void)entity; (void)component; (void)user; (void)index;
    neo_print(value);
}

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "ScrollList example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 200);
    neo_api_entity_set_size_y(entity, 150);
    NeoApiScrollList component = neo_api_entity_add_scroll_list(entity);
    NeoValue options[] = {neo_string("Easy"), neo_string("Normal"), neo_string("Hard")};
    neo_set(component.raw, "options", neo_array(options, 3));
    neo_set(component.raw, "item_height", neo_number(28));
    neo_api_scroll_list_set_on_changed(component,
        neo_api_scroll_list_on_changed_callback_make(scrolllist_callback, NULL));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("ScrollList example", world.root(), 80, 80);
    entity.set_size_x(200);
    entity.set_size_y(150);
    auto component = entity.add_component(core().scroll_list());
    component.set("options", neo::Value::array({"Easy", "Normal", "Hard"}));
    component.set("item_height", 28);
    component.set_on_changed([](Entity, ScrollList, double, std::string value) {
        neo::print(value);
    });
}
```
:::

The list displays three selectable rows.

## Fields

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `enabled`, `visible` | `boolean` | true | Input availability and rendering. |
| `options` | sequence | empty | Primitive values or option records. |
| `selected_index`, `hover_index` | `number` (whole) | 0 | One-based row index, zero means no selected/hovered row. |
| `selected_text`, `selected_value` | `string` | empty | Computed display text and value. |
| `scroll_index` | `number` (whole) | 0 | Number of rows skipped above the visible rows. |
| `hovered`, `focused`, `scrollbar_dragging` | `boolean` | false | Current input state. |
| `empty_text` | `string` | `"No items"` | Message shown when no valid items exist. |
| `item_height`, `item_spacing`, `item_corner_radius` | `number` | 32, 4, 6 | Row height, gap and corner radius in local pixels. |
| `item_icon_size`, `item_icon_gap` | `number` | 0, 8 | Icon size (0 uses available row height) and text gap. |
| `item_padding_x`, `item_padding_y` | `number` | 10, 6 | Insets within a row. |
| `show_scrollbar`, `scrollbar_width` | `boolean`, `number` | true, 8 | Scrollbar visual and width. |

Each option can be a string, number, Boolean or a record. Records choose display
text from `text`, `label`, `name`, then `value`. Values are converted to strings.
The selected value uses `value`, then `id`, then display text. Empty record
text and unsupported values are skipped. `image`/ `icon` specify a leading
image, `image_color`/ `icon_color` tint it, and their `*_source_x/y/w/h` fields
specify a source rectangle. Option indices refer to the filtered list.

### Appearance

Colors are RGBA values with channels from 0 to 255. Other text and panel fields
follow [shared text style](text.md#shared-text-style) and
[panel image fields](ui-components.md#panel-image-fields).

| Field | Default RGBA |
| --- | --- |
| `background_color` | 24, 29, 36, 245 |
| `hover_background_color` | 28, 34, 42, 250 |
| `focus_background_color` | 18, 24, 34, 255 |
| `disabled_background_color` | 34, 36, 40, 200 |
| `border_color` | 92, 106, 128, 255 |
| `hover_border_color` | 126, 146, 176, 255 |
| `focus_border_color` | 176, 214, 255, 255 |
| `disabled_border_color` | 74, 78, 88, 180 |
| `text_color`, `item_text_color` | 234, 239, 246, 255 |
| `empty_text_color` | 146, 156, 170, 220 |
| `disabled_text_color` | 164, 168, 176, 210 |
| `item_background_color` | 0, 0, 0, 0 |
| `item_hover_background_color` | 60, 78, 107, 235 |
| `item_selected_background_color` | 42, 58, 84, 245 |
| `item_hover_text_color`, `item_selected_text_color` | 255, 255, 255, 255 |
| `scrollbar_color` | 56, 64, 78, 180 |
| `scrollbar_thumb_color` | 176, 214, 255, 235 |

Text scale defaults to 18 with a minimum of 12, left/center alignment, fit-width
scaling, no wrapping, padding 8 (X and Y override to 10), line spacing 1 and
letter spacing 0. Border width 1, radius 8, no background image and zero
nine-slice borders.

## Methods and events

- `focus()` (alias `Focus`) requests exclusive UI focus.
- `blur()` (alias `Blur`) releases focus.
- `onChanged(entity, component, index, value)` fires for a new nonzero selection made by interactive input.
- `onFocus(entity, component)` and `onBlur(entity, component)` fire when focus changes during update.

Click a row to select it. With focus, Up/Down step one row, Page Up/Page Down step
by the visible capacity, Home selects the first row and End selects the last.
Tab and Shift+Tab move focus between widgets. Scroll with the wheel over the
body, or drag the scrollbar thumb; dragging captures the pointer until release.
The selected row is kept visible during each update.

## Edge cases

- A disabled list still renders but clears focus and ignores input.
- Invisible lists unregister their interactive region.
- Invalid row heights are clamped to at least 1, and spacing, inset and radius values clamp to non-negative values.
- Options without a valid record label are skipped. If the list shrinks or you assign an index above the row count, selection clamps to the new row count. A zero index means no selection. Invalid negative/non-numeric indices resolve to zero; the scroll offset is also bounded.
- On update, when selected_index is zero and valid options exist, the runtime populates selected_text and selected_value from the first row. Check selected_index for a real selection.
- Setting selected_index directly changes selection without firing the user-input onChanged callback.
- A viewport too small for one full row can display a clipped first row; an inner height of zero displays no rows.

See [Core Components](core.md#core-components) for component attachment and shared fields.

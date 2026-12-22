<!-- page: component-textinput | TextInput -->
# TextInput

Accept editable text, keyboard focus and input callbacks in a 2D interface.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("TextInput example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
local component = entity:AddComponent(core.TextInput)
component.text = "Player"
component.onChanged = function(e, c, value)
    print(value)
end
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("TextInput example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
component = entity.AddComponent(core.TextInput)
component.text = "Player"
component.onChanged = lambda e, c, value: print(value)
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("TextInput example", game.Ecs.Root, 80, 80);
        entity.SizeX = 200;
        entity.SizeY = 80;
        var component = entity.AddComponent(game.Core.TextInput);
        component.Text = "Player";
        component.OnChanged = (e, c, value) => game.Print(value);
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("TextInput example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.TextInput);
component.text = "Player";
component.onChanged = (e, c, value) => print(value);
```

== TypeScript

```typescript
const entity = ecs.newEntity("TextInput example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.TextInput);
component.text = "Player";
component.onChanged = (e, c, value) => print(value);
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("TextInput example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(200.0)?;
    entity.set_size_y(80.0)?;
    let component = entity.add_component(&core()?.text_input()?)?;
    component.set("text", "Player")?;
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

static void textinput_callback(NeoApiEntity entity, NeoApiTextInput component, const char *value, void *user) {
    (void)entity; (void)component; (void)user;
    neo_print(value);
}

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "TextInput example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 200);
    neo_api_entity_set_size_y(entity, 80);
    NeoApiTextInput component = neo_api_entity_add_text_input(entity);
    neo_set(component.raw, "text", neo_string("Player"));
    neo_api_text_input_set_on_changed(component,
        neo_api_text_input_on_changed_callback_make(textinput_callback, NULL));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("TextInput example", world.root(), 80, 80);
    entity.set_size_x(200);
    entity.set_size_y(80);
    auto component = entity.add_component(core().text_input());
    component.set("text", "Player");
    component.set_on_changed([](Entity, TextInput, std::string value) {
        neo::print(value);
    });
}
```
:::

## Reference

**Shared API contract (Luau type notation):**

```luau
export type TextInput = BaseDrawableComponent & UiTextStyle & {
    text: string,
    placeholder: string,
    enabled: boolean,
    locked: boolean,
    hovered: boolean,
    focused: boolean,
    password: boolean,
    max_length: number,
    submit_on_enter: boolean,
    clear_on_submit: boolean,
    blur_on_submit: boolean,
    cursor_index: number,
    view_start: number,
    cursor_blink: number,
    caret_width: number,
    text_color: Color4Value,
    placeholder_color: Color4Value,
    disabled_text_color: Color4Value,
    caret_color: Color4Value,
    background_color: Color4Value,
    hover_background_color: Color4Value,
    focus_background_color: Color4Value,
    disabled_background_color: Color4Value,
    border_color: Color4Value,
    hover_border_color: Color4Value,
    focus_border_color: Color4Value,
    disabled_border_color: Color4Value,
    border_width: number,
    corner_radius: number,
    background_image: ImageHandle?,
    icon_image: ImageHandle?,
    icon_color: Color4Value,
    icon_size: number,
    icon_gap: number,
    icon_side: "left" | "right",
    slice_left: number, slice_right: number, slice_top: number, slice_bottom: number,

    setBold: (self: TextInput, startIndex: number, endIndex: number) -> (),
    setItalic: (self: TextInput, startIndex: number, endIndex: number) -> (),
    setUnderline: (self: TextInput, startIndex: number, endIndex: number) -> (),
    setColor: (self: TextInput, startIndex: number, endIndex: number, color: Color4Value) -> (),
    setSize: (self: TextInput, startIndex: number, endIndex: number, scale: number) -> (),
    setFont: (self: TextInput, startIndex: number, endIndex: number, fontPath: string) -> (),
    setOffset: (self: TextInput, startIndex: number, endIndex: number, x: number, y: number) -> (),
    setPixelOffset: (self: TextInput, startIndex: number, endIndex: number, x: number, y: number) -> (),
    setCharacterOffset: (self: TextInput, charIndex: number, x: number, y: number) -> (),
    clearFormatting: (self: TextInput, startIndex: number?, endIndex: number?) -> (),
    clearAllFormatting: (self: TextInput) -> (),
    focus: (self: TextInput) -> (),
    Focus: (self: TextInput) -> (),
    blur: (self: TextInput) -> (),
    Blur: (self: TextInput) -> (),
    onChanged: ((entity: Entity, component: TextInput, text: string) -> ())?,
    onSubmit: ((entity: Entity, component: TextInput, text: string) -> ())?,
    onFocus: ((entity: Entity, component: TextInput) -> ())?,
    onBlur: ((entity: Entity, component: TextInput) -> ())?,
}
```

TextInput is a single-line editable widget. Defaults are empty text,
placeholder `"Type here"`, enabled/unlocked, unfocused, non-password, unlimited
length (`max_length = 0`), submit on Enter, no clear/blur on submit, cursor zero,
scale `18`, minimum `12`, left/center alignment, no fitting/wrap, and 2-pixel
caret. It uses the VS Code Dark+ colors shown by the field names.

`hovered`, `focused`, `cursor_index`, `view_start`, and `cursor_blink` are
engine-updated. Password mode masks display but retains real `text`. The same
rich formatting methods as TextBox are supported with identical parameters,
no return values, Unicode-scalar range semantics, and edge cases.

| Input-specific method | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `inputComponent:focus()` (`Focus` alias) | None. | `()` | Sets `focused` true only if `enabled` and not `locked`; otherwise explicitly leaves/sets it false. Focus transitions discovered by the next update invoke `onFocus`/`onBlur` and request/hide the platform keyboard as appropriate. |
| `inputComponent:blur()` (`Blur` alias) | None. | `()` | Sets `focused` false unconditionally. Repeated calls are safe; callback delivery follows the component update's transition observation. |

Callbacks return nothing meaningful. `onChanged(entity, component, text)` runs
after a user edit that changes the string; `onSubmit(entity, component, text)`
runs on enabled Enter submission before optional clear/blur behavior;
`onFocus(entity, component)` and `onBlur(entity, component)` report focus
transitions. Programmatically assigning `text` does not necessarily synthesize
a user `onChanged` event. Callback errors are reported by the runtime and can
interrupt the remainder of that UI update.

The generated declaration file uses these same callback signatures, including
the owning `entity` first and the component instance second.

See [Core Components](core.md#core-components) for component attachment and shared fields.

## Text styling

The input supports the common [text style fields](text.md#shared-text-style),
including `align_x/y`, `min_scale`, `text_scale`, `wrap`, `padding_x/y`,
`line_spacing`, `letter_spacing`, font and antialiasing.

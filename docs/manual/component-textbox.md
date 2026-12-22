<!-- page: component-textbox | TextBox -->
# TextBox

Render and format text without accepting editing input.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("TextBox example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
local component = entity:AddComponent(core.TextBox)
component.text = "Hello NeoLOVE"
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("TextBox example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
component = entity.AddComponent(core.TextBox)
component.text = "Hello NeoLOVE"
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("TextBox example", game.Ecs.Root, 80, 80);
        entity.SizeX = 200;
        entity.SizeY = 80;
        var component = entity.AddComponent(game.Core.TextBox);
        component.Text = "Hello NeoLOVE";
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("TextBox example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.TextBox);
component.text = "Hello NeoLOVE";
```

== TypeScript

```typescript
const entity = ecs.newEntity("TextBox example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.TextBox);
component.text = "Hello NeoLOVE";
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("TextBox example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(200.0)?;
    entity.set_size_y(80.0)?;
    let component = entity.add_component(&core()?.text_box()?)?;
    component.set("text", "Hello NeoLOVE")?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "TextBox example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 200);
    neo_api_entity_set_size_y(entity, 80);
    NeoApiTextBox component = neo_api_entity_add_text_box(entity);
    neo_set(component.raw, "text", neo_string("Hello NeoLOVE"));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("TextBox example", world.root(), 80, 80);
    entity.set_size_x(200);
    entity.set_size_y(80);
    auto component = entity.add_component(core().text_box());
    component.set("text", "Hello NeoLOVE");
}
```
:::

## Behavior

TextLabel and RudimentaryTextLabel have dedicated compatibility pages. See [shared text style](text.md#shared-text-style) for font selection, scaling, wrapping and formatting defaults.

## Reference

**Shared API contract (Luau type notation):**

```luau
export type TextBox = BaseDrawableComponent & UiTextStyle & {
    text: string,
    used_scale: number,
    size_mode: TextBoundsMode,
    scale_x: number,
    scale_y: number,
    dx: number,
    dy: number,
    line_count: number,
    setBold: (self: TextBox, startIndex: number, endIndex: number) -> (),
    setItalic: (self: TextBox, startIndex: number, endIndex: number) -> (),
    setUnderline: (self: TextBox, startIndex: number, endIndex: number) -> (),
    setColor: (self: TextBox, startIndex: number, endIndex: number, color: Color4Value) -> (),
    setSize: (self: TextBox, startIndex: number, endIndex: number, scale: number) -> (),
    setFont: (self: TextBox, startIndex: number, endIndex: number, fontPath: string) -> (),
    setOffset: (self: TextBox, startIndex: number, endIndex: number, x: number, y: number) -> (),
    setPixelOffset: (self: TextBox, startIndex: number, endIndex: number, x: number, y: number) -> (),
    setCharacterOffset: (self: TextBox, charIndex: number, x: number, y: number) -> (),
    clearFormatting: (self: TextBox, startIndex: number?, endIndex: number?) -> (),
    clearAllFormatting: (self: TextBox) -> (),
    getLetterCount: (self: TextBox) -> number,
    getLetterPosition: (self: TextBox, charIndex: number) -> (number?, number?),
    getLetterBounds: (self: TextBox, charIndex: number) -> (number?, number?, number?, number?),
    getClosestLetterIndex: (self: TextBox, x: number, y: number) -> number?,
    getClosestCharacterIndex: (self: TextBox, x: number, y: number) -> number?,
}
```

Defaults: text `"Text Box"`, scale/used scale `32`, minimum `1`, no fitting,
left/top alignment, no wrap, content size mode, zero padding/letter spacing,
line spacing `1`, tab size `4`, inherited anti-aliasing, and default font.

`size_mode = content` uses measured content bounds; `entity`, `box`, and
`bounds` use the entity rectangle. `used_scale`, `dx`, `dy`, and `line_count`
are layout outputs. `scale_x`/`scale_y` are legacy layout fields and begin zero.

## Rich formatting and letter queries

Ranges use zero-based, end-exclusive Unicode-scalar indexes (not UTF-8 byte
offsets or grapheme-cluster indexes). Formatting ranges may overlap; later
range properties are composed by layout and remain while edited text still
intersects them.

| Method | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `text:setBold(startIndex, endIndex)` | Start inclusive and end exclusive. | `()` | Adds a bold range. Negative/fractional indexes are coerced to non-negative whole indexes. An empty/reversed/out-of-text range has no visible glyphs but can remain in range state. |
| `text:setItalic(startIndex, endIndex)` | Same range contract. | `()` | Adds italic formatting; overlaps combine with bold/other styles. |
| `text:setUnderline(startIndex, endIndex)` | Same range contract. | `()` | Adds underline formatting. |
| `text:setColor(startIndex, endIndex, color)` | Range and `Color4Value`. | `()` | Adds a foreground-color range. Color is read during layout; pass a complete valid color. |
| `text:setSize(startIndex, endIndex, scale)` | Range and numeric relative scale. | `()` | Multiplies glyph size relative to component `scale`; non-positive values can make text invisible/degenerate and should be avoided. |
| `text:setFont(startIndex, endIndex, fontPath)` | Range and project font path/name. | `()` | Selects a font for the range. The call stores formatting; missing/invalid font data can surface when layout/rendering resolves it. |
| `text:setOffset(startIndex, endIndex, x, y)` (`setPixelOffset` alias) | Range and finite pixel offsets. | `()` | Visually shifts glyphs without changing their normal advance. End is clamped to at least start in this operation. Offsets affect reported world letter bounds after layout. |
| `text:setCharacterOffset(charIndex, x, y)` | One index and pixel offsets. | `()` | Convenience range `[charIndex, charIndex + 1)`. An out-of-text index is retained but has no visible effect until text/range intersects it. |
| `text:clearFormatting(startIndex?, endIndex?)` | Either no complete range, or inclusive/exclusive bounds. | `()` | With either bound omitted, clears every rich range. With both, removes only overlap and splits preserved left/right parts as needed. Empty/reversed ranges remove nothing. |
| `text:clearAllFormatting()` | None. | `()` | Unconditionally replaces the rich-range list with an empty one. Plain component-wide style fields remain unchanged. |
| `text:getLetterCount()` | None. | Non-negative Unicode-scalar count. | Counts `text` characters, not bytes or visual grapheme clusters; combining marks can count separately. Does not require a rendered frame. |
| `text:getLetterPosition(charIndex)` | Zero-based glyph index. | World `x, y`, or `nil, nil`. | Refreshes layout when attached and returns the top-left of that glyph. Index `-1` addresses the start caret and index equal to letter count addresses the end caret; other invalid/non-integral values return nils. |
| `text:getLetterBounds(charIndex)` | Zero-based glyph/caret index. | World `x, y, width, height`, or four nils. | Same refresh/index rules as position. Newlines/whitespace can have layout-specific bounds. |
| `text:getClosestLetterIndex(x, y)` (`getClosestCharacterIndex` alias) | Finite world coordinates. | Nearest insertion index `0..letterCount`, or `nil` for invalid arguments. | Refreshes layout, considers both sides of every glyph, and returns `0` for a valid empty layout. Ties use the first candidate encountered. |

The three `core` names reference the same prototype behavior.

See [Core Components](core.md#core-components) for component attachment and shared fields.

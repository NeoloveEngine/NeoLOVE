<!-- page: input | Input API -->
# Input API

Globals: `input`, `userInput` (same table)

**Shared API contract (Luau type notation):**

```luau
export type InputModule = {
    isKeyDown: (key: string) -> boolean,
    isKeyPressed: (key: string) -> boolean,
    isKeyReleased: (key: string) -> boolean,
    isMouseDown: (button: string?) -> boolean,
    isMousePressed: (button: string?) -> boolean,
    isMouseReleased: (button: string?) -> boolean,
    getMouseWheel: () -> (number, number),
    isScrollingIn: () -> boolean,
    isScrollingOut: () -> boolean,
    getScrollInAmount: () -> number,
    getMouseDelta: () -> (number, number),
    setMouseLocked: (locked: boolean) -> (),
    isMouseLocked: () -> boolean,
    getLastKeyPressed: () -> string?,
    getCharPressed: () -> string?,
    showKeyboard: (implicit: boolean?) -> boolean,
    openKeyboard: (implicit: boolean?) -> boolean,
    hideKeyboard: (implicitOnly: boolean?) -> boolean,
    closeKeyboard: (implicitOnly: boolean?) -> boolean,
}
```

## State-function reference

| Function | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `isKeyDown(key)` | `key`: normalized key name. | `boolean`. | `true` for every frame the mapped key remains held. Unknown names return `false`. |
| `isKeyPressed(key)` | `key`: normalized key name. | `boolean`. | `true` only in the frame in which the mapped key transitioned up-to-down. Repeats do not create another transition unless the key was released. Unknown names return `false`. |
| `isKeyReleased(key)` | `key`: normalized key name. | `boolean`. | `true` only in the down-to-up transition frame. Unknown names return `false`. |
| `isMouseDown(button?)` | `button`: optional normalized button, default `"left"`. | `boolean`. | Tests held state. Unknown buttons return `false`. |
| `isMousePressed(button?)` | `button`: optional normalized button, default `"left"`. | `boolean`. | Tests this frame's up-to-down transition. |
| `isMouseReleased(button?)` | `button`: optional normalized button, default `"left"`. | `boolean`. | Tests this frame's down-to-up transition. |
| `getMouseWheel()` | None. | Horizontal `x` delta, then vertical `y` delta. | Both are signed numbers accumulated for the current frame and reset for the next. A frame with no wheel input returns `0, 0`. |
| `isScrollingIn()` | None. | `boolean`. | Equivalent to testing whether the current vertical wheel delta is positive. |
| `isScrollingOut()` | None. | `boolean`. | Equivalent to testing whether the current vertical wheel delta is negative. |
| `getScrollInAmount()` | None. | Signed vertical wheel delta. | Historical name notwithstanding, scrolling out returns a negative number and no scrolling returns `0`. |
| `getMouseDelta()` | None. | `dx, dy` movement for this frame. | Values are logical-window deltas and reset each frame; locked mode may report relative motion without moving `mouse`. |
| `setMouseLocked(locked)` | `locked`: requested lock/grab state. | `()` | Requests the platform cursor mode. In the editor's Game View the editor holds the pointer for the game: click the view to give it, and press Esc or switch windows to get it back. Browser policy may defer/reject pointer lock until a user gesture; the stored request can still be read back. |
| `isMouseLocked()` | None. | `boolean`. | Returns the requested state, not a guarantee that the OS/browser currently owns the pointer. |
| `getLastKeyPressed()` | None. | Normalized key `string`, or `nil`. | Returns the last mapped key transition observed in the current frame. Multiple presses keep only the last one. |
| `getCharPressed()` | None. | Text `string`, or `nil`. | Returns the last text-input character received in the current frame. It is text input, not a physical-key name; multiple characters keep only the last. |

Key and button strings are normalized by removing non-alphanumeric characters
and lowercasing, so `"Left Shift"`, `"left_shift"`, and `"leftshift"` match.

Supported cross-platform key names are `a` through `z`, `0` through `9`,
`space`, `escape`, `enter`, `tab`, `backspace`, `left`, `right`, `up`, `down`,
`leftshift`, `rightshift`, `leftcontrol`, `rightcontrol`, `leftalt`, `rightalt`,
`leftsuper`, `rightsuper`, and `f1` through `f12`. Mouse names are `left`,
`middle`, `right`, and on web `other`.

## On-screen keyboard

| Canonical function | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `showKeyboard(implicit?)` (`openKeyboard` alias) | `implicit`: optional boolean, default `true`, forwarded to Android's show mode. | `true` when an Android activity accepted the request; `false` when unsupported or no activity was available. | This is a request, so `true` does not guarantee a particular IME visibly opened. Desktop, web, and iOS builds return `false`. |
| `hideKeyboard(implicitOnly?)` (`closeKeyboard` alias) | `implicitOnly`: optional boolean, default `false`, forwarded to Android's hide mode. | `true` when an Android activity accepted the request; otherwise `false`. | When `true`, an explicitly opened keyboard may remain visible according to Android IME rules. |

::: tabs
== Luau
```luau
function update()
    if input.isKeyPressed("escape") then
        input.setMouseLocked(not input.isMouseLocked())
    end
    local wheelX, wheelY = input.getMouseWheel()
    if wheelY ~= 0 then print("wheel", wheelX, wheelY) end
end
```

== Python
```python
import math
import neolove as neo
from neolove import *

def update():
    if bool(input.isKeyPressed("escape")):
        input.setMouseLocked(not (bool(input.isMouseLocked())))
    wheelX, wheelY = input.getMouseWheel()
    if bool((wheelY != 0)):
        print("wheel", wheelX, wheelY)
```

== C#
```csharp
void update() {
    if (Engine.Truth(input.isKeyPressed("escape"))) {
        input.setMouseLocked(!(Engine.Truth(input.isMouseLocked())));
    }
    object[] values1 = input.getMouseWheel();
    dynamic wheelX = values1[0];
    dynamic wheelY = values1[1];
    if (Engine.Truth((wheelY != 0))) {
        print("wheel", wheelX, wheelY);
    }
}
```

== JavaScript
```javascript
function update() {
    if (neolove.truth(input.isKeyPressed("escape"))) {
        input.setMouseLocked(!(neolove.truth(input.isMouseLocked())));
    }
    let [wheelX, wheelY] = input.getMouseWheel();
    if (neolove.truth((wheelY != 0))) {
        print("wheel", wheelX, wheelY);
    }
}
```

== TypeScript
```typescript
function update() {
    if (neolove.truth(input.isKeyPressed("escape"))) {
        input.setMouseLocked(!(neolove.truth(input.isMouseLocked())));
    }
    let [wheelX, wheelY] = input.getMouseWheel();
    if (neolove.truth((wheelY != 0))) {
        print("wheel", wheelX, wheelY);
    }
}
```
:::

Pressed, released, wheel, character, and delta values are frame-local. Mobile
emulation suppresses hardware keyboard events.

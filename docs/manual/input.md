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
    bindAction: (name: string, bindings: string | { string }) -> (),
    unbindAction: (name: string) -> boolean,
    getActionBindings: (name: string) -> { string }?,
    isActionDown: (name: string) -> boolean,
    isActionPressed: (name: string) -> boolean,
    isActionReleased: (name: string) -> boolean,
    getAxis: (negative: string, positive: string) -> number,
    getVector: (left: string, right: string, up: string, down: string) -> (number, number),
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

## Actions

An action is a name of your own, such as `jump`, for one or more keys and mouse
buttons. The game asks for the action, so several keys can do the same thing, and
an options menu can change them in one place.

| Function | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `bindAction(name, bindings)` | Any name that is not blank, and one key or a list of them. | `()` | Replaces the keys the action had. An empty list leaves the action without keys. An unknown key raises an error and changes nothing. |
| `unbindAction(name)` | Action name. | `false` if there was no such action. | Removes the action. |
| `getActionBindings(name)` | Action name. | List of normalized key names, or `nil` if there is no such action. | Changing the list does not change the action. |
| `isActionDown(name)` | Action name. | `boolean`. | True while any of its keys is held. |
| `isActionPressed(name)` | Action name. | `boolean`. | True in the frame in which the action goes down. Another key of an action that is already down does not press it again. |
| `isActionReleased(name)` | Action name. | `boolean`. | True in the frame in which the last held key of the action is released. |
| `getAxis(negative, positive)` | Two action names. | `-1`, `0` or `1`. | `0` if neither or both are down. |
| `getVector(left, right, up, down)` | Four action names. | `x, y`, together of length 0 or 1. | Diagonals are no longer than straight directions. `y` is positive for `down`, like positions in 2D. For 3D movement, pass the actions for forward and back as `up` and `down`: forward is -Z. |

Bindings are the key names above and `mouse left`, `mouse right`, `mouse middle`,
`wheel up` and `wheel down`. `"left"` is the arrow key. The wheel counts as down only in the frame
in which it turns, and is never released.

Functions that read an action raise an error if it was not bound, which finds misspelled names.
Actions belong to the running game: they stay when a scene is loaded, and a
[Viewport2D](../windows-and-viewports.md) has its own. Gamepads are not supported.

This example moves a square with WASD or the arrow keys. Space, Shift or the left
mouse button makes it dash. The entry script is `main.*`; native languages use
`native/src/game.*` and keep the generated registration files.

::: tabs
== Luau

`mover.luau`:

```luau
local Mover = { speed = Inspector(200) }

function Mover.update(entity, self, dt)
    local x, y = input.getVector("left", "right", "up", "down")
    local step = self.speed * dt
    if input.isActionPressed("dash") then
        step += 100
    end
    entity.x += x * step
    entity.y += y * step
end

return Mover
```

`main.luau`:

```luau
input.bindAction("left", { "a", "left" })
input.bindAction("right", { "d", "right" })
input.bindAction("up", { "w", "up" })
input.bindAction("down", { "s", "down" })
input.bindAction("dash", { "space", "left shift", "mouse left" })

local player = ecs.newEntity("Player", ecs.root, 100, 100)
player.size_x, player.size_y = 40, 40
player:AddComponent(core.Rect2D)
player:AddComponent(require("./mover"))
```

== Python

`mover.py`:

```python
from neolove import Entity, Inspector, component, input


@component
class Mover:
    entity: Entity  # supplied by NeoLOVE
    speed = Inspector(200.0)

    def update(self, dt: float) -> None:
        x, y = input.getVector("left", "right", "up", "down")
        step = self.speed * dt
        if input.isActionPressed("dash"):
            step += 100
        self.entity.x += x * step
        self.entity.y += y * step
```

`main.py`:

```python
from neolove import core, ecs, input
from mover import Mover

input.bindAction("left", ["a", "left"])
input.bindAction("right", ["d", "right"])
input.bindAction("up", ["w", "up"])
input.bindAction("down", ["s", "down"])
input.bindAction("dash", ["space", "left shift", "mouse left"])

player = ecs.newEntity("Player", ecs.root, 100, 100)
player.size_x, player.size_y = 40, 40
player.AddComponent(core.Rect2D)
player.AddComponent(Mover)
```

== C#

`Mover.cs`:

```csharp
using NeoLOVE;

public class Mover : ScriptComponent
{
    public Mover(GameContext game) : base(game) { }

    [Inspector] public double Speed => Field(200.0);

    protected override void OnUpdate(double dt)
    {
        var (x, y) = Game.Input.GetVector("left", "right", "up", "down");
        double step = Speed * dt;
        if (Game.Input.IsActionPressed("dash")) step += 100;
        Entity.X += x * step;
        Entity.Y += y * step;
    }
}
```

`main.cs`:

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        InputModule input = game.Input;
        input.BindAction("left", new[] { "a", "left" });
        input.BindAction("right", new[] { "d", "right" });
        input.BindAction("up", new[] { "w", "up" });
        input.BindAction("down", new[] { "s", "down" });
        input.BindAction("dash", new[] { "space", "left shift", "mouse left" });

        Entity player = game.Ecs.NewEntity("Player", game.Ecs.Root, 100, 100);
        player.SizeX = 40;
        player.SizeY = 40;
        player.AddComponent(game.Core.Rect2D);
        player.AddComponent(new Mover(game));
    }
}
```

== JavaScript

`mover.js`:

```javascript
module.exports = neolove.component({
    speed: Inspector(200),

    update(dt) {
        const [x, y] = input.getVector("left", "right", "up", "down");
        let step = this.speed * dt;
        if (input.isActionPressed("dash")) step += 100;
        this.entity.x += x * step;
        this.entity.y += y * step;
    },
});
```

`main.js`:

```javascript
const Mover = require("./mover");

input.bindAction("left", ["a", "left"]);
input.bindAction("right", ["d", "right"]);
input.bindAction("up", ["w", "up"]);
input.bindAction("down", ["s", "down"]);
input.bindAction("dash", ["space", "left shift", "mouse left"]);

const player = ecs.newEntity("Player", ecs.root, 100, 100);
player.size_x = 40;
player.size_y = 40;
player.AddComponent(core.Rect2D);
player.AddComponent(Mover);
```

== TypeScript

`mover.ts`:

```typescript
export default neolove.component({
    speed: Inspector(200),

    update(dt: number) {
        const [x, y] = input.getVector("left", "right", "up", "down");
        let step = this.speed * dt;
        if (input.isActionPressed("dash")) step += 100;
        this.entity.x += x * step;
        this.entity.y += y * step;
    },
});
```

`main.ts`:

```typescript
import Mover from "./mover.ts";

input.bindAction("left", ["a", "left"]);
input.bindAction("right", ["d", "right"]);
input.bindAction("up", ["w", "up"]);
input.bindAction("down", ["s", "down"]);
input.bindAction("dash", ["space", "left shift", "mouse left"]);

const player = ecs.newEntity("Player", ecs.root, 100, 100);
player.size_x = 40;
player.size_y = 40;
player.AddComponent(core.Rect2D);
player.AddComponent(Mover);
```

== Rust

`native/src/mover.rs`:

```rust
use neolove::api::input;
use neolove::Component;

pub fn component(script: &mut Component) {
    script.field("speed", 200.0);
    script.on_update(|entity, state, dt| {
        let (x, y) = input()?.get_vector("left", "right", "up", "down")?;
        let mut step = state.get("speed")?.as_f64() * dt;
        if input()?.is_action_pressed("dash")? {
            step += 100.0;
        }
        entity.set_x(entity.x()? + x * step)?;
        entity.set_y(entity.y()? + y * step)
    });
}
```

`native/src/game.rs`:

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let input = input()?;
    input.bind_action("left", vec!["a", "left"])?;
    input.bind_action("right", vec!["d", "right"])?;
    input.bind_action("up", vec!["w", "up"])?;
    input.bind_action("down", vec!["s", "down"])?;
    input.bind_action("dash", vec!["space", "left shift", "mouse left"])?;

    let world = ecs()?;
    let player = world.new_entity("Player", Some(&world.root()?), Some(100.0), Some(100.0))?;
    player.set_size_x(40.0)?;
    player.set_size_y(40.0)?;
    player.add_component(&core()?.rect_2d()?)?;
    player.add_component_value(require_native("native/src/mover.rs", None)?)?;
    Ok(())
}
```

== C

`native/src/mover.c`:

```c
#include "neolove_api.h"

NEO_TYPED_UPDATE(update) {
    NeoApiInputModule input = neo_api_input();
    NeoApiResultNumberNumber direction =
        neo_api_input_module_get_vector(input, "left", "right", "up", "down");
    double step = neo_api_component_field_number(state, "speed") * dt;
    if (neo_api_input_module_is_action_pressed(input, "dash")) step += 100;
    neo_api_entity_set_x(entity, neo_api_entity_get_x(entity) + direction.item_1 * step);
    neo_api_entity_set_y(entity, neo_api_entity_get_y(entity) + direction.item_2 * step);
}

NEO_COMPONENT(mover) {
    neo_api_define_number_field("speed", 200);
    neo_module_function("update", update, NULL);
}
```

`native/src/game.c`:

```c
#include "neolove_api.h"

static void bind(const char *name, const char *first, const char *second) {
    NeoValue keys[] = { neo_string(first), neo_string(second) };
    neo_api_input_module_bind_action(neo_api_input(), name, neo_array(keys, 2));
}

void game_start(void *user) {
    (void)user;
    bind("left", "a", "left");
    bind("right", "d", "right");
    bind("up", "w", "up");
    bind("down", "s", "down");
    NeoValue dash[] = { neo_string("space"), neo_string("left shift"), neo_string("mouse left") };
    neo_api_input_module_bind_action(neo_api_input(), "dash", neo_array(dash, 3));

    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity player = neo_api_ecs_module_new_entity(world, "Player",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(100), neo_api_optional_number_some(100));
    neo_api_entity_set_size_x(player, 40);
    neo_api_entity_set_size_y(player, 40);
    neo_api_entity_add_rect_2d(player);
    NeoValue mover = neo_api_require_native("native/src/mover.c", neo_api_optional_native_options_none());
    neo_api_entity_add_component(player, neo_api_component_from_value(mover));
}
```

== C++

`native/src/mover.cpp`:

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

NEO_COMPONENT(mover) {
    neo::field("speed", 200.0);
    on_update([](Entity entity, ComponentInstance state, double dt) {
        auto [x, y] = input().get_vector("left", "right", "up", "down");
        double step = state["speed"].number() * dt;
        if (input().is_action_pressed("dash")) step += 100;
        entity.set_x(entity.x() + x * step);
        entity.set_y(entity.y() + y * step);
    });
}
```

`native/src/game.cpp`:

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

static void bind(const char *name, std::initializer_list<neo::Value> keys) {
    input().bind_action(name, neo::Value::array(keys));
}

extern "C" void game_start(void *) {
    bind("left", {"a", "left"});
    bind("right", {"d", "right"});
    bind("up", {"w", "up"});
    bind("down", {"s", "down"});
    bind("dash", {"space", "left shift", "mouse left"});

    auto player = ecs().new_entity("Player", ecs().root(), 100, 100);
    player.set_size_x(40);
    player.set_size_y(40);
    player.add_component(core().rect_2d());
    player.add_component_value(require_native("native/src/mover.cpp"));
}
```
:::

To let players choose a key, wait until `getLastKeyPressed` returns one and pass it
to `bindAction`. [Save](saves.md) the list from `getActionBindings` to keep their
choice.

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

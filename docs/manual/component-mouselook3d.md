<!-- page: component-mouselook3d | MouseLook3D -->
# MouseLook3D

Turns mouse movement into rotation of its entity: horizontal motion changes
`rotation_y` (yaw), vertical motion changes `rotation_x` (pitch). While enabled
it also locks and hides the cursor. 3D projects only.

Put it on a [Camera3D](component-camera3d.md) entity for a free-look camera. For a
walking character, put a yaw-only one on the body and a pitch-only one on the
camera child, so the body never tilts.

## Example

::: tabs
== Luau

```luau
-- Body turns left/right; the camera child tilts up/down.
local player = ecs.newEntity("Player", ecs.root)
player.y = 1
local bodyLook = player:AddComponent(core.MouseLook3D)
bodyLook.axes = "yaw"
bodyLook.sensitivity = 0.12

local head = ecs.newEntity("Head", player)
head.y = 0.6
head:AddComponent(core.Camera3D)
local headLook = head:AddComponent(core.MouseLook3D)
headLook.axes = "pitch"
headLook.sensitivity = 0.12
headLook.min_pitch = -80
headLook.max_pitch = 80
```

== Python

```python
from neolove import core, ecs

# Body turns left/right; the camera child tilts up/down.
player = ecs.newEntity("Player", ecs.root)
player.y = 1
body_look = player.AddComponent(core.MouseLook3D)
body_look.axes = "yaw"
body_look.sensitivity = 0.12

head = ecs.newEntity("Head", player)
head.y = 0.6
head.AddComponent(core.Camera3D)
head_look = head.AddComponent(core.MouseLook3D)
head_look.axes = "pitch"
head_look.sensitivity = 0.12
head_look.min_pitch = -80
head_look.max_pitch = 80
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        // Body turns left/right; the camera child tilts up/down.
        Entity player = game.Ecs.NewEntity("Player", game.Ecs.Root);
        player.Y = 1;
        MouseLook3D bodyLook = player.AddComponent(game.Core.MouseLook3D);
        bodyLook.Axes = "yaw";
        bodyLook.Sensitivity = 0.12;

        Entity head = game.Ecs.NewEntity("Head", player);
        head.Y = 0.6;
        head.AddComponent(game.Core.Camera3D);
        MouseLook3D headLook = head.AddComponent(game.Core.MouseLook3D);
        headLook.Axes = "pitch";
        headLook.Sensitivity = 0.12;
        headLook.MinPitch = -80;
        headLook.MaxPitch = 80;
    }
}
```

== JavaScript

```javascript
// Body turns left/right; the camera child tilts up/down.
const player = ecs.newEntity("Player", ecs.root);
player.y = 1;
const bodyLook = player.AddComponent(core.MouseLook3D);
bodyLook.axes = "yaw";
bodyLook.sensitivity = 0.12;

const head = ecs.newEntity("Head", player);
head.y = 0.6;
head.AddComponent(core.Camera3D);
const headLook = head.AddComponent(core.MouseLook3D);
headLook.axes = "pitch";
headLook.sensitivity = 0.12;
headLook.min_pitch = -80;
headLook.max_pitch = 80;
```

== TypeScript

```typescript
// Body turns left/right; the camera child tilts up/down.
const player = ecs.newEntity("Player", ecs.root);
player.y = 1;
const bodyLook = player.AddComponent(core.MouseLook3D);
bodyLook.axes = "yaw";
bodyLook.sensitivity = 0.12;

const head = ecs.newEntity("Head", player);
head.y = 0.6;
head.AddComponent(core.Camera3D);
const headLook = head.AddComponent(core.MouseLook3D);
headLook.axes = "pitch";
headLook.sensitivity = 0.12;
headLook.min_pitch = -80;
headLook.max_pitch = 80;
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let ecs = ecs()?;
    // Body turns left/right; the camera child tilts up/down.
    let player = ecs.new_entity("Player", Some(&ecs.root()?), None, None)?;
    player.set_y(1.0)?;
    let body_look = player.add_component(&core()?.mouse_look_3d()?)?;
    body_look.set_axes("yaw")?;
    body_look.set_sensitivity(0.12)?;

    let head = ecs.new_entity("Head", Some(&player), None, None)?;
    head.set_y(0.6)?;
    head.add_component(&core()?.camera_3d()?)?;
    let head_look = head.add_component(&core()?.mouse_look_3d()?)?;
    head_look.set_axes("pitch")?;
    head_look.set_sensitivity(0.12)?;
    head_look.set_min_pitch(-80.0)?;
    head_look.set_max_pitch(80.0)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule ecs = neo_api_ecs();
    NeoApiOptionalNumber none = neo_api_optional_number_none();
    /* Body turns left/right; the camera child tilts up/down. */
    NeoApiEntity player = neo_api_ecs_module_new_entity(ecs, "Player", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_y(player, 1);
    NeoApiMouseLook3D body_look = neo_api_entity_add_mouse_look_3d(player);
    neo_api_mouse_look_3d_set_axes(body_look, "yaw");
    neo_api_mouse_look_3d_set_sensitivity(body_look, 0.12);

    NeoApiEntity head = neo_api_ecs_module_new_entity(ecs, "Head", player, none, none);
    neo_api_entity_set_y(head, 0.6);
    neo_api_entity_add_camera_3d(head);
    NeoApiMouseLook3D head_look = neo_api_entity_add_mouse_look_3d(head);
    neo_api_mouse_look_3d_set_axes(head_look, "pitch");
    neo_api_mouse_look_3d_set_sensitivity(head_look, 0.12);
    neo_api_mouse_look_3d_set_min_pitch(head_look, -80);
    neo_api_mouse_look_3d_set_max_pitch(head_look, 80);
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    EcsModule world = ecs();
    // Body turns left/right; the camera child tilts up/down.
    Entity player = world.new_entity("Player", world.root());
    player.set_y(1);
    auto body_look = player.add_component(core().mouse_look_3d());
    body_look.set_axes("yaw");
    body_look.set_sensitivity(0.12);

    Entity head = world.new_entity("Head", player);
    head.set_y(0.6);
    head.add_component(core().camera_3d());
    auto head_look = head.add_component(core().mouse_look_3d());
    head_look.set_axes("pitch");
    head_look.set_sensitivity(0.12);
    head_look.set_min_pitch(-80);
    head_look.set_max_pitch(80);
}
```

:::

## Fields

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `enabled` | `boolean` | `true` | `false` stops turning and releases the cursor if this component locked it. |
| `sensitivity` | `number` | `0.15` | Degrees of rotation per pixel of mouse motion. Must be finite; `NaN` or infinity raises an error. |
| `invert_x` | `boolean` | `false` | Reverse horizontal look. |
| `invert_y` | `boolean` | `false` | Reverse vertical look. |
| `axes` | `"both"` \| `"yaw"` \| `"pitch"` | `"both"` | Which rotations this component applies. Case-insensitive. `"horizontal"`/`"x"` mean yaw and `"vertical"`/`"y"` mean pitch; anything else means both. |
| `min_pitch` | `number` | `-89` | Lowest pitch in degrees (looking down). |
| `max_pitch` | `number` | `89` | Highest pitch in degrees (looking up). |
| `lock_cursor` | `boolean` | `true` | Lock and hide the cursor while enabled. |

## Behaviour

Each frame, with mouse motion `dx, dy` in pixels for that frame:

- Yaw: `rotation_y = (rotation_y - dx × sensitivity) mod 360`. Moving the mouse
  right turns right. The result is always in `0..360`.
- Pitch: `rotation_x = clamp(rotation_x - dy × sensitivity, min_pitch, max_pitch)`.
  Moving the mouse up looks up.
- An invert flag multiplies its axis by `-1`.

Both write the entity's **local** rotation, so on a child entity they rotate
relative to the parent.

## Player invert setting

`input.setInvertMouse(invertX, invertY)` sets a player preference that flips
**every** MouseLook3D on top of its own `invert_x`/`invert_y`, so an
"Invert Y" option in your menu always reverses what the player sees, whatever
each component was set to. `input.getInvertMouse()` returns the pair.

## Edge cases

- **The first locked frame is skipped.** The component that locks the cursor
  ignores mouse motion on that frame, because locking can warp the cursor. A
  second MouseLook3D updated later in the same frame is not skipped.
- **`lock_cursor = false` does not stop looking.** It frees and shows the cursor,
  but the entity still turns with mouse motion. To pause looking, set
  `enabled = false`.
- **Several components share one cursor.** If any enabled component wants the
  lock, the cursor ends up locked. Disabling one that owns the lock frees the
  cursor, and another enabled one locks it again on its next update. For a pause
  menu, disable all of them.
- **Removing the component** releases the cursor if it held the lock.
- **Pitch limits.** Swapped limits (`min_pitch > max_pitch`) are swapped back.
  Non-finite limits fall back to `-89..89`. Limits beyond `±90` let the view flip
  upside down.
- **Yaw wraps but pitch does not.** Code that reads `rotation_y` should expect
  values like `359.5` right after `0.5`.
- **Browsers** may refuse pointer lock until the player clicks the page.
  `input.isMouseLocked()` returns the requested state, not whether the browser
  granted it.
- **Mouse deltas while locked** come from raw device motion, so they keep
  arriving even though the cursor no longer moves.

## Related pages

- [First-person controller](recipe-fps-controller.md): MouseLook3D on a walking player.
- [Camera3D](component-camera3d.md).
- [Input API](input.md#input-api): `getMouseDelta`, `setMouseLocked`, `setInvertMouse`.

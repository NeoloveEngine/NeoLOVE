<!-- page: timers | Timers -->
# Timers

Global: `timers`

Run a function after a delay, or again and again, without counting `dt` in an
`update` function. Timers follow game time: they advance by the same `dt` as
components, so they stand still while the game does not update, such as in a
paused [Viewport2D](../windows-and-viewports.md).

## Example

An enemy steps to the right every half second, four times, and disappears after
three seconds. Put this in the entry script (`main.*`; native languages:
`native/src/game.*`, keeping the generated registration files).

::: tabs
== Luau

`main.luau`:

```luau
local enemy = ecs.newEntity("Enemy", ecs.root, 100, 80)
enemy.size_x, enemy.size_y = 40, 40
enemy:AddComponent(core.Rect2D)

timers.every(0.5, function()
    enemy.x += 20
end, 4, enemy)

timers.after(3, function()
    enemy:delete()
end, enemy)
```

== Python

`main.py`:

```python
from neolove import core, ecs, timers

enemy = ecs.newEntity("Enemy", ecs.root, 100, 80)
enemy.size_x, enemy.size_y = 40, 40
enemy.AddComponent(core.Rect2D)


def step():
    enemy.x += 20


timers.every(0.5, step, 4, enemy)
timers.after(3, enemy.delete, enemy)
```

== C#

`main.cs`:

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        Entity enemy = game.Ecs.NewEntity("Enemy", game.Ecs.Root, 100, 80);
        enemy.SizeX = 40;
        enemy.SizeY = 40;
        enemy.AddComponent(game.Core.Rect2D);

        game.Timers.Every(0.5, () => enemy.X += 20, 4, enemy);
        game.Timers.After(3, () => enemy.Delete(), enemy);
    }
}
```

== JavaScript

`main.js`:

```javascript
const enemy = ecs.newEntity("Enemy", ecs.root, 100, 80);
enemy.size_x = 40;
enemy.size_y = 40;
enemy.AddComponent(core.Rect2D);

timers.every(0.5, () => { enemy.x += 20; }, 4, enemy);
timers.after(3, () => enemy.delete(), enemy);
```

== TypeScript

`main.ts`:

```typescript
const enemy = ecs.newEntity("Enemy", ecs.root, 100, 80);
enemy.size_x = 40;
enemy.size_y = 40;
enemy.AddComponent(core.Rect2D);

timers.every(0.5, () => { enemy.x += 20; }, 4, enemy);
timers.after(3, () => enemy.delete(), enemy);
```

== Rust

`native/src/game.rs`:

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let enemy = world.new_entity("Enemy", Some(&world.root()?), Some(100.0), Some(80.0))?;
    enemy.set_size_x(40.0)?;
    enemy.set_size_y(40.0)?;
    enemy.add_component(&core()?.rect_2d()?)?;

    let stepping = enemy.clone();
    timers()?.every(0.5, move || stepping.set_x(stepping.x()? + 20.0), Some(4.0), Some(&enemy))?;
    let leaving = enemy.clone();
    timers()?.after(3.0, move || leaving.delete(), Some(&enemy))?;
    Ok(())
}
```

== C

`native/src/game.c`:

```c
#include "neolove_api.h"

static NeoApiEntity enemy;

static void step(void *user) {
    (void)user;
    neo_api_entity_set_x(enemy, neo_api_entity_get_x(enemy) + 20);
}

static void leave(void *user) {
    (void)user;
    neo_api_entity_delete(enemy);
}

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    /* The callbacks use it later, so it is kept. */
    enemy = neo_api_entity_keep(neo_api_ecs_module_new_entity(world, "Enemy",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(100), neo_api_optional_number_some(80)));
    neo_api_entity_set_size_x(enemy, 40);
    neo_api_entity_set_size_y(enemy, 40);
    neo_api_entity_add_rect_2d(enemy);

    neo_api_timers_module_every(neo_api_timers(), 0.5,
        neo_api_tweening_module_to_on_complete_callback_make(step, NULL),
        neo_api_optional_number_some(4), enemy);
    neo_api_timers_module_after(neo_api_timers(), 3,
        neo_api_tweening_module_to_on_complete_callback_make(leave, NULL), enemy);
}
```

== C++

`native/src/game.cpp`:

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto enemy = world.new_entity("Enemy", world.root(), 100, 80);
    enemy.set_size_x(40);
    enemy.set_size_y(40);
    enemy.add_component(core().rect_2d());

    // The callbacks use it later, so it is kept.
    neo::Kept kept(enemy);
    timers().every(0.5, [kept] {
        Entity enemy(*kept);
        enemy.set_x(enemy.x() + 20);
    }, 4, enemy);
    timers().after(3, [kept] { Entity(*kept).delete_(); }, enemy);
}
```
:::

In C, functions without arguments share one callback type, which is named after
`tweening.to`.

## Reference

**Shared API contract (Luau type notation):**

```luau
export type TimersModule = {
    after: (seconds: number, callback: () -> (), owner: Entity?) -> TimerHandle,
    every: (seconds: number, callback: () -> (), count: number?, owner: Entity?) -> TimerHandle,
    cancelAll: () -> number,
    pauseAll: () -> number,
    resumeAll: () -> number,
    count: () -> number,
}

export type TimerHandle = {
    cancel: (self: TimerHandle) -> boolean,
    pause: (self: TimerHandle) -> boolean,
    resume: (self: TimerHandle) -> boolean,
    isDone: (self: TimerHandle) -> boolean,
    isPaused: (self: TimerHandle) -> boolean,
    remaining: (self: TimerHandle) -> number,
}
```

| Function | Returns | Behavior |
| --- | --- | --- |
| `timers.after(seconds, callback, owner?)` | New `TimerHandle`. | Runs `callback` once, `seconds` of game time from now. With 0 it runs in the next update. |
| `timers.every(seconds, callback, count?, owner?)` | New `TimerHandle`. | Runs `callback` each time `seconds` have passed, for the first time after `seconds`. It ends after `count` runs, or runs until it is cancelled. |
| `timers.cancelAll()` | Number of timers cancelled. | Also cancels paused timers. |
| `timers.pauseAll()` | Number of timers paused. | Timers that are paused already are not counted. Timers started later run normally, which suits a pause menu. |
| `timers.resumeAll()` | Number of timers resumed. | |
| `timers.count()` | Number of timers that are not done. | Paused timers count. |

| Method | Returns | Behavior |
| --- | --- | --- |
| `timer:cancel()` | `false` if it was done already. | The callback does not run again. |
| `timer:pause()` | `false` if it is done or paused. | Keeps the time that is left. |
| `timer:resume()` | `false` if it is done or not paused. | Continues with the time that was left. |
| `timer:isDone()` | `boolean` | True after the last run, after `cancel` and once the owner is deleted. |
| `timer:isPaused()` | `boolean` | |
| `timer:remaining()` | Seconds of game time. | Time until the next run, also while paused. 0 for a timer that is done. |

## Owners

A callback that changes an entity fails if the entity is gone. Pass the entity
as `owner`, and the timer ends when that entity is deleted, on its own or with a
parent. Timers without an owner continue when another scene is loaded, so
cancel those the next scene has no use for.

## Order and edge cases

- Callbacks run once per frame, after component `awake` functions and before
  `update` functions. All callbacks that are due in the frame run in the order of
  their times. Of two with the same time, the older timer comes first.
- A repeating timer keeps its rhythm. If a frame takes longer than the
  interval, the callback runs once for each interval that passed, but at most 100
  times in a frame. After that it continues from the present.
- A timer started in a callback counts from the time that callback was due, and
  runs in the next frame at the earliest.
- Negative, infinite and non-numeric times raise an error, as do an interval of
  0, a `count` that is not a whole number of at least 1, a missing callback and an
  owner that is not an entity.
- An error in a callback stops the game like an error in `update`.
- Native apps use `forms.after` and `forms.every` instead. See
  [Native Apps](native-apps.md).

## Related pages

- [Tweening API](tweening.md) changes a number smoothly over time.
- [Async Tasks](async.md) spread long work over many frames.
- [Runtime model](runtime-model.md) describes the whole frame.

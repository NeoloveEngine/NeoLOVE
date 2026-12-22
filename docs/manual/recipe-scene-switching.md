<!-- page: recipe-scene-switching | Switch between scenes -->
# Switch between scenes

Use a single game-level system to switch between a menu scene and a gameplay
scene. A system registered with `ecs.addSystem` survives scene replacement, so
it can handle requests from either scene.

## Setup

In the editor create and save `levels/menu.neoscene` and
`levels/game.neoscene` inside your project. Place visibly different entities
in them, for example a TextBox displaying **Menu** or **Game**. If your editor
generates a start-scene entry script, keep the scene files and replace that
script with the code below.

The game loads the menu once during startup. Press 1 to return to the menu and
2 to enter the game. Pressed events fire once per key press. Register the
switching system only once.

## Example

::: tabs
== Luau

```luau
ecs.loadScene("levels/menu.neoscene")
ecs.addSystem({update = function(_, dt)
    if input.isKeyPressed("1") then
        ecs.loadScene("levels/menu.neoscene")
    elseif input.isKeyPressed("2") then
        ecs.loadScene("levels/game.neoscene")
    end
end})
```

== Python

```python
from neolove import ecs, input

ecs.loadScene("levels/menu.neoscene")
def update(system, dt):
    if input.isKeyPressed("1"):
        ecs.loadScene("levels/menu.neoscene")
    elif input.isKeyPressed("2"):
        ecs.loadScene("levels/game.neoscene")

ecs.addSystem({"update": update})
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        game.Ecs.LoadScene("levels/menu.neoscene");
        game.Ecs.AddSystem(new SceneSwitcher(game));
    }
}

public class SceneSwitcher : GameSystem
{
    public SceneSwitcher(GameContext game) : base(game) { }

    public override void update(dynamic system, double dt)
    {
        if (Game.Input.IsKeyPressed("1"))
            Game.Ecs.LoadScene("levels/menu.neoscene");
        else if (Game.Input.IsKeyPressed("2"))
            Game.Ecs.LoadScene("levels/game.neoscene");
    }
}
```

== JavaScript

```javascript
ecs.loadScene("levels/menu.neoscene");
ecs.addSystem({update(_, dt) {
    if (input.isKeyPressed("1"))
        ecs.loadScene("levels/menu.neoscene");
    else if (input.isKeyPressed("2"))
        ecs.loadScene("levels/game.neoscene");
}});
```

== TypeScript

```typescript
ecs.loadScene("levels/menu.neoscene");
ecs.addSystem({update(_, dt: number) {
    if (input.isKeyPressed("1"))
        ecs.loadScene("levels/menu.neoscene");
    else if (input.isKeyPressed("2"))
        ecs.loadScene("levels/game.neoscene");
}});
```

== Rust

```rust
use neolove::{api::*, Result, Value, function, record};

pub fn start() -> Result<()> {
    ecs()?.load_scene("levels/menu.neoscene")?;
    let update = function(|_| {
        let keys = input()?;
        if keys.is_key_pressed("1")? {
            ecs()?.load_scene("levels/menu.neoscene")?;
        } else if keys.is_key_pressed("2")? {
            ecs()?.load_scene("levels/game.neoscene")?;
        }
        Ok(Value::Nil)
    });
    ecs()?.invoke("addSystem", vec![record([("update", update)])])?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

static NeoValue update(const NeoValue *args, size_t count, void *user) {
    (void)args; (void)count; (void)user;
    NeoApiInputModule keys = neo_api_input();
    if (neo_api_input_module_is_key_pressed(keys, "1"))
        neo_api_ecs_module_load_scene(neo_api_ecs(), "levels/menu.neoscene");
    else if (neo_api_input_module_is_key_pressed(keys, "2"))
        neo_api_ecs_module_load_scene(neo_api_ecs(), "levels/game.neoscene");
    return neo_nil();
}

void game_start(void *user) {
    (void)user;
    neo_api_ecs_module_load_scene(neo_api_ecs(), "levels/menu.neoscene");
    NeoValue fields[] = {neo_string("update"), neo_function(update, NULL)};
    neo_api_ecs_module_add_system(neo_api_ecs(), neo_api_system_from_value(neo_record(fields, 1)));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    ecs().load_scene("levels/menu.neoscene");
    auto update = neo::function([](neo::Args) {
        auto keys = input();
        if (keys.is_key_pressed("1"))
            ecs().load_scene("levels/menu.neoscene");
        else if (keys.is_key_pressed("2"))
            ecs().load_scene("levels/game.neoscene");
    });
    ecs().invoke("addSystem", neo::Value::record({{"update", update}}));
}
```
:::

## Entity lifetime and transitions

The existing root entity survives. Its children, the scene entity registry,
entity-scoped listeners and pending awake callbacks for removed entities are
cleared. The loaded scene creates new entities and components, and the project's
entry script is not restarted. Store persistent score, settings or level number
in a game-level state object rather than in an entity that will be replaced.

A request from a button or another scene component can set a pending scene
path in the game-level system. Consume it in that system's next update. This
avoids replacing the entity registry while a scene component update is running.

## Edge cases

- A missing file or a scene parse error raises before the existing scene is
  cleared. A failure while executing the generated scene code can leave a
  partially loaded scene. Handle errors centrally and offer a retry or recovery scene.
- A stored entity reference from the old scene does not become the corresponding
  entity in the new scene. Reacquire references after loading, for example via
  tags or the root's children.
- Loading the same file again reconstructs it, resetting scene-local state.
  Game-level systems remain registered. Avoid registering another copy on every
  load.
- Every replaced entity's components run their `destroy`/`onDestroy` hooks
  before the new scene loads, children first. Engine components release their
  colliders, triggers and audio there. If a hook raises, the new scene still
  loads and the error is raised afterwards. See
  [destroy hooks on deletion](ecs.md#destroy-hooks-on-deletion).
- For a scene running inside another entity without replacing the host scene,
  use [Viewport2D](component-viewport2d.md).

See [ECS API](ecs.md) for scene loading, entities and systems, and
[Save and load progress](recipe-save-load.md) for cross-launch persistence.

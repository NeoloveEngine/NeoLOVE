<!-- page: quick-start | Quick Start -->
# Quick Start

Create a project, then replace its entry point with the example.

::: tabs
== Luau
```sh
neolove new --language luau my-game
cd my-game
```

Replace `main.luau` with:

```luau
app.bg = Color4(24, 26, 32)

local box = ecs.newEntity("box", ecs.root, 100, 100)
box.size_x = 160
box.size_y = 90

local rectangle = box:AddComponent(core.Rect2D)
rectangle.color = Color4(80, 140, 255)
```

== Python
```sh
neolove new --language python my-game
cd my-game
```

Replace `main.py` with:

```python
from neolove import Color4, app, core, ecs

app.bg = Color4(24, 26, 32)
box = ecs.newEntity("box", ecs.root, 100, 100)
box.size_x = 160
box.size_y = 90
rectangle = box.AddComponent(core.Rect2D)
rectangle.color = Color4(80, 140, 255)
```

== C#
```sh
neolove new --language csharp my-game
cd my-game
```

Replace `main.cs` with:

```csharp
using NeoLOVE;
using static NeoLOVE.Engine;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        game.app.bg = Color4(24, 26, 32);
        dynamic box = game.ecs.newEntity("box", game.ecs.root, 100, 100);
        box.size_x = 160;
        box.size_y = 90;
        dynamic rectangle = box.AddComponent(game.core.Rect2D);
        rectangle.color = Color4(80, 140, 255);
    }
}
```

== JavaScript
```sh
neolove new --language javascript my-game
cd my-game
```

Replace `main.js` with:

```javascript
app.bg = Color4(24, 26, 32);
let box = ecs.newEntity("box", ecs.root, 100, 100);
box.size_x = 160;
box.size_y = 90;
let rectangle = box.AddComponent(core.Rect2D);
rectangle.color = Color4(80, 140, 255);
```

== TypeScript
```sh
neolove new --language typescript my-game
cd my-game
```

Replace `main.ts` with:

```typescript
app.bg = Color4(24, 26, 32);
let box = ecs.newEntity("box", ecs.root, 100, 100);
box.size_x = 160;
box.size_y = 90;
let rectangle = box.AddComponent(core.Rect2D);
rectangle.color = Color4(80, 140, 255);
```

== Rust
```sh
neolove new --language rust my-game
cd my-game
```

Replace `native/src/game.rs` with:

```rust
use neolove::{global, Result};

pub fn start() -> Result<()> {
    let color4 = global("Color4")?;
    global("app")?.set("bg", color4.call((24, 26, 32))?)?;

    let ecs = global("ecs")?;
    let box_ = ecs.invoke("newEntity", ("box", ecs.get("root")?, 100, 100))?;
    box_.set("size_x", 160)?;
    box_.set("size_y", 90)?;
    let rectangle = box_.invoke("AddComponent", (global("core")?.get("Rect2D")?,))?;
    rectangle.set("color", color4.call((80, 140, 255))?)?;
    Ok(())
}
```

== C
```sh
neolove new --language c my-game
cd my-game
```

Replace `native/src/game.c` with:

```c
#include "neolove.h"

void game_start(void *user) {
    (void)user;
    NeoValue color4 = neo_global("Color4");
    NeoValue background[3] = { neo_int(24), neo_int(26), neo_int(32) };
    neo_set(neo_global("app"), "bg", neo_call(color4, background, 3));

    NeoValue ecs = neo_global("ecs");
    NeoValue args[4] = { neo_string("box"), neo_get(ecs, "root"), neo_int(100), neo_int(100) };
    NeoValue box = neo_invoke(ecs, "newEntity", args, 4);
    neo_set(box, "size_x", neo_int(160));
    neo_set(box, "size_y", neo_int(90));

    NeoValue rect2d = neo_get(neo_global("core"), "Rect2D");
    NeoValue rectangle = neo_invoke(box, "AddComponent", &rect2d, 1);
    NeoValue blue[3] = { neo_int(80), neo_int(140), neo_int(255) };
    neo_set(rectangle, "color", neo_call(color4, blue, 3));
}
```

== C++
```sh
neolove new --language cpp my-game
cd my-game
```

Replace `native/src/game.cpp` with:

```cpp
#include "neolove.hpp"

extern "C" void game_start(void *) {
    neo::Value Color4 = neo::global("Color4");
    neo::global("app").set("bg", Color4(24, 26, 32));

    neo::Value ecs = neo::global("ecs");
    neo::Value box = ecs.invoke("newEntity", "box", ecs["root"], 100, 100);
    box.set("size_x", 160);
    box.set("size_y", 90);
    neo::Value rectangle = box.invoke("AddComponent", neo::global("core")["Rect2D"]);
    rectangle.set("color", Color4(80, 140, 255));
}
```
:::

Run the project from its directory:

```sh
neolove run
```

The runtime loads the selected entry point once, then enters the frame loop.
Choose a language and Git in the Hub, or use the `--language` and `--git`
options with `neolove new`.

## Create the same scene visually

```sh
neolove editor
```

Use **Add Entity**, add a `Rect2D` component in the Inspector, save the scene,
then choose **Run**. The editor writes a small language-specific entry point which calls
`ecs.loadScene` for the configured start scene.

::: tip
Run `neolove api` after upgrading NeoLOVE to refresh the tooling files for
the project's configured language.
:::

<!-- page: saves | Saves -->
# Saves

Global: `saves`

Keep progress, settings and high scores between launches. A save has a name and
contains a number, string, boolean or a table of them, so there is no file format
to design. Saves work the same in the editor and in exported games on desktop,
Android and the web.

## Example

This counts how often the game was started. Put it in the entry script (`main.*`;
native languages: `native/src/game.*`, keeping the generated registration files).

::: tabs
== Luau

`main.luau`:

```luau
local progress = saves.load("progress", { launches = 0, levels = { "forest" } })
progress.launches += 1
saves.save("progress", progress)
print("Launch", progress.launches)
```

== Python

`main.py`:

```python
from neolove import saves

progress = saves.load("progress", {"launches": 0, "levels": ["forest"]})
progress["launches"] += 1
saves.save("progress", progress)
print("Launch", progress["launches"])
```

== C#

`main.cs`:

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        dynamic progress = game.Saves.Load("progress",
            Engine.Table(("launches", 0), ("levels", new[] { "forest" })));
        progress.launches += 1;
        game.Saves.Save("progress", progress);
        game.Print("Launch", progress.launches);
    }
}
```

== JavaScript

`main.js`:

```javascript
const progress = saves.load("progress", { launches: 0, levels: ["forest"] });
progress.launches += 1;
saves.save("progress", progress);
print("Launch", progress.launches);
```

== TypeScript

`main.ts`:

```typescript
const progress = saves.load("progress", { launches: 0, levels: ["forest"] });
progress.launches += 1;
saves.save("progress", progress);
print("Launch", progress.launches);
```

== Rust

`native/src/game.rs`:

```rust
use neolove::api::saves;
use neolove::{record, Result};

pub fn start() -> Result<()> {
    let first = record([("launches", 0.into()), ("levels", vec!["forest"].into())]);
    let mut progress = saves()?.load("progress", None)?;
    if progress.is_nil() {
        saves()?.save("progress", first)?;
        progress = saves()?.load("progress", None)?;
    }
    let launches = progress.get("launches")?.as_i64() + 1;
    progress.set("launches", launches)?;
    saves()?.save("progress", progress)?;
    neolove::print(format!("Launch {launches}"));
    Ok(())
}
```

== C

`native/src/game.c`:

```c
#include "neolove_api.h"
#include <stdio.h>

void game_start(void *user) {
    (void)user;
    NeoApiSavesModule storage = neo_api_saves();
    if (!neo_api_saves_module_exists(storage, "progress")) {
        NeoValue level = neo_string("forest");
        NeoValue first[] = {
            neo_string("launches"), neo_int(0),
            neo_string("levels"), neo_array(&level, 1),
        };
        neo_api_saves_module_save(storage, "progress", neo_record(first, 2));
    }
    NeoValue progress = neo_api_saves_module_load(storage, "progress", neo_nil());
    int launches = (int)neo_to_int(neo_get(progress, "launches")) + 1;
    neo_set(progress, "launches", neo_int(launches));
    neo_api_saves_module_save(storage, "progress", progress);
    char message[32];
    snprintf(message, sizeof(message), "Launch %d", launches);
    neo_print(message);
}
```

== C++

`native/src/game.cpp`:

```cpp
#include "neolove_api.hpp"
#include <string>
using namespace neo::api;

extern "C" void game_start(void *) {
    if (!saves().exists("progress")) {
        saves().save("progress", neo::Value::record(
            {{"launches", 0}, {"levels", neo::Value::array({"forest"})}}));
    }
    neo::Value progress = saves().load("progress", nullptr);
    int launches = static_cast<int>(progress["launches"].number()) + 1;
    progress.set("launches", launches);
    saves().save("progress", progress);
    neo::print("Launch " + std::to_string(launches));
}
```
:::

## Reference

**Shared API contract (Luau type notation):**

```luau
export type SavesModule = {
    save: (name: string, data: any) -> (),
    load: (name: string, default: any?) -> any,
    exists: (name: string) -> boolean,
    delete: (name: string) -> boolean,
    list: () -> { string },
}
```

| Function | Returns | Behavior |
| --- | --- | --- |
| `saves.save(name, data)` | Nothing. | Replaces what had that name. If it fails, the earlier save stays as it was. |
| `saves.load(name, default?)` | What was saved. | Returns `default`, or nil without one, if there is no such save. The result is a new table each time, so changes to it are not saved until you call `save`. |
| `saves.exists(name)` | `boolean` | |
| `saves.delete(name)` | `false` if there was no such save. | |
| `saves.list()` | List of names. | Sorted by name. Useful for a menu of save slots. |

## Names

A name has 1 to 64 letters without accents, digits, `-` and `_`, such as `slot-1`.
Names that Windows reserves, such as `con`, are refused on every platform. Don't
use two names that differ only in upper and lower case: they are the same save on
Windows and macOS.

## What can be saved

- Numbers, strings and booleans come back exactly, including fractions, infinity
  and NaN. Strings must be valid UTF-8 text.
- Tables can contain other tables, up to 40 inside each other. Keys can be strings,
  numbers and booleans, so a sparse table such as `doors[17] = true` works.
- Functions, entities, components, images, sounds and buffers cannot be saved. The error
  names the place, such as `data.player.sword is a userdata`. Save the numbers and names
  you need to create them again.
- Vectors, colors and poses are saved as plain tables. They come back with their
  fields but without their methods, so make a new one of those fields.
- A table that contains itself raises an error. A table that is in two places is saved
  twice and comes back as two tables.

Add a field with a version number of your own if the contents may change in a
later release, and update old data after loading it.

## Where saves are kept

| Platform | Place |
| --- | --- |
| Project run from the editor or `neolove run` | `.neolove/saves/` in the project. Exports and new projects' Git repositories leave it out. |
| Exported desktop and Android games | `saves/` in the game's data folder. See `fs.getDataDirectory` in [File System API](filesystem.md). |
| Web | The browser's `localStorage`, usually limited to about 5 MB for the whole site. |
| iOS Simulator | In the app's web view. They last only until the app is closed, because each launch gets a new local address. |

Every save is a JSON file with the name of the save. The game writes a temporary
file first and then renames it, so a crash cannot leave half a save.

Web games on one site share their storage. Give each game its own `package.name` in
[neolove.toml](project-config.md): it keeps their saves apart, and lets a new
version find them at another address. Without a name, the address of the page
is used. The browser deletes saves when the player clears the site's data.

## Errors

`saves.load` raises an error for a save that is damaged or was written by a newer
version of the engine, and keeps the file. `saves.save` raises an error if the
disk or browser storage is full or cannot be written. Catch these errors where you
save and load, to tell the player and to go on without the save.

Players can read and change their saves. Check values that could break the game,
and don't trust them for online scores.

## Related pages

- [Save and load progress](recipe-save-load.md) shows how to write a file format
  of your own with `fs`.
- [Switch between scenes](recipe-scene-switching.md)

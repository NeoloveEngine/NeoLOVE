<!-- page: plugins | Plugins -->
# Plugins

Global: `plugins`. Commands also have `editor`.

A plugin adds something to a project: functions for your game, components, commands
for the editor, or all of them. You can install plugins that others published, and
write and publish your own in any of NeoLOVE's languages.

A plugin works in every project, whatever language the game is written in. A Python
game can use a plugin written in Rust, and the other way around.

For prefabs, assets and code that games only use when they ask for it, see
[Packages](packages.md).

## Install a plugin

In the editor, open the menu at the top left, choose **Plugins…**, then **Get more**.
Search, and click **Install**. You can also paste a GitHub repository, such as
`owner/name`, to install a plugin that the search does not find. If someone gave you a
plugin file, which ends in `.neoplugin`, click **Install a file…** under **In this
project**.

In a terminal, inside the project's folder:

```sh
neolove plugin search camera
neolove plugin add owner/screen-shake
neolove plugin update
```

:::warning
**Plugins run code on your computer, and nobody checks them.** They can do everything
that your own programs can. Install only what you trust. NeoLOVE makes sure that the
download is the file that the author published, but not that the file is harmless.
:::

Plugins are kept in the project's `plugins` folder, so they are part of the project
when you share it. `plugins/plugins.json` records where each one came from.

- **Switch a plugin off** with its checkbox. It does not run, and is left out of
  exported games.
- **Update** appears when there is a newer version.
- If you changed the files of a plugin that you installed, NeoLOVE does not update or
  remove it. In a terminal, `--force` does it anyway, and discards your changes.

## Use a plugin in a game

Some plugins do their work without any help. Others give you functions, which you get
with `plugins.require`:

::: tabs
== Luau

```luau
local shake = plugins.require("screen-shake")
shake.start(0.5)
```

== Python

```python
from neolove import plugins

shake = plugins.require("screen-shake")
shake.start(0.5)
```

== C#

```csharp
var shake = game.Plugins.Require("screen-shake");
shake.start(0.5);
```

== JavaScript

```javascript
const shake = plugins.require("screen-shake");
shake.start(0.5);
```

== TypeScript

```typescript
const shake = plugins.require("screen-shake");
shake.start(0.5);
```

== Rust

```rust
let shake = neolove::api::plugins()?.require("screen-shake")?;
shake.get("start")?.call((0.5,))?;
```

== C

```c
NeoValue shake = neo_api_plugins_module_require(neo_api_plugins(), "screen-shake");
NeoValue strength = neo_number(0.5);
neo_call(neo_get(shake, "start"), &strength, 1);
```

== C++

```cpp
auto shake = neo::api::plugins().require("screen-shake");
shake["start"](0.5);
```

:::

Components of a plugin are scripts in its folder. Add them to an entity like your own,
with **Add Component**.

**Shared API contract (Luau type notation):**

```luau
export type PluginsModule = {
	list: () -> { PluginInfo },
	has: (name: string) -> boolean,
	require: (name: string) -> any,
}

export type PluginInfo = {
	name: string,
	title: string,
	version: string,
	description: string,
	author: string,
	path: string,
}
```

`list` and `has` count only plugins that are switched on. `require` raises an error if
the project does not have the plugin.

## Write a plugin

In the Plugins window, click **New plugin** and give it a name of lowercase letters,
digits and dashes. In a terminal you can choose the language, too:

```sh
neolove plugin new screen-shake --language rust
```

This makes a small plugin that works, in `plugins/screen-shake`. A plugin in Luau has
these files:

| File | What it is for |
| --- | --- |
| `plugin.json` | Describes the plugin. |
| `main.luau` | Runs before the game starts. |
| `command.luau` | A command for the editor. |
| `README.md` | Tells people how to use it. |

### Describe it

```json
{
  "name": "screen-shake",
  "version": "1.0.0",
  "title": "Screen Shake",
  "description": "Shakes the camera when something heavy lands.",
  "author": "Your name",
  "license": "MIT",
  "repository": "your-name/screen-shake",
  "neolove": "0.1.0",
  "main": "main.luau",
  "commands": [
    {
      "title": "Create an entity",
      "script": "command.luau",
      "options": { "name": "New entity" }
    }
  ],
  "requires": { "tweens": "someone/tweens" }
}
```

| Field | Meaning |
| --- | --- |
| `name` | The name of its folder, and what games pass to `plugins.require`. |
| `version` | Three numbers. Raise it for every version that you publish. |
| `title`, `description`, `author`, `license` | Shown to people who look for plugins. |
| `repository` | The GitHub repository that it is published in. |
| `neolove` | The oldest version of NeoLOVE that it works with. |
| `main` | A script that runs before the game. Leave it out if there is nothing to run. |
| `commands` | What it adds to the editor's Tools menu. |
| `materials` | [Libraries of materials](#materials-for-the-editor) that it adds to the editor's material picker. |
| `requires` | Other plugins that it needs, with their repositories. They are installed along with it. |
| `dependencies` | [Packages](packages.md#versions) that it uses, with their versions. They are added along with it. |

Only `name` and `version` are needed until you publish. For code in Rust, C or C++,
write `"native"` instead of the name of a script.

### The main script

What `main` returns is what a game gets from `plugins.require`. These examples give
games a function called `greet`:

::: tabs
== Luau

```luau
return {
	greet = function()
		print("Hello")
	end,
}
```

== Python

```python
def greet():
    print("Hello")


exports = {"greet": greet}
```

== C#

```csharp
// In ScreenShake.cs. The class has the same name as the file.
public class ScreenShake
{
    public void Greet() => System.Console.WriteLine("Hello");
}
```

== JavaScript

```javascript
module.exports = {
    greet() { console.log("Hello"); },
};
```

== TypeScript

```typescript
module.exports = {
    greet() { console.log("Hello"); },
};
```

== Rust

```rust
native.export("greet", |_arguments| {
    neolove::print("Hello");
    Ok(Value::Nil)
});
```

== C

```c
static NeoValue greet(const NeoValue *arguments, size_t count, void *user) {
    neo_print("Hello");
    return neo_nil();
}

NEO_REGISTER {
    neo_export("greet", greet, NULL);
}
```

== C++

```cpp
NEO_REGISTER {
    neo::export_fn("greet", [](neo::Args) { neo::print("Hello"); });
}
```

:::

A plugin in Luau loads its own files with a path that starts with a dot, such as
`require("./camera")`.

### Commands for the editor

A command changes the scene that is open. It appears in the editor's **Tools** menu.
NeoLOVE calls the function `run` of its script, or the one that `function` names in
`plugin.json`. This one makes a row of rectangles:

::: tabs
== Luau

```luau
local Command = {}

function Command.run()
	for i = 1, editor.option("count") do
		local entity = editor.create("Box " .. i, { x = i * 60, y = 100 })
		editor.addComponent(entity, "Rect2D")
	end
	editor.message("Made a row")
end

return Command
```

== Python

```python
from neolove import editor


def run():
    for i in range(1, int(editor.option("count")) + 1):
        entity = editor.create(f"Box {i}", {"x": i * 60, "y": 100})
        editor.addComponent(entity, "Rect2D")
    editor.message("Made a row")
```

== C#

```csharp
// In RowCommand.cs.
using NeoLOVE;

public class RowCommand
{
    readonly GameContext game;
    public RowCommand(GameContext game) { this.game = game; }

    public void Run()
    {
        var editor = game.Editor;
        double count = (double)editor.Option("count");
        for (int i = 1; i <= count; i++)
        {
            double entity = editor.Create($"Box {i}", new { x = i * 60, y = 100 });
            editor.AddComponent(entity, "Rect2D");
        }
        editor.Message("Made a row");
    }
}
```

== JavaScript

```javascript
module.exports = {
    run() {
        for (let i = 1; i <= editor.option("count"); i++) {
            const entity = editor.create(`Box ${i}`, { x: i * 60, y: 100 });
            editor.addComponent(entity, "Rect2D");
        }
        editor.message("Made a row");
    },
};
```

== TypeScript

```typescript
module.exports = {
    run() {
        for (let i = 1; i <= editor.option("count"); i++) {
            const entity = editor.create(`Box ${i}`, { x: i * 60, y: 100 });
            editor.addComponent(entity, "Rect2D");
        }
        editor.message("Made a row");
    },
};
```

== Rust

```rust
native.export("run", |_arguments| {
    let editor = neolove::api::editor()?;
    for i in 1..=editor.option("count")?.as_i64() {
        let place = neolove::record([("x", Value::from(i * 60)), ("y", Value::from(100))]);
        let entity = editor.create(&format!("Box {i}"), Some(place), None)?;
        editor.add_component(entity, "Rect2D", None)?;
    }
    editor.message("Made a row")?;
    Ok(Value::Nil)
});
```

== C

```c
static NeoValue run(const NeoValue *arguments, size_t count, void *user) {
    NeoApiEditorModule editor = neo_api_editor();
    NeoApiOptionalNumber none = {0};
    int boxes = (int)neo_to_number(neo_api_editor_module_option(editor, "count"));
    for (int i = 1; i <= boxes; i++) {
        NeoValue place[] = {neo_string("x"), neo_number(i * 60), neo_string("y"), neo_number(100)};
        double entity = neo_api_editor_module_create(editor, "Box", neo_record(place, 2), none);
        neo_api_editor_module_add_component(editor, entity, "Rect2D", neo_nil());
    }
    neo_api_editor_module_message(editor, "Made a row");
    return neo_nil();
}
```

== C++

```cpp
neo::export_fn("run", [](neo::Args) {
    auto editor = neo::api::editor();
    int count = (int)editor.option("count").number();
    for (int i = 1; i <= count; i++) {
        auto place = neo::Value::record({{"x", i * 60}, {"y", 100}});
        double entity = editor.create("Box " + std::to_string(i), place);
        editor.add_component(entity, "Rect2D");
    }
    editor.message("Made a row");
});
```

:::

With `"options": { "count": 5 }` in `plugin.json`, the editor asks for the count before
it runs the command. An option is a number, a text or a yes-or-no value, like the value
that you give it there.

Everything that a command changes is undone in one step. If it fails, or you click
**Stop**, the scene stays as it was. The game itself is not running, so `ecs` and
other parts of a game are not useful in a command.

**Shared API contract (Luau type notation):**

```luau
export type EditorModule = {
	option: (name: string) -> any,
	sceneKind: () -> string,
	selection: () -> { number },
	select: (entities: { number }) -> (),
	entities: () -> { EditorEntity },
	entity: (entity: number) -> EditorEntity?,
	find: (name: string) -> number?,
	create: (name: string, fields: { [string]: any }?, parent: number?) -> number,
	change: (entity: number, fields: { [string]: any }) -> (),
	setParent: (entity: number, parent: number?) -> (),
	remove: (entity: number) -> (),
	addComponent: (entity: number, component: string, properties: { [string]: any }?) -> number,
	setComponent: (entity: number, index: number, properties: { [string]: any }) -> (),
	removeComponent: (entity: number, index: number) -> (),
	message: (text: string) -> (),
	fetchJson: (url: string) -> any,
	download: (url: string, path: string) -> (),
	unzip: (path: string, folder: string) -> { string },
	packImage: (path: string, channels: { [string]: any }) -> (),
	temporaryFolder: () -> string,
}

export type EditorEntity = {
	id: number,
	name: string,
	parent: number?,
	x: number,
	y: number,
	position_z: number,
	size_x: number,
	size_y: number,
	rotation: number,
	enabled: boolean,
	components: { EditorComponent },
}

export type EditorComponent = {
	name: string,
	properties: { [string]: any },
}
```

Entities are numbers here, not the entities of a running game. `index` is the place of
a component in the entity, counted from 1 in every language.

The last five functions get files from the internet. They wait until they are done, and
raise an error if they fail. Paths are in the project. Work on files in
`temporaryFolder()`, and copy what you want to keep. `packImage` makes a PNG from the
channels of other pictures: `{ r = "ao.jpg", g = "roughness.jpg", b = 0 }` puts the
brightness of one picture in red and that of another in green. Channels that you leave
out come from the picture `base`, or are 255.

### Materials for the editor

A plugin can add an online library to the editor's
[material picker](rendering-3d.md#the-material-picker). It gets a tab of its own, with
previews and search. Name it and its script in `plugin.json`:

```json
"materials": [{ "title": "Stones", "script": "stones.luau" }]
```

The script has two functions, and can use the module `editor`, like a command:

::: tabs
== Luau

```luau
local Stones = {}

function Stones.search(query, offset)
	local found = {}
	for _, stone in editor.fetchJson(`https://stones.example/list?q={query}&from={offset}`) do
		table.insert(found, {
			id = stone.id,
			name = stone.name,
			preview = stone.picture,
			path = `assets/materials/stones/{stone.id}.neomaterial`,
			download = stone.file,
		})
	end
	return found
end

function Stones.install(stone)
	editor.download(stone.download, stone.path)
	return stone.path
end

return Stones
```

== Python

```python
from neolove import editor


def search(query, offset):
    page = f"https://stones.example/list?q={query}&from={int(offset)}"
    return [
        {
            "id": stone["id"],
            "name": stone["name"],
            "preview": stone["picture"],
            "path": f"assets/materials/stones/{stone['id']}.neomaterial",
            "download": stone["file"],
        }
        for stone in editor.fetchJson(page)
    ]


def install(stone):
    editor.download(stone["download"], stone["path"])
    return stone["path"]


exports = {"search": search, "install": install}
```

:::

`search` returns the next materials after the first `offset`, and an empty list when
there are no more. `query` is empty until the person searches. A material has these
fields, and any others that `install` needs:

| Field | Meaning |
| --- | --- |
| `id` | Tells it apart from the others. The only one that is needed. |
| `name` | Shown below its picture. |
| `details` | Shown when the mouse is over it, such as its size and license. |
| `preview` | The address of a small picture, PNG or JPEG. |
| `path` | Where `install` puts it. If that file exists, it is used, and not installed again. |

`install` gets the material that was clicked, puts it in the project, and returns the
path of its `.neomaterial`. The plugin in `examples/plugins/ambientcg` is a complete one.

### Rust, C and C++

A native plugin has its own `native` folder, and becomes a library of its own: a DLL on
Windows, an `.so` on Linux and a `.dylib` on a Mac. [Native code](native-code.md)
describes that folder. NeoLOVE compiles it when it is needed.

People who install the plugin do not need a compiler if the plugin file has the library for
their system. Packing and publishing add the one for the system that you are on. To add
others, publish the same version again on each system, from the same files. On a system
without a library, NeoLOVE compiles the code, which needs the
[language's tools](programming-languages.md).

Games with a native plugin can't be exported for the web or for phones.

## Publish a plugin

Plugins are published on GitHub, in a public repository of your own. You need a GitHub
account and GitHub's program [gh](https://cli.github.com). Sign in once with
`gh auth login`.

1. Fill in `description`, `author`, `license` and `repository` in `plugin.json`.
2. Look at the plugin's folder. Everything in it is published, except files and folders
   whose names start with a dot, and what is made while compiling.
3. Publish it:

```sh
neolove plugin publish screen-shake --create
```

`--create` makes the repository, for everyone to see. Leave it out if the repository
exists. NeoLOVE makes a release with the plugin in it, and gives the repository the topic
`neolove-plugin`, which is how others find it. It can take a few minutes until the
search shows it.

For the next version, raise `version` and publish again. A version that is published can't
be replaced, except to add native libraries for other systems.

To give someone a plugin without publishing it, pack it and send them the file.
They install it with `neolove plugin add screen-shake.neoplugin`.

```sh
neolove plugin pack screen-shake
```

## Command reference

| Command | What it does |
| --- | --- |
| `neolove plugin` | Lists the plugins of the project. |
| `neolove plugin search [words]` | Looks for published plugins. |
| `neolove plugin add <plugin>` | Installs `owner/name`, `owner/name@1.2.3`, a `.neoplugin` file or a folder. |
| `neolove plugin update [name]` | Updates one plugin, or all of them. |
| `neolove plugin remove <name>` | Removes an installed plugin. |
| `neolove plugin enable <name>` and `disable <name>` | Switches it on or off. |
| `neolove plugin new <name>` | Starts a new plugin. |
| `neolove plugin run <name> [command] --scene <file> [option=value]` | Runs a command on a scene file. |
| `neolove plugin pack <name>` | Writes a `.neoplugin` file. |
| `neolove plugin publish <name>` | Publishes it on GitHub. |

## Related pages

- [Packages](packages.md)
- [Programming languages](programming-languages.md)
- [Native code](native-code.md)
- [Editor](editor.md)

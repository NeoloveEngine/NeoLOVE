<!-- page: plugins | Plugins -->
# Plugins

Global: `plugins`. Commands also have `editor`, and windows have `editor` and `panel`.

A plugin adds something to a project: functions for your game, components, commands
and windows for the editor, or all of them. You can install plugins that others published, and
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
| `windows` | [Windows](#windows-in-the-editor) that it adds to the editor. |
| `libraries` | [Libraries of assets](#libraries-of-assets) that windows such as **Get Assets** search. |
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
	fetchJson: (url: string, options: { [string]: any }?) -> any,
	fetchText: (url: string, options: { [string]: any }?) -> string,
	download: (url: string, path: string, options: { [string]: any }?) -> (),
	unzip: (path: string, folder: string) -> { string },
	packImage: (path: string, channels: { [string]: any }) -> (),
	convertImage: (path: string, target: string) -> (),
	temporaryFolder: () -> string,
	start: (functionName: string, argument: any?, script: string?) -> number,
	job: (job: number) -> EditorJob,
	stop: (job: number) -> (),
	useLabel: (path: string) -> string?,
	use: (path: string, entities: { number }?) -> (),
	showFile: (path: string) -> (),
	openPage: (address: string) -> (),
	findPlugins: (query: string?) -> (),
	place: () -> string,
	close: () -> (),
	libraries: () -> { EditorLibrary },
	searchLibrary: (library: number, search: { [string]: any }) -> number,
	assetDetails: (library: number, asset: any) -> number,
	installAsset: (library: number, assetType: string, asset: any, choice: string?) -> number,
	installedAsset: (library: number, assetType: string, asset: string) -> EditorInstalledAsset,
	licenseTerms: (license: string) -> EditorLicenseTerms,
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

The functions after `start` are for [windows](#windows-in-the-editor). In a command they raise
an error.

Those from `fetchJson` to `temporaryFolder` get files from the internet and prepare them.
They wait until they are done, and raise an error if they fail. Paths are in the project. Work on files in
`temporaryFolder()`, and copy what you want to keep.

- `fetchJson`, `fetchText` and `download` can have a table of options: `headers`, with
  names and texts, and `cache`, for how many seconds an earlier answer will do. Give
  lists that rarely change a `cache`, to be easy on the site.
- `unzip` changes names that some systems can't have, and returns the new ones.
- `packImage` makes a PNG from the channels of other pictures: `{ r = "ao.jpg",
  g = "roughness.jpg", b = 0 }` puts the brightness of one picture in red and that of
  another in green. Channels that you leave out come from the picture `base`, or are 255.
- `convertImage` turns a picture into a `.png`, `.jpg` or `.hdr`. It also reads `.exr`.

### Windows in the editor

A plugin can have windows of its own. Name them in `plugin.json`:

```json
"windows": [
  {
    "title": "Row of Things",
    "script": "window.luau",
    "icon": "grid",
    "width": 320,
    "height": 260
  }
]
```

| Field | Meaning |
| --- | --- |
| `title` | The name of the window, and of its item in the **Tools** menu. |
| `script` | The script that draws it, or `"native"`. |
| `function` | The function that draws it. It is `draw` unless you name another one. |
| `description` | A few words that are shown next to its item. |
| `icon` | One of the icons that are listed below. |
| `width`, `height` | How large it is at first. 460 by 560 unless you say something else. |
| `places` | Where else it can be opened: `project` adds it to the Project panel, and `materials` to the [material picker](rendering-3d.md#the-material-picker). |

The script has a function `draw`, which says what is in the window now. NeoLOVE calls it
when the window opens, and again after every click and every change. There is nothing to
connect and nothing to update: a button returns `true` when it was clicked, and a field
returns its new value. This window adds a row of entities:

::: tabs
== Luau

```luau
local Window = {}

local name, count = "Crate", 3

function Window.draw()
	name = panel.input("Name", name)
	count = panel.slider("How many", count, { min = 1, max = 20, step = 1 })
	if panel.button("Add them", { icon = "add", primary = true }) then
		for i = 1, count do
			editor.create(`{name} {i}`, { x = i * 60, y = 100 })
		end
		editor.message("Added them")
	end
	panel.text(`{#editor.entities()} entities in the scene`, { color = "dim" })
end

return Window
```

== Python

```python
from neolove import editor, panel

name, count = "Crate", 3


def draw():
    global name, count
    name = panel.input("Name", name)
    count = panel.slider("How many", count, {"min": 1, "max": 20, "step": 1})
    if panel.button("Add them", {"icon": "add", "primary": True}):
        for i in range(1, int(count) + 1):
            editor.create(f"{name} {i}", {"x": i * 60, "y": 100})
        editor.message("Added them")
    panel.text(f"{len(editor.entities())} entities in the scene", {"color": "dim"})
```

== C#

```csharp
// In RowWindow.cs.
using NeoLOVE;

public class RowWindow
{
    readonly GameContext game;
    string name = "Crate";
    double count = 3;
    public RowWindow(GameContext game) { this.game = game; }

    public void Draw()
    {
        var (editor, panel) = (game.Editor, game.Panel);
        name = panel.Input("Name", name);
        count = panel.Slider("How many", count, new { min = 1, max = 20, step = 1 });
        if (panel.Button("Add them", new { icon = "add", primary = true }))
        {
            for (int i = 1; i <= count; i++)
                editor.Create($"{name} {i}", new { x = i * 60, y = 100 });
            editor.Message("Added them");
        }
        panel.Text($"{editor.Entities().Length} entities in the scene", new { color = "dim" });
    }
}
```

== JavaScript

```javascript
let name = "Crate";
let count = 3;

module.exports = {
    draw() {
        name = panel.input("Name", name);
        count = panel.slider("How many", count, { min: 1, max: 20, step: 1 });
        if (panel.button("Add them", { icon: "add", primary: true })) {
            for (let i = 1; i <= count; i++) {
                editor.create(`${name} ${i}`, { x: i * 60, y: 100 });
            }
            editor.message("Added them");
        }
        panel.text(`${[...editor.entities()].length} entities in the scene`, { color: "dim" });
    },
};
```

== TypeScript

```typescript
let name = "Crate";
let count = 3;

module.exports = {
    draw() {
        name = panel.input("Name", name);
        count = panel.slider("How many", count, { min: 1, max: 20, step: 1 });
        if (panel.button("Add them", { icon: "add", primary: true })) {
            for (let i = 1; i <= count; i++) {
                editor.create(`${name} ${i}`, { x: i * 60, y: 100 });
            }
            editor.message("Added them");
        }
        panel.text(`${[...editor.entities()].length} entities in the scene`, { color: "dim" });
    },
};
```

== Rust

```rust
let mut name = String::from("Crate");
let mut count = 3.0;
native.export("draw", move |_arguments| {
    let (editor, panel) = (neolove::api::editor()?, neolove::api::panel()?);
    let range = [("min", 1.0), ("max", 20.0), ("step", 1.0)];
    let range = neolove::record(range.map(|(name, value)| (name, Value::from(value))));
    name = panel.input("Name", &name, None)?;
    count = panel.slider("How many", count, Some(range))?;
    if panel.button("Add them", None)? {
        for i in 1..=count as i64 {
            let place = neolove::record([("x", Value::from(i * 60)), ("y", Value::from(100))]);
            editor.create(&format!("{name} {i}"), Some(place), None)?;
        }
        editor.message("Added them")?;
    }
    let entities = editor.entities()?.len();
    panel.text(format!("{entities} entities in the scene"), None)?;
    Ok(Value::Nil)
});
```

== C

```c
static char name[64] = "Crate";
static double count = 3;

static NeoValue draw(const NeoValue *arguments, size_t argument_count, void *user) {
    NeoApiEditorModule editor = neo_api_editor();
    NeoApiPanelModule panel = neo_api_panel();
    NeoApiOptionalNumber none = {0};
    NeoValue range[] = {neo_string("min"), neo_number(1), neo_string("max"), neo_number(20), neo_string("step"), neo_number(1)};
    char text[96];
    (void)arguments; (void)argument_count; (void)user;
    snprintf(text, sizeof text, "%s", neo_api_panel_module_input(panel, "Name", name, neo_nil()));
    snprintf(name, sizeof name, "%.63s", text);
    count = neo_api_panel_module_slider(panel, "How many", count, neo_record(range, 3));
    if (neo_api_panel_module_button(panel, "Add them", neo_nil())) {
        for (int i = 1; i <= count; i++) {
            NeoValue place[] = {neo_string("x"), neo_number(i * 60), neo_string("y"), neo_number(100)};
            snprintf(text, sizeof text, "%s %d", name, i);
            neo_api_editor_module_create(editor, text, neo_record(place, 2), none);
        }
        neo_api_editor_module_message(editor, "Added them");
    }
    int entities = (int)neo_table_len(neo_api_editor_module_entities(editor).raw);
    snprintf(text, sizeof text, "%d entities in the scene", entities);
    neo_api_panel_module_text(panel, neo_string(text), neo_nil());
    return neo_nil();
}

NEO_REGISTER {
    neo_export("draw", draw, NULL);
}
```

== C++

```cpp
static std::string name = "Crate";
static double count = 3;

NEO_REGISTER {
    neo::export_fn("draw", [](neo::Args) {
        auto editor = neo::api::editor();
        auto panel = neo::api::panel();
        name = panel.input("Name", name);
        count = panel.slider("How many", count, neo::Value::record({{"min", 1}, {"max", 20}, {"step", 1}}));
        if (panel.button("Add them", neo::Value::record({{"icon", "add"}, {"primary", true}}))) {
            for (int i = 1; i <= count; i++) {
                auto place = neo::Value::record({{"x", i * 60}, {"y", 100}});
                editor.create(name + " " + std::to_string(i), place);
            }
            editor.message("Added them");
        }
        auto text = std::to_string(editor.entities().size()) + " entities in the scene";
        panel.text(text, neo::Value::record({{"color", "dim"}}));
    });
}
```

:::

A window works on the scene that is open now, with the same functions as a command. What
it changes in one drawing is undone in one step, and nothing changes if `draw` fails.

While you write a window, leave it open: it starts again when you save one of the plugin's
files. If the script has an error, the window shows it. The script runs in a process of
its own, so the editor goes on if it hangs. Its variables stay as they are until the
window is closed.

**Shared API contract (Luau type notation):**

```luau
export type PanelModule = {
	text: (text: any, options: { [string]: any }?) -> (),
	button: (label: string, options: { [string]: any }?) -> boolean,
	input: (label: string, value: string, options: { [string]: any }?) -> string,
	search: (label: string, value: string, options: { [string]: any }?) -> string,
	number: (label: string, value: number, options: { [string]: any }?) -> number,
	slider: (label: string, value: number, options: { [string]: any }?) -> number,
	checkbox: (label: string, value: boolean, options: { [string]: any }?) -> boolean,
	dropdown: (label: string, value: any, choices: { any }, options: { [string]: any }?) -> any,
	tabs: (name: string, value: any, choices: { any }, options: { [string]: any }?) -> any,
	grid: (name: string, items: { any }, options: { [string]: any }?) -> any,
	list: (name: string, items: { any }, options: { [string]: any }?) -> any,
	wantsMore: (name: string) -> boolean,
	image: (source: string, options: { [string]: any }?) -> (),
	badge: (text: string, options: { [string]: any }?) -> (),
	link: (label: string, address: string, options: { [string]: any }?) -> (),
	listen: (source: string, options: { [string]: any }?) -> (),
	progress: (part: number?, options: { [string]: any }?) -> (),
	notice: (title: string, text: string?, icon: string?) -> (),
	separator: () -> (),
	space: (size: number?) -> (),
	row: (content: () -> (), options: { [string]: any }?) -> (),
	column: (content: () -> (), options: { [string]: any }?) -> (),
	box: (content: () -> (), options: { [string]: any }?) -> (),
	scroll: (content: () -> (), options: { [string]: any }?) -> (),
	section: (title: string, content: () -> (), options: { [string]: any }?) -> (),
	title: (title: string) -> (),
	width: () -> number,
	height: () -> number,
	refresh: (seconds: number) -> (),
}

export type EditorJob = {
	running: boolean,
	stopped: boolean,
	error: string?,
	result: any,
	received: number,
	part: number?,
}

export type EditorLibrary = {
	id: number,
	title: string,
	website: string,
	types: { string },
}

export type EditorInstalledAsset = {
	folder: string,
	installed: boolean,
	main: string?,
	files: { string },
}

export type EditorLicenseTerms = {
	meaning: string,
	color: string,
}
```

`panel` has the parts of a window. They go below each other, in the order of the calls, and
those inside `row` next to each other. Grids, `scroll` and `notice` take the height that is
left. The editor remembers a button or a field by its label. If a label changes or is
empty, give it an `id` in its options.

| Options of | What they are |
| --- | --- |
| All | `id`, and `width` in pixels, for a part in a row |
| `text` | `size`: `small`, `normal`, `large` or `title`. `color`. `lines`, after which it is cut off. |
| `button` | `icon`, `tooltip`, `primary` for the most important one, `compact` for only the icon, `active`, and `disabled`: `true`, or a text that says why |
| `input`, `search`, `number`, `slider`, `checkbox`, `dropdown` | `hint` in an empty field, `tooltip`, `label` instead of the first argument. Numbers have `min`, `max` and `step`. |
| `tabs` | `vertical`, `compact` |
| `grid`, `list` | `selected`, the `id` of an item. `more`: `true` if `wantsMore` should tell you when the person scrolls to the end. For `grid` also `size`, the width of a tile. |
| `image` | `height`, and `icon`, which is shown until the picture is there |
| `badge`, `progress` | `color`. `progress` also has `text`. |
| `row`, `column`, `box`, `scroll`, `section` | `height`, and `gap` between the parts. `section` also has `open`. |

Colors are `good`, `info`, `warning`, `bad`, `dim`, `accent`, or `#rrggbb`. A dropdown, tabs, a
grid and a list have items: texts, or tables with `id` and `name`. Those of a grid and
a list can also have `icon`, `image`, `tooltip`, `badge`, `badgeColor`, `check` and
`progress`.

**Work that takes long** must not happen in `draw`, because the window waits for it. Start
it with `editor.start`, and look at it with `editor.job` in the next drawings, which come by
themselves when there is news:

::: tabs
== Luau

```luau
local Window = {}

local job: number?

function Window.load(address)
	return editor.fetchText(address)
end

function Window.draw()
	if panel.button("Load the news") then
		job = editor.start("load", "https://stones.example/news")
	end
	if not job then
		return
	end
	local now = editor.job(job)
	if now.running then
		panel.progress(now.part)
	elseif now.error then
		panel.text(now.error, { color = "bad" })
	else
		panel.text(now.result)
	end
end

return Window
```

== Python

```python
from neolove import editor, panel

job = None


def load(address):
    return editor.fetchText(address)


def draw():
    global job
    if panel.button("Load the news"):
        job = editor.start("load", "https://stones.example/news")
    if job is None:
        return
    now = editor.job(job)
    if now.running:
        panel.progress(now.part)
    elif now.error:
        panel.text(now.error, {"color": "bad"})
    else:
        panel.text(now.result)
```

== C#

```csharp
// In NewsWindow.cs.
using NeoLOVE;

public class NewsWindow
{
    readonly GameContext game;
    double? job;
    public NewsWindow(GameContext game) { this.game = game; }

    public string Load(string address) => game.Editor.FetchText(address);

    public void Draw()
    {
        var (editor, panel) = (game.Editor, game.Panel);
        if (panel.Button("Load the news"))
            job = editor.Start("load", "https://stones.example/news");
        if (job == null) return;
        var now = editor.Job(job.Value);
        if (now.Running) panel.Progress(now.Part);
        else if (now.Error != null) panel.Text(now.Error, new { color = "bad" });
        else panel.Text(now.Result);
    }
}
```

== JavaScript

```javascript
let job = null;

module.exports = {
    load(address) {
        return editor.fetchText(address);
    },
    draw() {
        if (panel.button("Load the news")) {
            job = editor.start("load", "https://stones.example/news");
        }
        if (job === null) return;
        const now = editor.job(job);
        if (now.running) {
            panel.progress(now.part);
        } else if (now.error) {
            panel.text(now.error, { color: "bad" });
        } else {
            panel.text(now.result);
        }
    },
};
```

== TypeScript

```typescript
let job: number | null = null;

module.exports = {
    load(address: string) {
        return editor.fetchText(address);
    },
    draw() {
        if (panel.button("Load the news")) {
            job = editor.start("load", "https://stones.example/news");
        }
        if (job === null) return;
        const now = editor.job(job);
        if (now.running) {
            panel.progress(now.part);
        } else if (now.error) {
            panel.text(now.error, { color: "bad" });
        } else {
            panel.text(now.result);
        }
    },
};
```

:::

`start` runs the function in a process of its own. It gets a copy of the argument, does not
see the variables of the window, and has no scene to change. What it returns is `result`.
Both can be numbers, texts, booleans and tables of these. Jobs go on when the window is
closed, and the window finds their results when it is opened again.

Other functions of `editor` that only windows have:

| Function | What it does |
| --- | --- |
| `useLabel(path)`, `use(path)` | Put a file to use where it fits: a material on the selected parts, a picture in the scene, a font in the selected texts. `useLabel` says what `use` would do, or returns nothing if it can do nothing. |
| `showFile(path)`, `openPage(address)`, `findPlugins(query)` | Open the Project panel, a web page, or the Plugins window. |
| `place()` | Where the window was opened: `menu`, `project` or `materials`. |
| `close()` | Closes the window. |
| `libraries()`, `searchLibrary`, `assetDetails`, `installAsset`, `installedAsset`, `licenseTerms` | Use the [libraries of assets](#libraries-of-assets) of all plugins. `searchLibrary`, `assetDetails` and `installAsset` return a job. |

The plugin in `examples/plugins/assets` is a large example: its window is
[Get Assets](get-assets.md).

**Icons:** `add`, `back`, `bolt`, `build`, `check`, `close`, `cloud`, `code`, `color`, `copy`,
`cube`, `delete`, `dice`, `down`, `download`, `edit`, `error`, `extension`, `file`,
`folder`, `font`, `globe`, `grid`, `help`, `history`, `image`, `light`, `link`, `list`,
`lock`, `magic`, `music`, `next`, `pause`, `play`, `refresh`, `save`, `search`,
`settings`, `sound`, `stop`, `sun`, `text`, `texture`, `tree`, `tune`, `up`, `view`,
`warning`.

### Libraries of assets

A plugin can add online libraries of assets. The [Get Assets](get-assets.md) window of the
plugin **Free Assets** shows those of all plugins, and so can a window of your own. Name them
in `plugin.json`:

```json
"libraries": [
  {
    "title": "Stones",
    "script": "stones.luau",
    "types": ["material", "sound"],
    "website": "https://stones.example"
  }
]
```

`types` says what the library has: `sprite` for pictures in 2D, `material`, `texture`,
`model`, `hdri` for skies, `sound`, `music` and `font`. The script has two functions, and
can use the module `editor`, like a command:

::: tabs
== Luau

```luau
local Stones = {}

function Stones.search(query, offset, options)
	local found = {}
	for _, stone in editor.fetchJson(`https://stones.example/{options.type}?q={query}&from={offset}`) do
		table.insert(found, {
			id = stone.id,
			name = stone.name,
			author = stone.artist,
			license = "CC-BY 4.0",
			page = `https://stones.example/{stone.id}`,
			preview = stone.picture,
			download = stone.file,
		})
	end
	return found
end

function Stones.install(stone)
	editor.download(stone.download, `{stone.folder}/{stone.id}.zip`)
	editor.unzip(`{stone.folder}/{stone.id}.zip`, stone.folder)
	fs.removeFile(`{stone.folder}/{stone.id}.zip`)
end

return Stones
```

== Python

```python
from neolove import editor, fs


def search(query, offset, options):
    page = f"https://stones.example/{options['type']}?q={query}&from={int(offset)}"
    return [
        {
            "id": stone["id"],
            "name": stone["name"],
            "author": stone["artist"],
            "license": "CC-BY 4.0",
            "page": f"https://stones.example/{stone['id']}",
            "preview": stone["picture"],
            "download": stone["file"],
        }
        for stone in editor.fetchJson(page)
    ]


def install(stone):
    archive = f"{stone['folder']}/{stone['id']}.zip"
    editor.download(stone["download"], archive)
    editor.unzip(archive, stone["folder"])
    fs.removeFile(archive)


exports = {"search": search, "install": install}
```

:::

`search(query, offset, options)` returns the next assets after the first `offset`, and an
empty list when there are no more. `query` is empty until the person searches.
`options.type` is one of the library's types. `options.license` is `any`, `credit` for
licenses that ask for credit at most, or `free` for those that do not ask for that
either. NeoLOVE leaves out assets with other licenses, so a library only needs this if its
site can search for them.

An asset has these fields, and any others that `install` needs:

| Field | Meaning |
| --- | --- |
| `id` | Tells it apart from the others. The only one that is needed. |
| `name` | Shown below its picture. |
| `author`, `license`, `page` | Who made it, its license, such as `CC-BY 4.0`, and the address of its page. Put commas between several licenses. Leave out what the site does not say. |
| `credit` | How the author wants to be credited, if the site says. |
| `details`, `description` | A short line, such as its category, and a longer text. |
| `preview` | The address of a small picture. |
| `sound` | The address of something to listen to. |
| `choices`, `choice` | Versions to choose from, such as sizes: a list of `{ id = "2k", name = "2K · 5 MB" }`, and the `id` of the one to start with. |
| `more` | `true` if the function `details` knows more. |

`install(asset)` gets the asset that the person wants. It puts files in `asset.folder`,
which is empty, and the editor then gives them their place in the project. `asset.choice`
is the choice of the person, and `asset.type` the type. It can return the path of the most
important file; otherwise the editor finds it. It must not write the license or the
author to a file, because the editor does that for every library.

A third function, `details(asset)`, is only called for assets with `more`, when the person
opens one. It returns a table of fields to add or to replace. Use it for what the site
does not say in its list.

Many people will use the site through your library. Ask only for what the person wants to
see, look at the site's terms and its `robots.txt`, and never claim a license that the
site does not name. The plugin in `examples/plugins/assets` is a complete one.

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
- [Get assets](get-assets.md)
- [Editor](editor.md)

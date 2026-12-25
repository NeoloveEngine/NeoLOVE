<!-- page: packages | Packages -->
# Packages

Global: `packages`.

A package is a library that you can use in any project. It can hold scripts, components,
prefabs, scenes, pictures, sounds, models and materials. Make one from files of a game,
keep it on your computer for your next games, or share it with others.

A package works whatever language a game is written in. A Python game can use a library
written in Luau, and place prefabs whose components are in C#. A package can be for 2D
projects, for 3D projects, or for both.

Packages and [plugins](plugins.md) are not the same. A **package** is content and code
that a game uses. A **plugin** adds tools to the editor, or changes how the game runs
without being asked.

## Add a package

In the editor, open the menu at the top left and choose **Packages…**. It has three
lists:

| List | What is in it |
| --- | --- |
| **In this project** | The packages that this project has. |
| **My library** | Packages that you keep on this computer. |
| **Get more** | Packages that others published on GitHub. |

Choose a package and click **Add to this project**. If someone sent you a file that ends
in `.neopackage`, click **Install a file…**. In a terminal, inside the project's folder:

```sh
neolove package add toolbox.neopackage
neolove package search inventory
neolove package add owner/inventory
```

Other packages that it needs are added along with it.

:::warning
**Packages contain code, and nobody checks it.** When your game runs, it can do everything
that your own code can. Install only what you trust. NeoLOVE makes sure that the download
is the file that the author published, but not that the file is harmless.
:::

Packages are kept in the project's `packages` folder, so they are part of the project when
you share it. `packages/packages.json` records where each one came from.

## Use what is in it

Choose a package under **In this project** to see its contents:

- **Place** puts a prefab where you are looking in the scene. It stays linked to the
  prefab, like those of your own. You can also drag the file out of the package's folder.
- **Add** puts a component on the selected entity. The components of packages are under
  **Add Component**, too, with the name of the package behind theirs.
- Pictures, sounds, models and materials can be chosen in the Inspector like your own.

### In a script

`packages.require` gives you what a package's main script offers, and `packages.spawn`
puts one of its prefabs in the game. These examples use the two packages in NeoLOVE's
folder [examples/packages](https://github.com/NeoloveEngine/NeoLOVE/tree/main/examples/packages):

::: tabs
== Luau

```luau
local toolbox = packages.require("toolbox")
print(toolbox.clock(125)) -- 2:05

packages.spawn("collectibles", "prefabs/coin", nil, { x = 200, y = 90 })
```

== Python

```python
from neolove import packages

toolbox = packages.require("toolbox")
print(toolbox.clock(125))  # 2:05

packages.spawn("collectibles", "prefabs/coin", None, {"x": 200, "y": 90})
```

== C#

```csharp
var toolbox = game.Packages.Require("toolbox");
Console.WriteLine(toolbox.clock(125)); // 2:05

game.Packages.Spawn("collectibles", "prefabs/coin", null, new { x = 200, y = 90 });
```

== JavaScript

```javascript
const toolbox = packages.require("toolbox");
console.log(toolbox.clock(125)); // 2:05

packages.spawn("collectibles", "prefabs/coin", null, { x: 200, y: 90 });
```

== TypeScript

```typescript
const toolbox: any = packages.require("toolbox");
console.log(toolbox.clock(125)); // 2:05

packages.spawn("collectibles", "prefabs/coin", null, { x: 200, y: 90 });
```

== Rust

```rust
let packages = neolove::api::packages()?;
let time = packages.require("toolbox")?.get("clock")?.call((125,))?;

let place = neolove::record([("x", Value::from(200)), ("y", Value::from(90))]);
packages.spawn("collectibles", "prefabs/coin", None, Some(place))?;
```

== C

```c
NeoApiPackagesModule packages = neo_api_packages();
NeoValue seconds = neo_number(125);
NeoValue toolbox = neo_api_packages_module_require(packages, "toolbox");
NeoValue time = neo_call(neo_get(toolbox, "clock"), &seconds, 1);

NeoValue place[] = {neo_string("x"), neo_number(200), neo_string("y"), neo_number(90)};
neo_api_packages_module_spawn(packages, "collectibles", "prefabs/coin",
                              neo_api_entity_none(), neo_record(place, 2));
```

== C++

```cpp
auto packages = neo::api::packages();
auto time = packages.require("toolbox")["clock"](125);

packages.spawn("collectibles", "prefabs/coin", {},
               neo::Value::record({{"x", 200}, {"y", 90}}));
```

:::

`packages.path` gives the path of a file in a package, for every function that takes one:

::: tabs
== Luau

```luau
local coin = assets.loadSound(packages.path("collectibles", "sounds/coin.wav"))
```

== Python

```python
from neolove import assets, packages

coin = assets.loadSound(packages.path("collectibles", "sounds/coin.wav"))
```

== C#

```csharp
var coin = game.Assets.LoadSound(game.Packages.Path("collectibles", "sounds/coin.wav"));
```

== JavaScript

```javascript
const coin = assets.loadSound(packages.path("collectibles", "sounds/coin.wav"));
```

== TypeScript

```typescript
const coin = assets.loadSound(packages.path("collectibles", "sounds/coin.wav"));
```

== Rust

```rust
let path = neolove::api::packages()?.path("collectibles", Some("sounds/coin.wav"))?;
let coin = neolove::api::assets()?.load_sound(&path)?;
```

== C

```c
const char *path = neo_api_packages_module_path(
    neo_api_packages(), "collectibles", "sounds/coin.wav");
NeoApiSoundHandle coin = neo_api_assets_module_load_sound(neo_api_assets(), path);
```

== C++

```cpp
auto path = neo::api::packages().path("collectibles", "sounds/coin.wav");
auto coin = neo::api::assets().load_sound(path);
```

:::

A package's main script runs once, when the game first asks for it.
`packages.require("toolbox/motion.luau")` loads another script of the package instead.

**Shared API contract (Luau type notation):**

```luau
export type PackagesModule = {
	list: () -> { PackageInfo },
	has: (name: string) -> boolean,
	require: (name: string) -> any,
	path: (name: string, file: string?) -> string,
	files: (name: string, folder: string?) -> { string },
	spawn: (name: string, prefab: string, parent: Entity?, fields: { [string]: any }?) -> Entity,
}

export type PackageInfo = {
	name: string,
	title: string,
	version: string,
	description: string,
	author: string,
	path: string,
}
```

| Function | What it does |
| --- | --- |
| `list()` | The packages of the project. |
| `has(name)` | Whether the project has a package. |
| `require(name)` | What its main script offers, or the script after the name's slash. |
| `path(name, file)` | The project path of a file in it. Without `file`, the path of its folder. |
| `files(name, folder)` | The paths of all its files, or of those in one of its folders. |
| `spawn(name, prefab, parent, fields)` | Puts a prefab in the game. `fields` are set on its first entity before its components start. Without `parent`, it is at the top, in `ecs.root`. |

All of them except `list` and `has` raise an error that says what is missing if the
project does not have the package or the file.

## Make a package from your project

1. In the project panel, right-click a prefab, a script, a folder or any other file, and
   choose **Export as package…**.
2. NeoLOVE finds everything that the file needs: the scripts of a prefab, their
   pictures and sounds, the textures of a material, and so on. The list says what each
   file is used by. **Add files…** adds more.
3. Give the package a name and a version. If other scripts should use one of its scripts,
   choose that as **Main script**.
4. Click **Add to my library** to have it in your other projects, or **Save a file…** to
   send it to someone.

Your project stays as it is. In the package, the paths in scenes, prefabs, materials and
scripts are changed so that they work in every project.

NeoLOVE finds paths that are written out, such as `"images/coin.png"`, and folders to which
a script adds the rest, such as `"images/walk_" .. frame .. ".png"`. It can't know paths
that a script puts together in other ways. Use `packages.path` for those, and try the
package in an empty project.

In a terminal, `neolove package export space-kit prefabs/ship.neoprefab` does the same. It
writes the file and adds it to your library.

## Write a package

Click **New package** in the Packages window, or choose the language, too, in a terminal:

```sh
neolove package new space-kit --language python
```

This makes a small package that works, in `packages/space-kit`. Put scripts, prefabs and
assets in that folder, and use them in the project while you work on them.

### Describe it

`package.json` describes the package:

```json
{
  "name": "space-kit",
  "version": "1.0.0",
  "title": "Space Kit",
  "description": "Ships, asteroids and engines that glow.",
  "author": "Your name",
  "license": "MIT",
  "repository": "your-name/space-kit",
  "main": "main.luau",
  "kinds": ["2d"],
  "icon": "icon.png",
  "dependencies": {
    "toolbox": "^1.0.0",
    "tweens": "someone/tweens@^2.1.0"
  }
}
```

| Field | Meaning |
| --- | --- |
| `name` | The name of its folder, and what games pass to `packages.require`. |
| `version` | Three numbers. Raise it for every version that you share. |
| `title`, `description`, `author`, `license` | Shown to people who look for packages. |
| `repository` | The GitHub repository that it is published in. |
| `neolove` | The oldest version of NeoLOVE that it works with. |
| `main` | The script that `packages.require` runs, or `"native"` for code in Rust, C or C++. Leave it out if there is nothing to offer. |
| `kinds` | The kinds of projects it works in: `"2d"`, `"3d"` or `"native"`. Without it, all of them. |
| `icon` | A PNG picture for the Packages window. |
| `dependencies` | Other packages that it needs, with the versions that suit it. |

Only `name` and `version` are needed until you publish.

What `main` returns is what games get. It works like
[the main script of a plugin](plugins.md#the-main-script), in all eight languages.

### Paths in a package

A package is always in `packages/<name>`, so scenes, prefabs and scripts can use whole
paths, such as `packages/space-kit/images/ship.png`. Scripts in Luau, Python, JavaScript
and TypeScript can also load the scripts next to them, with `require("./engine")` or, in
Python, `from .engine import start`.

C# classes of a project and all its packages are compiled together. Two classes can't have
the same name, so NeoLOVE refuses a package with a class that the project has already. Put
yours in a namespace.

### Versions

| In `dependencies` | Which versions suit |
| --- | --- |
| `"^1.2.0"` | 1.2.0 and newer, but not 2.0.0. |
| `">=1.2.0"` | 1.2.0 and everything newer. |
| `"1.2.0"` | Only this one. |
| `"*"` | Every version. |

With a repository in front, such as `"someone/tweens@^2.1.0"`, the package is downloaded
from there. Without one, it has to be in the project or in your library already, so give the
repository in packages that you publish. If two packages need versions that don't go
together, NeoLOVE says which, and changes nothing.

A plugin can use packages, too: `plugin.json` has the same field.

## Update and remove

The Packages window says when there is a newer version that suits everything in the
project. **Remove** first says which scripts, scenes and other packages still use the
package. What was only there because the package needed it goes with it.

If you changed the files of a package that you added, NeoLOVE asks before it replaces
them. In a terminal, `--force` discards your changes.

## In exported games

A game takes the packages in its project along, in desktop, web and Android builds. A
package's `README.md`, its icon and its folder `examples` are left out.

Web and Android builds run Luau only, so they can't use the scripts of packages in other
languages. NeoLOVE says so when you export.

## Publish a package

Packages are published on GitHub, like [plugins](plugins.md#publish-a-plugin): fill in
`package.json`, look at what is in the folder, then:

```sh
neolove package publish space-kit --create
```

The repository gets the topic `neolove-package`, which is how others find it under
**Get more**.

## Command reference

| Command | What it does |
| --- | --- |
| `neolove package` | Lists the packages of the project. |
| `neolove package search [words]` | Looks for published packages. |
| `neolove package add <package>` | Adds a package from your library, `owner/name`, `owner/name@1.2.3`, a file or a folder. |
| `neolove package update [name]` | Updates one package, or all of them. |
| `neolove package remove <name>` | Removes a package, and what only it needed. |
| `neolove package new <name>` | Starts a new package. |
| `neolove package export <name> <files>` | Makes a package from files of the project. |
| `neolove package library` | Lists your library. `add <name or file>` and `remove <name>` change it. |
| `neolove package pack <name>` | Writes a `.neopackage` file. |
| `neolove package publish <name>` | Publishes it on GitHub. |

Your library is a folder next to the editor's settings. The environment variable
`NEOLOVE_PACKAGE_LIBRARY` chooses another one, such as a folder that a team shares.

## Related pages

- [Plugins](plugins.md)
- [Prefabs](prefabs.md)
- [Programming languages](programming-languages.md)

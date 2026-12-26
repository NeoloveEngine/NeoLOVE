<p align="center">
  <img src="logo.png" width="112" alt="">
</p>

<h1 align="center">NeoLOVE</h1>

<p align="center">
  <b>Make 2D and 3D games in the language you already know.</b><br>
  A free, open-source game engine and editor, written in Rust.
</p>

<p align="center">
  <a href="docs/programming-languages.md"><img src="src/editor/assets/luau-logo.png" height="36" alt="Luau" title="Luau"></a>&nbsp;&nbsp;
  <a href="docs/programming-languages.md"><img src="src/editor/assets/python-logo.png" height="36" alt="Python" title="Python"></a>&nbsp;&nbsp;
  <a href="docs/programming-languages.md"><img src="src/editor/assets/csharp-logo.png" height="36" alt="C#" title="C#"></a>&nbsp;&nbsp;
  <a href="docs/programming-languages.md"><img src="src/editor/assets/javascript-logo.png" height="36" alt="JavaScript" title="JavaScript"></a>&nbsp;&nbsp;
  <a href="docs/programming-languages.md"><img src="src/editor/assets/typescript-logo.png" height="36" alt="TypeScript" title="TypeScript"></a>&nbsp;&nbsp;
  <a href="docs/native-code.md"><picture><source media="(prefers-color-scheme: light)" srcset="docs/images/rust-logo-dark.png"><img src="src/editor/assets/rust-logo.png" height="36" alt="Rust" title="Rust"></picture></a>&nbsp;&nbsp;
  <a href="docs/native-code.md"><img src="src/editor/assets/c-logo.png" height="36" alt="C" title="C"></a>&nbsp;&nbsp;
  <a href="docs/native-code.md"><img src="src/editor/assets/cpp-logo.png" height="36" alt="C++" title="C++"></a>
</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="docs/manual/quick-start.md">Quick start</a> ·
  <a href="docs/manual/overview.md">Manual</a> ·
  <a href="#examples">Examples</a>
</p>

![The NeoLOVE editor with a 3D scene open: five shaded spheres, the entity list on the left and the inspector on the right](docs/images/editor.png)

> [!NOTE]
> NeoLOVE is in early development. The API and project files can still change, and 3D
> is younger than 2D. [What works in 3D so far](docs/3d-system-status.md)

## One file is enough

<p align="center">
  <img src="examples/heart/preview.gif" width="640" alt="A pink pixel heart whose columns move up and down in a wave">
</p>

This is all the code behind that heart:

```lua
app.bg = Color4(24, 20, 34)

local heart = { " # # ", "#####", "#####", " ### ", "  #  " }

for row, line in heart do
    for column = 1, #line do
        if line:sub(column, column) == "#" then
            local x, y = 152 + column * 48, 12 + row * 48
            local block = ecs.newEntity("block", ecs.root, x, y)
            block.size_x, block.size_y = 44, 44
            block:AddComponent(core.Rect2D).color = Color4(255, 70, 160)

            local time = column * 0.2
            block:AddComponent({
                update = function(entity, self, dt)
                    time += dt
                    entity.y = y + math.sin(time * math.pi) * 14
                end,
            })
        end
    end
end
```

It's in [`examples/heart`](examples/heart). That one is Luau; the other seven languages
have the same entities, components and functions.

## What you get

**An editor.** Build scenes by dragging things around, change values in the inspector and
press Play. You can paint tilemaps, sculpt terrain and animate with curves. The manual is
built in and shows its samples in your project's language.

**2D and 3D.** Sprites, tilemaps, particles, lights and UI on one side. Models, shadows,
skies and skinned animation on the other. Both have physics, sound, custom shaders and
screen effects.

**Small exports.** An exported game carries only the engine parts it uses. An empty 2D
game is one 4.2 MB file on Linux and 3.7 MB on Windows.
[How that was measured](docs/desktop-size.md)

**Multiplayer.** Host a server and connect to it from the same script, with
[Steam](docs/manual/servers.md#steam-transport) and [Discord](docs/manual/discord.md)
support if you add their libraries.

**Packages.** Keep prefabs, scripts and assets in
[packages](docs/manual/packages.md), and use them in any project, whatever its language.

**VS Code.** `neolove vscode` installs an extension that completes and checks the objects,
components and properties in your scenes, [in all eight languages](docs/manual/code-editors.md).

**Plugins.** Install functions, components and editor commands that others published, or
[write and publish your own](docs/manual/plugins.md) in any of the languages.

**Desktop apps, too.** A [Native project](docs/native-apps.md) uses the system's own
buttons and windows, and has its own visual designer.

## Install

On Linux or macOS:

```sh
git clone https://github.com/NeoloveEngine/NeoLOVE.git
cd NeoLOVE
./install.sh
```

On Windows, in PowerShell:

```powershell
git clone https://github.com/NeoloveEngine/NeoLOVE.git
cd NeoLOVE
.\install.ps1
```

The script installs what's missing, including Rust, then builds NeoLOVE and opens it. If
you'd rather do it by hand, see [Installation](docs/manual/install.md).

Luau works straight away. For other languages, NeoLOVE offers to
[download what they need](docs/programming-languages.md#runtimes-and-compilers).

## Make something

Open the Hub to create a project with a few clicks:

```sh
neolove hub
```

Or stay in the terminal:

```sh
neolove new my-game       # add --3d or --language python
cd my-game
neolove editor            # edit it
neolove run               # play it
neolove build             # export it
```

`neolove build` makes a game for the computer you're on, on a Mac also as an app. It can
export to these, too:

| Target | Command | Languages |
| --- | --- | --- |
| Windows, from Linux | `neolove build --windows` | All, but [build native code on Windows first](docs/native-code.md) |
| Linux, from Windows | `neolove build --linux` | All, but [build native code on Linux first](docs/native-code.md) |
| Web | `neolove build --webasm` | Luau, Rust, C, C++ |
| Android | `neolove build --android` | Luau |
| iOS Simulator, on a Mac | `neolove build --ios` | Luau |

[Exporting games](docs/manual/builds.md) · [All commands](docs/manual/cli.md)

## Examples

<table>
  <tr>
    <td width="50%"><a href="examples/shader-gallery"><img src="examples/shader-gallery/preview.png" alt="Five spheres, each with a different shader"></a></td>
    <td width="50%"><a href="examples/bloom-2d"><img src="examples/bloom-2d/preview.png" alt="A glowing sun over a lake between purple mountains"></a></td>
  </tr>
  <tr>
    <td><b><a href="examples/shader-gallery">Shader Gallery</a></b><br>Four built-in surfaces and one custom shader.</td>
    <td><b><a href="examples/bloom-2d">Night Signal</a></b><br>A 2D scene with bloom and a vignette.</td>
  </tr>
</table>

Run any of them from this folder, for example `neolove run examples/shader-gallery`.

- [3D lighting](examples/3d-lighting): three kinds of light and their shadows
- [Packages](examples/packages): a [toolbox](examples/packages/toolbox) of code and components, [coins, gems and hearts](examples/packages/collectibles) to pick up, and [multiplayer](examples/packages/multiplayer) over Steam
- [HDR sky](examples/hdr-sky): metal and plastic lit by nothing but a panorama of the sky
- [Free Assets](examples/plugins/assets): a plugin with a window that finds art, sounds, models, skies and fonts online
- [CSG and HUD](examples/csg-hud): a hole cut out of a cube, a bouncing ball and a button that launches it
- [2D physics](examples/physics-2d): stacks, moving platforms and compound bodies
- Dodge, a small complete game, in [Python](examples/dodge-python) and [C#](examples/dodge-csharp)

## Learn more

- [The manual](docs/manual/overview.md) covers every component and function. It's also in
  the editor, under **Window → Docs**.
- Guides: [2D platformer](docs/manual/recipe-platformer-2d.md),
  [first-person controller](docs/manual/recipe-fps-controller.md),
  [pathfinding](docs/manual/recipe-pathfinding.md),
  [saving and loading](docs/manual/saves.md)
- [Languages](docs/programming-languages.md): setup, and how the API looks in each one
- [MCP server](docs/mcp.md): let a coding agent edit scenes and test your game
- [Troubleshooting](docs/manual/troubleshooting.md)

## Work on the engine

```sh
cargo run -- hub
cargo fmt
cargo test
```

[AGENTS.md](AGENTS.md) lists the other checks, and
[Writing documentation](docs/writing-documentation.md) explains how the manual is organized.

## License

[GNU AGPL v3](LICENSE)

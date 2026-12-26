<!-- page: code-editors | VS Code and Other Editors -->
# VS Code and Other Code Editors

NeoLOVE has an extension for VS Code and a language server that any editor can
use. They work with games in Luau, Python, C#, JavaScript, TypeScript, Rust, C
and C++.

## Set up VS Code

1. Install the extension: run `neolove vscode`, or right-click in the Project
   panel of the NeoLOVE editor and choose **Install VS Code Extension**. This
   finds VS Code, VS Code Insiders, VSCodium, Cursor and Windsurf.
2. Open your project with **Open in VS Code** in the same menu.
3. VS Code offers to install the extension for your language. Accept it. It
   completes the engine's functions and finds mistakes in your code.

| Language | Extension |
| --- | --- |
| Luau | Luau Language Server (`JohnnyMorganz.luau-lsp`) |
| Python | Python and Pylance (`ms-python.python`, `ms-python.vscode-pylance`) |
| C# | C# (`ms-dotnettools.csharp`) |
| JavaScript, TypeScript | Built into VS Code |
| Rust | rust-analyzer (`rust-lang.rust-analyzer`) |
| C, C++ | C/C++ (`ms-vscode.cpptools`), or clangd |

When NeoLOVE has a newer version of its own extension, VS Code asks whether to
update it.

## What the NeoLOVE extension does

- **Completes names in strings.** Type the opening quote in
  `ecs.loadScene("")` and the project's scenes appear. It knows scenes, prefabs,
  images, sounds, models, materials, shaders, animations, tags, entities,
  components, input actions, keys and mouse buttons.
- **Knows what your queries find.** `FindFirstChild("")` offers the children that
  the entity has in your scenes, and `GetComponent("")` the components on it
  first. After that it completes the component's properties, also those of your
  own scripts: `door:GetComponent("Sprite2D").` shows `color`, `image` and so on.
  In C#, Rust, C and C++ the properties complete inside the string, as in
  `sprite["color"]`. It follows variables, loops, `ecs.findByTag`, and `entity`
  in a script that is attached in a scene.
- **Checks your queries.** Entities that are in no scene, components that don't
  exist and properties that a component lacks are underlined. A blue line is only
  a hint: the entity is somewhere else in the scene, or the component isn't on it
  yet.
- **Underlines names that are wrong,** such as an image that doesn't exist, a
  capital letter that only works on Windows, or an unknown key. **Quick Fix**
  changes it to the name you probably meant.
- **Shows what is in a file.** Point at the name of a scene or prefab to see its
  entities, or at an image to see the image. **Go to Definition** opens the
  file, and **Find All References** lists the scenes and scripts that use it.
- **Indexes scenes and prefabs.** They are listed under **Scenes and Prefabs** in
  the Explorer with their entities and components. **Go to Symbol in Workspace**
  (`Ctrl+T`) finds an entity in any scene. The Problems panel lists files that a
  scene uses but that are missing.
- **Runs the game.** Use the buttons above **Scenes and Prefabs**, or
  **NeoLOVE: Play Game** and **NeoLOVE: Open in NeoLOVE Editor** in the Command
  Palette.
- **Finds what NeoLOVE downloaded.** Python, Node.js, .NET, Rust and the C/C++
  compiler from `neolove language install` also work in VS Code.

Scenes and prefabs can be looked at in VS Code but not changed there. Names that
your code puts together, such as `"levels/" .. name`, are not checked.

## Settings

| Setting | Default | Meaning |
| --- | --- | --- |
| `neolove.path` | empty | The `neolove` program. Empty means the one that installed the extension. |
| `neolove.setUpProjects` | `true` | Refreshes the engine's declarations when a project is opened, as `neolove api` does. |

NeoLOVE also writes the settings that the languages need to
`.vscode/settings.json` and the extensions to `.vscode/extensions.json`. It only
adds what is missing: settings that you changed, and your comments, stay. To turn
one off, set it to another value instead of deleting it.

## Luau types

You don't have to write the types of `entity`, `self` and `dt`. The file
`types/neolove_types.luau` tells the language server about them, so this script
is checked completely:

::: tabs
== Luau

```luau
--!strict
local Player = {
	speed = Inspector(200),
}

function Player.update(entity, self, dt)
	entity.x += self.speed * dt
end

return Player
```

:::

Values that can be missing have to be checked first. `ecs.root:FindFirstChild("Door")`
is an `Entity?`, so write `if door then` before you use it.

## Other editors

`neolove lsp` is a server for the
[Language Server Protocol](https://microsoft.github.io/language-server-protocol/)
on standard input and output. Start it for the languages above in projects with
a `neolove.toml`, next to the server of the language. In Neovim 0.11 or newer:

```text
vim.lsp.config("neolove", {
  cmd = { "neolove", "lsp" },
  filetypes = { "luau", "python", "cs", "javascript", "typescript", "rust", "c", "cpp", "toml" },
  root_markers = { "neolove.toml" },
  init_options = { setUpProjects = true },
})
vim.lsp.enable("neolove")
```

| Initialization option | Default | Meaning |
| --- | --- | --- |
| `setUpProjects` | `false` | Refreshes the declarations of the projects that are opened. |

## If something is underlined that is right

- Run `neolove api` in the project. Declarations from an older engine lack newer
  functions.
- Projects made before this extension existed get the missing settings from
  `neolove api`, too.
- For a language that you just installed, run **Developer: Reload Window**.
- **Output** → **NeoLOVE** shows what the language server says.

## Related pages

- [Project layout](project-layout.md)
- [Programming languages](programming-languages.md)
- [CLI reference](cli.md)

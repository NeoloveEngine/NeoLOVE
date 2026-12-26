<!-- page: project-layout | Project Layout -->
# Project Layout

NeoLOVE loads the entry point for the language selected in `neolove.toml`.
New projects include an `assets/` folder and language-specific editor tooling.

::: tabs
== Luau
```text
my-game/
|-- .luaurc
|-- .vscode/
|   |-- extensions.json
|   `-- settings.json
|-- assets/
|-- main.luau
|-- neolove.toml
`-- types/
    |-- neolove_engine_api.d.luau
    `-- neolove_types.luau
```

Use `.luau` files for modules and behaviour scripts. NeoLOVE also reads legacy
`.lua` modules.

== Python
```text
my-game/
|-- .vscode/
|   |-- extensions.json
|   `-- settings.json
|-- assets/
|-- main.py
|-- neolove.toml
|-- pyrightconfig.json
`-- types/
    `-- neolove.pyi
```

Use `.py` files for modules and behaviour scripts. The `.pyi` file provides
editor type information for `neolove`, and `pyrightconfig.json` says where it is.

== C#
```text
my-game/
|-- .vscode/
|   |-- extensions.json
|   `-- settings.json
|-- assets/
|-- main.cs
|-- neolove.toml
`-- types/
    `-- Engine.cs
```

Use `.cs` files for game code and behaviour scripts. The generated `Engine.cs`
provides the engine's C# bindings.

== JavaScript
```text
my-game/
|-- .vscode/
|   |-- extensions.json
|   `-- settings.json
|-- assets/
|-- main.js
|-- neolove.toml
|-- tsconfig.json
`-- types/
    `-- neolove.d.ts
```

Use `.js` files for modules and behaviour scripts. The generated declarations
provide editor completion for the JavaScript API.

== TypeScript
```text
my-game/
|-- .vscode/
|   |-- extensions.json
|   `-- settings.json
|-- assets/
|-- main.ts
|-- neolove.toml
|-- tsconfig.json
`-- types/
    `-- neolove.d.ts
```

Use `.ts` files for modules and behaviour scripts. The generated declarations
provide the engine API types.
:::

| Path or extension | Purpose |
| --- | --- |
| `neolove.toml` | Project, package, and window settings. |
| `*.neoscene` | Visual-editor scene document. |
| `*.neoprefab` | Visual-editor prefab subtree. |
| `*.neoanim` | Numeric keyframe animation clip. |
| `assets/` | Images, sounds, fonts, shaders, and other project resources. |
| `dist/` | Generated build output. |
| `.vscode/`, `types/` | Settings and declarations for [code editors](code-editors.md). |

## Resource and data roots

NeoLOVE distinguishes two roots:

- The **resource root** is the project directory or an extracted packaged
  payload. The selected entry point, modules, scenes, and bundled assets are read here.
- The **data root** is the default writable location. During development it is
  the project directory. A packaged desktop game uses
  `<executable-name>_data` beside the executable.

Relative reads check data first and bundled resources second. Relative writes
go to data. This permits packaged defaults to be overridden by saved files.
Absolute paths are used directly. Normalized parent-relative paths may leave
the data or project directory where the operating system permits it.

Commands are the deliberate exception: their `cwd` must remain inside the
project root.

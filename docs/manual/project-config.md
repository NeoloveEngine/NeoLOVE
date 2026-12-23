<!-- page: project-config | Project Configuration -->
# Project Configuration

`neolove.toml` is intentionally a small TOML-like settings file. Strings must
be double quoted. `#` starts a comment. Unknown sections and keys are ignored.

```toml
[package]
name = "com.example.my_game"

[project]
kind = "2d"
language = "luau" # or "python", "csharp", "javascript", "typescript"
start_scene = "scenes/title.neoscene"

[window]
title = "My Game"
icon = "assets/icon.png"
width = 1280
height = 720
fullscreen = false
resizable = true
```

## Complete settings reference

| Key | Type | Default | Effect |
| --- | --- | --- | --- |
| `package.name` | quoted string | project folder name | Package/display fallback, desktop output stem, Android application-id candidate, and iOS bundle-id candidate. Invalid platform identifiers are sanitized. |
| `project.language` | quoted string | `"luau"` | `"luau"` loads `main.luau`; `"python"` loads `main.py`; `"csharp"` compiles `main.cs` and calls `IGame.Start(GameContext)`; `"javascript"` loads `main.js`; `"typescript"` loads `main.ts`. Unknown languages fail validation. |
| `project.kind` | quoted string | `"2d"` | Selects the 2D or 3D project template and specialized packaged runtime. |
| `project.start_scene` | quoted project-relative path | `scene.neoscene` | Scene exported and run by the visual editor. It must stay inside the project and end in `.neoscene`. |
| `window.title` | quoted string | package name, then folder name | Native game-window title. |
| `window.icon` | quoted project-relative image path | NeoLOVE logo | Sets the Linux window and taskbar icon, and the Windows title bar, taskbar, and exported executable icon. PNG and ICO are supported. An unreadable image uses the NeoLOVE logo. |
| `window.width` | finite number | `1280` | Logical starting width, clamped to `1..16384`. |
| `window.height` | finite number | `720` | Logical starting height, clamped to `1..16384`. |
| `window.fullscreen` | boolean-like | `false` | Starts in borderless fullscreen. |
| `window.resizable` | boolean-like | `true` | Allows desktop window resizing. |
| `build.include` | list of quoted strings | `[]` | Engine parts that exports contain even if the project does not seem to use them, such as `["net", "jpeg"]`, or `["everything"]`. See [Packaging and Builds](builds.md). |

Boolean-like values are case-insensitive `true`, `false`, `yes`, `no`, `on`,
`off`, `1`, or `0`.

The mobile emulator overrides window width, height, fullscreen, and resizable
for that run. The visual editor uses the configured size for its game-window
bounds overlay.

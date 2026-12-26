<!-- page: overview | Overview -->
# NeoLOVE Documentation

NeoLOVE is a Rust 2D/3D engine. Games are written in **Luau, Python, C#, JavaScript,
TypeScript, Rust, C, or C++**, and every language uses the same engine API for
entities, rendering, physics, audio, input, networking, assets, and scenes. Luau
supports all export targets. The other languages run on desktop: Python, C#, and
JavaScript/TypeScript need their runtime installed, and Rust, C, and C++ are compiled
into a native library. Any project can also add native code for heavy computation.
The manual includes separate component references, language setup, API pages and practical guides.
Code samples follow your project's language; in the editor, pick another one from
the language menu at the top right of the Docs window.

The manual covers the user-facing engine surface:

- every CLI command and option;
- every `neolove.toml` setting;
- the project, scene, prefab, animation, and editor files;
- runtime order and path-resolution rules;
- shared engine globals, modules, handles, functions, fields, callbacks, aliases,
  and core components;
- platform differences, build outputs, and supported asset formats; and
- task-oriented, per-function reference entries with parameters, results,
  failure modes, edge cases, and runnable examples.

::: info
The API reference describes the implemented runtime. Names beginning with `_`
or `__` are also identified where they are visible, but they are engine-managed
implementation hooks and are not stable gameplay APIs unless a section says
otherwise. Internal Rust functions and structs are not part of the scripting or CLI
contract.
:::

## Start here

- [Quick Start](quick-start.md)
- [Programming languages](programming-languages.md)
- [Core Components](core.md)
- [First-person controller](recipe-fps-controller.md)
- [Follow a navigation path](recipe-pathfinding.md)
- [Write your own shader](recipe-shaders.md)
- [Save and load progress](recipe-save-load.md)
- [Switch between scenes](recipe-scene-switching.md)
- [Packages](packages.md): use libraries of prefabs, scripts and assets, and make your own
- [Plugins](plugins.md): install them, write them and publish them
- [Get assets](get-assets.md): free art, sounds, models, skies and fonts

## Runtime globals at a glance

| Area | Globals |
| --- | --- |
| Application | `app`, `window`, `mouse` |
| Input and platform | `input`, `userInput`, `android`, `mobile` |
| Entities and transforms | `ecs`, `core`, `transform`, `transforms` |
| Assets, sound, and capture | `assets`, `audio`, `media`, `microphone` |
| Files and processes | `fs`, `saves`, `commands`, `command` |
| Networking | `http`, `servers` |
| Gameplay helpers | `async`, `prefabs`, `prefab`, `tweening`, `tween`, `timers`, `animation`, `animations` |
| Rendering | `shaders`, `gpu`, `lighting`, `postprocess`, `postProcess`, `environment3d`, `environment3D`, `skybox` |
| 2D physics | `physics2d`, `physics2D` |
| 3D physics | `physics3d`, `physics3D` |
| Global helpers | `Color4`, `Inspector`, `die`, `softrequire`, `Rng` |
| Native code | `native`, `requireNative` |
| Packages | `packages` |
| Plugins | `plugins`, and `editor` in their commands |
| Editor declaration names | `IComponentPicker`, `IEntity`, `IComponent`, `IImage`, `IAudio`, `IShader`, `IAnimation` |

NeoLOVE also installs project-relative `require`, and replaces `print` with a
tab-separated logger that writes to stdout and mirrors output to the visual
editor logger when the game is launched from the editor.

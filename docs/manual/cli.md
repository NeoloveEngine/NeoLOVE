<!-- page: cli | CLI Reference -->
# CLI Reference

```text
neolove
neolove hub
neolove new [--2d|--3d] [--language luau|python|csharp|javascript|typescript|rust|c|cpp] [--git] <project-name>
neolove run [project-dir] [run options]
neolove validate-3d [project-dir] --baseline <png> [validation options]
neolove editor [project-dir]
neolove build [project-dir] [target option]
neolove api [project-dir]
neolove language [install|remove <language>]
neolove plugin [search|add|update|remove|new|run|pack|publish]
neolove package [search|add|update|remove|new|export|library|pack|publish]
neolove vscode
neolove lsp
neolove update
neolove setup-path
neolove setup-start-menu
neolove --help
neolove --version
```

With no arguments, NeoLOVE opens the Hub when a graphical desktop is available;
otherwise it prints usage. Relative project paths resolve from the current
working directory.

On every non-packaged CLI startup, NeoLOVE also makes best-effort checks that
its PATH and application-launcher entries exist. Failures are warnings unless
the corresponding explicit setup command was requested.

## Commands

| Command | Arguments | Behavior |
| --- | --- | --- |
| `hub` | none | Opens the graphical project launcher. |
| `new` | one project name; optional `--2d`/`--3d`, `--language luau`/`python`/`csharp`/`javascript`/`typescript`/`rust`/`c`/`cpp`, `--git` | Creates language-specific starter files and declarations; optionally initializes Git without a commit. |
| `run` | zero or one project path, then run options in any order | Validates the selected entry point and starts the game. |
| `validate-3d` | zero or one project path, required baseline path, then validation options | Runs the isolated real 3D runtime headlessly, captures one lossless frame, writes a structured report, and exits nonzero on runtime or visual failure. |
| `editor` | zero or one project path | Opens a directory in the visual editor; `main.luau` is not required. |
| `build` | zero or one project path plus at most one target | Validates the selected entry point and writes a package under `dist/`. |
| `api` | zero or one project path | Refreshes `types/neolove_engine_api.d.luau` for Luau (and an existing root copy), `types/neolove.pyi` for Python, C# declarations and `NeoLOVE.csproj`, or `types/neolove.d.ts` and a missing `tsconfig.json` for JavaScript/TypeScript. Adds missing settings for code editors in `.vscode/` and `pyrightconfig.json`. |
| `language` | nothing, or `install`/`remove` and a language | Lists what each language needs and whether it was found. `install` downloads it for NeoLOVE only, and `remove` deletes that download. |
| `plugin` | nothing, or what to do | Lists, installs, writes and publishes [plugins](plugins.md#command-reference). |
| `package` | nothing, or what to do | Lists, adds, makes and publishes [packages](packages.md#command-reference). |
| `vscode` | none | Installs the [extension for VS Code](code-editors.md) in every VS Code, VSCodium, Cursor and Windsurf it finds. |
| `lsp` | none | Runs the [language server](code-editors.md#other-editors) on standard input and output, for code editors. |
| `update` | none | Fast-forwards the tracked engine branch, rebuilds the same feature set, and replaces the executable. The source checkout must be clean. |
| `setup-path` | none | Adds NeoLOVE to the user PATH if needed. |
| `setup-start-menu` | none | Refreshes the per-user application-launcher entry. |
| `--help`, `-h`, `help` | none | Prints usage. |
| `--version`, `-V`, `version` | none | Prints the package version. |

Unknown commands print usage and fail. Extra positional arguments and unknown
options fail with a command-specific message.

## Complete `run` option reference

| Option | Alias | Effect |
| --- | --- | --- |
| `--perf` | none | Shows a top-left performance overlay for 2D and 3D games. It reports FPS, frame time, update and render/present time, the active backend, and draw commands. The game’s FPS cap is bypassed while the flag is active. |
| `--mobile` | `--emulate-mobile` | Enables the desktop mobile emulator. |
| `--portrait` | none | Enables emulation and uses portrait orientation. |
| `--landscape` | none | Enables emulation and swaps the logical device axes. |
| `--wifi` | none | Enables Wi-Fi and disables cellular. |
| `--cellular` | none | Enables cellular and disables Wi-Fi. |
| `--offline` | `--no-wifi` | Disables both network flags. |
| `--low-power` | none | Enables emulated low-power mode. |
| `--no-low-power` | none | Disables emulated low-power mode. |
| `--mobile-size=WIDTHxHEIGHT` | none | Sets positive base device dimensions; default is `390x844`. |

All mobile-state options except `--no-low-power` also enable emulation. The
emulated window is non-resizable and not fullscreen. Keyboard events are
suppressed, although the mouse remains available for touch-style testing.

## Complete `validate-3d` option reference

| Option | Default | Effect |
| --- | --- | --- |
| `--baseline PATH` | required | PNG to create or compare. `--baseline=PATH` is also accepted. |
| `--backend auto\|software\|vulkan` | `auto` | Selects native Vulkan with fallback, forces software, or forces Vulkan. Forced Vulkan fails actionably when unavailable. |
| `--width N` | `960` | Capture width in `64..8192`. |
| `--height N` | `540` | Capture height in `64..8192`. |
| `--write-baseline` | off | Writes the captured PNG and its `*-baseline.json` backend/dimension sidecar instead of comparing. `--set-baseline` is an alias. |
| `--report PATH` | beside baseline | JSON report path. The default suffix is `-latest-report.json`. |
| `--diff PATH` | beside baseline | Highlighted failure-diff path. The default suffix is `-latest-diff.png`. |
| `--timeout-ms N` | `30000` | Bounded frame-capture timeout in `100..300000` milliseconds. |

The command uses the same isolated runtime, native Vulkan readback/software
fallback, and tolerance profiles as editor Game View. It fails for a child
runtime error, startup/timeout failure, dimension mismatch, changed-pixel
threshold breach, or mean-RGB-error breach. It always writes JSON metrics after
a completed comparison and writes the highlighted PNG on failure.

```sh
# Create the canonical software reference once.
neolove validate-3d . --baseline test-artifacts/pbr.png \
  --backend software --width 320 --height 180 --write-baseline

# CI jobs can validate each supported presenter. A failing comparison exits 1.
neolove validate-3d . --baseline test-artifacts/pbr.png \
  --backend software --width 320 --height 180
neolove validate-3d . --baseline test-artifacts/pbr.png \
  --backend vulkan --width 320 --height 180
```

### Mobile environment variables

The run options write these variables for the process. They may also be set
directly when launching a runtime:

| Variable | Default | Parsing |
| --- | --- | --- |
| `NEOLOVE_MOBILE_EMULATOR` | false | `1`, `true`, `yes`, or `on` enable. |
| `NEOLOVE_MOBILE_WIDTH` | `390` | Positive integer, runtime-clamped `120..4096`. |
| `NEOLOVE_MOBILE_HEIGHT` | `844` | Positive integer, runtime-clamped `120..4096`. |
| `NEOLOVE_MOBILE_ORIENTATION` | `portrait` | `landscape`, `wide`, or `horizontal` select landscape; all else is portrait. |
| `NEOLOVE_MOBILE_WIFI` | true | Same true-value parsing as enabled. |
| `NEOLOVE_MOBILE_CELLULAR` | false | Same true-value parsing as enabled. |
| `NEOLOVE_MOBILE_LOW_POWER` | false | Same true-value parsing as enabled. |

## Complete `build` target reference

| Option | Aliases | Target |
| --- | --- | --- |
| no option | none | Host desktop executable. |
| `--windows` | `--win`, `--exe` | Windows x86-64 GNU executable. |
| `--linux` | none | Linux x86-64 GNU executable. |
| `--webasm` | none | Emscripten HTML5 bundle and upload zip. |
| `--android` | `--apk` | Signed Android arm64 APK. |
| `--ios` | none | iOS Simulator `.app`. |

Only one target option may be selected.

Build discovery honors `JAVA_HOME`, then PATH for JDK 17+; `ANDROID_HOME` or
`ANDROID_SDK_ROOT` for an existing Android SDK; and Cargo's
`CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER` or
`CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER` cross-linker variables. The
install scripts honor `NEOLOVE_VULKAN` as documented under Installation.


## Refresh language declarations

Run `neolove api [project-dir]` after updating the engine to refresh a project’s
Python and TypeScript/JavaScript declarations. If the project has native code, it
also refreshes `native/sdk/` and registers new Rust components; every build does
the same. Old declaration files can retain outdated callback signatures even when
the new runtime supports the corrected setters.

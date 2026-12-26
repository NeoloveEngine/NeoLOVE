# Programming languages

NeoLOVE supports **Luau, Python, C#, JavaScript, TypeScript, Rust, C, and C++** with the same
engine functions, properties, components, event names, argument order, and lifecycle
callbacks. Every language calls the same Rust engine bindings. Language syntax and standard
libraries remain native to each language. Rust, C, and C++ are compiled into a native
library, covered in [Native code](#native-code).

## First launch and project defaults

The Hub shows **Welcome to NeoLOVE** until onboarding is completed. Choose a
projects folder - type an absolute path, use `~/`, or pick one with the folder
button beside the field - and a default language: Luau, Python, C#, JavaScript,
TypeScript, Rust, C, or C++. Each language shows its logo and the same speed rating used
elsewhere in the Hub. **Save and continue** creates the folder if needed, checks
that it is writable, and saves your choices. If saving fails, the page stays open
with the error so you can correct the path. Closing before completion shows
onboarding again on the next Hub launch.

Picking a language here downloads what it needs, as described in
[Runtimes and compilers](#runtimes-and-compilers).

New projects in the Hub start with your saved folder and language. Each project's
fields remain editable. Use **Project defaults** in the Hub to revisit these
preferences; that view offers **Save defaults** and **Cancel**, and `Esc`
discards changes. Existing projects keep their own language and location;
command-line `neolove new` keeps its explicit options and Luau default.

## Choose a language

In the Hub, pick **Luau**, **Python**, **C#**, **JavaScript**, **TypeScript**, **Rust**, **C**, or **C++** from the **Language** dropdown,
choose **2D** or **3D**, and optionally tick **Initialize Git repository** before
creating your project. The bolts beside each language (one to five) rate how
fast game code in it runs inside NeoLOVE, mostly for heavy computation: Rust, C,
and C++ get five, C#, JavaScript, and TypeScript (JIT-compiled) get four, Luau
gets three, and Python gets one. Luau makes the cheapest calls into the engine,
so scripts that mostly move entities around stay quick in it. Luau and C# run inside the engine in default desktop builds.
Python, JavaScript, and TypeScript use workers in default builds; optional
embedded Python and Node builds remove their pipe overhead. Rust, C, and C++ are
compiled to machine code and are the fastest choice for heavy computation.
The **Random** row keeps the choice a surprise:
the field just reads *Random* until **Create Project** rolls the language.

### Runtimes and compilers

A download arrow marks each language that needs something this computer doesn't have.
Hover over it to see the size. Pick the language and the download starts. You can create
the project and use the editor meanwhile; **Play** works once it is done. The **×** beside
the progress bar cancels.

| Language | What NeoLOVE downloads | Size on Linux |
| --- | --- | ---: |
| Luau | Nothing | |
| Python | Python 3.14 | 33 MB |
| JavaScript, TypeScript | Node.js 24 | 59 MB |
| C# | .NET SDK 10 | 244 MB |
| Rust | Rust, and Zig as its linker on Linux and macOS | 310 MB |
| C, C++ | Zig, a complete C and C++ compiler | 102 MB |

Files come from the makers' own servers, and NeoLOVE checks them before unpacking. They
go in `~/.neolove/toolchains` and change nothing else on the computer. If the computer
already has a recent enough version, nothing is downloaded and that one is used.

Opening a project whose language is missing works, too: **Play** offers the download.
From a terminal:

```sh
neolove language                  # what is ready and what is missing
neolove language install python
neolove language remove python    # deletes NeoLOVE's own copy
```

A downloaded copy is used before one installed on the computer. To use another one, set
the variable named below or activate a Python virtual environment.

::: warning
This is for making games. Players of an exported Python, C#, JavaScript, or TypeScript
game still have to install its runtime themselves.
:::

::: tabs
== Luau
```sh
neolove new --language luau --git my-game
```
Luau is included in NeoLOVE and supports desktop, web, Android, and the iOS simulator.

== Python
```sh
neolove new --language python --git my-game
```
Needs Python 3.10 or newer. Desktop games, including exports, need the interpreter
and any packages your game imports. NeoLOVE uses its own copy if it downloaded one,
else `python3` on Linux/macOS and `python` on Windows; set `NEOLOVE_PYTHON` to an
executable to override it.

== C#
```sh
neolove new --language csharp --git my-game
```
Needs the .NET SDK 8 or newer. Games are built for .NET 8 if the SDK can, else for the
newest version it can. Set `NEOLOVE_DOTNET`
to the `dotnet` executable to override discovery. C# currently supports desktop.
NeoLOVE compiles project sources on startup; exported games also need the SDK.
== JavaScript
```sh
neolove new --language javascript --git my-game
```

== TypeScript
```sh
neolove new --language typescript --git my-game
```

Both use V8 through Node.js 22.18+; set `NEOLOVE_NODE` to override the executable. Desktop exports need Node installed.

== Rust
```sh
neolove new --language rust --git my-game
```
Needs stable Rust with `cargo`; `NEOLOVE_CARGO` overrides it. NeoLOVE builds `native/` with Cargo when the game
starts; exported games ship the compiled library and need no toolchain.

== C
```sh
neolove new --language c --git my-game
```
Needs a C compiler (`cc`, `clang`, `gcc`, or the downloaded one; `NEOLOVE_CC` overrides it).

== C++
```sh
neolove new --language cpp --git my-game
```
Needs a C++17 compiler (`c++`, `clang++`, `g++`, or the downloaded one; `NEOLOVE_CXX` overrides it).
:::

`neolove new my-game` defaults to Luau, 2D, and no Git repository.
`--3d` and `--language=csharp` are also accepted. Git initialization creates a
repository and `.gitignore`; it does not create a commit. If Git is unavailable,
the error reports the created project location so you can initialize it later.

| Language | `project.language` | Entry point | New Script | Tooling generated by `neolove api` |
| --- | --- | --- | --- | --- |
| Luau | `"luau"` | `main.luau` | `script.luau` | `types/neolove_engine_api.d.luau` |
| Python | `"python"` | `main.py` | `script.py` | `types/neolove.pyi` |
| JavaScript | `"javascript"` (`js` alias) | `main.js` | `script.js` | `types/neolove.d.ts`, `tsconfig.json` |
| TypeScript | `"typescript"` (`ts` alias) | `main.ts` | `script.ts` | `types/neolove.d.ts`, `tsconfig.json` |
| C# | `"csharp"` | `main.cs`, implementing `IGame.Start(GameContext)` | `Script.cs` | `types/Engine.cs`, bridge declarations, `NeoLOVE.csproj` |
| Rust | `"rust"` (`rs` alias) | `native/src/game.rs` (`start()`) | `native/src/script.rs` | `native/sdk/rust` crate |
| C | `"c"` | `native/src/game.c` (`game_start`) | `native/src/script.c` | `native/sdk/neolove_api.h` |
| C++ | `"cpp"` (`c++` alias) | `native/src/game.cpp` (`game_start`) | `native/src/script.cpp` | `native/sdk/neolove.hpp` |

```toml
[project]
kind = "2d"
language = "python"
start_scene = "scene.neoscene"
```

Projects without a language setting use Luau. The setting selects the entry
point even when other entry files exist. Changing it does not translate scripts.
Every language gets typed bindings generated from the same declarations; see
[Typed bindings](#typed-bindings).
The API reference below describes their full behavior and accepted fields.

::: warning
Python, C#, JavaScript, and TypeScript exports include source and assets, but do
not bundle their language runtimes or third-party dependencies. Rust, C, and C++
exports include the compiled library instead of the sources. Android and iOS
exports require Luau. WebAssembly exports accept Luau, Rust, C, and C++ (native
code is compiled to WebAssembly with the game). This applies to both 2D and 3D
projects.
:::

::: details Interpreter and compiler setup
Use `NEOLOVE_PYTHON=/absolute/path/to/.venv/bin/python neolove run my-game` to
select a Python environment. Normal Python imports use that environment.

C# sources are compiled together with the dependency-free NeoLOVE adapter under
`.neolove/csharp/`. The runtime build excludes `types`, `.git`, `.neolove`, `dist`,
`bin`, `obj`, and `.venv`. It uses local SDK reference packs, with external NuGet
sources disabled; custom NuGet package references are not supported by this build
path. Compiler errors include source paths and line numbers. The generated root
`NeoLOVE.csproj` is for IDE navigation and completion.

Always launch through `neolove run`: Python's `neolove` module and C# engine
bindings need the running engine. Running `python main.py` or the DLL alone does
not start a game.
:::

## One API, every language

::: tabs
== Luau
```luau
app.bg = Color4(25, 25, 35)
local player = ecs.newEntity("Player", ecs.root, 100, 100)
player:AddComponent(core.Rect2D)
player.x = 150
local x, y = player:GetWorldPosition()
```

== Python
```python
from neolove import app, Color4, ecs, core

app.bg = Color4(25, 25, 35)
player = ecs.newEntity("Player", ecs.root, 100, 100)
player.AddComponent(core.Rect2D)
player.x = 150
x, y = player.GetWorldPosition()
```

== C#
```csharp
using NeoLOVE;
public class Game : IGame {
    public void Start(GameContext game) {
        game.App.Bg = new Color4Value(25, 25, 35, 255);
        Entity player = game.Ecs.NewEntity("Player", game.Ecs.Root, 100, 100);
        Rect2D rect = player.AddComponent(game.Core.Rect2D);
        player.X = 150;
        var (x, y) = player.GetWorldPosition();
    }
}
```
== JavaScript
```javascript
app.bg = Color4(25, 25, 35);
let player = ecs.newEntity("Player", ecs.root, 100, 100);
player.AddComponent(core.Rect2D);
player.x = 150;
let [x, y] = player.GetWorldPosition();
```

== TypeScript
```typescript
app.bg = Color4(25, 25, 35);
let player = ecs.newEntity("Player", ecs.root, 100, 100);
player.AddComponent(core.Rect2D);
player.x = 150;
let [x, y] = player.GetWorldPosition();
```

== Rust
```rust
use neolove::api::*;

app()?.set_bg(&color4(25.0, 25.0, 35.0, None)?)?;
let ecs = ecs()?;
let player = ecs.new_entity("Player", Some(&ecs.root()?), Some(100.0), Some(100.0))?;
let rect: Rect2D = player.add_component(&core()?.rect_2d()?)?;
player.set_x(150.0)?;
let (x, y) = player.get_world_position()?;
```

== C
```c
#include "neolove_api.h"

neo_api_app_module_set_bg(neo_api_app(), (NeoApiColor4Value){25, 25, 35, 255});
NeoApiEcsModule world = neo_api_ecs();
NeoApiEntity player = neo_api_ecs_module_new_entity(
    world, "Player", neo_api_ecs_module_get_root(world),
    neo_api_optional_number_some(100), neo_api_optional_number_some(100));
NeoApiBaseDrawableComponent rect = neo_api_entity_add_rect_2d(player);
neo_api_entity_set_x(player, 150);
NeoApiResultNumberNumber position = neo_api_entity_get_world_position(player);
double x = position.item_1, y = position.item_2;
```

== C++
```cpp
#include "neolove_api.hpp"
using namespace neo::api;

app().set_bg(color4(25, 25, 35));
EcsModule world = ecs();
Entity player = world.new_entity("Player", world.root(), 100.0, 100.0);
Rect2D rect = player.add_component(core().rect_2d());
player.set_x(150);
auto [x, y] = player.get_world_position();
```
:::

Methods written with `:` in Luau bind their receiver automatically with `.` in
Python, C#, JavaScript, and TypeScript, through the typed wrappers in Rust and
C++, and with `neo_invoke` in C. Module functions such as `ecs.newEntity` remain ordinary dot calls.
`import neolove as neo` is also supported; C# receives a `GameContext` instance
and reaches the same modules through typed PascalCase members: `game.Ecs`,
`game.Core`, `game.App`, and so on. The original lowercase `dynamic` members
(`game.ecs`, `game.core`) remain for existing scripts; delegates passed through
a `dynamic` call need an explicit type, for example
`(System.Action<dynamic, dynamic>)((entity, eventData) => { })`.

| API value or operation | Python | C# |
| --- | --- | --- |
| `nil` | `None` | `null` |
| Number | `int` or `float` | numeric primitive; results are `long` or `double` |
| Text, bool | `str`, `bool` | `string`, `bool` |
| Options table | `dict` with the documented keys | anonymous object or `Dictionary<string, object>` |
| Sequence input | `list` or `tuple` | array or enumerable |
| Live engine table/handle | typed attributes (`entity.x`) and bracket access | typed members (`entity.X`); `entity["field"]` for anything else |
| Data record (`Color4Value`, `Vec3`, options, hits) | live attributes; pass a `dict` | plain C# class copied by value: `new Color4Value(1, 2, 3, 255)` |
| Engine sequence | iterate values; explicit indices are one-based | `foreach (dynamic item in sequence)`; explicit indices are one-based |
| Multiple results | tuple | `ValueTuple` (`var (x, y) = entity.GetWorldPosition()`) |
| Callback returning several results | return a tuple | return a `ValueTuple` |
| Engine buffer | `bytes(handle)`; pass `bytes`/`bytearray` | `(byte[])handle`; pass `byte[]` |
| `async` module name | `async_` | `game.@async` |

Native Python/C# containers keep their native zero-based indexing. Engine table
indices remain one-based, and buffer offsets remain zero-based. Missing fields
return `None`/`null`. Input containers and C# component fields are copied into
engine tables. Use the returned live component or callback `self` to change
runtime state; mutating the original dictionary or C# instance field does not
change the engine copy.

Worker callbacks execute synchronously through a private pipe, can make nested
engine calls, and report language tracebacks on failure. Engine calls must run on
the gameplay callback thread. Each property access crosses that pipe, so keep
per-frame work bounded. Luau coroutine yielding does not translate to Python
`async def`/`await` or C# `Task`/`await`; use lifecycle callbacks and `dt` timers.
`softrequire` still evaluates Luau; use native imports/classes for other languages.

### Embedded Python

Build the direct CPython adapter with:

```sh
cargo build --release --features embedded-python
```

This build needs CPython development/linking files and a matching Python runtime
at launch. It uses the CPython library selected by PyO3 at build time, rather than
starting `python3`. For a Python project, `NEOLOVE_PYTHON_BACKEND=auto` selects
the embedded adapter in a build with this feature; other builds use the worker.
Setting `NEOLOVE_PYTHON` continues to select a worker executable or virtualenv in
auto mode. Use `NEOLOVE_PYTHON_BACKEND=embedded` or `worker` to choose explicitly.
Requesting embedded mode from a build without the feature reports an error.

Engine calls, live fields, component callbacks, and bulk operations convert
directly between Python and the shared engine bindings, without JSON or pipe
round trips. Existing `from neolove import ...`, `requirePython`, scene scripts,
one-based engine sequences, buffers, tuples, and nested callbacks remain
available. Engine access must run on the runtime's engine thread. Python objects
retained past runtime shutdown cannot access expired engine values.

Project source imports, packages, relative package imports, and
`importlib.import_module` share a cache within each runtime. Project modules use
private registry names and unload on shutdown, allowing multiple runtimes to
load the same project independently. Standard libraries and installed native
extensions use the process interpreter. Project `print` and `sys.stdout` go to
the engine output; output from shared libraries may still use process stdio.

The embedded adapter is opt-in while distribution packaging and broader Python
ecosystem compatibility are being completed. It does not change process cwd or
global module search paths. The normal desktop launcher already selects the
project cwd; multiple embedded runtimes in one process share that cwd. Use the
engine's `fs` API or paths relative to `__file__` when a runtime needs its own
project root, and use the worker for dependencies that rely on a separate
interpreter or process-global import changes. Exports do
not yet bundle the matching CPython shared library and standard library.

### Embedded JavaScript and TypeScript

The `embedded-node` feature hosts Node/V8 in the engine process. It uses the
same live engine objects, methods, callbacks, buffers, bulk calls, and field
batches as the worker, with direct tagged values instead of JSON or pipes.

This build needs a C++20 compiler, matching Node 22.18+ development headers and
shared `libnode`, and libuv. Use a Node build with TypeScript stripping enabled
for `.ts` projects. An ordinary standalone `node` executable is insufficient.
The shared library and its dependencies must also be available at launch.

```sh
NEOLOVE_NODE_INCLUDE_DIR=/path/to/node/include/node \
NEOLOVE_NODE_LIB_DIR=/path/to/node/lib \
cargo build --release --features embedded-node --bin neolove
```

Standard system installations can omit the directory overrides. On Linux and
macOS an explicit library directory is added to the executable's runtime search
path; distribute the corresponding runtime dependencies when moving the build.

`NEOLOVE_NODE_BACKEND=auto` selects native hosting when this feature is built.
An explicit `NEOLOVE_NODE` executable continues to select the worker in auto
mode. Set `NEOLOVE_NODE_BACKEND=embedded` or `worker` to choose explicitly.
Embedded mode reports an error when the feature is unavailable; invalid backend
names also report an error.

Each game has its own V8 isolate, Node environment, event loop, and module cache.
`require`, ES modules supported by synchronous Node loading, project packages,
and compatible native addons remain available. The engine pumps timers and
asynchronous I/O once per update. Gameplay callbacks remain synchronous and
cannot return promises. Synchronous script errors return their JavaScript stack
to the engine; `process.exit` stops that game's environment. Engine references
retained after shutdown reject further calls.

Native hosting shares the engine process and cwd. The desktop launcher selects
the project cwd; concurrent runtimes should resolve file paths relative to
`__dirname` or use the engine's `fs` API. Native addons and process-global state
follow Node's rules for multiple environments. Use the worker for dependencies
that require a separate process. The optional feature currently needs an
externally supplied Node runtime; exports do not yet bundle it automatically.

### Embedded C#

Default desktop builds host the CLR in the engine process. Engine calls and
callbacks exchange tagged values directly with the same Rust bindings as Luau,
without JSON, base64, or pipe exchanges. Building the Rust engine does not
require .NET; running a C# project still needs the .NET 8+ SDK and its .NET 8
targeting pack, including for desktop exports.

`NEOLOVE_CSHARP_BACKEND=auto` selects the embedded adapter when compiled in.
Use `NEOLOVE_CSHARP_BACKEND=worker` for a separate process, or `embedded` to
require native hosting. A `--no-default-features --features everything` build retains the worker;
requesting embedded mode from such a build reports an error. Explicitly include
`--features embedded-csharp` to restore the native backend. Invalid backend
names also report an error.

NeoLOVE discovers `hostfxr` under `DOTNET_ROOT` and the SDK installation selected
by `NEOLOVE_DOTNET`. Set `NEOLOVE_HOSTFXR` to a specific hostfxr library if needed.
The small managed host is compiled once into the user cache; project assemblies
are compiled under `.neolove/csharp`. Unchanged sources skip compilation.
The CLR remains loaded for the engine process lifetime.

Each game gets a collectible assembly context with separate static fields,
module initializers, bridge caches, and dynamic binder. Reloads read newly
compiled assemblies while existing instances can keep running. Engine handles
and callbacks stop working when their runtime closes. Unloading is cooperative:
game-created threads, timers, event subscriptions, and external references can
keep managed objects alive; dispose those resources when finished. Native
hosting does not isolate game crashes or arbitrary process-wide changes.

### Typed bindings

Every language's engine API is generated from the canonical Luau declarations
(`types/neolove_engine_api.d.luau`), so names, argument order, optional
parameters and documentation comments match everywhere. `neolove api` and every
build refresh them. See [VS Code and other code editors](manual/code-editors.md) for completion and
error checking while you write.

| Language | Generated file | What you get |
| --- | --- | --- |
| Python | `types/neolove.pyi` | Classes for every engine object, `Literal[...]` for string options, `X \| None` for optional values, `EngineSequence[T]`, tuples for multiple results, and a `...Dict` `TypedDict` for each options record. Pylance, pyright and mypy complete members and catch typos such as `player.x = "oops"`. `entity.AddComponent(core.Light3D)` is typed as `Light3D`. |
| C# | `types/Engine.cs` | A class per engine object (`Entity`, `MeshRenderer3D`, `EcsModule`, ...) with PascalCase properties and methods, XML documentation, `T AddComponent<T>(T component)`, union parameters as overloads, callbacks as `Action`/`Func`, constant classes for string options (`Light3DKind.Spot`), and data records as plain classes. |
| JavaScript / TypeScript | `types/neolove.d.ts` | Full declarations for editors and `tsc`; `addComponent` returns the attached component's type. |
| Rust | `native/sdk/rust/api.rs` (`neolove::api`) | A newtype per engine object with typed getters (`entity.x()?`), setters (`entity.set_x(1.0)?`) and methods, `Option` for optional arguments and results, typed closures for callbacks, plain structs for records, and typed component hooks (`script.on_update(\|entity, state, dt\| ...)`). |
| C | `native/sdk/neolove_api.h` (C11) | Distinct typed engine handles, scalar getters/setters, enums for named string options, native structs for data records, optional scalar values, typed list and result access, component-specific attachment functions, and `NEO_TYPED_UPDATE` hooks. |
| C++ | `native/sdk/neolove_api.hpp` (`neo::api`) | Classes that follow the API's own inheritance (`MeshRenderer3D : ComponentInstance`), `std::optional`, `std::vector`, `std::tuple` and `std::function`, structs for records, and `on_update`/`on_awake`/`on_destroy` component hooks. |

Typed objects are views of the same live engine values. Anything the
declarations do not describe is still reachable: `.Handle`/`entity["field"]` in
C#, `Deref` to `Value` in Rust, and `neo::Value` members in C++.

Data records (`Color4Value`, `Vec3`, raycast hits, option tables) are copied by
value, like Unity's structs: read `light.Color`, change it, then assign it back.
Engine modules, entities and components are live: changing `entity.X` changes
the engine immediately.

C projects include `neolove_api.h` for typed engine operations while the transport remains ABI-compatible with existing C modules. For example:

```c
#include "neolove_api.h"

NeoApiEcsModule world = neo_api_ecs();
NeoApiEntity entity = neo_api_ecs_module_new_entity(
    world, "Lamp", neo_api_ecs_module_get_root(world),
    neo_api_optional_number_some(2.0), neo_api_optional_number_some(3.0));
NeoApiLight3D light = neo_api_entity_add_light_3d(entity);
neo_api_light_3d_set_kind(light, NEO_API_LIGHT_3D_KIND_SPOT);
neo_api_light_3d_set_shadow_distance(light, 40.0);
neo_api_light_3d_set_color(light, (NeoApiColor4Value){255, 210, 160, 255});
```

The generated C header also exposes typed callback constructors and preserves
explicit raw access for dynamic values and heterogeneous unions.
Contributors regenerate every binding with `python3 tools/generate_apis.py`
after changing the declarations (CI runs it with `--check`).

### Typed C# components and entities

C# offers typed views of the same live engine objects, generated for the whole
API (see [Typed bindings](#typed-bindings)). `game.Ecs`, `game.Core`,
`game.App`, `game.Assets`, `game.Physics3D` and the other modules are typed;
`Entity` exposes every transform property, hierarchy operation, component
attachment/removal, `GetWorldPosition()` as a C# tuple, and `Listen` with a
typed `EntityListenInfo` callback. `entity.AddComponent(game.Core.Light3D)`
returns a typed `Light3D`. `Get<T>`, `Set`, `Invoke<T>` and `entity["field"]`
cover fields and methods outside the declarations; `.Handle` exposes the
complete dynamic API and `game.Global<T>(name)` gives a typed view of any
global.

`EngineValue.Call<T>(args)` calls a function with a typed result, without C#'s
dynamic binder. `game.Function(name)` resolves a function handle. For a repeated
single-argument call, `game.Function<TArgument, TResult>(name)` or
`handle.AsFunction<TArgument, TResult>()` supplies an `Invoke(argument)` method:

```csharp
var radians = ((EngineValue)game.Global("math").rad).AsFunction<double, double>();
double angle = radians.Invoke(90);
```

These wrappers keep the resolved function alive; resolve it again to observe a
replacement of that global. Native numeric and boolean arguments use stack
values, and common primitive results avoid boxing. Typed numeric field reads
and writes use the same direct path. Structured arguments, callbacks, strings,
and other result types retain the normal bridge conversions and errors. All
engine access must stay on the gameplay callback thread.

```csharp
using NeoLOVE;

public sealed class Game : IGame
{
    public void Start(GameContext game)
    {
        Entity player = game.Ecs.NewEntity("Player", game.Ecs.Root, 100, 100);
        player.AddComponent(() => new Movement(game));
    }
}

[ComponentPicker]
public sealed class Movement : Component
{
    public Movement(GameContext game) : base(game) { }
    [Inspector] public double speed = 100;
    private int updates;

    public override void Update(Entity entity, ComponentState self, double dt)
    {
        entity.X += self.Get<double>("speed") * dt;
        self.Set("updates", ++updates);
    }
}
```

Override `Awake`, `Update`, and `Destroy` on `Component`; `GameSystem` provides
`Awake(SystemState self)` and `Update(SystemState self, double dt)`. Existing
lowercase `awake`/`update`/`destroy` overrides remain supported and take
precedence over their typed counterparts. Exported lifecycle names match the
engine's lowercase names. Avoid overriding both forms of the same hook.

The public `speed` field declares its default for the engine and Inspector.
`self.Get<double>("speed")` reads the live value, including scene overrides;
private C# fields such as `updates` stay local to that component instance.
Use a fresh component instance for each attachment, or pass a factory as above.
Scene loading constructs a new instance for each attachment. Reusing the same
C# instance or duplicating its engine prototype shares its private C# state.
Typed views pass back to the engine as handles, preserving object identity.
They also work with `Engine.ReadFields`, `WriteFields`, and `InvokeMany`.

Missing reference and nullable values return `null`; `Get<T>(name, fallback)`
supplies an explicit default. A missing non-nullable value throws an error.
Callback numeric arguments convert to the declared C# type, including nullable
numbers and enums. Multicast and open delegates retain normal C# invocation
semantics. Lifecycle callbacks and delegates must be synchronous; registration
rejects `async void`, `Task`, and `ValueTask` callbacks. Public methods exported
from a plain object must have unique names; use an explicitly typed delegate
when a C# method has overloads.

Inherited empty lifecycle hooks do not register worker callbacks. Empty
component updates execute as host-local no-ops, avoiding a pipe exchange per
idle component. A user override still runs normally, including an explicitly
empty override. Active callbacks use compiled invokers cached by method, and
C# caches live namespace handles while continuing to resolve fields live.
Dynamic member reads also bind engine methods: `dynamic move = entity.move;`
can be called without an explicit receiver. Bracket access, such as
`entity["move"]`, reads the raw function when an explicit receiver is needed.

## JavaScript and TypeScript on V8

JavaScript and TypeScript execute on **V8**, the JavaScript engine used by Chromium,
through Node.js 22.18 or newer. Set `NEOLOVE_NODE` to the Node executable if it is
not on PATH. This is a desktop worker, with Node modules rather than browser DOM
APIs. TypeScript uses Node's native type stripping; it does not run a second VM.

Use ordinary CommonJS modules (`require`, `module.exports`) in JavaScript or
`import`/`export` in TypeScript. Include `.ts` in local TypeScript import paths.
Components export their prototype as the default export, `Behaviour`, or
`module.exports`. A direct CommonJS `require` of a TypeScript default export needs
`.default`; scene loading unwraps that automatically.

`neolove api` generates declarations for the shared engine records, constructors,
module functions, and bound methods, plus a `tsconfig.json` if one does not exist.
Run `tsc --noEmit` with TypeScript 5.8+ to check types. Projects importing Node
built-ins can add `@types/node` as a development dependency. Runtime type stripping does
not type-check, and does not support enums, parameter properties, JSX, or runtime
namespaces. See [Node's TypeScript support](https://nodejs.org/api/typescript.html).

Engine globals such as `ecs`, `core`, `app`, and `fs` are available directly
and take precedence over Node's convenience globals. Import `node:fs` explicitly
when you want Node's filesystem module. All engine names also remain available
through `neolove.<name>`. Native arrays use zero-based
indices; live engine sequences keep one-based indexing and support `for...of`.
Multiple engine results become a JavaScript array; destructure it or spread it
when forwarding arguments. Convert a binary engine buffer with
`Uint8Array.from(handle)` and pass `Uint8Array` for binary input. Missing fields
are `null`/`undefined`. Callbacks must return synchronously; do not use Promises
or `async` callbacks for engine lifecycle events.

`Inspector(...)` supports literal defaults and the documented placeholder and
color constructors. The editor reads these declarations without running Node,
imports, or game code. `IComponentPicker(Behaviour)` marks a component for the
picker and is a no-op in the JavaScript/TypeScript worker.

## Reading the sample tabs

Gameplay examples have a tab per language, and the editor's Docs window shows the
one for your project (or the language picked at the top right). Rust, C, and C++
tabs appear in the getting-started chapters and the [Native code](#native-code)
chapter; elsewhere native readers see the Luau sample, labelled, and translate it
with the table in [Working with engine values](#working-with-engine-values).
Blocks labelled **Shared API contract** define the common signature or record
shape in the compact type notation; they are reference declarations, not executable samples.
Shader code, shell commands, and configuration files retain their own languages.
Samples may use objects introduced by the surrounding text. An `update` function
is a callback fragment: attach it to a component or register it with `ecs.addSystem`.

Python tabs include their imports. For C# fragments, add `using NeoLOVE;`,
`using System;`, and `using static NeoLOVE.Engine;`, then put the statements in
`IGame.Start(GameContext game)` or the indicated callback. A prototype sample
ending in `return Behaviour` belongs in a factory returning `dynamic`.
`Engine.Table` creates a mutable options/prototype object; `Engine.Truth` and
`Engine.Length` preserve the shared API's truth and sequence semantics.
JavaScript/TypeScript expose corresponding `neolove.truth` and `neolove.length`
helpers. Native modules remain native: the illustrative Inventory class/module
must be supplied by the project.

Coroutine samples show a frame-callback alternative for non-Luau languages.
Process a bounded amount of work each frame; a worker callback cannot yield
through the Luau coroutine stack. Mobile-specific API examples remain useful for
their signatures, but these four languages currently export to desktop only.

## Bridge performance

Engine work still runs in Rust. The host buffers each outgoing JSON message and
flushes before waiting for a response, reducing pipe writes for Python, C#,
JavaScript, and TypeScript while preserving synchronous, nested callbacks. A
round trip over the pipe costs far more than anything either side computes, so
the bridge is built to make fewer of them.

**Calling a method costs one round trip.** `entity.move(4)` used to resolve the
member, receive a temporary function handle, and then call it — two round trips
and a handle to release. The host now reports which names an object declares as
methods, so the lookup folds into the call. Objects that share a set of methods —
every entity, every component, each engine namespace — share one cached list, so
a worker asks once per kind of object rather than once per object. Names are
taken from what the object itself declares, so a field that happens to share a
name with an engine method, such as `width` or `angle`, still reads as data.

**Reading a sequence costs one round trip.** Iterating an engine array used to
cost a request for its length plus one per element. `for value in entity.values`
now fetches the whole sequence in a single message in every language. Reading one
element at a time still costs one round trip apiece, so prefer iteration.

**Binary data travels as base64.** Buffers used to cross as a JSON array of
integers, roughly four bytes of wire per byte of data plus a boxed number per
element on both sides. Images, audio and network payloads now cost about a third
of the wire and far less encoding work.

**Globals resolve once.** In JavaScript and TypeScript, reading a bare `ecs` or
`window` used to make a request on every access. Engine namespace tables are
captured before project code runs and never replaced, so the first read binds
them for the session. Python's `from neolove import ecs` already did this;
`neolove.ecs` now does too.

V8 reuses live object proxies through weak references, preserving `===` identity
for the same engine object. Reads remain live, and replacing a method takes
effect immediately. C# caches callback parameter metadata rather than reflecting
on every call, and skips rebuilding its assembly when no source has changed since
the last successful build.

**Bulk calls amortize the round trip.** When return values are unused, submit
argument rows with `neolove.call_many(function, rows)` in Python,
`neolove.callMany(function, rows)` in JavaScript/TypeScript, or
`Engine.CallMany(function, rows)` in C#. Use `invoke_many(receiver, name, rows)`,
`invokeMany(receiver, name, rows)`, or `Engine.InvokeMany(receiver, name, rows)`
for a member that must bind its receiver. Python and JavaScript also accept a
bound engine method in `call_many`/`callMany`.

Rows run synchronously in order. Each member is resolved again before invocation,
so replacing it takes effect on the next row. Callbacks may make nested engine
calls, including bulk calls. Return values are discarded; use ordinary calls
when a later calculation needs a result. All arguments are prepared before any
row executes, so use ordinary calls for arguments that depend on earlier rows.
An error stops the batch and reports its zero-based row index; earlier side
effects remain. There is no rollback. Prefer bounded groups (for example, the
operations for one frame) to avoid allocating enormous argument lists.

For a project-defined engine function `record(x)`:

```python
import neolove as neo
neo.call_many(neo.record, [[1], [2], [3]])
```

```javascript
neolove.callMany(neolove.record, [[1], [2], [3]]);
```

```csharp
Engine.CallMany((EngineValue)game.Global("record"), new[] {
    new object[] {1}, new object[] {2}, new object[] {3}
});
```

**Field batches make entity loops practical.** `read_fields` / `readFields` /
`Engine.ReadFields` return local rows for selected fields on a collection of
engine objects. `write_fields` / `writeFields` / `Engine.WriteFields` apply rows
through the normal engine setters. One read and one write replace a round trip
for every individual field access.

For a cached list of moving entities with `x`, `y`, `vx`, and `vy` fields:

```python
rows = neo.read_fields(objects, ["x", "y", "vx", "vy"])
neo.write_fields(objects, ["x", "y"],
                 [[x + vx * dt, y + vy * dt] for x, y, vx, vy in rows])
```

```javascript
const rows = neolove.readFields(objects, ["x", "y", "vx", "vy"]);
neolove.writeFields(objects, ["x", "y"],
    rows.map(([x, y, vx, vy]) => [x + vx * dt, y + vy * dt]));
```

```csharp
object[][] rows = Engine.ReadFields(objects, new[] {"x", "y", "vx", "vy"});
object[][] positions = rows.Select(row => new object[] {
    Convert.ToDouble(row[0]) + Convert.ToDouble(row[2]) * dt,
    Convert.ToDouble(row[1]) + Convert.ToDouble(row[3]) * dt
}).ToArray();
Engine.WriteFields(objects, new[] {"x", "y"}, positions);
```

Rows follow object order, and columns follow field-name order. This is a shallow
snapshot: scalar values are local copies, while engine tables, assets, and other
objects remain live handles. Editing a row does not change the engine until you
write it. Missing fields return the language's null value. Field names must be
strings; each write row must have one value per field and there must be one row
per object. Dimension errors are detected before any setter runs.

Reads and writes proceed in row/column order, including duplicate objects or
field names. Getters and setters can make synchronous callbacks and nested
engine calls. An error identifies its zero-based row and column and stops the
operation; earlier setter effects remain. Returned values from a failed read
are not exposed. A field batch is not a transaction, and ordinary property
access remains live. Use separate calls when arguments or later operations must
observe intermediate changes.

The repository includes opt-in microbenchmarks:

```
cargo test --release --bin neolove benchmark_external_method_dispatch -- --ignored --nocapture
cargo test --release --bin neolove benchmark_bulk_transfer -- --ignored --nocapture
cargo test --release --bin neolove benchmark_language_calls -- --ignored --nocapture --test-threads=1
cargo test --release --bin neolove benchmark_language_bulk_calls -- --ignored --nocapture --test-threads=1
cargo test --release --bin neolove benchmark_entity_updates -- --ignored --nocapture --test-threads=1
```

The first compares the former lookup sequence with the current path in the same
run; the second contrasts bulk and per-element sequence reads and times buffer
transfer. Both measure pipe overhead, not renderer performance or whole-game FPS.
Luau's embedded execution path is unchanged. Keep native calculations local,
retain frequently used engine handles, and avoid unnecessary field reads inside
loops.

## Components and normal imports

Attach a component with `AddComponent` or drag its script onto an entity.
These examples move the owner by 100 units per second. Change the speed in
the Inspector to set a different value for each attachment.

::: tabs
== Luau
```luau
-- scripts/player.luau
local Behaviour = {speed = Inspector(100)}
function Behaviour.update(entity, self, dt)
    entity.x += self.speed * dt
end
IComponentPicker(Behaviour)
return Behaviour
```
```luau
player:AddComponent(require("./scripts/player"))
```

== Python
```python
# scripts/player.py
from neolove import Inspector, IComponentPicker, component

@component
class Behaviour:
    speed = Inspector(100)

    def update(self, dt: float):
        self.entity.x += self.speed * dt

IComponentPicker(Behaviour)
```
```python
from scripts.player import Behaviour
player.AddComponent(Behaviour)
```
You may alias it with `from scripts.player import Behaviour as Player`.

== C#
```csharp
// scripts/Player.cs
using NeoLOVE;
[ComponentPicker]
public class Player : ScriptComponent {
    public Player(GameContext game) : base(game) { }
    [Inspector] public double Speed => Field(100.0);

    protected override void OnUpdate(double dt) {
        Entity.X += Speed * dt;
    }
}
```
```csharp
player.AddComponent(new Player(game));
```
== JavaScript
```javascript
const Behaviour = neolove.component({
    speed: Inspector(100),
    update(dt) {
        this.entity.x += this.speed * dt;
    }
});
IComponentPicker(Behaviour);
module.exports = Behaviour;
```

```javascript
player.AddComponent(require("./scripts/player.js"));
```

== TypeScript
```typescript
const Behaviour = neolove.component({
    speed: Inspector(100),
    update(dt: number) {
        this.entity.x += this.speed * dt;
    }
});
IComponentPicker(Behaviour);
export default Behaviour;
```

```typescript
player.AddComponent(require("./scripts/player.ts").default);
```
:::

- Python's `@component` turns the class into a component definition. Use
  `awake(self)` for initialization, `update(self, dt)` each frame and
  `destroy(self)` for cleanup. Methods can call helper methods. Assignments
  like `self.score += 1` write to the live attachment. The view is created
  per callback, so keep persistent gameplay values in fields.
- JavaScript and TypeScript bind `this` to live state for `awake()`,
  `update(dt)` and `destroy()`. Use method syntax because arrow functions
  capture the surrounding `this`.
- C# provides `Entity` and `State` during `OnAwake()`, `OnUpdate(double dt)`
  and `OnDestroy()`. A property like `Speed => Field(100.0)` supplies a default
  and reads the current value by property name. Use
  `State.Set(nameof(Speed), 120.0)` to change it.

Existing Python dictionaries, JavaScript and TypeScript object exports,
and C# `Component` subclasses keep their original explicit callback arguments.
Systems still receive `update(system, dt)`.

`requirePython(path)` is the path-based adapter used by scene/prefab loading for
`.py` component references. It loads a module's `Behaviour` dictionary and shares
the normal import cache for importable paths. Existing calls remain supported.
`requireCSharp(path)` serves the same scene-loading role for `.cs` paths: the
filename must match one public component class (ignoring case), with a public
`GameContext` constructor or a parameterless constructor. Scene loading creates a
fresh class instance for every attachment, so private fields are independent.
Legacy static `Behaviour` prototypes remain supported.
Each project starts the runtime of its own language. Another one starts when it is
first needed: a game in any language can call `requirePython`, `requireCSharp`,
`requireJavaScript` and `requireNative`, and use [packages](manual/packages.md)
and [plugins](manual/plugins.md) in other languages.
Values cross from one language to the other through the engine, so keep calls between
languages few and large.

## Instance-based C# design

New C# projects implement `IGame` with an instance `Start(GameContext game)`
method. Define exactly one concrete implementation with a public parameterless
constructor. NeoLOVE creates the game object and supplies its context; gameplay
code needs no static fields, singleton, or static API import. `GameContext`
exposes the same engine names and argument order as Luau and Python. Engine
handles support dynamic and typed views, while game architecture uses ordinary C# classes,
interfaces, constructors, private fields, and virtual methods.

`Component` provides optional virtual `awake` and `update` callbacks and a protected
`Game` context. `GameSystem` provides virtual `update(system, dt)` and the same
context. Override only the callbacks you need. Keep injected services and other
C# objects in private/protected fields so they are not copied into engine tables.
Public Inspector fields remain serialized engine defaults: edit the callback's
`self` or the returned live component to update those values. Private instance
fields can be read and written normally in C#.

```csharp
using NeoLOVE;

public sealed class CounterSystem : GameSystem {
    private int frames;
    public CounterSystem(GameContext game) : base(game) { }
    public override void update(dynamic system, double dt) {
        frames++;
        if (frames == 60) Game.print("60 frames elapsed");
    }
}
// Inside IGame.Start: game.ecs.addSystem(new CounterSystem(game));
```

For code-driven attachment, construct a new component per entity and pass shared
services through its constructor. Scene-created components can accept only a
`GameContext` or no constructor arguments; richer dependency graphs are assembled
by game code. The C# Dodge sample creates a `DodgeSession` per game, passing that
instance to its player, enemy, and spawner objects. Its random generator and
shared state are session-owned.

::: details Compatibility with earlier C# projects
The static `Engine` facade and legacy `public static Game.Start()` entry point
remain supported. The instance `IGame` entry point takes precedence when present.
New projects, scene exports, and templates use instance abstractions. This does
not change Luau or Python API names or behavior.
:::

## Output and errors

`print`, `console.log`, `console.warn`, `console.error`, `Console.WriteLine`,
`sys.stderr` and Python's `logging` all write to the editor's console and to the
terminal. Other threads can only write to the terminal.

An error in a running game shows the stack trace of its language. Click it in the
console to open the line of your script in VS Code.

## Inspector and project explorer

**New Script** uses the project language. Drag `.luau`, `.lua`, `.py`, `.js`, `.ts`, or `.cs`
components onto entities. The component picker uses `IComponentPicker(Behaviour)`
in Luau/Python and `[ComponentPicker]` in C#. Export writes a matching entry point
that calls `ecs.loadScene`; the `.neoscene` and `.neoprefab` formats are shared.
User-authored entry points are protected from editor export.

Declare Python Inspector fields on the `@component` class or in the `Behaviour`
dictionary. The class can have any name if it is the only one in the file;
otherwise call the one to attach `Behaviour`.
The editor reads the AST without executing imports or gameplay code. Literal
numbers, booleans, strings, lists/dictionaries, `Color4(...)`, and reference markers
are supported; computed defaults and keyword arguments are not.

C# Inspector discovery also avoids executing project code. Use
`[Inspector] public TYPE Name => Field(default);` on `ScriptComponent`, or
`[Inspector] public TYPE name = default;` on `Component`:

| Type | Default |
| --- | --- |
| `bool`, `string`, `int`, `long`, `float`, `double` | A literal. `[Inspector(0, 1)]` makes a number a slider. |
| `Color4Value` | `new Color4Value(255, 120, 80, 255)` |
| Arrays of these | `new[] { "sword", "key" }` |
| `Entity`, and components such as `Rigidbody2D` | `null`, assigned in the Inspector |
| `ImageHandle`, `SoundHandle`, `ShaderHandle`, `AnimationClip` | `null`, assigned in the Inspector |

Dictionaries can't be edited in the Inspector.

Click the grid icon in the Project panel header to switch between **list** and
**grid** views. The choice is saved in the editor layout. Grid columns adapt to
panel width; both views support scrolling, folder navigation, double-click opening,
right-click menus, and script/prefab/mesh dragging. Hover to read a full filename.

::: tip
For working games, see the repository's `examples/dodge-python` and
`examples/dodge-csharp`, or the standalone samples at
`~/Documents/apps/samples/dodge-javascript` and
`~/Documents/apps/samples/dodge-typescript`. Run any folder with
`neolove run PATH`. Move the mouse to dodge red squares and survive for a higher score.
:::

See [the complete JavaScript and TypeScript Dodge samples](javascript-typescript-samples.md)
for run commands, configuration, full source code, and a walkthrough.

## Migrating an existing project

- [ ] Choose `project.language` and create its entry point.
- [ ] Translate source modules, imports, options containers, and callbacks.
- [ ] Update scene/prefab script paths to the translated components.
- [ ] Keep engine names, argument order, and units unchanged.
- [ ] Refresh tooling with `neolove api`.
- [ ] Test movement, events, scene loading, and exported runtime dependencies.

`servers.host("server.py", port, options)` supports Python server scripts on
desktop, with the same restricted engine globals as Luau servers (`server`, `fs`,
`http`/`https`, `commands`/`cli`). C# gameplay can call networking APIs; separate
C# server-script entry points are not currently supported. JavaScript `.js` and
TypeScript `.ts` server scripts use the same desktop V8 worker. Language workers have
normal operating-system access and are not sandboxes for untrusted code.

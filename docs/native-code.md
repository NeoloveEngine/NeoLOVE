# Native code

Native code is compiled Rust, C, or C++ that runs inside the engine process.
Use it for work where an interpreter is too slow: pathfinding, simulation,
procedural generation, physics helpers, or an interpreter for your own scripting
language. Native code reaches the same engine API as every other language. It can
read and change entities, create them, call engine modules, and call functions
passed in from scripts.

You can use native code two ways:

- **As the project language.** Pick **Rust**, **C**, or **C++** in the Hub, or
  run `neolove new --language rust|c|cpp`. The game starts in native code, and
  New Script creates native components.
- **Next to any other language.** Add a `native/` folder to a Luau, Python, C#,
  JavaScript, or TypeScript project. Scripts load it with `native.require()` or
  `requireNative(path)`.

## Requirements

| Language | Toolchain | Override |
| --- | --- | --- |
| Rust | `cargo` (stable Rust) | `NEOLOVE_CARGO` |
| C | `cc`, `clang`, or `gcc` | `NEOLOVE_CC` |
| C++ | `c++`, `clang++`, or `g++` (C++17) | `NEOLOVE_CXX` |

Native code runs on desktop (Linux, macOS, Windows) and in WebAssembly exports,
where it is compiled into the game (see [Exporting games](#exporting-games)).
Android exports do not support native code yet and stop with an error if the project has
any. Rust, C, and C++ projects cannot be exported for iOS yet either.

## Project layout

```text
my-game/
  neolove.toml          language = "rust" | "c" | "cpp"
  native/
    Cargo.toml          Rust only: a cdylib that depends on the SDK
    src/
      lib.rs | main.c | main.cpp     registers exports and the start hook
      game.rs | game.c | game.cpp    the entry point: start()
      player.rs ...                  components (one file each)
    sdk/                generated SDK; refreshed by `neolove api` and every build
    compile_flags.txt   C/C++ only: compiler flags, for builds and clangd
    link_flags.txt      C/C++ only, optional: libraries to link
  .neolove/native/      build output (ignored by Git)
```

`native/sdk/` is rewritten by NeoLOVE; keep your own code in `native/src/`.
For editor completion, Rust projects point rust-analyzer at `native/Cargo.toml`,
and C/C++ projects set the include paths of Microsoft's C/C++ extension and of clangd
(`native/compile_flags.txt`). New Script and `neolove api` register new Rust files, so
completion works in them before the first run.

## Building

You never run the compiler by hand. The first time a game uses native code (at
startup for native projects, or on the first `native.require()`/`requireNative`
call), NeoLOVE:

1. refreshes `native/sdk/`;
2. builds the library. Rust runs `cargo build --release` with its target folder in
   `.neolove/native/target`. C and C++ compile each changed source file with `-O2`
   and link one shared library;
3. loads a private copy of the library, so a rebuild never overwrites a loaded file.

Builds are incremental: unchanged C/C++ files reuse cached objects, and Cargo
does its own caching. Compiler errors are reported with file and line numbers,
just like script errors.

### Compiler and linker flags

C and C++ builds pass the flags in `native/compile_flags.txt` to the compiler, after
NeoLOVE's own. Write one flag per line; relative paths start in `native/`. A `-std=` flag
applies only to files of its language. The same flags are used for WebAssembly exports.

To link a library, create `native/link_flags.txt` in the same form. It is for desktop
builds only:

```text
-L../vendor/lib
-lchipmunk
```

Prefer static libraries. An export has only the game's own library in it, so players
need any shared library that it uses. Rust projects use Cargo dependencies and `build.rs` instead.

`native.rebuild()` compiles again on request. A running game keeps the library
it already loaded; restart the game to use the new one.

For frequently called functions, keep the module or function in a local
variable. Repeated loads of flat modules reuse callback wrappers within a
game session. Each load still returns an independent table. Modules with
mutable nested defaults are decoded afresh. Engine and data-only exports
use separate caches.

```luau
local add = requireNative("", { access = "data" }).add
local total = add(2, 3)
```

## The entry point

Native-language projects start in `native/src/game.*`. The editor writes
a matching loader for scenes, just as it does for the other languages.

::: tabs
== Rust
```rust
// native/src/game.rs
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    app()?.set_bg(&Color4Value { r: 24.0, g: 26.0, b: 32.0, a: 255.0 })?;

    let ecs = ecs()?;
    let box_ = ecs.new_entity("box", Some(&ecs.root()?), Some(100.0), Some(100.0))?;
    box_.set_size_x(160.0)?;
    box_.set_size_y(90.0)?;
    let rectangle = box_.add_component(&core()?.rect_2d()?)?; // a typed Rect2D
    rectangle.set_color(&color4(80.0, 140.0, 255.0, None)?)?;
    Ok(())
}
```

`native/src/lib.rs` wires it up. `entry!` generates the exported functions the
engine looks for:

```rust
mod game;
mod neolove_components; // generated: registers every component file

neolove::entry!(|native| {
    neolove_components::register(native);
    native.on_start(game::start);
});
```

== C
```c
/* native/src/game.c */
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    neo_api_app_module_set_bg(neo_api_app(), (NeoApiColor4Value){24, 26, 32, 255});
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity box = neo_api_ecs_module_new_entity(
        world, "box", neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(100), neo_api_optional_number_some(100));
    neo_api_entity_set_size_x(box, 160);
    neo_api_entity_set_size_y(box, 90);
    NeoApiBaseDrawableComponent rectangle = neo_api_entity_add_rect_2d(box);
    neo_api_base_drawable_component_set_color(rectangle, (NeoApiColor4Value){80, 140, 255, 255});
}
```

`native/src/main.c` registers it:

```c
#include "neolove.h"
void game_start(void *user);

NEO_REGISTER {
    neo_on_start(game_start, NULL);
}
```

== C++
```cpp
// native/src/game.cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    app().set_bg(Color4Value{24, 26, 32, 255});

    EcsModule world = ecs();
    Entity box = world.new_entity("box", world.root(), 100.0, 100.0);
    box.set_size_x(160);
    box.set_size_y(90);
    Rect2D rectangle = box.add_component(core().rect_2d());
    rectangle.set_color(color4(80, 140, 255));
}
```

`native/src/main.cpp` registers it:

```cpp
#include "neolove.hpp"
extern "C" void game_start(void *);

NEO_REGISTER {
    neo_on_start(game_start, nullptr);
}
```
:::

## Exporting fast functions

An exported function can be called from any language through `native.require()`.
This is the common pattern for speeding up a hot loop in a script-based game.

::: tabs
== Rust
```rust
// in the entry! block of native/src/lib.rs
native.export("distance", |args| {
    let (dx, dy) = (args[2].as_f64() - args[0].as_f64(), args[3].as_f64() - args[1].as_f64());
    Ok((dx * dx + dy * dy).sqrt().into())
});
```

== C
```c
/* native/src/main.c: a library has one NEO_REGISTER block */
#include <math.h>
#include "neolove.h"

static NeoValue distance(const NeoValue *args, size_t count, void *user) {
    (void)user;
    if (count < 4) { neo_raise("distance needs 4 numbers"); return neo_nil(); }
    double dx = neo_to_number(args[2]) - neo_to_number(args[0]);
    double dy = neo_to_number(args[3]) - neo_to_number(args[1]);
    return neo_number(sqrt(dx * dx + dy * dy));
}

NEO_REGISTER {
    neo_export("distance", distance, NULL);
}
```

== C++
```cpp
// native/src/main.cpp: a library has one NEO_REGISTER block
#include <cmath>
#include "neolove.hpp"

NEO_REGISTER {
    neo::export_fn("distance", [](neo::Args a) {
        double dx = a[2].number() - a[0].number(), dy = a[3].number() - a[1].number();
        return std::sqrt(dx * dx + dy * dy);
    });
}
```
:::

Calling it from a script:

::: tabs
== Luau
```luau
local fast = native.require()
print(fast.distance(0, 0, 3, 4)) -- 5
```

== Python
```python
from neolove import native

fast = native.require()
print(fast.distance(0, 0, 3, 4))  # 5.0
```

== C#
```csharp
dynamic fast = game.native.require();
double d = fast.distance(0, 0, 3, 4); // 5
```

== JavaScript
```javascript
const fast = native.require();
print(fast.distance(0, 0, 3, 4)); // 5
```

== TypeScript
```typescript
const fast = native.require();
print(fast.distance(0, 0, 3, 4)); // 5
```
:::

## Native components

A component file in `native/src/` attaches to entities exactly like a script
component. Its callbacks receive `(entity, self, ...)`, the same arguments
documented under [Inspector and Behaviour Scripts](#inspector-and-behaviour-scripts).
**New Script** in the editor creates one from a template, and scripts load it
with `requireNative("native/src/player.rs")`.

- **Rust:** any `.rs` file in `native/src/` that defines `pub fn component(...)` is
  registered automatically under its file name.
- **C and C++:** `NEO_COMPONENT(name)` registers the component when the library
  loads. Use the file name as `name`.

Files can be in folders inside `native/src/` (New Script accepts `enemies/slime`), but
a component is found by its file name alone, so give each a different one. Rust keywords
such as `match` cannot be component names.

::: tabs
== Rust
```rust
// native/src/mover.rs
use neolove::Component;

pub fn component(script: &mut Component) {
    script.field("speed", 100.0);
    // entity: neolove::api::Entity, state: neolove::api::ComponentInstance
    script.on_update(|entity, state, dt| {
        let speed = state.get("speed")?.as_f64();
        entity.set_x(entity.x()? + speed * dt)
    });
}
```

== C
```c
/* native/src/mover.c */
#include "neolove_api.h"

NEO_TYPED_UPDATE(update) {
    double speed = neo_api_component_field_number(state, "speed");
    neo_api_entity_set_x(entity, neo_api_entity_get_x(entity) + speed * dt);
}

NEO_COMPONENT(mover) {
    neo_api_define_number_field("speed", 100);
    neo_module_function("update", update, NULL);
}
```

== C++
```cpp
// native/src/mover.cpp
#include "neolove_api.hpp"
using namespace neo::api;

NEO_COMPONENT(mover) {
    neo::field("speed", 100);
    on_update([](Entity entity, ComponentInstance state, double dt) {
        entity.set_x(entity.x() + state["speed"].number() * dt);
    });
}
```
:::

Fields declared with a literal number, boolean, or string (`field("speed", 100.0)`,
`neo_api_define_number_field("speed", 100)`, `neo::field("speed", 100)`) appear in
the Inspector as editable values. Sliders, colors, and references to entities and
assets have [their own calls](manual/inspector.md#native-fields). `script.component_picker()`,
`neo_component_picker()`, or `neo::component_picker()` lists the component under
[Add Component](manual/inspector.md#custom-component-picker).

## Working with engine values

Native code sees engine values the way Python and C# do: entities, components,
and modules are live handles; numbers, strings, and booleans are copied.

Rust, C and C++ have generated typed APIs in `neolove::api`
(`native/sdk/rust/api.rs`), `neolove_api.h` (C11), and `neo::api`
(`native/sdk/neolove_api.hpp`). Modules, entities and components have typed
getters, setters and methods. Data records are ordinary structs, and typed
optional values and callback adapters follow each language's conventions.
The underlying value ABI remains available for custom or dynamic fields.

| Task | Rust (`neolove::api`) | C++ (`neo::api`) |
| --- | --- | --- |
| Global module | `ecs()?` | `ecs()` |
| Read field | `entity.x()?` | `entity.x()` |
| Write field | `entity.set_x(1.0)?` | `entity.set_x(1)` |
| Call a method | `entity.find_first_child("Hand")?` (`Option<Entity>`) | `entity.find_first_child("Hand")` (`std::optional<Entity>`) |
| Attach a component | `entity.add_component(&core()?.light_3d()?)?` (`Light3D`) | `entity.add_component(core().light_3d())` (`Light3D`) |
| Callback | `entity.listen("leftClick", \|e, info\| { ... Ok(()) })?` | `entity.listen("leftClick", [](Entity e, EntityListenInfo info) { ... })` |

The dynamic API:

| Task | Rust (`neolove::`) | C (`neolove.h`) | C++ (`neo::`) |
| --- | --- | --- | --- |
| Global module | `global("ecs")?` | `neo_global("ecs")` | `neo::global("ecs")` |
| Read field | `v.get("x")?` | `neo_get(v, "x")` | `v["x"]` |
| Write field | `v.set("x", 1)?` | `neo_set(v, "x", neo_int(1))` | `v.set("x", 1)` |
| One-based index | `v.index(1)?` / `v.set_index(1, x)?` | `neo_get_index` / `neo_set_index` | `v[1]` |
| Call a function | `f.call((a, b))?` | `neo_call(f, args, n)` | `f(a, b)` |
| Call a method or module function | `v.invoke("name", (a,))?` | `neo_invoke(v, "name", args, n)` | `v.invoke("name", a)` |
| Sequence items | `v.values()?` | `neo_table_values(v)` | `v.values()` |
| Keys | `v.keys()?` | `neo_table_keys(v)` | `v.keys()` |
| Buffer bytes | `v.buffer()?` | `neo_buffer_read(v)` | `v.buffer()` |
| Same object | `a.same(&b)?` | `neo_equal(a, b)` | `a == b` |
| Convert | `as_f64`, `as_i64`, `as_bool`, `as_str` | `neo_to_number`, `neo_to_int`, `neo_to_bool`, `neo_to_string` | `number()`, `integer()`, `string()` |
| Build a table | `record([("k", v)])`, `Value::Array(..)` | `neo_record`, `neo_array` | `neo::Value::record`, `neo::Value::array` |
| Return several results | `Value::Multi(..)` | `neo_multi` | `neo::Value::multi` |
| Pass a callback | `function(\|args\| ..)` | `neo_function(fn, user)` | `neo::function(lambda)` |
| Print | `print("text")` | `neo_print("text")` | `neo::print("text")` |

`invoke` binds the receiver for methods (the `:` calls in Luau), so
`entity.invoke("AddComponent", (core_rect,))` and `ecs.invoke("newEntity", ...)`
both work. Several results come back as one value: read them with `.at(0)`,
`neo_at(v, 0)`, or `v[0]`.

### Lifetimes

- **Rust:** values are reference-counted. Clone a `Value` to keep it in a
  `static`/`thread_local!`; dropping the last clone releases the handle.
- **C:** values belong to the current scope, which ends when your callback
  returns. Use `neo_keep` / `neo_release` to keep a value longer, and wrap long
  loops in `neo_scope_begin()` / `neo_scope_end()`.
- **C++:** `neo::Value` follows the C scope rules. `neo::Kept` is an RAII owner
  that keeps a value until it is destroyed.

### Errors

An engine error (a bad argument, a script that raised) becomes `Err(Error)` in
Rust, a `neo::Error` exception in C++, and a pending error in C (the call
returns nil; check `neo_error()`). Return an error from a callback with
`Err("message".into())`, `throw`, or `neo_raise("message")`. The caller sees an
ordinary error with its own stack trace, the same as an error from any other
language.

### Threads

Engine calls must happen on the engine thread, inside a callback the engine made.
Worker threads (`std::thread`, `rayon`, `pthread`) can do pure computation;
hand their results back from a callback. Web exports are single-threaded, so code
that must also run in a browser should not depend on threads.

## Data-only modules

A module loaded with `access = "data"` can compute and return values, but cannot
read or change the game. Use it for code that should only answer questions (a
pathfinder, a parser, a scoring function), or to make sure a library you did not
write cannot touch your scene.

::: tabs
== Luau
```luau
local path = requireNative("native/src/pathfinder", { access = "data" })
local route = path.find({ grid = cells, from = { x = 1, y = 1 }, to = { x = 9, y = 4 } })
```
== Python
```python
path = neo.requireNative("native/src/pathfinder", {"access": "data"})
route = path.find({"grid": cells, "from": {"x": 1, "y": 1}, "to": {"x": 9, "y": 4}})
```
== C#
```csharp
dynamic path = Engine.requireNative("native/src/pathfinder", Engine.Table(("access", "data")));
dynamic route = path.find(Engine.Table(("grid", cells), ("from", Engine.Table(("x", 1), ("y", 1))), ("to", Engine.Table(("x", 9), ("y", 4)))));
```
== JavaScript
```javascript
const path = neolove.requireNative("native/src/pathfinder", { access: "data" });
const route = path.find({ grid: cells, from: { x: 1, y: 1 }, to: { x: 9, y: 4 } });
```
== TypeScript
```typescript
const path = neolove.requireNative("native/src/pathfinder", { access: "data" });
const route = path.find({ grid: cells, from: { x: 1, y: 1 }, to: { x: 9, y: 4 } });
```
== Rust
```rust
let options = neolove::record([("access", Value::from("data"))]);
let path = neolove::global("requireNative")?.call(("native/src/pathfinder", options))?;
```
== C
```c
NeoValue options[2] = { neo_string("access"), neo_string("data") };
NeoValue args[2] = { neo_string("native/src/pathfinder"), neo_record(options, 1) };
NeoValue path = neo_call(neo_global("requireNative"), args, 2);
```
== C++
```cpp
neo::Value path = neo::global("requireNative")("native/src/pathfinder",
                                               neo::Value::record({{"access", "data"}}));
```
:::

`native.require(name, { access = "data" })` works the same way. The default,
`access = "engine"`, gives full engine access.

What changes for the native code:

- **Arguments are copies.** Tables arrive as records and arrays, buffers as
  bytes, and numbers, strings, and booleans as usual. Nothing refers back to the
  game, so changing a copy changes nothing in the scene. Functions and engine
  objects inside a table (an entity's methods, say) are left out; passing one
  directly is an error. Tables may not contain themselves and may nest up to 64
  levels.
- **Reading arguments works the same.** `get`, `index`, `len`, `values`, `keys`
  and `buffer` (`neo_get`, `neo_get_index`, `neo_table_len`, and so on in C) read
  records and arrays directly, without calling the engine.
- **The engine is out of reach.** Reading a global, setting a field, or calling
  a function the engine owns fails with an error naming `access = "data"`.
  Returned values (including functions the module returns) follow the same rule.

The same library can be loaded both ways: `requireNative(path)` gives scripts
that need the engine full access, while another script uses the data-only copy.

## Exporting games

`neolove build` compiles the library for the host platform and packages it as
`native/lib/<os>-<arch>.<so|dylib|dll>`. Players do not need a compiler. Native
sources are left out of the export. Building for another operating system needs
that platform's library built there first; cross-compiling is not automatic.

`neolove build --webasm` (the **WebAssembly** build target in the editor) compiles `native/`
for WebAssembly with Emscripten and links it into the game's `.wasm` file:
Rust as a library built with the same compiler as the engine, C and C++ with
`emcc`/`em++` at `-O3`. The tools are installed automatically the first time,
as for any web export. Everything above works the same in a browser, with these
differences:

- there is no shared library to reload, so `native.rebuild()` raises an error;
- the browser build has one thread (see [Threads](#threads));
- Rust crates must build for `wasm32-unknown-emscripten`; most pure-Rust crates
  do, but ones that need operating-system APIs may not.

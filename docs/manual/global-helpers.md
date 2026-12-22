<!-- page: global-helpers | Globals and Helpers -->
# Globals and Helpers

## Foundational values

**Shared API contract (Luau type notation):**

```luau
export type Color4Value = {
    r: number,
    g: number,
    b: number,
    a: number,
}

export type Vec2 = {
    x: number,
    y: number,
}
```

`mouse: Vec2` is the current logical cursor position. `window: Vec2` is the
current logical width (`x`) and height (`y`). The runtime updates the existing
tables so references remain valid. In WebAssembly the tables are read-only
proxies.

## `Color4`

**Shared API contract (Luau type notation):**

```luau
Color4(r: number, g: number, b: number, a: number?) -> Color4Value
```

| Parameters | Returns | Behavior and edge cases |
| --- | --- | --- |
| `r`, `g`, `b`: numeric byte-channel values. `a`: optional alpha, default `255`. | A new `{ r, g, b, a }` table whose fields are integer bytes. | Each channel is clamped to `0..255` and converted to a byte. Values outside that range do not wrap. The returned table is mutable and is not shared with another color. |

::: tabs
== Luau
```luau
local translucentOrange = Color4(300, 128, -20, 96)
assert(translucentOrange.r == 255 and translucentOrange.b == 0)
```

== Python
```python
import math
import neolove as neo
from neolove import *

translucentOrange = Color4(300, 128, -(20), 96)
assert(((translucentOrange.r == 255) and (translucentOrange.b == 0)))
```

== C#
```csharp
dynamic translucentOrange = Color4(300, 128, -(20), 96);
Engine.Global("assert")((Engine.Truth((translucentOrange.r == 255)) ? (translucentOrange.b == 0) : (translucentOrange.r == 255)));
```

== JavaScript
```javascript
let translucentOrange = Color4(300, 128, -(20), 96);
neolove.assert((neolove.truth((translucentOrange.r == 255)) ? (translucentOrange.b == 0) : (translucentOrange.r == 255)));
```

== TypeScript
```typescript
let translucentOrange = Color4(300, 128, -(20), 96);
neolove.assert((neolove.truth((translucentOrange.r == 255)) ? (translucentOrange.b == 0) : (translucentOrange.r == 255)));
```
:::

## `die`

**Shared API contract (Luau type notation):**

```luau
die(reason: string?) -> ()
```

| Parameters | Returns | Behavior and edge cases |
| --- | --- | --- |
| `reason`: optional diagnostic string. | `()`; control does not continue through a normal game frame. | Requests a clean runtime exit. `nil`, `""`, or whitespace-only text becomes `"die() called"`. The reason is reported through the runtime's normal shutdown/error channel; this is not a recoverable `false` result. |

## `softrequire`

**Shared API contract (Luau type notation):**

```luau
softrequire(
    modulePathOrSource: string,
    allowedModules: { [string]: any } | { string }?
) -> any
```

If the first argument resolves to an existing project module, its source runs
in a restricted environment and is cached by resolved path. Otherwise the
argument is compiled as inline Luau and cached by source hash. `allowedModules`
may be a list of permitted global names or a map of names to explicit values.
The sandbox has its own `_G`; unapproved globals are unavailable.

The base sandbox includes `assert`, `error`, `getmetatable`, `ipairs`, `next`,
`pairs`, `pcall`, `rawequal`, `rawget`, `rawlen`, `rawset`, `select`,
`setmetatable`, `tonumber`, `tostring`, `type`, `unpack`, `xpcall`, and the
`math`, `string`, `table`, and `utf8` libraries. A list entry copies that named
runtime global when it exists; a string-keyed map installs the supplied value.

Path inputs may omit `.luau`/`.lua`, and directories resolve to `init.luau`.
Resolved module files must remain inside the project. Inline-source compilation
is attempted only when no file resolves.
Cache keys do not include `allowedModules`; the first successful load for a
given resolved path or source determines the cached result for later calls.

**Parameters.** `modulePathOrSource` is either a project-contained module path
or Luau source text. `allowedModules`, when present, is either an array of
runtime-global names to copy or a string-keyed table whose values are installed
under those keys. A numeric list entry whose global does not exist is simply
not installed.

**Returns and failures.** The function returns every normal value produced by
the loaded chunk according to the loader's module semantics. Resolution,
syntax, runtime, project-boundary, and invalid-allowlist errors raise. A module
which legitimately returns `nil` therefore has the same visible result as any
other nil-returning module; failures never use `nil` as a sentinel.

::: tabs
== Luau
```luau
-- File form: only expose the globals this utility actually needs.
local parser = softrequire("scripts/parser", { "Color4", "Rng" })

-- Source form: inject an explicit dependency without widening the sandbox.
local double = softrequire("return function(n) return dep(n) * 2 end", {
    dep = function(n) return n + 1 end,
})
assert(double(4) == 10)
```

== Python
```python
import math
import neolove as neo
from neolove import *

parser = neo.softrequire("scripts/parser", ["Color4", "Rng"])
def onEvent1(n):
    return (n + 1)
double = neo.softrequire("return function(n) return dep(n) * 2 end", {"dep": onEvent1})
assert((double(4) == 10))
```

== C#
```csharp
dynamic parser = Engine.softrequire("scripts/parser", new object[] { "Color4", "Rng" });
dynamic @double = Engine.softrequire("return function(n) return dep(n) * 2 end", Engine.Table(("dep", (Func<dynamic, dynamic>)((n) => {
    return (n + 1);
}))));
Engine.Global("assert")((@double(4) == 10));
```

== JavaScript
```javascript
let parser = neolove.softrequire("scripts/parser", ["Color4", "Rng"]);
let double = neolove.softrequire("return function(n) return dep(n) * 2 end", {"dep": (n) => {
    return (n + 1);
}});
neolove.assert((double(4) == 10));
```

== TypeScript
```typescript
let parser = neolove.softrequire("scripts/parser", ["Color4", "Rng"]);
let double = neolove.softrequire("return function(n) return dep(n) * 2 end", {"dep": (n: any) => {
    return (n + 1);
}});
neolove.assert((double(4) == 10));
```
:::

## `print` and `require`

**Shared API contract (Luau type notation):**

```luau
print(...any) -> ()
require(modulePath: string) -> any
```

`print` accepts any number of values, returns nothing, applies `tostring`, joins
arguments with tabs, writes one line to stdout, and forwards it to the editor
logger. With no arguments it writes a blank line. A failing custom `__tostring`
metamethod propagates as an error.

`require` accepts one project module path and returns the value exported by the
module. It is the mlua text-module loader rooted at the project. Paths may omit
the script suffix and may resolve a directory's `init` file; missing files,
syntax/runtime errors, and paths escaping the project raise. Successfully
loaded modules are cached, so later calls return the cached export rather than
running top-level code again.

::: tabs
== Luau
```luau
local inventory = require("scripts/inventory")
print("slots", #inventory.slots)
```

== Python
```python
from scripts import inventory
print("slots", len(inventory.slots))
```

== C#
```csharp
// Supply an Inventory class in your project.
var inventory = new Inventory();
print("slots", inventory.slots.Count);
```

== JavaScript
```javascript
const inventory = require("./scripts/inventory.js");
print("slots", inventory.slots.length);
```

== TypeScript
```typescript
import inventory from "./scripts/inventory.ts";
print("slots", inventory.slots.length);
```
:::

## Legacy `bg`

`app.bg` is canonical. If that field is absent, the runtime accepts a global
`bg` color table for older projects.
That legacy path also accepts uppercase `R`, `G`, `B`, and `A` channels;
component colors require lowercase fields as produced by `Color4`.

<!-- page: rng | Random Numbers -->
# Random Numbers

Global: `Rng`

`math.random` shares one hidden global stream, which makes reproducible runs —
procedural generation, replays, deterministic tests — awkward. `Rng` hands out
independent, seedable generators instead. Each is a fast xoshiro256** stream.

::: tabs
== Luau
```luau
local rng = Rng.new(1234)     -- seeded and reproducible
local noise = Rng.new()       -- entropy-seeded
local level = Rng.fromString("level-3") -- stable seed from a name

print(rng:integer(1, 6))      -- a dice roll, 1..6 inclusive
print(rng:number())           -- a float in [0, 1)
print(rng:number(10, 20))     -- a float in [10, 20)
rng:shuffle(deck)             -- in-place Fisher-Yates
local card = rng:pick(deck)   -- a random element
```

== Python
```python
import math
import neolove as neo
from neolove import *

rng = Rng.new(1234)
noise = Rng.new()
level = Rng.fromString("level-3")
print(rng.integer(1, 6))
print(rng.number())
print(rng.number(10, 20))
rng.shuffle(deck)
card = rng.pick(deck)
```

== C#
```csharp
dynamic rng = Rng.@new(1234);
dynamic noise = Rng.@new();
dynamic level = Rng.fromString("level-3");
print(rng.integer(1, 6));
print(rng.number());
print(rng.number(10, 20));
rng.shuffle(deck);
dynamic card = rng.pick(deck);
```

== JavaScript
```javascript
let rng = Rng.new(1234);
let noise = Rng.new();
let level = Rng.fromString("level-3");
print(rng.integer(1, 6));
print(rng.number());
print(rng.number(10, 20));
rng.shuffle(deck);
let card = rng.pick(deck);
```

== TypeScript
```typescript
let rng = Rng.new(1234);
let noise = Rng.new();
let level = Rng.fromString("level-3");
print(rng.integer(1, 6));
print(rng.number());
print(rng.number(10, 20));
rng.shuffle(deck);
let card = rng.pick(deck);
```
:::

`Rng(seed)` is shorthand for `Rng.new(seed)`.

**Shared API contract (Luau type notation):**

```luau
export type RngModule = {
    new: (seed: number?) -> RngInstance,
    fromString: (text: string) -> RngInstance,
} & ((seed: number?) -> RngInstance)
```

## Module functions

| Canonical function | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `Rng.new(seed?)` (`Rng(seed?)` callable shorthand) | Optional integer-compatible numeric seed. | New independent `RngInstance`. | With a seed, identical integer values produce identical streams. Without one, wall-clock entropy plus a process counter makes adjacent instances best-effort distinct. Numeric seeds are converted to the runtime's 64-bit integer representation; this is deterministic randomness, not cryptographic randomness. |
| `Rng.fromString(text)` | Arbitrary UTF-8 string. | New independently seeded `RngInstance`. | Hashes the exact string bytes with a stable built-in hash, so the same text reproduces across runs. Case, whitespace, and normalization differences produce different seeds. Hash collisions are possible. |

## Instance methods

| Canonical method | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `rng:next()` | None. | Float in `[0, 1)`. | Advances the stream once with 53 bits of floating-point resolution. |
| `rng:number(min?, max?)` (`float`, `range` aliases) | No bounds; one `max`; or `min, max`. | With no bounds `[0,1)`; one bound scales from zero toward `max`; two bounds interpolate from `min` toward but not including `max`. | Bounds are not reordered: reversed two-bound input travels downward from `min` toward `max`. Equal bounds always return that bound. NaN/infinite bounds propagate non-finite arithmetic and should be avoided. |
| `rng:integer(min, max?)` (`int` alias) | One integer `max`, or inclusive `min, max`. | Integer uniformly selected from the inclusive range. | One argument means `[1,max]`. Two bounds are order-insensitive. Equal bounds return that value. The runtime also accepts no arguments and returns a raw signed 64-bit stream value, but this compatibility behavior is intentionally absent from the typed API. |
| `rng:boolean(p?)` (`bool` alias) | Optional probability, default `0.5`. | `boolean`. | Advances once and compares with `p`: `p <= 0` is always false and `p >= 1` always true; NaN is false. Values are not otherwise clamped. |
| `rng:sign()` | None. | Exactly `-1` or `1`. | Each outcome is equally likely and advances the stream. |
| `rng:angle()` | None. | Radians in `[0, 2π)`. | Suitable for `math.cos`/`math.sin`; `2π` itself is excluded. |
| `rng:unit()` | None. | Unit-vector components `x, y`. | Samples an angle then returns cosine and sine. Floating-point rounding can make length differ microscopically from one. |
| `rng:pick(list)` | Array-like table. | One array element, or `nil` when raw length is zero. | Uses indices `1..#list`. Sparse holes can therefore return `nil`, which is indistinguishable from an empty list or an element intentionally containing nil. |
| `rng:shuffle(list)` | Mutable array-like table. | The exact same table. | Fisher–Yates shuffles indices `1..#list` in place. Sparse/non-array keys are not rearranged. Empty and one-item arrays are returned unchanged. |
| `rng:seed(seed)` | Integer-compatible numeric seed. | `()` | Replaces the instance state; the next result matches a fresh generator with the same seed. Clones remain independent and are not reseeded. |
| `rng:clone()` (`Clone` alias) | None. | New independent `RngInstance` at the same stream position. | The clone initially produces the same future sequence; advancing/reseeding either one does not affect the other. |

Two generators created with the same seed produce identical sequences, which is
what makes seeded worlds and deterministic tests reproducible.

::: tabs
== Luau
```luau
local layout = Rng.fromString("world:desert:3")
local replay = layout:clone()
local x, y = layout:unit()
assert(replay:unit() == x) -- first return value is identical

local rewards = { "coin", "gem", "key" }
layout:shuffle(rewards)
print(layout:pick(rewards))
```

== Python
```python
import math
import neolove as neo
from neolove import *

layout = Rng.fromString("world:desert:3")
replay = layout.clone()
x, y = layout.unit()
assert((replay.unit()[0] == x))
rewards = ["coin", "gem", "key"]
layout.shuffle(rewards)
print(layout.pick(rewards))
```

== C#
```csharp
dynamic layout = Rng.fromString("world:desert:3");
dynamic replay = layout.clone();
object[] values1 = layout.unit();
dynamic x = values1[0];
dynamic y = values1[1];
Engine.Global("assert")((replay.unit()[0] == x));
dynamic rewards = new object[] { "coin", "gem", "key" };
layout.shuffle(rewards);
print(layout.pick(rewards));
```

== JavaScript
```javascript
let layout = Rng.fromString("world:desert:3");
let replay = layout.clone();
let [x, y] = layout.unit();
neolove.assert((replay.unit()[0] == x));
let rewards = ["coin", "gem", "key"];
layout.shuffle(rewards);
print(layout.pick(rewards));
```

== TypeScript
```typescript
let layout = Rng.fromString("world:desert:3");
let replay = layout.clone();
let [x, y] = layout.unit();
neolove.assert((replay.unit()[0] == x));
let rewards = ["coin", "gem", "key"];
layout.shuffle(rewards);
print(layout.pick(rewards));
```
:::

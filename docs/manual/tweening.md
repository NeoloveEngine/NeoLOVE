<!-- page: tweening | Tweening API -->
# Tweening API

Globals: `tweening`, `tween` (same table)

**Shared API contract (Luau type notation):**

```luau
export type EasingStyle = "linear" | "sine" | "quad" | "cubic" | "quart"
    | "quint" | "expo" | "circ" | "back" | "bounce"
export type EasingDirection = "in" | "out" | "inOut" | "in_out"

export type TweenHandle = {
    id: number,
    cancel: (self: TweenHandle) -> boolean,
    Cancel: (self: TweenHandle) -> boolean,
    isDone: (self: TweenHandle) -> boolean,
    IsDone: (self: TweenHandle) -> boolean,
}

export type TweeningModule = {
    to: (target: { [any]: any }, key: any, value: number, duration: number,
        style: EasingStyle?, direction: EasingDirection?, onComplete: (() -> ())?) -> TweenHandle,
    new: (target: { [any]: any }, key: any, value: number, duration: number,
        style: EasingStyle?, direction: EasingDirection?, onComplete: (() -> ())?) -> TweenHandle,
    create: (target: { [any]: any }, key: any, value: number, duration: number,
        style: EasingStyle?, direction: EasingDirection?, onComplete: (() -> ())?) -> TweenHandle,
    cancelAll: () -> number,
    cancel_all: () -> number,
    count: () -> number,
    ease: (t: number, style: EasingStyle?, direction: EasingDirection?) -> number,
    update: (dt: number) -> (),
    _update: (dt: number) -> (),
}
```

### Module functions

| Canonical function | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `tweening.to(target, key, value, duration, style?, direction?, onComplete?)` (`new`, `create` aliases) | Mutable target table; exact key; numeric destination; finite non-negative seconds; optional easing style/direction; optional zero-argument completion callback. | New active `TweenHandle`. | Reads the target's numeric starting value immediately. Progress is clamped to `0..1`; zero duration reaches the destination on the next positive update. Completion writes the exact destination, invokes the callback once, and releases registry references. Missing/non-numeric start/destination, invalid duration/easing, or non-function callback raises without a useful handle. Concurrent tweens for the same key both write in update order; cancel the old one explicitly. |
| `tweening.cancelAll()` (`cancel_all` alias) | None. | Number of live tweens newly cancelled. | Already completed/cancelled entries are not counted. Completion callbacks do not run for cancellation. |
| `tweening.count()` | None. | Number of currently live tween entries. | Terminal tweens are excluded after registry cleanup even if handles remain referenced. |
| `tweening.ease(t, style?, direction?)` | Numeric progress and optional easing names. | Eased numeric progress. | Evaluates without creating state. Input progress is clamped to `0..1`; defaults are `linear` and `out`; unknown names raise. Some styles such as back/bounce can overshoot within their mathematical curve even though input is clamped. |
| `tweening.update(dt)` (`_update` alias) | Elapsed seconds. | `()` | Advances all live tweens. The engine calls `_update` once per frame. Manual use adds another advance; negative/non-finite `dt` is invalid or clamped by runtime validation and should not be supplied. |

Accepted style aliases are `sin`, `quadratic`, `quartic`, `quintic`,
`exponential`, and `circular`. Direction parsing ignores `_` and `-`, so
`inOut`, `in_out`, and `in-out` are equivalent. Unknown names raise.

`cancelAll`/`cancel_all` return the number newly cancelled. `count` counts live
tweens. `ease` evaluates without creating a tween. `update` and `_update` are
the same function; the engine calls `_update` automatically, so gameplay should
not call either unless it deliberately wants an extra advance.

### Handle methods

| Canonical method | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `handle:cancel()` (`Cancel` alias) | None. | `true` if a live tween was cancelled; otherwise `false`. | Idempotent. Leaves the target at its current interpolated value and suppresses `onComplete`. |
| `handle:isDone()` (`IsDone` alias) | None. | `boolean`. | True after normal completion or cancellation. Use your own flag inside `onComplete` if those outcomes must be distinguished. |

::: tabs
== Luau
```luau
local fade = tweening.to(panel, "opacity", 0, 0.25, "sine", "out", function()
    panel.entity:delete()
end)

-- Later, if the panel must stay:
if not fade:isDone() then fade:cancel() end
```

== Python
```python
import math
import neolove as neo
from neolove import *

def onEvent1():
    panel.entity.delete()
fade = tweening.to(panel, "opacity", 0, 0.25, "sine", "out", onEvent1)
if bool(not (bool(fade.isDone()))):
    fade.cancel()
```

== C#
```csharp
dynamic fade = tweening.to(panel, "opacity", 0, 0.25, "sine", "out", (Action)(() => {
    panel.entity.delete();
}));
if (Engine.Truth(!(Engine.Truth(fade.isDone())))) {
    fade.cancel();
}
```

== JavaScript
```javascript
let fade = tweening.to(panel, "opacity", 0, 0.25, "sine", "out", () => {
    panel.entity.delete();
});
if (neolove.truth(!(neolove.truth(fade.isDone())))) {
    fade.cancel();
}
```

== TypeScript
```typescript
let fade = tweening.to(panel, "opacity", 0, 0.25, "sine", "out", () => {
    panel.entity.delete();
});
if (neolove.truth(!(neolove.truth(fade.isDone())))) {
    fade.cancel();
}
```
:::

<!-- page: animation | Animation API -->
# Animation API

Globals: `animation`, `animations` (same table)

**Shared API contract (Luau type notation):**

```luau
export type AnimationKeyframe = {
    time: number,
    value: number,
    out_x: number?, out_y: number?,
    in_x: number?, in_y: number?,
}

export type AnimationTrack = {
    property: string,
    interpolation: "linear" | "step" | "hold" | "bezier"?,
    keys: { AnimationKeyframe },
}

export type AnimationClip = {
    duration: number?,
    looping: boolean?,
    looped: boolean?,
    tracks: { AnimationTrack },
}

export type AnimationHandle = {
    id: number,
    play: (self: AnimationHandle) -> (),
    pause: (self: AnimationHandle) -> (),
    stop: (self: AnimationHandle) -> (),
    seek: (self: AnimationHandle, time: number) -> (),
    setSpeed: (self: AnimationHandle, speed: number) -> (),
    isPlaying: (self: AnimationHandle) -> boolean,
}

export type AnimationModule = {
    load: (path: string) -> AnimationClip,
    Load: (path: string) -> AnimationClip,
    new: (target: { [any]: any }, clip: AnimationClip) -> AnimationHandle,
    create: (target: { [any]: any }, clip: AnimationClip) -> AnimationHandle,
    play: (target: { [any]: any }, clip: AnimationClip) -> AnimationHandle,
    update: (dt: number) -> (),
    _update: (dt: number) -> (),
}
```

### Module functions

| Canonical function | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `animation.load(path)` (`Load` alias) | Project/data/resource `.neoanim` path. | Parsed mutable `AnimationClip`. | Loads JSON without creating a player. Missing/invalid files, malformed tracks/keys, nonnumeric required fields, and path failures raise. `duration` defaults to the latest key time and is raised to at least that time if supplied shorter. Looping defaults false; `looped` aliases `looping`. |
| `animation.new(target, clip)` (`create` alias) | Mutable target table and clip table. | Paused `AnimationHandle`. | Validates/prepares tracks and registers a player at time zero. Target properties are not advanced until play/manual update. Invalid clip/target fields raise. The player retains references while registered. |
| `animation.play(target, clip)` | Mutable target and clip. | Playing `AnimationHandle`. | Convenience constructor equivalent to creating then calling `:play()`. Initial key values are applied according to player sampling/update timing. |
| `animation.update(dt)` (`_update` alias) | Elapsed seconds. | `()` | Advances registered players once. Engine-managed under `_update`; manual calls double-advance. Non-finite/negative `dt` should not be supplied. |

Tracks write numeric target properties by exact string key. Keys are sampled in
time order. `step` and `hold` retain the earlier value. `cubic` and `ease` alias
`bezier`. Bezier x handles clamp to `0..1`; defaults are outgoing `(0.333, 0)`
and incoming `(0.667, 1)`. Linear is the track default.

### Handle methods

| Method | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `player:play()` | None. | `()` | Sets playback active. A finished non-looping player can be played again according to its current/finished state; use `stop` or `seek(0)` when an explicit rewind is required. |
| `player:pause()` | None. | `()` | Stops time advancement while preserving current time and target values. Repeated calls are harmless. |
| `player:stop()` | None. | `()` | Pauses, rewinds to time zero, clears finished state, and applies/schedules the initial sample according to runtime player behavior. It does not unregister the handle. |
| `player:seek(time)` | Desired seconds. | `()` | Clamps to `0..clip.duration`, clears finished state, and samples all tracks at that time. Non-finite time is invalid. Seeking does not itself choose playing versus paused. |
| `player:setSpeed(speed)` | Finite non-negative multiplier. | `()` | `0` freezes advancement while preserving `isPlaying`; `1` is normal. Negative/non-finite values raise. Reverse playback is not supported. |
| `player:isPlaying()` | None. | `boolean`. | True only while active; paused/stopped/finished non-looping players return false. Looping players remain active until paused/stopped. |

Tracks write numeric target properties by exact string key. Keys are sampled in
time order. `step` and `hold` retain the earlier value. `cubic` and `ease` alias
`bezier`. Bezier x handles clamp to `0..1`; defaults are outgoing `(0.333, 0)`
and incoming `(0.667, 1)`. Linear is the track default. Players remain
registered after finishing and can be played again.

::: tabs
== Luau
```luau
local clip = animation.load("animations/open.neoanim")
local player = animation.play(door, clip)

-- Scrubbing does not require a second clip or target.
player:pause()
player:seek((clip.duration or 0) * 0.5)
player:setSpeed(1.5)
player:play()
```

== Python
```python
import math
import neolove as neo
from neolove import *

clip = animation.load("animations/open.neoanim")
player = animation.play(door, clip)
player.pause()
player.seek(((clip.duration or 0) * 0.5))
player.setSpeed(1.5)
player.play()
```

== C#
```csharp
dynamic clip = animation.load("animations/open.neoanim");
dynamic player = animation.play(door, clip);
player.pause();
player.seek(((Engine.Truth(clip.duration) ? clip.duration : 0) * 0.5));
player.setSpeed(1.5);
player.play();
```

== JavaScript
```javascript
let clip = animation.load("animations/open.neoanim");
let player = animation.play(door, clip);
player.pause();
player.seek(((neolove.truth(clip.duration) ? clip.duration : 0) * 0.5));
player.setSpeed(1.5);
player.play();
```

== TypeScript
```typescript
let clip = animation.load("animations/open.neoanim");
let player = animation.play(door, clip);
player.pause();
player.seek(((neolove.truth(clip.duration) ? clip.duration : 0) * 0.5));
player.setSpeed(1.5);
player.play();
```
:::

## `core.AnimationController`

The component wrapper is documented with the other non-rendering components.
It creates a player for `animation`, honors `autoplay`, overrides clip looping
with its own `looping`, and forwards its `speed` each frame.

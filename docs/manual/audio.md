<!-- page: audio | Audio API -->
# Audio API

Global: `audio`

**Shared API contract (Luau type notation):**

```luau
export type SpatialAudio3DOptions = {
    voice_id: number?,
    looping: boolean?,
    volume: number?,
    min_distance: number?,
    max_distance: number?,
    rolloff: number?,
    distance_model: "inverse" | "linear" | "exponential"?,
}

export type AudioModule = {
    play: (sound: SoundHandle, looped: boolean?, volume: number?) -> (),
    playOnce: (sound: SoundHandle, volume: number?) -> (),
    stop: (sound: SoundHandle) -> (),
    setVolume: (sound: SoundHandle, volume: number) -> (),
    playSpatial: (sound: SoundHandle, x: number, y: number, looped: boolean?, volume: number?) -> (),
    setPosition: (sound: SoundHandle, x: number, y: number) -> boolean,
    setListenerPosition: (x: number, y: number) -> (),
    playSpatial3D: (sound: SoundHandle, x: number, y: number, z: number, options: SpatialAudio3DOptions?) -> number,
    updateSpatial3D: (voiceId: number, x: number, y: number, z: number, options: SpatialAudio3DOptions?) -> boolean,
    stopSpatial3D: (voiceId: number) -> (),
    setListener3D: (x: number, y: number, z: number, forwardX: number, forwardY: number, forwardZ: number, upX: number, upY: number, upZ: number, earDistance: number?) -> (),
}
```

| Function | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `play(sound, looped?, volume?)` | Live `SoundHandle`; optional loop flag (default `false`); optional gain (default `1`). | `()` | Starts or restarts non-spatial playback associated with this handle. Gain clamps to `0..1`. Invalid/unloaded sound data or an unavailable audio device raises/reports through the platform audio backend. |
| `playOnce(sound, volume?)` | Live sound and optional gain. | `()` | Exact convenience behavior of `play(sound, false, volume)`. A later `play` on the same handle replaces its associated playback. |
| `stop(sound)` | Sound whose associated playback should stop. | `()` | Stops both looping and one-shot playback tracked for the handle. Calling it when nothing is active is a no-op; an unloaded handle is not a valid sound argument. |
| `setVolume(sound, volume)` | Sound and numeric gain. | `()` | Changes the tracked active playback, clamping to `0..1`. If no playback is active there is nothing to modify; use the next `play` call's volume. |
| `playSpatial(sound, x, y, looped?, volume?)` | Live sound, world-space emitter position, optional loop flag and gain. | `()` | Starts/restarts tracked 2D spatial playback. Attenuation depends on distance from the current listener. Non-finite coordinates are invalid. |
| `setPosition(sound, x, y)` | Sound and new world-space emitter coordinates. | `true` when an active spatial emitter moved; `false` when none exists. | Non-spatial playback does not count as an emitter. |
| `setListenerPosition(x, y)` | World-space listener coordinates. | `()` | Affects current and future spatial playback. The listener is global; the Camera component does not move it automatically. |
| `playSpatial3D(sound, x, y, z, options?)` | Live sound, world-space position, and optional voice/loop/gain/distance settings. | Independent numeric voice id. | Starts a native 3D voice. Reusing an explicit `voice_id` replaces only that voice, so separate entities may share one sound. Distances sanitize to `min_distance >= 0.001`, `max_distance >= min_distance`; volume clamps to `0..1` and rolloff to non-negative. Snake-case fields and the declared camel-case aliases are accepted. |
| `updateSpatial3D(voiceId, x, y, z, options?)` | Existing voice, current position, and live settings. | `true` while the voice exists. | Moves the emitter and applies edited gain/attenuation without restarting playback. Returns `false` for a missing or completed native one-shot. |
| `stopSpatial3D(voiceId)` | Voice returned by `playSpatial3D`. | `()` | Stops only that 3D voice; it does not stop another source using the same sound asset. |
| `setListener3D(...)` | Position, forward/up vectors, and optional ear separation. | `()` | Updates current and future 3D voices. Native output uses oriented listener-relative stereo plus the same WebAudio distance equations used by the browser. Prefer `AudioListener3D` for automatic world-transform synchronization. |

Volume is clamped to `0..1`. Browser playback is subject to user-gesture
autoplay restrictions. `SpatialSound2D` is preferable when the emitter should
follow an entity automatically.

For 3D scenes, prefer `AudioSource3D` and `AudioListener3D`. Their component
updates resolve the same nested world transforms used by rendering and physics,
and each source owns an independent voice even when sounds are shared.

::: tabs
== Luau
```luau
local bell = assets.loadSound("assets/bell.wav")
audio.setListenerPosition(player:GetWorldPosition())
local towerX, towerY = tower:GetWorldPosition()
audio.playSpatial(bell, towerX, towerY, false, 0.8)
```

== Python
```python
import math
import neolove as neo
from neolove import *

bell = assets.loadSound("assets/bell.wav")
audio.setListenerPosition(*player.GetWorldPosition())
towerX, towerY = tower.GetWorldPosition()
audio.playSpatial(bell, towerX, towerY, False, 0.8)
```

== C#
```csharp
dynamic bell = assets.loadSound("assets/bell.wav");
Engine.Invoke(audio, "setListenerPosition", (object[])player.GetWorldPosition());
object[] values1 = tower.GetWorldPosition();
dynamic towerX = values1[0];
dynamic towerY = values1[1];
audio.playSpatial(bell, towerX, towerY, false, 0.8);
```

== JavaScript
```javascript
let bell = assets.loadSound("assets/bell.wav");
audio.setListenerPosition(...player.GetWorldPosition());
let [towerX, towerY] = tower.GetWorldPosition();
audio.playSpatial(bell, towerX, towerY, false, 0.8);
```

== TypeScript
```typescript
let bell = assets.loadSound("assets/bell.wav");
const [listenerX, listenerY] = player.GetWorldPosition();
audio.setListenerPosition(listenerX, listenerY);
let [towerX, towerY] = tower.GetWorldPosition();
audio.playSpatial(bell, towerX, towerY, false, 0.8);
```
:::

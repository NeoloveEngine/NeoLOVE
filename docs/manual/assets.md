<!-- page: assets | Assets API -->
# Assets API

Global: `assets`

**Shared API contract (Luau type notation):**

```luau
export type AssetsModule = {
    loadImage: (pathOrBase64Png: string) -> ImageHandle,
    loadImageBase64: (base64Png: string) -> ImageHandle,
    snapPhoto: (x: number, y: number, x2: number, y2: number) -> ImageHandle,
    newImage: (width: number, height: number, color: Color4Value?) -> ImageHandle,
    loadSound: (path: string) -> SoundHandle,
    newSound: (sampleRate: number, channels: number, len: number, fill: number?) -> SoundHandle,
    unloadImage: (value: string | ImageHandle) -> boolean,
    unloadSound: (value: string | SoundHandle) -> boolean,
    gc: () -> (number, number),
}
```

## Image functions

| Function | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `loadImage(pathOrBase64Png)` | A project/data resource path, raw PNG base64, `base64:...`, or `data:image/png;base64,...`. | Live `ImageHandle`. | File loads are cached by resolved path. Base64 is decoded as PNG. Missing files, malformed base64, unsupported/corrupt image data, and path violations raise. An explicitly unloaded cached image is decoded again on the next load. `.hdr` and `.exr` images keep their light for [HDR skies](component-environment3d.md#hdr-skies); everything else, pixel methods included, sees an 8-bit version in display colors, with what is brighter than white cut off. Editing a pixel leaves only that version. |
| `loadImageBase64(base64Png)` | Raw, `base64:`-prefixed, or PNG data-URI text. | Live `ImageHandle`. | Bypasses path detection and decodes PNG bytes. Invalid encoding/data raises; equivalent text may share the base64 cache. |
| `snapPhoto(x, y, x2, y2)` | Opposite rectangle corners in logical screen pixels. | New mutable `ImageHandle` containing the clipped region. | Coordinates may be supplied in either order and are clipped to the last completed frame. It raises before a frame exists or if clipping leaves no positive-area region. The snapshot does not update with future frames. |
| `newImage(width, height, color?)` | Numeric dimensions and optional initial color, default opaque white. | New mutable `ImageHandle`. | Dimensions are converted to integer pixel counts and capped at `65535` each; non-positive/invalid dimensions raise. Every pixel receives a copy of the clamped color. |
| `unloadImage(value)` | Cached path/base64 key or an `ImageHandle`. | `true` if a live cache/handle was invalidated; otherwise `false`. | Unloading is idempotent. Other references to the same handle become unusable; a later path load creates a live replacement. |

**Shared API contract (Luau type notation):**

```luau
export type ImageHandle = {
    width: (self: ImageHandle) -> number,
    height: (self: ImageHandle) -> number,
    size: (self: ImageHandle) -> (number, number),
    getPixel: (self: ImageHandle, x: number, y: number) -> Color4Value,
    setPixel: ((self: ImageHandle, x: number, y: number, color: Color4Value) -> ())
        & ((self: ImageHandle, x: number, y: number,
            r: number, g: number, b: number, a: number?) -> ()),
    fill: ((self: ImageHandle, color: Color4Value) -> ())
        & ((self: ImageHandle, r: number, g: number, b: number, a: number?) -> ()),
    upload: (self: ImageHandle) -> (),
    export: (self: ImageHandle, path: string) -> (),
    save: (self: ImageHandle, path: string) -> (),
    unload: (self: ImageHandle) -> (),
    isUnloaded: (self: ImageHandle) -> boolean,
}
```

Pixels are zero-based. Both mutation methods accept a `Color4` table or separate
`r,g,b[,a]` channels, clamped to bytes. `setPixel` and `fill` modify the CPU
copy; call `upload` before expecting an already uploaded texture to reflect
changes.

| Canonical method | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `image:width()` | None. | Pixel width as an integer. | Raises after unload. |
| `image:height()` | None. | Pixel height as an integer. | Raises after unload. |
| `image:size()` | None. | Width, then height. | Both results match the methods above; raises after unload. |
| `image:getPixel(x, y)` | Zero-based integer pixel coordinates. | New `Color4Value` table for that pixel. | Raises when either coordinate is outside the image or the handle is unloaded. Mutating the returned table does not edit the image. |
| `image:setPixel(x, y, color)` | Coordinates plus `Color4Value`; the runtime also accepts `x, y, r, g, b, a?`. | `()` | Updates the CPU copy at exactly one pixel. Channels clamp to bytes. Out-of-range coordinates/unloaded handles raise. Call `upload()` to refresh a texture already sent to the renderer. |
| `image:fill(color)` | `Color4Value`; the runtime also accepts `r, g, b, a?`. | `()` | Replaces every CPU-side pixel. It does not resize or automatically re-upload an existing GPU texture. |
| `image:upload()` | None. | `()` | Uploads or refreshes renderer texture data from the CPU copy. Repeated calls are allowed; unloaded handles raise. |
| `image:export(path)` (`save` alias) | Destination path. | `()` | Encodes the current CPU copy as PNG. Adds `.png` when no extension is present; any other extension raises. Relative paths use the writable data root and parent directories are created where supported. I/O/encoding failures raise. |
| `image:unload()` | None. | `()` | Invalidates the handle and associated cached/render resources. Repeating it is safe; all data methods subsequently raise. Use `isUnloaded()` when the distinction matters. |
| `image:isUnloaded()` | None. | `boolean`. | Never raises solely because the handle is unloaded. |

::: tabs
== Luau
```luau
local checker = assets.newImage(16, 16, Color4(20, 20, 24))
for y = 0, 15 do
    for x = 0, 15 do
        if (x + y) % 2 == 0 then
            checker:setPixel(x, y, Color4(240, 90, 160))
        end
    end
end
checker:upload()
checker:save("generated/checker.png")
```

== Python
```python
import math
import neolove as neo
from neolove import *

checker = assets.newImage(16, 16, Color4(20, 20, 24))
for y in range(0, 15 + 1, 1):
    for x in range(0, 15 + 1, 1):
        if bool((((x + y) % 2) == 0)):
            checker.setPixel(x, y, Color4(240, 90, 160))
checker.upload()
checker.save("generated/checker.png")
```

== C#
```csharp
dynamic checker = assets.newImage(16, 16, Color4(20, 20, 24));
for (int y = 0; y <= 15; y += 1) {
    for (int x = 0; x <= 15; x += 1) {
        if (Engine.Truth((((x + y) % 2) == 0))) {
            checker.setPixel(x, y, Color4(240, 90, 160));
        }
    }
}
checker.upload();
checker.save("generated/checker.png");
```

== JavaScript
```javascript
let checker = assets.newImage(16, 16, Color4(20, 20, 24));
for (let y = 0; y <= 15; y += 1) {
    for (let x = 0; x <= 15; x += 1) {
        if (neolove.truth((((x + y) % 2) == 0))) {
            checker.setPixel(x, y, Color4(240, 90, 160));
        }
    }
}
checker.upload();
checker.save("generated/checker.png");
```

== TypeScript
```typescript
let checker = assets.newImage(16, 16, Color4(20, 20, 24));
for (let y = 0; y <= 15; y += 1) {
    for (let x = 0; x <= 15; x += 1) {
        if (neolove.truth((((x + y) % 2) == 0))) {
            checker.setPixel(x, y, Color4(240, 90, 160));
        }
    }
}
checker.upload();
checker.save("generated/checker.png");
```
:::

## Sound functions

| Function | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `loadSound(path)` | Project/data resource path to supported encoded audio. | Live cached `SoundHandle`. | Resolves writable data before packaged resources. Missing, unreadable, corrupt, or unsupported audio raises. Browser encoded audio can be playable without exposing decoded samples, as described below. |
| `newSound(sampleRate, channels, len, fill?)` | Positive sample rate, channel count of at least `1`, requested interleaved sample count, and optional initial amplitude (default `0`). | New editable `SoundHandle`. | Values are converted to the runtime's integral counts; sample length is padded upward to a complete channel frame and fill clamps to `-1..1`. Invalid/non-positive rate, channels, or length raise. |
| `unloadSound(value)` | Cached path or `SoundHandle`. | `true` if a live sound/cache entry changed; otherwise `false`. | Idempotent. All references to an invalidated handle cease to be playable/editable; loading the path again creates a replacement. |

**Shared API contract (Luau type notation):**

```luau
export type SoundHandle = {
    sampleRate: (self: SoundHandle) -> number,
    channels: (self: SoundHandle) -> number,
    len: (self: SoundHandle) -> number,
    getSample: (self: SoundHandle, index: number) -> number,
    setSample: (self: SoundHandle, index: number, value: number) -> (),
    upload: (self: SoundHandle) -> (),
    export: (self: SoundHandle, path: string) -> (),
    save: (self: SoundHandle, path: string) -> (),
    unload: (self: SoundHandle) -> (),
    isUnloaded: (self: SoundHandle) -> boolean,
}
```

Channels must be at least one. Fill and assigned sample values are clamped to
`-1..1`. Sample indexes are zero-based. `len()` returns total interleaved
samples after any padding. `upload`
refreshes the playable buffer. `save` and `export` write WAV and add `.wav` if
needed.

| Canonical method | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `sound:sampleRate()` | None. | Sample rate in Hz, or `0` for opaque browser-encoded audio. | Raises after unload. |
| `sound:channels()` | None. | Interleaved channel count, or `0` for opaque browser audio. | Raises after unload. |
| `sound:len()` | None. | Total interleaved sample count, or `0` when samples are unavailable. | This is not frames-per-channel; divide by `channels()` when nonzero. |
| `sound:getSample(index)` | Zero-based interleaved sample index. | Amplitude number in `-1..1`. | Out-of-range indexes, unavailable decoded samples, and unloaded handles raise. |
| `sound:setSample(index, value)` | Zero-based interleaved index and numeric amplitude. | `()` | Writes the CPU sample, clamping amplitude to `-1..1`; it does not automatically refresh current playback. Invalid indexes/unavailable data raise. |
| `sound:upload()` | None. | `()` | Rebuilds the playable buffer from editable samples. Opaque browser audio and unloaded handles reject sample upload. Existing playback may need to be restarted to use changed data. |
| `sound:export(path)` (`save` alias) | Destination path. | `()` | Writes editable samples as WAV, adding `.wav` when no extension is present. Other extensions, unavailable decoded samples, or I/O failures raise. |
| `sound:unload()` | None. | `()` | Invalidates samples and playback resources. Repeated calls are safe. |
| `sound:isUnloaded()` | None. | `boolean`. | Reports invalidation without accessing sample data. |

::: tabs
== Luau
```luau
local tone = assets.newSound(48_000, 1, 4_800)
for i = 0, tone:len() - 1 do
    tone:setSample(i, math.sin(i * 2 * math.pi * 440 / tone:sampleRate()) * 0.2)
end
tone:upload()
audio.playOnce(tone)
```

== Python
```python
import math
import neolove as neo
from neolove import *

tone = assets.newSound(48000, 1, 4800)
for i in range(0, (tone.len() - 1) + 1, 1):
    tone.setSample(i, (math.sin(((((i * 2) * math.pi) * 440) / tone.sampleRate())) * 0.2))
tone.upload()
audio.playOnce(tone)
```

== C#
```csharp
dynamic tone = assets.newSound(48000, 1, 4800);
for (int i = 0; i <= (tone.len() - 1); i += 1) {
    tone.setSample(i, (Math.Sin(((((i * 2) * Math.PI) * 440) / tone.sampleRate())) * 0.2));
}
tone.upload();
audio.playOnce(tone);
```

== JavaScript
```javascript
let tone = assets.newSound(48000, 1, 4800);
for (let i = 0; i <= (tone.len() - 1); i += 1) {
    tone.setSample(i, (Math.sin(((((i * 2) * Math.PI) * 440) / tone.sampleRate())) * 0.2));
}
tone.upload();
audio.playOnce(tone);
```

== TypeScript
```typescript
let tone = assets.newSound(48000, 1, 4800);
for (let i = 0; i <= (tone.len() - 1); i += 1) {
    tone.setSample(i, (Math.sin(((((i * 2) * Math.PI) * 440) / tone.sampleRate())) * 0.2));
}
tone.upload();
audio.playOnce(tone);
```
:::

On web, encoded browser-audio loads retain their encoded bytes for playback but
do not expose decoded editable samples: `sampleRate()`, `channels()`, and
`len()` report zero. Newly generated sounds still use the editable WAV path.

## Cache collection and path rules

`assets.gc()` takes no parameters, removes cache entries whose weak handles no
longer have any live references, and returns two non-negative integers: image
entries removed, then sound entries removed. Explicitly unloaded entries may
also disappear; still-referenced live handles are never collected.
Unloaded handles reject further reads, writes,
uploads, rendering, and playback.

Relative loads check writable data first, then packaged resources. Relative
exports use data. Absolute and normalized parent-relative export destinations
are accepted subject to OS permissions. `snapPhoto` requires at least one
completed frame.

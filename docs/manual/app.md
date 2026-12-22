<!-- page: app | Application API -->
# Application API

Global: `app`

**Shared API contract (Luau type notation):**

```luau
export type AppModule = {
    bg: Color4Value,
    maxFps: number?,
    showFps: boolean,
    nearestNeighborScaling: boolean,
    textureFilter: ("nearest" | "linear" | "smooth")?,
    antiAliasing: "off" | "standard" | "high" | "ultra",

    setMaxFps: (fps: number?) -> (),
    getMaxFps: () -> number?,
    setShowFps: (enabled: boolean?) -> (),
    getShowFps: () -> boolean,
    setNearestNeighborScaling: (enabled: boolean?) -> (),
    getNearestNeighborScaling: () -> boolean,
    setTextureFilter: (mode: ("nearest" | "linear" | "smooth")?) -> (),
    getTextureFilter: () -> "nearest" | "linear" | "smooth",
    setAntiAliasing: (mode: ("off" | "standard" | "high" | "ultra")?) -> (),
    getAntiAliasing: () -> "off" | "standard" | "high" | "ultra",
}
```

## Fields

| Field | Default | Meaning |
| --- | --- | --- |
| `bg` | `Color4(255,255,255,255)` | Window clear color, read every frame. |
| `maxFps` | `nil` | Positive finite desktop/web frame cap. `nil` is uncapped. Prefer the setter. |
| `showFps` | `true` | Whether the presenter draws its FPS indicator. Prefer the setter. |
| `nearestNeighborScaling` | `true` | `true` selects nearest-neighbor image filtering; `false` selects linear filtering. Ignored when `textureFilter` is set. |
| `textureFilter` | `nil` | Sprite scaling filter: `"nearest"` (crisp pixel art), `"linear"` (bilinear), or `"smooth"` (mipmapped trilinear, anisotropic where supported, with halo-free alpha edges). Best for sprites such as game pieces drawn smaller or larger than their source image. `nil` falls back to `nearestNeighborScaling`. Sprite components may override it with their own `filter` field (`"inherit"` by default). |
| `antiAliasing` | `high` | Global 2D geometry, 3D mesh/particle, custom-shader, and default text quality. The runtime also reads lowercase `antialiasing` as a fallback. |

## Function reference

| Function | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `setMaxFps(fps?)` | `fps`: optional numeric frames-per-second cap. | `()` | Stores a positive finite cap. `nil`, `0`, negative, NaN, or infinite input clears the cap. It affects frame pacing, not simulation `dt` clamping. |
| `getMaxFps()` | None. | Positive finite `number`, or `nil` when uncapped/invalid. | Reads and validates the current `app.maxFps`, including direct field assignments. |
| `setShowFps(enabled?)` | `enabled`: optional boolean; default `true`. | `()` | Controls the presenter's built-in FPS counter. |
| `getShowFps()` | None. | `boolean`. | Returns `app.showFps`; a missing field defaults to `true`. |
| `setNearestNeighborScaling(enabled?)` | `enabled`: optional boolean; default `true`. | `()` | `true` selects nearest-neighbor sampling and `false` selects linear sampling for images. Existing image handles need not be reloaded. |
| `getNearestNeighborScaling()` | None. | `boolean`. | Returns whether the current filter is nearest; a missing field defaults to `true`. |
| `setTextureFilter(mode?)` | `mode`: `"nearest"`, `"linear"`, or `"smooth"`; default `"nearest"`. | `()` | Sets `app.textureFilter` and keeps `nearestNeighborScaling` in step. Unknown names raise an error. Aliases: `pixel`/`point` → nearest, `bilinear` → linear, `trilinear`/`mipmap`/`high` → smooth. |
| `getTextureFilter()` | None. | `"nearest"`, `"linear"`, or `"smooth"`. | Resolves `textureFilter`, falling back to `nearestNeighborScaling`. |
| `setAntiAliasing(mode?)` | `mode`: optional quality name. | `()` | Stores normalized `"off"`, `"standard"`, `"high"`, or `"ultra"`. `nil` and unknown strings become `"high"`; compatibility spellings are listed below. |
| `getAntiAliasing()` | None. | `"off"`, `"standard"`, `"high"`, or `"ultra"`. | Normalizes the current field on read, so a legacy or unknown directly assigned value still has a defined result. |

Replacing the global `app` table is supported: the functions look up the
current table when called. Desktop frame pacing also reads the current table.
The parser maps `none`, `disabled`, and `pixel` to `off`; `fast`, `normal`, and
`on` to `standard`; `max`, `best`, and `8x` to `ultra`; and every other string
to `high`.

The setting is live: changing it rebuilds Vulkan multisample attachments when
needed, selects the software 3D edge pass, and selects the browser shader
surface on the next frame. Hardware sample availability can make a backend
fall back to a lower level; the detailed backend table is in
[Rendering Details](rendering.md#anti-aliasing).

::: tabs
== Luau
```luau
app.setMaxFps(120)
app.setShowFps(false)
app.setNearestNeighborScaling(true)
app.setAntiAliasing("standard")
print(app.getMaxFps(), app.getAntiAliasing())
```

== Python
```python
import math
import neolove as neo
from neolove import *

app.setMaxFps(120)
app.setShowFps(False)
app.setNearestNeighborScaling(True)
app.setAntiAliasing("standard")
print(app.getMaxFps(), app.getAntiAliasing())
```

== C#
```csharp
app.setMaxFps(120);
app.setShowFps(false);
app.setNearestNeighborScaling(true);
app.setAntiAliasing("standard");
print(app.getMaxFps(), app.getAntiAliasing());
```

== JavaScript
```javascript
app.setMaxFps(120);
app.setShowFps(false);
app.setNearestNeighborScaling(true);
app.setAntiAliasing("standard");
print(app.getMaxFps(), app.getAntiAliasing());
```

== TypeScript
```typescript
app.setMaxFps(120);
app.setShowFps(false);
app.setNearestNeighborScaling(true);
app.setAntiAliasing("standard");
print(app.getMaxFps(), app.getAntiAliasing());
```
:::

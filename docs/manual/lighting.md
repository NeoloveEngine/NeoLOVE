<!-- page: lighting | 2D Lighting -->
# 2D Lighting

Global: `lighting`

NeoLOVE has an optional 2D lighting system. When enabled it builds a light map
from the scene's lights and shadow occluders each frame and composites it over
the rendered image: ambient light, colored point/spot/directional lights,
distance falloff, spot cones, ray-cast shadows with an optional soft penumbra,
ambient occlusion, bloom, and exposure.

Lighting is a per-scene toggle and is **off by default**, so existing projects
render unchanged until they opt in. When enabled with full white ambient at
intensity `1` and no lights, the scene still looks unlit; you create darkness by
lowering the ambient and letting lights cut through it.

::: info
Both rendering paths composite a **per-pixel** light map over the frame. The
**software renderer** (the default desktop path, plus WebAssembly and Android)
multiplies it on the CPU. The optional **Vulkan** desktop build uploads the same
light map as a texture and multiplies it over the scene in a final GPU pass, so
gradients, colored lights, soft shadows, and ambient occlusion match. The Vulkan
pass is a plain multiply, so **bloom and over-bright (> 1) light are not
represented** there. Positions are ordinary on-screen (logical) pixel
coordinates, matching draw commands.
:::

## Enabling and configuring lighting

::: tabs
== Luau
```luau
lighting.setEnabled(true)
lighting.setAmbient(Color4(20, 24, 40), 0.35) -- cool, dim base light
lighting.setAmbientOcclusion(true, 32, 0.6)   -- contact shadows near occluders
lighting.setShadows(true, 3)                   -- soft-edged shadows
lighting.setBloom(0.4)
lighting.setQuality("high")
```

== Python
```python
import math
import neolove as neo
from neolove import *

lighting.setEnabled(True)
lighting.setAmbient(Color4(20, 24, 40), 0.35)
lighting.setAmbientOcclusion(True, 32, 0.6)
lighting.setShadows(True, 3)
lighting.setBloom(0.4)
lighting.setQuality("high")
```

== C#
```csharp
lighting.setEnabled(true);
lighting.setAmbient(Color4(20, 24, 40), 0.35);
lighting.setAmbientOcclusion(true, 32, 0.6);
lighting.setShadows(true, 3);
lighting.setBloom(0.4);
lighting.setQuality("high");
```

== JavaScript
```javascript
lighting.setEnabled(true);
lighting.setAmbient(Color4(20, 24, 40), 0.35);
lighting.setAmbientOcclusion(true, 32, 0.6);
lighting.setShadows(true, 3);
lighting.setBloom(0.4);
lighting.setQuality("high");
```

== TypeScript
```typescript
lighting.setEnabled(true);
lighting.setAmbient(Color4(20, 24, 40), 0.35);
lighting.setAmbientOcclusion(true, 32, 0.6);
lighting.setShadows(true, 3);
lighting.setBloom(0.4);
lighting.setQuality("high");
```
:::

**Shared API contract (Luau type notation):**

```luau
export type LightQuality = "low" | "medium" | "high" | "ultra"

export type LightingModule = {
    setEnabled: (enabled: boolean?) -> (),
    enable: () -> (),
    disable: () -> (),
    isEnabled: () -> boolean,
    setAmbient: (color: Color4Value, intensity: number?) -> (),
    setAmbientIntensity: (intensity: number) -> (),
    getAmbient: () -> (Color4Value, number),
    setAmbientOcclusion: (enabled: boolean?, radius: number?, intensity: number?, samples: number?) -> (),
    setShadows: (enabled: boolean?, softness: number?) -> (),
    setBloom: (amount: number) -> (),
    setExposure: (value: number) -> (),
    setQuality: (quality: LightQuality) -> (),
    getQuality: () -> LightQuality,
    sample: (x: number, y: number) -> Color4Value?,
    getAt: (x: number, y: number) -> Color4Value?,
    sampleAt: (x: number, y: number) -> Color4Value?,
    reset: () -> (),
}
```

## `lighting` functions

| Canonical function | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `lighting.setEnabled(enabled?)` | Optional boolean, default `true`. | `()` | Turns light-map generation/compositing on or off. Disabling does not discard other settings, so re-enabling restores them. |
| `lighting.enable()` | None. | `()` | Convenience call equivalent to `setEnabled(true)`. |
| `lighting.disable()` | None. | `()` | Equivalent to `setEnabled(false)`. The already completed frame remains available to internal history, but sampling while disabled returns white. |
| `lighting.isEnabled()` | None. | `boolean`. | Returns the current global toggle immediately. |
| `lighting.setAmbient(color, intensity?)` | Ambient `Color4Value`; optional numeric intensity. | `()` | Copies/clamps the color. When intensity is present it is clamped to `>= 0`; omitting it preserves the previous intensity. Non-finite values are normalized/rejected according to numeric validation rather than allowed to poison the light map. |
| `lighting.setAmbientIntensity(intensity)` | Numeric ambient multiplier. | `()` | Changes only intensity, clamped to non-negative. Values above `1` intentionally permit over-bright light in the software path. |
| `lighting.getAmbient()` | None. | New ambient `Color4Value`, then numeric intensity. | Mutating the returned color does not change settings; call `setAmbient` to write it back. |
| `lighting.setAmbientOcclusion(enabled?, radius?, intensity?, samples?)` | Optional toggle (default `true` when supplied alone), pixel radius, strength, and sample count. | `()` | Only supplied numeric fields change. Radius is non-negative, intensity clamps to `0..1`, and samples to integer `1..64`. AO has no visible effect without occluders. |
| `lighting.setShadows(enabled?, softness?)` | Optional toggle and optional penumbra size in pixels. | `()` | Omitted toggle means enabled. Softness clamps to non-negative; `0` is hard-edged. Lights with `castsShadows = false` ignore occluders, and per-light non-negative softness overrides this global value. |
| `lighting.setBloom(amount)` | Numeric bloom strength. | `()` | Clamps to non-negative. Bloom only adds energy where computed light exceeds full brightness and is not represented by the Vulkan multiply-only composite. |
| `lighting.setExposure(value)` | Numeric output multiplier. | `()` | Clamps to non-negative. `0` produces black while lighting is enabled; it does not alter stored ambient/light intensities. |
| `lighting.setQuality(quality)` | `"low"`, `"medium"`, `"high"`, or `"ultra"`. | `()` | Low uses one light texel per 4×4 output pixels, medium 2×2, and high always 1×1. Ultra adds higher-detail sampling but adapts map resolution to roughly one million texels: 1280×720 remains 1×1, 1080p/1440p use 2×2, and 4K uses 3×3. Linear upscaling and independent shadow/AO fields keep the result smooth while preventing display resolution from multiplying CPU work without bound. Unknown names raise rather than silently selecting a quality. A resize/rebuild takes effect on the next rendered frame. |
| `lighting.getQuality()` | None. | One `LightQuality` string. | Returns the normalized current setting. |
| `lighting.sample(x, y)` (`getAt`, `sampleAt` aliases) | Logical screen-space pixel coordinates. | Opaque `Color4Value`, or `nil` when outside the completed frame. | Reads the **last completed frame**, so it is stable during `update`. When disabled, any on-screen point returns opaque white. Fractional points sample the containing light-map pixel; camera-aware gameplay should convert world coordinates to screen coordinates before sampling. Before a completed frame or outside its bounds, returns `nil`. |
| `lighting.reset()` | None. | `()` | Restores all defaults: disabled, white full ambient, default AO/shadow/bloom/exposure/quality settings. Components are not removed or edited. |

::: tabs
== Luau
```luau
-- Dim an enemy that is standing in shadow.
local here = lighting.sample(enemy.x, enemy.y)
if here and here.r + here.g + here.b < 120 then
    enemy:AddComponent(core.Rect2D).color = Color4(60, 60, 70)
end
```

== Python
```python
import math
import neolove as neo
from neolove import *

here = lighting.sample(enemy.x, enemy.y)
if bool((here and (((here.r + here.g) + here.b) < 120))):
    enemy.AddComponent(core.Rect2D).color = Color4(60, 60, 70)
```

== C#
```csharp
dynamic here = lighting.sample(enemy.x, enemy.y);
if (Engine.Truth((Engine.Truth(here) ? (((here.r + here.g) + here.b) < 120) : here))) {
    enemy.AddComponent(core.Rect2D).color = Color4(60, 60, 70);
}
```

== JavaScript
```javascript
let here = lighting.sample(enemy.x, enemy.y);
if (neolove.truth((neolove.truth(here) ? (((here.r + here.g) + here.b) < 120) : here))) {
    enemy.AddComponent(core.Rect2D).color = Color4(60, 60, 70);
}
```

== TypeScript
```typescript
let here = lighting.sample(enemy.x, enemy.y);
if (neolove.truth((neolove.truth(here) ? (((here.r + here.g) + here.b) < 120) : here))) {
    enemy.AddComponent(core.Rect2D).color = Color4(60, 60, 70);
}
```
:::

Settings persist across frames. `Light2D` and `LightOccluder2D` components,
by contrast, contribute their light and shadow every frame while active.

## `Light2D`

See [Light2D](component-light2d.md).

## `LightOccluder2D`

See [LightOccluder2D](component-lightoccluder2d.md).

## In the visual editor

Lighting is also a per-scene toggle in the editor. With nothing selected, the
Inspector's **Scene** panel has a **Lighting** section: enable it, set the
ambient color and intensity, ambient occlusion, shadows and softness, bloom,
exposure, and quality. These settings are saved in the `.neoscene` document and
included in the generated scene as `lighting.*` calls, so a Run matches the editor.

The viewport previews lighting by tinting each object by the light reaching its
center — a live, per-object approximation rather than a flat veil. The full
per-pixel light map (smooth gradients across a single sprite, in-shadow
softening) is produced by the runtime; the editor preview is a guide to placement
and mood. **Editor Settings → Preview scene lighting** controls this preview and
defaults to on. Turning it off can make a very dense scene easier to edit; it
does not change, disable, or save over the scene's runtime lighting settings.

## Performance notes

The light pass avoids repeating expensive geometry work at every output pixel:

- a BVH rejects most occluders during exact ray tests;
- screen tiles contain compact lists of only the lights that can affect them;
- each shadow-casting light builds a compact byte visibility field once, then
  all light-map texels bilinearly reuse it;
- soft-shadow blur runs on that small visibility field, not on the full RGB
  light map;
- ambient occlusion is sampled on a low-frequency byte field near occluders and
  interpolated across the map;
- light-map rows, shadow fields, AO rows, CPU compositing, and GPU upload
  encoding use bounded worker bands; and
- an unchanged light/config/occluder snapshot reuses its cached map.

The maintained release benchmark uses 1920×1080 Ultra, 16 moving lights, 40
occluders, 4px soft shadows, and 12-sample AO. On the development host, the
combined map-build result fell from about **179.7 ms/frame** before these
optimizations to about **10.9 ms/frame**. Run the same workload on a target
machine with:

```sh
cargo test --release benchmark_ultra_dynamic_light_maps -- --ignored --nocapture
```

That figure measures light-map construction, not the rest of a game's frame,
and hardware/scene layout still matter. To tune further, lower `setQuality`,
reduce light radius, disable `castsShadows` on fill lights, and avoid unnecessary
shadow-casting directional lights because each covers the whole screen. Fewer
AO samples or a smaller radius also lowers field construction cost.

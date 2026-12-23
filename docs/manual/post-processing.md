<!-- page: post-processing | Post-processing -->
# Post-processing

Effects that change the finished picture: glow, colour grading, depth of field,
film grain, CRT screens and more. They work in 2D and 3D and run in the order you
list them.

## In the editor

Deselect everything and open **Post Process** in the Inspector.

- **Add Effect** opens the list of effects.
- **Presets** replaces the whole list with a ready-made look.
- Each effect has its own switch and settings, and can be moved up or down.
- The switch at the top turns all of them off.

The settings are saved with the scene.

## In a script

::: tabs
== Luau

```luau
-- Start from a ready-made look, then add to it.
postprocess.applyPreset("cinematic")
local outline = postprocess.add("outline", {
    thickness = 1.5,
    color = Color4(20, 16, 30),
})
-- Settings you leave out keep their value.
postprocess.setOptions(outline, { strength = 0.6 })
postprocess.move(outline, 1)
```

== Python

```python
from neolove import Color4, postprocess

# Start from a ready-made look, then add to it.
postprocess.applyPreset("cinematic")
outline = postprocess.add("outline", {
    "thickness": 1.5,
    "color": Color4(20, 16, 30),
})
# Settings you leave out keep their value.
postprocess.setOptions(outline, {"strength": 0.6})
postprocess.move(outline, 1)
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        // Start from a ready-made look, then add to it.
        game.Postprocess.ApplyPreset("cinematic");
        double outline = game.Postprocess.Add("outline", new PostProcessOptions
        {
            Thickness = 1.5,
            Color = new Color4Value(20, 16, 30, 255),
        });
        // Settings you leave out keep their value.
        game.Postprocess.SetOptions(outline, new PostProcessOptions { Strength = 0.6 });
        game.Postprocess.Move(outline, 1);
    }
}
```

== JavaScript

```javascript
// Start from a ready-made look, then add to it.
postprocess.applyPreset("cinematic");
const outline = postprocess.add("outline", {
    thickness: 1.5,
    color: Color4(20, 16, 30),
});
// Settings you leave out keep their value.
postprocess.setOptions(outline, { strength: 0.6 });
postprocess.move(outline, 1);
```

== TypeScript

```typescript
// Start from a ready-made look, then add to it.
postprocess.applyPreset("cinematic");
const outline = postprocess.add("outline", {
    thickness: 1.5,
    color: Color4(20, 16, 30),
});
// Settings you leave out keep their value.
postprocess.setOptions(outline, { strength: 0.6 });
postprocess.move(outline, 1);
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let postprocess = postprocess()?;
    // Start from a ready-made look, then add to it.
    postprocess.apply_preset("cinematic")?;
    let outline = postprocess.add("outline", Some(&PostProcessOptions {
        thickness: Some(1.5),
        color: Some(Color4Value { r: 20.0, g: 16.0, b: 30.0, a: 255.0 }),
        ..Default::default()
    }))?;
    // Settings you leave out keep their value.
    postprocess.set_options(outline, &PostProcessOptions {
        strength: Some(0.6),
        ..Default::default()
    })?;
    postprocess.r#move(outline, 1.0)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiPostProcessModule postprocess = neo_api_postprocess();
    // Start from a ready-made look, then add to it.
    neo_api_post_process_module_apply_preset(postprocess, NEO_API_POST_PROCESS_PRESET_NAME_CINEMATIC);
    NeoApiPostProcessOptions options = {0};
    options.thickness = neo_api_optional_number_some(1.5);
    options.color = neo_api_optional_color4_value_some((NeoApiColor4Value){20, 16, 30, 255});
    double outline = neo_api_post_process_module_add(postprocess, NEO_API_POST_PROCESS_EFFECT_NAME_OUTLINE,
        neo_api_optional_post_process_options_some(options));
    // Settings you leave out keep their value.
    NeoApiPostProcessOptions strength = {0};
    strength.strength = neo_api_optional_number_some(0.6);
    neo_api_post_process_module_set_options(postprocess, outline, strength);
    neo_api_post_process_module_move(postprocess, outline, 1);
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    PostProcessModule effects = postprocess();
    // Start from a ready-made look, then add to it.
    effects.apply_preset("cinematic");
    PostProcessOptions options;
    options.thickness = 1.5;
    options.color = Color4Value{20, 16, 30, 255};
    double outline = effects.add("outline", options);
    // Settings you leave out keep their value.
    PostProcessOptions strength;
    strength.strength = 0.6;
    effects.set_options(outline, strength);
    effects.move(outline, 1);
}
```
:::

`postprocess` is also called `postProcess`.

| Function | Returns | Meaning |
| --- | --- | --- |
| `add(name, options?)` | Index | Adds an effect at the end and returns its place, starting at `1`. Options left out use the defaults below. `enabled = false` adds it switched off. An unknown name raises. |
| `setOptions(index, options)` | `boolean` | Changes only the options given. `false` if there is no such effect. |
| `applyPreset(name)` | Nothing | Replaces every effect with a preset. An unknown name raises. |
| `getPresets()` | Names | The names `applyPreset` accepts. |
| `setPassEnabled(index, enabled)` | `boolean` | Switches one effect on or off. |
| `move(from, to)` | `boolean` | Changes the order. |
| `remove(index)` | `boolean` | Removes one. Later effects move down by one index. |
| `clear()` | Nothing | Removes them all. |
| `count()` | Number | How many there are, including those switched off. |
| `setEnabled(enabled?)` / `isEnabled()` | Nothing / `boolean` | The switch for all of them. |
| `resetHistory()` | Nothing | Forgets the previous frame, so motion blur doesn't smear across a cut. |

## Presets

| Name | Look |
| --- | --- |
| `cinematic` | Filmic contrast, soft glow, light grain |
| `vivid` | Brighter, crisper colours |
| `dream` | Hazy glow and gentle warmth |
| `noir` | High-contrast black and white film |
| `horror` | Cold, drained and dark at the edges |
| `vintage` | Faded sepia photograph |
| `comic` | Inked outlines and printed dots |
| `retro_crt` | Curved tube with scanlines |
| `vhs` | Worn tape with colour bleed and tracking errors |
| `handheld` | Chunky pixels in four greens |
| `miniature` | Tilt-shift model village |

A preset is a list of ordinary effects, so you can change it afterwards.

## Effects

Defaults are in brackets. Numbers outside an effect's range are clamped, and
options an effect doesn't use are ignored. `center_x` and `center_y` are
fractions of the picture: `0.5, 0.5` is the middle and `0, 0` the top left.

### Light

| Name | What it does | Options |
| --- | --- | --- |
| `bloom` | Bright areas glow. `radius` is the spread in pixels, up to 64. `soft` eases in at `threshold` and tapers the glow. | `threshold` (0.75), `intensity` (0.8), `radius` (6), `soft` (false) |
| `light_shafts` | Rays streak away from a bright spot, such as the sun. `center_x` and `center_y` say where it is. | `intensity` (0.8), `threshold` (0.7), `length` (0.8), `center_x` (0.5), `center_y` (0.2), `color` (255, 244, 220) |
| `exposure_tonemap` | Brightens or darkens by `exposure` stops, then fits the result to the screen with `operator`: `none`, `reinhard`, `aces`, `hable`, `agx` or `neutral`. | `exposure` (0), `operator` (reinhard), `gamma` (2.2) |

### Colour

| Name | What it does | Options |
| --- | --- | --- |
| `color_grade` | Warmth, tint and hue. `vibrance` raises dull colours more than strong ones. `lift`, `midtones` and `gain` move the dark, middle and bright parts. | `temperature` (0), `tint` (0), `hue_degrees` (0), `vibrance` (0), `lift` (0), `midtones` (0), `gain` (0) |
| `color_adjust` | Brightness, contrast and saturation. `0` changes nothing; a saturation of `-1` is grey. | `brightness` (0), `contrast` (0), `saturation` (0) |
| `duotone` | Maps dark to one colour and bright to another. The defaults are sepia. | `shadow_color` (38, 22, 12), `highlight_color` (255, 238, 208), `amount` (1) |
| `grayscale` | Removes colour. | `amount` (1) |
| `invert` | A photographic negative. | `amount` (1) |

### Focus

| Name | What it does | Options |
| --- | --- | --- |
| `fxaa` | Smooths jagged edges. | `strength` (1) |
| `sharpen` | Crisper detail. | `strength` (0.5) |
| `blur` | Blurs everything, `radius` in pixels. | `radius` (8) |
| `depth_of_field` | 3D only. Blurs what is more than `focus_range` world units nearer or farther than `focus_distance`. | `focus_distance` (10), `focus_range` (4), `radius` (8) |
| `tilt_shift` | Keeps a horizontal band sharp and blurs above and below it, which makes scenes look like models. | `center_y` (0.55), `focus_range` (0.25), `radius` (8) |
| `motion_blur` | Blends in the previous frame. | `strength` (0.5) |
| `radial_blur` | Streaks away from a point. Good for speed. | `strength` (0.15), `center_x` (0.5), `center_y` (0.5) |

### Lens

| Name | What it does | Options |
| --- | --- | --- |
| `vignette` | Darkens the corners. | `strength` (0.5), `radius` (0.35), `softness` (0.55) |
| `chromatic_aberration` | Moves red and blue apart. | `offset_pixels` (2), `angle_degrees` (0) |
| `lens_distortion` | Bulges the picture outwards; a negative `amount` pinches it. | `amount` (0.25), `zoom` (1) |
| `film_grain` | Moving noise. `size` is in pixels. | `intensity` (0.12), `size` (1.5), `colored` (false) |

### Style

| Name | What it does | Options |
| --- | --- | --- |
| `outline` | Draws a line where colours change by more than `threshold`. | `threshold` (0.12), `thickness` (1), `strength` (1), `color` (16, 14, 22) |
| `halftone` | Printed dots, larger where it is darker. | `size` (6), `angle_degrees` (30), `amount` (1) |
| `pixelate` | Square blocks of `block_size` pixels. | `block_size` (4) |
| `palette` | Limits colours to `gameboy`, `cga`, `pico8`, `c64`, `gray4` or `mono`. | `palette` (gameboy), `dither_strength` (0.5) |
| `quantization` | Limits each colour channel to `levels` steps. | `levels` (8), `dither_strength` (0) |
| `crt` | Curved glass, scanlines and a phosphor mask. | `curvature` (0.08), `scanlines` (0.35), `line_size` (3), `mask` (0.2) |
| `glitch` | Shifts bands of the picture sideways, `speed` times a second. | `strength` (0.5), `block_size` (18), `speed` (10) |
| `wave` | Ripples the picture. `amplitude` and `wavelength` are in pixels, `speed` in waves a second. | `amplitude` (4), `wavelength` (120), `speed` (0.5) |

Other accepted names: `tonemap` and `exposure` (`exposure_tonemap`), `sepia` and
`gradient_map` (`duotone`), `antialias` (`fxaa`), `dof` (`depth_of_field`),
`zoom_blur` (`radial_blur`), `god_rays` (`light_shafts`), `fisheye`
(`lens_distortion`), `grain` and `noise` (`film_grain`), `posterize`
(`quantization`).

## Edge cases

- **Order matters.** Outlines after `halftone` trace every dot. Put colour
  changes first, then lens effects, then `film_grain`.
- **Text and widgets are affected too**, unless they are under a
  [ScreenSpace](component-screenspace.md) component, which draws after the
  effects.
- **`depth_of_field` does nothing in 2D**, where nothing has a distance.
- **Cost.** Vulkan runs effects on the GPU, in 2D and 3D. The software renderer
  and web exports run them on the CPU, where wide blurs and `bloom` cost the
  most; lower `radius` or the window size if a game slows down.
- **`motion_blur` in the first frame** has nothing to blend with and does
  nothing.

## Related pages

- [Custom shaders](shaders.md) change single objects instead of the whole picture.
- [Environment3D](component-environment3d.md) sets the sky, fog and ambient light.
- [2D lighting](lighting.md) has a glow of its own for lights.

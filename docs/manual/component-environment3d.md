<!-- page: component-environment3d | Environment3D (Skybox3D) -->
# Environment3D

The sky and the scene-wide lighting of a 3D project: the background (a solid
colour, a gradient, a generated sky with sun and clouds, a panorama image, or a
six-image cubemap), ambient fill
light, fog, ambient occlusion, and the colour of shadows. `core.Skybox3D` is the
same component under another name.

Add one to any entity. Its position does not matter.

## Example

::: tabs
== Luau

```luau
local environment = ecs.newEntity("Environment", ecs.root)
local sky = environment:AddComponent(core.Environment3D)
sky.mode = "gradient"
sky.top_color = Color4(70, 130, 200)
sky.bottom_color = Color4(200, 220, 240)
sky.ambient_intensity = 0.4
sky.fog_enabled = true
sky.fog_mode = "linear"
sky.fog_color = Color4(200, 220, 240)
sky.fog_start = 20
sky.fog_end = 80
sky.shadow_color = Color4(40, 50, 90)
```

== Python

```python
from neolove import Color4, core, ecs

environment = ecs.newEntity("Environment", ecs.root)
sky = environment.AddComponent(core.Environment3D)
sky.mode = "gradient"
sky.top_color = Color4(70, 130, 200)
sky.bottom_color = Color4(200, 220, 240)
sky.ambient_intensity = 0.4
sky.fog_enabled = True
sky.fog_mode = "linear"
sky.fog_color = Color4(200, 220, 240)
sky.fog_start = 20
sky.fog_end = 80
sky.shadow_color = Color4(40, 50, 90)
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        Entity environment = game.Ecs.NewEntity("Environment", game.Ecs.Root);
        Environment3D sky = environment.AddComponent(game.Core.Environment3D);
        sky.Mode = "gradient";
        sky.TopColor = new Color4Value(70, 130, 200, 255);
        sky.BottomColor = new Color4Value(200, 220, 240, 255);
        sky.AmbientIntensity = 0.4;
        sky.FogEnabled = true;
        sky.FogMode = "linear";
        sky.FogColor = new Color4Value(200, 220, 240, 255);
        sky.FogStart = 20;
        sky.FogEnd = 80;
        sky.ShadowColor = new Color4Value(40, 50, 90, 255);
    }
}
```

== JavaScript

```javascript
const environment = ecs.newEntity("Environment", ecs.root);
const sky = environment.AddComponent(core.Environment3D);
sky.mode = "gradient";
sky.top_color = Color4(70, 130, 200);
sky.bottom_color = Color4(200, 220, 240);
sky.ambient_intensity = 0.4;
sky.fog_enabled = true;
sky.fog_mode = "linear";
sky.fog_color = Color4(200, 220, 240);
sky.fog_start = 20;
sky.fog_end = 80;
sky.shadow_color = Color4(40, 50, 90);
```

== TypeScript

```typescript
const environment = ecs.newEntity("Environment", ecs.root);
const sky = environment.AddComponent(core.Environment3D);
sky.mode = "gradient";
sky.top_color = Color4(70, 130, 200);
sky.bottom_color = Color4(200, 220, 240);
sky.ambient_intensity = 0.4;
sky.fog_enabled = true;
sky.fog_mode = "linear";
sky.fog_color = Color4(200, 220, 240);
sky.fog_start = 20;
sky.fog_end = 80;
sky.shadow_color = Color4(40, 50, 90);
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let ecs = ecs()?;
    let environment = ecs.new_entity("Environment", Some(&ecs.root()?), None, None)?;
    let sky = environment.add_component(&core()?.environment_3d()?)?;
    sky.set_mode("gradient")?;
    sky.set_top_color(&Color4Value { r: 70.0, g: 130.0, b: 200.0, a: 255.0 })?;
    sky.set_bottom_color(&Color4Value { r: 200.0, g: 220.0, b: 240.0, a: 255.0 })?;
    sky.set_ambient_intensity(0.4)?;
    sky.set_fog_enabled(true)?;
    sky.set_fog_mode("linear")?;
    sky.set_fog_color(&Color4Value { r: 200.0, g: 220.0, b: 240.0, a: 255.0 })?;
    sky.set_fog_start(20.0)?;
    sky.set_fog_end(80.0)?;
    sky.set_shadow_color(&Color4Value { r: 40.0, g: 50.0, b: 90.0, a: 255.0 })?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule ecs = neo_api_ecs();
    NeoApiOptionalNumber none = neo_api_optional_number_none();
    NeoApiEntity environment = neo_api_ecs_module_new_entity(ecs, "Environment", neo_api_ecs_module_get_root(ecs), none, none);
    NeoApiEnvironment3D sky = neo_api_entity_add_environment_3d(environment);
    neo_api_environment_3d_set_mode(sky, NEO_API_ENVIRONMENT_3D_MODE_GRADIENT);
    neo_api_environment_3d_set_top_color(sky, (NeoApiColor4Value){70, 130, 200, 255});
    neo_api_environment_3d_set_bottom_color(sky, (NeoApiColor4Value){200, 220, 240, 255});
    neo_api_environment_3d_set_ambient_intensity(sky, 0.4);
    neo_api_environment_3d_set_fog_enabled(sky, true);
    neo_api_environment_3d_set_fog_mode(sky, NEO_API_FOG_3D_MODE_LINEAR);
    neo_api_environment_3d_set_fog_color(sky, (NeoApiColor4Value){200, 220, 240, 255});
    neo_api_environment_3d_set_fog_start(sky, 20);
    neo_api_environment_3d_set_fog_end(sky, 80);
    neo_api_environment_3d_set_shadow_color(sky, (NeoApiColor4Value){40, 50, 90, 255});
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    EcsModule world = ecs();
    Entity environment = world.new_entity("Environment", world.root());
    auto sky = environment.add_component(core().environment_3d());
    sky.set_mode("gradient");
    sky.set_top_color(Color4Value{70, 130, 200, 255});
    sky.set_bottom_color(Color4Value{200, 220, 240, 255});
    sky.set_ambient_intensity(0.4);
    sky.set_fog_enabled(true);
    sky.set_fog_mode("linear");
    sky.set_fog_color(Color4Value{200, 220, 240, 255});
    sky.set_fog_start(20);
    sky.set_fog_end(80);
    sky.set_shadow_color(Color4Value{40, 50, 90, 255});
}
```

:::

## Fields

### Background

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `enabled` | `boolean` | `true` | `false` turns the sky and fog off; the background becomes `app.bg`. |
| `mode` | `"solid"` \| `"gradient"` \| `"sky"` \| `"equirectangular"` \| `"cubemap"` | `"gradient"` | Case-insensitive. Also accepted: `"color"`/`"colour"` (solid), `"panorama"`/`"skybox"`/`"texture"` (equirectangular), `"cube"`/`"six_face"` (cubemap), `"procedural"` (sky). Anything else means gradient. |
| `color` | `Color4Value` | `Color4(20, 24, 32)` | Background for `"solid"`. |
| `top_color` | `Color4Value` | `Color4(30, 47, 78)` | Gradient colour straight up. |
| `bottom_color` | `Color4Value` | `Color4(8, 10, 16)` | Gradient colour straight down. |
| `texture` | `ImageHandle?` | `nil` | 2:1 panorama for `"equirectangular"`. A `.hdr` or `.exr` image also lights the scene with its full range; see [HDR skies](#hdr-skies). |
| `texture_path` | `string` | `""` | Project path loaded into `texture` when `texture` is `nil`. |
| `cubemap` | `CubemapHandle?` | `nil` | Six-face sky for `"cubemap"`, from `assets.loadCubemap`. |
| `positive_x` … `negative_z` | `ImageHandle?` | `nil` | The six faces, used when `cubemap` is `nil`. All must be square and the same size. |
| `rotation` | `number` | `0` | Turns the panorama or cubemap around the vertical axis, in degrees. A generated sky ignores it. |
| `intensity` | `number` | `1` | Sky brightness, also the strength of the lighting a sky, panorama or cubemap gives to PBR materials. Negative values are treated as `0`. |

### Generated sky

These apply when `mode` is `"sky"`. The sky lights and reflects in PBR materials
like a panorama does.

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `sun_from_light` | `boolean` | `true` | Put the sun where the scene's first directional [Light3D](component-light3d.md) shines from. Without such a light, the two angles below decide. |
| `sun_elevation` | `number` | `35` | Degrees above the horizon. Below `0` it is dusk, then night. |
| `sun_azimuth` | `number` | `30` | Degrees around the horizon: `0` is -Z, `90` is +X. |
| `sun_size` | `number` | `2.5` | Width of the sun in degrees, `0..45`. `0` hides it but keeps its glow. |
| `sky_color` | `Color4Value` | `Color4(52, 104, 190)` | The daytime sky straight up. Dusk and night darken it. |
| `ground_color` | `Color4Value` | `Color4(94, 88, 80)` | Below the horizon. |
| `haze` | `number` | `0.3` | How far the pale horizon reaches up, `0..1`. |
| `clouds` | `number` | `0.35` | Cloud cover, `0` (none) to `1`. |
| `stars` | `number` | `1` | Brightness of the stars at night, `0..1`. |

### Ambient light

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `ambient_intensity` | `number` | `0` | Strength of the fill light below. `0` turns it off. |
| `ambient_sky` | `Color4Value` | `Color4(190, 210, 255)` | Fill colour for surfaces facing up. |
| `ambient_ground` | `Color4Value` | `Color4(130, 110, 90)` | Fill colour for surfaces facing down. Surfaces in between blend the two. |

### Fog

Distances are measured from the active camera in world units.

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `fog_enabled` | `boolean` | `false` | Turn fog on. |
| `fog_mode` | `"linear"` \| `"exponential"` \| `"exponential_squared"` | `"linear"` | `"exp"` and `"exp2"` are accepted. Anything else means linear. |
| `fog_color` | `Color4Value` | `Color4(110, 125, 145)` | Colour that distant surfaces fade to. |
| `fog_start` | `number` | `10` | Linear: no fog nearer than this. Negative values become `0`. |
| `fog_end` | `number` | `100` | Linear: full fog at and beyond this. Always kept above `fog_start`. |
| `fog_density` | `number` | `0.02` | Exponential modes: how fast fog thickens with distance. Negative values become `0`. |
| `fog_height` | `number` | `0` | World height above which fog thins out. |
| `fog_height_falloff` | `number` | `0` | How fast it does, per unit. `0` is the same fog at every height; `0.5` halves it about every 1.4 units. |

### Ambient occlusion and shadow tint

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `ao_enabled` | `boolean` | `false` from scripts, `true` in the editor | Darken creases and surfaces close to other objects. |
| `ao_radius` | `number` | `2.5` | How far, in world units, objects darken each other. Clamped to `0.001..10000`. |
| `ao_intensity` | `number` | `0.65` | Darkening strength. Clamped to `0..1`. |
| `ao_bias` | `number` | `0.025` | Small offset that stops surfaces darkening themselves. |
| `ao_color` | `Color4Value` | black | What occluded areas fade toward. |
| `shadow_color` | `Color4Value` | black | What shadowed light fades toward. Black is a full shadow; a dark blue gives daylight-style shadows. |

Ambient occlusion here is computed from object bounds, not from the depth buffer.
A mesh with `casts_shadows = false` does not darken others, and one with
`receives_shadows = false` is not darkened. Details:
[Environment and skybox control](rendering-3d.md#environment-and-skybox-control).

## HDR skies

A photo of the sky in an ordinary image cannot tell the sun from a white cloud:
both are as bright as an image can be. An HDR image (HDRI) stores the light
itself, so its sun can be thousands of times brighter than the sky around it.
Use a `.hdr` (Radiance) or `.exr` (OpenEXR) panorama as the `texture`, and:

- the sky lights the scene as it would in the photo. Surfaces that face the sun
  are bright, and those that face away take the color of the rest of the sky.
- shiny materials reflect a sharp sun, and rough ones a wide glow.
- `intensity` changes how much light there is without losing detail. `0.5` is
  one photographic stop darker, `2` one stop brighter.

To use one in the editor, drag it from the Project panel into the Scene View of a
3D scene, or right-click it and choose **Use as Sky**. Either sets the scene's
Environment3D, or adds one. If it had another kind of sky, its `ambient_intensity`
becomes `0`, because the new sky lights the scene itself. You can also pick the image in the Inspector, or drag
it onto the **Panorama** field.

::: tabs
== Luau

```luau
local environment = ecs.newEntity("Environment", ecs.root)
local sky = environment:AddComponent(core.Environment3D)
sky.mode = "equirectangular"
sky.texture = assets.loadImage("assets/evening.hdr")
sky.rotation = 40
sky.intensity = 0.8
```

== Python

```python
from neolove import assets, core, ecs

environment = ecs.newEntity("Environment", ecs.root)
sky = environment.AddComponent(core.Environment3D)
sky.mode = "equirectangular"
sky.texture = assets.loadImage("assets/evening.hdr")
sky.rotation = 40
sky.intensity = 0.8
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        Entity environment = game.Ecs.NewEntity("Environment", game.Ecs.Root);
        Environment3D sky = environment.AddComponent(game.Core.Environment3D);
        sky.Mode = "equirectangular";
        sky.Texture = game.Assets.LoadImage("assets/evening.hdr");
        sky.Rotation = 40;
        sky.Intensity = 0.8;
    }
}
```

== JavaScript

```javascript
const environment = ecs.newEntity("Environment", ecs.root);
const sky = environment.AddComponent(core.Environment3D);
sky.mode = "equirectangular";
sky.texture = assets.loadImage("assets/evening.hdr");
sky.rotation = 40;
sky.intensity = 0.8;
```

== TypeScript

```typescript
const environment = ecs.newEntity("Environment", ecs.root);
const sky = environment.AddComponent(core.Environment3D);
sky.mode = "equirectangular";
sky.texture = assets.loadImage("assets/evening.hdr");
sky.rotation = 40;
sky.intensity = 0.8;
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let (ecs, core, assets) = (ecs()?, core()?, assets()?);
    let environment = ecs.new_entity("Environment", Some(&ecs.root()?), None, None)?;
    let sky = environment.add_component(&core.environment_3d()?)?;
    sky.set_mode("equirectangular")?;
    sky.set_texture(Some(&assets.load_image("assets/evening.hdr")?))?;
    sky.set_rotation(40.0)?;
    sky.set_intensity(0.8)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule ecs = neo_api_ecs();
    NeoApiOptionalNumber none = neo_api_optional_number_none();
    NeoApiEntity root = neo_api_ecs_module_get_root(ecs);
    NeoApiEntity environment = neo_api_ecs_module_new_entity(ecs, "Environment", root, none, none);
    NeoApiEnvironment3D sky = neo_api_entity_add_environment_3d(environment);
    neo_api_environment_3d_set_mode(sky, NEO_API_ENVIRONMENT_3D_MODE_EQUIRECTANGULAR);
    neo_api_environment_3d_set_texture(sky, neo_api_assets_module_load_image(neo_api_assets(), "assets/evening.hdr"));
    neo_api_environment_3d_set_rotation(sky, 40);
    neo_api_environment_3d_set_intensity(sky, 0.8);
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    EcsModule world = ecs();
    Entity environment = world.new_entity("Environment", world.root());
    auto sky = environment.add_component(core().environment_3d());
    sky.set_mode("equirectangular");
    sky.set_texture(assets().load_image("assets/evening.hdr"));
    sky.set_rotation(40);
    sky.set_intensity(0.8);
}
```
:::

The project in `examples/hdr-sky` shows materials under an HDR sky and nothing
else.

**Getting HDRIs.** [Poly Haven](https://polyhaven.com/hdris) and
[ambientCG](https://ambientcg.com/list?type=hdri) have hundreds that are free to
use for anything (CC0). 2K is enough to light a scene and for a blurry
background; 4K looks sharp as a background. Larger ones cost a lot of download
and memory for little.

What to know:

- **Tone mapping.** What is brighter than the screen shows as white. Add the
  [`exposure_tonemap`](post-processing.md) effect to keep color in bright parts,
  and to set the exposure of the whole picture. Only the Vulkan renderer
  has the light above white when that effect runs. The software and web
  renderers cut it off first, so darken the sky with `intensity` there.
- **Other lights** add to the light of the sky. If the scene is too bright, dim
  them, or the sky with `intensity`.
- **Shadows.** The sky's light casts none. Add a directional
  [Light3D](component-light3d.md) that shines from where the sun is, and ambient
  occlusion, to ground things.
- **Memory.** A 4K panorama takes about 45 MB in memory and as much on the graphics
  card. Images wider than 8192 pixels, or with more than 33.5 million, are
  halved while they load. The largest file is 16384x8192.
- **Brightness.** Light is kept up to 65408, which some photos of the bare sun
  exceed.
- **Cubemaps** and [reflection probes](component-reflectionprobe3d.md) use the
  8-bit version of HDR images. Only a panorama lights with its full range.
- **Shapes other than 2:1** are stretched over the whole sky.
- **Files.** Radiance images in the RGBE and XYZE formats load, in either run-length
  encoding or none. OpenEXR images need red, green and blue channels, and deep images
  are not supported.

## A sky with sun, clouds and ground fog

::: tabs
== Luau

```luau
local sun = ecs.newEntity("Sun", ecs.root)
sun.rotation_x = -35
sun.rotation_y = 40
local light = sun:AddComponent(core.Light3D)
light.kind = "directional"

local environment = ecs.newEntity("Environment", ecs.root)
local sky = environment:AddComponent(core.Environment3D)
sky.mode = "sky"
sky.clouds = 0.5
sky.haze = 0.4
sky.ambient_intensity = 0.3
-- A mist that lies on the ground.
sky.fog_enabled = true
sky.fog_mode = "exponential"
sky.fog_color = Color4(205, 214, 224)
sky.fog_density = 0.04
sky.fog_height = 1
sky.fog_height_falloff = 0.5
```

== Python

```python
from neolove import Color4, core, ecs

sun = ecs.newEntity("Sun", ecs.root)
sun.rotation_x = -35
sun.rotation_y = 40
light = sun.AddComponent(core.Light3D)
light.kind = "directional"

environment = ecs.newEntity("Environment", ecs.root)
sky = environment.AddComponent(core.Environment3D)
sky.mode = "sky"
sky.clouds = 0.5
sky.haze = 0.4
sky.ambient_intensity = 0.3
# A mist that lies on the ground.
sky.fog_enabled = True
sky.fog_mode = "exponential"
sky.fog_color = Color4(205, 214, 224)
sky.fog_density = 0.04
sky.fog_height = 1
sky.fog_height_falloff = 0.5
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        Entity sun = game.Ecs.NewEntity("Sun", game.Ecs.Root);
        sun.RotationX = -35;
        sun.RotationY = 40;
        Light3D light = sun.AddComponent(game.Core.Light3D);
        light.Kind = "directional";

        Entity environment = game.Ecs.NewEntity("Environment", game.Ecs.Root);
        Environment3D sky = environment.AddComponent(game.Core.Environment3D);
        sky.Mode = "sky";
        sky.Clouds = 0.5;
        sky.Haze = 0.4;
        sky.AmbientIntensity = 0.3;
        // A mist that lies on the ground.
        sky.FogEnabled = true;
        sky.FogMode = "exponential";
        sky.FogColor = new Color4Value(205, 214, 224, 255);
        sky.FogDensity = 0.04;
        sky.FogHeight = 1;
        sky.FogHeightFalloff = 0.5;
    }
}
```

== JavaScript

```javascript
const sun = ecs.newEntity("Sun", ecs.root);
sun.rotation_x = -35;
sun.rotation_y = 40;
const light = sun.AddComponent(core.Light3D);
light.kind = "directional";

const environment = ecs.newEntity("Environment", ecs.root);
const sky = environment.AddComponent(core.Environment3D);
sky.mode = "sky";
sky.clouds = 0.5;
sky.haze = 0.4;
sky.ambient_intensity = 0.3;
// A mist that lies on the ground.
sky.fog_enabled = true;
sky.fog_mode = "exponential";
sky.fog_color = Color4(205, 214, 224);
sky.fog_density = 0.04;
sky.fog_height = 1;
sky.fog_height_falloff = 0.5;
```

== TypeScript

```typescript
const sun = ecs.newEntity("Sun", ecs.root);
sun.rotation_x = -35;
sun.rotation_y = 40;
const light = sun.AddComponent(core.Light3D);
light.kind = "directional";

const environment = ecs.newEntity("Environment", ecs.root);
const sky = environment.AddComponent(core.Environment3D);
sky.mode = "sky";
sky.clouds = 0.5;
sky.haze = 0.4;
sky.ambient_intensity = 0.3;
// A mist that lies on the ground.
sky.fog_enabled = true;
sky.fog_mode = "exponential";
sky.fog_color = Color4(205, 214, 224);
sky.fog_density = 0.04;
sky.fog_height = 1;
sky.fog_height_falloff = 0.5;
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let (ecs, core) = (ecs()?, core()?);
    let sun = ecs.new_entity("Sun", Some(&ecs.root()?), None, None)?;
    sun.set_rotation_x(-35.0)?;
    sun.set_rotation_y(40.0)?;
    let light = sun.add_component(&core.light_3d()?)?;
    light.set_kind("directional")?;

    let environment = ecs.new_entity("Environment", Some(&ecs.root()?), None, None)?;
    let sky = environment.add_component(&core.environment_3d()?)?;
    sky.set_mode("sky")?;
    sky.set_clouds(0.5)?;
    sky.set_haze(0.4)?;
    sky.set_ambient_intensity(0.3)?;
    // A mist that lies on the ground.
    sky.set_fog_enabled(true)?;
    sky.set_fog_mode("exponential")?;
    sky.set_fog_color(&Color4Value { r: 205.0, g: 214.0, b: 224.0, a: 255.0 })?;
    sky.set_fog_density(0.04)?;
    sky.set_fog_height(1.0)?;
    sky.set_fog_height_falloff(0.5)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule ecs = neo_api_ecs();
    NeoApiEntity root = neo_api_ecs_module_get_root(ecs);
    NeoApiOptionalNumber none = neo_api_optional_number_none();
    NeoApiEntity sun = neo_api_ecs_module_new_entity(ecs, "Sun", root, none, none);
    neo_api_entity_set_rotation_x(sun, -35);
    neo_api_entity_set_rotation_y(sun, 40);
    NeoApiLight3D light = neo_api_entity_add_light_3d(sun);
    neo_api_light_3d_set_kind(light, NEO_API_LIGHT_3D_KIND_DIRECTIONAL);

    NeoApiEntity environment = neo_api_ecs_module_new_entity(ecs, "Environment", root, none, none);
    NeoApiEnvironment3D sky = neo_api_entity_add_environment_3d(environment);
    neo_api_environment_3d_set_mode(sky, NEO_API_ENVIRONMENT_3D_MODE_SKY);
    neo_api_environment_3d_set_clouds(sky, 0.5);
    neo_api_environment_3d_set_haze(sky, 0.4);
    neo_api_environment_3d_set_ambient_intensity(sky, 0.3);
    // A mist that lies on the ground.
    neo_api_environment_3d_set_fog_enabled(sky, true);
    neo_api_environment_3d_set_fog_mode(sky, NEO_API_FOG_3D_MODE_EXPONENTIAL);
    neo_api_environment_3d_set_fog_color(sky, (NeoApiColor4Value){205, 214, 224, 255});
    neo_api_environment_3d_set_fog_density(sky, 0.04);
    neo_api_environment_3d_set_fog_height(sky, 1);
    neo_api_environment_3d_set_fog_height_falloff(sky, 0.5);
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    EcsModule world = ecs();
    Entity sun = world.new_entity("Sun", world.root());
    sun.set_rotation_x(-35);
    sun.set_rotation_y(40);
    auto light = sun.add_component(core().light_3d());
    light.set_kind("directional");

    Entity environment = world.new_entity("Environment", world.root());
    auto sky = environment.add_component(core().environment_3d());
    sky.set_mode("sky");
    sky.set_clouds(0.5);
    sky.set_haze(0.4);
    sky.set_ambient_intensity(0.3);
    // A mist that lies on the ground.
    sky.set_fog_enabled(true);
    sky.set_fog_mode("exponential");
    sky.set_fog_color(Color4Value{205, 214, 224, 255});
    sky.set_fog_density(0.04);
    sky.set_fog_height(1);
    sky.set_fog_height_falloff(0.5);
}
```
:::

Turn the light and the sun, colours and sky light follow, which makes a day and
night cycle.

## Without a component

The global `skybox` (also `environment3d`, `environment3D`) sets the same
environment from code: `skybox.setGradient(top, bottom)`,
`skybox.setEquirectangular(image, rotation)`, `skybox.setCubemap(cubemap, rotation)`,
`skybox.setSky(options)`,
`skybox.setFog(color, options)`, `skybox.setAmbientOcclusion(options)`,
`skybox.clear()` and others, listed in
[Environment and skybox control](rendering-3d.md#environment-and-skybox-control).

## Edge cases

- **One environment at a time.** Every Environment3D that passes camera filtering writes the global
  environment during its update, including a disabled environment state. With
  several, the last update wins. Keep one active component, or remove or
  camera-filter the others.
- **A component overrides `skybox.*` calls.** Script calls change the global
  environment, but an Environment3D rewrites it on its next update. Change the
  component's fields instead when one exists.
- **Removing the component, or hiding its entity from the active camera** (with
  [RenderLayer3D](component-renderlayer3d.md)), clears the environment if that component currently owns it. Another component
  can set the environment on its next update.
- **A moving sun redraws the sky** each time it has turned by about a third of a
  degree. That takes about 6 ms on a fast desktop, so let a day last minutes, not seconds.
- **The sky does not light the scene like the sun does.** Without a directional
  Light3D there are no sun shadows.
- **Fog does not cover the sky.** Give `fog_color` a colour close to the horizon.
- **`texture_path` that does not exist** raises a load error on every update
  until fixed.
- **A panorama or cubemap ignores camera position** and follows only its
  rotation, like a real sky.
- **Mode without its image.** `mode = "equirectangular"` with no `texture`, or
  `"cubemap"` without a complete cubemap, draws the gradient from `top_color` and
  `bottom_color` instead.

## Related pages

- [Light3D](component-light3d.md): direct light and shadows.
- [ReflectionProbe3D](component-reflectionprobe3d.md): local reflections.
- [Post-processing](post-processing.md) for bloom, tone and colour grading.

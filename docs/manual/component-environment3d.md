<!-- page: component-environment3d | Environment3D (Skybox3D) -->
# Environment3D

The sky and the scene-wide lighting of a 3D project: the background (a solid
colour, a gradient, a panorama image, or a six-image cubemap), ambient fill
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
| `mode` | `"solid"` \| `"gradient"` \| `"equirectangular"` \| `"cubemap"` | `"gradient"` | Case-insensitive. Also accepted: `"color"`/`"colour"` (solid), `"panorama"`/`"skybox"`/`"texture"` (equirectangular), `"cube"`/`"six_face"` (cubemap). Anything else means gradient. |
| `color` | `Color4Value` | `Color4(20, 24, 32)` | Background for `"solid"`. |
| `top_color` | `Color4Value` | `Color4(30, 47, 78)` | Gradient colour straight up. |
| `bottom_color` | `Color4Value` | `Color4(8, 10, 16)` | Gradient colour straight down. |
| `texture` | `ImageHandle?` | `nil` | 2:1 panorama for `"equirectangular"`. |
| `texture_path` | `string` | `""` | Project path loaded into `texture` when `texture` is `nil`. |
| `cubemap` | `CubemapHandle?` | `nil` | Six-face sky for `"cubemap"`, from `assets.loadCubemap`. |
| `positive_x` … `negative_z` | `ImageHandle?` | `nil` | The six faces, used when `cubemap` is `nil`. All must be square and the same size. |
| `rotation` | `number` | `0` | Turns the panorama or cubemap around the vertical axis, in degrees. |
| `intensity` | `number` | `1` | Sky brightness, also the strength of the lighting a panorama/cubemap gives to PBR materials. Negative values are treated as `0`. |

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

## Without a component

The global `skybox` (also `environment3d`, `environment3D`) sets the same
environment from code: `skybox.setGradient(top, bottom)`,
`skybox.setEquirectangular(image, rotation)`, `skybox.setCubemap(cubemap, rotation)`,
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
- [Post-processing](shaders.md#post-processing-in-2d-and-3d) for bloom, tone and colour grading.

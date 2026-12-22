<!-- page: component-spatialsound2d | SpatialSound2D -->
# SpatialSound2D

Play a sound at an entity’s changing world position so its stereo placement follows the emitter.

Place a short audio file at `assets/hum.ogg` before running this.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("SpatialSound2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
local component = entity:AddComponent(core.SpatialSound2D)
component.volume = 0.35
component.looping = true
component.sound = assets.loadSound("assets/hum.ogg")
component:play()
```

== Python

```python
from neolove import core, ecs, assets

entity = ecs.newEntity("SpatialSound2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
component = entity.AddComponent(core.SpatialSound2D)
component.volume = 0.35
component.looping = True
component.sound = assets.loadSound("assets/hum.ogg")
component.play()
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("SpatialSound2D example", game.Ecs.Root, 80, 80);
        entity.SizeX = 200;
        entity.SizeY = 80;
        var component = entity.AddComponent(game.Core.SpatialSound2D);
        component.Volume = 0.35;
        component.Looping = true;
        component.Sound = game.Assets.LoadSound("assets/hum.ogg");
        component.Play();
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("SpatialSound2D example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.SpatialSound2D);
component.volume = 0.35;
component.looping = true;
component.sound = assets.loadSound("assets/hum.ogg");
component.play();
```

== TypeScript

```typescript
const entity = ecs.newEntity("SpatialSound2D example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.SpatialSound2D);
component.volume = 0.35;
component.looping = true;
component.sound = assets.loadSound("assets/hum.ogg");
component.play();
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("SpatialSound2D example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(200.0)?;
    entity.set_size_y(80.0)?;
    let component = entity.add_component(&core()?.spatial_sound_2d()?)?;
    component.set("volume", 0.35)?;
    component.set("looping", true)?;
    component.set_sound(Some(&assets()?.load_sound("assets/hum.ogg")?))?;
    component.play()?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "SpatialSound2D example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 200);
    neo_api_entity_set_size_y(entity, 80);
    NeoApiSpatialSound2D component = neo_api_entity_add_spatial_sound_2d(entity);
    neo_set(component.raw, "volume", neo_number(0.35));
    neo_set(component.raw, "looping", neo_bool(true));
    neo_api_spatial_sound_2d_set_sound(component, neo_api_assets_module_load_sound(neo_api_assets(), "assets/hum.ogg"));
    neo_api_spatial_sound_2d_play(component);
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("SpatialSound2D example", world.root(), 80, 80);
    entity.set_size_x(200);
    entity.set_size_y(80);
    auto component = entity.add_component(core().spatial_sound_2d());
    component.set("volume", 0.35);
    component.set("looping", true);
    component.set_sound(assets().load_sound("assets/hum.ogg"));
    component.play();
}
```
:::

## Reference

**Shared API contract (Luau type notation):**

```luau
export type SpatialSound2D = ComponentInstance & {
    sound: SoundHandle?,
    volume: number,
    looping: boolean,
    autoplay: boolean,
    play: (self: SpatialSound2D) -> boolean,
    Play: (self: SpatialSound2D) -> boolean,
    stop: (self: SpatialSound2D) -> (),
    Stop: (self: SpatialSound2D) -> (),
}
```

Defaults: sound `nil`, volume `1`, looping/autoplay `false`. The component moves
the emitter every frame while active. Removal stops its sound.

| Canonical method | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `spatial:play()` (`Play` alias) | None. | `false` when `sound` is nil; `true` after requesting playback. | Starts/restarts spatial playback at the owning entity's current world position using `looping` and volume clamped to `0..1`. A detached component or unloaded/invalid sound cannot produce valid playback and may fail through the audio backend. `true` is a start request, not proof the browser allowed audible output. |
| `spatial:stop()` (`Stop` alias) | None. | `()` | Stops the sound handle associated with this component and clears its active state. Safe when idle or before a sound is assigned. |

See [Core Components](core.md#core-components) for component attachment and shared fields.

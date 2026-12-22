<!-- page: component-audiosource3d | AudioSource3D -->
# AudioSource3D

Emit positional 3D audio that follows an entity and attenuates with listener distance.

Attach an AudioListener3D to the camera/player and assign a loaded sound to the emitter.

## Example

Run this in a 3D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("AudioSource3D example", ecs.root, 0, 1)
entity.position_z = -5
local component = entity:AddComponent(core.AudioSource3D)
component.volume = 0.35
component.looping = true
component.min_distance = 2
component.max_distance = 45
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("AudioSource3D example", ecs.root, 0, 1)
entity.position_z = -5
component = entity.AddComponent(core.AudioSource3D)
component.volume = 0.35
component.looping = True
component.min_distance = 2
component.max_distance = 45
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("AudioSource3D example", game.Ecs.Root, 0, 1);
        entity.PositionZ = -5;
        var component = entity.AddComponent(game.Core.AudioSource3D);
        component.Volume = 0.35;
        component.Looping = true;
        component.MinDistance = 2;
        component.MaxDistance = 45;
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("AudioSource3D example", ecs.root, 0, 1);
entity.position_z = -5;
const component = entity.AddComponent(core.AudioSource3D);
component.volume = 0.35;
component.looping = true;
component.min_distance = 2;
component.max_distance = 45;
```

== TypeScript

```typescript
const entity = ecs.newEntity("AudioSource3D example", ecs.root, 0, 1);
entity.position_z = -5;
const component = entity.AddComponent(core.AudioSource3D);
component.volume = 0.35;
component.looping = true;
component.min_distance = 2;
component.max_distance = 45;
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("AudioSource3D example", Some(&world.root()?), Some(0.0), Some(1.0))?;
    entity.set_position_z(-5.0)?;
    let component = entity.add_component(&core()?.audio_source_3d()?)?;
    component.set("volume", 0.35)?;
    component.set("looping", true)?;
    component.set("min_distance", 2.0)?;
    component.set("max_distance", 45.0)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "AudioSource3D example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(0), neo_api_optional_number_some(1));
    neo_api_entity_set_position_z(entity, -5);
    NeoApiAudioSource3D component = neo_api_entity_add_audio_source_3d(entity);
    neo_set(component.raw, "volume", neo_number(0.35));
    neo_set(component.raw, "looping", neo_bool(true));
    neo_set(component.raw, "min_distance", neo_number(2));
    neo_set(component.raw, "max_distance", neo_number(45));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("AudioSource3D example", world.root(), 0, 1);
    entity.set_position_z(-5);
    auto component = entity.add_component(core().audio_source_3d());
    component.set("volume", 0.35);
    component.set("looping", true);
    component.set("min_distance", 2);
    component.set("max_distance", 45);
}
```
:::

## Fields and behavior

| Field | Default | Meaning |
| --- | --- | --- |
| `enabled` | true | Whether playback is available. |
| `sound` | nil | SoundHandle to play. |
| `volume`, `looping`, `autoplay` | 1, false, false | Volume, looping and start automatically. |
| `min_distance`, `max_distance` | 1, 100 | Attenuation reference and limit in world units. |
| `rolloff` | 1 | Distance attenuation strength. |
| `distance_model` | inverse | inverse, linear or exponential. |

`play()` / `Play()` returns false when disabled or no valid sound is assigned.
`stop()` / `Stop()` stops this emitter's voice and is safe when idle. The
emitter follows the entity each frame. Removal or disabling stops its voice.

## Reference

`AudioSource3D` is the authorable 3D emitter. It exposes `sound`, `enabled`,
`volume`, `looping`, `autoplay`, `min_distance`, `max_distance`, `rolloff`, and
the `inverse`, `linear`, or `exponential` `distance_model`. `play`/`Play`
returns `false` without an enabled source and valid sound; `stop`/`Stop` is safe
while idle. Position and attenuation edits propagate every runtime frame, and
removal or disabling stops the source's independent voice.

`AudioListener3D` follows its entity's world position and XYZ Euler
orientation. The first enabled listener becomes active; `SetActive`/`setActive`
selects another explicitly, while `IsActive`/`isActive` reports the selection.
`ear_distance` defaults to `0.2` world units. This explicit selection prevents
multiple listeners from overwriting one another according to update order.

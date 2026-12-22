<!-- page: component-audiolistener3d | AudioListener3D -->
# AudioListener3D

Provide the world-space listening position and orientation for 3D audio.

Attach to the player or camera entity.

## Example

Run this in a 3D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("AudioListener3D example", ecs.root, 0, 1)
entity.position_z = -5
local component = entity:AddComponent(core.AudioListener3D)
component.ear_distance = 0.2
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("AudioListener3D example", ecs.root, 0, 1)
entity.position_z = -5
component = entity.AddComponent(core.AudioListener3D)
component.ear_distance = 0.2
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("AudioListener3D example", game.Ecs.Root, 0, 1);
        entity.PositionZ = -5;
        var component = entity.AddComponent(game.Core.AudioListener3D);
        component.EarDistance = 0.2;
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("AudioListener3D example", ecs.root, 0, 1);
entity.position_z = -5;
const component = entity.AddComponent(core.AudioListener3D);
component.ear_distance = 0.2;
```

== TypeScript

```typescript
const entity = ecs.newEntity("AudioListener3D example", ecs.root, 0, 1);
entity.position_z = -5;
const component = entity.AddComponent(core.AudioListener3D);
component.ear_distance = 0.2;
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("AudioListener3D example", Some(&world.root()?), Some(0.0), Some(1.0))?;
    entity.set_position_z(-5.0)?;
    let component = entity.add_component(&core()?.audio_listener_3d()?)?;
    component.set("ear_distance", 0.2)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "AudioListener3D example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(0), neo_api_optional_number_some(1));
    neo_api_entity_set_position_z(entity, -5);
    NeoApiAudioListener3D component = neo_api_entity_add_audio_listener_3d(entity);
    neo_set(component.raw, "ear_distance", neo_number(0.2));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("AudioListener3D example", world.root(), 0, 1);
    entity.set_position_z(-5);
    auto component = entity.add_component(core().audio_listener_3d());
    component.set("ear_distance", 0.2);
}
```
:::

## Fields and behavior

| Field | Default | Meaning |
| --- | --- | --- |
| `enabled` | true | Whether available as an active listener. |
| `ear_distance` | 0.2 | Virtual stereo ear spacing in world units. |

The first enabled listener becomes active. `SetActive()` / `setActive()` returns
whether this enabled, attached listener was selected. `IsActive()` / `isActive()`
returns whether it is currently active. Listener position and orientation follow
the entity's global transform. Explicit selection prevents update order from
overwriting the listener each frame. Removing or disabling the active listener
releases its active role. See [AudioSource3D](component-audiosource3d.md).

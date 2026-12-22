<!-- page: component-particlesystem3d | ParticleSystem3D -->
# ParticleSystem3D

Emit camera-facing 3D particles with bounded memory, lifetime, size and color fades.

Place the emitter in view of an active Camera3D.

## Example

Run this in a 3D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("ParticleSystem3D example", ecs.root, 0, 1)
entity.position_z = -5
local component = entity:AddComponent(core.ParticleSystem3D)
component.shape = "cone"
component.emission_rate = 40
component.max_particles = 2048
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("ParticleSystem3D example", ecs.root, 0, 1)
entity.position_z = -5
component = entity.AddComponent(core.ParticleSystem3D)
component.shape = "cone"
component.emission_rate = 40
component.max_particles = 2048
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("ParticleSystem3D example", game.Ecs.Root, 0, 1);
        entity.PositionZ = -5;
        var component = entity.AddComponent(game.Core.ParticleSystem3D);
        component.Shape = "cone";
        component.EmissionRate = 40;
        component.MaxParticles = 2048;
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("ParticleSystem3D example", ecs.root, 0, 1);
entity.position_z = -5;
const component = entity.AddComponent(core.ParticleSystem3D);
component.shape = "cone";
component.emission_rate = 40;
component.max_particles = 2048;
```

== TypeScript

```typescript
const entity = ecs.newEntity("ParticleSystem3D example", ecs.root, 0, 1);
entity.position_z = -5;
const component = entity.AddComponent(core.ParticleSystem3D);
component.shape = "cone";
component.emission_rate = 40;
component.max_particles = 2048;
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("ParticleSystem3D example", Some(&world.root()?), Some(0.0), Some(1.0))?;
    entity.set_position_z(-5.0)?;
    let component = entity.add_component(&core()?.particle_system_3d()?)?;
    component.set("shape", "cone")?;
    component.set("emission_rate", 40.0)?;
    component.set("max_particles", 2048.0)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "ParticleSystem3D example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(0), neo_api_optional_number_some(1));
    neo_api_entity_set_position_z(entity, -5);
    NeoApiParticleSystem3D component = neo_api_entity_add_particle_system_3d(entity);
    neo_set(component.raw, "shape", neo_string("cone"));
    neo_set(component.raw, "emission_rate", neo_number(40));
    neo_set(component.raw, "max_particles", neo_number(2048));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("ParticleSystem3D example", world.root(), 0, 1);
    entity.set_position_z(-5);
    auto component = entity.add_component(core().particle_system_3d());
    component.set("shape", "cone");
    component.set("emission_rate", 40);
    component.set("max_particles", 2048);
}
```
:::

## Fields and behavior

| Fields | Default | Meaning |
| --- | --- | --- |
| `enabled`, `visible`, `playing`, `looping` | true | Simulation/drawing and automatic emission switches. |
| `duration`, `emission_rate`, `max_particles` | 5, 24, 1024 | Seconds, particles per second, and pool capacity (max 100,000). |
| `shape` | point | point, box, sphere or cone. |
| `box_size_x/y/z` | 2 each | Emitter box dimensions, world units. |
| `sphere_radius` | 1 | Radius in world units. |
| `cone_angle`, `cone_length` | 30, 1 | Degrees and length. |
| `direction_x/y/z`, `spread` | 0, 1, 0; 12 | Local direction and spread in degrees. |
| `lifetime`, `lifetime_min/max` | 1.5; 1, 2 | Seconds. |
| `speed`, `speed_min/max` | 2; 1, 3 | World units per second. |
| `gravity_x/y/z`, `drag` | 0, -9.81, 0; 0 | Acceleration and damping. |
| `start_size`, `end_size` | 0.25, 0 | Billboard size in world units. |
| `start_color`, `end_color` | (255,190,80,255), (255,70,20,0) | RGBA interpolation. |
| `start_rotation`, `angular_velocity` | 0, 0 | Degrees and degrees per second. |
| `texture`, `filter` | nil, inherit | Optional particle texture and sampler. |
| `particle_count` | 0 | Computed live particle count. |
| `seed` | 0x6d2b79f5 | Deterministic random seed. |

Play resumes emission; Pause stops automatic emission while existing particles continue aging; Stop clears the pool and resets playback; Emit requests a burst within capacity. The entity transform and active camera determine placement. Hidden particles continue simulating when enabled.

## Reference

Each 3D emitter owns a fixed-capacity native pool (up to 100,000 particles)
and submits one camera-facing billboard batch. It supports point, box, sphere,
and cone emission; deterministic seeds; duration/looping; emission rate and
manual bursts; lifetime/speed ranges; gravity and drag; size/color fades;
rotation; and an optional texture.

`Play`, `Pause`, `Stop`, and `Emit(count?)` have lowercase aliases.
`particle_count` is engine-derived. Simulation and per-emitter transparency
sorting are CPU-side; particles are not globally sorted between emitters.

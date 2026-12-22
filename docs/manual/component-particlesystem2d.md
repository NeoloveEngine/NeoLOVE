<!-- page: component-particlesystem2d | ParticleSystem2D -->
# ParticleSystem2D

Emit animated 2D particles such as smoke, sparks or dust.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("ParticleSystem2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
local component = entity:AddComponent(core.ParticleSystem2D)
component.emission_rate = 30
component.lifetime = 1.2
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("ParticleSystem2D example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
component = entity.AddComponent(core.ParticleSystem2D)
component.emission_rate = 30
component.lifetime = 1.2
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("ParticleSystem2D example", game.Ecs.Root, 80, 80);
        entity.SizeX = 200;
        entity.SizeY = 80;
        var component = entity.AddComponent(game.Core.ParticleSystem2D);
        component.EmissionRate = 30;
        component.Lifetime = 1.2;
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("ParticleSystem2D example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.ParticleSystem2D);
component.emission_rate = 30;
component.lifetime = 1.2;
```

== TypeScript

```typescript
const entity = ecs.newEntity("ParticleSystem2D example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.ParticleSystem2D);
component.emission_rate = 30;
component.lifetime = 1.2;
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("ParticleSystem2D example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(200.0)?;
    entity.set_size_y(80.0)?;
    let component = entity.add_component(&core()?.particle_system_2d()?)?;
    component.set("emission_rate", 30.0)?;
    component.set("lifetime", 1.2)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "ParticleSystem2D example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 200);
    neo_api_entity_set_size_y(entity, 80);
    NeoApiParticleSystem2D component = neo_api_entity_add_particle_system_2d(entity);
    neo_set(component.raw, "emission_rate", neo_number(30));
    neo_set(component.raw, "lifetime", neo_number(1.2));
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("ParticleSystem2D example", world.root(), 80, 80);
    entity.set_size_x(200);
    entity.set_size_y(80);
    auto component = entity.add_component(core().particle_system_2d());
    component.set("emission_rate", 30);
    component.set("lifetime", 1.2);
}
```
:::

## Behavior

Additional current fields: `filter` overrides the scene texture filter, and `spin` is the maximum spin in degrees per second (default 0). The filter follows the scene by default.

## Reference

**Shared API contract (Luau type notation):**

```luau
export type ParticleEmitterShape = "point" | "box" | "circle"
export type ParticleColorKeypoint = { time: number, color: Color4Value }
export type ParticleNumberKeypoint = { time: number, value: number }

export type ParticleSystem2D = BaseDrawableComponent & {
    image: ImageHandle?,
    playing: boolean,
    looping: boolean,
    duration: number,
    emission_rate: number,
    max_particles: number,
    lifetime: number,
    speed: number,
    direction: number,
    spread: number,
    start_size: number,
    end_size: number,
    start_color: Color4Value,
    end_color: Color4Value,
    color_sequence: { ParticleColorKeypoint },
    transparency_sequence: { ParticleNumberKeypoint },
    shape: ParticleEmitterShape,
    radius: number,
    gravity_x: number,
    gravity_y: number,
    particle_count: number,
    play: (self: ParticleSystem2D) -> (),
    Play: (self: ParticleSystem2D) -> (),
    pause: (self: ParticleSystem2D) -> (),
    Pause: (self: ParticleSystem2D) -> (),
    stop: (self: ParticleSystem2D) -> (),
    Stop: (self: ParticleSystem2D) -> (),
    emit: (self: ParticleSystem2D, count: number?) -> (),
    Emit: (self: ParticleSystem2D, count: number?) -> (),
}
```

## Defaults

| Field | Default |
| --- | --- |
| `playing`, `looping` | `true`, `true` |
| `duration` | `5` seconds |
| `emission_rate`, `max_particles` | `12`, `256` |
| `lifetime`, `speed` | `1.5`, `80` |
| `direction`, `spread` | `-90`, `30` degrees |
| `start_size`, `end_size` | `8`, `2` |
| `start_color`, `end_color` | orange opaque, red-orange transparent |
| `color_sequence` | matching orange-to-red-orange keypoints at `0` and `1` |
| `transparency_sequence` | `0` to `1` at normalized times `0` and `1` |
| `shape`, `radius` | `point`, `32` |
| `gravity_x`, `gravity_y` | `0`, `60` |
| `image` | `nil` |
| `particle_count` | `0`, engine-derived |

Direction/spread use degrees. Color and transparency sequences are sampled over
normalized lifetime; keypoint times are clamped/sorted by the renderer. Without
an image, particles render as circles; with one, the image is tinted and scaled.
Emission is bounded by `max_particles`.

| Canonical method | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `particles:play()` (`Play` alias) | None. | `()` | Sets `playing = true` and resumes automatic emission from current timers. A non-looping emitter whose duration already elapsed may need `stop()` before replaying from time zero. Existing particles keep their current ages. |
| `particles:pause()` (`Pause` alias) | None. | `()` | Sets `playing = false`, stopping automatic emission while existing particles continue to simulate and expire. It does not clear queued/manual state. |
| `particles:stop()` (`Stop` alias) | None. | `()` | Pauses, clears all live particles and manual/emission timers, and resets derived `particle_count` to zero by the next component update. |
| `particles:emit(count?)` (`Emit` alias) | Optional numeric burst count, default `1`. | `()` | Queues a manual burst, still capped by `max_particles`. Counts are converted/clamped to a non-negative whole-particle quantity; zero/negative requests emit nothing. A paused emitter can still emit manually, while invisible rendering does not necessarily stop simulation. |

Non-looping automatic emission stops after `duration`, while particles already
alive finish their lifetimes.

See [Core Components](core.md#core-components) for component attachment and shared fields.

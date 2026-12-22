<!-- page: component-animationcontroller | AnimationController -->
# AnimationController

Play a NeoLOVE animation clip on the entity and its authored targets.

Save an animation clip at `animations/door.neoanim` before running this. The clip must use targets that exist in the scene.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("AnimationController example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
local component = entity:AddComponent(core.AnimationController)
component.looping = false
component.speed = 2
component.animation = animation.load("animations/door.neoanim")
component:play()
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("AnimationController example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
component = entity.AddComponent(core.AnimationController)
component.looping = False
component.speed = 2
from neolove import animation
component.animation = animation.load("animations/door.neoanim")
component.play()
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("AnimationController example", game.Ecs.Root, 80, 80);
        entity.SizeX = 200;
        entity.SizeY = 80;
        var component = entity.AddComponent(game.Core.AnimationController);
        component.Looping = false;
        component.Speed = 2;
        component.Animation = game.Animation.Load("animations/door.neoanim");
        component.Play();
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("AnimationController example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.AnimationController);
component.looping = false;
component.speed = 2;
component.animation = animation.load("animations/door.neoanim");
component.play();
```

== TypeScript

```typescript
const entity = ecs.newEntity("AnimationController example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.AnimationController);
component.looping = false;
component.speed = 2;
component.animation = animation.load("animations/door.neoanim");
component.play();
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("AnimationController example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(200.0)?;
    entity.set_size_y(80.0)?;
    let component = entity.add_component(&core()?.animation_controller()?)?;
    component.set("looping", false)?;
    component.set("speed", 2.0)?;
    component.set_animation(Some(&animation()?.load("animations/door.neoanim")?))?;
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
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "AnimationController example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 200);
    neo_api_entity_set_size_y(entity, 80);
    NeoApiAnimationController component = neo_api_entity_add_animation_controller(entity);
    neo_set(component.raw, "looping", neo_bool(false));
    neo_set(component.raw, "speed", neo_number(2));
    neo_api_animation_controller_set_animation(component, neo_api_animation_module_load(neo_api_animation(), "animations/door.neoanim"));
    neo_api_animation_controller_play(component);
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("AnimationController example", world.root(), 80, 80);
    entity.set_size_x(200);
    entity.set_size_y(80);
    auto component = entity.add_component(core().animation_controller());
    component.set("looping", false);
    component.set("speed", 2);
    component.set_animation(animation().load("animations/door.neoanim"));
    component.play();
}
```
:::

## Fields

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `animation` | `AnimationClip?` | nil | Clip to play; assigning a different clip replaces the internal player. |
| `autoplay` | `boolean` | true | Begin playback when a clip is available. |
| `looping` | `boolean` | true | Override the clip’s looping preference. |
| `playing` | `boolean` | false | Current requested playback state. |
| `speed` | `number` | 1 | Playback rate. Negative/non-finite values are rejected during player synchronization. |

## Methods

| Method | Result and behavior |
| --- | --- |
| `play()` / `Play()` | Sets the desired playing state to true; creates or reuses the player for an assigned clip. If no clip is assigned, playback waits for one. |
| `pause()` / `Pause()` | Sets playing false and pauses the internal player at its current time. Safe before a clip/player exists. |
| `stop()` / `Stop()` | Sets playing false, pauses and rewinds the internal player to zero. Safe with no clip. |

The methods return no values. There are no component-specific callback fields.
The controller forwards its speed and looping fields to the player each update.
See [Animation API](animation.md) for authoring and loading clips and for
player-specific seek, sampling and timing methods.

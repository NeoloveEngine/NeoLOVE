<!-- page: component-camera | Camera -->
# Camera

Center the 2D scene on an entity by making its camera the active view.

## Example

Run this in a 2D project entry script. Native projects use the corresponding `native/src/game.*` file.

::: tabs
== Luau

```luau
local entity = ecs.newEntity("Camera example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
local component = entity:AddComponent(core.Camera)
component.enabled = true
component:SetActive()
```

== Python

```python
from neolove import core, ecs

entity = ecs.newEntity("Camera example", ecs.root, 80, 80)
entity.size_x, entity.size_y = 200, 80
component = entity.AddComponent(core.Camera)
component.enabled = True
component.SetActive()
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var entity = game.Ecs.NewEntity("Camera example", game.Ecs.Root, 80, 80);
        entity.SizeX = 200;
        entity.SizeY = 80;
        var component = entity.AddComponent(game.Core.Camera);
        component.Enabled = true;
        component.SetActive();
    }
}
```

== JavaScript

```javascript
const entity = ecs.newEntity("Camera example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.Camera);
component.enabled = true;
component.SetActive();
```

== TypeScript

```typescript
const entity = ecs.newEntity("Camera example", ecs.root, 80, 80);
entity.size_x = 200;
entity.size_y = 80;
const component = entity.AddComponent(core.Camera);
component.enabled = true;
component.SetActive();
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let world = ecs()?;
    let entity = world.new_entity("Camera example", Some(&world.root()?), Some(80.0), Some(80.0))?;
    entity.set_size_x(200.0)?;
    entity.set_size_y(80.0)?;
    let component = entity.add_component(&core()?.camera()?)?;
    component.set("enabled", true)?;
    component.set_active()?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(world, "Camera example",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(80), neo_api_optional_number_some(80));
    neo_api_entity_set_size_x(entity, 200);
    neo_api_entity_set_size_y(entity, 80);
    NeoApiCamera component = neo_api_entity_add_camera(entity);
    neo_set(component.raw, "enabled", neo_bool(true));
    neo_api_camera_set_active(component);
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    auto world = ecs();
    auto entity = world.new_entity("Camera example", world.root(), 80, 80);
    entity.set_size_x(200);
    entity.set_size_y(80);
    auto component = entity.add_component(core().camera());
    component.set("enabled", true);
    component.set_active();
}
```
:::

## Behavior

Only one camera is active. If a scene already has an active camera, call the component’s SetActive method to select this one.

## Reference

**Shared API contract (Luau type notation):**

```luau
export type Camera = ComponentInstance & {
    enabled: boolean,
    SetActive: (self: Camera) -> boolean,
    setActive: (self: Camera) -> boolean,
    IsActive: (self: Camera) -> boolean,
    isActive: (self: Camera) -> boolean,
}
```

A Camera makes its owning entity's world position the center of the logical
window. For a `1280 × 720` window, a camera at `(400, 250)` maps that world
point to screen point `(640, 360)`. Camera translation is applied once to the
complete scene command list, lights, and light occluders. It does not change
physics coordinates, entity transforms, the clear color, or screen-space
editor/debug overlays. Camera rotation and zoom are not currently supported.

The global `mouse.x/y` and pointer event `x/y` remain logical screen
coordinates. Built-in UI controls and entity-listener hit tests automatically
apply the inverse camera translation, so they continue to line up with rendered
entities. When gameplay needs an explicit world point, use
`worldX = mouse.x - window.x / 2 + cameraEntityWorldX` and the corresponding
Y formula for the active camera (`window.x/y` are the logical width/height).

## `camera:SetActive() -> boolean`

`self` is the Camera component to select; colon syntax supplies it
automatically. The function returns `true` and makes the camera active when the
component is enabled and still attached to an entity. It returns `false`
without changing the selection when `enabled = false` or after the component
has been removed. `setActive` is an exact alias.

Selection is frame-atomic: even when `SetActive` is called from a system or a
component whose update occurs after a drawable, all scene commands in the
presented frame use the newly selected camera. With multiple cameras, the
explicit selection remains active while it is enabled and attached.

## `camera:IsActive() -> boolean`

Returns whether `self` is the selected camera at the instant of the call.
`isActive` is an exact alias. A newly added first camera becomes the automatic
fallback during the next camera pre-pass, so `IsActive()` can still be `false`
between `AddComponent` and the first update.

The first enabled Camera is selected automatically when a scene has no valid
active camera. If the active component is disabled, removed, or unloaded with
its scene, the next enabled camera becomes the fallback. When no enabled Camera
exists, translation is exactly `(0, 0)`, preserving the original behavior in
which entity coordinates are rendered directly as screen coordinates.

Raw `mouse.x` and `mouse.y` remain screen coordinates. Built-in UI controls and
entity listener hit tests apply the inverse camera translation internally, so
their visible and clickable regions stay aligned. APIs explicitly documented
as accepting world coordinates, such as raycasts and `isInside`, continue to
take unshifted world values.

See [Core Components](core.md#core-components) for component attachment and shared fields.

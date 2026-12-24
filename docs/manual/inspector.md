<!-- page: inspector | Inspector and Scripts -->
# Inspector and Behaviour Scripts

Any script module may be attached as a custom component: `.luau`/`.lua`, `.py`,
`.cs`, `.js`, `.ts`, or a native component in `native/src/` (`.rs`, `.c`, `.cpp`).
The module returns an ordinary component prototype. Public variables wrapped in
`Inspector(...)` become serializable controls:

::: tabs
== Luau
```luau
local Behaviour = {
    speed = Inspector(100),
    lives = Inspector(1, 10),
    opacity = Inspector(0, 1, true),
    tint = Inspector(Color4(255, 120, 80)),
    inventory = Inspector({ "sword", "key" }),
    stats = Inspector({ health = 100, mana = 40 }),
    target = Inspector(IEntity),
    renderer = Inspector(IComponent),
    sprite = Inspector(IImage),
    sound = Inspector(IAudio),
    material = Inspector(IShader),
    clip = Inspector(IAnimation),
}

function Behaviour.awake(entity, self)
    print(self.speed)
end

function Behaviour.update(entity, self, dt)
end

return Behaviour
```

== Python
```python
import math
import neolove as neo
from neolove import *

Behaviour = {"speed": Inspector(100), "lives": Inspector(1, 10), "opacity": Inspector(0, 1, True), "tint": Inspector(Color4(255, 120, 80)), "inventory": Inspector(["sword", "key"]), "stats": Inspector({"health": 100, "mana": 40}), "target": Inspector(IEntity), "renderer": Inspector(IComponent), "sprite": Inspector(IImage), "sound": Inspector(IAudio), "material": Inspector(IShader), "clip": Inspector(IAnimation)}
def onEvent1(entity, self):
    print(self.speed)
Behaviour["awake"] = onEvent1
def onEvent2(entity, self, dt):
    pass
Behaviour["update"] = onEvent2
```

== C#
```csharp
dynamic Behaviour = Engine.Table(("speed", Inspector(100)), ("lives", Inspector(1, 10)), ("opacity", Inspector(0, 1, true)), ("tint", Inspector(Color4(255, 120, 80))), ("inventory", Inspector(new object[] { "sword", "key" })), ("stats", Inspector(Engine.Table(("health", 100), ("mana", 40)))), ("target", Inspector(IEntity)), ("renderer", Inspector(IComponent)), ("sprite", Inspector(IImage)), ("sound", Inspector(IAudio)), ("material", Inspector(IShader)), ("clip", Inspector(IAnimation)));
Behaviour.awake = (Action<dynamic, dynamic>)((entity, self) => {
    print(self.speed);
});
Behaviour.update = (Action<dynamic, dynamic, dynamic>)((entity, self, dt) => {

});
return Behaviour;
```

== JavaScript
```javascript
let Behaviour = {"speed": Inspector(100), "lives": Inspector(1, 10), "opacity": Inspector(0, 1, true), "tint": Inspector(Color4(255, 120, 80)), "inventory": Inspector(["sword", "key"]), "stats": Inspector({"health": 100, "mana": 40}), "target": Inspector(IEntity), "renderer": Inspector(IComponent), "sprite": Inspector(IImage), "sound": Inspector(IAudio), "material": Inspector(IShader), "clip": Inspector(IAnimation)};
Behaviour.awake = (entity, self) => {
    print(self.speed);
};
Behaviour.update = (entity, self, dt) => {

};
module.exports = Behaviour;
```

== TypeScript
```typescript
let Behaviour: any = {"speed": Inspector(100), "lives": Inspector(1, 10), "opacity": Inspector(0, 1, true), "tint": Inspector(Color4(255, 120, 80)), "inventory": Inspector(["sword", "key"]), "stats": Inspector({"health": 100, "mana": 40}), "target": Inspector(IEntity), "renderer": Inspector(IComponent), "sprite": Inspector(IImage), "sound": Inspector(IAudio), "material": Inspector(IShader), "clip": Inspector(IAnimation)};
Behaviour.awake = (entity: any, self: any) => {
    print(self.speed);
};
Behaviour.update = (entity: any, self: any, dt: number) => {

};
export default Behaviour;
```

== Rust
```rust
// native/src/behaviour.rs
use neolove::{print, Component};

pub fn component(script: &mut Component) {
    script.field("speed", 100);
    script.slider_field("lives", 1, 10);
    script.slider_field("opacity", 0.0, 1.0);
    script.color_field("tint", 255, 120, 80, 255);
    script.entity_field("target");
    script.component_field("renderer");
    script.image_field("sprite");
    script.audio_field("sound");
    script.shader_field("material");
    script.animation_field("clip");
    script.on_awake(|_entity, state| {
        print(state.get("speed")?.as_f64());
        Ok(())
    });
    script.on_update(|_entity, _state, _dt| Ok(()));
}
```

== C
```c
/* native/src/behaviour.c */
#include "neolove_api.h"

NEO_TYPED_LIFECYCLE(awake) {
    (void)entity;
    double speed = neo_api_component_field_number(state, "speed");
    (void)speed;
}

NEO_COMPONENT(behaviour) {
    neo_api_define_number_field("speed", 100);
    neo_slider_field("lives", 1, 10);
    neo_slider_field("opacity", 0.0, 1.0);
    neo_color_field("tint", 255, 120, 80, 255);
    neo_entity_field("target");
    neo_component_field("renderer");
    neo_image_field("sprite");
    neo_audio_field("sound");
    neo_shader_field("material");
    neo_animation_field("clip");
    neo_module_function("awake", awake, NULL);
}
```

== C++
```cpp
// native/src/behaviour.cpp
#include "neolove.hpp"

NEO_COMPONENT(behaviour) {
    neo::field("speed", 100);
    neo::slider_field("lives", 1, 10);
    neo::slider_field("opacity", 0.0, 1.0);
    neo::color_field("tint", 255, 120, 80);
    neo::entity_field("target");
    neo::component_field("renderer");
    neo::image_field("sprite");
    neo::audio_field("sound");
    neo::shader_field("material");
    neo::animation_field("clip");
    neo::method("awake", [](neo::Args args) { neo::global("print")(args[1]["speed"]); });
    neo::method("update", [](neo::Args) {}); // (entity, self, dt)
}
```
:::

## Native fields

Native code has no `Inspector` function. Each kind of field has its own SDK call,
which starts with `script.` in Rust, `neo::` in C++, and `neo_` in C:

| Inspector field | Call in Rust | Value at runtime |
| --- | --- | --- |
| number, boolean, or string | `script.field("speed", 100.0)` | that value |
| slider | `script.slider_field("lives", 1, 10)` | number; the first end is the default |
| color | `script.color_field("tint", 255, 120, 80, 255)` | table with `r`, `g`, `b`, `a` |
| scene entity | `script.entity_field("target")` | entity or nil |
| scene component | `script.component_field("renderer")` | component or nil |
| image, sound, shader, animation | `image_field`, `audio_field`, `shader_field`, `animation_field` | loaded asset or nil |

In C, plain values use `neo_api_define_number_field`, `neo_api_define_boolean_field`,
and `neo_api_define_string_field`.

- A slider moves in whole steps. Write an end with a decimal point (`0.0, 1.0`) to
  allow fractions.
- The editor reads these calls without compiling or running the code, so a name
  or value must be written as a literal. A field with a computed value works in the
  game but is not shown.
- Lists and dictionaries are not available to native fields.

The scene assigns the values before `awake` runs. A component that code attaches
gets the defaults, so check a reference before using it:

::: tabs
== Rust
```rust
use neolove::api::*;
use neolove::FromValue;

script.on_update(|entity, state, _dt| {
    if let Some(target) = Option::<Entity>::from_value(state.get("target")?)? {
        entity.set_x(target.x()?)?;
    }
    Ok(())
});
```

== C
```c
NEO_TYPED_UPDATE(update) {
    (void)dt;
    NeoValue target = neo_get(state.raw, "target");
    if (!neo_is_nil(target)) {
        neo_api_entity_set_x(entity, neo_api_entity_get_x(neo_api_entity_from_value(target)));
    }
}
```

== C++
```cpp
on_update([](Entity entity, ComponentInstance state, double) {
    neo::Value target = state["target"];
    if (!target.is_nil()) entity.set_x(Entity(target).x());
});
```
:::

## `Inspector<T>(defaultValue, max?, fractional?) -> T`

At runtime, `Inspector` returns its first argument unchanged. In the editor:

- one number creates a numeric field;
- two numbers create a slider whose first value is both the initial value and
  one endpoint;
- `fractional = true`, or fractional bounds, allows fractional slider values;
- strings, booleans, and `Color4` create their corresponding controls;
- consecutive integer-key tables starting at 1 are editable lists;
- other tables are editable dictionaries;
- lists and dictionaries may nest any inspector-supported value;
- concrete runtime entities/components and the sentinel globals create drag
  targets for scene references;
- image, sound, shader, and animation placeholders create project asset fields.

Python declarations use static AST extraction and C# declarations use literal field
parsing, as described in the language chapter; neither executes project code.
When a Luau script changes, the editor reparses its declaration in a bounded Luau
sandbox and retains compatible values by variable name.

## Reference placeholders

| Global | Inspector field | Exported runtime value |
| --- | --- | --- |
| `IEntity` | scene entity | entity table or `nil` |
| `IComponent` | scene component | component instance or `nil` |
| `IImage` | image asset | `assets.loadImage(path)` or `nil` |
| `IAudio` | sound asset | `assets.loadSound(path)` or `nil` |
| `IShader` | fragment shader | `shaders.loadFragment(path)` or `nil` |
| `IAnimation` | animation clip | `animation.load(path)` or `nil` |

These names are editor declaration sentinels. Do not use their placeholder
values as gameplay objects.

## Custom component picker

::: tabs
== Luau
```luau
-- The editor parser defines IComponentPicker. The game runtime currently does not.
if IComponentPicker then
    IComponentPicker(Behaviour)
end
```

== Python
```python
import math
import neolove as neo
from neolove import *

if bool(IComponentPicker):
    IComponentPicker(Behaviour)
```

== C#
```csharp
if (Engine.Truth(IComponentPicker)) {
    IComponentPicker(Behaviour);
}
```

== JavaScript
```javascript
if (neolove.truth(IComponentPicker)) {
    IComponentPicker(Behaviour);
}
```

== TypeScript
```typescript
if (neolove.truth(IComponentPicker)) {
    IComponentPicker(Behaviour);
}
```

== Rust
```rust
pub fn component(script: &mut Component) {
    script.component_picker();
}
```

== C
```c
NEO_COMPONENT(behaviour) {
    neo_component_picker();
}
```

== C++
```cpp
NEO_COMPONENT(behaviour) {
    neo::component_picker();
}
```
:::

Calling `IComponentPicker` while the editor parses the module registers the
behaviour in **Add Component** search results. The native calls do the same and
nothing at runtime, so they need no guard. For scripts, the current game runtime does not
install this function, despite its generated declaration, so guard the call as
shown. The reference sentinels are likewise editor parser values; unassigned
runtime references should be expected to become `nil` through `Inspector`.

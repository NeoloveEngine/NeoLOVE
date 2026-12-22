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
use neolove::{print, Component, Value};

pub fn component(script: &mut Component) {
    script.field("speed", 100);
    script.field("lives", 1);
    script.method("awake", |args| {
        print(args[1].get("speed")?.as_f64());
        Ok(Value::Nil)
    });
    script.method("update", |_args| Ok(Value::Nil)); // (entity, self, dt)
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
    neo_api_define_number_field("lives", 1);
    neo_module_function("awake", awake, NULL);
}
```

== C++
```cpp
// native/src/behaviour.cpp
#include "neolove.hpp"

NEO_COMPONENT(behaviour) {
    neo::field("speed", 100);
    neo::field("lives", 1);
    neo::method("awake", [](neo::Args args) { neo::global("print")(args[1]["speed"]); });
    neo::method("update", [](neo::Args) {}); // (entity, self, dt)
}
```
:::

Native components show literal number, boolean, and string fields in the
Inspector. Reference pickers such as `Inspector(IEntity)` are not available to
native fields yet; pass entities in from a script instead.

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
:::

Calling `IComponentPicker` while the editor parses the module registers the
behaviour in **Add Component** search results. The current game runtime does not
install this function, despite its generated declaration, so guard the call as
shown. The reference sentinels are likewise editor parser values; unassigned
runtime references should be expected to become `nil` through `Inspector`.

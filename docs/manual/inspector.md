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
from neolove import (Color4, Entity, IAnimation, IAudio, IComponent, IEntity,
                     IImage, IShader, Inspector, component)


@component
class Behaviour:
    entity: Entity  # supplied by NeoLOVE
    speed = Inspector(100)
    lives = Inspector(1, 10)
    opacity = Inspector(0, 1, True)
    tint = Inspector(Color4(255, 120, 80))
    inventory = Inspector(["sword", "key"])
    stats = Inspector({"health": 100, "mana": 40})
    target = Inspector(IEntity)
    renderer = Inspector(IComponent)
    sprite = Inspector(IImage)
    sound = Inspector(IAudio)
    material = Inspector(IShader)
    clip = Inspector(IAnimation)

    def awake(self) -> None:
        print(self.speed)

    def update(self, dt: float) -> None:
        pass
```

== C#
```csharp
using System;
using NeoLOVE;

public class Behaviour : ScriptComponent
{
    public Behaviour(GameContext game) : base(game) { }

    [Inspector] public double Speed => Field(100.0);
    [Inspector(1, 10)] public int Lives => Field(1);
    [Inspector(0, 1)] public double Opacity => Field(0.0);
    [Inspector] public Color4Value Tint => Field(new Color4Value(255, 120, 80, 255));
    [Inspector] public string[] Inventory => Field(new[] { "sword", "key" });
    [Inspector] public Entity Target => Field<Entity>(null);
    [Inspector] public Rigidbody2D Body => Field<Rigidbody2D>(null);
    [Inspector] public ImageHandle Sprite => Field<ImageHandle>(null);
    [Inspector] public SoundHandle Sound => Field<SoundHandle>(null);
    [Inspector] public ShaderHandle Material => Field<ShaderHandle>(null);
    [Inspector] public AnimationClip Clip => Field<AnimationClip>(null);

    protected override void OnAwake() => Console.WriteLine(Speed);

    protected override void OnUpdate(double dt) { }
}
```

== JavaScript
```javascript
export default neolove.component({
    speed: Inspector(100),
    lives: Inspector(1, 10),
    opacity: Inspector(0, 1, true),
    tint: Inspector(Color4(255, 120, 80)),
    inventory: Inspector(["sword", "key"]),
    stats: Inspector({ health: 100, mana: 40 }),
    target: Inspector(IEntity),
    renderer: Inspector(IComponent),
    sprite: Inspector(IImage),
    sound: Inspector(IAudio),
    material: Inspector(IShader),
    clip: Inspector(IAnimation),

    awake() {
        console.log(this.speed);
    },

    update(dt) {},
});
```

== TypeScript
```typescript
export default neolove.component({
    speed: Inspector(100),
    lives: Inspector(1, 10),
    opacity: Inspector(0, 1, true),
    tint: Inspector(Color4(255, 120, 80)),
    inventory: Inspector(["sword", "key"]),
    stats: Inspector({ health: 100, mana: 40 }),
    target: Inspector(IEntity),
    renderer: Inspector(IComponent),
    sprite: Inspector(IImage),
    sound: Inspector(IAudio),
    material: Inspector(IShader),
    clip: Inspector(IAnimation),

    awake() {
        console.log(this.speed);
    },

    update(dt: number) {},
});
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
- in C#, `[Inspector(minimum, maximum)]` makes a slider, with whole steps for `int`;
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
from neolove import IComponentPicker, Inspector, component


@component
class Turret:
    speed = Inspector(100)

    def update(self, dt: float) -> None:
        pass


IComponentPicker(Turret)
```

== C#
```csharp
using NeoLOVE;

[ComponentPicker]
public class Turret : ScriptComponent
{
    public Turret(GameContext game) : base(game) { }
    [Inspector] public double Speed => Field(100.0);
    protected override void OnUpdate(double dt) { }
}
```

== JavaScript
```javascript
const Turret = neolove.component({
    speed: Inspector(100),
    update(dt) {},
});

IComponentPicker(Turret);
export default Turret;
```

== TypeScript
```typescript
const Turret = neolove.component({
    speed: Inspector(100),
    update(dt: number) {},
});

IComponentPicker(Turret);
export default Turret;
```
:::

Calling `IComponentPicker` while the editor parses the module registers the
behaviour in **Add Component** search results, and so does `[ComponentPicker]` in
C#. Luau games don't have the function while they run, so guard the call as shown.
In the other languages it does nothing in a running game. The reference sentinels are likewise editor parser values; unassigned
runtime references should be expected to become `nil` through `Inspector`.

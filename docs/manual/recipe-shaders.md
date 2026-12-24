<!-- page: recipe-shaders | Write your own shader -->
# Write your own shader

A shader is a small program that decides the colour of every pixel of a mesh or
an image. This tutorial starts with one line and ends with a glowing, burning
surface that a script controls. You need no experience with shaders.

Shaders are written in **GLSL**, whatever language your game uses. The
file runs on the graphics card, in the Scene View, in exported games and on the web.

## 1. Create a shader

1. In a 3D project, add a **Sphere** to the scene and a **Directional Light**.
2. Select the sphere. Under **MeshRenderer3D**, click **Shader**.
3. Choose **New shader: Blank**.

NeoLOVE creates `shaders/shader.frag` in the project and puts it on the sphere. Click
the pencil next to it to open the file. Save it after each step below, and the Scene View
follows.

The same list has every shader file in the project, finished starting points such
as **New shader: Water**, and the engine's
[built-in looks](rendering-3d.md#built-in-3d-surface-shaders). The starting points are
ordinary files too: open one and change whatever you like.

## 2. One colour

Replace the whole file with this:

```glsl
void main() {
    gl_FragColor = vec4(1.0, 0.4, 0.2, 1.0);
}
```

The sphere is now flat orange. `main` runs once for every pixel, and what
it puts in `gl_FragColor` is the colour of that pixel: red, green, blue and
opacity, each from `0.0` to `1.0`.

A few rules of GLSL to know from the start:

- Write numbers with a decimal point: `1.0`, not `1`.
- `vec2`, `vec3` and `vec4` hold two, three and four numbers. Their parts are called
  `.x .y .z .w` or `.r .g .b .a`, and several can be taken at once: `color.rgb`.
- Mathematics works on whole vectors: `color.rgb * 0.5` is half as bright.
- Every statement ends with a semicolon.

## 3. Light, colour and texture

NeoLOVE hands each pixel what it knows about the surface. `color` is the colour
of the mesh with light on it:

```glsl
uniform sampler2D Texture;

void main() {
    gl_FragColor = texture2D(Texture, uv) * color;
}
```

`Texture` is the picture on the mesh, and `uv` says where on that picture this
pixel lies: `0.0` to `1.0` across and down. A mesh without a texture reads as white.
This is the Blank shader you started with.

Use `base_color` in place of `color` for the same colour without light. Try both.

## 4. Draw a pattern

`world_position` is where the pixel is in the world, in world units. Use it to paint
stripes:

```glsl
void main() {
    float stripe = step(0.5, fract(world_position.y * 4.0));
    gl_FragColor = vec4(color.rgb * mix(0.3, 1.0, stripe), 1.0);
}
```

`fract` keeps the part after the decimal point, so it counts from 0 to 1 again and
again, four times per unit. `step(0.5, x)` is 0 below one half and 1 above it.
`mix(a, b, t)` goes from `a` to `b` as `t` goes from 0 to 1.

Move the sphere: the stripes stay where they are in the world. Use `uv` in place of
`world_position` for a pattern that sticks to the mesh.

## 5. Settings for the Inspector

A `uniform` is a value from outside the shader. Give it a starting value, and the
Inspector shows it under the shader:

```glsl
uniform vec4 StripeColor = vec4(0.1, 0.3, 0.9, 1.0);
uniform float Stripes = 4.0; // 1 to 20

void main() {
    float stripe = step(0.5, fract(world_position.y * Stripes));
    gl_FragColor = vec4(mix(StripeColor.rgb, color.rgb, stripe), 1.0);
}
```

- **Stripe Color** has a colour picker, because its name contains "color". "Colour" and
  "tint" work as well.
- **Stripes** has a slider, because of the comment `// 1 to 20`.

Each mesh keeps values of its own, so one shader file can look different on every mesh.

## 6. Make it move

`time` counts the seconds since the game started:

```glsl
uniform vec4 StripeColor = vec4(0.1, 0.3, 0.9, 1.0);
uniform float Stripes = 4.0; // 1 to 20
uniform float Speed = 0.5;   // -3 to 3

void main() {
    float stripe = step(0.5, fract(world_position.y * Stripes - time * Speed));
    gl_FragColor = vec4(mix(StripeColor.rgb, color.rgb, stripe), 1.0);
}
```

Press **Play** to see it run. It stands still while the game is paused.

## 7. Glow at the edges

`world_normal` is the direction the surface faces. `view_direction` points from
the surface to the camera. Both are one unit long, so `dot` of the two is `1.0` where
the surface faces you and `0.0` at its edge:

```glsl
uniform vec4 GlowColor = vec4(0.3, 0.8, 1.0, 1.0);
uniform float Width = 3.0; // 0.5 to 8

void main() {
    float facing = max(dot(world_normal, view_direction), 0.0);
    float edge = pow(1.0 - facing, Width);
    gl_FragColor = vec4(color.rgb + GlowColor.rgb * edge, 1.0);
}
```

`pow` pushes the glow outwards: a higher **Width** leaves a thinner line. Many effects
come from these two lines, among them force fields, holograms, water and fresnel.

## 8. Cut holes

`discard` leaves a pixel out altogether, so that whatever is behind it shows:

```glsl
uniform float Amount = 0.4; // 0 to 1

void main() {
    vec3 wave = sin(world_position * 9.0);
    float pattern = 0.5 + 0.5 * wave.x * wave.y * wave.z;
    if (pattern < Amount) discard;
    gl_FragColor = color;
}
```

**New shader: Dissolve** does this with softer noise and a burning edge.

## 9. Use a second picture

Declare a `sampler2D` with any name, and the Inspector shows an image field for it:

```glsl
uniform sampler2D Texture;
uniform sampler2D Scratches;

void main() {
    vec4 surface = texture2D(Texture, uv) * color;
    float scratch = texture2D(Scratches, uv * 3.0).r;
    gl_FragColor = vec4(surface.rgb * scratch, surface.a);
}
```

`uv * 3.0` repeats the picture three times.

## 10. Change it from a script

Put **New shader: Dissolve** on a mesh, and add this component to the same entity. It
makes the mesh burn away when the game starts:

::: tabs
== Luau

`burn_away.luau`:

```luau
local BurnAway = {
    seconds = Inspector(2),
}

function BurnAway.awake(entity, self)
    self.age = 0
end

function BurnAway.update(entity, self, dt)
    self.age += dt
    local mesh = entity:getComponent(core.MeshRenderer3D)
    mesh.shader:setUniform1f("Amount", math.min(self.age / self.seconds, 1))
end

return BurnAway
```

== Python

`burn_away.py`:

```python
from neolove import Entity, Inspector, component, core


@component
class BurnAway:
    entity: Entity  # supplied by NeoLOVE
    seconds = Inspector(2.0)

    def awake(self) -> None:
        self.age = 0.0

    def update(self, dt: float) -> None:
        self.age += dt
        mesh = self.entity.getComponent(core.MeshRenderer3D)
        mesh.shader.setUniform1f("Amount", min(self.age / self.seconds, 1.0))
```

== C#

`BurnAway.cs`:

```csharp
using System;
using NeoLOVE;

public class BurnAway : ScriptComponent
{
    public BurnAway(GameContext game) : base(game) { }

    [Inspector] public double Seconds => Field(2.0);

    private double age;

    protected override void OnUpdate(double dt)
    {
        age += dt;
        var mesh = Entity.GetComponent(Game.Core.MeshRenderer3D)!;
        mesh.Shader!.SetUniform1F("Amount", Math.Min(age / Seconds, 1.0));
    }
}
```

== JavaScript

`burn_away.js`:

```javascript
module.exports = neolove.component({
    seconds: Inspector(2),

    awake() {
        this.age = 0;
    },

    update(dt) {
        this.age += dt;
        const mesh = this.entity.getComponent(core.MeshRenderer3D);
        mesh.shader.setUniform1f("Amount", Math.min(this.age / this.seconds, 1));
    },
});
```

== TypeScript

`burn_away.ts`:

```typescript
export default neolove.component({
    seconds: Inspector(2),
    age: 0,

    update(dt: number) {
        this.age += dt;
        const mesh = this.entity.getComponent(core.MeshRenderer3D)!;
        mesh.shader!.setUniform1f("Amount", Math.min(this.age / this.seconds, 1));
    },
});
```

== Rust

`native/src/burn_away.rs`:

```rust
use neolove::Component;
use neolove::api::*;

pub fn component(script: &mut Component) {
    script.field("seconds", 2.0);
    script.on_update(|entity, state, dt| {
        let age = state.get("age")?.as_f64() + dt;
        state.set("age", age)?;
        let amount = (age / state.get("seconds")?.as_f64()).min(1.0);
        let mesh = entity.get_component(&core()?.mesh_renderer_3d()?)?.unwrap();
        mesh.shader()?.unwrap().set_uniform_1f("Amount", amount)
    });
}
```

== C

`native/src/burn_away.c`:

```c
#include "neolove_api.h"

NEO_TYPED_UPDATE(update) {
    NeoValue stored = neo_get(state.raw, "age"); /* nil the first time */
    double age = neo_is_nil(stored) ? dt : neo_to_number(stored) + dt;
    neo_set(state.raw, "age", neo_number(age));
    double amount = age / neo_api_component_field_number(state, "seconds");
    NeoApiMeshRenderer3D mesh = neo_api_mesh_renderer_3d_from_value(
        neo_api_entity_get_component(entity, neo_string("MeshRenderer3D")).raw);
    NeoApiShaderHandle shader = neo_api_mesh_renderer_3d_get_shader(mesh);
    neo_api_shader_handle_set_uniform_1f(shader, "Amount", amount < 1 ? amount : 1);
}

NEO_COMPONENT(burn_away) {
    neo_api_define_number_field("seconds", 2);
    neo_module_function("update", update, NULL);
}
```

== C++

`native/src/burn_away.cpp`:

```cpp
#include <algorithm>
#include "neolove_api.hpp"
using namespace neo::api;

NEO_COMPONENT(burn_away) {
    neo::field("seconds", 2.0);
    on_update([](Entity entity, ComponentInstance state, double dt) {
        double age = state["age"].number() + dt;
        state.set("age", age);
        double amount = std::min(age / state["seconds"].number(), 1.0);
        auto mesh = entity.get_component(core().mesh_renderer_3d());
        mesh->shader()->set_uniform_1f("Amount", amount);
    });
}
```
:::

A shader made in code, with `shaders.loadFragment("shaders/dissolve.frag")`, is one
object. Meshes that share it share its values. Load it once per mesh to give each
its own.

## The same shader in 2D

Images, rectangles, circles and triangles have a `shader` too, and take the same files. A 2D
drawing is a flat surface that faces the viewer: `world_position` is its position in
pixels, and `world_normal` and `view_direction` are both `(0, 0, 1)`. So an edge glow
finds no edge there. Use `uv` to find the border of a picture.

## When it doesn't work

- **A message appears and the mesh isn't drawn.** The shader has a mistake. The message
  names the line. `1` in place of `1.0` and a missing semicolon are the usual ones.
- **The mesh is black.** `color` includes light. Add a light, or use `base_color`.
- **A setting is missing in the Inspector.** Give every uniform a line of its own. A
  shader with a mistake shows none until it is fixed.
- **Colours look wrong.** Values above `1.0` are cut off. Divide, or use `clamp`.
- **It works on the desktop and not on the web.** Stay within GLSL ES 1.00: loops need a
  fixed number of rounds, and there are no bit operations.

To find out what a value is, draw it:
`gl_FragColor = vec4(vec3(edge), 1.0);` shows `edge` from black to white, and
`gl_FragColor = vec4(world_normal * 0.5 + 0.5, 1.0);` shows directions as colours.

## What shaders can't do yet

- They can't move the corners of a mesh. Only the pixel stage can be written.
- The light in `color` is worked out at the corners of each triangle and blended
  between them. Meshes with your own shader cast shadows, but don't receive
  them, and fog and reflections aren't added. The built-in looks do all of this
  for every pixel.
- A shader has room for 16 number or vector uniforms and 4 textures besides `Texture`.

## Related pages

- [Shader API](shaders.md): every function and every input
- [Meshes with your own shader](rendering-3d.md#custom-3d-material-shaders)
- [MeshRenderer3D](component-meshrenderer3d.md)
- [Post-processing](post-processing.md): effects for the whole picture

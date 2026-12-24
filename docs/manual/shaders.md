<!-- page: shaders | Shader API -->
# Shader API

Global: `shaders`

New to shaders? Start with the tutorial, [Write your own shader](recipe-shaders.md).

**Shared API contract (Luau type notation):**

```luau
export type ShaderLoadOptions = {
    uniforms: { string }?,
    images: { string }?,
    textures: { string }?,
    pipelines: { string }?,
    [string]: any,
}

export type ShadersModule = {
    DEFAULT_VERTEX_SHADER: string,
    load: (vertexPath: string, fragmentPath: string, options: ShaderLoadOptions?) -> ShaderHandle,
    loadFragment: (fragmentPath: string, options: ShaderLoadOptions?) -> ShaderHandle,
    load3DFragment: (fragmentPath: string, options: ShaderLoadOptions?) -> ShaderHandle,
    fromSource: (vertexSource: string, fragmentSource: string, options: ShaderLoadOptions?) -> ShaderHandle,
    fromFragmentSource: (fragmentSource: string, options: ShaderLoadOptions?) -> ShaderHandle,
    from3DFragmentSource: (fragmentSource: string, options: ShaderLoadOptions?) -> ShaderHandle,
    supports3D: () -> boolean,
    supports3DShaders: () -> boolean,
}

export type ShaderHandle = {
    setUniform1f: (self: ShaderHandle, name: string, x: number) -> (),
    setUniform2f: (self: ShaderHandle, name: string, x: number, y: number) -> (),
    setUniform3f: (self: ShaderHandle, name: string, x: number, y: number, z: number) -> (),
    setUniform4f: (self: ShaderHandle, name: string, x: number, y: number, z: number, w: number) -> (),
    setUniformColor: (self: ShaderHandle, name: string, color: Color4Value) -> (),
    setTexture: (self: ShaderHandle, name: string, image: ImageHandle) -> (),
}
```

| Function | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `shaders.load(vertexPath, fragmentPath, options?)` | Two project resource paths and optional compatibility options. | `ShaderHandle`. | Reads both sources immediately. The current renderer retains the vertex source for compatibility but uses its fixed projected-vertex stage; use a fragment constructor for portable 2D/3D shaders. Missing/escaping paths and UTF-8/I/O failures raise immediately. |
| `shaders.loadFragment(fragmentPath, options?)` | Fragment path and optional options. | `ShaderHandle`. | Reads the fragment and pairs it with `DEFAULT_VERTEX_SHADER`. Backend compilation is lazy at the first draw. |
| `shaders.load3DFragment(fragmentPath, options?)` | Fragment path and optional options. | `ShaderHandle`. | Explicit 3D-material alias of `loadFragment`; assign the result to `MeshRenderer3D.shader`. The same handle can also be used by a 2D drawable. |
| `shaders.fromSource(vertexSource, fragmentSource, options?)` | Complete GLSL source strings and optional options. | `ShaderHandle`. | Stores both strings without filesystem resolution. The fixed projected-vertex limitation above still applies. |
| `shaders.fromFragmentSource(fragmentSource, options?)` | Fragment GLSL and optional options. | `ShaderHandle`. | In-memory counterpart of `loadFragment`. |
| `shaders.from3DFragmentSource(fragmentSource, options?)` | Fragment GLSL and optional options. | `ShaderHandle`. | Explicit 3D-material alias of `fromFragmentSource`. |
| `shaders.supports3D()` / `supports3DShaders()` | None. | `boolean`. | Reports fragment-stage support on all builds. Web exports require working WebGL for custom mesh fragments. |

Shader handles are lightweight source/uniform objects. File reads happen in
the `load...` call, while GLSL parsing, compilation, linking, and pipeline-cache
creation happen lazily when a compatible renderer first draws the handle.
Consequently, syntax and driver errors are reported by that draw rather than by
the constructor. Software drawables reuse compiled shader instructions.
Vulkan and WebGL reuse native pipelines and programs.

The current runtime accepts `options` for compatibility but does not require
its `uniforms`, `images`/`textures`, or `pipelines` lists to create uniform
slots. Unknown option keys are ignored. `DEFAULT_VERTEX_SHADER` is a readable
string containing the projected-vertex contract; assigning a new value does
not rewrite existing handles or the renderer's fixed vertex stage.

Float/vector uniform storage is bounded to 16 distinct names and extra texture
storage to 4 distinct names. Replacing an existing name does not consume a new
slot. `setUniformColor` converts `Color4` byte channels to normalized floats.
`setTexture` requires a live uploaded image.

| Handle method | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `shader:setUniform1f(name, x)` | Uniform name and one number. | `()` | Stores/replaces one float value. An absent/optimized-out shader uniform is backend-dependent; exceeding 16 distinct float-uniform names raises. Non-finite values can produce shader-defined output. |
| `shader:setUniform2f(name, x, y)` | Name and two numbers. | `()` | Stores a two-component float vector under the name, replacing another float arity for that name. |
| `shader:setUniform3f(name, x, y, z)` | Name and three numbers. | `()` | Same rules, three components. |
| `shader:setUniform4f(name, x, y, z, w)` | Name and four numbers. | `()` | Same rules, four components. |
| `shader:setUniformColor(name, color)` | Name and `Color4Value`. | `()` | Converts byte channels to `0..1` floats and stores a four-component uniform. Invalid/missing color channels raise. |
| `shader:setTexture(name, image)` | Sampler name and live `ImageHandle`. | `()` | Stores/replaces one extra texture binding. The image is uploaded as needed by rendering; unloaded images raise. More than four distinct names raises. Extra named samplers use linear filtering on Vulkan, WebGL, and software. `Texture` comes from the drawable's image or the mesh's texture. An unbound sampler reads opaque white. |

## Portable fragment contract

NeoLOVE supplies these to every fragment shader. Use them without declaring them:

| Name | Type | Meaning on a mesh | Meaning in 2D |
| --- | --- | --- | --- |
| `uv` | `vec2` | Texture coordinates, perspective-correct | Texture coordinates |
| `color` | `vec4` | Tint, material and vertex color, with light | The drawing's color |
| `base_color` | `vec4` | Tint and material color, without light or texture | Same as `color` |
| `world_position` | `vec3` | Position in the world, in world units | Position in pixels; `z` is 0 |
| `world_normal` | `vec3` | Direction the surface faces, towards the camera's side; length 1 | `(0, 0, 1)` |
| `view_direction` | `vec3` | Direction from the surface to the camera; length 1 | `(0, 0, 1)` |
| `time` | `float` | Seconds of game time | The same |

A shader that declares one of these names itself, as a uniform, a variable or a
function, gets its own. The base sampler `Texture` is filled in automatically.
`gl_FragCoord.z` is available for screen and depth effects. Its numeric mapping is
backend-specific.

## Uniforms and the Inspector

Declare each `float`, `vec2`, `vec3`, `vec4` or extra `sampler2D` in a uniform
statement of its own. A number or vector may have a starting value, written
with plain numbers:

```glsl
uniform float Speed = 1.0; // 0 to 5
uniform vec2 Offset = vec2(0.5, 0.0);
uniform vec4 GlowColor = vec4(0.2, 0.9, 1.0, 1.0);
uniform sampler2D Noise;
```

A uniform without a starting value is zero until a script sets it.
For the shader of a [MeshRenderer3D](component-meshrenderer3d.md), the Inspector shows
every uniform:

- A comment such as `// 0 to 5` on the same line gives the field a slider with that range.
- A `vec3` or `vec4` with "color", "colour" or "tint" in its name gets a colour picker.
- An extra `sampler2D` gets an image field.

Values are saved with the scene, separately for each mesh. A value nobody has changed follows
the file when its starting value changes while the scene is open.

Write to `gl_FragColor` from `void main()`, and sample 2D images with
`texture2D` or `texture`. Keep portable shader code within the GLSL ES 1.00
language and built-in functions. The CPU renderer uses pixel-center coverage
and supports ordinary functions, matrices, fixed-size arrays, loops, and
`discard`. Derivatives and GPU-specific extensions require a compatible GPU
backend. The software renderer reports unsupported operations and caps loops
at 4,096 iterations per fragment.

```glsl
#version 450

uniform sampler2D Texture;
uniform vec4 Tint;
uniform float Pulse;

void main() {
    vec4 base = texture2D(Texture, uv) * color;
    float rim = smoothstep(0.15, 0.85, 1.0 - gl_FragCoord.z);
    gl_FragColor = vec4(base.rgb * Tint.rgb * (1.0 + rim * Pulse), base.a * Tint.a);
}
```

::: tabs
== Luau
```luau
local tintShader = shaders.loadFragment("shaders/tint.frag")
tintShader:setUniformColor("Tint", Color4(255, 120, 160))
tintShader:setUniform1f("Strength", 0.75)

local sprite = ecs.newEntity("Tinted", ecs.root, 100, 100)
local image = sprite:AddComponent(core.Sprite2D)
image.image = assets.loadImage("assets/character.png")
image.shader = tintShader
```

== Python
```python
import math
import neolove as neo
from neolove import *

tintShader = shaders.loadFragment("shaders/tint.frag")
tintShader.setUniformColor("Tint", Color4(255, 120, 160))
tintShader.setUniform1f("Strength", 0.75)
sprite = ecs.newEntity("Tinted", ecs.root, 100, 100)
image = sprite.AddComponent(core.Sprite2D)
image.image = assets.loadImage("assets/character.png")
image.shader = tintShader
```

== C#
```csharp
dynamic tintShader = shaders.loadFragment("shaders/tint.frag");
tintShader.setUniformColor("Tint", Color4(255, 120, 160));
tintShader.setUniform1f("Strength", 0.75);
dynamic sprite = ecs.newEntity("Tinted", ecs.root, 100, 100);
dynamic image = sprite.AddComponent(core.Sprite2D);
image.image = assets.loadImage("assets/character.png");
image.shader = tintShader;
```

== JavaScript
```javascript
let tintShader = shaders.loadFragment("shaders/tint.frag");
tintShader.setUniformColor("Tint", Color4(255, 120, 160));
tintShader.setUniform1f("Strength", 0.75);
let sprite = ecs.newEntity("Tinted", ecs.root, 100, 100);
let image = sprite.AddComponent(core.Sprite2D);
image.image = assets.loadImage("assets/character.png");
image.shader = tintShader;
```

== TypeScript
```typescript
let tintShader = shaders.loadFragment("shaders/tint.frag");
tintShader.setUniformColor("Tint", Color4(255, 120, 160));
tintShader.setUniform1f("Strength", 0.75);
let sprite = ecs.newEntity("Tinted", ecs.root, 100, 100);
let image = sprite.AddComponent(core.Sprite2D);
image.image = assets.loadImage("assets/character.png");
image.shader = tintShader;
```
:::

Custom 2D fragment shaders apply to rectangles, triangles, circles, and
images in software and Vulkan. Web exports use WebGL when available and fall
back to the same CPU renderer for 2D. Custom `MeshRenderer3D` shaders use the portable fragment interpreter on native software builds, Vulkan on accelerated builds and WebGL on the web.

## Post-processing in 2D and 3D

Effects for the whole picture, such as bloom, colour grading and depth of field,
need no shader of your own. See [Post-processing](post-processing.md) for the list.
The [2D sample](../../examples/bloom-2d) pairs bloom with vignette. The
[3D gallery](../../examples/shader-gallery) uses soft bloom with directional
shadows. Press **B** while either is running to compare.

<!-- page: gpu | GPU programs -->
# GPU programs

Global: `gpu`

A graphics card does thousands of calculations at the same time. The `gpu` module
hands it calculations of your own: large simulations, crowds, noise, image
processing, anything that does the same thing to a lot of numbers.

Programs are **compute shaders** written in GLSL. They run on NVIDIA, AMD and Intel
cards alike, and on Macs through MoltenVK. For CUDA itself, see [CUDA](#cuda).

**Shared API contract (Luau type notation):**

```luau
export type GpuModule = {
    isAvailable: () -> boolean,
    deviceName: () -> string?,
    load: (path: string) -> GpuProgram,
    fromSource: (source: string) -> GpuProgram,
    newBuffer: (values: { number } | number, kind: ("float" | "int" | "uint")?) -> GpuBuffer,
}

export type GpuProgram = {
    run: (self: GpuProgram, inputs: { [string]: any }, x: number, y: number?, z: number?) -> (),
}

export type GpuBuffer = {
    count: (self: GpuBuffer) -> number,
    write: (self: GpuBuffer, values: { number }, first: number?) -> (),
    read: (self: GpuBuffer, first: number?, count: number?) -> { number },
    isReady: (self: GpuBuffer) -> boolean,
    copyToImage: (self: GpuBuffer, image: ImageHandle) -> (),
    unload: (self: GpuBuffer) -> (),
}
```

## A first program

Save this as `gpu/waves.comp` in the project. It works out the height of a wave at many
places:

```glsl
uniform float Time;
uniform float Spacing;
buffer Heights { float heights[]; };

void main() {
    uint i = gl_GlobalInvocationID.x;
    heights[i] = sin(float(i) * Spacing + Time);
}
```

- `main` runs once for every item of work. `gl_GlobalInvocationID.x` is the number of the
  item, starting at 0.
- A `buffer` is a list of numbers that the program can read and write. It has a name for
  your game (`Heights`) and one for the program (`heights`).
- A `uniform` is a single value that is the same for every item.

Then run it from the game:

::: tabs
== Luau

```luau
if gpu.isAvailable() then
    local waves = gpu.load("gpu/waves.comp")
    local heights = gpu.newBuffer(100000) -- room for 100,000 numbers
    waves:run({ Heights = heights, Time = 0, Spacing = 0.01 }, 100000)
    print(heights:read(101, 1)[1]) -- 0.84147...
end
```

== Python

```python
from neolove import gpu

if gpu.isAvailable():
    waves = gpu.load("gpu/waves.comp")
    heights = gpu.newBuffer(100000)  # room for 100,000 numbers
    waves.run({"Heights": heights, "Time": 0, "Spacing": 0.01}, 100000)
    print(heights.read(101, 1)[1])  # 0.84147...
```

== C#

```csharp
if (game.Gpu.IsAvailable())
{
    var waves = game.Gpu.Load("gpu/waves.comp");
    var heights = game.Gpu.NewBuffer(100000); // room for 100,000 numbers
    waves.Run(new { Heights = heights, Time = 0.0, Spacing = 0.01 }, 100000);
    game.Print(heights.Read(101, 1)[0]); // 0.84147...
}
```

== JavaScript

```javascript
if (gpu.isAvailable()) {
    const waves = gpu.load("gpu/waves.comp");
    const heights = gpu.newBuffer(100000); // room for 100,000 numbers
    waves.run({ Heights: heights, Time: 0, Spacing: 0.01 }, 100000);
    console.log(heights.read(101, 1)[1]); // 0.84147...
}
```

== TypeScript

```typescript
if (gpu.isAvailable()) {
    const waves = gpu.load("gpu/waves.comp");
    const heights = gpu.newBuffer(100000); // room for 100,000 numbers
    waves.run({ Heights: heights, Time: 0, Spacing: 0.01 }, 100000);
    console.log(heights.read(101, 1)[1]); // 0.84147...
}
```

== Rust

```rust
use neolove::Value;
use neolove::api::*;

pub fn start() -> neolove::Result<()> {
    let gpu = gpu()?;
    if gpu.is_available()? {
        let waves = gpu.load("gpu/waves.comp")?;
        let heights = gpu.new_buffer(100000.0, None)?; // room for 100,000 numbers
        let inputs = Value::Record(vec![
            ("Heights".into(), Value::from(&heights)),
            ("Time".into(), 0.0.into()),
            ("Spacing".into(), 0.01.into()),
        ]);
        waves.run(inputs, 100000.0, None, None)?;
        let value = heights.read(Some(101.0), Some(1.0))?[0];
        neolove::print(&value.to_string()); // 0.84147...
    }
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiGpuModule gpu = neo_api_gpu();
    if (!neo_api_gpu_module_is_available(gpu)) return;
    NeoApiOptionalNumber none = {0};
    NeoApiGpuProgram waves = neo_api_gpu_module_load(gpu, "gpu/waves.comp");
    /* Room for 100,000 numbers. */
    NeoApiGpuBuffer heights = neo_api_gpu_module_new_buffer(gpu, neo_int(100000), "float");
    NeoValue inputs[] = {
        neo_string("Heights"), neo_api_gpu_buffer_to_value(heights),
        neo_string("Time"), neo_number(0),
        neo_string("Spacing"), neo_number(0.01),
    };
    neo_api_gpu_program_run(waves, neo_record(inputs, 3), 100000, none, none);
    NeoApiNumberList values = neo_api_gpu_buffer_read(heights, none, none);
    char text[32];
    snprintf(text, sizeof text, "%f", neo_api_number_list_at(values, 100));
    neo_print(text); /* 0.841471 */
}
```

== C++

```cpp
#include "neolove_api.hpp"

extern "C" void game_start(void *) {
    auto gpu = neo::api::gpu();
    if (!gpu.is_available()) return;
    auto waves = gpu.load("gpu/waves.comp");
    auto heights = gpu.new_buffer(100000); // room for 100,000 numbers
    waves.run(neo::Value::record({{"Heights", heights}, {"Time", 0.0}, {"Spacing", 0.01}}), 100000);
    neo::print(std::to_string(heights.read(101, 1)[0])); // 0.841471
}
```
:::

## Functions

| Function | Returns | What it does |
| --- | --- | --- |
| `gpu.isAvailable()` | boolean | Whether programs can run on this device. Every other function raises an error when they can't, apart from `deviceName`. |
| `gpu.deviceName()` | string or nil | The name of the graphics card in use. With several, it is the fastest kind. |
| `gpu.load(path)` | `GpuProgram` | Compiles a program from a file of the project. A mistake raises an error with its line. |
| `gpu.fromSource(source)` | `GpuProgram` | The same from text. |
| `gpu.newBuffer(values, kind?)` | `GpuBuffer` | A buffer with a list of numbers, or with that many zeros when `values` is a number. |

The first call starts the graphics card for calculations, which can take a fraction of a second.

### Buffers

Positions start at 1 in every language, as elsewhere in the engine's API. Inside the program
they start at 0. The list that `read` returns starts at 1 in Luau, Python, JavaScript and
TypeScript, and at 0 in C#, Rust, C and C++.

| Method | What it does |
| --- | --- |
| `count()` | How many numbers the buffer holds. This never changes. |
| `write(values, first?)` | Replaces numbers from position `first` on. Without `first`, from the start. |
| `read(first?, count?)` | Waits for all the runs so far, then returns numbers as a list. Without arguments, all of them. |
| `isReady()` | Whether `read` would return without waiting. |
| `copyToImage(image)` | Fills an image with a `"uint"` buffer. See [Draw the result](#draw-the-result). |
| `unload()` | Frees the memory at once. Otherwise that happens when nothing uses the buffer any more. |

`kind` is how the numbers are stored, 4 bytes each:

| Kind | In the program | Numbers |
| --- | --- | --- |
| `"float"` | `float`, `vec2`, `vec4` | Any, with about 7 digits |
| `"int"` | `int`, `ivec2`, `ivec4` | Whole, from -2147483648 to 2147483647 |
| `"uint"` | `uint`, `uvec2`, `uvec4` | Whole, from 0 to 4294967295 |

A buffer of `vec4` takes four numbers of the list for each item. A `vec3` takes four as well, the last
one unused, so prefer `vec4` or single numbers.

### Running

`program:run(inputs, x, y?, z?)` takes a table with a value for every buffer and uniform of the program,
by name, and how much work there is. With `y`, `main` runs for every pair of `gl_GlobalInvocationID.x` and `.y`,
and with `z` for every triple.

`run` returns at once, and the card works while the game goes on. Runs happen in order, and
each one sees what the ones before it wrote. Only `read` and `copyToImage` wait. To keep a slow
calculation from holding up a frame, start it, then read when `isReady()` is true.

## Writing programs

NeoLOVE adds what compute shaders usually need around them, so leave out `#version` and bindings:

- **Buffers:** `buffer Name { type items[]; };`, up to 16. Add `readonly` in front for one
  that is only read. An index outside of the buffer reads 0 and writes nothing.
- **Uniforms:** one `float`, `int`, `uint`, `bool` or vector per statement, up to 32. Pass vectors
  as lists: `Wind = {1, 0, 2}`.
- **Group size:** cards work in groups: 64 items, 8 × 8 with `y`, or 4 × 4 × 4 with `z`. Write
  `layout(local_size_x = 256) in;` for another size.
- **Shared memory:** `shared` variables and `barrier()` work inside a group. In a program
  with `barrier()`, `main` also runs for the items that fill up the last group, so
  compare the item with the count yourself.

Items of one run can happen in any order. Don't let one item read what another one writes in the
same run: read from one buffer, write to another, and swap them for the next run.

Atomic operations, images and textures inside a program, and 64-bit numbers aren't available.

## Draw the result

Give every pixel one number in a `"uint"` buffer, with 8 bits each for red, green, blue
and alpha. This one is `gpu/gradient.comp`:

```glsl
uniform uvec2 Size;
uniform float Time;
buffer Pixels { uint pixels[]; };

void main() {
    uvec2 at = gl_GlobalInvocationID.xy;
    vec2 place = vec2(at) / vec2(Size);
    vec3 color = 0.5 + 0.5 * cos(Time + place.xyx * 6.0 + vec3(0.0, 2.0, 4.0));
    uvec3 parts = uvec3(color * 255.0);
    pixels[at.y * Size.x + at.x] = parts.r | parts.g << 8 | parts.b << 16 | 255u << 24;
}
```

Run it with the width and height of an image made with `assets.newImage`, as
`run({ Pixels = pixels, Size = {256, 256}, Time = 0 }, 256, 256)`, and call
`pixels:copyToImage(image)`. For effects on a mesh or picture, a
[fragment shader](recipe-shaders.md) is simpler and faster.

## When it is worth it

Moving numbers between the game and the card costs time, more so in Python, C#, JavaScript and TypeScript, where
they pass through another program. A calculation gains the most when it
is long, when the numbers stay on the card from run to run, and when only a small part is read
back. For a few hundred numbers, plain code is faster.

## CUDA

CUDA runs only on NVIDIA cards, so the engine doesn't build on it. A game can still use it:
write that part in C or C++ under `native/`, build your CUDA code into a library with
NVIDIA's `nvcc`, and name the library in `native/link_flags.txt`. See
[Native code](native-code.md). Players then need an NVIDIA card. This route has not been tested
with the engine.

## Where it works

Desktop games on Windows, Linux and macOS, with a Vulkan driver (MoltenVK on a Mac). It works without a
window too, and also when the game itself is drawn on the CPU. On the web, on
Android and on iOS, `gpu.isAvailable()` is false, so plan for another way there.

## Related pages

- [Write your own shader](recipe-shaders.md)
- [Shader API](shaders.md)
- [Native code](native-code.md)

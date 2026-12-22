# WebAssembly shader loading performance

The web renderer submits the visible WebGL shader links before waiting for the first program it needs to draw. It checks the linked program once and reads shader compiler logs if linking fails. The 2D software fallback still handles failed WebGL programs.

Shader loads with identical fragment source share parsed layouts and compiled representations within a runtime. Each handle keeps its own uniform values and textures. File loads read the current contents, so editing a shader produces a new program while existing handles retain their original source. The web renderer also reuses 2D shader vertex storage, and sets sampler units once per linked program.

## Measurements

Each workload renders 60 half-resolution shader tiles in a 960 × 540 WebAssembly export. The texture workload runs a five-tap sharpening shader over a magnified image. The compilation workload uses 60 distinct fragment sources with a small loop. Both builds use the same scene data and Chromium 149, with shader disk caching disabled. Each build ran three times in interleaved order on a Ryzen 5 7500F. The GPU configuration uses ANGLE Vulkan on an NVIDIA RTX 4060 Ti. The software configuration uses SwiftShader.

The first-use measurement sums engine callbacks from pressing the benchmark key to submission of the first shaded frame. It includes Luau setup, CPU work in the browser and engine, and synchronous waits for the driver. The steady-state result is the median callback time of the next 30 frames. The table reports the median of the three runs for each metric.

| Backend and workload | First use before | First use after | Change | Warm frame before | Warm frame after |
| --- | ---: | ---: | ---: | ---: | ---: |
| RTX 4060 Ti, sharpening shader loaded 60 times | 24.0 ms | 19.6 ms | −18% | 2.00 ms | 2.05 ms |
| RTX 4060 Ti, 60 distinct shaders | 288.3 ms | 81.6 ms | −72% | 1.60 ms | 1.80 ms |
| SwiftShader, sharpening shader loaded 60 times | 25.1 ms | 20.5 ms | −18% | 1.95 ms | 1.95 ms |
| SwiftShader, 60 distinct shaders | 309.2 ms | 323.7 ms | +5% | 1.75 ms | 1.65 ms |

The timed Luau phase includes shader creation and uniform setup. For 60 loads of the same file, it went from 2.1 ms to 1.9 ms on both backends. For 60 distinct inline sources, it went from 0.9 ms to 1.4 ms on the GPU trials and from 0.7 ms to 1.2 ms on the SwiftShader trials.

The export grew by 4,190 bytes of WebAssembly and 348 bytes of JavaScript before compression.

The 60-program case submitted one link before the first status check in the baseline and all 60 before the first status check after the change. Separate compile-status queries fell from 61 to zero. The output frame hashes matched within each backend. A forced WebGL compile failure also produced compiler diagnostics and a rendered software fallback.

## Reproducing the tests

Export the fixture using each build of the engine and save the two exported directories.

```sh
neolove build tools/benchmarks/shaders-web --webasm
```

With Playwright and its Chromium browser installed, pass the exported directories to the runner. Add repeated directory arguments for multiple trials.

```sh
node tools/benchmarks/shaders-web/measure.cjs /path/to/before/webasm /path/to/after/webasm
node tools/benchmarks/shaders-web/measure.cjs --software /path/to/before/webasm /path/to/after/webasm
```

The runner reports Lua handle creation and uniform setup, first-use callback time, steady-state callback time, WebGL call counts, and frame hashes. The benchmark measures a sharpening workload built with NeoLOVE's portable fragment API. AMD FidelityFX FSR was outside this fixture.

# 2D and WebAssembly performance

The software renderer now blends integral rectangles over clipped pixel spans. Triangles classify fully covered and empty pixels from the extrema of their edge equations, then sample edge pixels at the selected quality. With antialiasing off, triangles and circles use the pixel center directly. Keyboard and mouse button flags cross the WebAssembly bridge in one call per rendered frame, down from 207 calls. Held buttons reuse their Rust strings.

## WebAssembly in Chromium

The benchmark uses a regular release WebAssembly export at 960 × 540. Chromium 149 ran headless with GPU acceleration disabled on a Ryzen 5 7500F. Each run warms up for 40 frames and samples 100 engine callbacks. The table reports the median of three interleaved runs per build. Idle uses the mean callback time because the individual measurements approach the browser timer resolution. The callback includes the Luau update, render submission, and synchronous Canvas calls. Browser display and compositor latency are outside the timed interval.

| Workload | Before (ms) | After (ms) | Change | Before p95 (ms) | After p95 (ms) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Idle with no shapes, mean | 0.073 | 0.028 | −62% | 0.20 | 0.10 |
| 250 software triangles | 14.80 | 7.60 | −49% | 18.30 | 11.00 |
| 230 translucent software rectangles | 18.30 | 8.70 | −52% | 21.80 | 12.30 |
| 1,000 Canvas rectangles | 5.80 | 5.90 | +2% | 6.80 | 6.40 |
| 250 software circles | 14.30 | 14.20 | −1% | 17.80 | 17.60 |

Every workload produced the same PNG hash before and after. The runner also checks held keys, releases, and press and release events between rendered frames.

| Runtime artifact | Before | After | Difference |
| --- | ---: | ---: | ---: |
| Raw WebAssembly | 5,810,950 B | 5,813,868 B | +2,918 B |
| WebAssembly with gzip -9 | 2,127,227 B | 2,127,339 B | +112 B |
| JavaScript loader and bridge | 141,260 B | 141,235 B | −25 B |

## Native software rasterizer

These timings isolate the renderer functions using the same Rust source before and after the changes, compiled with Rust 1.93.1, optimization level 3, fat LTO, and one codegen unit. Each frame draws 250 translucent shapes into a clipped 960 × 540 framebuffer. Frame clearing is outside the timed interval. Each run warms up for 25 frames and samples 100 frames. The table reports the median of three interleaved runs per build, pinned to a single CPU on the same Ryzen 5 7500F. Every workload produced matching framebuffer hashes.

| Workload | Before (ms) | After (ms) | Change | Before p95 (ms) | After p95 (ms) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Rectangles, antialiasing off | 5.416 | 0.696 | −87% | 7.88 | 0.76 |
| Triangles, antialiasing off | 2.687 | 1.270 | −53% | 3.43 | 1.40 |
| Triangles, standard | 2.937 | 1.783 | −39% | 3.13 | 1.94 |
| Triangles, high | 3.454 | 2.107 | −39% | 5.43 | 2.42 |
| Triangles, ultra | 4.432 | 2.680 | −40% | 5.97 | 2.87 |
| Circles, antialiasing off | 2.020 | 1.357 | −33% | 2.39 | 1.50 |
| Circles, high | 2.738 | 2.153 | −21% | 2.94 | 2.68 |

## Running the benchmarks

Export the fixture with each engine version. Copy each export to a separate directory before overwriting it with the next build.

```sh
neolove build tools/benchmarks/2d-web --webasm
```

With Playwright and its Chromium browser installed, run the measurement script with the exported `dist/webasm` directories. Repeat arguments to measure multiple passes in one browser session.

```sh
node tools/benchmarks/2d-web/measure.cjs /path/to/before/webasm /path/to/after/webasm
```

The engine also includes an ignored native diagnostic with the same shape workloads.

```sh
cargo test --locked --release --bin neolove benchmark_software_shapes -- --ignored --nocapture
```

The baseline was the working copy before these changes. Existing engine features in that working copy were included in both builds.

## Build settings

Web exports are compiled for size (`opt-level = "z"`). On 2026-12-22, building
the engine with `opt-level` 2 or 3 was tried, with and without `simd128`, and
with only NeoLOVE's own code or everything at that level. All of these builds
stopped on their first frame in Chromium, so the setting was left alone. The
cause is not known.

The stack is 1 MB. With Emscripten's default of 64 KB, a script that recursed
about 80 levels deep through `pcall` and `string.gsub` overwrote other memory and
stopped the game. Now Luau reports "C stack overflow" to the script instead.

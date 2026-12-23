# 2D and WebAssembly performance

How NeoLOVE draws 2D in web exports and in the software renderer, and how fast that is.

- **One call per frame.** A frame's rectangles, sprites and text become one list of numbers, which JavaScript draws in a single call. If the list is the same as the previous frame's, nothing is drawn.
- **Reuse.** Images, laid out text and shapes drawn in software stay in the browser until they change.
- **Rows.** The software renderer finds where a shape starts and ends in each row of pixels and blends the row in one go. The browser uses it for shapes that Canvas would draw differently. With antialiasing off, that is everything except opaque rectangles and sprites.
- **Lights.** The software light map is stretched and applied a row at a time.
- **Input.** Keyboard and mouse buttons cross to WebAssembly in one call per frame.

## WebAssembly in Chromium

Measured on 2026-12-24 at 960 × 540 with Chromium 149 on a Ryzen 5 7500F, running headless. Both builds are release exports with the same settings. "Before" is commit a3f66b9. Each number is the median of five runs that alternated between the builds. All frames were the same in both, by hash.

The benchmark calls the engine 100 times in a tight loop and reports the median time of a call, without the browser's own painting. GPU acceleration was off.

| Scene | Before (ms) | After (ms) | Change |
| --- | ---: | ---: | ---: |
| 250 triangles, antialiasing off | 6.05 | 0.30 | −95% |
| 230 translucent rectangles, antialiasing off | 8.40 | 0.20 | −98% |
| 250 circles, antialiasing off | 12.30 | 0.20 | −98% |
| 1,000 rectangles | 1.10 | 0.70 | −36% |
| 1,000 moving sprites, a quarter rotating | 1.70 | 1.50 | −12% |
| 150 moving labels, 15 with changing text | 1.70 | 1.50 | −12% |
| 1,000 moving rectangles | 1.10 | 1.00 | −9% |
| Small platform game | 0.50 | 0.40 | −20% |
| The game with four 2D lights | 26.20 | 7.30 | −72% |

The browser's timer has steps of 0.1 ms, so small differences are uncertain. The first four scenes stand still, and gain most from not being drawn again. With one of their shapes moving (three runs), they took:

| Scene with one moving shape | Before (ms) | After (ms) | Change |
| --- | ---: | ---: | ---: |
| 250 triangles | 6.00 | 2.30 | −62% |
| 230 translucent rectangles | 8.50 | 3.00 | −65% |
| 250 circles | 12.30 | 3.80 | −69% |
| 1,000 rectangles | 1.10 | 1.00 | −9% |

In a tight loop, the game with antialiasing off went from 36.7 to 0.6 ms. That overstates the gain, because the browser never gets a pause in which to finish its own work. Left to run at its own pace without a frame limit, the time from one frame to the next was:

| Scene | CPU before (ms) | CPU after (ms) | GPU before (ms) | GPU after (ms) |
| --- | ---: | ---: | ---: | ---: |
| 1,000 moving sprites | 4.7 | 4.4 | 1.8 | 1.7 |
| 150 moving labels | 2.0 | 1.8 | 1.8 | 1.7 |
| 1,000 moving rectangles | 1.4 | 1.3 | 1.2 | 1.1 |
| Small platform game | 0.9 | 0.9 | 0.6 | 0.5 |
| The game, antialiasing off | 12.9 | 0.9 | 3.6 | 0.6 |
| The game with four 2D lights | 26.6 | 7.6 | 31.6 | 8.4 |

With 2D lights the engine reads the whole canvas back every frame, and lights it on the CPU. That is still the most expensive thing a 2D web game can turn on.

| Runtime file | Before | After | Difference |
| --- | ---: | ---: | ---: |
| WebAssembly | 5,134,933 B | 5,160,437 B | +25,504 B |
| WebAssembly with gzip -9 | 1,869,073 B | 1,879,578 B | +10,505 B |
| JavaScript without the project's file list | 136,968 B | 135,980 B | −988 B |

## Native software renderer

These are the renderer's functions alone, in a release build pinned to one CPU core, on the same machine and commits. The numbers are medians of five alternating runs. Shapes are 250 translucent ones at 960 × 540, with matching framebuffer hashes. Sprites are 100 round ones of 64 × 64 pixels, drawn at that size or at 90.5 × 90.5.

| Workload | Before (ms) | After (ms) | Change |
| --- | ---: | ---: | ---: |
| Triangles, antialiasing off | 1.250 | 0.365 | −71% |
| Triangles, standard | 2.269 | 1.152 | −49% |
| Triangles, high | 2.689 | 1.505 | −44% |
| Triangles, ultra | 3.346 | 1.807 | −46% |
| Rectangles, antialiasing off | 0.667 | 0.414 | −38% |
| Circles, antialiasing off | 1.463 | 0.508 | −65% |
| Circles, high | 2.602 | 1.098 | −58% |
| Sprites, unscaled | 0.266 | 0.254 | −5% |
| Sprites, scaled, nearest | 3.972 | 0.788 | −80% |
| Sprites, scaled, linear | 20.669 | 11.857 | −43% |
| Sprites, scaled, smooth | 35.899 | 34.276 | −5% |
| Sprites, scaled and tinted, nearest | 7.692 | 1.968 | −74% |

## Running the benchmarks

Export the fixture with each engine version. Copy each export to a separate directory before overwriting it with the next build.

```sh
neolove build tools/benchmarks/2d-web --webasm
```

With Playwright and its Chromium browser installed, run the measurement script with the exported `dist/webasm` directories. Repeat arguments to measure multiple passes in one browser session, and pass `--gpu` for GPU acceleration.

```sh
node tools/benchmarks/2d-web/measure.cjs /path/to/before/webasm /path/to/after/webasm
```

Each line has the median and 95th percentile of the engine's time, the time including painting, and whether the frame matches the first build's.

The native benchmarks are tests that are ignored by default:

```sh
cargo test --locked --release --bin neolove benchmark_software_shapes -- --ignored --nocapture
cargo test --locked --release --bin neolove benchmark_sprite_pixels -- --ignored --nocapture
```

## Build settings

Web exports are compiled for size (`opt-level = "z"`). Builds with `opt-level` 2 or 3 used to crash on their first frame. Emscripten left `main` by throwing a JavaScript exception through it, which the compiler may assume never happens, and the game's state was freed while still in use. That is fixed, and `opt-level = 3` now draws the same frames:

| | `z` | `3` |
| --- | ---: | ---: |
| WebAssembly | 5,160,437 B | 7,285,262 B (+41%) |
| WebAssembly with gzip -9 | 1,879,578 B | 2,461,690 B (+31%) |
| 1,000 moving sprites | 1.50 ms | 1.10 ms |
| 150 moving labels | 1.50 ms | 1.30 ms |
| 1,000 moving rectangles | 1.00 ms | 0.70 ms |
| Small platform game | 0.40 ms | 0.30 ms |
| The game with four 2D lights | 7.30 ms | 5.60 ms |

The `3` build also compiled its C++ code and optimized the linked file at `-O2` instead of `-Oz`. The default is still `z`, because every player downloads the larger file.

The stack is 1 MB. With Emscripten's default of 64 KB, a script that recursed about 80 levels deep through `pcall` and `string.gsub` overwrote other memory and stopped the game. Now Luau reports "C stack overflow" to the script instead.

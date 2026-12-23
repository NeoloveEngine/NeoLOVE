# Runtime performance measurements

Measured on 2026-09-07 with an AMD Ryzen 5 7500F and Rust 1.93.1. The baseline for the changed runtime modules is commit `b1c8f65`. Existing unrelated workspace edits were retained.

Except for the [3D](#3d-frames), [2D](#2d-frames), [system](#system-frames) and [editor](#editor-frames) frames, these are CPU kernel benchmarks, not whole-game frame rates. Vulkan shader execution, GPU readback/upload, scene complexity, and platform differences can change their impact on a game.

## 3D frames

Measured on 2026-12-22 on the same CPU, with Vulkan at 1280×720. A frame is the script and engine update, recording the draw commands, and waiting for the GPU. Every part is an entity with its own `MeshRenderer3D`, and the sun casts shadows unless noted. Values are in milliseconds and medians of several runs, which can differ by a third with the state of the machine's memory. "Before" and "After" are built without LTO, so only the code differs. "Shipping build" is "After" with LTO, as in a release.

| Scene | Before | After | Speedup | Shipping build |
| --- | ---: | ---: | ---: | ---: |
| 2,500 parts | 73.9 | 3.8 | 19× | 2.9 |
| 2,500 parts, ambient occlusion | 213.4 | 5.4 | 39× | 4.4 |
| 2,500 moving parts | 71.6 | 4.6 | 16× | 3.5 |
| 2,500 mixed shapes and materials, ambient occlusion | 215.3 | 7.9 | 27× | 6.8 |
| 2,500 parts, each with its own material | not measured | 6.4 |  | 4.9 |
| 10,000 parts | 240.7 | 17.7 | 14× | 14.4 |
| 10,000 parts, no shadows | 230.4 | 14.0 | 16× | 12.5 |

- A component whose fields have not changed reuses last frame's draw command. Scripts write fields directly, so a small Luau function compares the fields of 32 components per call instead of the engine reading each one.
- Parts that differ only in transform, tint or material numbers share one draw.
- Ambient occlusion looks up nearby occluders in a hashed world grid on the GPU. It no longer gives every part its own draw. Large floors and walls now get contact shading over their whole surface.
- The shadow atlas is redrawn only when something in it changes.
- Luau is compiled to machine code on desktop, including your scripts. The web and Android builds interpret it.

```sh
cargo test --release --bin neolove benchmark_3d_frames -- --ignored --nocapture
```

Set `NEOLOVE_BENCH_CAPTURES` to a directory to save an image of every scene.

## 2D frames

Measured like the 3D scenes, on the same day.

| Scene | Before | After | Speedup | Shipping build |
| --- | ---: | ---: | ---: | ---: |
| 5,000 rectangles | 21.8 | 5.4 | 4.0× | 4.1 |
| 5,000 moving rectangles | 21.7 | 5.9 | 3.7× | 4.5 |
| 5,000 sprites | 28.1 | 5.9 | 4.8× | 4.7 |
| 5,000 moving sprites | 28.7 | 6.4 | 4.5× | 5.3 |
| 1,000 text components | 155.2 | 3.4 | 45× | 2.9 |
| 1,000 physics bodies | 20.7 | 5.6 | 3.7× | 4.0 |

- `Rect2D`, `Sprite2D` and `Image2D` reuse last frame's draw command while their fields are unchanged, compared 32 at a time like 3D parts.
- Physics reads and writes the fields of a body in one call each, and skips contact events for colliders that touch nothing.
- `Rigidbody2D` and `Collider2D` components have no per-frame update of their own any more.
- Text boxes, labels and buttons that look the same as last frame draw what they drew then.
- Lists of vertices are kept from frame to frame instead of allocated anew.
- Small texts share one texture, so 1,000 labels no longer need 1,000 draws. New texts are copied into it without waiting for the GPU.

The images of the rectangle, sprite, text and body scenes are identical to the ones before.

```sh
cargo test --release --bin neolove benchmark_2d_frames -- --ignored --nocapture
```

## System frames

Measured like the 3D scenes. Another program was using the GPU while "Before" was measured, so those times, and the speedups, are somewhat too high.

| Scene | Before | After | Speedup | Shipping build |
| --- | ---: | ---: | ---: | ---: |
| 500 falling 3D bodies | 59.2 | 4.9 | 12× | 3.2 |
| 3D particles | 22.8 | 4.1 | 5.5× | 2.1 |
| 2D particles | 41.7 | 3.4 | 12× | 2.3 |
| 2D lights with shadows | 11.0 | 3.6 | 3.0× | 3.1 |
| Buttons with labels | 9.7 | 2.8 | 3.4× | 2.5 |
| Deep entity hierarchy | 2.4 | 2.0 | 1.2× | 1.6 |

- Colliders are kept in a grid, so a 3D body only looks at what is near it. A body's fields are read and written in one call each.
- 2D particles are simulated natively. A circle is one square whose edge the GPU works out, instead of a fan of triangles.
- 3D particles are sorted by depth first and turned into squares once, in their final order. Those off screen are left out.
- Each 2D light sorts the shadow casters around it by direction, so a ray only tests those in its way. Rows of the light map are worked out eight texels at a time where the processor has AVX2.
- Desktop builds allocate memory with mimalloc, Luau included. In interleaved runs it made 13 of 21 scenes 3–16% faster, left 7 within 3%, and cost 4–6% more memory. 2D particles, the one scene it slowed down, have since become faster than before it.

```sh
cargo test --release --bin neolove benchmark_system_frames -- --ignored --nocapture
```

## Editor frames

The whole editor window at 1280×760 with an idle scene, drawn on the CPU, against commit `83524ae`. With Vulkan, the window itself is drawn by the GPU. Values are medians in milliseconds.

| Scene | Before | After | Speedup |
| --- | ---: | ---: | ---: |
| Empty 2D scene | 1.05 | 1.00 | 1.0× |
| 1,000 2D entities | 7.27 | 1.11 | 6.6× |
| 10,000 2D entities | 362.8 | 1.56 | 233× |
| New 3D scene | 7.51 | 2.62 | 2.9× |
| 1,000 3D parts | 35.6 | 4.35 | 8.2× |

- The Scene View keeps its picture until the camera, the scene or a setting changes. While the view moves, 10,000 entities still cost a full update of the preview.
- The hierarchy only lays out rows near the visible part.

```sh
cargo test --release --bin neolove benchmark_editor_frames -- --ignored --nocapture
```

## Post-processing

Both versions of `post_process.rs` were compiled with `rustc --edition=2024 -O` and run through the same standalone harness. Each effect used a 1920×1080 RGBA8 buffer, one warmup application, and at least 500 ms of repeated applications with `black_box`. Frame buffers and history were reused. The table reports medians of three sequential trials. The repeated effects modify their input, so this measures warmed processing rather than a sequence of independent game frames.

| Effect | Before (ms/frame) | After (ms/frame) | Speedup |
| --- | ---: | ---: | ---: |
| Exposure / Reinhard tone mapping | 122.833 | 1.580 | 77.7× |
| Quantization, eight levels | 28.469 | 1.577 | 18.1× |
| Quantization with ordered dithering, strength 0.7 | 28.500 | 1.626 | 17.5× |
| Pixelation, four-pixel blocks | 1.637 | 1.178 | 1.4× |
| Motion blur, strength 0.5 | 12.658 | 2.214 | 5.7× |
| Bloom, default settings | 57.365 | 38.426 | 1.5× |

Raw trial values and environment details are in [runtime-performance.json](runtime-performance.json).

Tone mapping and quantization evaluate their transfer functions in byte lookup tables. Small images retain direct evaluation. Pixelation samples nonoverlapping blocks in place. Motion blur saves input pixels directly into history; its half-strength path uses an exact integer average. Bloom streams rows through reusable column sums, preserving the original intermediate integer truncation and output rounding. For nondefault motion-blur strengths on large frames, a reusable 64 KB table covers every pair of channel values; smaller images use direct blending. Full-strength grayscale and inversion also avoid unnecessary blend arithmetic.

Run the maintained post-processing benchmark with the repository's release profile:

```sh
cargo test --release --bin neolove benchmark_post_process_1080p -- --ignored --nocapture --test-threads=1
```

The repository release profile also enables fat LTO, so its absolute timings can differ from the isolated `rustc -O` measurements above.

A separate comparison at motion-blur strength 0.3 alternated two independently generated random 1080p frames. Including the input copy, direct scalar blending measured 20.898 ms/frame and the production pair-table path measured 3.172 ms/frame (6.6×), using medians of three trials. Both versions already incorporate the history-copy removal. This diagnostic is separate from the default-strength results above.

## Other runtime paths

- Shadow-field blur streams contiguous rows. Isolated before/after checks gave about 7.4 → 6.2 ms for a 1920×1080 byte field and 27.4 → 12.4 ms for a 2048×2048 field at radius eight. Outputs matched exactly.
- Cached text layouts share immutable glyph data through `Arc`; callers clone only the metrics or letter bounds they return.
- Word wrapping extends a running width measurement instead of allocating and rescanning each candidate line. It retains the original arithmetic order, kerning, and whitespace behavior.
- Animation sampling retains a linear scan for up to 32 keys and uses binary search for longer tracks. Duplicate timestamps retain the original segment-selection behavior.
- Tween cleanup retains vector capacity and removes completed entries in place while preserving update and callback order.
- Particle bursts reuse the cone basis and angular constants. Direction bits and random-number state are checked against the previous sampling algorithm.

The release benchmark run measured the following direct comparisons:

| Workload | Previous implementation | Optimized implementation |
| --- | ---: | ---: |
| Animation sampling, 256 keys | 41 ns/sample | 12 ns/sample |
| Animation sampling, 4096 keys | 625 ns/sample | 21 ns/sample |
| Word wrapping, 300-pixel limit | 912.551 µs/layout | 152.055 µs/layout |
| Word wrapping, 1920-pixel limit | 4.281 ms/layout | 135.027 µs/layout |
| Word wrapping, 100000-pixel limit | 143.414 ms/layout | 122.098 µs/layout |
| Cone direction sampling | 38 ns/sample | 13 ns/sample |

The wrapping input repeats a short Unicode paragraph 200 times. The very wide limit stresses the previous repeated full-line measurement. The cone benchmark isolates direction sampling, excluding particle storage and rendering.

The animation, wrapping, and particle benchmarks contain their previous scalar implementations for direct comparison:

```sh
cargo test --release --bin neolove benchmark_keyframe_sampling -- --ignored --nocapture --test-threads=1
cargo test --release --bin neolove benchmark_word_wrapping -- --ignored --nocapture --test-threads=1
cargo test --release --bin neolove benchmark_prepared_cone_sampling -- --ignored --nocapture --test-threads=1
```

## Correctness checks

Regression tests compare optimized output against scalar references, including all byte pairs for half-strength motion blur, all channel values across tone-mapping parameter extremes, dither row alignment and lookup thresholds, blur edge windows, nondivisible pixel blocks, changing motion-blur strength, Unicode and whitespace wrapping, duplicate animation keys, callback reentrancy, and deterministic particle sampling.

```sh
cargo test --bin neolove --no-default-features --features everything
cargo test --release --bin neolove --no-default-features --features everything -- --include-ignored --test-threads=1
cargo check --bin neolove --features vulkan
```

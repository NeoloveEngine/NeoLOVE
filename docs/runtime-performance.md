# Runtime performance measurements

Measured on 2026-09-07 with an AMD Ryzen 5 7500F and Rust 1.93.1. The baseline for the changed runtime modules is commit `b1c8f65`. Existing unrelated workspace edits were retained.

These are CPU kernel benchmarks, not whole-game frame rates. Vulkan shader execution, GPU readback/upload, scene complexity, and platform differences can change their impact on a game.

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
cargo test --bin neolove --no-default-features
cargo test --release --bin neolove --no-default-features -- --include-ignored --test-threads=1
cargo check --bin neolove --features vulkan
```

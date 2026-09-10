# Empty Vulkan export size

The 512 KB standalone target is **not met** by the current runtime. The measured Linux x86_64 empty 2D export is 6,053,362 bytes, including the launcher, compressed runtime, empty project payload, and both trailers. See [the measurement](empty-vulkan-size.json) for the breakdown and hash. This is a baseline measurement during this change, not a cross-platform size guarantee.

Reproduce from the engine checkout:

```sh
cargo run --features vulkan -- build ../samples/empty-vulkan
python3 tools/check_package_size.py ../samples/empty-vulkan/dist/empty-vulkan
```

The checker prints JSON and exits with status 1 when the complete executable is not strictly below 512,000 bytes. It does not count just the launcher or exclude a shared runtime. `--max-bytes 524288` checks a 512 KiB interpretation instead; this build exceeds both limits. A successful size check says nothing about the rendering backend; run the game and validate Vulkan independently.

The existing export already uses size optimization, fat LTO, one codegen unit, stripped symbols, 2D API specialization, and best-level DEFLATE compression. The 362,080-byte launcher fits the budget on its own, but embeds another 5,690,975 bytes of compressed runtime. Removing that runtime would change the installation requirements and would not meet the standalone target.

Reaching the target while retaining a usable Luau game engine needs further runtime work: feature-gate optional systems and codecs based on project requirements, measure which reachable code dominates the executable, and evaluate a smaller Vulkan/window integration. No unmeasured size claim or substitute blank-window application is included here.

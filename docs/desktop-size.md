# Size of exported games

A desktop export is one file: a small launcher, the compressed engine and the
game's files. Web and Android exports are packages of a few files. Measured on 2026-12-23 with Rust's release profile of this
repository:

| Export | Before | Now |
| --- | ---: | ---: |
| Linux, empty 2D game | 9.5 MB | 4.20 MB |
| Linux, 3D game (`examples/3d-lighting`) | 10.2 MB | 4.82 MB |
| Linux, 3D game with a shader of its own (`examples/shader-gallery`) | 10.2 MB | 5.56 MB |
| Windows, empty 2D game | 8.8 MB | 3.73 MB |
| Android, `examples/physics-2d` | 10.4 MB | 3.64 MB |
| Web, `examples/physics-2d` as a ZIP file | 2.3 MB | 1.89 MB |

"Before" adds up the parts of the previous exporter: the launcher and the
DEFLATE-compressed engine on desktop, the uncompressed libraries on Android, and the
compressed engine on the web. See [the measurement](empty-vulkan-size.json) of the empty Linux game for
its parts and hash. Other compilers and platforms give other sizes.

## What makes it small

- The engine contains only the optional parts that the project uses; see
  [Smaller games](manual/builds.md#smaller-games).
- The engine's own shaders come precompiled, so a game without shaders needs no
  shader compiler. After changing one, run
  `NEOLOVE_UPDATE_SHADERS=1 cargo test --bin neolove builtin_shaders`.
- The engine is compressed with LZMA, after a filter that makes machine code
  repeat more. The launcher unpacks it once, in about a quarter of a second, and
  later starts use the unpacked copy.
- The launcher (`launcher/`) does not use Rust's standard library: 26 KB on
  Linux.
- Dependencies that only run when a window opens or a file loads are compiled for
  size; see `[profile.release.package]` in `Cargo.toml`.

## What was tried and rejected

Compiling the engine's own code for size as well (`opt-level = "s"`) makes the
compressed engine 13% smaller, but takes 20% more CPU time per frame on average in
the `gpu_renderer::benchmark` scenes, and up to 64% in one. The settings above
measure the same as before within 1% on average.

The largest remaining parts are ones that every game needs: the Luau compiler and
virtual machine, its Rust bindings, Vulkan, physics, windows, text, and the tables
that turn a crash into an error message. That is why an export under 1 MB is out of
reach without giving up speed or features. The 512 KB target that this page used to
track is not met.

## Measuring

Create an empty project and export it:

```sh
neolove build my-game
python3 tools/check_package_size.py my-game/dist/my-game --max-bytes 5000000
```

The checker counts the whole file. It prints JSON and exits with status 1 unless
the file is smaller than `--max-bytes`, which is 512,000 by default. It says nothing
about whether the game works, so run it too.

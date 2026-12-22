# Editor rendering

The Hub, editor, logger and detached panels use the game's Vulkan presenter
when built with Vulkan support. UI shapes, images, glyphs and gizmos are batched
engine draw commands; they do not rasterize a window-sized CPU framebuffer.
Glyphs are cached in a GPU atlas at the display's physical resolution. Widget
layout and pointer coordinates remain in logical pixels.

Scene View runs the real runtime's authored core components and complete game
frame graph. This includes materials, normal maps, lights, shadows, environments,
reflection probes, fog, ambient occlusion, antialiasing and the post-processing
supported by the game backend. The engine renders into a resident texture that
is composited into the editor without CPU readback or PNG transport. The editor
retains geometry projection for picking and overlays such as grid and gizmos.
The software fallback also uses the game's scene renderer.

Text sprite pixels and GPU textures are cached in local coordinates. Panning
and anchored 2D zooming update placement without rasterizing and uploading the
same text again. Layout metrics remain position-aware for caret placement and
letter bounds; font, wrapping and style edits still invalidate the pixels.
Grid, selection and collider lines use narrow oriented quads clipped to the
viewport, keeping diagonal edges from shading large rectangles at high zoom.

Edit mode pauses behaviour scripts and physics. It never runs the project's
entry point or external-language workers. Paused behaviour placeholders retain
component indices for authored references. Navigation reuses the preview world;
authored edits and explicit project/material refreshes invalidate it. Play mode
continues to run the full project normally.

Editor windows draw at the refresh rate of the display they are on, and follow
the window when it moves to another display. After a second without input or
animation they slow down to 60 frames per second. Settings → General →
**Frame rate limit** sets a fixed limit instead, or none. The pacing lives in
`src/editor/frame_pacer.rs`. Detached panels draw at 60 frames per second in use
and 20 otherwise.

Measured with the release renderer on an RTX 4060 Ti, a small 3D project and a
1280 × 760 window: a frame takes about 1.7 ms of CPU time, a 240 fps limit gives
240 fps, and no limit gives about 600.

Build and launch the optimized GPU version:

```sh
cargo build --release --bin neolove --features vulkan
./target/release/neolove hub
```

`NEOLOVE_EDITOR_RENDERER=vulkan` requires the game GPU backend and reports an
error if it cannot initialize. The default `auto` uses Vulkan when available and
logs any software fallback. `NEOLOVE_EDITOR_RENDERER=software` explicitly selects
the compatibility path. Non-Vulkan builds use the compatibility path.

Opening the Hub or editor registers that executable in the application menu and
shell PATH. Linux editor windows share the `neolove-hub` application identity
with the desktop entry, so taskbar pins follow the build you open. Registration
installs the bundled icon and refreshes KDE's application cache when the target
changes. Command-line helpers, version checks and game/test subprocesses do not
replace the registered editor. Use the release executable for normal work.

## Verification

The normal suite covers runtime preview refresh, paused scripts and physics,
component references, batched UI/gizmo commands, glyph residency, DPI handling,
scene materials and editor interaction:

```sh
cargo test --bin neolove --features vulkan
```

The following Linux checks need a real graphical session and Vulkan device:

```sh
cargo test --release --bin neolove --features vulkan game_gpu_renders_editor_shapes_text_and_scene_without_readback -- --ignored --nocapture --test-threads=1
cargo test --release --bin neolove --features vulkan benchmark_game_gpu_windows -- --ignored --nocapture --test-threads=1
cargo test --bin neolove --features vulkan benchmark_zoomed_gpu_viewport -- --ignored --nocapture --test-threads=1
```

The first check compares an embedded Scene View with a standalone game frame
using the same scene, camera and physical resolution. The maximum allowed
channel difference is one byte, accounting for the texture composite. It also
checks clipping, image orientation, glyph rendering and absence of a CPU window
framebuffer. Captures are written under `/tmp/neolove-*-gpu-verification.png`.

The second check renders the full Hub and a starter 3D editor at 1280 × 760,
saves `/tmp/neolove-hub-game-gpu.png` and `/tmp/neolove-editor-game-gpu.png`, and
reports median CPU recording/submission times after warmup. These are CPU costs,
not displayed FPS or GPU execution times. UI draws are batched across controls,
text and grid lines, rather than submitting one draw per widget or line.

The zoom check renders a 2D object with wrapped text and a collider at 100%,
500%, and during continuous anchored zoom. It verifies use of the game GPU
renderer with no CPU framebuffer and saves `/tmp/neolove-zoom-{0,1,2}.png`.
Its reported wall time includes event handling, presentation and a synchronized
final capture. On an RTX 4060 Ti, the debug-build continuous-zoom case fell from
88.3 to 12.9 ms per frame after the text cache fix; this is a fixture measurement,
not a general FPS guarantee.

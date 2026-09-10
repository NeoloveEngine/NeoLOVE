# 3D rendering, editor usability, and navigation work

Active objective: fix 3D rendering in Scene View and games, improve 3D editing including cursor-based creation, and provide pathfinding in 2D and 3D. This objective is not yet complete.

## Implemented in the current worktree

- 3D Add Entity uses the last Scene View cursor position, choosing a mesh surface when available and otherwise the ground-plane ray intersection. Without a remembered cursor, it uses the viewport center.
- 3D context-menu creation preserves Z instead of reducing the placement to XY. Child creation converts world placement into the parent's local transform and rejects singular parent transforms.
- Scene View uses `SoftwareRenderer` for per-pixel imported/authored material and texture rendering. Projected triangles remain picking/wireframe data. The previous flat-color path remains an error fallback. Authored `double_sided` is respected.
- Scene View now uses the runtime environment parser and perspective-correct software sky renderer, including panorama/cubemap IBL, fog/AO and local reflection probes. Lighting property tables and cubemaps are cached across redraws; hidden/inactive/layer-excluded sources are filtered.
- Software rendering draws opaque geometry first, then sorts translucent mesh and particle triangles together back-to-front, testing opaque depth without writing transparent depth. Opaque/masked PBR materials now honor their alpha modes in both software and native Vulkan fragment shading.
- `MeshRenderer3D` fallback metallic/roughness/normal-map controls now resolve to cached PBR materials in Scene View and both runtime update paths. Explicit/imported materials retain precedence; inspector labels and [material-control documentation](mesh-material-controls.md) explain the rules.
- Scene material bindings are cached and cleared on browser refresh and material-editor save. External dependency refresh behavior still needs review.
- The `pathfinding` Luau module exposes bounded four-neighbor XY and six-neighbor XYZ A*, with world-space paths, blocked-cell/box edits, revision tracking, and explicit failure statuses. See [pathfinding.md](pathfinding.md). This is authored-grid navigation, not automatic collision baking or navmesh generation.

## Evidence

`cargo test --bin neolove -q`: 573 passed, 9 ignored (2026-09-08). `cargo check --bin neolove --features vulkan -q` also passed, as did all 12 `environment_shader_tests` with Vulkan enabled. The probe pixel regression also passes with Vulkan compiled in (the editor still uses the shared software renderer). New tests verify world/parent creation coordinates, actual material-colored Scene View pixels, 2D obstacle detours, a 3D route using the third axis, bounded queries, and Luau/world-coordinate behavior. Additional regressions cover submission-order-independent translucent layers, opaque/mask/blend PBR alpha semantics, actual red/blue probe-lit Scene View pixels, cubemap asset loading/background pixels, and hidden lighting sources.

Saved and visually inspected `/tmp/neolove-3d-review/probe-red.png` and `probe-blue.png`: identical cube silhouette with the expected red/blue local reflections. These isolated reflection renders do not establish broad visual correctness of textured or transparent scenes. Regenerate with `NEOLOVE_TEST_RENDER_DIR=/tmp/neolove-3d-review cargo test --bin neolove --features vulkan scene_view_uses_cubemap -q`.

A live Vulkan capture of `../samples/3d-transparency` succeeds after correcting depth-state creation for passes with/without depth attachments. The sample has identical layered meshes submitted in opposite orders plus a text overlay. Inspected both `/tmp/neolove-transparency-vulkan.png` (metadata confirms `vulkan-embedded`) and `/tmp/neolove-transparency-software.png`: both stacks match within each backend, with the text visible. `cargo test --bin neolove --features vulkan -q`: **587 passed, 9 ignored**. The new ordering regression also checks that sorted compatible particle triangles merge back into shared draws and overlays retain order.

Latest material validation: `cargo test --bin neolove --features vulkan -q`: **589 passed, 9 ignored**. The runtime regression exercises both the static fast path and ordinary update, live roughness changes, cache reuse, normal binding, and explicit/imported precedence. The Scene View regression verifies actual pixel changes after inline metallic/roughness edits. Live captures of `../samples/3d-inline-materials` succeed for software and Vulkan; inspected `/tmp/neolove-inline-software.png` and `/tmp/neolove-inline-vulkan.png`. Both show the expected dielectric/metallic rows, roughness variation and tilted normal maps, with the expected antialiasing difference.

## Remaining work / concrete findings

- Vulkan now draws opaque meshes first, translucent native submeshes/projected custom meshes/particle triangles next, and 2D overlays last. Native translucent submeshes sort by projected mesh center; intersecting surfaces and triangle ordering inside double-sided transparent meshes still need review. Software sorts individual transparent triangles.
- Vulkan preserves linear HDR values through blending, whereas software shades/clamps into gamma-encoded RGBA8 before blending. The transparency sample exposes a visible brightness difference; rendering parity is not yet established.
- Verify environment precedence when multiple sources are authored, plus camera/render-layer behavior against runtime. Scene View still does not execute scene scripts, so scripted runtime changes are outside authored preview.
- Inline material controls are now implemented and verified. Continue checking material-cache refresh for external asset edits and imported models with partially assigned slots.
- Visually inspect representative textured, masked/translucent, PBR, and parented scenes in both editor and runtime. A green unit suite alone does not prove the rendering objective.
- Check editor material cache refresh for edited files/textures, rendering cost on larger imports, picking accuracy on overlapping geometry, and the behavior of the main creation/drop paths.
- Add further practical 3D editing improvements and usable navigation demonstrations/following workflows; the current pathfinding module returns routes but does not move entities or bake physics obstacles.
- The user was asked asynchronously which projects/rendering symptoms reproduce their issues. No answer had arrived at the time of this note.

Existing changes from earlier work (window transparency/Viewport2D, runtime-performance changes, installer changes, etc.) were present before this goal iteration and must be preserved.

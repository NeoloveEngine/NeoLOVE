<!-- page: performance | Performance Guidance -->
# Performance Guidance

- Reuse `ImageHandle`, `SoundHandle`, fonts, shaders, prefab templates, and
  animation clips. Path loads already cache assets, but retaining handles makes
  lifetime explicit.
- Call `assets.gc()` after unloading a large batch, not every frame.
- Prefer sprite sheets and tilemaps over thousands of independent entities.
- Tilemap and TileTexture rendering already cull off-screen local ranges.
- Keep particle `max_particles` bounded and use an emission rate appropriate to
  particle lifetime.
- Avoid calling `snapPhoto`, pixel mutation/upload, filesystem functions,
  process functions, or sync asset decoders every frame.
- `async` helps distribute Luau work but does not parallelize it; yield between
  bounded chunks.
- Use `Spritebox2D` only where pixel-shaped queries matter. Recompute only after
  its source changes.
- Cache frequently used entity/component references instead of repeatedly
  searching hierarchy tables.
- Large amounts of changing rich text create layout/raster work; update text
  only when its content changes.
- `maxFps` can reduce CPU/GPU use; mobile low-power state is advisory simulation
  and does not automatically change engine quality.
- In 3D, reuse meshes. Parts that share a mesh are drawn together, whatever
  their position, color, metallic or roughness. Parts that differ in textures,
  mesh, `filter`, `double_sided` or `receives_shadows` are drawn separately,
  and so is every translucent, skinned or custom-shader part.
- A `MeshRenderer3D` whose fields did not change costs little. Avoid giving
  `color` or `materials` a new table every frame when the values are the same.
- Shadow maps are redrawn when the camera or something that casts a shadow
  moves. Turn off `casts_shadows` on small moving parts that don't need it.
- Keep physics collider shapes simple and use static bodies for immovable
  geometry.

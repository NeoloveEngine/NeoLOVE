<!-- page: rendering | Rendering Details -->
# Rendering Details

## Software and Vulkan presenters

The default native build rasterizes into a CPU buffer and presents it through
`softbuffer`. A `vulkan` feature build first tries Vulkan and falls back to the
software presenter with a diagnostic if initialization fails.

Geometry, images, text, nine-slice, tiles, UI components, and portable 2D
fragment shaders work in both presenters. Custom mesh fragment shaders use
Vulkan on native devices.

## Filtering

`app.nearestNeighborScaling = true` uses nearest-neighbor filtering for crisp
pixel art. `false` uses linear filtering. Panel backgrounds, UI icons, sprites,
tiles, particles, and drawable base textures use the same global choice.
Additional named shader samplers use linear filtering.

### Per-component override

Components that draw a texture have a `filter` field (shown as **Scaling** in
the Inspector) that accepts `"inherit"`, `"nearest"`, `"linear"`, or
`"smooth"`. Unknown values behave like `"inherit"`.

| Component | `"inherit"` / unset means |
| --- | --- |
| `Sprite2D`, `SpriteSheet2D`, `NineSliceSprite2D`, `TileTexture2D`, `Tilemap2D`, `ParticleSystem2D`, `ParticleSystem3D`, `Panel`/`Frame` | The project-wide `app.textureFilter`. |
| `MeshRenderer3D` | Mipmapped `"smooth"` filtering on Vulkan; transparent meshes use `"linear"`. The software 3D path always samples nearest. |
| `Viewport2D` | Unset is `"nearest"`, so the viewport stays pixel-crisp. An explicit `"inherit"` follows `app.textureFilter`. |

::: tabs
== Luau
```luau
mesh.filter = "nearest"      -- crisp low-poly textures
viewport.filter = "smooth"   -- smooth a downscaled viewport
```

== Python
```python
mesh.filter = "nearest"  # crisp low-poly textures
viewport.filter = "smooth"  # smooth a downscaled viewport
```

== C#
```csharp
mesh.Filter = "nearest"; // crisp low-poly textures
viewport.Filter = "smooth"; // smooth a downscaled viewport
```

== JavaScript
```javascript
mesh.filter = "nearest"; // crisp low-poly textures
viewport.filter = "smooth"; // smooth a downscaled viewport
```

== TypeScript
```typescript
mesh.filter = "nearest"; // crisp low-poly textures
viewport.filter = "smooth"; // smooth a downscaled viewport
```
:::

### Rotated sprites

Sprites rotated off the 90° grid stay clean. With `"nearest"`, both
renderers use "sharp bilinear" sampling: each texel keeps its exact colour,
and only the one-pixel seam between texels is blended, so rotated pixel art
neither stair-steps nor crawls. Vulkan uses this for the built-in shader;
sprites with a custom fragment shader keep plain nearest sampling. The
software renderer also gives rotated sprite edges fractional coverage. Both
effects turn off when `app.antiAliasing = "off"` (software) and for text
drawn with text anti-aliasing off. For the smoothest rotation of
non-pixel-art sprites, use `"smooth"`.

## Anti-aliasing

| Mode | Software 2D | Software 3D | Vulkan geometry / 3D shaders | WebGL custom 3D shaders | Text |
| --- | --- | --- | --- | --- | --- |
| `off` | Hard single-sample edges. | Center-sampled triangle coverage; no 3D scratch surface. | 1× rasterization. | Context antialiasing disabled; 1× surface. | Hard masks. |
| `standard` | 2× edge coverage. | Light depth/luminance-aware edge smoothing. | Requests 2× MSAA, falling back to 1× if unsupported. | Requests browser WebGL multisampling at 1× surface resolution. | Normal grayscale glyph rasterization. |
| `high` | 4× geometry edge coverage. | Stronger depth/luminance-aware diagonal smoothing. | Requests 4× MSAA, then 2×/1× according to device support. | Browser multisampling plus a 2×-per-axis shader surface when renderbuffer limits allow; otherwise standard surface resolution. | 2× supersampled glyphs with premultiplied downsampling. |
| `ultra` | 6× per-axis (36-sample) geometry edge coverage. | Strongest edge smoothing. | Requests 8× MSAA, then 4×/2×/1× according to device support. | Same as `high`. | Same as `high`. |

MSAA smooths geometry edges, not the inside of textures. For sprites that are
scaled, use `app.textureFilter = "smooth"` (or a component's `filter`): images
then carry a mip chain built with alpha-weighted averaging, and transparent
texels take their neighbours' colors, so downscaled sprites neither shimmer
nor grow a dark fringe. Vulkan samples the chain trilinearly (with up to 8×
anisotropic filtering when the device supports it), the software renderer
box-averages the covered source area, and the browser 2D canvas uses its
high-quality resampler. Textured 3D meshes always use this smooth path.

Ordinary unshaded web meshes use the software 3D column. The software 3D pass
runs after meshes and 3D particles but before the established 2D command
stream, so a canvas, HUD, or editor overlay is not blurred by mesh AA. Vulkan
sample-count changes recreate the compatible render pass, depth/MSAA
attachments, built-in pipeline, and cached custom fragment pipelines. Text is
rasterized before upload and individual text components may override the global
mode.

## Transforms and ordering

Entity local position is first combined with parent anchors and position pivot,
then parent scale and rotation. Size uses cumulative scale. Rotation pivots
affect the entity and descendants.

Rendering updates sort by `z`, entity id, and component order. Equal z therefore
remains deterministic. UI popup menus are drawn into an overlay command list
after normal commands.

## Text caching

Text layout and raster sprites are cached by content, font, style, ranges, and
bounds. The sprite cache is bounded to 256 entries. Changing a relevant field
generates a new cache id; frequently changing large text can therefore be more
expensive than moving an already laid-out entity.

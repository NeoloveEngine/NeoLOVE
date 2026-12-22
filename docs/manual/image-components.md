<!-- page: image-components | Image and Tile Components -->
# Image and Tile Components

## Source-rectangle convention

Image components accept a rectangle only when both width and height are
positive. These aliases are equivalent:

**Shared API contract (Luau type notation):**

```luau
source_x / sourceX
source_y / sourceY
source_w / sourceW / source_width / sourceWidth
source_h / sourceH / source_height / sourceHeight
```

Coordinates are image pixels. The rectangle is clipped to the image bounds.
Without a complete valid rectangle, the whole image is used.

## `core.Sprite2D` and `core.Image2D`

See [Sprite2D](component-sprite2d.md), [Image2D](component-image2d.md).

## `core.SpriteSheet2D`

See [SpriteSheet2D](component-spritesheet2d.md).

## `core.NineSliceSprite2D`

See [NineSliceSprite2D](component-nineslicesprite2d.md).

## `core.TileTexture2D`

See [TileTexture2D](component-tiletexture2d.md).

## `core.Tilemap2D`

See [Tilemap2D](component-tilemap2d.md).

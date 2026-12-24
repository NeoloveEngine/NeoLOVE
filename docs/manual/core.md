<!-- page: core | Core Components -->
# Core Components

`core` contains component prototype tables. Attach a prototype with
`entity:AddComponent(core.Name)`; do not mutate the shared prototype when you
intend to configure only one entity.

## Component directory

- [AnimationController](component-animationcontroller.md)
- [AudioListener3D](component-audiolistener3d.md)
- [AudioSource3D](component-audiosource3d.md)
- [Bolt2D](component-bolt2d.md)
- [Button](component-button.md)
- [Camera](component-camera.md)
- [Camera3D](component-camera3d.md)
- [CharacterController3D](component-charactercontroller3d.md)
- [Collider2D](component-collider2d.md)
- [Collider3D](component-collider3d.md)
- [Dropdown](component-dropdown.md)
- [EntityScaler](component-entityscaler.md)
- [Environment3D (Skybox3D)](component-environment3d.md)
- [Frame](component-frame.md)
- [Image2D](component-image2d.md)
- [Joint3D](component-joint3d.md)
- [Layer](component-layer.md)
- [LegacyBolt2D](component-legacybolt2d.md)
- [Light2D](component-light2d.md)
- [Light3D](component-light3d.md)
- [LightOccluder2D](component-lightoccluder2d.md)
- [LODGroup3D](component-lodgroup3d.md)
- [MeshRenderer3D](component-meshrenderer3d.md)
- [MouseLook3D](component-mouselook3d.md)
- [NineSliceSprite2D](component-nineslicesprite2d.md)
- [Panel](component-panel.md)
- [ParticleSystem2D](component-particlesystem2d.md)
- [ParticleSystem3D](component-particlesystem3d.md)
- [Raycast3D](component-raycast3d.md)
- [Rect2D](component-rect2d.md)
- [ReflectionProbe3D](component-reflectionprobe3d.md)
- [RenderLayer3D](component-renderlayer3d.md)
- [Rigidbody2D](component-rigidbody2d.md)
- [Rigidbody3D](component-rigidbody3d.md)
- [Rope2D](component-rope2d.md)
- [RudimentaryTextLabel](component-rudimentarytextlabel.md)
- [ScreenSpace](component-screenspace.md)
- [ScrollList](component-scrolllist.md)
- [Shape2D](component-shape2d.md)
- [Skybox3D](component-skybox3d.md)
- [Slider](component-slider.md)
- [SpatialSound2D](component-spatialsound2d.md)
- [Sprite2D](component-sprite2d.md)
- [Spritebox2D](component-spritebox2d.md)
- [SpriteSheet2D](component-spritesheet2d.md)
- [String2D](component-string2d.md)
- [Tag](component-tag.md)
- [TextBox](component-textbox.md)
- [TextInput](component-textinput.md)
- [TextLabel](component-textlabel.md)
- [Tilemap2D](component-tilemap2d.md)
- [TileTexture2D](component-tiletexture2d.md)
- [Trigger3D](component-trigger3d.md)
- [Viewport2D](component-viewport2d.md)
- [Visibility3D](component-visibility3d.md)

## Shared drawable fields

**Shared API contract (Luau type notation):**

```luau
export type BaseDrawableComponent = ComponentInstance & {
    NEOLOVE_RENDERING: boolean,
    color: Color4Value,
    shader: ShaderHandle?,
    visible: boolean,
}
```

`color` tints the output and defaults opaque white. `visible = false` skips the
component. `shader` applies a custom shader where the renderer supports it.
Drawable output is also skipped for non-positive bounds, nil/unloaded images,
or fully transparent final colors.

## `core.Tag` and `core.Layer`

See [Tag](component-tag.md), [Layer](component-layer.md).

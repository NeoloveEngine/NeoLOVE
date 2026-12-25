<!-- page: api-index | Complete API Index -->
# Complete API Index

The following checklist provides a compact audit of the supported surface.
Every public entry has a full definition on its linked conceptual page; raw
tooling declarations are deliberately not reproduced in this manual.

## Runtime and editor-declaration names

`Color4`, `Inspector`, `IComponentPicker`, `IEntity`, `IComponent`, `IImage`,
`IAudio`, `IShader`, `IAnimation`, `die`, `softrequire`, `print`, `require`,
`app`, `input`, `userInput`, `assets`, `audio`, `media`, `fs`, `saves`, `android`, `mobile`,
`http`, `commands`, `command`, `servers`, `shaders`, `ecs`, `prefabs`, `prefab`,
`tweening`, `tween`, `timers`, `animation`, `animations`, `transform`, `transforms`,
`core`, `lighting`, `Rng`, `async`, `mouse`, and `window`.

## Handle and record types

`Color4Value`, `Vec2`, `Entity`, `Connection`, `EntityListenInfo`, `System`,
`Component`, `ComponentInstance`, `ImageHandle`, `SoundHandle`, `ShaderHandle`,
`MediaPermissionStatus`, `MediaDeviceKind`, `MediaEnumerationKind`, `MediaDevice`,
`MediaAudioConstraints`, `MediaVideoConstraints`, `MediaRequestOptions`,
`MediaAudioFormat`, `MediaVideoFormat`, `MediaAudioSamples`, `MediaAudioBytes`,
`MediaVideoFrame`, `MediaStream`, `MediaDeviceResult`, `MediaAccessResult`,
`RngInstance`, `AsyncTask`, `HttpRequestOptions`, `HttpResponse`, `CommandRunResult`,
`CommandDetachedResult`, `ServerClientHandle`, `HostedServerHandle`,
`ServerPeer`, `ServerService`, `RaycastHit`, `RaycastOptions`, `PrefabTemplate`,
`TweenHandle`, `TimerHandle`, `AnimationKeyframe`, `AnimationTrack`, `AnimationClip`, and
`AnimationHandle`.

## Core prototypes

`Rect2D`, `Light2D`, `LightOccluder2D`, `EntityScaler`, `Camera`, `Shape2D`,
`ParticleSystem2D`, `AnimationController`,
`SpatialSound2D`, `TextBox`, `TextLabel`, `RudimentaryTextLabel`, `TextInput`,
`Panel`, `Frame`, `Button`, `Slider`, `Dropdown`, `Sprite2D`, `Image2D`,
`SpriteSheet2D`, `NineSliceSprite2D`, `9SliceSprite2D`, `TileTexture2D`,
`Tilemap2D`, `Spritebox2D`, `Collider2D`, `Rigidbody2D`, `Bolt2D`,
`LegacyBolt2D`, `Rope2D`, and `String2D`.

## Exposed engine-managed names

| Name | Owner | Purpose |
| --- | --- | --- |
| `_poll` | `http`, `media`, `servers` | Drains asynchronous callbacks; called by the runtime. |
| `_update` | `tweening`, `animation` | Automatic per-frame advance. |
| `_registry` | `prefabs` | Internal registered-template table. |
| `_hostClass` | `servers` | Raw inline class host constructor used by `servers.define`. |
| `__neolove_component` | component | Runtime/editor component kind tag. |
| `__neolove_core_component` | core component | Marks immediate core initialization. |
| `__neolove_entity_listen_impl` | global | Backend used by entity `listen`; not a user API. |

Additional visible engine state is exhaustive below:

| Owner | Engine-managed fields |
| --- | --- |
| Entity with physics | `__neolove_physics_component_count`, `__neolove_has_physics_components` |
| `SpatialSound2D` | `__autoplay_started`, `__playing` |
| `ParticleSystem2D` | `__particles`, `__emit_accumulator`, `__elapsed`, `__manual_emit`, `__rng` |
| `AnimationController` | `__player` |
| `TextBox` / `TextInput` | `__rich_text_ranges`, `__letter_bounds`, `__letter_caret_start`, `__letter_caret_end`, `__layout_cache_id` |
| `SpriteSheet2D` | `__frame_time` |
| `Spritebox2D` | `__spritebox_rects`, `__spritebox_shape`, `__spritebox_revision`, `__spritebox_world_shape`, `__spritebox_world_revision`, `__spritebox_world_x`, `__spritebox_world_y`, `__spritebox_world_rotation`, `__spritebox_world_w`, `__spritebox_world_h` |
| `Collider2D` | `__prev_collision_ids`, `__prev_trigger_ids` |
| Dropdown | `wheel_scroll_accumulator` |
| `async` / web proxy metatables | `__call` / `__index` |
| Server class/event wrapper | `__neolove_service`, `__neolove_event` packet marker |

Do not invoke or persist engine-managed names directly. They are listed so a
full table inspection is not mistaken for an undocumented gameplay feature.

## Platform API additions

See [platform-diagnostics.md](../platform-diagnostics.md) for `fs.stat`, binary-safe writes/appends, symlink traversal behavior, microphone `peak`/`rms` fields, persistent crash reports, and updater recovery. Native Windows now returns false from `fs.isWebasm()` and `fs.isWebAssembly()`.

See [window options and Viewport2D](../windows-and-viewports.md) for transparent/borderless windows, scripted window movement, and embedded scenes with input forwarding.

See [2D and 3D pathfinding](../pathfinding.md) for navigation grids, obstacle edits, and world-space route queries.

See [MeshRenderer3D material controls](../mesh-material-controls.md) for inline PBR settings and material precedence.

::: details A non-Luau language fails before the first frame
Check the selected entry file and `[project].language`. Run `python3 --version`
(or `python --version` on Windows) or `dotnet --list-sdks`. The C# adapter requires
a local .NET 8 targeting pack. Set `NEOLOVE_PYTHON` or `NEOLOVE_DOTNET` when the
interpreter/SDK is outside PATH. For JavaScript/TypeScript, check `node --version`
and set `NEOLOVE_NODE` if necessary. Node.js 22.18+ is required. Compiler and worker errors include the source
location; fix those before debugging scene contents.
:::

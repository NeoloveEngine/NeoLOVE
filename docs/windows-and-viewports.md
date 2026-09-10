# Windows and Viewport2D

The editor's **Project Settings** exposes Transparent, Decorations, and Allow Movement for both 2D and 3D games. These are also saved in `neolove.toml`:

```toml
[window]
transparent = true
decorations = false
allow_movement = true
```

`transparent` clears uncovered pixels to transparent black instead of `app.bg`. It is a window creation option: restart the game after changing it. Opaque scene content still covers the desktop; disable a 3D environment/sky background if you want transparency behind meshes.

Transparent desktop windows require a Vulkan-enabled engine and a compositor/surface with alpha support. A software-only engine reports an error instead of silently displaying an opaque window. The software presenter uses RGB pixels without alpha. Embedded editor Game View does not change the editor window's transparency or position.

`decorations = false` removes the system title bar and borders, including the optional undecorated Windows shadow and macOS shadow. Linux compositor policy can still affect window appearance.

```luau
window.setDecorations(false)
local accepted = window.setPosition(200, 100)
local x, y = window.getPosition()
```

Positions use logical desktop coordinates and may be negative on a multi-monitor desktop. `window.x` and `window.y` retain their existing meaning: window width and height. Movement requests are applied by the desktop event loop. `setPosition` returns false when movement is disabled; the desktop loop also disables movement when the platform cannot report positions (including Wayland). An accepted request is not a guarantee that the window manager will honor it. `getPosition` returns nil coordinates when unavailable. Android and web do not move native windows.

## Viewport2D

Add **Viewport2D** through the component picker or Luau:

```luau
local panel = ecs.newEntity("Scene preview", ecs.root, 40, 40)
panel.size_x = 640
panel.size_y = 360
local view = ecs.addComponent(panel, core.Viewport2D)
view.scene = "levels/minigame.neoscene"
view.resolution_x = 320
view.resolution_y = 180
view.input_enabled = true
view.mouse_input = true
view.keyboard_input = true
view.focus_on_click = true
```

The component owns an isolated scene runtime: entities, scripts, cameras, physics, and input do not replace the host scene. It loads the `.neoscene` directly, without running the project's `main.luau` again. Scene assets and scripts resolve against the same project root. The child uses the project's data directory; it is not a security sandbox. Rendering uses an offscreen software target and works when the host game uses either 2D or 3D rendering.

The scene image fits the entity's rectangle, follows its transform, and clips at the image edges. Render resolution is independent of display size, clamped to 1–2048 pixels per dimension. Each active viewport has its own runtime and render cost. Changing `scene` replaces the child runtime; setting it to an empty string unloads it. Recursive nesting is limited to eight levels.

| Property | Default | Behavior |
| --- | --- | --- |
| `visible` | `true` | Render and update the child while visible. |
| `paused` | `false` | Keep the last rendered image; initialize/render once if needed. |
| `input_enabled` | `false` | Enable forwarding of host input. |
| `mouse_input` | `true` | Forward buttons and wheel while the pointer is inside; coordinates account for camera, rotation, and resolution. |
| `keyboard_input` | `true` | Forward keyboard and text while focused. |
| `focus_on_click` | `true` | Clicking inside focuses the viewport; clicking outside clears focus. |
| `focused` | `false` | Script-controlled focus when `focus_on_click` is false. |

Leaving the viewport or disabling forwarding releases held child inputs. Input forwarding does not consume host input; overlapping enabled viewports can receive the same input. Use `input_enabled` and `focused` to control modal or overlapping interfaces. The scene starts with its own app defaults; configure its background and other app settings in its scene scripts.

<!-- page: editor | Visual Editor -->
# Visual Editor

Launch the editor with `neolove editor [project-dir]`. It loads the configured
start scene when present and creates a starter scene otherwise. Unlike `run`,
opening the editor does not require `main.luau`.

The main window contains document tabs, a Hierarchy, a 2D Viewport, an
Inspector, and a bottom Project browser. Hierarchy, Inspector, and Project can
be hidden, docked, resized, floated over the scene, or detached into native
windows.

Open **Window → Docs** to read the bundled manual in a separate editor widget.
Browse topics, use **On this page** to jump between headings, or search for a
component or API. Docs follows the editor theme and shows examples for the
project language. Copy a code example directly from the widget.

## Arranging panels

- **Move** a panel by dragging its header. Over a side of the window it docks
  there, and a highlight shows where it goes; anywhere else it floats over the
  scene. Panels can share a side, in any order. Hold Ctrl to keep a panel
  floating over a side, or press Esc while dragging to put it back.
- **Float or dock** a panel by double-clicking its header, or with the first of
  the three buttons at the header's right. The other two open the panel in its
  own window and close it.
- **Resize** docked panels by dragging the lines between them. Where two lines
  meet, drag the corner to move both. Double-click a line to restore the first
  size. Floating panels resize from any edge or corner.
- **Right-click** a header to choose a side. **Window → Reset Panel Layout** puts
  every panel back where it was at first.

The layout is saved, including the sizes of panels in their own windows. The
lines between the panels of the [native app](native-apps.md) designer can be
dragged too.

## Scene workflow

- **New Scene** opens an independent scene tab.
- **Save** writes the current `.neoscene` document.
- **Reload Scene** discards the in-memory version and reads the scene again.
- **Export Entry Point** saves the configured start scene and writes `main.luau`, `main.py`, or `main.cs`, which
  calls `ecs.loadScene(...)`.
- **Run** exports and launches a preview inside the editor: 2D and 3D games
  both render into the **Game View** tab rather than a window of their own.
  The **Runtime** tab beside it shows the running game's live hierarchy, the
  selected entity's values and the console. Click a console line to select it,
  Shift+click or drag to select more, and press Ctrl+C (or **Copy**) to copy;
  with nothing selected, Copy takes the whole console. Ctrl+A selects every
  line, and the filter field narrows it down. The tab shows a count when
  errors arrive and keeps the log after the game exits. A failed preview
  produces a copyable error dialog.
- **Mobile** configures portrait/landscape, Wi-Fi, cellular, and low-power
  emulation for previews.
- **Build** exports, asks for a platform, and packages without blocking the
  editor UI.

## Editing entities

What you drag — an entity, a component, a script, a mesh, an image or a prefab — follows
the pointer on a card, which also says what dropping it here does. Scripts can be
dropped on a Hierarchy row or on an object in the Scene View. An entity can hold
the same script more than once; each copy runs and has its own fields, so the
Inspector marks such scripts with **×2**.

Hierarchy rows form a parent/child tree. Drag to reparent, drag a row to the
Project panel to save a prefab, and drag `.neoprefab`, `.luau`, `.lua`, `.py`, or `.cs` files
back into the Viewport or Hierarchy to instantiate or attach them. An image can be
dropped on an image field in the Inspector, and a `.hdr` or `.exr` one into a 3D
Scene View, where it becomes [the sky](component-environment3d.md#hdr-skies).

The per-entity active checkbox controls scene export. An inactive entity and
all descendants are omitted from runtime output. The eye and lock controls are
editor-only state: they do not disable or remove an entity from the exported
game.

The Inspector edits name, position, z, size, rotation, scale, anchors, pivots,
core component properties, and behaviour-script variables. The checkbox in a
component's header is its [`enabled`](ecs.md#switching-a-component-off) field.
Selecting a
`Collider2D` draws its effective collision shape. Image, nine-slice, tiled,
tilemap, sprite-sheet, and particle components use real asset previews.

## Attached entity values

The Inspector's **Attached Values** section authors fields directly on the
runtime entity, without requiring a behaviour component. Click **Add Value**,
name the field, choose its type, and edit it in place. This is the visual-editor
equivalent of writing `entity.foo = "bar"` in Luau.

Available value types are numbers, strings, booleans, colors, entity
references, component references, images, sounds, shaders, animations, lists,
and tables. Lists and table values can contain any of those types recursively;
table keys can be strings, numbers, or booleans. Asset values use the same
searchable project picker as component fields. Assign entity references by
dragging a Hierarchy row, and component references by dragging a component
header. Deleting the referenced entity/component clears matching references,
including references nested inside lists and tables.

For example, an editor-authored entity with `health`, `portrait`, `target`, and
`stats` values is available directly to gameplay code:

::: tabs
== Luau
```luau
print(enemy.health)
enemy.stats.hits += 1
enemy.target = nil
sprite.image = enemy.portrait
```

== Python
```python
import math
import neolove as neo
from neolove import *

print(enemy.health)
enemy.stats.hits += 1
enemy.target = None
sprite.image = enemy.portrait
```

== C#
```csharp
print(enemy.health);
enemy.stats.hits += 1;
enemy.target = null;
sprite.image = enemy.portrait;
```

== JavaScript
```javascript
print(enemy.health);
enemy.stats.hits += 1;
enemy.target = null;
sprite.image = enemy.portrait;
```

== TypeScript
```typescript
print(enemy.health);
enemy.stats.hits += 1;
enemy.target = null;
sprite.image = enemy.portrait;
```
:::

Scene export uses bracket assignment, such as
`enemy["display name"] = "Knight"`, so spaces and punctuation in names are
preserved. Empty names are retained in the editor but skipped at runtime.
Duplicate names are assigned in order, so the final value wins. Because these
are real entity-table fields, avoid engine-managed names such as `id`, `parent`,
`children`, and `components`, and avoid replacing transform fields or methods
unless that override is deliberate. Internal entity/component references are
remapped when a prefab is instantiated or an entity subtree is duplicated.

## Viewport tools

- Move, scale, rotate, and combined transform gizmos.
- Grid display and snapping.
- Zoom with the mouse wheel, pan with the middle button. See
  [trackpads](#trackpads) for two-finger scrolling and pinching.
- Frame selected, frame all, reset view, and 100% zoom.
- Multi-selection, grouping, visibility isolation, locking, alignment, z-order,
  size normalization, and window-fit operations.
- Tile painting while a `Tilemap2D` is selected.
- In 3D scenes, Alt+LMB orbits around the active selection (or the last framed
  target), RMB drag looks around, WASD/QE flies, Shift boosts, and MMB pans. A
  short RMB click opens the selected-entity or empty-viewport context menu;
  crossing the drag threshold suppresses the menu. Mouse look and orbit are
  display-scale independent.
- The 3D Move gizmo has X/Y/Z axis handles, selectable XY/XZ/YZ plane handles,
  and a camera-facing free center drag. Its Local/World toolbar control changes
  the movement basis explicitly. Multi-selected objects convert the shared
  world displacement through their own parent transforms, so nested negative
  and non-uniform scales remain stable. Scale has X/Y/Z handles and a uniform
  center handle; Rotate has X/Y/Z rings that edit the corresponding Euler
  angles. The grid-snapping toggle applies to both dimensions, while the
  adjacent numeric field stores an independent 3D world-unit increment instead
  of reusing the 2D pixel grid. Hold Ctrl while dragging a scale axis to
  scale all axes proportionally. Ctrl-drag a selected move handle or selected
  object to duplicate its subtree and place the copy; duplication and movement
  undo together as one command.
- **Tools → Scene View** exposes Surface/Pivot Snap, Vertex Snap, and Align to
  Surface Normal for 3D scenes. Surface placement uses the visible transformed
  mesh triangle under the cursor with perspective-correct world interpolation;
  Vertex Snap refines it to a nearby visible vertex. Transformed box, sphere,
  capsule, and mesh colliders are collision-aware placement surfaces even
  without a mesh renderer. Collider surface preparation shares the viewport's
  bounded triangle budget.
  Locked meshes remain valid placement targets without becoming selectable.
  Multi-selection keeps its world offsets while the active pivot lands on the
  target, and optional normal alignment rotates each object's local +Y through
  its parent hierarchy.
- **Tools → Scene View** also switches perspective/orthographic projection,
  selects Top/Front/Right orthographic views, and stores or recalls four camera
  bookmarks. The view gizmo in the Scene View's top-right corner exposes the
  same axis views: click any axis end, negative ones included, to look along
  it, and click the Persp/Ortho pill under it to swap projection. It stays
  faint until the pointer comes near and fades almost away while you drag.
  Orthographic wheel zoom changes the persisted world-space half-height rather
  than dollying the camera.
- While you drag, scale or rotate parts in the Scene View they draw
  half-transparent, so whatever is behind them stays visible.
- The selection outline glides from one part to the next. Everything you have
  selected is outlined as one shape, so no lines run across parts that overlap.
  Where something else is in front, the outline is dashed. Hovering shows a
  thinner white outline. Outlines are
  anti-aliased by default; Settings → Scene View → **Smooth outlines** turns
  that off for crisp, pixel-exact edges. The outline follows the visible
  mesh only; a collider never adds its own outline (a part with nothing but
  a collider is outlined by its collider).
- Entities with nothing else to see in the Scene View (no mesh, particles,
  camera, light or reflection probe) show a round icon badge you can click to
  select. The icon is picked automatically: a target for an empty, a globe for
  the Environment, a speaker for sound, a person for a character controller, a
  bolt for a trigger, and code for a scripted entity. Change it with the icon
  button beside the entity's name in the Inspector: choose **Automatic**,
  **None**, one of the built-in presets (spawn point, waypoint, pin, star, item,
  key, enemy and more), or **Image…** to use a project image. A chosen icon
  also shows on parts that have a mesh. Hovering gives the badge a white rim
  and selecting it the orange one. The icon is editor-only, and **Entity
  Icons** in the view options hides them all.
- **Add Child** puts the new entity at its parent's position (no offset), so
  it starts where the thing you added it to is. Dragging an existing entity
  onto another in the Hierarchy keeps it where it is in the world.
- Scene cameras draw as a small shaded movie camera with their view frustum
  and a filled triangle marking the camera's up. The frustum has the game's
  aspect ratio (the project window size, or the mobile emulator's screen), and
  the gizmo keeps its shape under a scaled parent, as the game's camera does:
  cameras follow their parents' position and turn but not their scale.
  Hovering one gives it the white rim and selecting it the orange rim, like a
  part.
- Turning parts with R or T (or Ctrl+R / Ctrl+T) swings them into place
  with a short eased animation; the part's rotation is exact immediately.
- Other small animations: new parts pop in, the camera glides (rather than
  jumps) for view-gizmo clicks, **F** and **Home** (any camera input takes over
  mid-glide), outlines fade in and out on hover and selection, gizmo handles light up
  smoothly, menus and the color picker unroll, and new status-bar messages
  rise in briefly highlighted. Dialogs (the quit and discard confirmations,
  prompts, settings, error reports) fade in while growing into place over the
  dimmed editor, and pickers such as Add Component grow from where they were
  opened. Panels that appear, including when leaving the maximised view, slide
  open, and panel dividers glow as the cursor reaches them and widen while
  dragged. The mouse wheel scrolls smoothly, sections fold and unfold, and
  hierarchy rows and document tabs glide to their new places; a new entity's
  row flashes. Closed popups fade away. Resizing the window stays immediate. Set `NEOLOVE_REDUCE_MOTION=1`
  to turn all of these off.
- Insert → Capsule makes a real capsule, one unit wide and two tall, whose
  collider matches its mesh. A capsule's ends stay round however you scale
  it: the mesh is rebuilt to undo the stretch on its ends, in the editor and
  in games alike. Capsule colliders follow the same rule in physics: the radius
  takes the larger of the X and Z scale, the overall height follows Y, and the
  ends stay round.
- Colliders keep to their meshes. A Collider3D's **Fit to Mesh** setting (on
  by default, including for colliders in older scenes) sizes a box, sphere or
  capsule collider to the part's primitive mesh and keeps it fitted as you
  change the mesh's shape, size, radius or height. Typing a collider size
  turns Fit to Mesh off, so a hand-sized collider stays as you made it; tick
  it again, or right-click the part and choose **Fit Collider to Mesh**, to
  snap it back. It is an editor setting: physics uses the size fields.
- The eye button beside the view gizmo turns the grid, the view gizmo, the
  camera hint bar along the bottom, pivots, collider shapes, wireframe and
  statistics on or off. The same switches are in Settings → Scene View.
- In the Inspector, a 3D Transform shows Position, Rotation and Scale as one
  X/Y/Z row each. Drag a coloured axis letter sideways to scrub its value
  (Shift for fine steps, Ctrl for coarse ones); the whole drag is one undo step.
- The same menu independently toggles editor-only wireframe, surface-normal,
  tangent, UV-seam, transformed mesh-bound, entity-pivot, world-origin/axis,
  collider-shape, rigid-body, trigger, authored-raycast, particle-bound,
  camera-frustum, light-range, spot-cone, runtime-shadow-frustum, and viewport-
  statistics overlays. Shadow frustums reuse the native renderer's exact
  camera-fitted directional and spot projection calculation.
  Normal and tangent drawing are each bounded to 2,048 sampled surfaces per
  frame; UV seam matching and output are independently bounded. The statistics strip reports
  Scene View CPU time, mesh draws, projected triangles, lights, and prepared
  snap surfaces; it does not claim unavailable runtime GPU or residency data.
- Dragging from empty 3D viewport space performs a visible marquee selection
  over projected mesh bounds and component proxies. Ctrl or Shift makes the
  marquee additive; modifier-click toggles an entity. Hidden and locked objects
  remain excluded, and meshes with many projected triangles are deduplicated.
- The adaptive 3D ground grid follows the camera with bounded fine/coarse line
  budgets, producing an effectively infinite view without unbounded draw work.
  Its lines are clipped at the camera near plane before projection.
- Camera sensitivity, movement speed, FOV, and inverted vertical mouse look
  are configurable under global Editor Settings.

The current lightweight 3D Scene view is an authoring aid, not the final visual
authority for textures, custom shaders, shadows, or post-processing that it does
not draw. For a 3D document, **Run** writes the current unsaved scene to an
isolated project-local preview cache, starts the real runtime in a child
process that never opens a window (it renders off-screen and streams frames
back), and switches the viewport to **Game View**. Vulkan builds use native
HDR/tonemap rendering plus GPU readback when available and otherwise use the
same real software renderer as a normal software run. The authored
scene and entry point are not overwritten. Game View receives lossless raw
frames through shared memory (`/dev/shm` on Linux, the temp folder elsewhere;
PNG only if that fails), up to about 250 a second, so it plays as smoothly as
the editor redraws. Frames are copied off the game's main thread, skipped
rather than queued when the editor is behind, and drawn into one reused
texture. When the game locks the mouse, the editor hides and holds the pointer
and passes on its movement; press Esc to get it back, and click the view to give it
to the game again. Game View forwards focused mouse/keyboard/text input and reports
runtime update and render time; the fps it shows is the game's own rate, which
can be higher than the rate Game View shows frames at. Its toolbar controls pause/resume, one deterministic 1/60-second
update, restart, and stop. When an entity with `Camera3D` is selected, the camera
button beside Run starts the staged scene with only that camera enabled.

Stopping discards the isolated runtime and removes its staged files; runtime
mutations are never copied into the authored scene. Live hierarchy, component
snapshots, and logs still travel over the same localhost session. The live pane
uses explicit authored source ids (not runtime allocation order), links structured
diagnostics to entities/components/scripts, and can validate the current document
against the runtime's immutable post-load/pre-update state. **Set Base** stores a
canonical Game View PNG; **Compare** applies explicit pixel tolerances and writes
JSON metrics plus a highlighted diff on failure. A JSON sidecar records the
baseline backend: same-backend comparisons allow at most 1% pixels over an
8-channel delta, while cross-backend comparisons allow 3% for measured
MSAA/software edge-coverage differences; both retain the 1.5 mean-RGB-error
limit. Set
`NEOLOVE_EDITOR_EMBEDDED_BACKEND=vulkan` or `software` to force a validation
backend; the default is Vulkan with software fallback. The validator exposed
and drove a native front-face winding repair; the representative corrected PBR
frame now measures 0.991 mean RGB error between software and Vulkan. Scene View
capture, complete profiler streams, and a broader representative-scene matrix
remain incomplete. Linux CI runs the repository PBR fixture through software
and Mesa/Lavapipe Vulkan with the headless `validate-3d` gate. Non-3D projects
retain their established Run behavior.

Holding `Ctrl` while moving a parent preserves descendant world positions.
Holding `Ctrl` during corner resize preserves aspect ratio. Arrow-key nudging
uses one pixel, or the grid step while `Shift` is held.

### Trackpads

| Gesture | 2D scene | 3D scene |
| --- | --- | --- |
| Two-finger scroll | Pan | Orbit around the selection or the last framed target |
| Shift + two-finger scroll | Pan | Pan |
| Ctrl or Command + two-finger scroll | Zoom | Zoom |
| Pinch | Zoom | Zoom |

Zooming keeps the point under the pointer in place. Settings → Camera →
**Two-finger scroll moves the view** turns panning and orbiting off, so that
scrolling zooms as a mouse wheel does. Pinching works on macOS and Windows. On
Linux, hold Ctrl and scroll with two fingers instead.

On Windows and X11 the editor recognizes a trackpad by its fine steps. Turn the
setting off if a mouse with a high-resolution wheel moves the view.

## Themes

Open **Editor Settings → Appearance**, or **Editor Settings** in the Hub. Each
card shows a small editor in that theme's colors. Click one, or use the arrow
keys, and the editor changes at once. **Cancel** brings back the old theme.

**Match the system** uses a light theme while the system is light and a dark
one while it is dark. Click cards to choose both. On Linux the desktop must
offer this setting, as GNOME and KDE do. Otherwise the last theme stays.

### Make your own theme

Press the button beside a theme's name. A preset is copied first, so it stays
as it is. The theme editor opens at one side, and the rest of the editor shows
every change. The arrows at its top move it to the other side.

- **Pick a color** in the list, or with the up and down keys, then change it
  with the square, the hue strip, the sliders or a hex color. The colors below
  are the theme's own and the ones you used lately. A dot marks a changed color.
- **Make it from the accent** fills in every color to go with the accent. Choose
  **Dark** or **Light**, and how much tint the panels get.
- **Contrast** is checked as you work, by the WCAG ratio: 4.5:1 for text and
  3:1 for icons and outlines. **Fix** picks the nearest shade that can be read,
  and **Fix all** does so for the whole theme.
- `Ctrl+Z` and `Ctrl+Y` undo and redo. You can also reset one color, or all of
  them.
- `Esc` or **Done** goes back to the settings. **Save** there keeps the theme.

### Share a theme

The menu on a card copies the theme as text or exports it to a `.neotheme`
file. The buttons beside **Your themes** import a file, or paste a copied theme.
See [Theme files](editor-files.md#theme-files).

## Keyboard shortcuts

`Ctrl` means Command on macOS.

| Shortcut | Action |
| --- | --- |
| <kbd>Ctrl</kbd> + <kbd>S</kbd> | Save scene. |
| <kbd>Ctrl</kbd> + <kbd>Z</kbd> | Undo. |
| `Ctrl+Y` or `Ctrl+Shift+Z` | Redo. |
| `Ctrl+D` | Duplicate selection. |
| `Ctrl+C` / `Ctrl+V` | Copy / paste the selected entity or active text selection. |
| `Ctrl+A` | Select all. |
| `Ctrl+Shift+A` | Invert selection. |
| `Ctrl+G` | Group selection. |
| `Ctrl+Shift+G` | Unparent selection. |
| `H` / `Shift+H` | Hide selection / show all. |
| `L` / `Shift+L` | Lock selection / unlock all. |
| `G` | Toggle grid. |
| `Shift+S` | Toggle snapping. |
| `Shift+Space` | Maximize or restore the Viewport. |
| `F` | Frame selected. |
| `Home` | Frame all visible entities. |
| `0` | Reset view. |
| `F2` | Rename. |
| `Tab` / `Shift+Tab` | Go to the next / previous text field. |
| Arrow keys | Nudge selected entities; `Shift` uses the grid step. |
| `Delete` | Delete the active selection when no text field owns the key. |
| `Ctrl+1` … `Ctrl+4` | Select, Move, Scale and Rotate tools. In the 3D Scene View the plain keys `1` … `4` do the same, and `5` picks the Transform tool. |
| `Ctrl+R` / `Ctrl+T` | Turn / tilt the 3D selection 90°. |
| `Ctrl+L` | Switch between local and world handles. |
| `Ctrl+E` | Extrude the selected faces while editing a mesh. |
| `R` / `T` while dragging | Turn / tilt the dragged part 90° (Select tool). |
| `F1` | Show or hide the drag key card. |
| `F5` / `Shift+F5` | Play / stop. |

### Menus and dialogs

Menus, pickers and dialogs work without the mouse:

| Key | Action |
| --- | --- |
| <kbd>Up</kbd> / <kbd>Down</kbd> | Go through a menu or a list. |
| A letter | Go to the next menu item that starts with it. |
| <kbd>Enter</kbd> | Choose the marked item, or press the colored button. |
| <kbd>Esc</kbd> | Close without changing anything. |

A menu shows the shortcuts of its items. A button that can't be used is gray, and
its tooltip says why.

Quitting with unsaved changes offers **Save and quit**, which saves every open
document first.

## Hierarchy and component workflow

The Hierarchy search filters by entity name without changing the scene. Branches
may be folded individually or collapsed/expanded in bulk. Right-click actions
include add child, duplicate, copy, paste, unparent, reset transform, frame,
rename, activate/deactivate, and delete. The three-dot menus add selection,
hierarchy, arrangement, visibility, locking, alignment, z-order, and scene-view
operations.

**Add Component** opens a list grouped by what components are for. Type to
search: names that start with the text come first, and the first letters of the
words work, too, so `cc` finds `CharacterController3D`. The arrow keys mark a
component, the bottom of the list says what it does, and Enter adds it. Your
scripts that call `IComponentPicker` are in the list as well.

A component header can be copied and the picker can paste that component onto
another entity. Removing and re-adding changes component execution/draw order.

Entity reference fields accept a dragged Hierarchy row. For a component
reference, drag a component header, hover the destination entity to inspect it,
then drop on the destination field without releasing the pointer.

For a `Dropdown`, expand **Options** in the Inspector to add, rename, move up,
move down, or delete entries. The editor preserves order, duplicates, empty
strings, and escaped characters when saving and exporting the scene. Newly
added rows receive keyboard focus. The visual editor authors string options;
use Luau when an option needs the runtime's richer table form with a separate
value or icon.

Color properties expose inline R, G, B, and A fields; alpha `0` is transparent
and `255` opaque. A swatch opens the color picker. Choose a color with the
**Square** or with **Sliders**, or type a hex color such as `#FF8800` or
`#FF880080`. The tall swatch at the right compares the new color with the old
one; click its lower half to go back. The small swatches offer colors you picked
before. Interactive widget state colors are under **Advanced**.

Particle color/transparency sequence strips open a keypoint editor. The
viewport uses a deterministic representative particle preview so editing the
scene does not mutate saved runtime particle state.

## Project browser and asset editors

The Project header grid icon toggles a saved list/grid layout. Grid columns adapt
to panel width, and both layouts preserve drag-and-drop, context menus, and file
opening. Hover a file to see its full name.

The Project browser can create folders, component templates in the selected language, fragment
shader templates, and animation clips. It opens project files through the OS,
reveals folders in the file manager, refreshes the tree, and can open the
project in VS Code. **Install VS Code Extension** in the same menu adds
[completion and checks for NeoLOVE](code-editors.md) to it.

- Drag a Hierarchy entity to the Project browser to save its subtree as
  `.neoprefab`.
- Drag a prefab into the Viewport to create fresh ids and a source link at the
  drop position.
- Double-click `.neoscene` or `.neoprefab` to open a document tab. A prefab tab
  edits only the prefab. Saving it refreshes linked instances in open and
  on-disk scenes while retaining each instance root's placement.
- Double-click `.neoanim` to open the animation editor. Double-click its graph to
  add a key, drag keys to move them, and press Delete to remove one. In
  **Curved** mode the selected key has handles that shape the curve. **Play**
  moves the red line through the clip, and closing asks about unsaved changes.
- In a 3D project, **New 3D Material** and **New Physics Material** create the
  runtime's versioned `.neomaterial` and `.neophysicsmaterial` assets.
  Double-click either format to edit it with validation and a visible dirty
  state. Collider physics-material fields use a typed searchable picker.
- A selected `Tilemap2D` enters Paint mode from the Inspector; dragging writes
  the selected tile id, and `-1` erases.
- Image, font, sound, shader, and animation Inspector fields use searchable
  project asset pickers. Sound selection includes a downsampled waveform.

Most controls have tooltips and contextual right-click menus. Unsaved changes
prompt before destructive New, Load, document close, or quit operations.

## Building and project settings

**Build Project**, in the menu at the top left, lists where the game can run.
What this computer or the project's language can't build is gray and says what it
needs. See [Builds](builds.md).

**Project Settings**, in the same menu, sets the scene the game starts with and
its window. A wrong value is explained at the bottom, and can't be saved.

## Hub

`neolove hub` creates projects, opens a project's folder, and lists up to 12
recent projects. Starting the NeoLOVE program without a command opens the Hub,
too, and refreshes its entry in the system's application launcher.

- **New project** shows the folder it will create, or what is wrong with the name.
- **Recent projects** shows each project's language and when it was opened. The
  arrow keys and Enter open one. With more than six there is a search field.
- The cross on a recent project takes it off the list. Its files stay.

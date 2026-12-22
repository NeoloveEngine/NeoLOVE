<!-- page: ecs | ECS API -->
# ECS API

Global: `ecs`

**Shared API contract (Luau type notation):**

```luau
export type EcsModule = {
    addSystem: (system: System) -> (),
    newEntity: (name: string, parent: Entity?, x: number?, y: number?) -> Entity,
    deleteEntity: (entity: Entity) -> (),
    duplicateEntity: (targetEntity: Entity, parent: Entity) -> Entity,
    findFirstChild: (parent: Entity, name: string) -> Entity?,
    findByTag: (tag: string) -> { Entity },
    findByLayer: (layer: number) -> { Entity },
    root: Entity,
    addComponent: (entity: Entity, component: Component) -> ComponentInstance,
    removeComponent: (entity: Entity, target: number | ComponentInstance) -> boolean,
    loadScene: (path: string) -> (),
}
```

## Function behavior

`ecs.root` is the id-`0` root entity. Its `size_x`/`size_y` track the logical
window. Do not delete it or overwrite its engine-managed identity/collections.

| Function | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `ecs.newEntity(name, parent?, x?, y?)` | Name; optional parent; optional local coordinates defaulting to `0, 0`. | New attached/registered `Entity`. | A `nil` parent creates an unparented entity, not a root child. Names need not be unique. Parent must be a live entity; invalid arguments raise. Components are initially empty and size defaults are listed below. |
| `ecs.deleteEntity(entity)` | Live non-root entity. | `()` | Recursively unregisters descendants, detaches from its parent, and disconnects listeners. The entity table may still be referenced by Luau but is no longer live. Runs every component's `destroy`/`onDestroy` first, as described below. Re-deleting/stale/root entities is invalid or a no-op according to registry state. |
| `ecs.duplicateEntity(targetEntity, parent)` | Source entity and explicit destination parent. | Root of a fresh deep-copy subtree. | Uses prefab capture/instantiate semantics, remapping internal references and queueing custom `awake`. A source/destination that is stale or would violate hierarchy constraints raises. |
| `ecs.findFirstChild(parent, name)` | Parent and exact, case-sensitive direct-child name. | First matching `Entity`, or `nil`. | Does not recurse and makes no uniqueness guarantee. Current child-array order decides among duplicates. |
| `ecs.findByTag(tag)` (`FindByTag` alias) | Non-empty tag after trimming. | New id-sorted entity array. | Matches enabled `Tag` components by exact trimmed text. Disabled tags and empty queries do not match. |
| `ecs.findByLayer(layer)` (`FindByLayer` alias) | Integer logical layer. | New id-sorted entity array. | Matches enabled `Layer` components. It is gameplay metadata, not a render or collision filter. |
| `ecs.addComponent(entity, component)` | Live entity and component prototype table. | New `ComponentInstance`. | Deep-copies the prototype, attaches instance helpers/entity, runs core setup immediately, and queues custom `awake`. Prototype functions/tables follow the engine copy rules. Invalid core/custom definitions raise without returning a partial instance. |
| `ecs.removeComponent(entity, target)` | Live owner plus 1-based component index or exact attached instance. | `true` if removed; `false` if absent/invalid index. | Runs `destroy` or fallback `onDestroy`, removes it, and clears `instance.entity`. Callback errors can propagate/report while removal is underway. |
| `ecs.addSystem(system)` | Mutable system table. | `()` | Calls optional `system:awake()` synchronously, then registers it for per-frame `update`. If `awake` errors, registration does not complete normally. Adding the same table twice creates duplicate scheduling unless user code prevents it. |
| `ecs.loadScene(path)` | Project `.neoscene` path. | `()` | Reads and executes the generated scene representation, replacing all non-root entities/listeners only after entering the load workflow. Missing/invalid files, parsing, or generated Luau errors raise with path context. This is a destructive scene replacement; retain persistent data outside scene entities. |

`loadScene` preserves `ecs.root` but replaces its children. If parsing or
generated Luau execution fails, it raises a path-rich error.

::: tabs
== Luau
```luau
local world = ecs.newEntity("World", ecs.root)
local player = ecs.newEntity("Player", world, 64, 96)
local body = player:AddComponent(core.Rigidbody2D)

local copy = ecs.duplicateEntity(player, world)
copy.name, copy.x = "Player ghost", 160
assert(world:FindFirstChild("Player") == player)
```

== Python
```python
import math
import neolove as neo
from neolove import *

world = ecs.newEntity("World", ecs.root)
player = ecs.newEntity("Player", world, 64, 96)
body = player.AddComponent(core.Rigidbody2D)
copy = ecs.duplicateEntity(player, world)
copy.name, copy.x = "Player ghost", 160
assert((world.FindFirstChild("Player") == player))
```

== C#
```csharp
dynamic world = ecs.newEntity("World", ecs.root);
dynamic player = ecs.newEntity("Player", world, 64, 96);
dynamic body = player.AddComponent(core.Rigidbody2D);
dynamic copy = ecs.duplicateEntity(player, world);
(copy.name, copy.x) = ("Player ghost", 160);
Engine.Global("assert")((world.FindFirstChild("Player") == player));
```

== JavaScript
```javascript
let world = ecs.newEntity("World", ecs.root);
let player = ecs.newEntity("Player", world, 64, 96);
let body = player.AddComponent(core.Rigidbody2D);
let copy = ecs.duplicateEntity(player, world);
[copy.name, copy.x] = ["Player ghost", 160];
neolove.assert((world.FindFirstChild("Player") == player));
```

== TypeScript
```typescript
let world = ecs.newEntity("World", ecs.root);
let player = ecs.newEntity("Player", world, 64, 96);
let body = player.AddComponent(core.Rigidbody2D);
let copy = ecs.duplicateEntity(player, world);
[copy.name, copy.x] = ["Player ghost", 160];
neolove.assert((world.FindFirstChild("Player") == player));
```
:::

## Entity definition

**Shared API contract (Luau type notation):**

```luau
export type PositionPivot = "center" | "top_right"

export type Entity = {
    id: number,
    name: string,
    x: number,
    y: number,
    anchor_x: number,
    anchor_y: number,
    anchorX: number?,
    anchorY: number?,
    pivot_x: number?,
    pivot_y: number?,
    pivotX: number?,
    pivotY: number?,
    position_pivot_x: number?,
    position_pivot_y: number?,
    positionPivotX: number?,
    positionPivotY: number?,
    rotation: number,
    rotation_pivot: string,
    rotation_pivot_x: number?,
    rotation_pivot_y: number?,
    rotationPivot: string?,
    rotationPivotX: number?,
    rotationPivotY: number?,
    rotation_pivot_middle: boolean?,
    position_pivot: PositionPivot | "topright" | string?,
    positionPivot: PositionPivot | "topright" | string?,
    z: number,
    size_x: number,
    size_y: number,
    scale: number,
    raycastable: boolean?,
    clip_children: boolean?,
    parent: Entity?,
    children: { Entity },
    components: { ComponentInstance },

    listen: (self: Entity, event: EntityListenEvent | string,
        callback: (entity: Entity, event: EntityListenInfo) -> ()) -> Connection,
    Listen: (self: Entity, event: EntityListenEvent | string,
        callback: (entity: Entity, event: EntityListenInfo) -> ()) -> Connection,
    delete: (self: Entity) -> (),
    Delete: (self: Entity) -> (),
    addComponent: (self: Entity, component: Component) -> ComponentInstance,
    AddComponent: (self: Entity, component: Component) -> ComponentInstance,
    removeComponent: (self: Entity, target: number | ComponentInstance) -> boolean,
    RemoveComponent: (self: Entity, target: number | ComponentInstance) -> boolean,
    duplicate: (self: Entity, parent: Entity?) -> Entity,
    Duplicate: (self: Entity, parent: Entity?) -> Entity,
    findFirstChild: (self: Entity, name: string) -> Entity?,
    FindFirstChild: (self: Entity, name: string) -> Entity?,
    hasTag: (self: Entity, tag: string) -> boolean,
    HasTag: (self: Entity, tag: string) -> boolean,
    isInLayer: (self: Entity, layer: number) -> boolean,
    IsInLayer: (self: Entity, layer: number) -> boolean,
    getWorldPosition: (self: Entity) -> (number, number),
    GetWorldPosition: (self: Entity) -> (number, number),
    getWorldRotation: (self: Entity) -> number,
    GetWorldRotation: (self: Entity) -> number,
    isInside: (self: Entity, worldX: number, worldY: number) -> boolean,
    IsInside: (self: Entity, worldX: number, worldY: number) -> boolean,
    [string]: any,
}
```

### Entity field defaults and semantics

| Field | New-entity default | Meaning |
| --- | --- | --- |
| `id` | allocated; root is `0` | Stable runtime identity. Do not modify. |
| `name` | constructor argument | User label. Names need not be unique. |
| `x`, `y` | supplied or `0` | Local position relative to parent transform and anchors. |
| `anchor_x`, `anchor_y` | `0` | Fractions of parent bounds added to local position. |
| `pivot_x`, `pivot_y` | `nil` | Numeric position pivot fractions; override `position_pivot`. |
| `rotation` | `0` | Local rotation in radians. |
| `rotation_pivot` | `topleft` | `middle`/`center` rotates around center; numeric fields override. |
| `rotation_pivot_x`, `rotation_pivot_y` | `nil` | Numeric rotation-pivot fractions. |
| `position_pivot` | `nil` | `center` or `top_right`; default means top-left. |
| `z` | `0` | Draw and front-query order. Parent z is not added. |
| `size_x`, `size_y` | `32`, `32` | Local unscaled bounds. Editor-created entities default to `100`, `100`. |
| `scale` | `1` | Uniform local scale inherited by descendants. |
| `raycastable` | `nil` | Only explicit `false` excludes `transform.raycast`. |
| `clip_children` | `nil` | `true` hides the parts of 2D descendants outside this entity's bounds, and stops them reacting to the pointer there. The entity itself is not clipped, nested clips intersect, and a rotated entity clips to its upright bounding box. Dropdown menus and other overlays stay visible. |
| `parent` | constructor argument or `nil` | Parent table. Runtime-created unparented entities are allowed. |
| `children` | `{}` | Direct child array, managed by ECS operations. |
| `components` | `{}` | 1-based attached component instances. |

Entities are ordinary extensible Luau tables, so game code may attach any
additional key/value (`entity.health = 100`, `entity.inventory = {}`). The
visual editor's **Attached Values** section serializes the supported authored
types into those same fields. ECS duplication and prefab instantiation
deep-copy ordinary tables and remap internal entity/component references.
Engine-managed fields and methods are not protected from assignment; replacing
them can invalidate hierarchy, rendering, or lifecycle behavior.

Transform reads also accept camel aliases `anchorX/Y`, `pivotX/Y`,
`positionPivot`, `positionPivotX/Y`, and `rotationPivot/X/Y`. The older
`position_pivot_x/y` and boolean `rotation_pivot_middle` are accepted too.
Snake case is canonical. Named `topright` aliases `top_right`; unknown position
pivots fall back to top-left.

`Duplicate()` without a parent uses the current parent, falling back to
`ecs.root`. `IsInside` tests transformed bounds including hierarchy scale,
rotation, anchors, and pivots; boundary points count as inside.

### Entity method reference

| Canonical method | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `entity:listen(event, callback)` (`Listen` alias) | Event name and `(entity, eventInfo)` function. | Live `Connection`. | Registers one pointer listener on this entity. Valid canonical event names and payloads are in Entity Listeners. Unknown event strings raise rather than silently inventing events. Deleting the entity disconnects it. |
| `entity:delete()` (`Delete` alias) | None. | `()` | Same recursive operation and caveats as `ecs.deleteEntity(entity)`. The table should be treated as stale after the call. |
| `entity:addComponent(prototype)` (`AddComponent` alias) | Component prototype. | New attached `ComponentInstance`. | Equivalent to `ecs.addComponent(entity, prototype)`. Always configures the copy, never the shared `core` prototype. |
| `entity:removeComponent(target)` (`RemoveComponent` alias) | 1-based index or exact component instance. | Removal `boolean`. | Equivalent to the ECS function. Indexes are evaluated against the current list, so earlier removals shift later indexes. |
| `entity:duplicate(parent?)` (`Duplicate` alias) | Optional destination parent. | New copied `Entity`. | Defaults to the current parent, then `ecs.root` when unparented. The new entity is independent but internal references within its copied subtree are remapped consistently. |
| `entity:findFirstChild(name)` (`FindFirstChild` alias) | Exact direct-child name. | Matching entity or `nil`. | Equivalent to `ecs.findFirstChild(self, name)`; not recursive. |
| `entity:hasTag(tag)` (`HasTag` alias) | Non-empty tag after trimming. | `boolean`. | Tests enabled dimension-independent `Tag` components on this entity. Comparison is exact and case-sensitive after trimming both values. |
| `entity:isInLayer(layer)` (`IsInLayer` alias) | Integer logical layer. | `boolean`. | Tests enabled dimension-independent `Layer` components on this entity. It does not inspect `Collider2D/3D.layer` or `RenderLayer3D.mask`. |
| `entity:getWorldPosition()` (`GetWorldPosition` alias) | None. | World top-left `x, y`. | Resolves anchors, pivots, parent scale/rotation, and hierarchy. Values are computed from current mutable fields; a cyclic/corrupt parent chain is invalid. |
| `entity:getWorldRotation()` (`GetWorldRotation` alias) | None. | World rotation in radians. | Sums local rotations through ancestors. It does not normalize to `0..2π`. |
| `entity:isInside(worldX, worldY)` (`IsInside` alias) | World-space point. | `boolean`. | Tests transformed bounds including rotation and scale; edges count as inside. Non-positive global size has no interior. Sprite transparency/masks are ignored—use `Spritebox2D:IsInside` for its pixel mask. |

## Component definition and lifecycle

**Shared API contract (Luau type notation):**

```luau
export type Component = {
    name: string?,
    __neolove_component: string?,
    awake: ((entity: Entity, component: ComponentInstance) -> ())?,
    update: ((entity: Entity, component: ComponentInstance, dt: number) -> ())?,
    destroy: ((entity: Entity, component: ComponentInstance) -> ())?,
    onDestroy: ((entity: Entity, component: ComponentInstance) -> ())?,
    NEOLOVE_RENDERING: boolean?,
    [string]: any,
}

export type ComponentInstance = Component & {
    entity: Entity?,
    remove: (self: ComponentInstance) -> boolean,
    Remove: (self: ComponentInstance) -> boolean,
    getEntity: (self: ComponentInstance) -> Entity?,
    GetEntity: (self: ComponentInstance) -> Entity?,
    [string]: any,
}
```

Custom `awake` is deferred until all scene/prefab Inspector assignments exist.
Core setup runs immediately during attachment. `update` runs once per frame.
Removal calls `destroy`; if absent it calls `onDestroy`. It then clears
`component.entity`. Removing an already detached instance returns `false`.

| Component-instance method | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `component:remove()` (`Remove` alias) | None. | `true` if still attached and removed; otherwise `false`. | Delegates to the owning entity. During/after removal, `entity` becomes nil. A destroy callback should not recursively assume the same component remains in the list. |
| `component:getEntity()` (`GetEntity` alias) | None. | Owning `Entity`, or `nil`. | Returns nil after removal. The entity can still become stale after a later entity/scene deletion, so this is attachment state rather than an eternal liveness guarantee. |

### Destroy hooks on deletion

`deleteEntity` (and `entity:delete()`) and the scene clear in `ecs.loadScene`
run each attached component's `destroy` hook, or `onDestroy` when there is no
`destroy`, before the entities are unregistered. These are the same hooks that
`removeComponent` runs, so engine components release what they own: a deleted
entity's Collider3D stops colliding and being hit by raycasts, and a Trigger3D
it was inside reports an exit.

- **Order.** Descendants run before their parents. On one entity, the last
  component runs first.
- **Arguments.** Each hook receives `(entity, component)`. While hooks run, the
  entity is still in the hierarchy. After its hook, `component.entity` is `nil`.
- **Re-entrancy.** Each hook runs at most once. Inside a hook, deleting an
  entity whose hooks are already running does nothing. Deleting an ancestor
  removes it and its other descendants as usual.
- **Errors.** A hook that raises does not stop the other hooks or the deletion.
  After the entities are removed, the first error is raised from
  `deleteEntity`. In `loadScene`, the new scene is loaded first and then the
  error is raised.

## Systems

**Shared API contract (Luau type notation):**

```luau
export type System = {
    awake: ((self: System) -> ())?,
    update: ((self: System, dt: number) -> ())?,
    lateUpdate: ((self: System, dt: number) -> ())?,
    fixedUpdate: ((self: System, dt: number) -> ())?,
    [string]: any,
}
```

`awake(self)` receives the system itself, returns nothing meaningful, and runs
synchronously inside `addSystem`. `update(self, dt)` receives the same table and
elapsed frame seconds; its return values are ignored and it runs once per
engine frame in registration order. Errors propagate through the runtime's
frame error reporting and prevent the rest of that callback invocation from
finishing. As noted in Runtime Model, `lateUpdate(self, dt)` and
`fixedUpdate(self, dt)` are declared compatibility hooks but are not currently
scheduled, so assigning them alone has no effect.

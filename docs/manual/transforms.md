<!-- page: transforms | Transform and Query API -->
# Transform and Query API

Globals: `transform`, `transforms` (same table)

**Shared API contract (Luau type notation):**

```luau
export type RaycastHit = {
    entity: Entity,
    id: number,
    distance: number,
    x: number,
    y: number,
    normalX: number,
    normalY: number,
    normal_x: number,
    normal_y: number,
}

export type RaycastOptions = {
    ignore: Entity | { Entity }?,
    ignoreEntity: Entity | { Entity }?,
}

export type TransformModule = {
    getWorldPosition: (entity: Entity) -> (number, number),
    getWorldRotation: (entity: Entity) -> number,
    lookAt: (fromX: number, fromY: number, toX: number, toY: number) -> number,
    look_at: (fromX: number, fromY: number, toX: number, toY: number) -> number,
    GetEntitiesInFront: (worldX: number, worldY: number, minimumZ: number?) -> { Entity },
    getEntitiesInFront: (worldX: number, worldY: number, minimumZ: number?) -> { Entity },
    doTheyOverlap: (entities: { Entity }) -> boolean,
    raycast: (originX: number, originY: number, dirX: number, dirY: number,
        maxDistance: number?, options: RaycastOptions?) -> RaycastHit?,
}
```

| Canonical function | Parameters | Returns | Semantics and edge cases |
| --- | --- | --- | --- |
| `transform.getWorldPosition(entity)` | Entity to resolve. | World-space top-left `x, y`. | Applies the entity's pivot/anchor plus ancestor scale/rotation and current mutable fields. Stale/malformed entities or cyclic hierarchy data raise/fail rather than yielding a meaningful transform. |
| `transform.getWorldRotation(entity)` | Entity to resolve. | Rotation in radians. | Adds rotations through the parent chain without normalizing. Scale/pivots do not change this scalar result. |
| `transform.lookAt(fromX, fromY, toX, toY)` (`look_at` alias) | World-space start and target coordinates. | Facing angle in radians. | Uses `atan2(toY-fromY, toX-fromX)`: zero faces positive X and positive angles turn toward positive Y. Coincident points return the platform's defined zero-angle result. Non-finite input yields non-finite/platform math and should be avoided. |
| `transform.GetEntitiesInFront(worldX, worldY, minimumZ?)` (`getEntitiesInFront` alias) | World-space query point and optional inclusive minimum z. | New array of matching entities. | Tests all live non-root transformed bounds, sorted descending z then descending id (frontmost first). Omitted minimum accepts all z. Boundaries count; non-rendering/invisible entities can still match because this is a geometry query. |
| `transform.doTheyOverlap(entities)` | Array of entities (2D, 3D, or a mix). | `true` if any pair's world volumes intersect, else `false`. | Fewer than two valid entries returns false. Each entity resolves to one world-space oriented box using its own anchors, position/rotation pivots and the full rotation and scale of its ancestors, and pairs are compared with a separating-axis test, so rotated rectangles no longer report broad-phase false positives. An entity takes its 3D box from an enabled `Collider3D` or `Trigger3D` (box, sphere and capsule report their bounding box; `mesh` uses the mesh bounds), otherwise an enabled `MeshRenderer3D` (its generated mesh, or the authored primitive fields before the first frame builds one), otherwise an explicit `size_z` on the entity, which pairs with `size_x`/`size_y` as a centred volume. Everything else is measured as its 2D rectangle: two of them ignore depth, and one compared against a 3D box behaves like the flat quad it is, sitting in its accumulated `position_z` plane. Touching edges count as separated. Spritebox masks and component visibility are ignored. Duplicate references can overlap themselves according to the pair traversal and should be removed by callers. |
| `transform.raycast(originX, originY, dirX, dirY, maxDistance?, options?)` | Origin; direction (need not be normalized); optional distance; optional ignore record. | Nearest `RaycastHit`, or `nil`. | Normalizes direction, intersects entity AABBs, and returns the closest allowed hit including distance, point, and normal aliases. A zero/non-finite direction returns nil. Distance defaults to infinity, clamps to `0..1,000,000`, and negative becomes zero. Both ignore fields accept one entity or an array and are combined. Root, explicit `raycastable = false`, non-positive global bounds, and ignored entities are skipped. |

Normal aliases in `RaycastHit` carry identical numbers. A hit at the origin can
have distance `0`. When two candidates tie, stable engine entity ordering
decides which one is returned; do not use ties as an identity rule.

::: tabs
== Luau
```luau
local angle = transform.lookAt(player.x, player.y, mouse.x, mouse.y)
player.rotation = angle

local hit = transform.raycast(player.x, player.y, math.cos(angle), math.sin(angle), 500, {
    ignore = player,
})
if hit then print("hit", hit.entity.name, hit.distance, hit.normalX, hit.normalY) end
```

== Python
```python
import math
import neolove as neo
from neolove import *

angle = transform.lookAt(player.x, player.y, mouse.x, mouse.y)
player.rotation = angle
hit = transform.raycast(player.x, player.y, math.cos(angle), math.sin(angle), 500, {"ignore": player})
if bool(hit):
    print("hit", hit.entity.name, hit.distance, hit.normalX, hit.normalY)
```

== C#
```csharp
dynamic angle = transform.lookAt(player.x, player.y, mouse.x, mouse.y);
player.rotation = angle;
dynamic hit = transform.raycast(player.x, player.y, Math.Cos(angle), Math.Sin(angle), 500, Engine.Table(("ignore", player)));
if (Engine.Truth(hit)) {
    print("hit", hit.entity.name, hit.distance, hit.normalX, hit.normalY);
}
```

== JavaScript
```javascript
let angle = transform.lookAt(player.x, player.y, mouse.x, mouse.y);
player.rotation = angle;
let hit = transform.raycast(player.x, player.y, Math.cos(angle), Math.sin(angle), 500, {"ignore": player});
if (neolove.truth(hit)) {
    print("hit", hit.entity.name, hit.distance, hit.normalX, hit.normalY);
}
```

== TypeScript
```typescript
let angle = transform.lookAt(player.x, player.y, mouse.x, mouse.y);
player.rotation = angle;
let hit = transform.raycast(player.x, player.y, Math.cos(angle), Math.sin(angle), 500, {"ignore": player});
if (neolove.truth(hit)) {
    print("hit", hit.entity.name, hit.distance, hit.normalX, hit.normalY);
}
```
:::

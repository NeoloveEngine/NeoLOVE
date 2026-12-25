<!-- page: prefabs | Prefab API -->
# Prefab API

Globals: `prefabs`, `prefab` (same table)

**Shared API contract (Luau type notation):**

```luau
export type PrefabTemplate = {
    name: string?,
    x: number?, y: number?, z: number?,
    anchor_x: number?, anchor_y: number?,
    pivot_x: number?, pivot_y: number?,
    rotation: number?,
    rotation_pivot: string?,
    rotation_pivot_x: number?, rotation_pivot_y: number?,
    position_pivot: PositionPivot?,
    size_x: number?, size_y: number?, scale: number?,
    parent: PrefabTemplate?,
    children: { PrefabTemplate }?,
    components: { Component }?,
    [string]: any,
}

export type PrefabUiModule = {
    label: PrefabTemplate,
    panel: PrefabTemplate,
    dialog: PrefabTemplate,
    statusChip: PrefabTemplate,
    status_chip: PrefabTemplate,
}

export type PrefabsModule = {
    capture: (entity: Entity) -> PrefabTemplate,
    component: <T>(source: T & Component, overrides: { [string]: any }?) -> T & Component,
    load: (path: string) -> PrefabTemplate,
    register: (name: string, source: string | Entity | PrefabTemplate) -> PrefabTemplate,
    get: (name: string) -> PrefabTemplate?,
    remove: (name: string) -> boolean,
    instantiate: (source: string | Entity | PrefabTemplate, parent: Entity?) -> Entity,
    duplicate: (source: string | Entity | PrefabTemplate, parent: Entity?) -> Entity,
    ui: PrefabUiModule,
}
```

| Canonical function | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `prefabs.capture(entity)` | Live source entity. | Detached `PrefabTemplate` snapshot. | Deep-captures the entity subtree, components, shared/cyclic table structure, and references whose targets are inside the subtree. Later source edits do not change the snapshot. Unsupported userdata/functions follow capture rules and invalid/stale entities raise. |
| `prefabs.component(source, overrides?)` | Component prototype/instance-like table and optional keyed override table. | Fresh component table of the source's generic type. | Deep-copies source then assigns override keys. Nested override values replace, rather than recursively merge, the copied key. It does not attach the result; use it in a prefab or `AddComponent`. |
| `prefabs.load(path)` | `.neoprefab` project/data/resource path. | Parsed detached `PrefabTemplate`. | Does not instantiate/register. As in a scene, inactive entities below the root are left out. Missing files, invalid JSON/document shape, path violations, or script/component resolution failures raise. |
| `prefabs.register(name, source)` | Exact registry name and a path, live entity, or template. | Captured/loaded stored `PrefabTemplate`. | Replaces an existing exact-name registration. The registry owns a safe snapshot rather than retaining a live entity. Empty/invalid names or invalid sources raise. |
| `prefabs.get(name)` | Exact registry name. | Registered `PrefabTemplate`, or `nil`. | Returns the stored template table; treat it as source data. Mutating it can affect later instantiations, so clone/register a separate value when isolation matters. |
| `prefabs.remove(name)` | Exact registry name. | `true` if removed; otherwise `false`. | Does not delete existing instances or invalidate template tables already held by user code. |
| `prefabs.instantiate(source, parent?)` (`duplicate` alias) | Registry name/path resolution as supported, live entity, or template; optional parent default `ecs.root`. | New entity-subtree root. | Creates a fresh hierarchy, remaps internal entity/component references, then queues custom `awake` after fields exist. Unknown registered names/invalid paths/templates/parents raise. Every invocation gets independent ordinary fields while intentionally shared references inside that one snapshot stay shared. |

Instantiation remaps entity/component references within each copy and preserves
shared table identity, cycles, and metatables. It builds the complete tree
before calling custom `awake`, in parent-to-descendant and component-list order.
Prefab-authored values survive core initialization. Script paths in editor
prefabs stay project-relative.

`prefabs.ui` provides immutable source templates for a label, panel, dialog,
and status chip. Instantiate or register/capture before customization. The
module also exposes engine-managed `_registry`; do not mutate it directly.

::: tabs
== Luau
```luau
local enemyTemplate = prefabs.capture(enemy)
prefabs.register("enemy", enemyTemplate)

for i = 1, 3 do
    local copy = prefabs.instantiate("enemy", ecs.root)
    copy.x = 100 + i * 80
end

local redPanel = prefabs.component(core.Panel, {
    backgroundColor = Color4(120, 24, 32),
})
```

== Python
```python
import math
import neolove as neo
from neolove import *

enemyTemplate = prefabs.capture(enemy)
prefabs.register("enemy", enemyTemplate)
for i in range(1, 3 + 1, 1):
    copy = prefabs.instantiate("enemy", ecs.root)
    copy.x = (100 + (i * 80))
redPanel = prefabs.component(core.Panel, {"backgroundColor": Color4(120, 24, 32)})
```

== C#
```csharp
dynamic enemyTemplate = prefabs.capture(enemy);
prefabs.register("enemy", enemyTemplate);
for (int i = 1; i <= 3; i += 1) {
    dynamic copy = prefabs.instantiate("enemy", ecs.root);
    copy.x = (100 + (i * 80));
}
dynamic redPanel = prefabs.component(core.Panel, Engine.Table(("backgroundColor", Color4(120, 24, 32))));
```

== JavaScript
```javascript
let enemyTemplate = prefabs.capture(enemy);
prefabs.register("enemy", enemyTemplate);
for (let i = 1; i <= 3; i += 1) {
    let copy = prefabs.instantiate("enemy", ecs.root);
    copy.x = (100 + (i * 80));
}
let redPanel = prefabs.component(core.Panel, {"backgroundColor": Color4(120, 24, 32)});
```

== TypeScript
```typescript
let enemyTemplate = prefabs.capture(enemy);
prefabs.register("enemy", enemyTemplate);
for (let i = 1; i <= 3; i += 1) {
    let copy = prefabs.instantiate("enemy", ecs.root);
    copy.x = (100 + (i * 80));
}
let redPanel = prefabs.component(core.Panel, {"backgroundColor": Color4(120, 24, 32)});
```
:::

To use a prefab in several projects, with its scripts and assets, put it in a
[package](packages.md#make-a-package-from-your-project).

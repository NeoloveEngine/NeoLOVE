# Pathfinding in 2D and 3D

## Create a navigation grid

Examples follow the [shared language setup and fragment conventions](programming-languages.md#reading-the-sample-tabs).

`pathfinding.newGrid2D` creates an XY navigation grid. `pathfinding.newGrid3D` creates an XYZ voxel volume. A* returns a shortest path through unblocked axis-adjacent cells (four neighbors in 2D, six in 3D). There is no diagonal corner cutting. The grid describes where an agent may travel; it does not automatically scan physics colliders.

::: tabs
== Luau
```luau
local grid = pathfinding.newGrid2D({
    width = 40, height = 25,
    cellSize = 16, originX = 0, originY = 0,
})
-- World-space, half-open obstacle bounds. Every intersecting cell is blocked.
grid:blockBox({x = 160, y = 0}, {x = 192, y = 240}, true)
local route, status = grid:findPath({x = 24, y = 24}, {x = 500, y = 300})
if route then
    for _, waypoint in route do
        print(waypoint.x, waypoint.y)
    end
else
    print("No route:", status)
end
```

== Python
```python
import math
import neolove as neo
from neolove import *

grid = pathfinding.newGrid2D({"width": 40, "height": 25, "cellSize": 16, "originX": 0, "originY": 0})
grid.blockBox({"x": 160, "y": 0}, {"x": 192, "y": 240}, True)
route, status = grid.findPath({"x": 24, "y": 24}, {"x": 500, "y": 300})
if bool(route):
    for waypoint in route:
        print(waypoint.x, waypoint.y)

else:
    print("No route:", status)
```

== C#
```csharp
dynamic grid = pathfinding.newGrid2D(Engine.Table(("width", 40), ("height", 25), ("cellSize", 16), ("originX", 0), ("originY", 0)));
grid.blockBox(Engine.Table(("x", 160), ("y", 0)), Engine.Table(("x", 192), ("y", 240)), true);
object[] values1 = grid.findPath(Engine.Table(("x", 24), ("y", 24)), Engine.Table(("x", 500), ("y", 300)));
dynamic route = values1[0];
dynamic status = values1[1];
if (Engine.Truth(route)) {
    foreach (dynamic waypoint in route) {
        print(waypoint.x, waypoint.y);
    }
}
else {
    print("No route:", status);
}
```

== JavaScript
```javascript
let grid = pathfinding.newGrid2D({"width": 40, "height": 25, "cellSize": 16, "originX": 0, "originY": 0});
grid.blockBox({"x": 160, "y": 0}, {"x": 192, "y": 240}, true);
let [route, status] = grid.findPath({"x": 24, "y": 24}, {"x": 500, "y": 300});
if (neolove.truth(route)) {
    for (const waypoint of route) {
        print(waypoint.x, waypoint.y);
    }
}
else {
    print("No route:", status);
}
```

== TypeScript
```typescript
let grid = pathfinding.newGrid2D({"width": 40, "height": 25, "cellSize": 16, "originX": 0, "originY": 0});
grid.blockBox({"x": 160, "y": 0}, {"x": 192, "y": 240}, true);
let [route, status] = grid.findPath({"x": 24, "y": 24}, {"x": 500, "y": 300});
if (neolove.truth(route)) {
    for (const waypoint of route) {
        print(waypoint.x, waypoint.y);
    }
}
else {
    print("No route:", status);
}
```

== Rust
```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let grid = pathfinding()?.new_grid_2d(&NavigationGridOptions {
        width: 40.0, height: 25.0, cell_size: Some(16.0),
        ..Default::default()
    })?;
    let point = |x, y| NavigationPoint { x, y, z: None };
    grid.block_box(&point(160.0, 0.0), &point(192.0, 240.0), true)?;
    let (route, status) = grid.find_path(
        &point(24.0, 24.0), &point(500.0, 300.0), None)?;
    match route {
        Some(waypoints) => {
            for waypoint in waypoints {
                neolove::print(format!("{} {}", waypoint.x, waypoint.y));
            }
        }
        None => neolove::print(format!("No route: {status}")),
    }
    Ok(())
}
```

== C
```c
#include "neolove_api.h"
#include <stdio.h>

void game_start(void *user) {
    (void)user;
    NeoApiNavigationGridOptions options = {
        .width = 40, .height = 25,
        .cell_size = neo_api_optional_number_some(16)
    };
    NeoValue args[] = { neo_api_navigation_grid_options_to_value(options) };
    NeoApiNavigationGrid grid = neo_api_navigation_grid_from_value(
        neo_call(neo_api_pathfinding().new_grid_2d.raw, args, 1));
    neo_api_navigation_grid_block_box(grid,
        (NeoApiNavigationPoint){.x=160, .y=0},
        (NeoApiNavigationPoint){.x=192, .y=240}, true);
    NeoApiResultNavigationPointListString result =
        neo_api_navigation_grid_find_path(grid,
            (NeoApiNavigationPoint){.x=24, .y=24},
            (NeoApiNavigationPoint){.x=500, .y=300},
            neo_api_optional_number_none());
    char message[96];
    if (!neo_api_navigation_point_list_is_nil(result.item_1)) {
        for (size_t i = 0; i < neo_api_navigation_point_list_length(result.item_1); ++i) {
            NeoApiNavigationPoint p = neo_api_navigation_point_list_at(result.item_1, i);
            snprintf(message, sizeof(message), "%g %g", p.x, p.y);
            neo_print(message);
        }
    } else {
        snprintf(message, sizeof(message), "No route: %s", result.item_2);
        neo_print(message);
    }
}
```

== C++
```cpp
#include "neolove_api.hpp"
#include <string>
using namespace neo::api;

extern "C" void game_start(void *) {
    NavigationGridOptions options;
    options.width = 40;
    options.height = 25;
    options.cell_size = 16;
    auto grid = pathfinding().new_grid_2d(options);
    grid.block_box({160, 0, {}}, {192, 240, {}}, true);
    auto [route, status] = grid.find_path({24, 24, {}}, {500, 300, {}});
    if (route) {
        for (const auto &p : *route)
            neo::print(std::to_string(p.x) + " " + std::to_string(p.y));
    } else {
        neo::print("No route: " + status);
    }
}
```
:::

## Ground navigation in 3D

For ground navigation in 3D, use a one-cell-high volume on the XZ plane:

::: tabs
== Luau
```luau
local grid = pathfinding.newGrid3D({
    width = 40, height = 1, depth = 40, cellSize = 1,
    originX = -20, originY = 0, originZ = -20,
})
grid:blockBox({x = -2, y = 0, z = -5}, {x = 2, y = 1, z = 5}, true)
local route, status = grid:findPath({x = -10, y = 0.5, z = 0}, {x = 10, y = 0.5, z = 0})
```

== Python
```python
import math
import neolove as neo
from neolove import *

grid = pathfinding.newGrid3D({"width": 40, "height": 1, "depth": 40, "cellSize": 1, "originX": -(20), "originY": 0, "originZ": -(20)})
grid.blockBox({"x": -(2), "y": 0, "z": -(5)}, {"x": 2, "y": 1, "z": 5}, True)
route, status = grid.findPath({"x": -(10), "y": 0.5, "z": 0}, {"x": 10, "y": 0.5, "z": 0})
```

== C#
```csharp
dynamic grid = pathfinding.newGrid3D(Engine.Table(("width", 40), ("height", 1), ("depth", 40), ("cellSize", 1), ("originX", -(20)), ("originY", 0), ("originZ", -(20))));
grid.blockBox(Engine.Table(("x", -(2)), ("y", 0), ("z", -(5))), Engine.Table(("x", 2), ("y", 1), ("z", 5)), true);
object[] values1 = grid.findPath(Engine.Table(("x", -(10)), ("y", 0.5), ("z", 0)), Engine.Table(("x", 10), ("y", 0.5), ("z", 0)));
dynamic route = values1[0];
dynamic status = values1[1];
```

== JavaScript
```javascript
let grid = pathfinding.newGrid3D({"width": 40, "height": 1, "depth": 40, "cellSize": 1, "originX": -(20), "originY": 0, "originZ": -(20)});
grid.blockBox({"x": -(2), "y": 0, "z": -(5)}, {"x": 2, "y": 1, "z": 5}, true);
let [route, status] = grid.findPath({"x": -(10), "y": 0.5, "z": 0}, {"x": 10, "y": 0.5, "z": 0});
```

== TypeScript
```typescript
let grid = pathfinding.newGrid3D({"width": 40, "height": 1, "depth": 40, "cellSize": 1, "originX": -(20), "originY": 0, "originZ": -(20)});
grid.blockBox({"x": -(2), "y": 0, "z": -(5)}, {"x": 2, "y": 1, "z": 5}, true);
let [route, status] = grid.findPath({"x": -(10), "y": 0.5, "z": 0}, {"x": 10, "y": 0.5, "z": 0});
```

== Rust
```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let grid = pathfinding()?.new_grid_3d(&NavigationGridOptions {
        width: 40.0, height: 1.0, depth: Some(40.0),
        cell_size: Some(1.0), origin_x: Some(-20.0), origin_z: Some(-20.0),
        ..Default::default()
    })?;
    let point = |x, y, z| NavigationPoint { x, y, z: Some(z) };
    grid.block_box(&point(-2.0, 0.0, -5.0), &point(2.0, 1.0, 5.0), true)?;
    let (route, status) = grid.find_path(
        &point(-10.0, 0.5, 0.0), &point(10.0, 0.5, 0.0), None)?;
    neolove::print(format!("{status}: {route:?}"));
    Ok(())
}
```

== C
```c
#include "neolove_api.h"
#include <stdio.h>

void game_start(void *user) {
    (void)user;
    NeoApiNavigationGridOptions options = {
        .width = 40, .height = 1,
        .depth = {true, 40}, .cell_size = {true, 1},
        .origin_x = {true, -20}, .origin_z = {true, -20}
    };
    NeoValue args[] = { neo_api_navigation_grid_options_to_value(options) };
    NeoApiNavigationGrid grid = neo_api_navigation_grid_from_value(
        neo_call(neo_api_pathfinding().new_grid_3d.raw, args, 1));
    neo_api_navigation_grid_block_box(grid,
        (NeoApiNavigationPoint){-2, 0, {true, -5}},
        (NeoApiNavigationPoint){2, 1, {true, 5}}, true);
    NeoApiResultNavigationPointListString result =
        neo_api_navigation_grid_find_path(grid,
            (NeoApiNavigationPoint){-10, 0.5, {true, 0}},
            (NeoApiNavigationPoint){10, 0.5, {true, 0}},
            neo_api_optional_number_none());
    neo_print(result.item_2);
}
```

== C++
```cpp
#include "neolove_api.hpp"
#include <string>
using namespace neo::api;

extern "C" void game_start(void *) {
    NavigationGridOptions options;
    options.width = 40;
    options.height = 1;
    options.depth = 40;
    options.cell_size = 1;
    options.origin_x = -20;
    options.origin_z = -20;
    auto grid = pathfinding().new_grid_3d(options);
    grid.block_box({-2, 0, -5}, {2, 1, 5}, true);
    auto [route, status] = grid.find_path({-10, 0.5, 0}, {10, 0.5, 0});
    neo::print(status);
}
```
:::

Increase `height` to navigate a genuine 3D volume, such as a flying agent going over obstacles. Ground agents do not gain gravity, slope limits, or jumping from a grid; author only traversable cells for their movement model.

## Grid updates and queries

`setBlocked({x=column,y=row,z=layer}, bool)` uses **zero-based cell indices**, unlike `blockBox`, `isWalkable`, and the positions passed to `findPath`, which use **world coordinates**. Omit Z for a 2D grid. Passing false unblocks cells. Use `revision()` to detect obstacle edits and replan active routes; previously returned waypoint tables are snapshots.

## Returned paths and failure modes

A successful query returns `(waypoints, "ok")`. The first and last waypoints preserve the exact requested positions, with every traversed cell center between them, including the start and goal cells. Waypoints can repeat when a requested position is a cell center. Even requests inside a single cell produce the requested start, that cell center, and requested goal. Follow every waypoint in order. On failure, the path is nil and the reason is `start_outside`, `goal_outside`, `start_blocked`, `goal_blocked`, `unreachable`, or `search_limit`.

Queries are synchronous and bounded: the default search budget is 100,000 expanded cells; pass a third argument to `findPath` to adjust it up to 1,000,000. Grids also have a maximum of 1,000,000 cells. Use coarse grids for large spaces, replan only when needed, and spread many agent requests across frames.

Grid dimensions must be positive integers. `cellSize` defaults to 1 and must be
finite and positive. Origins default to 0 and must be finite. Grid bounds
are half-open, meaning the maximum boundary is outside. Invalid dimensions
and malformed point tables raise an API error. `isWalkable` returns false
outside the grid. `setBlocked` raises an error for non-integer or outside
indices and increments the revision only on a state change. `blockBox`
requires finite minimum and maximum with minimum strictly below maximum on
all applicable axes. It clips boxes to the grid and increments the revision
even if nothing changes. A zero search budget can still succeed when start
and goal belong to the same walkable cell.

## Following the path

For an agent with a radius, expand obstacle bounds by that radius before blocking cells. Paths represent point-agent clearance; pathfinding does not move or collide entities automatically. Move toward the current waypoint at `speed * dt`, consume leftover movement at subsequent waypoints, and stop on the last point. Apply world-to-parent conversion when moving parented entities.

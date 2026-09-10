# Pathfinding in 2D and 3D

`pathfinding.newGrid2D` creates an XY navigation grid. `pathfinding.newGrid3D` creates an XYZ voxel volume. A* returns a shortest path through unblocked axis-adjacent cells (four neighbors in 2D, six in 3D). There is no diagonal corner cutting. The grid describes where an agent may travel; it does not automatically scan physics colliders.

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

For ground navigation in 3D, use a one-cell-high volume on the XZ plane:

```luau
local grid = pathfinding.newGrid3D({
    width = 40, height = 1, depth = 40, cellSize = 1,
    originX = -20, originY = 0, originZ = -20,
})
grid:blockBox({x = -2, y = 0, z = -5}, {x = 2, y = 1, z = 5}, true)
local route, status = grid:findPath({x = -10, y = 0.5, z = 0}, {x = 10, y = 0.5, z = 0})
```

Increase `height` to navigate a genuine 3D volume, such as a flying agent going over obstacles. Ground agents do not gain gravity, slope limits, or jumping from a grid; author only traversable cells for their movement model.

`setBlocked({x=column,y=row,z=layer}, bool)` uses **zero-based cell indices**, unlike `blockBox`, `isWalkable`, and the positions passed to `findPath`, which use **world coordinates**. Omit Z for a 2D grid. Passing false unblocks cells. Use `revision()` to detect obstacle edits and replan active routes; previously returned waypoint tables are snapshots.

A successful query returns `(waypoints, "ok")`. The first and last waypoints preserve the exact requested positions, with cell centers between them. Follow every waypoint in order. On failure, the path is nil and the reason is `start_outside`, `goal_outside`, `start_blocked`, `goal_blocked`, `unreachable`, or `search_limit`.

Queries are synchronous and bounded: the default search budget is 100,000 expanded cells; pass a third argument to `findPath` to adjust it up to 1,000,000. Grids also have a maximum of 1,000,000 cells. Use coarse grids for large spaces, replan only when needed, and spread many agent requests across frames.

For an agent with a radius, expand obstacle bounds by that radius before blocking cells. Paths represent point-agent clearance; pathfinding does not move or collide entities automatically. Move toward the current waypoint at `speed * dt`, consume leftover movement at subsequent waypoints, and stop on the last point. Apply world-to-parent conversion when moving parented entities.

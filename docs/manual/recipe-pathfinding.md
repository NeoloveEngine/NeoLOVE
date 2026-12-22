<!-- page: recipe-pathfinding | Follow a navigation path -->
# Follow a navigation path

Move a 2D enemy or NPC toward a destination while going around a wall. NeoLOVE's
[pathfinding grid](../pathfinding.md) computes a route through walkable cells.
The example supplies the obstacles and moves the agent along the returned path.

## Setup

Create a 2D project and replace the entry script with the example for your language.
Native projects replace `native/src/game.*` and keep their generated registration.
The demo uses a 40 × 25 grid with 16-pixel cells and the default origin (0, 0).
Its world bounds are [0, 640) × [0, 400). The agent’s centre starts at
(24, 24) and travels to (500, 300). The wall occupies X 160–192 and Y 0–240. The agent's
radius is 4 pixels, so we expand the blocked bounds by 4 pixels on each side.
Set the agent’s position pivot to `"center"` so its x/y correspond to the path.
`blockBox(minimum, maximum, blocked)` marks all intersecting cells; passing
false for blocked clears them.

## Algorithm

1. Build the grid once and mark blocked cells.
2. Request a route from the current world position to the destination. Grid
   paths use the four axis-adjacent neighbours; smoothing corners is a separate
   operation that must preserve obstacle clearance.
3. Store the path and an index of the next waypoint.
4. On each update (the first callback argument is its system, the second is
   frame delta time in seconds), calculate the movement budget `180 × dt` pixels.
5. Move toward the current waypoint. If it is within the budget, snap to that
   waypoint, subtract the distance and advance the index. Otherwise move the
   remaining distance and stop the update.
6. Once the last waypoint is consumed, the agent stays at the exact destination.

Consuming leftover movement gives consistent speed across corners and handles
repeated or coincident waypoints. The path and its index belong to this agent.

## Complete example

::: tabs
== Luau

```luau
local grid = pathfinding.newGrid2D({width = 40, height = 25, cellSize = 16})
grid:blockBox({x = 156, y = -4}, {x = 196, y = 244}, true)

local agent = ecs.newEntity("Agent", ecs.root, 24, 24)
agent.size_x, agent.size_y = 8, 8
agent.position_pivot = "center"
agent:AddComponent(core.Rect2D).color = Color4(60, 180, 255)
local route, status = grid:findPath({x = 24, y = 24}, {x = 500, y = 300})
if not route then
    print("Path failed", status)
    return
end

local nextIndex = 1
ecs.addSystem({update = function(_, dt)
    local remaining = math.max(0, dt) * 180
    while nextIndex <= #route do
        local target = route[nextIndex]
        local dx, dy = target.x - agent.x, target.y - agent.y
        local distance = math.sqrt(dx * dx + dy * dy)
        if distance <= remaining then
            agent.x, agent.y = target.x, target.y
            remaining -= distance
            nextIndex += 1
        else
            agent.x += dx / distance * remaining
            agent.y += dy / distance * remaining
            break
        end
    end
end})
```

== Python

```python
import math
from neolove import Color4, core, ecs, pathfinding

grid = pathfinding.newGrid2D({"width": 40, "height": 25, "cellSize": 16})
grid.blockBox({"x": 156, "y": -4}, {"x": 196, "y": 244}, True)
agent = ecs.newEntity("Agent", ecs.root, 24, 24)
agent.size_x, agent.size_y = 8, 8
agent.position_pivot = "center"
agent.AddComponent(core.Rect2D).color = Color4(60, 180, 255)
route, status = grid.findPath({"x": 24, "y": 24}, {"x": 500, "y": 300})

if route is None:
    print("Path failed", status)
else:
    waypoints = list(route)
    next_index = 0

    def update(system, dt):
        global next_index
        remaining = max(0, dt) * 180
        while next_index < len(waypoints):
            target = waypoints[next_index]
            dx, dy = target.x - agent.x, target.y - agent.y
            distance = math.hypot(dx, dy)
            if distance <= remaining:
                agent.x, agent.y = target.x, target.y
                remaining -= distance
                next_index += 1
            else:
                agent.x += dx / distance * remaining
                agent.y += dy / distance * remaining
                break

    ecs.addSystem({"update": update})
```

== C#

```csharp
using System;
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var grid = game.Pathfinding.NewGrid2D(new NavigationGridOptions {
            Width = 40, Height = 25, CellSize = 16
        });
        grid.BlockBox(Point(156, -4), Point(196, 244), true);
        var agent = game.Ecs.NewEntity("Agent", game.Ecs.Root, 24, 24);
        agent.SizeX = agent.SizeY = 8;
        agent.PositionPivot = "center";
        agent.AddComponent(game.Core.Rect2D).Color = game.Color4(60, 180, 255);
        var (route, status) = grid.FindPath(Point(24, 24), Point(500, 300));
        if (route == null)
        {
            game.Print("Path failed", status);
            return;
        }
        game.Ecs.AddSystem(new FollowPath(game, agent, route));
    }

    private static NavigationPoint Point(double x, double y) =>
        new NavigationPoint { X = x, Y = y };
}

public class FollowPath : GameSystem
{
    private readonly Entity agent;
    private readonly NavigationPoint[] route;
    private int next;

    public FollowPath(GameContext game, Entity agent, NavigationPoint[] route)
        : base(game)
    {
        this.agent = agent;
        this.route = route;
    }

    public override void update(dynamic system, double dt)
    {
        double remaining = Math.Max(0, dt) * 180;
        while (next < route.Length)
        {
            var target = route[next];
            double dx = target.X - agent.X, dy = target.Y - agent.Y;
            double distance = Math.Sqrt(dx * dx + dy * dy);
            if (distance <= remaining)
            {
                agent.X = target.X;
                agent.Y = target.Y;
                remaining -= distance;
                next++;
            }
            else
            {
                agent.X += dx / distance * remaining;
                agent.Y += dy / distance * remaining;
                break;
            }
        }
    }
}
```

== JavaScript

```javascript
const grid = pathfinding.newGrid2D({width: 40, height: 25, cellSize: 16});
grid.blockBox({x: 156, y: -4}, {x: 196, y: 244}, true);
const agent = ecs.newEntity("Agent", ecs.root, 24, 24);
agent.size_x = agent.size_y = 8;
agent.position_pivot = "center";
agent.AddComponent(core.Rect2D).color = Color4(60, 180, 255);
const [route, status] = grid.findPath({x: 24, y: 24}, {x: 500, y: 300});

if (route == null) {
    print("Path failed", status);
} else {
    const waypoints = Array.from(route);
    let next = 0;
    ecs.addSystem({update(_, dt) {
        let remaining = Math.max(0, dt) * 180;
        while (next < waypoints.length) {
            const target = waypoints[next];
            const dx = target.x - agent.x, dy = target.y - agent.y;
            const distance = Math.hypot(dx, dy);
            if (distance <= remaining) {
                agent.x = target.x;
                agent.y = target.y;
                remaining -= distance;
                next++;
            } else {
                agent.x += dx / distance * remaining;
                agent.y += dy / distance * remaining;
                break;
            }
        }
    }});
}
```

== TypeScript

```typescript
const grid = pathfinding.newGrid2D({width: 40, height: 25, cellSize: 16});
grid.blockBox({x: 156, y: -4}, {x: 196, y: 244}, true);
const agent = ecs.newEntity("Agent", ecs.root, 24, 24);
agent.size_x = agent.size_y = 8;
agent.position_pivot = "center";
agent.AddComponent(core.Rect2D).color = Color4(60, 180, 255);
const [route, status] = grid.findPath({x: 24, y: 24}, {x: 500, y: 300});

if (route == null) {
    print("Path failed", status);
} else {
    const waypoints = Array.from(route);
    let next = 0;
    ecs.addSystem({update(_, dt: number) {
        let remaining = Math.max(0, dt) * 180;
        while (next < waypoints.length) {
            const target = waypoints[next];
            const dx = target.x - agent.x, dy = target.y - agent.y;
            const distance = Math.hypot(dx, dy);
            if (distance <= remaining) {
                agent.x = target.x;
                agent.y = target.y;
                remaining -= distance;
                next++;
            } else {
                agent.x += dx / distance * remaining;
                agent.y += dy / distance * remaining;
                break;
            }
        }
    }});
}
```

== Rust

```rust
use neolove::api::*;
use neolove::{FromValue, Result, Value, function, record};

pub fn start() -> Result<()> {
    let grid = pathfinding()?.new_grid_2d(&NavigationGridOptions {
        width: 40.0, height: 25.0, cell_size: Some(16.0),
        ..Default::default()
    })?;
    let point = |x, y| NavigationPoint { x, y, z: None };
    grid.block_box(&point(156.0, -4.0), &point(196.0, 244.0), true)?;
    let world = ecs()?;
    let agent = world.new_entity("Agent", Some(&world.root()?), Some(24.0), Some(24.0))?;
    agent.set_size_x(8.0)?;
    agent.set_size_y(8.0)?;
    agent.set_position_pivot(Some("center"))?;
    agent.add_component(&core()?.rect_2d()?)?.set_color(&color4(60.0, 180.0, 255.0, None)?)?;
    let (route, status) = grid.find_path(&point(24.0, 24.0), &point(500.0, 300.0), None)?;
    let Some(route) = route else {
        neolove::print(format!("Path failed {status}"));
        return Ok(());
    };
    let mut next = 0;
    let update = function(move |args| {
        let agent = Entity::from_value(args[0].get("agent")?)?;
        let mut remaining = args[1].as_f64().max(0.0) * 180.0;
        while let Some(target) = route.get(next) {
            let x = agent.x()?;
            let y = agent.y()?;
            let (dx, dy) = (target.x - x, target.y - y);
            let distance = dx.hypot(dy);
            if distance <= remaining {
                agent.set_x(target.x)?;
                agent.set_y(target.y)?;
                remaining -= distance;
                next += 1;
            } else {
                agent.set_x(x + dx / distance * remaining)?;
                agent.set_y(y + dy / distance * remaining)?;
                break;
            }
        }
        Ok(Value::Nil)
    });
    world.invoke("addSystem", vec![record([("agent", Value::from(&agent)), ("update", update)])])?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"
#include <math.h>

static NeoValue update(const NeoValue *args, size_t count, void *user) {
    (void)user;
    if (count < 2) return neo_nil();
    NeoValue system = args[0];
    NeoApiEntity agent = neo_api_entity_from_value(neo_get(system, "agent"));
    NeoApiNavigationPointList route =
        neo_api_navigation_point_list_from_value(neo_get(system, "route"));
    size_t next = (size_t)neo_to_number(neo_get(system, "next"));
    double remaining = fmax(0, neo_to_number(args[1])) * 180;
    while (next < neo_api_navigation_point_list_length(route)) {
        NeoApiNavigationPoint target = neo_api_navigation_point_list_at(route, next);
        double x = neo_api_entity_get_x(agent), y = neo_api_entity_get_y(agent);
        double dx = target.x - x, dy = target.y - y;
        double distance = hypot(dx, dy);
        if (distance <= remaining) {
            neo_api_entity_set_x(agent, target.x);
            neo_api_entity_set_y(agent, target.y);
            remaining -= distance;
            ++next;
        } else {
            neo_api_entity_set_x(agent, x + dx / distance * remaining);
            neo_api_entity_set_y(agent, y + dy / distance * remaining);
            break;
        }
    }
    neo_set(system, "next", neo_number(next));
    return neo_nil();
}

void game_start(void *user) {
    (void)user;
    NeoApiNavigationGridOptions options = {
        .width = 40, .height = 25, .cell_size = {true, 16}
    };
    NeoValue grid_args[] = {neo_api_navigation_grid_options_to_value(options)};
    NeoApiNavigationGrid grid = neo_api_navigation_grid_from_value(
        neo_call(neo_api_pathfinding().new_grid_2d.raw, grid_args, 1));
    neo_api_navigation_grid_block_box(grid,
        (NeoApiNavigationPoint){.x=156, .y=-4},
        (NeoApiNavigationPoint){.x=196, .y=244}, true);

    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity agent = neo_api_ecs_module_new_entity(world, "Agent",
        neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(24), neo_api_optional_number_some(24));
    neo_api_entity_set_size_x(agent, 8);
    neo_api_entity_set_size_y(agent, 8);
    neo_api_entity_set_position_pivot(agent, neo_api_optional_position_pivot_some(NEO_API_POSITION_PIVOT_CENTER));
    NeoApiBaseDrawableComponent sprite = neo_api_entity_add_rect_2d(agent);
    neo_api_base_drawable_component_set_color(sprite, (NeoApiColor4Value){60,180,255,255});
    NeoApiResultNavigationPointListString result =
        neo_api_navigation_grid_find_path(grid,
            (NeoApiNavigationPoint){.x=24, .y=24},
            (NeoApiNavigationPoint){.x=500, .y=300},
            neo_api_optional_number_none());
    if (neo_api_navigation_point_list_is_nil(result.item_1)) {
        neo_print(result.item_2);
        return;
    }
    NeoValue fields[] = {
        neo_string("agent"), agent.raw,
        neo_string("route"), result.item_1.raw,
        neo_string("next"), neo_number(0),
        neo_string("update"), neo_function(update, NULL),
    };
    neo_api_ecs_module_add_system(world, neo_api_system_from_value(neo_record(fields, 4)));
}
```

== C++

```cpp
#include "neolove_api.hpp"
#include <cmath>
#include <algorithm>
using namespace neo::api;

extern "C" void game_start(void *) {
    NavigationGridOptions options;
    options.width = 40;
    options.height = 25;
    options.cell_size = 16;
    auto grid = pathfinding().new_grid_2d(options);
    grid.block_box({156, -4, {}}, {196, 244, {}}, true);
    auto world = ecs();
    auto agent = world.new_entity("Agent", world.root(), 24, 24);
    agent.set_size_x(8);
    agent.set_size_y(8);
    agent.set_position_pivot("center");
    agent.add_component(core().rect_2d()).set_color(color4(60, 180, 255));
    auto [route, status] = grid.find_path({24, 24, {}}, {500, 300, {}});
    if (!route) {
        neo::print("Path failed " + status);
        return;
    }
    auto update = neo::function([points = *route, next = size_t{0}](neo::Args args) mutable {
        Entity agent(args[0].get("agent"));
        double remaining = std::max(0.0, args[1].number()) * 180;
        while (next < points.size()) {
            const auto &target = points[next];
            double x = agent.x(), y = agent.y();
            double dx = target.x - x, dy = target.y - y;
            double distance = std::hypot(dx, dy);
            if (distance <= remaining) {
                agent.set_x(target.x);
                agent.set_y(target.y);
                remaining -= distance;
                ++next;
            } else {
                agent.set_x(x + dx / distance * remaining);
                agent.set_y(y + dy / distance * remaining);
                break;
            }
        }
    });
    world.invoke("addSystem", neo::Value::record({{"agent", agent}, {"update", update}}));
}
```
:::

## What to expect

The small blue agent follows the grid route around the blocked wall area and
stops at (500, 300). Add a rectangle at the wall position to visualize the
obstacle if desired. The agent in this example has no physics body, so the
script owns its transform.

## Edge cases

- A path query can fail if the start or destination is outside the grid, blocked,
  disconnected or exceeds the search budget. The statuses are `start_outside`,
  `goal_outside`, `start_blocked`, `goal_blocked`, `unreachable`, `search_limit`
  and `ok` for success. The optional third `findPath` argument, maxVisited,
  defaults to 100,000 with a maximum of 1,000,000. Test status before moving.
- Grid paths include the requested start and end plus cell centres. Consecutive
  identical waypoints are valid; the loop consumes them without dividing by zero.
- Large frame times may cross several waypoints. The movement budget loop handles
  that and stops exactly at the goal.
- Obstacle edits do not change previously returned paths. Call the grid's
  `revision()` method and replan from the agent's current position; stop the agent when replanning fails.
- Parent transforms change coordinate interpretation. This example attaches the
  agent directly to the scene root. Convert a world-space waypoint to parent-local
  coordinates before writing a parented entity's position.
- For physics-driven movement, use the path to choose velocity or displacement
  and let the body/controller perform collision resolution. Keep checking
  progress and replan if physical obstacles prevent the agent following its waypoints.
- For 3D ground navigation, use an XZ volume with height 1 and the same planar
  follower logic on X/Z. See [Pathfinding in 2D and 3D](../pathfinding.md).

## Related pages

- [Navigation grid API](../pathfinding.md)
- [Rigidbody2D](component-rigidbody2d.md)
- [CharacterController3D](component-charactercontroller3d.md)

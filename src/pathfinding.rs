//! Bounded A* navigation over authored 2D grids and 3D voxel volumes.
//! Coordinates exposed by paths are world-space cell centers; blocked cells
//! describe agent clearance, so callers can inflate obstacles for larger agents.
use mlua::{AnyUserData, Lua, Table, UserData, UserDataMethods};
use std::cmp::Ordering;
use std::collections::BinaryHeap;

const MAX_CELLS: usize = 1_000_000;

struct Grid {
    size: [usize; 3],
    origin: [f64; 3],
    cell_size: f64,
    dimensions: usize,
    costs: Vec<f64>,
    revision: u64,
}

#[derive(Clone, Copy, PartialEq)]
struct Candidate {
    index: usize,
    estimate: f64,
    cost: f64,
}
impl Eq for Candidate {}
impl Ord for Candidate {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .estimate
            .total_cmp(&self.estimate)
            .then_with(|| other.cost.total_cmp(&self.cost))
            .then_with(|| other.index.cmp(&self.index))
    }
}
impl PartialOrd for Candidate {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Grid {
    fn new(
        size: [usize; 3],
        origin: [f64; 3],
        cell_size: f64,
        dimensions: usize,
    ) -> mlua::Result<Self> {
        let count = size
            .into_iter()
            .try_fold(1usize, |n, axis| n.checked_mul(axis));
        // No cells, too many or too many to count, or a place that is not one.
        let Some(count) = count.filter(|count| {
            (1..=MAX_CELLS).contains(count)
                && cell_size.is_finite()
                && cell_size > 0.0
                && origin.iter().all(|v| v.is_finite())
        }) else {
            return Err(mlua::Error::external(
                "navigation grid needs positive dimensions, at most 1,000,000 cells, finite origin and positive finite cellSize",
            ));
        };
        Ok(Self {
            size,
            origin,
            cell_size,
            dimensions,
            costs: vec![1.0; count],
            revision: 0,
        })
    }

    fn index(&self, cell: [usize; 3]) -> Option<usize> {
        cell.iter()
            .zip(self.size)
            .all(|(&v, size)| v < size)
            .then_some((cell[2] * self.size[1] + cell[1]) * self.size[0] + cell[0])
    }

    fn cell(&self, index: usize) -> [usize; 3] {
        [
            index % self.size[0],
            (index / self.size[0]) % self.size[1],
            index / (self.size[0] * self.size[1]),
        ]
    }

    fn world_cell(&self, point: [f64; 3]) -> Option<usize> {
        let mut cell = [0; 3];
        for axis in 0..self.dimensions {
            let value = ((point[axis] - self.origin[axis]) / self.cell_size).floor();
            if !value.is_finite() || value < 0.0 || value >= self.size[axis] as f64 {
                return None;
            }
            cell[axis] = value as usize;
        }
        self.index(cell)
    }

    fn center(&self, index: usize) -> [f64; 3] {
        let cell = self.cell(index);
        std::array::from_fn(|axis| {
            if axis < self.dimensions {
                self.origin[axis] + (cell[axis] as f64 + 0.5) * self.cell_size
            } else {
                self.origin[axis]
            }
        })
    }

    fn search(&self, start: usize, goal: usize, limit: usize) -> Result<Vec<usize>, &'static str> {
        if self.costs[start] == 0.0 {
            return Err("start_blocked");
        }
        if self.costs[goal] == 0.0 {
            return Err("goal_blocked");
        }
        let goal_cell = self.cell(goal);
        let heuristic = |index| {
            let cell = self.cell(index);
            (0..self.dimensions)
                .map(|axis| cell[axis].abs_diff(goal_cell[axis]) as f64)
                .sum::<f64>()
        };
        let mut costs = vec![f64::INFINITY; self.costs.len()];
        let mut parents = vec![usize::MAX; self.costs.len()];
        let mut open = BinaryHeap::new();
        costs[start] = 0.0;
        open.push(Candidate {
            index: start,
            estimate: heuristic(start),
            cost: 0.0,
        });
        let mut visited = 0;
        while let Some(current) = open.pop() {
            if current.cost != costs[current.index] {
                continue;
            }
            if current.index == goal {
                let mut path = vec![goal];
                let mut cell = goal;
                while cell != start {
                    cell = parents[cell];
                    path.push(cell);
                }
                path.reverse();
                return Ok(path);
            }
            if visited >= limit {
                return Err("search_limit");
            }
            visited += 1;
            let cell = self.cell(current.index);
            for axis in 0..self.dimensions {
                for direction in [-1isize, 1] {
                    let Some(value) = cell[axis].checked_add_signed(direction) else {
                        continue;
                    };
                    let mut next = cell;
                    next[axis] = value;
                    let Some(index) = self.index(next) else {
                        continue;
                    };
                    let weight = self.costs[index];
                    if weight == 0.0 {
                        continue;
                    }
                    let cost = current.cost + weight;
                    if cost >= costs[index] {
                        continue;
                    }
                    costs[index] = cost;
                    parents[index] = current.index;
                    open.push(Candidate {
                        index,
                        estimate: cost + heuristic(index),
                        cost,
                    });
                }
            }
        }
        Err("unreachable")
    }
}

fn point(table: Table, dimensions: usize) -> mlua::Result<[f64; 3]> {
    Ok([
        table.get("x")?,
        table.get("y")?,
        if dimensions == 3 {
            table.get("z")?
        } else {
            0.0
        },
    ])
}
fn point_table(lua: &Lua, point: [f64; 3], dimensions: usize) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.set("x", point[0])?;
    table.set("y", point[1])?;
    if dimensions == 3 {
        table.set("z", point[2])?;
    }
    Ok(table)
}

impl UserData for Grid {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // Cell coordinates are zero-based; 2D grids omit z, using a coordinate table in both modes.
        methods.add_method_mut("setBlocked", |_, grid, (cell, blocked): (Table, bool)| {
            let cell = point(cell, grid.dimensions)?;
            let mut indices = [0; 3];
            for axis in 0..grid.dimensions {
                if !cell[axis].is_finite()
                    || cell[axis] < 0.0
                    || cell[axis].fract() != 0.0
                    || cell[axis] >= grid.size[axis] as f64
                {
                    return Err(mlua::Error::external(
                        "cell coordinates must be integers inside the grid",
                    ));
                }
                indices[axis] = cell[axis] as usize;
            }
            let index = grid.index(indices).expect("checked against the size above");
            let cost = if blocked { 0.0 } else { 1.0 };
            if grid.costs[index] != cost {
                grid.costs[index] = cost;
                grid.revision += 1;
            }
            Ok(())
        });
        methods.add_method_mut(
            "blockBox",
            |_, grid, (minimum, maximum, blocked): (Table, Table, bool)| {
                let minimum = point(minimum, grid.dimensions)?;
                let maximum = point(maximum, grid.dimensions)?;
                for axis in 0..grid.dimensions {
                    if !minimum[axis].is_finite()
                        || !maximum[axis].is_finite()
                        || minimum[axis] >= maximum[axis]
                    {
                        return Err(mlua::Error::external(
                            "blockBox requires finite world-space min < max on every axis",
                        ));
                    }
                }
                let mut low = [0; 3];
                let mut high = [1; 3];
                for axis in 0..grid.dimensions {
                    low[axis] = ((minimum[axis] - grid.origin[axis]) / grid.cell_size)
                        .floor()
                        .clamp(0.0, grid.size[axis] as f64)
                        as usize;
                    high[axis] = ((maximum[axis] - grid.origin[axis]) / grid.cell_size)
                        .ceil()
                        .clamp(0.0, grid.size[axis] as f64)
                        as usize;
                }
                for z in low[2]..high[2] {
                    for y in low[1]..high[1] {
                        for x in low[0]..high[0] {
                            let index = grid.index([x, y, z]).expect("clamped to the size above");
                            grid.costs[index] = if blocked { 0.0 } else { 1.0 };
                        }
                    }
                }
                grid.revision += 1;
                Ok(())
            },
        );
        methods.add_method("isWalkable", |_, grid, position: Table| {
            Ok(grid
                .world_cell(point(position, grid.dimensions)?)
                .is_some_and(|i| grid.costs[i] > 0.0))
        });
        methods.add_method("revision", |_, grid, ()| Ok(grid.revision));
        methods.add_method(
            "findPath",
            |lua, grid, (start, goal, limit): (Table, Table, Option<usize>)| {
                let start_point = point(start, grid.dimensions)?;
                let goal_point = point(goal, grid.dimensions)?;
                let Some(start) = grid.world_cell(start_point) else {
                    return Ok((None::<Table>, "start_outside"));
                };
                let Some(goal) = grid.world_cell(goal_point) else {
                    return Ok((None::<Table>, "goal_outside"));
                };
                match grid.search(start, goal, limit.unwrap_or(100_000).min(MAX_CELLS)) {
                    Ok(indices) => {
                        let path = lua.create_table()?;
                        // Route via cell centers so turns cannot cut across blocked cells.
                        path.push(point_table(lua, start_point, grid.dimensions)?)?;
                        for index in indices {
                            path.push(point_table(lua, grid.center(index), grid.dimensions)?)?;
                        }
                        path.push(point_table(lua, goal_point, grid.dimensions)?)?;
                        Ok((Some(path), "ok"))
                    }
                    Err(reason) => Ok((None, reason)),
                }
            },
        );
    }
}

pub(crate) fn install(lua: &Lua) -> mlua::Result<()> {
    let module = lua.create_table()?;
    for dimensions in [2, 3] {
        module.set(
            if dimensions == 2 {
                "newGrid2D"
            } else {
                "newGrid3D"
            },
            lua.create_function(move |lua, options: Table| -> mlua::Result<AnyUserData> {
                let size = [
                    options.get("width")?,
                    options.get("height")?,
                    if dimensions == 3 {
                        options.get("depth")?
                    } else {
                        1
                    },
                ];
                let origin = [
                    options.get::<Option<f64>>("originX")?.unwrap_or(0.0),
                    options.get::<Option<f64>>("originY")?.unwrap_or(0.0),
                    options.get::<Option<f64>>("originZ")?.unwrap_or(0.0),
                ];
                lua.create_userdata(Grid::new(
                    size,
                    origin,
                    options.get::<Option<f64>>("cellSize")?.unwrap_or(1.0),
                    dimensions,
                )?)
            })?,
        )?;
    }
    lua.globals().set("pathfinding", module)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn routes_around_wall_and_detects_unreachable() {
        let mut grid = Grid::new([5, 5, 1], [0.0; 3], 1.0, 2).unwrap();
        for y in 0..4 {
            let index = grid.index([2, y, 0]).unwrap();
            grid.costs[index] = 0.0;
        }
        let path = grid.search(0, 4, 100).unwrap();
        assert_eq!(path.len(), 13);
        assert!(path.iter().all(|&i| grid.costs[i] > 0.0));
        for pair in path.windows(2) {
            let a = grid.cell(pair[0]);
            let b = grid.cell(pair[1]);
            assert_eq!(a[0].abs_diff(b[0]) + a[1].abs_diff(b[1]), 1);
        }
        let index = grid.index([2, 4, 0]).unwrap();
        grid.costs[index] = 0.0;
        assert_eq!(grid.search(0, 4, 100), Err("unreachable"));
    }
    #[test]
    fn volume_path_uses_third_axis_and_has_bounded_search() {
        let mut grid = Grid::new([3, 3, 3], [0.0; 3], 1.0, 3).unwrap();
        for y in 0..3 {
            for z in 0..2 {
                let i = grid.index([1, y, z]).unwrap();
                grid.costs[i] = 0.0;
            }
        }
        let path = grid.search(0, 2, 100).unwrap();
        assert!(path.iter().any(|&i| grid.cell(i)[2] == 2));
        assert_eq!(grid.search(0, 2, 0), Err("search_limit"));
        assert!(Grid::new([usize::MAX, 2, 1], [0.0; 3], 1.0, 2).is_err());
    }
    #[test]
    fn lua_world_coordinates_and_obstacle_updates() -> mlua::Result<()> {
        let lua = Lua::new();
        install(&lua)?;
        lua.load(
            r#"
            local grid = pathfinding.newGrid2D({width=5,height=5,cellSize=10,originX=-20})
            grid:blockBox({x=0,y=0}, {x=10,y=40}, true)
            assert(not grid:isWalkable({x=5,y=5}))
            local path, status = grid:findPath({x=-15,y=5}, {x=25,y=5})
            assert(status == 'ok' and #path > 5)
            assert(path[1].x == -15 and path[#path].x == 25)
            grid:setBlocked({x=2,y=4}, true)
            local missing, reason = grid:findPath({x=-15,y=5}, {x=25,y=5})
            assert(missing == nil and reason == 'unreachable')
            local _, outside = grid:findPath({x=-21,y=5}, {x=25,y=5})
            assert(outside == 'start_outside')
            assert(not pcall(function() grid:setBlocked({x=0.5,y=0},true) end))
        "#,
        )
        .exec()
    }
}

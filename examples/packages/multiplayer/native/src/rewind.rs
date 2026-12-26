//! Lets the host look at the world as a player saw it.
//!
//! `physics3d` asks where entities are, so moving them for a moment is enough.
//! `physics2d` answers from its last step instead. There, whatever is moved is
//! asked about on its own, with the question moved the other way.
use crate::engine::{self, object_id, Field};
use crate::game::*;
use crate::motion::{Pose, CHANNELS};
use neolove::{Result, Value};
use std::collections::HashMap;

type Point = (f64, f64);

/// From where something is for the physics to where it was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shift {
    /// What it turns around, now and then.
    now: Point,
    then: Point,
    turn: f64,
}
fn turned((x, y): Point, angle: f64) -> Point {
    let (sin, cos) = angle.sin_cos();
    (x * cos - y * sin, x * sin + y * cos)
}
impl Shift {
    pub fn new(now: (Point, f64), then: (Point, f64)) -> Self {
        Self {
            now: now.0,
            then: then.0,
            turn: then.1 - now.1,
        }
    }
    fn is_none(&self) -> bool {
        let (x, y) = (self.then.0 - self.now.0, self.then.1 - self.now.1);
        x.abs() + y.abs() < 1e-4 && self.turn.abs() < 1e-6
    }
    /// A place in the past, as a place for the physics.
    fn back(&self, point: Point) -> Point {
        let (x, y) = turned((point.0 - self.then.0, point.1 - self.then.1), -self.turn);
        (x + self.now.0, y + self.now.1)
    }
    fn forth(&self, point: Point) -> Point {
        let (x, y) = turned((point.0 - self.now.0, point.1 - self.now.1), self.turn);
        (x + self.then.0, y + self.then.1)
    }
}

#[derive(Default)]
pub struct Rewound {
    shifts: HashMap<u64, Shift>,
    /// The functions of `physics2d`, and what stands in for them.
    functions: Vec<(&'static str, Value, Value)>,
}

#[derive(Clone, Copy)]
enum Query {
    Ray,
    AllOfRay,
    Cast,
    Circle,
    Box,
    Dot,
}
const QUERIES: [(&str, Query); 6] = [
    ("raycast", Query::Ray),
    ("raycastAll", Query::AllOfRay),
    ("circleCast", Query::Cast),
    ("overlapCircle", Query::Circle),
    ("overlapBox", Query::Box),
    ("overlapPoint", Query::Dot),
];

/// Runs `code` while everything is where `past` says. `now` is where it is.
pub fn run(past: &[(u64, Pose, u8)], now: &[(u64, Pose, u8)], code: &Value) -> Result<Value> {
    let physics = neolove::global("physics2d")
        .ok()
        .filter(|physics| !physics.is_nil());
    let Some(physics) = physics.filter(|_| !past.is_empty()) else {
        return code.call(());
    };
    let shifts = shifts(past, now)?;
    let functions = functions(&physics)?;
    let before = with(|game| {
        let shifts = if game.rewound.shifts.is_empty() {
            shifts
        } else {
            // One inside another: the physics still are where they were at first.
            let outer = &game.rewound.shifts;
            let start = |raw: u64| outer.get(&raw).map(|outer: &Shift| (outer.now, outer.turn));
            let joined = |(raw, shift): (u64, Shift)| match start(raw) {
                Some((now, turn)) => (
                    raw,
                    Shift {
                        now,
                        turn: turn + shift.turn,
                        ..shift
                    },
                ),
                None => (raw, shift),
            };
            let mut all = outer.clone();
            all.extend(shifts.into_iter().map(joined));
            all
        };
        std::mem::replace(&mut game.rewound.shifts, shifts)
    });
    let outermost = before.is_empty();
    let mut result = Ok(());
    if outermost {
        for (name, _, ours) in &functions {
            result = result.and(physics.set(name, ours.clone()));
        }
    }
    let result = result.and_then(|()| code.call(()));
    with(|game| game.rewound.shifts = before);
    if outermost {
        for (name, original, _) in functions {
            physics.set(name, original)?;
        }
    }
    result
}

fn functions(physics: &Value) -> Result<Vec<(&'static str, Value, Value)>> {
    let known = with(|game| game.rewound.functions.clone());
    if !known.is_empty() {
        return Ok(known);
    }
    let mut functions = Vec::new();
    for (name, query) in QUERIES {
        let original = physics.get(name)?;
        let inner = original.clone();
        let every = physics.get("raycastAll")?;
        let ours = engine::callback(move |args| ask(query, &inner, &every, args));
        functions.push((name, original, ours));
    }
    with(|game| game.rewound.functions = functions.clone());
    Ok(functions)
}

fn shifts(past: &[(u64, Pose, u8)], now: &[(u64, Pose, u8)]) -> Result<HashMap<u64, Shift>> {
    const SHAPE: [&str; 10] = [
        "size_x",
        "size_y",
        "scale",
        "rotation_pivot",
        "rotation_pivot_x",
        "rotation_pivot_y",
        "position_pivot",
        "position_pivot_x",
        "position_pivot_y",
        "rotation_pivot_middle",
    ];
    let raws: Vec<u64> = past.iter().map(|(raw, ..)| *raw).collect();
    let mut shapes = vec![
        [
            0.0,
            0.0,
            1.0,
            0.0,
            f64::NAN,
            f64::NAN,
            0.0,
            f64::NAN,
            f64::NAN,
            0.0
        ];
        raws.len()
    ];
    let mut corners = vec![false; raws.len()];
    engine::read_fields(&raws, &SHAPE, |row, column, field| match field {
        Field::Number(number) => shapes[row][column] = number,
        Field::Bool(true) => shapes[row][column] = 0.5,
        Field::Text(name) if name == "center" || name == "middle" => shapes[row][column] = 0.5,
        Field::Text(name) if name == "top_right" => corners[row] = true,
        _ => {}
    })?;
    let mut shifts = HashMap::new();
    for (((raw, then, _), (_, now, _)), (shape, corner)) in
        past.iter().zip(now).zip(shapes.iter().zip(corners))
    {
        // From the entity's position to what its body turns around.
        let arm = |axis: usize| {
            let number = |given: f64, named: f64| if given.is_nan() { named } else { given };
            let middle = shape[3].max(shape[9]);
            let named = if corner && axis == 0 { 1.0 } else { shape[6] };
            let pivot = number(shape[4 + axis], middle) - number(shape[7 + axis], named);
            pivot * shape[axis] * shape[2].max(0.0)
        };
        let arm = (arm(0), arm(1));
        let place = |pose: &Pose| ((pose[0] + arm.0, pose[1] + arm.1), pose[3]);
        let shift = Shift::new(place(now), place(then));
        if !shift.is_none() {
            shifts.insert(*raw, shift);
        }
    }
    Ok(shifts)
}

/// The entity that moves this one: itself, or one that it is a part of.
fn mover(entity: &Value, shifts: &HashMap<u64, Shift>) -> Result<Option<u64>> {
    let mut at = entity.clone();
    for _ in 0..32 {
        let Some(raw) = object_id(&at) else {
            return Ok(None);
        };
        if shifts.contains_key(&raw) {
            return Ok(Some(raw));
        }
        at = at.get("parent")?;
    }
    Ok(None)
}

fn ask(query: Query, original: &Value, every: &Value, args: &[Value]) -> Result<Value> {
    let shifts = with(|game| game.rewound.shifts.clone());
    if shifts.is_empty() {
        return original.call(args.to_vec());
    }
    let number = |index: usize| args.get(index).map_or(0.0, Value::as_f64);
    let hits = |value: Value| {
        if value.is_nil() {
            Ok(Vec::new())
        } else {
            value.values()
        }
    };
    let mut found: Vec<(f64, Value)> = Vec::new();
    let ray = matches!(query, Query::Ray | Query::AllOfRay);
    let overlap = matches!(query, Query::Circle | Query::Box | Query::Dot);

    // What stays where it is.
    if overlap {
        for entity in hits(original.call(args.to_vec())?)? {
            if mover(&entity, &shifts)?.is_none() {
                found.push((0.0, entity));
            }
        }
    } else {
        let mut open = ray;
        if !ray {
            let hit = original.call(args.to_vec())?;
            if !hit.is_nil() {
                open = mover(&hit.get("entity")?, &shifts)?.is_some();
                if !open {
                    found.push((hit.get("distance")?.as_f64(), hit));
                }
            }
        }
        if open {
            let mut along = args.to_vec();
            if !ray {
                // A cast tells only what is first. If that has moved away, the
                // middle of the circle has to say what is behind it.
                let (dx, dy) = (number(3), number(4));
                along = vec![
                    number(0).into(),
                    number(1).into(),
                    dx.into(),
                    dy.into(),
                    dx.hypot(dy).into(),
                    args.get(5).cloned().unwrap_or_default(),
                ];
            }
            for hit in hits(every.call(along)?)? {
                if mover(&hit.get("entity")?, &shifts)?.is_none() {
                    found.push((hit.get("distance")?.as_f64(), hit));
                }
            }
        }
    }

    for (raw, shift) in &shifts {
        let mut moved = args.to_vec();
        let mut put = |index: usize, (x, y): Point| {
            for (index, number) in [(index, x), (index + 1, y)] {
                if let Some(slot) = moved.get_mut(index) {
                    *slot = number.into();
                }
            }
        };
        if let Query::Box = query {
            let half = (number(2) / 2.0, number(3) / 2.0);
            let (x, y) = shift.back((number(0) + half.0, number(1) + half.1));
            put(0, (x - half.0, y - half.1));
            let rotation = number(4) - shift.turn;
            moved.resize(moved.len().max(5), Value::Nil);
            moved[4] = rotation.into();
        } else {
            put(0, shift.back((number(0), number(1))));
            if ray {
                put(2, turned((number(2), number(3)), -shift.turn));
            } else if let Query::Cast = query {
                put(3, turned((number(3), number(4)), -shift.turn));
            }
        }
        if overlap {
            for entity in hits(original.call(moved)?)? {
                if mover(&entity, &shifts)? == Some(*raw) {
                    found.push((0.0, entity));
                }
            }
            continue;
        }
        let list = if ray {
            hits(every.call(moved)?)?
        } else {
            let hit = original.call(moved)?;
            if hit.is_nil() {
                Vec::new()
            } else {
                vec![hit]
            }
        };
        for hit in list {
            if mover(&hit.get("entity")?, &shifts)? != Some(*raw) {
                continue;
            }
            let (x, y) = shift.forth((hit.get("x")?.as_f64(), hit.get("y")?.as_f64()));
            let normal = (hit.get("normal_x")?.as_f64(), hit.get("normal_y")?.as_f64());
            let (normal_x, normal_y) = turned(normal, shift.turn);
            for (key, value) in [
                ("x", x),
                ("y", y),
                ("normal_x", normal_x),
                ("normal_y", normal_y),
            ] {
                hit.set(key, value)?;
            }
            found.push((hit.get("distance")?.as_f64(), hit));
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut found = found.into_iter().map(|(_, value)| value);
    Ok(match query {
        Query::Ray | Query::Cast => found.next().unwrap_or_default(),
        _ => Value::Array(found.collect()),
    })
}

const _: () = assert!(CHANNELS == 7);

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn questions_move_against_the_answers() {
        let shift = Shift::new(((10.0, 20.0), 0.5), ((-3.0, 4.0), 2.0));
        assert_eq!(shift.back((-3.0, 4.0)), (10.0, 20.0));
        let (x, y) = shift.forth(shift.back((7.0, -9.0)));
        assert!((x - 7.0).abs() < 1e-9 && (y + 9.0).abs() < 1e-9);
        assert!(!shift.is_none());
        assert!(Shift::new(((1.0, 2.0), 0.0), ((1.0, 2.0), 0.0)).is_none());
    }
}

//! Reads where a 2D entity is.
//!
//! Every drawable, collider and pointer test needs its entity's transform:
//! about twenty fields of the entity and of each of its parents, most of them
//! unset. They are read straight from the tables. This handles what entities
//! normally look like and leaves the rest, such as metatables and numbers in
//! strings, to the readers in `window.rs`, which also report errors.
use crate::raw_table::{Key, KeySet, RawTable, RawValue, keys};
use mlua::{FromLua, Function, Lua, Table, Value};

/// Levels of a deeper hierarchy are left to the general readers.
pub(crate) const MAX_LEVELS: usize = 32;
/// Levels that need no allocation.
const FEW_LEVELS: usize = 3;

/// The Lua instance a value belongs to, which `mlua` only tells converters.
struct Owner(Lua);

impl FromLua for Owner {
    fn from_lua(_: Value, lua: &Lua) -> mlua::Result<Self> {
        Ok(Self(lua.clone()))
    }
}

/// Load engine code with its own copies of the globals it uses, so that
/// scripts replacing theirs neither slow it down nor change it.
pub(crate) fn load(lua: &Lua, name: &str, source: &str) -> mlua::Result<Function> {
    let environment = lua.create_table()?;
    for name in [
        "buffer",
        "getmetatable",
        "next",
        "setmetatable",
        "string",
        "table",
        "type",
    ] {
        environment.raw_set(name, lua.globals().raw_get::<Value>(name)?)?;
    }
    environment.set_safeenv(true);
    lua.load(source)
        .set_name(name)
        .set_compiler(
            mlua::Compiler::new()
                .set_optimization_level(2)
                .set_debug_level(1),
        )
        .set_environment(environment)
        .into_function()
}

keys! {
    PlacementKeys {
        parent, screen_space,
        x, y, size_x, size_y, rotation, scale,
        anchor_x, anchorX, anchor_y, anchorY,
        pivot_x, pivotX, pivot_y, pivotY,
        position_pivot_x, positionPivotX, position_pivot_y, positionPivotY,
        rotation_pivot_x, rotationPivotX, rotation_pivot_y, rotationPivotY,
        rotation_pivot, rotationPivot, rotation_pivot_middle,
        position_pivot, positionPivot,
    }
}

/// The transform fields of an entity or one of its parents.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Level {
    position: (f32, f32),
    size: (f32, f32),
    rotation: f32,
    scale: f32,
    anchor: (f32, f32),
    position_pivot: (f32, f32),
    rotation_pivot: (f32, f32),
    middle_pivot: bool,
}

impl Level {
    /// `None` if only the general readers can handle the entity.
    pub(crate) fn read(entity: RawTable, keys: &PlacementKeys) -> Option<Self> {
        if !entity.is_plain() {
            return None;
        }
        let number = |key: &Key| entity.get(key).number().map(|number| number as f32);
        let or = |key: &Key, default: f32| match entity.get(key) {
            value if value.is_nil() => Some(default),
            value => value.number().map(|number| number as f32),
        };
        // One of two spellings. The outer `None` is for unusual values.
        let optional = |first: &Key, second: &Key| match entity.get_either(first, second) {
            value if value.is_nil() => Some(None),
            value => value
                .number()
                .filter(|number| number.is_finite())
                .map(|number| Some(number as f32)),
        };
        // A name, which is empty if there is none.
        let name = |first: &Key, second: &Key| match entity.get_either(first, second) {
            value if value.is_nil() => Some(None),
            value => value.text().map(Some),
        };
        let is = |name: &[u8], known: &str| name.eq_ignore_ascii_case(known.as_bytes());

        let anchor_x = optional(&keys.anchor_x, &keys.anchorX)?;
        let anchor_y = optional(&keys.anchor_y, &keys.anchorY)?;
        // `pivot` applies to both unless a more specific one does.
        let pivot_x = optional(&keys.pivot_x, &keys.pivotX)?;
        let pivot_y = optional(&keys.pivot_y, &keys.pivotY)?;
        let position_x = optional(&keys.position_pivot_x, &keys.positionPivotX)?;
        let position_y = optional(&keys.position_pivot_y, &keys.positionPivotY)?;
        let rotation_x = optional(&keys.rotation_pivot_x, &keys.rotationPivotX)?;
        let rotation_y = optional(&keys.rotation_pivot_y, &keys.rotationPivotY)?;
        let position_name = name(&keys.position_pivot, &keys.positionPivot)?;
        let middle_pivot = match name(&keys.rotation_pivot, &keys.rotationPivot)? {
            Some(name) => is(name, "middle") || is(name, "center"),
            None => entity.get(&keys.rotation_pivot_middle).truthy(),
        };
        let scale = or(&keys.scale, 1.0)?;
        Some(Self {
            position: (number(&keys.x)?, number(&keys.y)?),
            size: (number(&keys.size_x)?, number(&keys.size_y)?),
            rotation: or(&keys.rotation, 0.0)?,
            scale: if scale.is_finite() { scale } else { 1.0 },
            anchor: (anchor_x.unwrap_or(0.0), anchor_y.unwrap_or(0.0)),
            position_pivot: match (pivot_x.or(position_x), pivot_y.or(position_y)) {
                (None, None) => match position_name {
                    Some(name) if is(name, "center") => (0.5, 0.5),
                    Some(name) if is(name, "top_right") || is(name, "topright") => (1.0, 0.0),
                    _ => (0.0, 0.0),
                },
                (x, y) => (x.unwrap_or(0.0), y.unwrap_or(0.0)),
            },
            rotation_pivot: match (rotation_x.or(pivot_x), rotation_y.or(pivot_y)) {
                (None, None) if middle_pivot => (0.5, 0.5),
                (x, y) => (x.unwrap_or(0.0), y.unwrap_or(0.0)),
            },
            middle_pivot,
        })
    }

    pub(crate) fn position(&self) -> (f32, f32) {
        self.position
    }

    /// The same level somewhere else.
    pub(crate) fn moved(mut self, x: f32, y: f32, rotation: f32) -> Self {
        self.position = (x, y);
        self.rotation = rotation;
        self
    }

    pub(crate) fn size(&self) -> (f32, f32) {
        self.size
    }

    pub(crate) fn rotation(&self) -> f32 {
        self.rotation
    }

    pub(crate) fn scale(&self) -> f32 {
        self.scale
    }

    /// Fractions of the parent's size.
    pub(crate) fn anchor(&self) -> (f32, f32) {
        self.anchor
    }

    /// Fractions of the entity's size that its position refers to.
    pub(crate) fn position_pivot(&self) -> (f32, f32) {
        self.position_pivot
    }

    /// Fractions of the entity's size that it rotates around.
    pub(crate) fn rotation_pivot(&self) -> (f32, f32) {
        self.rotation_pivot
    }

    /// Whether the named rotation pivot is the middle.
    pub(crate) fn middle_pivot(&self) -> bool {
        self.middle_pivot
    }
}

/// The entity's parent, if it has one. The outer `None` is for unusual values.
pub(crate) fn parent<'a>(
    entity: RawTable<'a>,
    keys: &PlacementKeys,
) -> Option<Option<RawTable<'a>>> {
    match entity.get(&keys.parent) {
        value if value.is_nil() => Some(None),
        value => RawValue::table(value).map(Some),
    }
}

/// Call `with` with the entity's level and then its parents', outermost last.
/// `None` if this reader can't handle one of them.
pub(crate) fn with_levels<T>(entity: &Table, with: impl FnOnce(&[Level]) -> T) -> Option<T> {
    // The key doesn't matter: a raw read of any runs no script.
    let Owner(lua) = entity.raw_get(1).ok()?;
    let keys = PlacementKeys::of(&lua).ok()?;
    let entity = RawTable::new(entity);
    let mut few = [Level::read(entity, &keys)?; FEW_LEVELS];
    let mut count = 1;
    let mut many = Vec::new();
    let mut next = parent(entity, &keys)?;
    while let Some(entity) = next {
        let level = Level::read(entity, &keys)?;
        if count < FEW_LEVELS {
            few[count] = level;
        } else {
            if count == MAX_LEVELS {
                return None;
            }
            if many.is_empty() {
                many.extend(few);
            }
            many.push(level);
        }
        count += 1;
        next = parent(entity, &keys)?;
    }
    Some(with(if many.is_empty() {
        &few[..count]
    } else {
        &many
    }))
}

//! Reads where a 2D entity is, in one call.
//!
//! Every drawable, collider and pointer test needs its entity's transform:
//! about twenty fields of the entity and of each of its parents, most of them
//! unset. Reading a field from Rust costs a call each, so a small Luau
//! function reads them all. It handles what entities normally look like and
//! leaves the rest, such as metatables and numbers in strings, to the readers
//! in `window.rs`, which also report errors.
use mlua::{Buffer, FromLua, Function, Lua, Table, Value};

const MAX_LEVELS: usize = 32;
/// Levels copied out of the buffer without a second read.
const FIRST_LEVELS: usize = 3;
const FIELDS: usize = 13;
/// Bytes `write_level` writes.
pub(crate) const LEVEL: usize = FIELDS * 4;

/// Defines `write_level(entity, out, at)`, which writes a [`Level`] and
/// returns true and the parent, or false if it can't handle the entity. The
/// caller must have checked that the entity has no metatable.
pub(crate) const WRITE_LEVEL: &str = r#"
local lower, writef32 = string.lower, buffer.writef32
local NONE = 0/0

-- The first of two spellings that is set. False if it is not a finite number.
local function optional(first, second)
    if first == nil then
        first = second
        if first == nil then
            return NONE
        end
    end
    return type(first) == "number" and first - first == 0 and first
end

local function write_level(entity, out: buffer, at: number)
    local x, y, w, h = entity.x, entity.y, entity.size_x, entity.size_y
    local rotation, scale, parent = entity.rotation, entity.scale, entity.parent
    if type(x) ~= "number" or type(y) ~= "number" or type(w) ~= "number" or type(h) ~= "number"
        or (rotation ~= nil and type(rotation) ~= "number")
        or (scale ~= nil and type(scale) ~= "number")
        or (parent ~= nil and type(parent) ~= "table")
    then
        return false
    end

    local anchor_x = optional(entity.anchor_x, entity.anchorX)
    local anchor_y = optional(entity.anchor_y, entity.anchorY)
    local pivot_x = optional(entity.pivot_x, entity.pivotX)
    local pivot_y = optional(entity.pivot_y, entity.pivotY)
    local position_x = optional(entity.position_pivot_x, entity.positionPivotX)
    local position_y = optional(entity.position_pivot_y, entity.positionPivotY)
    local rotation_x = optional(entity.rotation_pivot_x, entity.rotationPivotX)
    local rotation_y = optional(entity.rotation_pivot_y, entity.rotationPivotY)
    if not (anchor_x and anchor_y and pivot_x and pivot_y
        and position_x and position_y and rotation_x and rotation_y)
    then
        return false
    end
    -- `pivot` applies to both unless a more specific one does.
    if pivot_x == pivot_x then
        position_x = pivot_x
        if rotation_x ~= rotation_x then
            rotation_x = pivot_x
        end
    end
    if pivot_y == pivot_y then
        position_y = pivot_y
        if rotation_y ~= rotation_y then
            rotation_y = pivot_y
        end
    end

    local flags = 0
    local name = entity.rotation_pivot
    if name == nil then
        name = entity.rotationPivot
    end
    if name == nil then
        if entity.rotation_pivot_middle then
            flags = 1
        end
    elseif type(name) ~= "string" then
        return false
    else
        name = lower(name)
        if name == "middle" or name == "center" then
            flags = 1
        end
    end
    name = entity.position_pivot
    if name == nil then
        name = entity.positionPivot
    end
    if name ~= nil then
        if type(name) ~= "string" then
            return false
        end
        name = lower(name)
        if name == "center" then
            flags += 2
        elseif name == "top_right" or name == "topright" then
            flags += 4
        end
    end

    writef32(out, at, x)
    writef32(out, at + 4, y)
    writef32(out, at + 8, w)
    writef32(out, at + 12, h)
    writef32(out, at + 16, rotation or 0)
    writef32(out, at + 20, scale or 1)
    writef32(out, at + 24, anchor_x)
    writef32(out, at + 28, anchor_y)
    writef32(out, at + 32, position_x)
    writef32(out, at + 36, position_y)
    writef32(out, at + 40, rotation_x)
    writef32(out, at + 44, rotation_y)
    writef32(out, at + 48, flags)
    return true, parent
end
"#;

const READER: &str = r#"
local LEVEL, MAX_LEVELS, out = ...
return function(entity)
    local levels = 0
    repeat
        if getmetatable(entity) ~= nil or levels == MAX_LEVELS then
            return 0
        end
        local supported, parent = write_level(entity, out, levels * LEVEL)
        if not supported then
            return 0
        end
        levels += 1
        entity = parent
    until entity == nil
    return levels
end
"#;

struct Reader {
    read: Function,
    levels: Buffer,
}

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

fn reader(lua: &Lua) -> mlua::Result<Reader> {
    let levels = lua.create_buffer([0; MAX_LEVELS * LEVEL])?;
    let read = load(lua, "=entity_placement", &format!("{WRITE_LEVEL}{READER}"))?
        .call((LEVEL, MAX_LEVELS, &levels))?;
    Ok(Reader { read, levels })
}

/// The transform fields of an entity or one of its parents.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Level([f32; FIELDS]);

impl Level {
    pub(crate) fn position(&self) -> (f32, f32) {
        (self.0[0], self.0[1])
    }

    /// The same level somewhere else.
    pub(crate) fn moved(mut self, x: f32, y: f32, rotation: f32) -> Self {
        self.0[0] = x;
        self.0[1] = y;
        self.0[4] = rotation;
        self
    }

    pub(crate) fn size(&self) -> (f32, f32) {
        (self.0[2], self.0[3])
    }

    pub(crate) fn rotation(&self) -> f32 {
        self.0[4]
    }

    pub(crate) fn scale(&self) -> f32 {
        if self.0[5].is_finite() {
            self.0[5]
        } else {
            1.0
        }
    }

    /// Fractions of the parent's size.
    pub(crate) fn anchor(&self) -> (f32, f32) {
        (
            self.optional(6).unwrap_or(0.0),
            self.optional(7).unwrap_or(0.0),
        )
    }

    /// Fractions of the entity's size that its position refers to.
    pub(crate) fn position_pivot(&self) -> (f32, f32) {
        match (self.optional(8), self.optional(9)) {
            (None, None) if self.flag(2) => (0.5, 0.5),
            (None, None) if self.flag(4) => (1.0, 0.0),
            (x, y) => (x.unwrap_or(0.0), y.unwrap_or(0.0)),
        }
    }

    /// Fractions of the entity's size that it rotates around.
    pub(crate) fn rotation_pivot(&self) -> (f32, f32) {
        match (self.optional(10), self.optional(11)) {
            (None, None) if self.middle_pivot() => (0.5, 0.5),
            (x, y) => (x.unwrap_or(0.0), y.unwrap_or(0.0)),
        }
    }

    /// Whether the named rotation pivot is the middle.
    pub(crate) fn middle_pivot(&self) -> bool {
        self.flag(1)
    }

    fn optional(&self, index: usize) -> Option<f32> {
        Some(self.0[index]).filter(|value| !value.is_nan())
    }

    fn flag(&self, flag: u8) -> bool {
        self.0[12] as u8 & flag != 0
    }
}

/// Call `with` with the entity's level and then its parents', outermost last.
/// `None` if this reader can't handle one of them.
pub(crate) fn with_levels<T>(entity: &Table, with: impl FnOnce(&[Level]) -> T) -> Option<T> {
    // The key doesn't matter: a raw read of any runs no script.
    let Owner(lua) = entity.raw_get(1).ok()?;
    if lua.app_data_ref::<Reader>().is_none() {
        lua.set_app_data(reader(&lua).ok()?);
    }
    let (count, first, rest) = {
        let reader = lua.app_data_ref::<Reader>()?;
        let count = reader.read.call::<usize>(entity).ok()?;
        let first = reader.levels.read_bytes::<{ FIRST_LEVELS * LEVEL }>(0);
        let rest: Vec<Level> = (FIRST_LEVELS..count)
            .map(|index| level(&reader.levels.read_bytes::<LEVEL>(index * LEVEL)))
            .collect();
        (count, first, rest)
    };
    if count == 0 {
        return None;
    }
    let mut levels = [Level([0.0; FIELDS]); FIRST_LEVELS];
    for (level_out, bytes) in levels.iter_mut().zip(first.chunks_exact(LEVEL)) {
        *level_out = level(bytes);
    }
    if rest.is_empty() {
        return Some(with(&levels[..count]));
    }
    let mut all = levels.to_vec();
    all.extend(rest);
    Some(with(&all))
}

/// Read what `write_level` wrote.
pub(crate) fn level(bytes: &[u8]) -> Level {
    Level(std::array::from_fn(|index| {
        f32::from_le_bytes(
            bytes[index * 4..index * 4 + 4]
                .try_into()
                .expect("four bytes"),
        )
    }))
}

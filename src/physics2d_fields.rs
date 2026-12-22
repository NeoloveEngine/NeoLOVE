//! Reads and writes the fields 2D physics needs, one call per entity.
//!
//! A body has about forty of them. Accessing one from Rust costs a call, so
//! small Luau functions handle what components normally look like. The rest,
//! such as metatables, numbers in strings and joints, is left to the readers
//! in `window.rs`, which fill the same structures field by field.
use crate::entity_placement::{LEVEL, Level, WRITE_LEVEL, level, load};
use mlua::{Buffer, Function, Lua, Table};
use std::hash::{Hash, Hasher};

/// Entity and parents read with the fields.
const MAX_LEVELS: usize = 4;
/// A level and the id of its entity.
const LEVEL_STRIDE: usize = LEVEL + 4;
const LEVELS_AT: usize = RigidbodyFields::BYTES + ColliderFields::BYTES + 4;
const BYTES: usize = LEVELS_AT + MAX_LEVELS * LEVEL_STRIDE;

/// Defines a structure of component fields, a Luau function that writes them
/// to a buffer, and the general way of reading them. The value of a number is
/// its default. Flags are false when unset, except where noted.
macro_rules! fields {
    ($(#[$meta:meta])* $name:ident {
        numbers { $($number:ident = $default:literal,)* }
        flags { $($flag:ident,)* }
        flags_on_when_unset { $($on:ident,)* }
        bits { $($bits:ident = $bits_default:literal,)* }
        texts { $($text:ident,)* }
    }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq)]
        #[allow(non_snake_case)]
        pub(crate) struct $name {
            $(pub $number: f32,)*
            $(pub $flag: bool,)*
            $(pub $on: bool,)*
            $(pub $bits: u32,)*
            // A number for each distinct text; 0 when unset.
            $(pub $text: u32,)*
        }

        impl Default for $name {
            fn default() -> Self {
                Self {
                    $($number: $default,)*
                    $($flag: false,)*
                    $($on: true,)*
                    $($bits: $bits_default,)*
                    $($text: 0,)*
                }
            }
        }

        impl $name {
            const BYTES: usize = 4 * [
                $(stringify!($number),)* $(stringify!($flag),)* $(stringify!($on),)*
                $(stringify!($bits),)* $(stringify!($text),)*
            ].len();

            /// Defines `local function NAME(component, out, at)`, which returns
            /// false if a field needs the general way.
            fn reader(name: &str) -> String {
                let mut source = format!("local function {name}(component, out: buffer, at: number)\nlocal value\n");
                let mut at = 0;
                let mut read = |field: &str, code: String| {
                    source += &format!("value = component.{field}\n{}\n", code.replace("OUT", &format!("out, at + {at}")));
                    at += 4;
                };
                $(read(stringify!($number), format!(
                    "if value == nil then value = {} elseif type(value) ~= 'number' then return false end\nwritef32(OUT, value)",
                    stringify!($default),
                ));)*
                $(read(stringify!($flag), "writeu32(OUT, if value then 1 else 0)".to_string());)*
                $(read(stringify!($on), "writeu32(OUT, if value or value == nil then 1 else 0)".to_string());)*
                $(read(stringify!($bits), format!(
                    "if value == nil then value = {} elseif type(value) ~= 'number' or value % 1 ~= 0 \
                     or value < 0 or value > 0xffffffff then return false end\nwriteu32(OUT, value)",
                    stringify!($bits_default),
                ));)*
                $(read(stringify!($text), "if value ~= nil and type(value) ~= 'string' then return false end\n\
                    writeu32(OUT, codes[value or ''] or code(value))".to_string());)*
                debug_assert_eq!(at, Self::BYTES);
                source + "return true\nend\n"
            }

            fn from_bytes(bytes: &[u8]) -> Self {
                let mut words = bytes.chunks_exact(4).map(|word| <[u8; 4]>::try_from(word).expect("four bytes"));
                let mut next = || words.next().expect("a word for each field");
                Self {
                    $($number: f32::from_le_bytes(next()),)*
                    $($flag: u32::from_le_bytes(next()) != 0,)*
                    $($on: u32::from_le_bytes(next()) != 0,)*
                    $($bits: u32::from_le_bytes(next()),)*
                    $($text: u32::from_le_bytes(next()),)*
                }
            }

            /// Read the fields one by one, with every conversion Lua allows.
            #[allow(dead_code, unused_variables)]
            fn read(component: &Table, code: &Function) -> mlua::Result<Self> {
                Ok(Self {
                    $($number: component.get::<f32>(stringify!($number)).unwrap_or($default),)*
                    $($flag: component.get::<bool>(stringify!($flag)).unwrap_or(false),)*
                    $($on: component.get::<Option<bool>>(stringify!($on)).ok().flatten().unwrap_or(true),)*
                    $($bits: component.get::<u32>(stringify!($bits)).unwrap_or($bits_default),)*
                    $($text: match component.get::<String>(stringify!($text)) {
                        Ok(text) => code.call(text)?,
                        Err(_) => 0,
                    },)*
                })
            }
        }
    };
}

#[cfg(not(neolove_2d))]
pub(crate) use fields;

fields! {
    RigidbodyFields {
        numbers {
            mass = 1.0, inertia = 0.0, sleep_epsilon = 1.0,
            velocity_x = 0.0, velocity_y = 0.0, angular_velocity = 0.0,
            max_speed = 0.0, max_angular_speed = 0.0,
            force_x = 0.0, force_y = 0.0, torque = 0.0,
            acceleration_x = 0.0, acceleration_y = 0.0,
            gravity_x = 0.0, gravity_y = 980.0, gravity_scale = 1.0,
            linear_damping = 0.0, angular_damping = 0.0,
            restitution = 0.25, friction = 0.45,
        }
        flags {
            can_sleep, is_kinematic, is_static, freeze_x, freeze_y, freeze_rotation, continuous_collision,
        }
        flags_on_when_unset { collision_enabled, }
        bits {}
        texts { bounds_mode, }
    }
}

fields! {
    ColliderFields {
        numbers {
            restitution = -1.0, friction = -1.0,
            offset_x = 0.0, offset_y = 0.0, size_x = 0.0, size_y = 0.0,
            last_hit_id = -1.0,
        }
        flags { enabled, is_trigger, non_physics, touching, }
        flags_on_when_unset {}
        bits { collision_layer = 1, collision_mask = 0xffff_ffff, }
        texts { shape, triangle_corner, }
    }
}

const READER: &str = r#"
local function had_contacts(collider)
    local collisions, triggers = collider.__prev_collision_ids, collider.__prev_trigger_ids
    return (type(collisions) == "table" and next(collisions) ~= nil)
        or (type(triggers) == "table" and next(triggers) ~= nil)
end

local function read(entity)
    if getmetatable(entity) ~= nil then
        return 0
    end
    local components = entity.components
    if type(components) ~= "table" or getmetatable(components) ~= nil then
        return 0
    end
    local rigidbody, collider
    local index = 1
    local component = components[1]
    while component ~= nil do
        if type(component) ~= "table" or getmetatable(component) ~= nil then
            return 0
        end
        local kind = component.__neolove_component
        if kind == "Rigidbody2D" then
            rigidbody = rigidbody or component
        elseif kind == "Collider2D" then
            collider = collider or component
        elseif kind == "Rope2D" or kind == "Bolt2D" or kind == "LegacyBolt2D" then
            return 0
        end
        index += 1
        component = components[index]
    end
    if (rigidbody and not read_rigidbody(rigidbody, out, 0))
        or (collider and not read_collider(collider, out, COLLIDER_AT))
    then
        return 0
    end
    writeu32(out, LEVELS_AT - 4, if collider and had_contacts(collider) then 1 else 0)
    local levels, at = 0, LEVELS_AT
    repeat
        local id = entity.id
        if getmetatable(entity) ~= nil or levels == MAX_LEVELS
            or type(id) ~= "number" or id % 1 ~= 0 or id < 0 or id > 0xffffffff
        then
            return 0
        end
        local supported, parent = write_level(entity, out, at)
        if not supported then
            return 0
        end
        writeu32(out, at + LEVEL, id)
        at += LEVEL_STRIDE
        levels += 1
        entity = parent
    until entity == nil
    return levels, rigidbody, collider
end

local function write_rigidbody(rigidbody, x, y, angular, grounded, sleeping)
    rigidbody.velocity_x = x
    rigidbody.velocity_y = y
    rigidbody.angular_velocity = angular
    rigidbody.force_x = 0
    rigidbody.force_y = 0
    rigidbody.torque = 0
    rigidbody.grounded = grounded
    rigidbody.is_sleeping = sleeping
end

local function write_pose(entity, x, y, rotation)
    entity.x = x
    entity.y = y
    entity.rotation = rotation
end

local function write_contact(collider, touching, id)
    collider.touching = touching
    collider.last_hit_id = id
end

return read, write_rigidbody, write_pose, write_contact, code, had_contacts
"#;

/// The Luau functions and the buffer they write to.
pub(crate) struct PhysicsAccess {
    read: Function,
    write_rigidbody: Function,
    write_pose: Function,
    write_contact: Function,
    code: Function,
    had_contacts: Function,
    out: Buffer,
    /// The code of "window", a `bounds_mode`.
    window: Vec<(u32, bool)>,
}

/// What physics reads of an entity.
#[derive(Default)]
pub(crate) struct EntityFields {
    pub rigidbody: RigidbodyFields,
    pub collider: ColliderFields,
    /// Whether the collider touched something in the last frame.
    pub had_contacts: bool,
    pub id: usize,
    /// The entity and its parents. Empty if only the general readers can place
    /// it.
    pub levels: Vec<Level>,
    pub parent_ids: Vec<usize>,
}

impl PhysicsAccess {
    pub(crate) fn new(lua: &Lua) -> mlua::Result<Self> {
        let out = lua.create_buffer([0; BYTES])?;
        let source = format!(
            r#"
local LEVEL, MAX_LEVELS, LEVEL_STRIDE, COLLIDER_AT, LEVELS_AT, out = ...
{WRITE_LEVEL}
local writeu32 = buffer.writeu32
-- A number for each distinct text.
local codes, count = {{ [""] = 0 }}, 0
local function code(text)
    if codes[text] == nil then
        count += 1
        codes[text] = count
    end
    return codes[text]
end
{}{}{READER}"#,
            RigidbodyFields::reader("read_rigidbody"),
            ColliderFields::reader("read_collider"),
        );
        let (read, write_rigidbody, write_pose, write_contact, code, had_contacts) =
            load(lua, "=physics2d_fields", &source)?.call((
                LEVEL,
                MAX_LEVELS,
                LEVEL_STRIDE,
                RigidbodyFields::BYTES,
                LEVELS_AT,
                &out,
            ))?;
        Ok(Self {
            read,
            write_rigidbody,
            write_pose,
            write_contact,
            code,
            had_contacts,
            out,
            window: Vec::new(),
        })
    }

    /// Read an entity with physics components: its fields, Rigidbody2D and
    /// Collider2D. `None` if it needs [`Self::read_components`].
    pub(crate) fn read(
        &self,
        entity: &Table,
    ) -> mlua::Result<Option<(EntityFields, Option<Table>, Option<Table>)>> {
        let (levels, rigidbody, collider) = self
            .read
            .call::<(usize, Option<Table>, Option<Table>)>(entity)?;
        if levels == 0 {
            return Ok(None);
        }
        let bytes = self.out.read_bytes::<BYTES>(0);
        let read_word = |bytes: &[u8]| u32::from_le_bytes(bytes.try_into().expect("four bytes"));
        let chain = || bytes[LEVELS_AT..].chunks_exact(LEVEL_STRIDE).take(levels);
        let ids = chain().map(|bytes| read_word(&bytes[LEVEL..]) as usize);
        let fields = EntityFields {
            rigidbody: rigidbody
                .is_some()
                .then(|| RigidbodyFields::from_bytes(&bytes[..RigidbodyFields::BYTES]))
                .unwrap_or_default(),
            collider: collider
                .is_some()
                .then(|| ColliderFields::from_bytes(&bytes[RigidbodyFields::BYTES..LEVELS_AT - 4]))
                .unwrap_or_default(),
            had_contacts: read_word(&bytes[LEVELS_AT - 4..LEVELS_AT]) != 0,
            id: ids.clone().next().expect("an entity has a level"),
            levels: chain().map(|bytes| level(&bytes[..LEVEL])).collect(),
            parent_ids: ids.skip(1).collect(),
        };
        Ok(Some((fields, rigidbody, collider)))
    }

    /// Read components that [`Self::read`] can't.
    pub(crate) fn read_components(
        &self,
        id: usize,
        rigidbody: Option<&Table>,
        collider: Option<&Table>,
    ) -> mlua::Result<EntityFields> {
        Ok(EntityFields {
            id,
            had_contacts: collider
                .map_or(Ok(false), |collider| self.had_contacts.call(collider))?,
            parent_ids: Vec::new(),
            rigidbody: rigidbody.map_or_else(
                || Ok(Default::default()),
                |table| RigidbodyFields::read(table, &self.code),
            )?,
            collider: collider.map_or_else(
                || Ok(Default::default()),
                |table| ColliderFields::read(table, &self.code),
            )?,
            levels: Vec::new(),
        })
    }

    /// Whether the body stays inside the window. Only texts not seen before
    /// are read again.
    pub(crate) fn bounded_by_window(&mut self, rigidbody: &Table, bounds_mode: u32) -> bool {
        if bounds_mode == 0 {
            return false;
        }
        if let Some((_, window)) = self.window.iter().find(|(code, _)| *code == bounds_mode) {
            return *window;
        }
        let window = rigidbody
            .get::<String>("bounds_mode")
            .is_ok_and(|mode| mode.eq_ignore_ascii_case("window"));
        self.window.push((bounds_mode, window));
        window
    }

    /// Report a completed step and clear the forces it used.
    pub(crate) fn write_rigidbody(
        &self,
        rigidbody: &Table,
        velocity: (f32, f32),
        angular_velocity: f32,
        grounded: bool,
        sleeping: bool,
    ) -> mlua::Result<()> {
        self.write_rigidbody.call((
            rigidbody,
            velocity.0,
            velocity.1,
            angular_velocity,
            grounded,
            sleeping,
        ))
    }

    pub(crate) fn write_pose(
        &self,
        entity: &Table,
        x: f32,
        y: f32,
        rotation: f32,
    ) -> mlua::Result<()> {
        self.write_pose.call((entity, x, y, rotation))
    }

    pub(crate) fn write_contact(&self, collider: &Table, hit: Option<usize>) -> mlua::Result<()> {
        self.write_contact
            .call((collider, hit.is_some(), hit.unwrap_or(0)))
    }
}

impl RigidbodyFields {
    /// Hash the fields whose changes need a new physics world.
    pub(crate) fn hash_topology(&self, hasher: &mut impl Hasher) {
        [
            self.is_kinematic,
            self.is_static,
            self.freeze_x,
            self.freeze_y,
            self.freeze_rotation,
            self.collision_enabled,
        ]
        .hash(hasher);
    }
}

impl ColliderFields {
    /// Hash the fields whose changes need a new physics world.
    pub(crate) fn hash_topology(&self, hasher: &mut impl Hasher) {
        [self.enabled, self.is_trigger, self.non_physics].hash(hasher);
        [self.shape, self.triangle_corner].hash(hasher);
        [self.offset_x, self.offset_y, self.size_x, self.size_y]
            .map(f32::to_bits)
            .hash(hasher);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_at_once_matches_reading_field_by_field() {
        let lua = Lua::new();
        let access = PhysicsAccess::new(&lua).expect("functions");
        let names = |source: String| -> Vec<String> {
            source
                .split("component.")
                .skip(1)
                .map(|rest| rest.split_whitespace().next().unwrap().to_string())
                .collect()
        };
        let mut rng = crate::rng::Rng::from_seed(41);
        let values = [
            "nil", "nil", "0", "1", "-3.5", "1e30", "0/0", "2^32", "7", "true", "false", "'box'",
            "'Window'", "'12'", "{}",
        ];
        let (mut handled, mut left) = (0, 0);
        for round in 0..3_000 {
            let mut source = "local r, c = { __neolove_component = 'Rigidbody2D' }, { __neolove_component = 'Collider2D' }\n".to_string();
            // Mostly the right type, so that both ways are exercised.
            for (table, fields) in [
                ("r", names(RigidbodyFields::reader("f"))),
                ("c", names(ColliderFields::reader("f"))),
            ] {
                for field in fields {
                    let is_text =
                        ["shape", "triangle_corner", "bounds_mode"].contains(&field.as_str());
                    let value = match rng.next_u64() % 60 {
                        0 => values[rng.next_u64() as usize % values.len()],
                        1..=20 => "nil",
                        n if is_text => ["'box'", "'circle'", "'window'"][n as usize % 3],
                        n => ["0", "1", "2.5", "7"][n as usize
                            % if field.starts_with("collision_") {
                                2
                            } else {
                                4
                            }],
                    };
                    source += &format!("{table}.{field} = {value}\n");
                }
            }
            source += "return { id = 3, x = 1, y = 2, size_x = 3, size_y = 4, components = { c, r } }, r, c";
            let (entity, rigidbody, collider): (Table, Table, Table) =
                lua.load(&source).eval().expect("entity");
            let expected = access
                .read_components(3, Some(&rigidbody), Some(&collider))
                .expect("fields");
            match access.read(&entity).expect("read") {
                Some((fields, found_rigidbody, found_collider)) => {
                    handled += 1;
                    assert_eq!(
                        (found_rigidbody, found_collider),
                        (Some(rigidbody), Some(collider))
                    );
                    // As text, because NaN is not equal to itself.
                    let text = |fields: &EntityFields| {
                        format!("{:?} {:?}", fields.rigidbody, fields.collider)
                    };
                    assert_eq!(text(&fields), text(&expected), "round {round}: {source}");
                    assert_eq!(fields.levels.len(), 1);
                    assert_eq!((fields.id, fields.parent_ids.len()), (3, 0));
                }
                None => left += 1,
            }
        }
        assert!(
            handled > 1_000 && left > 100,
            "{handled} handled, {left} left"
        );
    }

    #[test]
    fn joints_metatables_and_deep_parents_are_left_to_the_general_readers() {
        let lua = Lua::new();
        let access = PhysicsAccess::new(&lua).expect("functions");
        for (edit, handled) in [
            ("", true),
            ("body.mass = '3'", false),
            (
                "body.mass = 3 table.insert(entity.components, { __neolove_component = 'Rope2D' })",
                false,
            ),
            (
                "table.remove(entity.components) setmetatable(body, {})",
                false,
            ),
            ("setmetatable(body, nil) setmetatable(entity, {})", false),
            ("setmetatable(entity, nil)", true),
            (
                "local e = entity for i = 1, 5 do e.parent = { id = i, x = 0, y = 0, size_x = 0, size_y = 0 } e = e.parent end",
                false,
            ),
            ("entity.parent.parent = nil", true),
        ] {
            let source = format!(
                "body = body or {{ __neolove_component = 'Rigidbody2D', mass = 2 }}
                entity = entity or {{ id = 1, x = 0, y = 0, size_x = 1, size_y = 1, components = {{ body }} }}
                {edit}
                return entity"
            );
            let entity: Table = lua.load(&source).eval().expect("entity");
            assert_eq!(
                access.read(&entity).expect("read").is_some(),
                handled,
                "after `{edit}`"
            );
        }
    }
}

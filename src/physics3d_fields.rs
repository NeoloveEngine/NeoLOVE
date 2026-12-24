//! Reads and writes what 3D physics needs of a body or collider, one call each.
//!
//! A body has about forty of them, and accessing one through the Lua API costs a
//! call, so small Luau functions handle what components and entities normally look like, and leave the rest, such as
//! metatables, meshes and callbacks, to the general code in `core.rs`.
use crate::entity_placement::load;
use crate::render3d::Vec3;
use mlua::{Buffer, Function, Lua, Table};

/// Entity and parents read with the fields.
const MAX_LEVELS: usize = 8;
const LEVEL: usize = 9 * 4;
/// The fields of a body or collider come first, then the id of its entity and
/// one more word.
const ID_AT: usize = BodyFields::BYTES;
const LEVELS_AT: usize = ID_AT + 8;
/// The parent whose body a collider is a part of.
const OWNER_AT: usize = ID_AT - 4;
const BYTES: usize = LEVELS_AT + MAX_LEVELS * LEVEL;
/// How many numbers `write_body` takes.
const WRITTEN: usize = 15;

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

fields! {
    BodyFields {
        numbers {
            mass = 1.0, angular_inertia = 0.0, linear_damping = 0.0, angular_damping = 0.0,
            velocity_x = 0.0, velocity_y = 0.0, velocity_z = 0.0,
            angular_velocity_x = 0.0, angular_velocity_y = 0.0, angular_velocity_z = 0.0,
            gravity_x = 0.0, gravity_y = -9.81, gravity_z = 0.0, gravity_scale = 1.0,
            __force_x = 0.0, __force_y = 0.0, __force_z = 0.0,
            __torque_x = 0.0, __torque_y = 0.0, __torque_z = 0.0,
            max_linear_speed = 0.0, max_angular_speed = 0.0,
        }
        flags {
            enabled, is_static, is_kinematic, continuous_collision, auto_resolve,
            freeze_x, freeze_y, freeze_z, freeze_rotation_x, freeze_rotation_y, freeze_rotation_z,
        }
        flags_on_when_unset {}
        bits {}
        texts {}
    }
}

fields! {
    /// What a contact needs of the body on either side.
    ContactBody {
        numbers { mass = 1.0, velocity_x = 0.0, velocity_y = 0.0, velocity_z = 0.0, }
        flags { enabled, is_static, is_kinematic, freeze_x, freeze_y, freeze_z, }
        flags_on_when_unset {}
        bits {}
        texts {}
    }
}

fields! {
    ColliderFields {
        numbers {
            offset_x = 0.0, offset_y = 0.0, offset_z = 0.0,
            size_x = 1.0, size_y = 1.0, size_z = 1.0, radius = 0.5, height = 1.0,
            friction = 0.5, restitution = 0.0,
        }
        flags { enabled, is_trigger, non_physics, convex, }
        flags_on_when_unset {}
        bits { layer = 1, mask = 0xffff_ffff, }
        texts {}
    }
}

const FUNCTIONS: &str = r#"
local lower, writef32, readf32 = string.lower, buffer.writef32, buffer.readf32
local NONE = 0/0
-- Whether a parent of the entity that `write_levels` last wrote has a body.
local nested
-- The first parent with a body that moves, and how many levels are below it.
local owner, mounted

local function is_simulated(body)
    return body.enabled and not body.is_static and body.auto_resolve
end

-- Write where an entity and its parents are: how many, or 0 if one needs the
-- general way.
local function write_levels(entity)
    local levels, at = 0, LEVELS_AT
    nested = false
    owner, mounted = 0, 0
    repeat
        if type(entity) ~= "table" or getmetatable(entity) ~= nil or levels == MAX_LEVELS then
            return 0
        end
        local x, y, z = entity.x, entity.y, entity.position_z
        local rx, ry, rz = entity.rotation_x, entity.rotation_y, entity.rotation_z
        local sx, sy, sz = entity.scale_x, entity.scale_y, entity.scale_z
        if x == nil then x = NONE elseif type(x) ~= "number" or x - x ~= 0 then return 0 end
        if y == nil then y = NONE elseif type(y) ~= "number" or y - y ~= 0 then return 0 end
        if z == nil then z = NONE elseif type(z) ~= "number" or z - z ~= 0 then return 0 end
        if rx == nil then rx = NONE elseif type(rx) ~= "number" or rx - rx ~= 0 then return 0 end
        if ry == nil then ry = NONE elseif type(ry) ~= "number" or ry - ry ~= 0 then return 0 end
        if rz == nil then rz = NONE elseif type(rz) ~= "number" or rz - rz ~= 0 then return 0 end
        if sx == nil then sx = NONE elseif type(sx) ~= "number" or sx - sx ~= 0 then return 0 end
        if sy == nil then sy = NONE elseif type(sy) ~= "number" or sy - sy ~= 0 then return 0 end
        if sz == nil then sz = NONE elseif type(sz) ~= "number" or sz - sz ~= 0 then return 0 end
        writef32(out, at, x)
        writef32(out, at + 4, y)
        writef32(out, at + 8, z)
        writef32(out, at + 12, rx)
        writef32(out, at + 16, ry)
        writef32(out, at + 20, rz)
        writef32(out, at + 24, sx)
        writef32(out, at + 28, sy)
        writef32(out, at + 32, sz)
        at += LEVEL
        levels += 1
        entity = entity.parent
        if mounted == 0 and type(entity) == "table" then
            local id = rawget(entity, "id")
            local body = bodies[id]
            if body ~= nil then
                nested = true
                if is_simulated(body) then
                    owner, mounted = id, levels
                end
            end
        end
    until entity == nil
    return levels
end

local function write_id(entity)
    local id = entity.id
    if type(id) ~= "number" or id % 1 ~= 0 or id < 0 or id > 0xffffffff then
        return nil
    end
    writeu32(out, ID_AT, id)
    return id
end

-- How many levels a body has. 0 if it needs the general way.
local function read_body(entity, body)
    if getmetatable(entity) ~= nil or getmetatable(body) ~= nil then
        return 0
    end
    local id = write_id(entity)
    if id == nil or not read_body_fields(body, out, 0) then
        return 0
    end
    if bodies[id] ~= body then
        bodies[id] = body
    end
    local levels = write_levels(entity)
    local listens = type(body.onContact) == "function" or type(body.onTrigger) == "function"
    writeu32(out, ID_AT + 4, (if listens then 1 else 0) + (if nested then 2 else 0))
    return levels
end

local function write_motion(body)
    body.velocity_x = readf32(out, 24)
    body.velocity_y = readf32(out, 28)
    body.velocity_z = readf32(out, 32)
    body.angular_velocity_x = readf32(out, 36)
    body.angular_velocity_y = readf32(out, 40)
    body.angular_velocity_z = readf32(out, 44)
    body.__force_x = 0
    body.__force_y = 0
    body.__force_z = 0
    body.__torque_x = 0
    body.__torque_y = 0
    body.__torque_z = 0
end

local function write_body(entity, body)
    entity.x = readf32(out, 0)
    entity.y = readf32(out, 4)
    entity.position_z = readf32(out, 8)
    entity.rotation_x = readf32(out, 12)
    entity.rotation_y = readf32(out, 16)
    entity.rotation_z = readf32(out, 20)
    write_motion(body)
    body.__last_world_x = readf32(out, 48)
    body.__last_world_y = readf32(out, 52)
    body.__last_world_z = readf32(out, 56)
end

-- The body of an entity: nothing, true if its fields were written, or the body
-- itself if they need the general way.
local function read_contact(id)
    local body = bodies[id]
    if body == nil then
        return nil
    end
    return if getmetatable(body) == nil and read_contact_fields(body, out, 0) then true else body
end

local function write_velocity(id, x, y, z)
    local body = bodies[id]
    if body ~= nil then
        body.velocity_x = x
        body.velocity_y = y
        body.velocity_z = z
    end
end

local SHAPES = { sphere = 1, capsule = 2 }

-- How many levels a collider has, or 0 if it needs the general way.
local function read_collider(entity, collider)
    if getmetatable(entity) ~= nil or getmetatable(collider) ~= nil
        or collider.physics_material ~= nil or collider.__mesh_identity ~= nil
    then
        return 0
    end
    local shape = collider.shape
    if shape == nil then
        shape = 0
    elseif type(shape) ~= "string" then
        return 0
    elseif shape == "box" then
        shape = 0
    else
        shape = lower(shape)
        if shape == "mesh" then
            return 0
        end
        shape = SHAPES[shape] or 0
    end
    local components = entity.components
    if type(components) ~= "table" or getmetatable(components) ~= nil then
        return 0
    end
    -- Whether the first body of the entity never moves by itself.
    local fixed = 4
    local own = false
    local index = 1
    local component = components[1]
    while component ~= nil do
        if type(component) ~= "table" or getmetatable(component) ~= nil then
            return 0
        end
        if component.__neolove_component == "Rigidbody3D" then
            own = true
            if component.enabled and not component.is_static and not component.is_kinematic then
                fixed = 0
            end
            break
        end
        index += 1
        component = components[index]
    end
    if not write_id(entity) or not read_collider_fields(collider, out, 0) then
        return 0
    end
    local levels = write_levels(entity)
    if own then
        owner, mounted = 0, 0
    elseif type(owner) ~= "number" or owner % 1 ~= 0 or owner < 0 or owner > 0xffffffff then
        return 0
    end
    writeu32(out, OWNER_AT, owner)
    writeu32(out, ID_AT + 4, shape + fixed + mounted * 8)
    return levels
end

return read_body, write_body, write_motion, read_contact, write_velocity, read_collider, code
"#;

/// Position, rotation and scale of an entity within its parent. NaN when unset.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Level3D(pub [f32; 9]);

pub(crate) struct PhysicsAccess3D {
    read_body: Function,
    write_body: Function,
    write_motion: Function,
    read_contact: Function,
    write_velocity: Function,
    read_collider: Function,
    code: Function,
    out: Buffer,
}

pub(crate) struct BodyRead {
    pub fields: BodyFields,
    pub id: u64,
    /// The entity, its parent and so on.
    pub levels: Vec<Level3D>,
    /// Whether it has a contact or trigger callback.
    pub listens: bool,
    /// Whether a parent has a body, too.
    pub nested: bool,
}

/// What a step gives an entity and its body.
pub(crate) struct BodyWrite {
    /// Place and rotation within the parent.
    pub place: [f32; 6],
    pub velocity: [f32; 3],
    pub angular_velocity: [f32; 3],
    pub world: [f32; 3],
}

/// What a collider's component and entity said, as it was read.
pub(crate) struct ColliderRead {
    bytes: [u8; BYTES],
    levels: usize,
}

impl ColliderRead {
    /// Two reads with the same source make the same collider.
    pub(crate) fn source(&self) -> &[u8] {
        &self.bytes[..LEVELS_AT + self.levels * LEVEL]
    }

    pub(crate) fn fields(&self) -> ColliderFields {
        ColliderFields::from_bytes(&self.bytes[..ColliderFields::BYTES])
    }

    pub(crate) fn id(&self) -> u64 {
        u64::from(word(&self.bytes, ID_AT))
    }

    /// 0 is a box, 1 a sphere and 2 a capsule.
    pub(crate) fn shape(&self) -> u32 {
        word(&self.bytes, ID_AT + 4) & 3
    }

    pub(crate) fn body_is_static(&self) -> bool {
        word(&self.bytes, ID_AT + 4) & 4 != 0
    }

    /// The parent whose body it is a part of, and how many levels are below it.
    pub(crate) fn mount(&self) -> Option<(u64, usize)> {
        let below = word(&self.bytes, ID_AT + 4) as usize >> 3;
        (below > 0).then(|| (u64::from(word(&self.bytes, OWNER_AT)), below))
    }

    pub(crate) fn levels(&self) -> Vec<Level3D> {
        levels(&self.bytes, self.levels)
    }
}

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes"))
}

fn levels(bytes: &[u8], count: usize) -> Vec<Level3D> {
    (0..count)
        .map(|level| {
            Level3D(std::array::from_fn(|field| {
                f32::from_bits(word(bytes, LEVELS_AT + level * LEVEL + field * 4))
            }))
        })
        .collect()
}

impl PhysicsAccess3D {
    /// `bodies` holds the Rigidbody3D of each entity id.
    pub(crate) fn new(lua: &Lua, bodies: &Table) -> mlua::Result<Self> {
        const { assert!(ColliderFields::BYTES <= OWNER_AT && ContactBody::BYTES <= BYTES) };
        let out = lua.create_buffer([0; BYTES])?;
        let source = format!(
            "local LEVEL, MAX_LEVELS, ID_AT, LEVELS_AT, OWNER_AT, out, bodies, globals = ...\n\
             local codes = {{}}\nlocal function code() return 0 end\n\
             local writef32, writeu32 = buffer.writef32, buffer.writeu32\n{}{}{}{FUNCTIONS}",
            BodyFields::reader("read_body_fields"),
            ContactBody::reader("read_contact_fields"),
            ColliderFields::reader("read_collider_fields"),
        );
        let (
            read_body,
            write_body,
            write_motion,
            read_contact,
            write_velocity,
            read_collider,
            code,
        ) = load(lua, "=physics3d_fields", &source)?.call((
            LEVEL,
            MAX_LEVELS,
            ID_AT,
            LEVELS_AT,
            OWNER_AT,
            &out,
            bodies,
            lua.globals(),
        ))?;
        Ok(Self {
            read_body,
            write_body,
            write_motion,
            read_contact,
            write_velocity,
            read_collider,
            code,
            out,
        })
    }

    /// `None` if the body needs the general way.
    pub(crate) fn read_body(&self, entity: &Table, body: &Table) -> mlua::Result<Option<BodyRead>> {
        let count: usize = self.read_body.call((entity, body))?;
        if count == 0 {
            return Ok(None);
        }
        let bytes = self.out.read_bytes::<BYTES>(0);
        Ok(Some(BodyRead {
            fields: BodyFields::from_bytes(&bytes[..BodyFields::BYTES]),
            id: u64::from(word(&bytes, ID_AT)),
            levels: levels(&bytes, count),
            listens: word(&bytes, ID_AT + 4) & 1 != 0,
            nested: word(&bytes, ID_AT + 4) & 2 != 0,
        }))
    }

    /// The same fields one by one, for any body.
    pub(crate) fn read_body_fields(&self, body: &Table) -> mlua::Result<BodyFields> {
        BodyFields::read(body, &self.code)
    }

    /// Report how a body moves and clear the forces that were used.
    pub(crate) fn write_motion(
        &self,
        body: &Table,
        velocity: Vec3,
        angular_velocity: Vec3,
    ) -> mlua::Result<()> {
        let mut bytes = [0; 24];
        let values = [velocity, angular_velocity].map(|value| [value.x, value.y, value.z]);
        for (word, value) in bytes.chunks_exact_mut(4).zip(values.iter().flatten()) {
            word.copy_from_slice(&value.to_le_bytes());
        }
        self.out.write_bytes(24, &bytes);
        self.write_motion.call(body)
    }

    /// Report a completed step and clear the forces it used.
    pub(crate) fn write_body(
        &self,
        entity: &Table,
        body: &Table,
        step: &BodyWrite,
    ) -> mlua::Result<()> {
        let mut bytes = [0; WRITTEN * 4];
        let values = step
            .place
            .iter()
            .chain(&step.velocity)
            .chain(&step.angular_velocity)
            .chain(&step.world);
        for (word, value) in bytes.chunks_exact_mut(4).zip(values) {
            word.copy_from_slice(&value.to_le_bytes());
        }
        self.out.write_bytes(0, &bytes);
        self.write_body.call((entity, body))
    }

    /// The body of another entity, if it has one.
    pub(crate) fn read_contact(&self, id: u64) -> mlua::Result<Option<ContactBody>> {
        match self.read_contact.call::<mlua::Value>(id)? {
            mlua::Value::Table(body) => self.read_contact_body(&body).map(Some),
            mlua::Value::Boolean(_) => Ok(Some(ContactBody::from_bytes(
                &self.out.read_bytes::<{ ContactBody::BYTES }>(0),
            ))),
            _ => Ok(None),
        }
    }

    pub(crate) fn read_contact_body(&self, body: &Table) -> mlua::Result<ContactBody> {
        ContactBody::read(body, &self.code)
    }

    pub(crate) fn write_velocity(&self, id: u64, velocity: [f32; 3]) -> mlua::Result<()> {
        self.write_velocity
            .call((id, velocity[0], velocity[1], velocity[2]))
    }

    /// `None` if the collider needs the general way.
    pub(crate) fn read_collider(
        &self,
        entity: &Table,
        collider: &Table,
    ) -> mlua::Result<Option<ColliderRead>> {
        let levels: usize = self.read_collider.call((entity, collider))?;
        Ok((levels > 0).then(|| {
            let mut bytes = self.out.read_bytes(0);
            // Other reads leave their bytes between the fields and the id.
            bytes[ColliderFields::BYTES..OWNER_AT].fill(0);
            ColliderRead { bytes, levels }
        }))
    }
}

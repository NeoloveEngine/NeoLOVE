//! Reads and writes the fields 2D physics needs.
//!
//! A body has about forty of them. What components normally look like is read
//! straight from the tables. The rest, such as metatables, numbers in strings
//! and joints, is left to the readers in `window.rs`, which fill the same
//! structures field by field.
use crate::entity_placement::{Level, MAX_LEVELS, PlacementKeys, parent};
use crate::raw_table::{Key, KeySet, RawTable, Simple, keys};
use mlua::{Lua, Table};
use std::cell::RefCell;
use std::hash::Hasher;
use std::rc::Rc;

/// Defines a structure of component fields, their keys and two ways of reading
/// them. The value of a number is its default. Flags are false when unset,
/// except where noted.
macro_rules! fields {
    ($(#[$meta:meta])* $name:ident, $keys:ident {
        numbers { $($number:ident = $default:literal,)* }
        flags { $($flag:ident,)* }
        flags_on_when_unset { $($on:ident,)* }
        bits { $($bits:ident = $bits_default:literal,)* }
        texts { $($text:ident,)* }
    }) => {
        keys! {
            $keys { $($number,)* $($flag,)* $($on,)* $($bits,)* $($text,)* }
        }

        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq)]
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
            #[cfg(test)]
            const NAMES: &[&str] = &[
                $(stringify!($number),)* $(stringify!($flag),)* $(stringify!($on),)*
                $(stringify!($bits),)* $(stringify!($text),)*
            ];

            /// `None` if a field needs [`Self::read_converting`].
            fn read(component: RawTable, keys: &$keys, texts: &Texts) -> Option<Self> {
                Some(Self {
                    $($number: match component.get(&keys.$number) {
                        value if value.is_nil() => $default,
                        value => value.number()? as f32,
                    },)*
                    $($flag: component.get(&keys.$flag).truthy(),)*
                    $($on: {
                        let value = component.get(&keys.$on);
                        value.is_nil() || value.truthy()
                    },)*
                    $($bits: match component.get(&keys.$bits) {
                        value if value.is_nil() => $bits_default,
                        value => whole(value.number()?)?,
                    },)*
                    $($text: match component.get(&keys.$text) {
                        value if value.is_nil() => 0,
                        value => texts.code(value.text()?),
                    },)*
                })
            }

            /// Read the fields one by one, with every conversion Lua allows.
            fn read_converting(component: &Table, texts: &Texts) -> Self {
                Self {
                    $($number: component.get::<f32>(stringify!($number)).unwrap_or($default),)*
                    $($flag: component.get::<bool>(stringify!($flag)).unwrap_or(false),)*
                    $($on: component.get::<Option<bool>>(stringify!($on)).ok().flatten().unwrap_or(true),)*
                    $($bits: component.get::<u32>(stringify!($bits)).unwrap_or($bits_default),)*
                    $($text: component
                        .get::<mlua::String>(stringify!($text))
                        .map_or(0, |text| texts.code(&text.as_bytes())),)*
                }
            }
        }
    };
}

/// A number that a `u32` can hold.
fn whole(number: f64) -> Option<u32> {
    (number.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(&number))
        .then_some(number as u32)
}

/// Gives each distinct text a number. There are few: shapes, for example.
#[derive(Default)]
struct Texts(RefCell<Vec<Box<[u8]>>>);

impl Texts {
    fn code(&self, text: &[u8]) -> u32 {
        if text.is_empty() {
            return 0;
        }
        let mut known = self.0.borrow_mut();
        let index = known
            .iter()
            .position(|known| **known == *text)
            .unwrap_or_else(|| {
                known.push(text.into());
                known.len() - 1
            });
        index as u32 + 1
    }

    fn is(&self, code: u32, text: &str) -> bool {
        code.checked_sub(1).is_some_and(|index| {
            self.0.borrow()[index as usize].eq_ignore_ascii_case(text.as_bytes())
        })
    }
}

fields! {
    RigidbodyFields, RigidbodyKeys {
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
    ColliderFields, ColliderKeys {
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

keys! {
    EntityKeys {
        id, x, y, rotation, components, __neolove_component, __neolove_has_physics_components,
        __prev_collision_ids, __prev_trigger_ids, grounded, is_sleeping,
    }
}

keys! {
    /// The callbacks of a Collider2D, each in two spellings.
    EventKeys {
        onCollisionEnter, on_collision_enter, onCollisionStay, on_collision_stay,
        onCollisionExit, on_collision_exit,
        onTriggerEnter, on_trigger_enter, onTriggerStay, on_trigger_stay,
        onTriggerExit, on_trigger_exit,
    }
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

/// One of the entity's components: its one-based position and its address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Found {
    pub index: usize,
    pub address: usize,
}

/// Reads and writes entities with physics components.
pub(crate) struct PhysicsAccess {
    entity: Rc<EntityKeys>,
    placement: Rc<PlacementKeys>,
    rigidbody: Rc<RigidbodyKeys>,
    collider: Rc<ColliderKeys>,
    events: Rc<EventKeys>,
    texts: Texts,
}

impl PhysicsAccess {
    pub(crate) fn new(lua: &Lua) -> mlua::Result<Self> {
        Ok(Self {
            entity: EntityKeys::of(lua)?,
            placement: PlacementKeys::of(lua)?,
            rigidbody: RigidbodyKeys::of(lua)?,
            collider: ColliderKeys::of(lua)?,
            events: EventKeys::of(lua)?,
            texts: Texts::default(),
        })
    }

    pub(crate) fn events(&self) -> &EventKeys {
        &self.events
    }

    /// Whether the entity was given physics components.
    pub(crate) fn is_marked(&self, entity: RawTable) -> bool {
        entity
            .get(&self.entity.__neolove_has_physics_components)
            .truthy()
    }

    /// Ask the processor to load what [`Self::read`] needs of some entities.
    pub(crate) fn prefetch<'a>(&self, entities: impl Iterator<Item = RawTable<'a>> + Clone) {
        entities.clone().for_each(RawTable::prefetch_contents);
        entities
            .filter_map(|entity| entity.get(&self.entity.components).table()?.list())
            .flatten()
            .filter_map(|component| component.table())
            .for_each(RawTable::prefetch_contents);
    }

    /// Read an entity with physics components into `fields`, and return its
    /// first Rigidbody2D and Collider2D. `None` if it needs
    /// [`Self::read_components`].
    pub(crate) fn read(
        &self,
        entity: RawTable,
        fields: &mut EntityFields,
    ) -> Option<(Option<Found>, Option<Found>)> {
        fields.levels.clear();
        fields.parent_ids.clear();
        let components = entity.get(&self.entity.components).table()?;
        if !entity.is_plain() || !components.is_plain() {
            return None;
        }
        let (mut rigidbody, mut collider) = (None, None);
        for (index, component) in components.list()?.enumerate() {
            let component = component.table().filter(|component| component.is_plain())?;
            let kind = component.get(&self.entity.__neolove_component).text();
            let slot = match kind {
                Some(b"Rigidbody2D") => &mut rigidbody,
                Some(b"Collider2D") => &mut collider,
                Some(b"Rope2D" | b"Bolt2D" | b"LegacyBolt2D") => return None,
                _ => continue,
            };
            if slot.is_none() {
                *slot = Some((index + 1, component));
            }
        }
        fields.rigidbody = match rigidbody {
            Some((_, body)) => RigidbodyFields::read(body, &self.rigidbody, &self.texts)?,
            None => RigidbodyFields::default(),
        };
        fields.collider = match collider {
            Some((_, collider)) => ColliderFields::read(collider, &self.collider, &self.texts)?,
            None => ColliderFields::default(),
        };
        fields.had_contacts = collider.is_some_and(|(_, collider)| self.had_contacts(collider));
        fields.id = self.read_id(entity)?;
        fields.levels.push(Level::read(entity, &self.placement)?);
        let mut next = parent(entity, &self.placement)?;
        while let Some(entity) = next {
            if fields.levels.len() == MAX_LEVELS {
                return None;
            }
            fields.levels.push(Level::read(entity, &self.placement)?);
            fields.parent_ids.push(self.read_id(entity)?);
            next = parent(entity, &self.placement)?;
        }
        let found = |found: Option<(usize, RawTable)>| {
            found.map(|(index, component)| Found {
                index,
                address: component.address(),
            })
        };
        Some((found(rigidbody), found(collider)))
    }

    fn read_id(&self, entity: RawTable) -> Option<usize> {
        whole(entity.get(&self.entity.id).number()?).map(|id| id as usize)
    }

    fn had_contacts(&self, collider: RawTable) -> bool {
        [
            &self.entity.__prev_collision_ids,
            &self.entity.__prev_trigger_ids,
        ]
        .into_iter()
        .any(|key| collider.get(key).table().is_some_and(|ids| !ids.is_empty()))
    }

    /// Read components that [`Self::read`] can't.
    pub(crate) fn read_components(
        &self,
        id: usize,
        rigidbody: Option<&Table>,
        collider: Option<&Table>,
    ) -> EntityFields {
        EntityFields {
            id,
            had_contacts: collider.is_some_and(|table| self.had_contacts(RawTable::new(table))),
            rigidbody: rigidbody.map_or_else(Default::default, |table| {
                RigidbodyFields::read_converting(table, &self.texts)
            }),
            collider: collider.map_or_else(Default::default, |table| {
                ColliderFields::read_converting(table, &self.texts)
            }),
            levels: Vec::new(),
            parent_ids: Vec::new(),
        }
    }

    /// Whether the body stays inside the window.
    pub(crate) fn bounded_by_window(&self, rigidbody: &RigidbodyFields) -> bool {
        self.texts.is(rigidbody.bounds_mode, "window")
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
        let keys = &self.rigidbody;
        write(
            rigidbody,
            [
                (&keys.velocity_x, velocity.0.into()),
                (&keys.velocity_y, velocity.1.into()),
                (&keys.angular_velocity, angular_velocity.into()),
                (&keys.force_x, 0.0f32.into()),
                (&keys.force_y, 0.0f32.into()),
                (&keys.torque, 0.0f32.into()),
                (&self.entity.grounded, grounded.into()),
                (&self.entity.is_sleeping, sleeping.into()),
            ],
        )
    }

    pub(crate) fn write_pose(
        &self,
        entity: &Table,
        x: f32,
        y: f32,
        rotation: f32,
    ) -> mlua::Result<()> {
        let keys = &self.entity;
        write(
            entity,
            [
                (&keys.x, x.into()),
                (&keys.y, y.into()),
                (&keys.rotation, rotation.into()),
            ],
        )
    }

    pub(crate) fn write_contact(&self, collider: &Table, hit: Option<usize>) -> mlua::Result<()> {
        let keys = &self.collider;
        write(
            collider,
            [
                (&keys.touching, hit.is_some().into()),
                (&keys.last_hit_id, (hit.unwrap_or(0) as f64).into()),
            ],
        )
    }
}

/// Set fields in order, in place where possible.
fn write<const COUNT: usize>(table: &Table, fields: [(&Key, Simple); COUNT]) -> mlua::Result<()> {
    for (key, value) in fields {
        let raw = RawTable::new(table);
        if raw.is_plain() && raw.replace(key, value) {
            continue;
        }
        match value {
            Simple::Number(number) => table.set(&key.name, number)?,
            Simple::Boolean(boolean) => table.set(&key.name, boolean)?,
        }
    }
    Ok(())
}

impl RigidbodyFields {
    /// Hash the fields whose changes need a new physics world.
    pub(crate) fn hash_topology(&self, hasher: &mut impl Hasher) {
        for flag in [
            self.is_kinematic,
            self.is_static,
            self.freeze_x,
            self.freeze_y,
            self.freeze_rotation,
            self.collision_enabled,
        ] {
            hasher.write_u8(flag.into());
        }
    }
}

impl ColliderFields {
    /// Hash the fields whose changes need a new physics world.
    pub(crate) fn hash_topology(&self, hasher: &mut impl Hasher) {
        for flag in [self.enabled, self.is_trigger, self.non_physics] {
            hasher.write_u8(flag.into());
        }
        hasher.write_u32(self.shape);
        hasher.write_u32(self.triangle_corner);
        for number in [self.offset_x, self.offset_y, self.size_x, self.size_y] {
            hasher.write_u32(number.to_bits());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_at_once_matches_reading_field_by_field() {
        let lua = Lua::new();
        let access = PhysicsAccess::new(&lua).expect("functions");
        let mut rng = crate::rng::Rng::from_seed(41);
        let values = [
            "nil", "nil", "0", "1", "-3.5", "1e30", "0/0", "2^32", "7", "true", "false", "'box'",
            "'Window'", "'12'", "{}",
        ];
        let (mut handled, mut left) = (0, 0);
        for round in 0..3_000 {
            let mut source = "local r, c = { __neolove_component = 'Rigidbody2D' }, { __neolove_component = 'Collider2D' }\n".to_string();
            // Mostly the right type, so that both ways are exercised.
            for (table, fields) in [("r", RigidbodyFields::NAMES), ("c", ColliderFields::NAMES)] {
                for field in fields {
                    let is_text = ["shape", "triangle_corner", "bounds_mode"].contains(field);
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
            let expected = access.read_components(3, Some(&rigidbody), Some(&collider));
            let mut fields = EntityFields::default();
            match access.read(RawTable::new(&entity), &mut fields) {
                Some(found) => {
                    handled += 1;
                    let at = |index, component: &Table| {
                        let address = component.to_pointer() as usize;
                        Some(Found { index, address })
                    };
                    assert_eq!(found, (at(2, &rigidbody), at(1, &collider)));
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
                "local e = entity for i = 1, 40 do e.parent = { id = i, x = 0, y = 0, size_x = 0, size_y = 0 } e = e.parent end",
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
                access
                    .read(RawTable::new(&entity), &mut EntityFields::default())
                    .is_some(),
                handled,
                "after `{edit}`"
            );
        }
    }
}

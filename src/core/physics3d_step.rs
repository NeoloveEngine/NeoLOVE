//! Runs the Rapier world of `Rigidbody3D` once a frame, between the entities'
//! fields and [`World3D`].

use super::{ColliderRegistry3D, colliders_near_body_3d, world_to_local_translation_3d};
use crate::physics3d::world::{
    BodyInput, BodySettings, Pose, Touch, World3D, euler_near, rotation, vec3, vector,
};
use crate::physics3d::{ColliderSweepHit3D, ContactQuality3D};
use crate::physics3d_fields::{BodyFields, BodyWrite, Level3D, PhysicsAccess3D};
use crate::render3d::Vec3;
use crate::window::{GlobalTransform3D, compose_levels_3d, get_global_transform_3d};
use mlua::{Function, Lua, Table, Value};
use rapier3d::na::{Isometry3, UnitQuaternion};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

pub(super) struct Physics3D {
    access: Rc<PhysicsAccess3D>,
    registry: ColliderRegistry3D,
    world: RefCell<Option<World3D>>,
    /// The entities and bodies whose component updated this frame.
    active: RefCell<Vec<(Table, Table)>>,
    /// Character controllers that wait for what they stand on to move.
    characters: RefCell<Vec<(Table, Table, f32)>>,
    moving_characters: Cell<bool>,
    /// Angular impulses for bodies the world doesn't know yet.
    turns: RefCell<HashMap<u64, Vec3>>,
    /// Where each body was put, with its parents, to notice when a script
    /// moves it.
    written: RefCell<HashMap<u64, Vec<Level3D>>>,
    /// Bodies whose `ccd` fields say something.
    swept: RefCell<HashSet<u64>>,
}

struct Moving {
    id: u64,
    entity: Table,
    component: Table,
    fields: BodyFields,
    /// `None` if the entity needs general access.
    levels: Option<Vec<Level3D>>,
    depth: usize,
    /// Whether a parent has a body, too.
    nested: bool,
    listens: bool,
    transform: GlobalTransform3D,
    rotation: UnitQuaternion<f32>,
    swept: Vec<ColliderSweepHit3D>,
    travel: f32,
}

fn locked<T>(_: T) -> mlua::Error {
    mlua::Error::external("3D collider registry lock poisoned")
}

/// How an entity is turned in the world. Angles of parents can't simply be
/// added, as `GlobalTransform3D::euler` does.
pub(super) fn world_euler(transform: &GlobalTransform3D, own: Vec3) -> Vec3 {
    if transform.euler == own {
        return own;
    }
    let angles = matrix_rotation(transform).map(|rotation| {
        let near = transform.euler;
        euler_near(&rotation, [near.x, near.y, near.z])
    });
    match angles {
        Some([x, y, z]) => Vec3::new(x, y, z),
        None => transform.euler,
    }
}

/// The rotation in a matrix. `None` if it mirrors or skews.
fn matrix_rotation(transform: &GlobalTransform3D) -> Option<UnitQuaternion<f32>> {
    let m = transform.model.values;
    let columns = [0, 1, 2].map(|column| {
        rapier3d::na::Vector3::new(m[0][column], m[1][column], m[2][column])
            .try_normalize(1.0e-8)
            .unwrap_or_default()
    });
    let [x, y, z] = columns;
    let straight = [x.dot(&y), y.dot(&z), z.dot(&x)]
        .iter()
        .all(|dot| dot.abs() < 1.0e-3);
    (straight && x.cross(&y).dot(&z) > 0.5).then(|| UnitQuaternion::from_basis_unchecked(&columns))
}

fn difference(left: &UnitQuaternion<f32>, right: &UnitQuaternion<f32>) -> f32 {
    let (left, right) = (left.into_inner(), right.into_inner());
    (left - right).norm().min((left + right).norm())
}

fn same_levels(left: &[Level3D], right: &[Level3D]) -> bool {
    left.len() == right.len()
        && left.iter().zip(right).all(|(left, right)| {
            left.0
                .iter()
                .zip(&right.0)
                .all(|(left, right)| left.to_bits() == right.to_bits())
        })
}

fn number(entity: &Table, field: &str) -> f32 {
    entity
        .get::<f32>(field)
        .ok()
        .filter(|value| value.is_finite())
        .unwrap_or(0.0)
}

fn own_euler(entity: &Table) -> Vec3 {
    Vec3::new(
        number(entity, "rotation_x"),
        number(entity, "rotation_y"),
        number(entity, "rotation_z"),
    )
}

fn finite(x: f32, y: f32, z: f32) -> Vec3 {
    let or_zero = |value: f32| if value.is_finite() { value } else { 0.0 };
    Vec3::new(or_zero(x), or_zero(y), or_zero(z))
}

fn above_zero(value: f32, default: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        default
    }
}

impl Physics3D {
    pub(super) fn new(access: Rc<PhysicsAccess3D>, registry: ColliderRegistry3D) -> Rc<Self> {
        Rc::new(Self {
            access,
            registry,
            world: RefCell::default(),
            active: RefCell::default(),
            characters: RefCell::default(),
            moving_characters: Cell::new(false),
            turns: RefCell::default(),
            written: RefCell::default(),
            swept: RefCell::default(),
        })
    }

    /// Have the world move a body at the end of this frame.
    pub(super) fn activate(&self, entity: &Table, component: &Table) {
        self.active
            .borrow_mut()
            .push((entity.clone(), component.clone()));
    }

    /// Whether to put off a character controller until bodies have moved, so that
    /// it stays on a platform instead of following it a frame late.
    pub(super) fn defer_character(&self, entity: &Table, component: &Table, dt: f32) -> bool {
        let moving = self.world.borrow().is_some() || !self.active.borrow().is_empty();
        if self.moving_characters.get() || !moving {
            return false;
        }
        self.characters
            .borrow_mut()
            .push((entity.clone(), component.clone(), dt));
        true
    }

    /// The change in degrees per second from an angular impulse, or `None` after
    /// keeping the impulse for the next step.
    pub(super) fn turn_from_impulse(&self, id: u64, impulse: Vec3) -> Option<Vec3> {
        let turn = self
            .world
            .borrow()
            .as_ref()
            .and_then(|world| world.turn_from_impulse(id, impulse));
        if turn.is_none() {
            let mut turns = self.turns.borrow_mut();
            let kept = turns.entry(id).or_insert(Vec3::ZERO);
            *kept = kept.add(impulse);
        }
        turn
    }

    pub(super) fn step(&self, lua: &Lua, dt: f32) -> mlua::Result<()> {
        let active = std::mem::take(&mut *self.active.borrow_mut());
        let characters = std::mem::take(&mut *self.characters.borrow_mut());
        if !dt.is_finite() || dt < 0.0 {
            return Err(mlua::Error::external(
                "3D body dt must be finite and non-negative",
            ));
        }
        if active.is_empty() {
            if self.world.borrow_mut().take().is_some() {
                self.registry.lock().map_err(locked)?.forget_changes();
                self.written.borrow_mut().clear();
            }
        } else if dt > 0.0 {
            self.step_bodies(lua, active, dt.min(0.25))?;
        }
        self.moving_characters.set(true);
        let moved = characters
            .into_iter()
            .try_for_each(|(entity, component, dt)| {
                component
                    .get::<Function>("update")?
                    .call::<()>((entity, component, dt))
            });
        self.moving_characters.set(false);
        moved
    }

    fn read(&self, entity: Table, component: Table) -> mlua::Result<Option<Moving>> {
        let quick = self.access.read_body(&entity, &component)?;
        let (id, fields, levels, nested, listens) = match quick {
            Some(read) => (
                read.id,
                read.fields,
                Some(read.levels),
                read.nested,
                read.listens,
            ),
            None => {
                let id = entity
                    .get::<u64>("id")
                    .map_err(|_| mlua::Error::external("3D body entity requires a numeric id"))?;
                let listens = ["onContact", "onTrigger"]
                    .iter()
                    .any(|name| matches!(component.get::<Value>(*name), Ok(Value::Function(_))));
                (
                    id,
                    self.access.read_body_fields(&component)?,
                    None,
                    true,
                    listens,
                )
            }
        };
        // Something may have changed since the component updated.
        if !fields.enabled || fields.is_static || !fields.auto_resolve {
            return Ok(None);
        }
        let transform = match &levels {
            Some(levels) => compose_levels_3d(levels.iter().rev().map(|level| level.0)),
            None => None,
        };
        let transform = match transform {
            Some(transform) => transform,
            None => get_global_transform_3d(&entity)?,
        };
        let place = transform.position;
        if ![place.x, place.y, place.z]
            .iter()
            .all(|value| value.is_finite())
        {
            return Ok(None);
        }
        let own = match &levels {
            Some(levels) => finite(levels[0].0[3], levels[0].0[4], levels[0].0[5]),
            None => own_euler(&entity),
        };
        let depth = match &levels {
            Some(levels) => levels.len(),
            None => {
                let mut depth = 1;
                let mut parent = entity.get::<Option<Table>>("parent").ok().flatten();
                while let Some(next) = parent {
                    depth += 1;
                    parent = next.get::<Option<Table>>("parent").ok().flatten();
                }
                depth
            }
        };
        let rotation = rotation(world_euler(&transform, own));
        Ok(Some(Moving {
            id,
            entity,
            component,
            fields,
            levels,
            depth,
            nested,
            listens,
            transform,
            rotation,
            swept: Vec::new(),
            travel: 0.0,
        }))
    }

    fn input(&self, world: &World3D, body: &Moving) -> BodyInput {
        let fields = &body.fields;
        let pose = Isometry3::from_parts(vector(body.transform.position).into(), body.rotation);
        let unchanged = !body.nested
            && body.levels.as_ref().is_some_and(|levels| {
                self.written
                    .borrow()
                    .get(&body.id)
                    .is_some_and(|written| same_levels(written, levels))
            });
        let (moved, turned) = match world.shown(body.id) {
            Some(shown) if !unchanged => {
                let distance = (shown.translation.vector - pose.translation.vector).norm();
                (
                    distance > 1.0e-6 * (1.0 + pose.translation.vector.norm()),
                    difference(&shown.rotation, &pose.rotation) > 1.0e-5,
                )
            }
            _ => (false, false),
        };
        let scale = fields.gravity_scale;
        BodyInput {
            settings: BodySettings {
                kinematic: fields.is_kinematic,
                mass: above_zero(fields.mass, 1.0),
                inertia: above_zero(fields.angular_inertia, 0.0),
                gravity: finite(
                    fields.gravity_x * scale,
                    fields.gravity_y * scale,
                    fields.gravity_z * scale,
                ),
                linear_damping: above_zero(fields.linear_damping, 0.0),
                angular_damping: above_zero(fields.angular_damping, 0.0),
                max_speed: above_zero(fields.max_linear_speed, 0.0),
                max_turn: above_zero(fields.max_angular_speed, 0.0),
                freeze: [fields.freeze_x, fields.freeze_y, fields.freeze_z],
                freeze_rotation: [
                    fields.freeze_rotation_x,
                    fields.freeze_rotation_y,
                    fields.freeze_rotation_z,
                ],
                continuous: fields.continuous_collision,
            },
            pose,
            moved,
            turned,
            velocity: finite(fields.velocity_x, fields.velocity_y, fields.velocity_z),
            angular_velocity: finite(
                fields.angular_velocity_x,
                fields.angular_velocity_y,
                fields.angular_velocity_z,
            ),
            force: finite(fields.__force_x, fields.__force_y, fields.__force_z),
            torque: finite(fields.__torque_x, fields.__torque_y, fields.__torque_z),
            angular_impulse: self
                .turns
                .borrow_mut()
                .remove(&body.id)
                .unwrap_or(Vec3::ZERO),
            listens: body.listens,
        }
    }

    /// Look at what a fast body will meet this frame, for its `ccd` fields and
    /// for triggers that it crosses between two steps.
    fn sweep(&self, body: &mut Moving, input: &BodyInput, dt: f32) -> mlua::Result<()> {
        let movement = input
            .velocity
            .add(input.settings.gravity.scale(dt))
            .scale(dt);
        body.travel = movement.length_squared().sqrt();
        if body.travel <= 1.0e-8 {
            return Ok(());
        }
        let colliders = colliders_near_body_3d(
            &self.registry,
            body.id,
            movement,
            body.transform.euler,
            body.transform.scale,
        )?;
        for own in colliders
            .iter()
            .filter(|own| own.id == body.id && own.enabled && own.response_enabled)
        {
            body.swept.extend(
                crate::physics3d::sweep_collider_hits(&colliders, own, movement, Some(body.id))
                    .map_err(mlua::Error::external)?,
            );
        }
        body.swept.sort_unstable_by(|left, right| {
            left.distance
                .total_cmp(&right.distance)
                .then_with(|| left.collider_id.cmp(&right.collider_id))
                .then_with(|| left.is_trigger.cmp(&right.is_trigger))
        });
        let mut seen = HashSet::new();
        body.swept
            .retain(|hit| seen.insert((hit.collider_id, hit.is_trigger)));
        if let Some(blocking) = body.blocking().map(|hit| hit.distance) {
            body.swept.retain(|hit| hit.distance <= blocking + 1.0e-3);
        }
        Ok(())
    }

    fn step_bodies(&self, lua: &Lua, active: Vec<(Table, Table)>, dt: f32) -> mlua::Result<()> {
        let known = self.world.borrow_mut().take();
        let mut world = match known {
            Some(world) => world,
            None => {
                self.registry.lock().map_err(locked)?.forget_changes();
                self.written.borrow_mut().clear();
                World3D::new()
            }
        };
        let mut bodies = Vec::with_capacity(active.len());
        let mut seen = HashSet::with_capacity(active.len());
        let mut remade = Vec::new();
        for (entity, component) in active {
            let Some(mut body) = self.read(entity, component)? else {
                continue;
            };
            if !seen.insert(body.id) {
                continue;
            }
            let input = self.input(&world, &body);
            if world.sync_body(body.id, &input, dt) {
                remade.push(body.id);
            }
            if input.settings.continuous && !input.settings.kinematic {
                self.sweep(&mut body, &input, dt)?;
            }
            bodies.push(body);
        }
        for id in world.finish_bodies() {
            self.written.borrow_mut().remove(&id);
            self.swept.borrow_mut().remove(&id);
            remade.push(id);
        }
        world
            .sync_colliders(&mut *self.registry.lock().map_err(locked)?, &remade)
            .map_err(mlua::Error::external)?;
        world.step(dt);

        // Parents first: the place of a child depends on where they went.
        bodies.sort_by_key(|body| body.depth);
        for body in &mut bodies {
            self.write(&mut world, body)?;
        }
        let touches: Vec<Touch> = world.touches().copied().collect();
        *self.world.borrow_mut() = Some(world);

        // Scripts run from here on, and can use physics themselves.
        bodies.sort_by_key(|body| body.id);
        for body in bodies.iter().filter(|body| body.listens) {
            let first = touches.partition_point(|touch| touch.body < body.id);
            let own = touches[first..]
                .iter()
                .take_while(|touch| touch.body == body.id);
            body.report(lua, own)?;
        }
        Ok(())
    }

    fn write(&self, world: &mut World3D, body: &mut Moving) -> mlua::Result<()> {
        let Some(output) = world.output(body.id) else {
            return Ok(());
        };
        let mut swept = self.swept.borrow_mut();
        let clear = !body.fields.continuous_collision && swept.remove(&body.id);
        if body.fields.continuous_collision {
            swept.insert(body.id);
        }
        drop(swept);
        if clear || body.fields.continuous_collision {
            body.write_sweep()?;
        }
        // The parent of a nested body may have taken it along.
        let own_motion = !body.fields.is_kinematic || output.moved;
        if !output.moved && !(body.nested && own_motion) {
            let fields = &body.fields;
            let pushed = [
                fields.__force_x,
                fields.__force_y,
                fields.__force_z,
                fields.__torque_x,
                fields.__torque_y,
                fields.__torque_z,
            ];
            let input = finite(fields.velocity_x, fields.velocity_y, fields.velocity_z);
            let turn = finite(
                fields.angular_velocity_x,
                fields.angular_velocity_y,
                fields.angular_velocity_z,
            );
            // A body at rest needs nothing.
            if input != output.velocity
                || turn != output.angular_velocity
                || pushed.iter().any(|value| *value != 0.0)
            {
                self.access.write_motion(
                    &body.component,
                    output.velocity,
                    output.angular_velocity,
                )?;
            }
            if !body.nested
                && let Some(levels) = &body.levels
            {
                self.written.borrow_mut().insert(body.id, levels.clone());
            }
            return Ok(());
        }
        let pose = output.pose;

        let parent = if body.nested {
            body.transform = get_global_transform_3d(&body.entity)?;
            body.rotation = rotation(world_euler(&body.transform, own_euler(&body.entity)));
            match body.entity.get::<Option<Table>>("parent")? {
                Some(parent) => Some((get_global_transform_3d(&parent)?, own_euler(&parent))),
                None => None,
            }
        } else {
            body.levels.as_ref().and_then(|levels| {
                let [x, y, z] =
                    [3, 4, 5].map(|index| levels.get(1).map_or(0.0, |own| own.0[index]));
                let above = levels[1..].iter().rev().map(|level| level.0);
                Some((compose_levels_3d(above)?, finite(x, y, z)))
            })
        };
        let mut place = match &body.levels {
            Some(levels) if !body.nested => std::array::from_fn(|index| match levels[0].0[index] {
                value if value.is_nan() => 0.0,
                value => value,
            }),
            _ => [
                "x",
                "y",
                "position_z",
                "rotation_x",
                "rotation_y",
                "rotation_z",
            ]
            .map(|field| number(&body.entity, field)),
        };
        let delta = vec3(&pose.translation.vector).sub(body.transform.position);
        let delta =
            world_to_local_translation_3d(parent.as_ref().map(|(parent, _)| parent), delta)?;
        place[0] += delta.x;
        place[1] += delta.y;
        place[2] += delta.z;
        if difference(&pose.rotation, &body.rotation) > 1.0e-7 {
            let local = match &parent {
                Some((parent, own)) => {
                    rotation(world_euler(parent, *own)).inverse() * pose.rotation
                }
                None => pose.rotation,
            };
            let angles = euler_near(&local, [place[3], place[4], place[5]]);
            place[3..].copy_from_slice(&angles);
        }
        let world_place = vec3(&pose.translation.vector);
        self.access.write_body(
            &body.entity,
            &body.component,
            &BodyWrite {
                place,
                velocity: [output.velocity.x, output.velocity.y, output.velocity.z],
                angular_velocity: [
                    output.angular_velocity.x,
                    output.angular_velocity.y,
                    output.angular_velocity.z,
                ],
                world: [world_place.x, world_place.y, world_place.z],
            },
        )?;

        let own = Vec3::new(place[3], place[4], place[5]);
        let transform = match &mut body.levels {
            Some(levels) if !body.nested => {
                levels[0].0[..6].copy_from_slice(&place);
                self.written.borrow_mut().insert(body.id, levels.clone());
                compose_levels_3d(levels.iter().rev().map(|level| level.0))
            }
            _ => Some(get_global_transform_3d(&body.entity)?),
        };
        let transform = transform.unwrap_or(body.transform);
        let euler = world_euler(&transform, own);
        let turned = rotation(euler);
        world.set_shown(
            body.id,
            Pose::from_parts(vector(transform.position).into(), turned),
        );
        self.registry
            .lock()
            .map_err(locked)?
            .place_entity(body.id, |collider| {
                let local = rotation(collider.transform.euler).inverse() * vector(collider.offset);
                collider.offset = vec3(&(turned * local));
                collider.transform.position = transform.position.add(collider.offset);
                collider.transform.euler = euler;
            });
        Ok(())
    }
}

impl Moving {
    fn blocking(&self) -> Option<&ColliderSweepHit3D> {
        self.swept
            .iter()
            .find(|hit| !hit.is_trigger && hit.response_enabled)
    }

    fn time_fraction(&self, hit: &ColliderSweepHit3D) -> f32 {
        (hit.distance / self.travel.max(1.0e-8)).clamp(0.0, 1.0)
    }

    fn write_sweep(&self) -> mlua::Result<()> {
        let body = &self.component;
        let hit = self.blocking();
        body.set("ccd_hit", hit.is_some())?;
        body.set("ccd_hit_count", self.swept.len())?;
        body.set("ccd_entity_id", hit.map(|hit| hit.collider_id))?;
        body.set("ccd_distance", hit.map_or(0.0, |hit| hit.distance))?;
        body.set(
            "ccd_time_fraction",
            hit.map_or(1.0, |hit| self.time_fraction(hit)),
        )?;
        let normal = hit.map_or(Vec3::ZERO, |hit| hit.normal);
        body.set("ccd_normal_x", normal.x)?;
        body.set("ccd_normal_y", normal.y)?;
        body.set("ccd_normal_z", normal.z)?;
        body.set("ccd_quality", hit.map(|hit| hit.quality.as_str()))
    }

    /// Call `onContact` and `onTrigger` once for everything the body touches.
    fn report<'a>(&self, lua: &Lua, touches: impl Iterator<Item = &'a Touch>) -> mlua::Result<()> {
        let mut seen = HashSet::new();
        let blocking = self.blocking().map(|hit| hit.collider_id);
        for hit in &self.swept {
            seen.insert((hit.collider_id, hit.is_trigger));
            let touch = Touch {
                body: self.id,
                other: hit.collider_id,
                normal: hit.normal.scale(-1.0),
                penetration: 0.0,
                point: hit.position,
                trigger: hit.is_trigger,
                exact: hit.quality == ContactQuality3D::Exact,
                solid: !hit.is_trigger && blocking == Some(hit.collider_id),
            };
            self.call(lua, &touch, Some((hit.distance, self.time_fraction(hit))))?;
        }
        for touch in touches {
            if !seen.contains(&(touch.other, touch.trigger)) {
                self.call(lua, touch, None)?;
            }
        }
        Ok(())
    }

    fn call(&self, lua: &Lua, touch: &Touch, swept: Option<(f32, f32)>) -> mlua::Result<()> {
        let name = if touch.trigger {
            "onTrigger"
        } else {
            "onContact"
        };
        let Ok(Value::Function(callback)) = self.component.get::<Value>(name) else {
            return Ok(());
        };
        let value = lua.create_table()?;
        value.set("self_id", self.id)?;
        value.set("other_id", touch.other)?;
        value.set("normal_x", touch.normal.x)?;
        value.set("normal_y", touch.normal.y)?;
        value.set("normal_z", touch.normal.z)?;
        value.set("penetration", touch.penetration)?;
        value.set("x", touch.point.x)?;
        value.set("y", touch.point.y)?;
        value.set("z", touch.point.z)?;
        value.set("is_trigger", touch.trigger)?;
        value.set("exact", touch.exact)?;
        let quality = if touch.exact {
            ContactQuality3D::Exact
        } else {
            ContactQuality3D::Bounds
        };
        value.set("quality", quality.as_str())?;
        value.set("can_resolve", touch.solid)?;
        value.set("continuous", swept.is_some())?;
        if let Some((distance, fraction)) = swept {
            value.set("distance", distance)?;
            value.set("time_fraction", fraction)?;
        }
        callback.call::<()>(value)
    }
}

/// Move the 3D bodies of a game, and what stands on them.
pub(crate) fn step_physics_3d(lua: &Lua, dt: f32) -> mlua::Result<()> {
    let physics = lua
        .app_data_ref::<Rc<Physics3D>>()
        .map(|physics| Rc::clone(&physics));
    match physics {
        Some(physics) => physics.step(lua, dt),
        None => Ok(()),
    }
}

#[cfg(test)]
#[path = "physics3d_tests.rs"]
mod tests;

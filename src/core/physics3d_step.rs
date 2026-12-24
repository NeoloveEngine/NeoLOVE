//! Runs the Rapier world of `Rigidbody3D` once a frame, between the entities'
//! fields and [`World3D`].

use super::{ColliderRegistry3D, colliders_near_body_3d, world_to_local_translation_3d};
use crate::physics3d::world::joints::{JointFrame, JointKind, JointPlace, JointSettings};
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
    /// The Rigidbody3D of each entity id.
    bodies: Table,
    world: RefCell<Option<World3D>>,
    /// The entities and bodies whose component updated this frame.
    active: RefCell<Vec<(Table, Table)>>,
    /// The entities and joints whose component updated this frame.
    joints: RefCell<Vec<(Table, Table)>>,
    /// The entities that joints found by name.
    named: RefCell<HashMap<usize, (String, Table)>>,
    /// How long the last frame was.
    frame: Cell<f32>,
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

/// How an entity is turned in the world. `GlobalTransform3D::euler` ignores
/// scale, but two mirrored axes are half a turn, too.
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
    pub(super) fn new(
        access: Rc<PhysicsAccess3D>,
        registry: ColliderRegistry3D,
        bodies: Table,
    ) -> Rc<Self> {
        Rc::new(Self {
            access,
            registry,
            bodies,
            joints: RefCell::default(),
            named: RefCell::default(),
            frame: Cell::new(1.0 / 60.0),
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

    /// Have a joint hold its bodies this frame.
    pub(super) fn activate_joint(&self, entity: &Table, component: &Table) {
        self.joints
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
        let joints = std::mem::take(&mut *self.joints.borrow_mut());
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
            self.step_bodies(lua, active, joints, dt.min(0.25))?;
        }
        if dt > 0.0 {
            self.frame.set(dt);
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
        let mut colliders = colliders_near_body_3d(
            &self.registry,
            body.id,
            movement,
            body.transform.euler,
            body.transform.scale,
        )?;
        // Its own children are not in the way.
        colliders.retain(|other| other.id == body.id || other.body() != body.id);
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
        for hit in body.swept.iter_mut().filter(|hit| !hit.is_trigger) {
            if let Some(other) = colliders.iter().find(|other| other.id == hit.collider_id) {
                hit.collider_id = other.body();
            }
        }
        let mut seen = HashSet::new();
        body.swept
            .retain(|hit| seen.insert((hit.collider_id, hit.is_trigger)));
        if let Some(blocking) = body.blocking().map(|hit| hit.distance) {
            body.swept.retain(|hit| hit.distance <= blocking + 1.0e-3);
        }
        Ok(())
    }

    fn step_bodies(
        &self,
        lua: &Lua,
        active: Vec<(Table, Table)>,
        joints: Vec<(Table, Table)>,
        dt: f32,
    ) -> mlua::Result<()> {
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
        for (entity, component) in &joints {
            self.sync_joint(&mut world, entity, component)?;
        }
        world.finish_joints();
        let live: HashSet<usize> = joints
            .iter()
            .map(|(_, joint)| joint.to_pointer() as usize)
            .collect();
        self.named.borrow_mut().retain(|key, _| live.contains(key));
        world.step(dt);

        // Parents first: the place of a child depends on where they went.
        bodies.sort_by_key(|body| body.depth);
        for body in &mut bodies {
            self.write(&mut world, body)?;
        }
        let touches: Vec<Touch> = world.touches().copied().collect();
        let mut broken = Vec::new();
        for (_, component) in &joints {
            if self.write_joint(&world, component)? {
                broken.push(component);
            }
        }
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
        for joint in broken {
            if let Ok(Value::Function(callback)) = joint.get::<Value>("onBreak") {
                callback.call::<()>(joint)?;
            }
        }
        Ok(())
    }

    /// The nearest entity from `entity` upwards whose body is simulated.
    fn holder(&self, world: &World3D, entity: Option<Table>) -> mlua::Result<Option<(u64, Table)>> {
        let mut next = entity;
        while let Some(entity) = next {
            if let Ok(id) = entity.get::<u64>("id")
                && world.shown(id).is_some()
                && self.bodies.raw_get::<Option<Table>>(id)?.is_some()
            {
                return Ok(Some((id, entity)));
            }
            next = entity.get::<Option<Table>>("parent").ok().flatten();
        }
        Ok(None)
    }

    /// The entity a joint is connected to, which it can give by name.
    fn connected_entity(&self, entity: &Table, joint: &Table) -> mlua::Result<Option<Table>> {
        if let Ok(Some(connected)) = joint.get::<Option<Table>>("connected_entity") {
            return Ok(Some(connected));
        }
        let name = joint.get::<String>("connected_name").unwrap_or_default();
        if name.is_empty() {
            return Ok(None);
        }
        let key = joint.to_pointer() as usize;
        if let Some((known, found)) = self.named.borrow().get(&key)
            && *known == name
        {
            return Ok(Some(found.clone()));
        }
        // Look nearby first, so that copies of a prefab find their own parts.
        let mut above = Some(entity.clone());
        while let Some(next) = above {
            if let Some(found) = find_below(&next, &name)? {
                let known = (name, found.clone());
                self.named.borrow_mut().insert(key, known);
                return Ok(Some(found));
            }
            above = next.get::<Option<Table>>("parent").ok().flatten();
        }
        Err(mlua::Error::external(format!(
            "Joint3D: there is no entity named {name:?} to connect to"
        )))
    }

    fn sync_joint(&self, world: &mut World3D, entity: &Table, joint: &Table) -> mlua::Result<()> {
        if !joint.get::<bool>("enabled").unwrap_or(true)
            || joint.get::<bool>("broken").unwrap_or(false)
        {
            return Ok(());
        }
        let kind = joint.get::<String>("kind").unwrap_or_default();
        let kind = JointKind::parse(&kind).ok_or_else(|| {
            mlua::Error::external(format!(
                "Joint3D kind must be ball, hinge, slider, fixed, rope or spring, not {kind:?}"
            ))
        })?;
        let Some((body, holder)) = self.holder(world, Some(entity.clone()))? else {
            return Ok(());
        };
        let connected = self.connected_entity(entity, joint)?;
        if connected.as_ref().is_some_and(|connected| {
            connected
                .raw_get::<bool>("__neolove_deleting")
                .unwrap_or(false)
        }) {
            return Ok(());
        }
        // A body can't be joined to itself.
        let other = match &connected {
            Some(connected) => self.holder(world, Some(connected.clone()))?,
            None => self.holder(world, holder.get::<Option<Table>>("parent").ok().flatten())?,
        };
        let other = other.map(|(id, _)| id).filter(|other| *other != body);
        let fields = [
            "anchor_x",
            "anchor_y",
            "anchor_z",
            "axis_x",
            "axis_y",
            "axis_z",
            "connected_anchor_x",
            "connected_anchor_y",
            "connected_anchor_z",
        ]
        .map(|field| number(joint, field));
        let at_least_zero = |field: &str| above_zero(number(joint, field), 0.0);
        let force = at_least_zero("max_motor_force");
        let use_spring = joint.get::<bool>("use_spring").unwrap_or(false);
        let settings = JointSettings {
            limits: joint
                .get::<bool>("use_limits")
                .unwrap_or(false)
                .then(|| [number(joint, "lower_limit"), number(joint, "upper_limit")]),
            motor: (force > 0.0).then(|| [number(joint, "motor_speed"), force]),
            spring: (use_spring || kind == JointKind::Spring).then(|| {
                [
                    number(joint, "target"),
                    at_least_zero("stiffness"),
                    at_least_zero("damping"),
                ]
            }),
            length: at_least_zero("length"),
            contacts: joint.get::<bool>("contacts_enabled").unwrap_or(false),
        };
        let key = joint.to_pointer() as usize;
        let place = JointPlace {
            body,
            other,
            kind,
            fields,
        };
        if !world.joint_is_new(key, &place) {
            world.update_joint(key, settings);
            return Ok(());
        }
        let transform = get_global_transform_3d(entity)?;
        let at = |transform: &GlobalTransform3D, [x, y, z]: [f32; 3]| {
            let offset = transform.model.transform_direction(Vec3::new(x, y, z));
            transform.position.add(offset)
        };
        let [ax, ay, az, dx, dy, dz, cx, cy, cz] = fields;
        let far = match &connected {
            Some(connected) => at(&get_global_transform_3d(connected)?, [cx, cy, cz]),
            None => match other.and_then(|other| world.shown(other)) {
                Some(pose) => vec3(&(pose * rapier3d::na::Point3::new(cx, cy, cz)).coords),
                None => Vec3::new(cx, cy, cz),
            },
        };
        let turned = rotation(world_euler(&transform, own_euler(entity)));
        let frame = JointFrame {
            anchor: at(&transform, [ax, ay, az]),
            axis: vec3(&(turned * vector(Vec3::new(dx, dy, dz)))),
            other_anchor: far,
        };
        world.add_joint(key, place, settings, &frame);
        Ok(())
    }

    /// Report how a joint is doing. Returns whether it just broke.
    fn write_joint(&self, world: &World3D, joint: &Table) -> mlua::Result<bool> {
        let Some(state) = world.joint_state(joint.to_pointer() as usize) else {
            return Ok(false);
        };
        joint.set("position", state.position)?;
        joint.set("force", state.force)?;
        let strength = above_zero(number(joint, "break_force"), 0.0);
        let broken = strength > 0.0 && state.force > strength;
        if broken {
            joint.set("broken", true)?;
        }
        Ok(broken)
    }

    /// Push a body that a character walked into. The push has at most `force`,
    /// and stops when the body is as fast as the character.
    pub(super) fn push(
        &self,
        lua: &Lua,
        hit: &crate::physics3d::CapsuleSweepHit3D,
        id: u64,
        wanted: Vec3,
        force: f32,
    ) -> mlua::Result<()> {
        let Some(body) = self.bodies.raw_get::<Option<Table>>(id)? else {
            return Ok(());
        };
        if super::body_immovable(&body) || !super::body_simulated_3d(&body) {
            return Ok(());
        }
        let seconds = self.frame.get();
        let level = Vec3::new(-hit.normal.x, 0.0, -hit.normal.z);
        let length = level.length_squared().sqrt();
        // Something underfoot isn't pushed.
        if length < 0.7 || seconds <= 0.0 {
            return Ok(());
        }
        let toward = level.scale(1.0 / length);
        let dot = |left: Vec3, right: Vec3| left.x * right.x + left.y * right.y + left.z * right.z;
        let speed = dot(wanted, toward) / seconds;
        let velocity = Vec3::new(
            number(&body, "velocity_x"),
            number(&body, "velocity_y"),
            number(&body, "velocity_z"),
        );
        let missing = speed - dot(velocity, toward);
        if missing <= 0.0 {
            return Ok(());
        }
        let mass = above_zero(number(&body, "mass"), 1.0);
        let impulse = toward.scale((missing * mass).min(force * seconds));
        let table =
            |value: Vec3| lua.create_table_from([("x", value.x), ("y", value.y), ("z", value.z)]);
        body.get::<Function>("addImpulse")?
            .call::<()>((&body, table(impulse)?))?;
        // Off the middle, it turns as well.
        let pose = self
            .world
            .borrow()
            .as_ref()
            .and_then(|world| world.shown(id));
        if let Some(pose) = pose {
            let arm = hit.position.sub(vec3(&pose.translation.vector));
            let turn = Vec3::new(0.0, arm.z * impulse.x - arm.x * impulse.z, 0.0);
            body.get::<Function>("addAngularImpulse")?
                .call::<()>((&body, table(turn)?))?;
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
        let mut registry = self.registry.lock().map_err(locked)?;
        registry.place_entity(body.id, |collider| {
            let local = rotation(collider.transform.euler).inverse() * vector(collider.offset);
            collider.offset = vec3(&(turned * local));
            collider.transform.position = transform.position.add(collider.offset);
            collider.transform.euler = euler;
        });
        let place = Pose::from_parts(vector(transform.position).into(), turned);
        for (key, mount) in world.mounted(body.id) {
            registry.place(key, |collider| {
                let pose = place * mount;
                let old = collider.transform.euler;
                let local = rotation(old).inverse() * vector(collider.offset);
                let [x, y, z] = euler_near(&pose.rotation, [old.x, old.y, old.z]);
                collider.offset = vec3(&(pose.rotation * local));
                collider.transform.position = vec3(&pose.translation.vector);
                collider.transform.euler = Vec3::new(x, y, z);
            });
        }
        Ok(())
    }
}

fn find_below(entity: &Table, name: &str) -> mlua::Result<Option<Table>> {
    let mut left = vec![entity.clone()];
    while let Some(next) = left.pop() {
        if next.get::<String>("name").is_ok_and(|own| own == name) {
            return Ok(Some(next));
        }
        if let Ok(children) = next.get::<Table>("children") {
            left.extend(children.sequence_values::<Table>().filter_map(Result::ok));
        }
    }
    Ok(None)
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
                collider: hit.collider_id,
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
        value.set("collider_id", touch.collider)?;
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

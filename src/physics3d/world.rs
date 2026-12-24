//! The Rapier world behind `Rigidbody3D`.
//!
//! It advances in steps of [`STEP`], whatever the frame rate is. The last step of
//! a frame may reach past the end of the frame, and what a frame shows is the
//! place in between, so motion is smooth and nothing lags behind.

use super::{
    Collider3D, ColliderRegistry, ColliderShape3D, MeshCollider3D, Physics3dError, Physics3dResult,
};
use crate::render3d::Vec3;
use rapier3d::na::{Isometry3, Point3, Quaternion, Translation3, UnitQuaternion, Vector3};
use rapier3d::parry;
use rapier3d::parry::shape::TriMeshFlags;
use rapier3d::prelude as rapier;
use std::collections::{BTreeMap, HashMap};

pub(crate) mod joints;

/// Seconds that one step takes.
pub(crate) const STEP: f32 = 1.0 / 60.0;
/// A kinematic body that a script moves faster than this, in units per second,
/// jumps there instead of pushing everything on the way.
const JUMP_SPEED: f32 = 100.0;
/// Bodies slower than this for two seconds rest until something disturbs them.
const REST_SPEED: f32 = 0.02;
const REST_TURN: f32 = 0.02;
const SOLVER_ITERATIONS: usize = 6;

pub(crate) type Pose = Isometry3<f32>;

pub(crate) fn vector(value: Vec3) -> Vector3<f32> {
    Vector3::new(value.x, value.y, value.z)
}

pub(crate) fn vec3(value: &Vector3<f32>) -> Vec3 {
    Vec3::new(value.x, value.y, value.z)
}

/// The rotation of an entity's `rotation_x`, `rotation_y` and `rotation_z`.
pub(crate) fn rotation(euler: Vec3) -> UnitQuaternion<f32> {
    UnitQuaternion::from_euler_angles(
        euler.x.to_radians(),
        euler.y.to_radians(),
        euler.z.to_radians(),
    )
}

/// The angles that describe `rotation` and are closest to `near`, so that they
/// neither jump at 180° nor at 90° of pitch.
pub(crate) fn euler_near(rotation: &UnitQuaternion<f32>, near: [f32; 3]) -> [f32; 3] {
    let m = rotation.to_rotation_matrix();
    let level = m[(2, 1)].hypot(m[(2, 2)]);
    // The arcsine would be off by hundredths of a degree near 90°.
    let y = (-m[(2, 0)]).atan2(level);
    let (x, z) = if level > 1.0e-6 {
        (m[(2, 1)].atan2(m[(2, 2)]), m[(1, 0)].atan2(m[(0, 0)]))
    } else {
        // X and Z turn around the same axis. Keep X.
        let x = near[0].to_radians();
        let level = UnitQuaternion::from_euler_angles(0.0, y, 0.0);
        let rest = (rotation * level.inverse()).to_rotation_matrix();
        let turn = rest[(1, 0)].atan2(rest[(1, 1)]);
        (x, turn + if y > 0.0 { x } else { -x })
    };
    let first = [x.to_degrees(), y.to_degrees(), z.to_degrees()];
    let second = [first[0] + 180.0, 180.0 - first[1], first[2] + 180.0];
    let [first, second] = [first, second].map(|angles| {
        let near: [f32; 3] = std::array::from_fn(|axis| {
            angles[axis] + ((near[axis] - angles[axis]) / 360.0).round() * 360.0
        });
        near
    });
    let distance =
        |angles: &[f32; 3]| -> f32 { (0..3).map(|axis| (angles[axis] - near[axis]).abs()).sum() };
    if distance(&second) < distance(&first) {
        second
    } else {
        first
    }
}

/// What a body is besides where it is and how it moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BodySettings {
    pub kinematic: bool,
    pub mass: f32,
    /// Zero works it out from the shape.
    pub inertia: f32,
    pub gravity: Vec3,
    pub linear_damping: f32,
    pub angular_damping: f32,
    /// Zero is unlimited. The second is in degrees.
    pub max_speed: f32,
    pub max_turn: f32,
    pub freeze: [bool; 3],
    pub freeze_rotation: [bool; 3],
    pub continuous: bool,
}

/// A body as its entity and component describe it this frame.
pub(crate) struct BodyInput {
    pub settings: BodySettings,
    pub pose: Pose,
    /// Whether something else than the simulation changed the pose.
    pub moved: bool,
    pub turned: bool,
    pub velocity: Vec3,
    /// Degrees per second.
    pub angular_velocity: Vec3,
    pub force: Vec3,
    pub torque: Vec3,
    pub angular_impulse: Vec3,
    /// Whether to collect what the body touches.
    pub listens: bool,
}

pub(crate) struct BodyOutput {
    pub pose: Pose,
    /// Whether the simulation moved it from where the entity was.
    pub moved: bool,
    pub velocity: Vec3,
    pub angular_velocity: Vec3,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Touch {
    pub body: u64,
    /// The other body, or the entity of a collider without one or a trigger.
    pub other: u64,
    /// The entity that has the other collider.
    pub collider: u64,
    /// From the body to the other.
    pub normal: Vec3,
    pub penetration: f32,
    pub point: Vec3,
    pub trigger: bool,
    pub exact: bool,
    /// Whether the contact can push the body.
    pub solid: bool,
}

struct Body {
    handle: rapier::RigidBodyHandle,
    settings: BodySettings,
    /// Where it was one step before the current one.
    previous: Pose,
    /// Where its entity is.
    shown: Pose,
    /// Where a script put a kinematic body.
    target: Option<Pose>,
    velocity: Vec3,
    angular_velocity: Vec3,
    /// Pushes of frames that no step has taken in yet.
    impulse: Vector3<f32>,
    angular_impulse: Vector3<f32>,
    listens: bool,
    weigh: bool,
    seen: bool,
}

struct Placed {
    handle: rapier::ColliderHandle,
    source: Collider3D,
}

pub(crate) struct World3D {
    pipeline: rapier::PhysicsPipeline,
    islands: rapier::IslandManager,
    broad_phase: rapier::DefaultBroadPhase,
    narrow_phase: rapier::NarrowPhase,
    rapier_bodies: rapier::RigidBodySet,
    rapier_colliders: rapier::ColliderSet,
    impulse_joints: rapier::ImpulseJointSet,
    multibody_joints: rapier::MultibodyJointSet,
    ccd: rapier::CCDSolver,
    /// What joints without a second body hold on to.
    fixed: rapier::RigidBodyHandle,
    joints: BTreeMap<usize, joints::Joint>,
    bodies: BTreeMap<u64, Body>,
    colliders: HashMap<usize, Placed>,
    /// How far the simulation is ahead of the game, in seconds.
    ahead: f32,
    touches: BTreeMap<(u64, u64, bool), Touch>,
}

// `user_data` is the entity's id with these marks, and above it the collider's key.
const TRIGGER: u64 = 1 << 63;

/// The entity a collider belongs to.
fn owner(collider: &rapier::Collider) -> u64 {
    collider.user_data as u64 & !TRIGGER
}

/// Whether contacts on inner edges can be corrected, which makes a mesh solid
/// from its front only: a closed mesh, or ground that faces up everywhere.
fn has_an_outside(points: &[Point3<f32>], triangles: &[[u32; 3]]) -> bool {
    let corner = |index: u32| points[index as usize].coords;
    if triangles
        .iter()
        .all(|&[a, b, c]| (corner(b) - corner(a)).cross(&(corner(c) - corner(a))).y > 0.0)
    {
        return true;
    }
    let mut places = HashMap::new();
    let mut merged = Vec::with_capacity(points.len());
    for point in points {
        // Adding zero turns -0 into 0.
        let key = [point.x, point.y, point.z].map(|value| (value + 0.0).to_bits());
        let next = places.len();
        merged.push(*places.entry(key).or_insert(next));
    }
    let mut edges = HashMap::new();
    for triangle in triangles {
        for corner in 0..3 {
            let edge = (
                merged[triangle[corner] as usize],
                merged[triangle[(corner + 1) % 3] as usize],
            );
            *edges.entry(edge).or_insert(0) += 1;
        }
    }
    let closed = edges
        .iter()
        .all(|((from, to), count)| *count == 1 && edges.contains_key(&(*to, *from)));
    let origin = corner(triangles[0][0]);
    let volume: f32 = triangles
        .iter()
        .map(|&[a, b, c]| {
            (corner(a) - origin).dot(&(corner(b) - origin).cross(&(corner(c) - origin)))
        })
        .sum();
    closed && volume > 0.0
}

fn mesh_shape(
    mesh: &MeshCollider3D,
    scale: Vec3,
    hull: bool,
) -> Physics3dResult<rapier::SharedShape> {
    let source = &mesh.geometry.triangles;
    let mirrored = scale.x * scale.y * scale.z < 0.0;
    let mut points = Vec::with_capacity(source.len() * 3);
    let mut triangles = Vec::with_capacity(source.len());
    for triangle in source {
        let first = points.len() as u32;
        points.extend(
            triangle.vertices.map(|vertex| {
                Point3::new(vertex.x * scale.x, vertex.y * scale.y, vertex.z * scale.z)
            }),
        );
        triangles.push(if mirrored {
            [first, first + 2, first + 1]
        } else {
            [first, first + 1, first + 2]
        });
    }
    let flags = if has_an_outside(&points, &triangles) {
        TriMeshFlags::FIX_INTERNAL_EDGES
    } else {
        TriMeshFlags::MERGE_DUPLICATE_VERTICES
    };
    // A flat mesh has no hull.
    if hull && let Some(shape) = rapier::SharedShape::convex_hull(&points) {
        return Ok(shape);
    }
    parry::shape::TriMesh::with_flags(points, triangles, flags)
        .map(rapier::SharedShape::new)
        .map_err(|error| Physics3dError::InvalidMesh(error.to_string()))
}

/// The shape of a collider at its final size. Meshes of moving bodies become
/// their convex hull, because two triangle meshes can't touch each other.
fn shape_of(collider: &Collider3D, moving: bool) -> Physics3dResult<rapier::SharedShape> {
    let collider = collider.normalized();
    collider.shape.validate()?;
    let scale = collider.transform.scale;
    Ok(match &collider.shape {
        ColliderShape3D::Box { half_extents } => rapier::SharedShape::cuboid(
            half_extents.x * scale.x.abs(),
            half_extents.y * scale.y.abs(),
            half_extents.z * scale.z.abs(),
        ),
        ColliderShape3D::Sphere { radius } => rapier::SharedShape::ball(radius * scale.x.abs()),
        ColliderShape3D::Capsule {
            radius,
            half_height,
        } => rapier::SharedShape::capsule_y(half_height * scale.y.abs(), radius * scale.x.abs()),
        ColliderShape3D::TriangleMesh(mesh) => mesh_shape(mesh, scale, moving || collider.convex)?,
    })
}

fn same_shape(left: &Collider3D, right: &Collider3D) -> bool {
    left.transform.scale == right.transform.scale
        && left.convex == right.convex
        && match (&left.shape, &right.shape) {
            (
                ColliderShape3D::Box { half_extents: left },
                ColliderShape3D::Box {
                    half_extents: right,
                },
            ) => left == right,
            (
                ColliderShape3D::Sphere { radius: left },
                ColliderShape3D::Sphere { radius: right },
            ) => left == right,
            (
                ColliderShape3D::Capsule {
                    radius,
                    half_height,
                },
                ColliderShape3D::Capsule {
                    radius: other_radius,
                    half_height: other_half,
                },
            ) => radius == other_radius && half_height == other_half,
            (ColliderShape3D::TriangleMesh(left), ColliderShape3D::TriangleMesh(right)) => {
                std::sync::Arc::ptr_eq(&left.geometry, &right.geometry)
            }
            _ => false,
        }
}

fn same_surface(left: &Collider3D, right: &Collider3D) -> bool {
    left.friction == right.friction
        && left.restitution == right.restitution
        && left.filter == right.filter
        && left.is_trigger == right.is_trigger
        && left.response_enabled == right.response_enabled
}

fn world_pose(collider: &Collider3D) -> Pose {
    Isometry3::from_parts(
        Translation3::from(vector(collider.transform.position)),
        rotation(collider.transform.euler),
    )
}

/// Where a collider is on its body, whose rotation it shares unless it belongs
/// to a child entity.
fn local_pose(collider: &Collider3D) -> Pose {
    if let Some((_, place)) = collider.mount {
        return place;
    }
    let offset = rotation(collider.transform.euler).inverse() * vector(collider.offset);
    Isometry3::from_parts(offset.into(), UnitQuaternion::identity())
}

fn apply_surface(target: &mut rapier::Collider, source: &Collider3D, key: usize) {
    // The product of the roots is the root of the product.
    target.set_friction(source.friction.max(0.0).sqrt());
    target.set_friction_combine_rule(rapier::CoefficientCombineRule::Multiply);
    target.set_restitution(source.restitution);
    target.set_restitution_combine_rule(rapier::CoefficientCombineRule::Max);
    target.set_collision_groups(rapier::InteractionGroups::new(
        rapier::Group::from_bits_retain(source.filter.layer),
        rapier::Group::from_bits_retain(source.filter.mask),
    ));
    target.set_sensor(source.is_trigger || !source.response_enabled);
    let trigger = if source.is_trigger { TRIGGER } else { 0 };
    target.user_data = u128::from(source.id | trigger) | (key as u128) << 64;
}

fn key_of(collider: &rapier::Collider) -> usize {
    (collider.user_data >> 64) as usize
}

fn positive(value: f32, default: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        default
    }
}

/// The damping that takes away as much in one step as `e^(-damping × step)`.
fn step_damping(damping: f32) -> f32 {
    if damping > 0.0 {
        ((damping * STEP).min(50.0).exp() - 1.0) / STEP
    } else {
        0.0
    }
}

fn without_frozen(value: Vec3, frozen: [bool; 3]) -> Vector3<f32> {
    let keep = |axis: usize, value: f32| if frozen[axis] { 0.0 } else { value };
    Vector3::new(keep(0, value.x), keep(1, value.y), keep(2, value.z))
}

fn advance(pose: &Pose, velocity: &Vector3<f32>, turn: &Vector3<f32>, seconds: f32) -> Pose {
    Isometry3::from_parts(
        (pose.translation.vector + velocity * seconds).into(),
        UnitQuaternion::new(turn * seconds) * pose.rotation,
    )
}

fn between(from: &Pose, to: &Pose, amount: f32) -> Pose {
    if (amount - 1.0).abs() < 1.0e-4 {
        return *to;
    }
    // The short way round.
    let (start, mut end) = (from.rotation.into_inner(), to.rotation.into_inner());
    if start.dot(&end) < 0.0 {
        end = -end;
    }
    let turned: Quaternion<f32> = start * (1.0 - amount) + end * amount;
    Isometry3::from_parts(
        from.translation
            .vector
            .lerp(&to.translation.vector, amount)
            .into(),
        UnitQuaternion::new_normalize(turned),
    )
}

impl World3D {
    pub(crate) fn new() -> Self {
        let mut rapier_bodies = rapier::RigidBodySet::new();
        let fixed = rapier_bodies.insert(rapier::RigidBodyBuilder::fixed());
        Self {
            pipeline: rapier::PhysicsPipeline::new(),
            islands: rapier::IslandManager::new(),
            broad_phase: rapier::DefaultBroadPhase::new(),
            narrow_phase: rapier::NarrowPhase::new(),
            rapier_bodies,
            fixed,
            joints: BTreeMap::new(),
            rapier_colliders: rapier::ColliderSet::new(),
            impulse_joints: rapier::ImpulseJointSet::new(),
            multibody_joints: rapier::MultibodyJointSet::new(),
            ccd: rapier::CCDSolver::new(),
            bodies: BTreeMap::new(),
            colliders: HashMap::new(),
            ahead: 0.0,
            touches: BTreeMap::new(),
        }
    }

    /// How an angular impulse changes the turning of a body, in degrees per
    /// second. `None` if the body isn't simulated yet.
    pub(crate) fn turn_from_impulse(&self, id: u64, impulse: Vec3) -> Option<Vec3> {
        let body = self.bodies.get(&id).filter(|body| !body.weigh)?;
        let props = self.rapier_bodies.get(body.handle)?.mass_properties();
        let root = props.effective_world_inv_inertia_sqrt;
        let turn = root * (root * vector(impulse));
        Some(vec3(&turn.map(f32::to_degrees)))
    }

    /// Create or update the body of an entity. Bodies that no frame mentions are
    /// removed by [`Self::finish_bodies`].
    pub(crate) fn sync_body(&mut self, id: u64, input: &BodyInput, dt: f32) -> bool {
        let settings = input.settings;
        let known = self
            .bodies
            .get(&id)
            .is_some_and(|body| body.settings.kinematic == settings.kinematic);
        if !known {
            let builder = if settings.kinematic {
                rapier::RigidBodyBuilder::kinematic_position_based()
            } else {
                rapier::RigidBodyBuilder::dynamic()
            };
            let mut native = builder.position(input.pose).user_data(id.into()).build();
            native.set_gravity_scale(0.0, false);
            let activation = native.activation_mut();
            activation.normalized_linear_threshold = REST_SPEED;
            activation.angular_threshold = REST_TURN;
            let handle = self.rapier_bodies.insert(native);
            let old = self.bodies.insert(
                id,
                Body {
                    handle,
                    // Makes everything below take effect.
                    settings: BodySettings {
                        mass: f32::NAN,
                        ..settings
                    },
                    previous: input.pose,
                    shown: input.pose,
                    target: None,
                    velocity: Vec3::new(f32::NAN, 0.0, 0.0),
                    angular_velocity: Vec3::new(f32::NAN, 0.0, 0.0),
                    impulse: Vector3::zeros(),
                    angular_impulse: Vector3::zeros(),
                    listens: false,
                    weigh: true,
                    seen: true,
                },
            );
            if let Some(old) = old {
                self.remove_native(old.handle);
            }
        }
        let body = self
            .bodies
            .get_mut(&id)
            .expect("the body was just inserted");
        let native = &mut self.rapier_bodies[body.handle];
        body.seen = true;
        body.listens = input.listens;

        if settings.kinematic {
            if known && (input.moved || input.turned) {
                let distance =
                    (input.pose.translation.vector - body.shown.translation.vector).norm();
                if distance > JUMP_SPEED * dt {
                    native.set_position(input.pose, true);
                    body.previous = input.pose;
                    body.target = None;
                } else {
                    body.target = Some(input.pose);
                }
                body.shown = input.pose;
            }
        } else if known && (input.moved || input.turned) {
            let mut pose = *native.position();
            if input.moved {
                let delta = input.pose.translation.vector - body.shown.translation.vector;
                pose.translation.vector += delta;
                body.previous.translation.vector += delta;
            }
            if input.turned {
                pose.rotation = input.pose.rotation;
                body.previous.rotation = input.pose.rotation;
            }
            native.set_position(pose, true);
            body.shown = input.pose;
        }

        if body.settings != settings {
            body.weigh |= body.settings.mass != settings.mass
                || body.settings.inertia != settings.inertia
                || body.settings.mass.is_nan();
            let mut locked = rapier::LockedAxes::empty();
            for (frozen, axis) in settings
                .freeze
                .into_iter()
                .chain(settings.freeze_rotation)
                .zip([
                    rapier::LockedAxes::TRANSLATION_LOCKED_X,
                    rapier::LockedAxes::TRANSLATION_LOCKED_Y,
                    rapier::LockedAxes::TRANSLATION_LOCKED_Z,
                    rapier::LockedAxes::ROTATION_LOCKED_X,
                    rapier::LockedAxes::ROTATION_LOCKED_Y,
                    rapier::LockedAxes::ROTATION_LOCKED_Z,
                ])
            {
                locked.set(axis, frozen);
            }
            native.set_locked_axes(locked, true);
            native.set_linear_damping(step_damping(settings.linear_damping));
            native.set_angular_damping(step_damping(settings.angular_damping));
            native.enable_ccd(settings.continuous);
            // Velocities of axes that were just frozen must stop.
            body.velocity.x = f32::NAN;
            body.angular_velocity.x = f32::NAN;
            body.settings = settings;
        }
        if !settings.kinematic {
            // Unequal to itself when it was reset above.
            if input.velocity != body.velocity {
                native.set_linvel(without_frozen(input.velocity, settings.freeze), true);
            }
            if input.angular_velocity != body.angular_velocity {
                let turn = without_frozen(input.angular_velocity, settings.freeze_rotation);
                native.set_angvel(turn.map(f32::to_radians), true);
            }
            body.impulse += vector(input.force) * dt;
            body.angular_impulse += vector(input.torque) * dt + vector(input.angular_impulse);
        }
        body.velocity = input.velocity;
        body.angular_velocity = input.angular_velocity;
        !known
    }

    fn remove_native(&mut self, handle: rapier::RigidBodyHandle) -> Vec<usize> {
        let keys: Vec<usize> = self
            .rapier_bodies
            .get(handle)
            .into_iter()
            .flat_map(|body| body.colliders())
            .filter_map(|collider| self.rapier_colliders.get(*collider).map(key_of))
            .collect();
        for key in &keys {
            self.colliders.remove(key);
        }
        self.rapier_bodies.remove(
            handle,
            &mut self.islands,
            &mut self.rapier_colliders,
            &mut self.impulse_joints,
            &mut self.multibody_joints,
            true,
        );
        keys
    }

    /// Remove the bodies that weren't synchronized since the last call, and
    /// return the entities they belonged to.
    pub(crate) fn finish_bodies(&mut self) -> Vec<u64> {
        let gone: Vec<u64> = self
            .bodies
            .iter_mut()
            .filter_map(|(id, body)| (!std::mem::take(&mut body.seen)).then_some(*id))
            .collect();
        for id in &gone {
            if let Some(body) = self.bodies.remove(id) {
                self.remove_native(body.handle);
            }
        }
        gone
    }

    fn remove_collider(&mut self, key: usize) {
        if let Some(placed) = self.colliders.remove(&key) {
            if let Some(body) = self.bodies.get_mut(&placed.source.body()) {
                body.weigh = true;
            }
            self.rapier_colliders.remove(
                placed.handle,
                &mut self.islands,
                &mut self.rapier_bodies,
                true,
            );
        }
    }

    /// Take over what changed in the registry, and the colliders of entities
    /// whose body was made or removed.
    pub(crate) fn sync_colliders(
        &mut self,
        registry: &mut ColliderRegistry,
        entities: &[u64],
    ) -> Physics3dResult<()> {
        let mut changed = registry.take_changes()?;
        for key in registry.keys_of_bodies(entities) {
            self.remove_collider(key);
            changed.push(key);
        }
        for key in changed {
            let Some(source) = registry.get(key).filter(|source| source.enabled) else {
                self.remove_collider(key);
                continue;
            };
            self.sync_collider(key, source)?;
        }
        Ok(())
    }

    fn sync_collider(&mut self, key: usize, source: &Collider3D) -> Physics3dResult<()> {
        // Reports a scale of zero and the like.
        source.transform.matrix()?;
        if let Some(placed) = self.colliders.get_mut(&key)
            && placed.source.id == source.id
            && placed.source.body() == source.body()
            && same_shape(&placed.source, source)
        {
            let handle = placed.handle;
            let native = &mut self.rapier_colliders[handle];
            let mut disturbed = !same_surface(&placed.source, source);
            let mut weigh = disturbed;
            if disturbed {
                apply_surface(native, source, key);
            }
            if native.parent().is_some() {
                let place = local_pose(source);
                let old = native.position_wrt_parent().copied().unwrap_or_default();
                let reach = 1.0 + place.translation.vector.norm();
                let moved = (place.translation.vector - old.translation.vector).norm();
                if moved > 1.0e-5 * reach || old.rotation.angle_to(&place.rotation) > 1.0e-3 {
                    native.set_position_wrt_parent(place);
                    weigh = true;
                }
            } else if placed.source.transform != source.transform {
                native.set_position(world_pose(source));
                disturbed = true;
            }
            placed.source = source.clone();
            if weigh && let Some(body) = self.bodies.get_mut(&source.body()) {
                body.weigh = true;
            }
            if disturbed {
                self.wake_around(handle);
            }
            return Ok(());
        }

        let moving = self
            .bodies
            .get(&source.body())
            .is_some_and(|body| !body.settings.kinematic);
        let shape = shape_of(source, moving)?;
        self.remove_collider(key);
        let mut native = rapier::ColliderBuilder::new(shape).density(0.0).build();
        apply_surface(&mut native, source, key);
        let handle = match self.bodies.get_mut(&source.body()) {
            Some(body) => {
                body.weigh = true;
                native.set_position(local_pose(source));
                // Kinematic bodies report what they touch, too.
                native.set_active_collision_types(rapier::ActiveCollisionTypes::all());
                self.rapier_colliders.insert_with_parent(
                    native,
                    body.handle,
                    &mut self.rapier_bodies,
                )
            }
            None => {
                native.set_position(world_pose(source));
                self.rapier_colliders.insert(native)
            }
        };
        self.colliders.insert(
            key,
            Placed {
                handle,
                source: source.clone(),
            },
        );
        Ok(())
    }

    /// Wake the bodies that touch a collider or rest on it.
    fn wake_around(&mut self, handle: rapier::ColliderHandle) {
        let touching: Vec<_> = self
            .narrow_phase
            .contact_pairs_with(handle)
            .flat_map(|pair| [pair.collider1, pair.collider2])
            .filter_map(|collider| self.rapier_colliders.get(collider)?.parent())
            .collect();
        for body in touching {
            self.islands.wake_up(&mut self.rapier_bodies, body, true);
        }
    }

    /// Give a body the mass its settings say, spread over its shapes.
    fn weigh(&mut self, id: u64) {
        let Some(body) = self.bodies.get_mut(&id) else {
            return;
        };
        body.weigh = false;
        let native = &self.rapier_bodies[body.handle];
        let measure = |solid: bool| {
            native
                .colliders()
                .iter()
                .filter_map(|handle| self.rapier_colliders.get(*handle))
                .filter(|collider| !solid || !collider.is_sensor())
                .map(|collider| {
                    let shape = collider.shape();
                    let place = collider.position_wrt_parent().copied().unwrap_or_default();
                    // A mesh may have no inside.
                    let (props, place) = if shape.as_trimesh().is_some() {
                        let bounds = shape.compute_local_aabb();
                        let half = bounds.half_extents().map(|half| half.max(0.005));
                        let center = Isometry3::from(bounds.center().coords);
                        (
                            parry::mass_properties::MassProperties::from_cuboid(1.0, half),
                            place * center,
                        )
                    } else {
                        (shape.mass_properties(1.0), place)
                    };
                    props.transform_by(&place)
                })
                .fold(rapier::MassProperties::default(), |sum, props| sum + props)
        };
        let mut props = measure(true);
        if props.inv_mass <= 0.0 {
            props = measure(false);
        }
        let mass = positive(body.settings.mass, 1.0);
        let inertia = body.settings.inertia;
        let props = if inertia > 0.0 && inertia.is_finite() {
            rapier::MassProperties::new(props.local_com, mass, Vector3::repeat(inertia))
        } else if props.inv_mass > 0.0 && props.inv_mass.is_finite() {
            // Same shape, other density.
            let density = mass * props.inv_mass;
            props.inv_mass = mass.recip();
            props.inv_principal_inertia_sqrt /= density.sqrt();
            props
        } else {
            rapier::MassProperties::new(Point3::origin(), mass, Vector3::repeat(mass / 6.0))
        };
        self.rapier_bodies[body.handle].set_additional_mass_properties(props, true);
    }

    /// Advance the game by `dt` seconds.
    pub(crate) fn step(&mut self, dt: f32) {
        let mut weigh = Vec::new();
        for (id, body) in &self.bodies {
            if body.weigh {
                weigh.push(*id);
            }
        }
        for id in weigh {
            self.weigh(id);
        }
        self.touches.clear();

        let missing = dt - self.ahead;
        // A hair too much time doesn't need another step. The next frame has it.
        let steps = (missing / STEP - 1.0e-2).ceil().max(0.0) as usize;
        self.ahead = steps as f32 * STEP - missing;
        if steps == 0 {
            self.collect_touches();
            return;
        }

        let time = steps as f32 * STEP;
        let mut limited = Vec::new();
        let mut driven = Vec::new();
        for body in self.bodies.values_mut() {
            let native = &mut self.rapier_bodies[body.handle];
            let settings = &body.settings;
            if settings.kinematic {
                let start = *native.position();
                let mut velocity = without_frozen(body.velocity, settings.freeze);
                let mut turn = without_frozen(body.angular_velocity, settings.freeze_rotation)
                    .map(f32::to_radians);
                if settings.max_speed > 0.0 {
                    velocity = velocity.cap_magnitude(settings.max_speed);
                }
                if settings.max_turn > 0.0 {
                    turn = turn.cap_magnitude(settings.max_turn.to_radians());
                }
                let target = body.target.take();
                if target.is_some() || velocity != Vector3::zeros() || turn != Vector3::zeros() {
                    let end = advance(&target.unwrap_or(start), &velocity, &turn, time);
                    driven.push((body.handle, start, end));
                }
                continue;
            }
            let mass = positive(settings.mass, 1.0);
            let pushed = std::mem::take(&mut body.impulse) / time;
            let turned = std::mem::take(&mut body.angular_impulse) / time;
            let force = vector(settings.gravity) * mass + pushed;
            if native.user_force() != force || native.user_torque() != turned {
                native.reset_forces(false);
                native.reset_torques(false);
                native.add_force(force, true);
                native.add_torque(turned, true);
            }
            if settings.max_speed > 0.0 || settings.max_turn > 0.0 {
                limited.push((
                    body.handle,
                    settings.max_speed,
                    settings.max_turn.to_radians(),
                    without_frozen(vec3(&(force / mass)), settings.freeze),
                ));
            }
        }

        let parameters = rapier::IntegrationParameters {
            dt: STEP,
            max_ccd_substeps: 4,
            // Chosen so that ten boxes on top of each other stand straight, sink in
            // little and fall asleep. The defaults let them creep apart.
            contact_natural_frequency: 60.0,
            contact_damping_ratio: 4.0,
            num_solver_iterations: std::num::NonZeroUsize::new(SOLVER_ITERATIONS)
                .unwrap_or(std::num::NonZeroUsize::MIN),
            num_internal_stabilization_iterations: 2,
            ..Default::default()
        };
        for step in 1..=steps {
            for (handle, start, end) in &driven {
                self.rapier_bodies[*handle].set_next_kinematic_position(between(
                    start,
                    end,
                    step as f32 / steps as f32,
                ));
            }
            for (handle, speed, turn, acceleration) in &limited {
                let native = &mut self.rapier_bodies[*handle];
                if *speed > 0.0 {
                    // What the force adds during the step counts too.
                    let gained = acceleration * STEP;
                    let next = (native.linvel() + gained).cap_magnitude(*speed);
                    native.set_linvel(next - gained, false);
                }
                if *turn > 0.0 {
                    let next = native.angvel().cap_magnitude(*turn);
                    native.set_angvel(next, false);
                }
            }
            if step == steps {
                for body in self.bodies.values_mut() {
                    body.previous = *self.rapier_bodies[body.handle].position();
                }
            }
            self.pipeline.step(
                &Vector3::zeros(),
                &parameters,
                &mut self.islands,
                &mut self.broad_phase,
                &mut self.narrow_phase,
                &mut self.rapier_bodies,
                &mut self.rapier_colliders,
                &mut self.impulse_joints,
                &mut self.multibody_joints,
                &mut self.ccd,
                None,
                &(),
                &(),
            );
            self.collect_touches();
        }
        for (handle, speed, turn, _) in limited {
            let native = &mut self.rapier_bodies[handle];
            if speed > 0.0 {
                native.set_linvel(native.linvel().cap_magnitude(speed), false);
            }
            if turn > 0.0 {
                native.set_angvel(native.angvel().cap_magnitude(turn), false);
            }
        }
        // Forces that a script adds last one frame.
        for body in self.bodies.values() {
            let native = &mut self.rapier_bodies[body.handle];
            if !body.settings.kinematic {
                let gravity = vector(body.settings.gravity) * positive(body.settings.mass, 1.0);
                if native.user_force() != gravity || native.user_torque() != Vector3::zeros() {
                    native.reset_forces(false);
                    native.reset_torques(false);
                    native.add_force(gravity, false);
                }
            }
        }
    }

    fn collect_touches(&mut self) {
        let colliders = &self.rapier_colliders;
        // Handles of bodies carry the id of their entity.
        let whole = |collider: &rapier::Collider| {
            let trigger = collider.user_data as u64 & TRIGGER != 0;
            let body = collider.parent().filter(|_| !trigger);
            body.and_then(|body| self.rapier_bodies.get(body))
                .map_or_else(|| owner(collider), |body| body.user_data as u64)
        };
        for (id, body) in self.bodies.iter().filter(|(_, body)| body.listens) {
            let native = &self.rapier_bodies[body.handle];
            for own in native.colliders() {
                for pair in self.narrow_phase.contact_pairs_with(*own) {
                    if !pair.has_any_active_contact {
                        continue;
                    }
                    let Some((manifold, contact)) = pair.find_deepest_contact() else {
                        continue;
                    };
                    let first = pair.collider1 == *own;
                    let other = if first {
                        pair.collider2
                    } else {
                        pair.collider1
                    };
                    let (Some(other), Some(place)) = (
                        colliders.get(other),
                        colliders
                            .get(pair.collider1)
                            .map(|collider| collider.position()),
                    ) else {
                        continue;
                    };
                    let place = match &manifold.subshape_pos1 {
                        Some(inner) => place * inner,
                        None => *place,
                    };
                    let normal = manifold.data.normal * if first { 1.0 } else { -1.0 };
                    let touch = Touch {
                        body: *id,
                        other: whole(other),
                        collider: owner(other),
                        normal: vec3(&normal),
                        penetration: (-contact.dist).max(0.0),
                        point: vec3(&(place * contact.local_p1).coords),
                        trigger: false,
                        exact: true,
                        solid: !body.settings.kinematic,
                    };
                    self.touches.insert((touch.body, touch.other, false), touch);
                }
                for (first, second, touching) in self.narrow_phase.intersection_pairs_with(*own) {
                    let other = if first == *own { second } else { first };
                    let (true, Some(own), Some(other)) =
                        (touching, colliders.get(*own), colliders.get(other))
                    else {
                        continue;
                    };
                    let collider = owner(other);
                    // A child's trigger speaks for itself.
                    if owner(own) != *id && own.user_data as u64 & TRIGGER != 0 {
                        continue;
                    }
                    let id = (*id, whole(other));
                    if id.0 == id.1 {
                        continue;
                    }
                    let measured = parry::query::contact(
                        own.position(),
                        own.shape(),
                        other.position(),
                        other.shape(),
                        0.0,
                    );
                    let toward = other.translation() - own.translation();
                    let trigger = (own.user_data | other.user_data) as u64 & TRIGGER != 0;
                    let touch = match measured {
                        Ok(Some(contact)) => Touch {
                            body: id.0,
                            other: id.1,
                            collider,
                            normal: vec3(&contact.normal1),
                            penetration: (-contact.dist).max(0.0),
                            point: vec3(&contact.point1.coords),
                            trigger,
                            exact: true,
                            solid: false,
                        },
                        _ => Touch {
                            body: id.0,
                            other: id.1,
                            collider,
                            normal: vec3(
                                &toward
                                    .try_normalize(1.0e-6)
                                    .unwrap_or_else(|| -Vector3::y()),
                            ),
                            penetration: 0.0,
                            point: vec3(&(own.translation() + toward * 0.5)),
                            trigger,
                            exact: false,
                            solid: false,
                        },
                    };
                    self.touches
                        .insert((touch.body, touch.other, trigger), touch);
                }
            }
        }
    }

    /// What bodies that listen touched during the last step of the game.
    pub(crate) fn touches(&self) -> impl Iterator<Item = &Touch> {
        self.touches.values()
    }

    /// Where a body is now and how it moves.
    pub(crate) fn output(&mut self, id: u64) -> Option<BodyOutput> {
        let body = self.bodies.get_mut(&id)?;
        let native = self.rapier_bodies.get(body.handle)?;
        if body.settings.kinematic {
            // A script that places the body already did.
            let still = Vec3::ZERO;
            if body.velocity == still && body.angular_velocity == still {
                return Some(BodyOutput {
                    pose: body.shown,
                    moved: false,
                    velocity: body.velocity,
                    angular_velocity: body.angular_velocity,
                });
            }
        } else {
            body.velocity = vec3(native.linvel());
            body.angular_velocity = vec3(&native.angvel().map(f32::to_degrees));
        }
        let pose = between(&body.previous, native.position(), 1.0 - self.ahead / STEP);
        let distance = (pose.translation.vector - body.shown.translation.vector).norm();
        let turn = {
            let (pose, shown) = (pose.rotation.into_inner(), body.shown.rotation.into_inner());
            (pose - shown).norm().min((pose + shown).norm())
        };
        let rounding = 1.0e-6 * (1.0 + pose.translation.vector.norm());
        let moved = distance > rounding || turn > 1.0e-6;
        if moved {
            body.shown = pose;
        }
        Some(BodyOutput {
            pose,
            moved,
            velocity: body.velocity,
            angular_velocity: body.angular_velocity,
        })
    }

    /// The colliders that child entities add to a body, and where they are on it.
    pub(crate) fn mounted(&self, id: u64) -> Vec<(usize, Pose)> {
        let body = self
            .bodies
            .get(&id)
            .and_then(|body| self.rapier_bodies.get(body.handle));
        body.into_iter()
            .flat_map(|body| body.colliders())
            .filter_map(|handle| {
                let key = key_of(self.rapier_colliders.get(*handle)?);
                let (_, place) = self.colliders.get(&key)?.source.mount?;
                Some((key, place))
            })
            .collect()
    }

    /// Where the simulation believes the entity of a body to be.
    pub(crate) fn shown(&self, id: u64) -> Option<Pose> {
        self.bodies.get(&id).map(|body| body.shown)
    }

    /// The pose the entity really got, after rounding.
    pub(crate) fn set_shown(&mut self, id: u64, pose: Pose) {
        if let Some(body) = self.bodies.get_mut(&id) {
            body.shown = pose;
        }
    }
}

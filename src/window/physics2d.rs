//! Keeps the Rapier world of 2D physics in step with the game's entities, and
//! answers `physics2d` queries.
//!
//! Only what changed is made anew. Everything else keeps its velocity, its
//! contacts and its sleep.

use super::*;
use rapier2d::parry::query::{DefaultQueryDispatcher, ShapeCastOptions};
use rapier2d::parry::shape::Shape;
use rapier2d::prelude::{
    ActiveCollisionTypes, ActiveHooks, Collider, ContactModificationContext, Group,
    InteractionGroups, PhysicsHooks, QueryFilter, QueryPipeline, Ray, SharedShape,
};

pub(super) type SharedPhysicsWorld = Rc<RefCell<Option<PhysicsWorld>>>;
pub(super) type Pose = nalgebra::Isometry2<f32>;

/// A kinematic body that a script moves faster than this, in pixels per second,
/// jumps there instead of pushing everything on the way.
pub(super) const JUMP_SPEED: f32 = 20_000.0;

/// How large an entity is in the world, and where it rotates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct EntityShape {
    pub size: (f32, f32),
    pub scale: f32,
    /// From the top left corner.
    pub pivot: (f32, f32),
}

impl EntityShape {
    pub(super) fn of(info: &EntityPhysicsInfo) -> Self {
        let levels = &info.fields.levels;
        let (size, scale, pivot) = match levels.first() {
            Some(level) => {
                let scale = levels
                    .iter()
                    .rev()
                    .fold(1.0, |scale, level| scale * level.scale());
                let scale = scale.max(0.0);
                let (w, h) = level.size();
                ((w * scale, h * scale), scale, level.rotation_pivot())
            }
            None => (
                get_global_size(&info.entity).unwrap_or((0.0, 0.0)),
                get_global_scale(&info.entity).unwrap_or(1.0),
                physics_pivot_fraction(&info.entity),
            ),
        };
        let size = (size.0.max(0.0), size.1.max(0.0));
        Self {
            size,
            scale,
            pivot: (size.0 * pivot.0, size.1 * pivot.1),
        }
    }
}

/// Everything the shape of a collider depends on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ShapeKey {
    entity: EntityShape,
    shape: u32,
    corner: u32,
    offset: (f32, f32),
    size: (f32, f32),
}

impl ShapeKey {
    pub(super) fn new(entity: EntityShape, fields: &ColliderFields) -> Self {
        Self {
            entity,
            shape: fields.shape,
            corner: fields.triangle_corner,
            offset: (fields.offset_x, fields.offset_y),
            size: (fields.size_x, fields.size_y),
        }
    }

    fn size(&self) -> (f32, f32) {
        let own = |own: f32, entity: f32| {
            if own > 0.0 {
                own * self.entity.scale
            } else {
                entity
            }
        };
        (
            own(self.size.0, self.entity.size.0),
            own(self.size.1, self.entity.size.1),
        )
    }

    /// Whether there is anything to collide with.
    pub(super) fn has_area(&self) -> bool {
        let (w, h) = self.size();
        w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite()
    }

    /// The shape and where it is from the entity's rotation pivot.
    pub(super) fn build(&self, access: &PhysicsAccess) -> (SharedShape, Pose) {
        let (w, h) = if self.has_area() {
            self.size()
        } else {
            (1.0, 1.0)
        };
        let (pivot_x, pivot_y) = self.entity.pivot;
        let offset_x = self.offset.0 * self.entity.scale;
        let offset_y = self.offset.1 * self.entity.scale;
        let shape = match parse_collider_shape(&access.text(self.shape), &access.text(self.corner))
        {
            ColliderShape::Box => SharedShape::cuboid((w * 0.5).max(0.0001), (h * 0.5).max(0.0001)),
            ColliderShape::Circle => SharedShape::ball((w.min(h) * 0.5).max(0.0001)),
            ColliderShape::Capsule => {
                let radius = w.min(h) * 0.5;
                let half = (w.max(h) * 0.5 - radius).max(0.0);
                if h >= w {
                    SharedShape::capsule_y(half, radius)
                } else {
                    SharedShape::capsule_x(half, radius)
                }
            }
            ColliderShape::RightTriangle(corner) => {
                let (a, b, c) =
                    triangle_local_points(corner, pivot_x, pivot_y, offset_x, offset_y, w, h);
                let shape =
                    SharedShape::triangle(point![a.0, a.1], point![b.0, b.1], point![c.0, c.1]);
                return (shape, Pose::identity());
            }
        };
        let place = Pose::translation(offset_x + w * 0.5 - pivot_x, offset_y + h * 0.5 - pivot_y);
        (shape, place)
    }
}

impl PhysicsWorld {
    pub(super) fn new() -> Self {
        Self {
            pipeline: PhysicsPipeline::new(),
            attached_colliders: Vec::new(),
            joint_handles: IdMap::default(),
            body_sync_index: IdMap::default(),
            islands: IslandManager::new(),
            broad_phase: DefaultBroadPhase::new(),
            narrow_phase: NarrowPhase::new(),
            bodies: RigidBodySet::new(),
            colliders: ColliderSet::new(),
            impulse_joints: ImpulseJointSet::new(),
            multibody_joints: MultibodyJointSet::new(),
            ccd_solver: CCDSolver::new(),
            body_sync: Vec::new(),
            collider_sync: Vec::new(),
            collider_map: HashMap::default(),
            collider_by_entity_id: IdMap::default(),
            body_by_entity_id: IdMap::default(),
            entity_by_id: IdMap::default(),
            queries: RefCell::new(None),
        }
    }

    fn remove_body(&mut self, handle: RigidBodyHandle) {
        self.bodies.remove(
            handle,
            &mut self.islands,
            &mut self.colliders,
            &mut self.impulse_joints,
            &mut self.multibody_joints,
            true,
        );
    }

    /// Match the bodies and colliders to the entities that have some now.
    pub(super) fn reconcile(&mut self, infos: &[EntityPhysicsInfo]) -> mlua::Result<()> {
        let mut old_bodies: IdMap<RapierBodySync> = std::mem::take(&mut self.body_sync)
            .into_iter()
            .map(|sync| (sync.entity_id, sync))
            .collect();
        let mut old_colliders: IdMap<RapierColliderSync> = std::mem::take(&mut self.collider_sync)
            .into_iter()
            .map(|sync| (sync.entity_id, sync))
            .collect();
        self.entity_by_id.clear();
        self.body_by_entity_id.clear();
        self.attached_colliders.clear();
        let with_body: IdSet = infos
            .iter()
            .filter(|info| info.rigidbody.is_some())
            .map(|info| info.entity_id)
            .collect();
        let mut owners = IdMap::default();
        for (index, info) in infos.iter().enumerate() {
            let id = info.entity_id;
            if id == 0 {
                continue;
            }
            self.entity_by_id.insert(id, info.entity.clone());
            if info.rigidbody.is_none() && info.collider.is_none() {
                continue;
            }
            // A shape without a Rigidbody is part of its nearest ancestor that
            // has one, so that contacts reach it.
            if info.rigidbody.is_none()
                && let Some(owner) = info.nearest_parent(&with_body)?
            {
                owners.insert(id, owner);
                continue;
            }
            let same = |table: &Option<Table>, other: &Option<Table>| {
                table.as_ref().map(Table::to_pointer) == other.as_ref().map(Table::to_pointer)
            };
            let known = old_bodies.remove(&id);
            let known = match known {
                Some(sync)
                    if sync.entity.to_pointer() == info.entity.to_pointer()
                        && same(&sync.rigidbody, &info.rigidbody) =>
                {
                    Some(sync)
                }
                Some(sync) => {
                    self.remove_body(sync.body_handle);
                    None
                }
                None => None,
            };
            let sync = match known {
                Some(sync) => RapierBodySync {
                    info: index,
                    ..sync
                },
                None => {
                    let shape = EntityShape::of(info);
                    let (x, y, rotation) = info.body_pose(shape.size.0, shape.size.1)?;
                    // The step brings the rest of it up to date.
                    let body = RigidBodyBuilder::fixed()
                        .user_data(id as u128)
                        .translation(vector![x, y])
                        .rotation(rotation)
                        .build();
                    RapierBodySync {
                        entity_id: id,
                        info: index,
                        entity: info.entity.clone(),
                        rigidbody: info.rigidbody.clone(),
                        body_handle: self.bodies.insert(body),
                        shape: Cell::new(shape),
                        last_sync_pose: Cell::new(None),
                        last_acceleration: Cell::new(None),
                        last_mass: Cell::new((f32::NAN, f32::NAN)),
                        last_velocity: Cell::new(None),
                        drive: Cell::new((0.0, 0.0, 0.0)),
                    }
                }
            };
            self.body_by_entity_id.insert(id, sync.body_handle);
            self.body_sync.push(sync);
        }
        for sync in old_bodies.into_values() {
            self.remove_body(sync.body_handle);
        }

        for (index, info) in infos.iter().enumerate() {
            let (id, Some(component)) = (info.entity_id, &info.collider) else {
                continue;
            };
            if id == 0 {
                continue;
            }
            let owner_id = owners.get(&id).map_or(id, |(owner, _)| *owner);
            let body = self.body_by_entity_id[&owner_id];
            if owner_id != id {
                self.body_by_entity_id.insert(id, body);
            }
            let known = old_colliders.remove(&id).filter(|sync| {
                sync.collider.to_pointer() == component.to_pointer()
                    && self
                        .colliders
                        .get(sync.handle)
                        .is_some_and(|collider| collider.parent() == Some(body))
            });
            let sync = match known {
                Some(sync) => RapierColliderSync {
                    info: index,
                    owner_id,
                    ..sync
                },
                None => {
                    // Mass belongs to the Rigidbody, including compound children.
                    // The step gives it its shape and derives the mass.
                    let collider = ColliderBuilder::ball(0.5)
                        .density(0.0)
                        .user_data(id as u128)
                        .build();
                    let handle =
                        self.colliders
                            .insert_with_parent(collider, body, &mut self.bodies);
                    RapierColliderSync {
                        entity_id: id,
                        info: index,
                        owner_id,
                        handle,
                        collider: component.clone(),
                        is_trigger: false,
                        one_way: false,
                        key: None,
                        place: Pose::identity(),
                    }
                }
            };
            if let Some((_, owner)) = owners.get(&id) {
                self.attached_colliders.push(AttachedCollider2D {
                    collider: self.collider_sync.len(),
                    entity: info.entity.clone(),
                    owner: owner.clone(),
                    owner_id,
                });
            }
            self.collider_sync.push(sync);
        }
        // Those of bodies that are gone went with them.
        let kept: HashSet<ColliderHandle> =
            self.collider_sync.iter().map(|sync| sync.handle).collect();
        let stale: Vec<_> = self
            .colliders
            .iter()
            .filter(|(handle, _)| !kept.contains(handle))
            .map(|(handle, collider)| (handle, collider.parent()))
            .collect();
        for (handle, parent) in stale {
            self.colliders
                .remove(handle, &mut self.islands, &mut self.bodies, true);
            if let Some(sync) = self
                .body_sync
                .iter()
                .find(|sync| Some(sync.body_handle) == parent)
            {
                sync.last_mass.set((f32::NAN, f32::NAN));
            }
        }

        // Parents first: the place of a child depends on where they went.
        self.body_sync
            .sort_by_cached_key(|sync| (infos[sync.info].depth(), sync.entity_id));
        self.body_sync_index = self
            .body_sync
            .iter()
            .enumerate()
            .map(|(index, sync)| (sync.entity_id, index))
            .collect();
        self.collider_by_entity_id = self
            .collider_sync
            .iter()
            .enumerate()
            .map(|(index, sync)| (sync.entity_id, index))
            .collect();
        self.collider_map = self
            .collider_sync
            .iter()
            .enumerate()
            .map(|(index, sync)| (sync.handle, index))
            .collect();
        Ok(())
    }

    /// Have the mass of a body worked out again.
    fn weigh(&self, id: usize) {
        if let Some(index) = self.body_sync_index.get(&id) {
            self.body_sync[*index].last_mass.set((f32::NAN, f32::NAN));
        }
    }

    /// Bring colliders up to date with their components and entities.
    pub(super) fn sync_colliders(
        &mut self,
        access: &PhysicsAccess,
        infos: &[EntityPhysicsInfo],
    ) -> mlua::Result<()> {
        let mut syncs = std::mem::take(&mut self.collider_sync);
        for sync in &mut syncs {
            let info = &infos[sync.info];
            let fields = &info.fields.collider;
            let key = ShapeKey::new(EntityShape::of(info), fields);
            if sync.key != Some(key) {
                let (shape, place) = key.build(access);
                // Rapier keeps the points where the old shape touched something,
                // so the collider is inserted anew.
                if sync.key.is_some()
                    && let Some(parent) = self.colliders[sync.handle].parent()
                    && let Some(old) = self.colliders.remove(
                        sync.handle,
                        &mut self.islands,
                        &mut self.bodies,
                        true,
                    )
                {
                    let index = self.collider_map.remove(&sync.handle);
                    sync.handle = self
                        .colliders
                        .insert_with_parent(old, parent, &mut self.bodies);
                    if let Some(index) = index {
                        self.collider_map.insert(sync.handle, index);
                    }
                }
                let collider = &mut self.colliders[sync.handle];
                collider.set_shape(shape);
                if sync.owner_id == sync.entity_id {
                    collider.set_position_wrt_parent(place);
                }
                sync.place = place;
                sync.key = Some(key);
                self.weigh(sync.owner_id);
            }
            let owner = self
                .body_sync_index
                .get(&sync.owner_id)
                .map(|index| &self.body_sync[*index])
                .filter(|body| body.rigidbody.is_some())
                .map(|body| &infos[body.info].fields.rigidbody);
            // Negative values take those of the body.
            let restitution = if fields.restitution >= 0.0 {
                fields.restitution
            } else {
                owner.map_or(0.25, |owner| owner.restitution)
            }
            .clamp(0.0, 1.0);
            let friction = if fields.friction >= 0.0 {
                fields.friction
            } else {
                owner.map_or(0.45, |owner| owner.friction)
            }
            .max(0.0);
            let enabled = fields.enabled
                && key.has_area()
                && owner.is_none_or(|owner| owner.collision_enabled);
            let groups = InteractionGroups::new(
                Group::from_bits_retain(fields.collision_layer),
                Group::from_bits_retain(fields.collision_mask),
            );
            let sensor = fields.is_trigger || fields.non_physics;
            let collision_types = if sensor {
                ActiveCollisionTypes::all()
            } else {
                ActiveCollisionTypes::default()
            };
            let hooks = if fields.one_way && !sensor {
                ActiveHooks::MODIFY_SOLVER_CONTACTS
            } else {
                ActiveHooks::empty()
            };
            sync.is_trigger = fields.is_trigger;
            sync.one_way = fields.one_way;
            // Rapier visits every collider that was borrowed to be changed.
            let current = &self.colliders[sync.handle];
            if current.restitution() == restitution
                && current.friction() == friction
                && current.is_enabled() == enabled
                && current.collision_groups() == groups
                && current.is_sensor() == sensor
                && current.active_collision_types() == collision_types
                && current.active_hooks() == hooks
            {
                continue;
            }
            if current.is_sensor() != sensor || current.is_enabled() != enabled {
                self.weigh(sync.owner_id);
            }
            let collider = &mut self.colliders[sync.handle];
            collider.set_restitution(restitution);
            collider.set_friction(friction);
            collider.set_enabled(enabled);
            collider.set_collision_groups(groups);
            collider.set_sensor(sensor);
            collider.set_active_collision_types(collision_types);
            collider.set_active_hooks(hooks);
        }
        self.collider_sync = syncs;
        Ok(())
    }
}

impl EntityPhysicsInfo {
    /// The nearest parent that is in `ids`.
    fn nearest_parent(&self, ids: &IdSet) -> mlua::Result<Option<(usize, Table)>> {
        let fields = &self.fields;
        if !fields.levels.is_empty() && !fields.parent_ids.iter().any(|id| ids.contains(id)) {
            return Ok(None);
        }
        let mut parent = self.entity.get::<Option<Table>>("parent")?;
        while let Some(entity) = parent {
            let id = entity.get::<usize>("id").unwrap_or(0);
            if ids.contains(&id) {
                return Ok(Some((id, entity)));
            }
            parent = entity.get::<Option<Table>>("parent")?;
        }
        Ok(None)
    }

    /// How many parents it has.
    fn depth(&self) -> usize {
        if !self.fields.levels.is_empty() {
            return self.fields.parent_ids.len();
        }
        let mut depth = 0;
        let mut parent = self.entity.get::<Option<Table>>("parent").ok().flatten();
        while let Some(entity) = parent {
            depth += 1;
            parent = entity.get::<Option<Table>>("parent").ok().flatten();
        }
        depth
    }
}

/// What keeps the ends of a rope together, for how far apart they are now.
pub(super) fn rope_joint(
    rope: &Table,
    distance: f32,
    anchors: [nalgebra::Point2<f32>; 2],
) -> rapier2d::prelude::GenericJoint {
    let number = |name, default: f32| {
        rope.get::<f32>(name)
            .ok()
            .filter(|value| value.is_finite())
            .unwrap_or(default)
            .max(0.0)
    };
    let shortest = number("min_length", 0.0);
    let longest = number("max_length", 0.0).max(shortest).max(0.001);
    let stiffness = number("stiffness", 1.0).min(1.0);
    let damping = number("damping", 0.0).min(1.0);
    let spring = |length: f32, stiffness: f32, damping: f32| {
        // As the bolts have it. Damping of 1 lets nothing swing.
        let stiffness = 5.0 + stiffness * stiffness * 5000.0;
        rapier2d::prelude::SpringJointBuilder::new(
            length,
            stiffness,
            2.0 * stiffness.sqrt() * damping,
        )
        .spring_model(rapier2d::prelude::MotorModel::AccelerationBased)
        .local_anchor1(anchors[0])
        .local_anchor2(anchors[1])
        .build()
        .into()
    };
    if distance < shortest {
        spring(shortest, 1.0, 1.0)
    } else if stiffness < 0.999 && distance > longest {
        spring(longest, stiffness, damping)
    } else {
        // Out of reach while it is slack, or the elastic part couldn't stretch.
        let limit = if stiffness < 0.999 {
            f32::MAX / 4.0
        } else {
            longest
        };
        RopeJointBuilder::new(limit)
            .local_anchor1(anchors[0])
            .local_anchor2(anchors[1])
            .contacts_enabled(true)
            .build()
            .into()
    }
}

/// Lets bodies through the bottom and the sides of one-way colliders.
pub(super) struct OneWayPlatforms;

impl PhysicsHooks for OneWayPlatforms {
    fn modify_solver_contacts(&self, context: &mut ContactModificationContext) {
        let one_way = |collider: &Collider| {
            collider
                .active_hooks()
                .contains(ActiveHooks::MODIFY_SOLVER_CONTACTS)
        };
        let first = &context.colliders[context.collider1];
        let second = &context.colliders[context.collider2];
        // The side that carries, where Y points down.
        let up = |collider: &Collider| collider.rotation() * vector![0.0, -1.0];
        let allowed = if one_way(first) {
            up(first)
        } else if one_way(second) {
            -up(second)
        } else {
            return;
        };
        let allowed = first.rotation().inverse() * allowed;
        context.update_as_oneway_platform(&allowed, std::f32::consts::FRAC_PI_4);
    }
}

/// Which colliders a query looks at.
#[derive(Default)]
struct Wanted {
    groups: Option<InteractionGroups>,
    without_triggers: bool,
    excluded: Option<usize>,
}

impl Wanted {
    fn new(options: Option<&Table>) -> mlua::Result<Self> {
        let Some(options) = options else {
            return Ok(Self::default());
        };
        let bits = |name| -> mlua::Result<Option<Group>> {
            // -1 is every layer, as in the Inspector.
            Ok(options
                .get::<Option<f64>>(name)?
                .map(|bits| Group::from_bits_retain(bits as i64 as u32)))
        };
        let (layer, mask) = (bits("layer")?, bits("mask")?);
        Ok(Self {
            groups: (layer.is_some() || mask.is_some()).then(|| {
                InteractionGroups::new(
                    layer.unwrap_or(Group::from_bits_retain(1)),
                    mask.unwrap_or(Group::ALL),
                )
            }),
            without_triggers: options.get::<Option<bool>>("include_triggers")? == Some(false),
            excluded: options.get("exclude_entity_id")?,
        })
    }

    fn accepts(&self, world: &PhysicsWorld, handle: ColliderHandle) -> bool {
        let Some(index) = world.collider_map.get(&handle) else {
            return false;
        };
        let sync = &world.collider_sync[*index];
        !(self.without_triggers && world.colliders[handle].is_sensor())
            && self
                .excluded
                .is_none_or(|excluded| excluded != sync.entity_id && excluded != sync.owner_id)
    }
}

fn finite<const COUNT: usize>(values: [f32; COUNT], what: &str) -> mlua::Result<()> {
    if values.iter().all(|value| value.is_finite()) {
        Ok(())
    } else {
        Err(mlua::Error::external(format!("{what} must be finite")))
    }
}

/// The colliders of the last step, and what finds them quickly.
fn query<T>(
    shared: &SharedPhysicsWorld,
    wanted: &Wanted,
    empty: T,
    run: impl FnOnce(&PhysicsWorld, &QueryPipeline, QueryFilter) -> mlua::Result<T>,
) -> mlua::Result<T> {
    let world = shared
        .try_borrow()
        .map_err(|_| mlua::Error::external("physics2d can't be asked while it moves bodies"))?;
    let Some(world) = world.as_ref() else {
        return Ok(empty);
    };
    let mut queries = world
        .queries
        .try_borrow_mut()
        .map_err(|_| mlua::Error::external("a physics2d query is already running"))?;
    let pipeline = queries.get_or_insert_with(|| {
        let mut pipeline = QueryPipeline::with_query_dispatcher(DefaultQueryDispatcher);
        pipeline.update(&world.colliders);
        pipeline
    });
    let accepts = |handle: ColliderHandle, _: &Collider| wanted.accepts(world, handle);
    let mut filter = QueryFilter::new().predicate(&accepts);
    if let Some(groups) = wanted.groups {
        filter = filter.groups(groups);
    }
    run(world, pipeline, filter)
}

fn hit_table(
    lua: &Lua,
    world: &PhysicsWorld,
    handle: ColliderHandle,
    distance: f32,
    point: nalgebra::Point2<f32>,
    normal: nalgebra::Vector2<f32>,
) -> mlua::Result<Table> {
    let sync = &world.collider_sync[world.collider_map[&handle]];
    let hit = lua.create_table()?;
    hit.set("entity_id", sync.entity_id)?;
    hit.set("entity", world.entity_by_id.get(&sync.entity_id).cloned())?;
    hit.set("distance", distance)?;
    hit.set("x", point.x)?;
    hit.set("y", point.y)?;
    hit.set("normal_x", normal.x)?;
    hit.set("normal_y", normal.y)?;
    hit.set("is_trigger", sync.is_trigger)?;
    Ok(hit)
}

fn direction(x: f32, y: f32) -> mlua::Result<nalgebra::Vector2<f32>> {
    vector![x, y]
        .try_normalize(1.0e-12)
        .ok_or_else(|| mlua::Error::external("a physics2d ray needs a direction"))
}

/// The entities whose colliders overlap a shape, by id.
fn overlapping(
    lua: &Lua,
    shared: &SharedPhysicsWorld,
    shape: &dyn Shape,
    place: Pose,
    options: Option<Table>,
) -> mlua::Result<Table> {
    let wanted = Wanted::new(options.as_ref())?;
    query(
        shared,
        &wanted,
        lua.create_table()?,
        |world, pipeline, filter| {
            let mut ids = Vec::new();
            pipeline.intersections_with_shape(
                &world.bodies,
                &world.colliders,
                &place,
                shape,
                filter,
                |handle| {
                    ids.push(world.collider_sync[world.collider_map[&handle]].entity_id);
                    true
                },
            );
            ids.sort_unstable();
            lua.create_sequence_from(ids.iter().filter_map(|id| world.entity_by_id.get(id)))
        },
    )
}

/// Add the global `physics2d`.
pub(super) fn install(lua: &Lua, shared: &SharedPhysicsWorld) -> mlua::Result<()> {
    type RayArguments = (f32, f32, f32, f32, Option<f32>, Option<Table>);
    let module = lua.create_table()?;
    let world = Rc::clone(shared);
    module.set(
        "raycast",
        lua.create_function(
            move |lua, (x, y, dx, dy, distance, options): RayArguments| {
                finite([x, y, dx, dy], "a physics2d ray")?;
                let ray = Ray::new(point![x, y], direction(dx, dy)?);
                let wanted = Wanted::new(options.as_ref())?;
                query(&world, &wanted, None, |world, pipeline, filter| {
                    pipeline
                        .cast_ray_and_get_normal(
                            &world.bodies,
                            &world.colliders,
                            &ray,
                            distance.unwrap_or(f32::MAX).max(0.0),
                            true,
                            filter,
                        )
                        .map(|(handle, hit)| {
                            let toi = hit.time_of_impact;
                            hit_table(lua, world, handle, toi, ray.point_at(toi), hit.normal)
                        })
                        .transpose()
                })
            },
        )?,
    )?;
    let world = Rc::clone(shared);
    module.set(
        "raycastAll",
        lua.create_function(
            move |lua, (x, y, dx, dy, distance, options): RayArguments| {
                finite([x, y, dx, dy], "a physics2d ray")?;
                let ray = Ray::new(point![x, y], direction(dx, dy)?);
                let wanted = Wanted::new(options.as_ref())?;
                query(
                    &world,
                    &wanted,
                    lua.create_table()?,
                    |world, pipeline, filter| {
                        let mut hits = Vec::new();
                        pipeline.intersections_with_ray(
                            &world.bodies,
                            &world.colliders,
                            &ray,
                            distance.unwrap_or(f32::MAX).max(0.0),
                            true,
                            filter,
                            |handle, hit| {
                                hits.push((handle, hit));
                                true
                            },
                        );
                        hits.sort_by(|(a, left), (b, right)| {
                            left.time_of_impact
                                .total_cmp(&right.time_of_impact)
                                .then(world.collider_map[a].cmp(&world.collider_map[b]))
                        });
                        let list = lua.create_table()?;
                        for (handle, hit) in hits {
                            let toi = hit.time_of_impact;
                            list.push(hit_table(
                                lua,
                                world,
                                handle,
                                toi,
                                ray.point_at(toi),
                                hit.normal,
                            )?)?;
                        }
                        Ok(list)
                    },
                )
            },
        )?,
    )?;
    let world = Rc::clone(shared);
    module.set(
        "circleCast",
        lua.create_function(
            move |lua,
                  (x, y, radius, dx, dy, options): (f32, f32, f32, f32, f32, Option<Table>)| {
                finite([x, y, radius, dx, dy], "a physics2d cast")?;
                let movement = vector![dx, dy];
                let distance = movement.norm();
                let wanted = Wanted::new(options.as_ref())?;
                let ball = rapier2d::prelude::Ball::new(radius.max(0.0001));
                query(&world, &wanted, None, |world, pipeline, filter| {
                    let Some((handle, hit)) = pipeline.cast_shape(
                        &world.bodies,
                        &world.colliders,
                        &Pose::translation(x, y),
                        &movement,
                        &ball,
                        ShapeCastOptions::with_max_time_of_impact(1.0),
                        filter,
                    ) else {
                        return Ok(None);
                    };
                    // The first shape is the collider, in its own space.
                    let place = world.colliders[handle].position();
                    hit_table(
                        lua,
                        world,
                        handle,
                        hit.time_of_impact * distance,
                        place * hit.witness1,
                        place * hit.normal1.into_inner(),
                    )
                    .map(Some)
                })
            },
        )?,
    )?;
    let world = Rc::clone(shared);
    module.set(
        "overlapCircle",
        lua.create_function(
            move |lua, (x, y, radius, options): (f32, f32, f32, Option<Table>)| {
                finite([x, y, radius], "a physics2d circle")?;
                let ball = rapier2d::prelude::Ball::new(radius.max(0.0001));
                overlapping(lua, &world, &ball, Pose::translation(x, y), options)
            },
        )?,
    )?;
    let world = Rc::clone(shared);
    module.set(
        "overlapBox",
        lua.create_function(
            move |lua,
                  (x, y, w, h, rotation, options): (
                f32,
                f32,
                f32,
                f32,
                Option<f32>,
                Option<Table>,
            )| {
                let rotation = rotation.unwrap_or(0.0);
                finite([x, y, w, h, rotation], "a physics2d box")?;
                let half = vector![w * 0.5, h * 0.5];
                let shape =
                    rapier2d::prelude::Cuboid::new(half.map(|half: f32| half.abs().max(0.0001)));
                // Like entities, from the top left corner and around the middle.
                let place = Pose::new(vector![x + half.x, y + half.y], rotation);
                overlapping(lua, &world, &shape, place, options)
            },
        )?,
    )?;
    let world = Rc::clone(shared);
    module.set(
        "overlapPoint",
        lua.create_function(move |lua, (x, y, options): (f32, f32, Option<Table>)| {
            finite([x, y], "a physics2d point")?;
            let ball = rapier2d::prelude::Ball::new(0.001);
            overlapping(lua, &world, &ball, Pose::translation(x, y), options)
        })?,
    )?;
    lua.globals().set("physics2D", module.clone())?;
    lua.globals().set("physics2d", module)
}

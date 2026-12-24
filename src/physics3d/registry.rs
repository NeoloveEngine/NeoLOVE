//! The 3D colliders of a running game, kept in query order with their bounds.
//!
//! Every moving body asks what is around it each frame. Keeping each collider's
//! bounds until the collider changes makes that a quick pass over boxes, and
//! only the few colliders nearby are copied.

use super::{
    Aabb3D, Collider3D, ColliderShape3D, Physics3dError, Physics3dResult, QueryFilter3D, Ray3D,
    RaycastHit3D, add, nearest_ray_hit, sub,
};
use crate::render3d::Vec3;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

#[derive(Clone, Copy)]
enum Bounds {
    /// Not measured since the collider last changed.
    Stale,
    Known(Aabb3D),
    /// They can't be measured, for instance because a scale is zero. Queries
    /// always look at such a collider, so that they report the problem.
    Invalid,
}

/// Which cells of a coarse grid each collider touches, by place.
#[derive(Default)]
struct Grid {
    size: f32,
    cells: HashMap<[i32; 3], Vec<u32>, BuildHasherDefault<CellHasher>>,
    /// Colliders over too many cells, or that can't be measured.
    wide: Vec<u32>,
    /// The first and last cell of each collider. `None` if it is wide.
    spans: Vec<Option<[[i32; 3]; 2]>>,
    /// For each collider, the last query that found it.
    found: Vec<u32>,
    query: u32,
}

/// Mixes the three coordinates of a cell.
#[derive(Default)]
struct CellHasher(u64);

impl Hasher for CellHasher {
    fn finish(&self) -> u64 {
        self.0 ^ self.0 >> 32
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.write_i32(i32::from(*byte));
        }
    }

    fn write_i32(&mut self, value: i32) {
        self.0 = (self.0.rotate_left(21) ^ value as u32 as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }

    fn write_usize(&mut self, value: usize) {
        self.write_i32(value as i32);
    }
}

/// A collider or query over more cells than this is not looked up by cell.
const MAX_CELLS: i64 = 64;

impl Grid {
    fn span(&self, bounds: Aabb3D) -> Option<[[i32; 3]; 2]> {
        let cell = |value: f32| (value / self.size).floor();
        let corners =
            [bounds.min, bounds.max].map(|corner| [cell(corner.x), cell(corner.y), cell(corner.z)]);
        if !corners.iter().flatten().all(|value| value.abs() < 1.0e9) {
            return None;
        }
        let span = corners.map(|corner| corner.map(|value| value as i32));
        let count: i64 = (0..3)
            .map(|axis| i64::from(span[1][axis] - span[0][axis]) + 1)
            .product();
        (count <= MAX_CELLS).then_some(span)
    }

    fn cells_of([first, last]: [[i32; 3]; 2]) -> impl Iterator<Item = [i32; 3]> {
        (first[0]..=last[0]).flat_map(move |x| {
            (first[1]..=last[1]).flat_map(move |y| (first[2]..=last[2]).map(move |z| [x, y, z]))
        })
    }

    fn add(&mut self, place: usize, bounds: Option<Aabb3D>) {
        let span = bounds.and_then(|bounds| self.span(bounds));
        self.spans[place] = span;
        match span {
            Some(span) => {
                for cell in Self::cells_of(span) {
                    self.cells.entry(cell).or_default().push(place as u32);
                }
            }
            None => self.wide.push(place as u32),
        }
    }

    fn change(&mut self, place: usize, bounds: Option<Aabb3D>) {
        let old = self.spans[place];
        if old.is_some() && old == bounds.and_then(|bounds| self.span(bounds)) {
            return;
        }
        let forget = |places: &mut Vec<u32>| {
            if let Some(index) = places.iter().position(|other| *other == place as u32) {
                places.swap_remove(index);
            }
        };
        match old {
            Some(span) => {
                for cell in Self::cells_of(span) {
                    if let Some(places) = self.cells.get_mut(&cell) {
                        forget(places);
                        if places.is_empty() {
                            self.cells.remove(&cell);
                        }
                    }
                }
            }
            None => forget(&mut self.wide),
        }
        self.add(place, bounds);
    }

    fn rebuild(&mut self, bounds: &[Bounds]) {
        // Cells a little larger than most colliders.
        let mut sizes: Vec<f32> = bounds
            .iter()
            .filter_map(|bounds| bounds.known())
            .map(|bounds| {
                let size = sub(bounds.max, bounds.min);
                size.x.max(size.y).max(size.z)
            })
            .collect();
        let middle = sizes.len() / 2;
        self.size = match sizes.is_empty() {
            true => 1.0,
            false => {
                (*sizes.select_nth_unstable_by(middle, f32::total_cmp).1 * 1.5).clamp(0.01, 1.0e6)
            }
        };
        self.cells.clear();
        self.wide.clear();
        self.spans.clear();
        self.spans.resize(bounds.len(), None);
        self.found.clear();
        self.found.resize(bounds.len(), 0);
        self.query = 0;
        for (place, bounds) in bounds.iter().enumerate() {
            self.add(place, bounds.known());
        }
    }

    /// Every collider that may touch `area`, once each, in no particular order.
    /// `None` if that would take longer than looking at all of them.
    fn around(&mut self, area: Aabb3D) -> Option<Vec<u32>> {
        let span = self.span(area)?;
        if self.query == u32::MAX {
            self.found.fill(0);
            self.query = 0;
        }
        self.query += 1;
        let mut found = self.wide.clone();
        for cell in Self::cells_of(span) {
            for place in self.cells.get(&cell).into_iter().flatten() {
                if std::mem::replace(&mut self.found[*place as usize], self.query) != self.query {
                    found.push(*place);
                }
            }
        }
        Some(found)
    }
}

impl Bounds {
    fn known(&self) -> Option<Aabb3D> {
        match self {
            Bounds::Known(bounds) => Some(*bounds),
            _ => None,
        }
    }
}

#[derive(Default)]
pub(crate) struct ColliderRegistry {
    // One element per collider in each, ordered by collider id and then by when
    // they were added. Keys are addresses, which differ from run to run.
    keys: Vec<usize>,
    added: Vec<u64>,
    next_added: u64,
    colliders: Vec<Collider3D>,
    bounds: Vec<Bounds>,
    /// What each collider was made from, until something else changes it.
    sources: Vec<Option<Box<[u8]>>>,
    places: HashMap<usize, usize>,
    /// Places whose bounds are stale. Ignored while the grid is not built.
    stale: Vec<u32>,
    grid: Grid,
    grid_built: bool,
    unordered: bool,
    meshes: usize,
    /// Keys of colliders that were added, changed or removed since
    /// `take_changes`. `None` while nobody asks.
    changes: Option<Vec<usize>>,
}

fn is_mesh(collider: &Collider3D) -> bool {
    matches!(collider.shape, ColliderShape3D::TriangleMesh(_))
}

impl ColliderRegistry {
    pub(crate) fn get(&self, key: usize) -> Option<&Collider3D> {
        self.places.get(&key).map(|place| &self.colliders[*place])
    }

    pub(crate) fn insert(&mut self, key: usize, collider: Collider3D) {
        self.meshes += usize::from(is_mesh(&collider));
        if let Some(&place) = self.places.get(&key) {
            self.meshes -= usize::from(is_mesh(&self.colliders[place]));
            self.unordered |= self.colliders[place].id != collider.id;
            self.colliders[place] = collider;
            self.changed(place);
            self.sources[place] = None;
        } else {
            self.places.insert(key, self.keys.len());
            self.keys.push(key);
            self.added.push(self.next_added);
            self.next_added += 1;
            self.colliders.push(collider);
            self.bounds.push(Bounds::Stale);
            self.sources.push(None);
            self.unordered = true;
            self.grid_built = false;
            if let Some(changes) = &mut self.changes {
                changes.push(key);
            }
        }
    }

    /// Insert a collider that is made from `source`.
    pub(crate) fn insert_from(&mut self, key: usize, source: &[u8], collider: Collider3D) {
        self.insert(key, collider);
        if let Some(place) = self.places.get(&key) {
            self.sources[*place] = Some(source.into());
        }
    }

    /// Whether the collider is still just what `source` made it.
    pub(crate) fn is_from(&self, key: usize, source: &[u8]) -> bool {
        self.places
            .get(&key)
            .is_some_and(|place| self.sources[*place].as_deref() == Some(source))
    }

    pub(crate) fn remove(&mut self, key: usize) {
        let Some(place) = self.places.remove(&key) else {
            return;
        };
        if let Some(changes) = &mut self.changes {
            changes.push(key);
        }
        self.meshes -= usize::from(is_mesh(&self.colliders[place]));
        self.keys.swap_remove(place);
        self.added.swap_remove(place);
        self.colliders.swap_remove(place);
        self.bounds.swap_remove(place);
        self.sources.swap_remove(place);
        if let Some(moved) = self.keys.get(place) {
            self.places.insert(*moved, place);
            self.unordered = true;
        }
        self.grid_built = false;
    }

    /// Start over: the next `take_changes` gives every collider.
    pub(crate) fn forget_changes(&mut self) {
        self.changes = None;
    }

    /// The keys of colliders that something else than `place_entity` changed
    /// since the last call, in order, or of every collider on the first.
    pub(crate) fn take_changes(&mut self) -> Physics3dResult<Vec<usize>> {
        self.refresh()?;
        let Some(changes) = self.changes.replace(Vec::new()) else {
            return Ok(self.keys.clone());
        };
        // Keys are addresses. Bring them in an order that every run shares.
        let mut seen = std::collections::HashSet::with_capacity(changes.len());
        let (mut places, mut gone) = (Vec::new(), Vec::new());
        for key in changes {
            if seen.insert(key) {
                match self.places.get(&key) {
                    Some(place) => places.push(*place),
                    None => gone.push(key),
                }
            }
        }
        places.sort_unstable();
        gone.extend(places.into_iter().map(|place| self.keys[place]));
        Ok(gone)
    }

    #[cfg(not(neolove_2d))]
    /// The colliders of some bodies, those of child entities included.
    pub(crate) fn keys_of_bodies(&mut self, bodies: &[u64]) -> Vec<usize> {
        if bodies.is_empty() {
            return Vec::new();
        }
        self.order();
        let bodies: std::collections::HashSet<_> = bodies.iter().copied().collect();
        let colliders = self.keys.iter().zip(&self.colliders);
        colliders
            .filter(|(_, collider)| bodies.contains(&collider.body()))
            .map(|(key, _)| *key)
            .collect()
    }

    /// Bring the colliders of an entity where the simulation moved it.
    pub(crate) fn place_entity(&mut self, id: u64, mut change: impl FnMut(&mut Collider3D)) {
        self.order();
        for place in self.places_of(id) {
            change(&mut self.colliders[place]);
            self.moved(place);
            self.sources[place] = None;
        }
    }

    #[cfg(not(neolove_2d))]
    /// Bring a collider of a child entity where the simulation moved its body.
    pub(crate) fn place(&mut self, key: usize, change: impl FnOnce(&mut Collider3D)) {
        if let Some(&place) = self.places.get(&key) {
            change(&mut self.colliders[place]);
            self.moved(place);
            self.sources[place] = None;
        }
    }

    fn changed(&mut self, place: usize) {
        if let Some(changes) = &mut self.changes {
            changes.push(self.keys[place]);
        }
        self.moved(place);
    }

    /// The bounds of a collider must be measured again.
    fn moved(&mut self, place: usize) {
        if !matches!(self.bounds[place], Bounds::Stale) {
            self.stale.push(place as u32);
        }
        self.bounds[place] = Bounds::Stale;
    }

    /// Change a collider in place, keeping its mesh acceleration data.
    pub(crate) fn update(&mut self, key: usize, change: impl FnOnce(&mut Collider3D)) -> bool {
        let Some(&place) = self.places.get(&key) else {
            return false;
        };
        let collider = &mut self.colliders[place];
        let (id, mesh) = (collider.id, is_mesh(collider));
        change(collider);
        self.unordered |= collider.id != id;
        self.meshes = self.meshes + usize::from(is_mesh(collider)) - usize::from(mesh);
        self.changed(place);
        self.sources[place] = None;
        true
    }

    /// Change every collider of one entity.
    pub(crate) fn update_entity(&mut self, id: u64, mut change: impl FnMut(&mut Collider3D)) {
        self.order();
        for place in self.places_of(id) {
            change(&mut self.colliders[place]);
            self.changed(place);
            self.sources[place] = None;
        }
    }

    /// Every collider, ordered by id. Meshes that changed are taken up first.
    pub(crate) fn all(&mut self) -> Physics3dResult<&[Collider3D]> {
        self.refresh()?;
        Ok(&self.colliders)
    }

    pub(crate) fn entity(&mut self, id: u64) -> Physics3dResult<&[Collider3D]> {
        self.refresh()?;
        let places = self.places_of(id);
        Ok(&self.colliders[places])
    }

    /// The colliders of `entity` and those that may touch `area`, in order.
    pub(crate) fn near(
        &mut self,
        entity: u64,
        area: Aabb3D,
    ) -> Physics3dResult<Vec<(usize, Collider3D)>> {
        self.refresh()?;
        self.measure();
        let own = self.places_of(entity);
        let mut places = match self.grid.around(area) {
            Some(mut places) => {
                places.extend(own.clone().map(|place| place as u32));
                places.sort_unstable();
                places.dedup();
                places
            }
            None => (0..self.colliders.len() as u32).collect(),
        };
        places.retain(|place| {
            let place = *place as usize;
            own.contains(&place)
                || self.bounds[place]
                    .known()
                    .is_none_or(|bounds| bounds.overlaps(area))
        });
        let found = places.into_iter().map(|place| place as usize);
        let found = found
            .map(|place| (self.keys[place], self.colliders[place].clone()))
            .collect();
        Ok(found)
    }

    pub(crate) fn raycast(
        &mut self,
        ray: Ray3D,
        max_distance: f32,
        query: QueryFilter3D,
        excluded: Option<u64>,
    ) -> Physics3dResult<Option<RaycastHit3D>> {
        self.refresh()?;
        self.measure();
        nearest_ray_hit(
            self.colliders
                .iter()
                .zip(self.bounds.iter().map(Bounds::known))
                .filter(|(collider, _)| Some(collider.id) != excluded),
            ray,
            max_distance,
            query,
        )
    }

    /// Measure what changed, and put it in its new cells. The registry must be
    /// in order.
    fn measure(&mut self) {
        let measured = |collider: &Collider3D| match collider.world_aabb() {
            Ok(bounds) => Bounds::Known(bounds),
            Err(_) => Bounds::Invalid,
        };
        if !std::mem::replace(&mut self.grid_built, true) {
            self.stale.clear();
            for (bounds, collider) in self.bounds.iter_mut().zip(&self.colliders) {
                if let Bounds::Stale = bounds {
                    *bounds = measured(collider);
                }
            }
            self.grid.rebuild(&self.bounds);
        }
        for place in std::mem::take(&mut self.stale) {
            let place = place as usize;
            self.bounds[place] = measured(&self.colliders[place]);
            self.grid.change(place, self.bounds[place].known());
        }
    }

    fn refresh(&mut self) -> Physics3dResult<()> {
        self.order();
        if self.meshes > 0 {
            for place in 0..self.colliders.len() {
                let collider = &mut self.colliders[place];
                if is_mesh(collider) && collider.refresh_mesh_if_changed()? {
                    self.changed(place);
                }
            }
        }
        Ok(())
    }

    /// Where the colliders of an entity are. The registry must be in order.
    fn places_of(&self, id: u64) -> std::ops::Range<usize> {
        let start = self.colliders.partition_point(|collider| collider.id < id);
        let count = self.colliders[start..]
            .iter()
            .take_while(|collider| collider.id == id)
            .count();
        start..start + count
    }

    fn order(&mut self) {
        if !std::mem::take(&mut self.unordered) {
            return;
        }
        self.grid_built = false;
        let mut entries: Vec<_> = self
            .keys
            .drain(..)
            .zip(self.added.drain(..))
            .zip(self.colliders.drain(..))
            .zip(self.bounds.drain(..).zip(self.sources.drain(..)))
            .collect();
        entries.sort_by_key(|(((_, added), collider), _)| (collider.id, *added));
        for (place, (((key, added), collider), (bounds, source))) in entries.into_iter().enumerate()
        {
            self.places.insert(key, place);
            self.keys.push(key);
            self.added.push(added);
            self.colliders.push(collider);
            self.bounds.push(bounds);
            self.sources.push(source);
        }
    }
}

/// The space that colliders pass through or come close to while they move.
#[derive(Default)]
pub(crate) struct Reach(Option<Aabb3D>);

impl Reach {
    /// Add a collider at its place, and `movement` further.
    pub(crate) fn add(&mut self, collider: &Collider3D, movement: Vec3) -> Physics3dResult<()> {
        let bounds = collider.world_aabb()?;
        self.add_bounds(bounds);
        self.add_bounds(Aabb3D {
            min: add(bounds.min, movement),
            max: add(bounds.max, movement),
        });
        Ok(())
    }

    pub(crate) fn add_bounds(&mut self, bounds: Aabb3D) {
        self.0 = Some(self.0.map_or(bounds, |reach| reach.union(bounds)));
    }

    /// The space, with `extra` and room for rounding on every side.
    pub(crate) fn area(&self, extra: f32) -> Physics3dResult<Option<Aabb3D>> {
        let Some(bounds) = self.0 else {
            return Ok(None);
        };
        let size = sub(bounds.max, bounds.min);
        let far = [bounds.min, bounds.max]
            .iter()
            .flat_map(|corner| [corner.x.abs(), corner.y.abs(), corner.z.abs()])
            .fold(0.0, f32::max);
        let margin = extra + 0.01 + size.x.max(size.y).max(size.z) * 0.01 + far * 1.0e-5;
        if !margin.is_finite() {
            return Err(Physics3dError::InvalidTransform(
                "collider reach overflowed".into(),
            ));
        }
        let margin = Vec3::new(margin, margin, margin);
        Ok(Some(Aabb3D {
            min: sub(bounds.min, margin),
            max: add(bounds.max, margin),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{contacts_for, raycast_nearest, sweep_collider_hits};
    use super::*;
    use crate::rng::Rng;

    fn range(rng: &mut Rng, low: f32, high: f32) -> f32 {
        low + (high - low) * (rng.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }

    fn random_collider(rng: &mut Rng, id: u64) -> Collider3D {
        let mut next = |low, high| range(rng, low, high);
        let shape = match next(0.0, 3.0) as u32 {
            0 => ColliderShape3D::Sphere {
                radius: next(0.2, 1.0),
            },
            1 => ColliderShape3D::Capsule {
                radius: next(0.2, 0.7),
                half_height: next(0.1, 1.0),
            },
            _ => {
                // Now and then something like a floor.
                let wide = if next(0.0, 1.0) > 0.9 { 12.0 } else { 1.0 };
                ColliderShape3D::Box {
                    half_extents: Vec3::new(next(0.2, 1.5) * wide, next(0.2, 1.5), next(0.2, 1.5)),
                }
            }
        };
        let mut collider = Collider3D::new(id, shape);
        collider.transform.position = Vec3::new(next(-6.0, 6.0), next(-6.0, 6.0), next(-6.0, 6.0));
        collider.transform.euler = Vec3::new(next(0.0, 360.0), next(0.0, 360.0), 0.0);
        collider.transform.scale = Vec3::new(next(0.5, 1.5), next(0.5, 1.5), next(0.5, 1.5));
        collider.enabled = next(0.0, 1.0) > 0.1;
        collider.is_trigger = next(0.0, 1.0) > 0.8;
        collider
    }

    #[test]
    fn nearby_colliders_give_the_results_of_checking_all() {
        let mut rng = Rng::from_seed(7);
        let mut registry = ColliderRegistry::default();
        // Keys in another order than ids, and some entities with two colliders.
        for index in 0..120u64 {
            let collider = random_collider(&mut rng, index / 2 * 7 % 61);
            registry.insert(1000 - index as usize, collider);
        }
        let (mut found, mut skipped) = (0, 0);
        for round in 0..400usize {
            match round % 4 {
                0 => registry.remove(1000 - round % 120),
                1 => registry.insert(
                    1000 - round % 120,
                    random_collider(&mut rng, round as u64 % 61),
                ),
                2 => registry.update_entity(round as u64 % 61, |collider| {
                    collider.transform.position.x += 0.4
                }),
                _ => {}
            }
            let id = round as u64 * 5 % 61;
            let movement = Vec3::new(range(&mut rng, -3.0, 3.0), range(&mut rng, -3.0, 3.0), 0.3);
            let mut all = registry.all().unwrap().to_vec();
            assert!(all.is_sorted_by_key(|collider| collider.id));
            let mut reach = Reach::default();
            for own in registry.entity(id).unwrap() {
                reach.add(own, movement).unwrap();
            }
            let Some(area) = reach.area(0.0).unwrap() else {
                continue;
            };
            let mut near: Vec<Collider3D> = registry
                .near(id, area)
                .unwrap()
                .into_iter()
                .map(|(_, collider)| collider)
                .collect();
            skipped += all.len() - near.len();
            for own in all
                .iter()
                .filter(|collider| collider.id == id && collider.enabled)
            {
                let sweep = |colliders: &[Collider3D]| {
                    format!(
                        "{:?}",
                        sweep_collider_hits(colliders, own, movement, Some(id)).unwrap()
                    )
                };
                assert_eq!(sweep(&all), sweep(&near));
            }
            let contacts = |colliders: &mut [Collider3D]| {
                for own in colliders.iter_mut().filter(|collider| collider.id == id) {
                    own.transform.position = add(own.transform.position, movement);
                }
                contacts_for(colliders, |_, collider| collider.id == id)
                    .unwrap()
                    .iter()
                    .map(|c| {
                        format!(
                            "{} {} {:?} {:?} {} {:?}",
                            c.first_id, c.second_id, c.normal, c.point, c.penetration, c.quality
                        )
                    })
                    .collect::<Vec<_>>()
            };
            let mut expected = contacts(&mut all);
            let mut actual = contacts(&mut near);
            // Several colliders of one entity are paired by the general sweep,
            // whose order depends on the axis it picks.
            expected.sort();
            actual.sort();
            assert_eq!(expected, actual);
            found += expected.len();

            let all = registry.all().unwrap().to_vec();
            let origin = Vec3::new(
                -20.0,
                range(&mut rng, -5.0, 5.0),
                range(&mut rng, -5.0, 5.0),
            );
            let ray = Ray3D::new(origin, Vec3::new(1.0, range(&mut rng, -0.2, 0.2), 0.0)).unwrap();
            let others: Vec<_> = all
                .iter()
                .filter(|collider| collider.id != id)
                .cloned()
                .collect();
            let query = QueryFilter3D::default();
            assert_eq!(
                format!("{:?}", raycast_nearest(&others, ray, 100.0, query).unwrap()),
                format!(
                    "{:?}",
                    registry.raycast(ray, 100.0, query, Some(id)).unwrap()
                ),
            );
        }
        assert!(found > 100 && skipped > 1000, "{found} {skipped}");
    }

    #[test]
    fn unmeasurable_colliders_are_always_looked_at() {
        let mut registry = ColliderRegistry::default();
        let mut rng = Rng::from_seed(1);
        registry.insert(1, random_collider(&mut rng, 1));
        let mut flat = random_collider(&mut rng, 2);
        flat.shape = ColliderShape3D::Box {
            half_extents: Vec3::new(1.0, 1.0, 1.0),
        };
        flat.transform.scale.x = 0.0;
        flat.transform.position.x = 1.0e4;
        registry.insert(2, flat);
        let mut reach = Reach::default();
        reach
            .add(&registry.entity(1).unwrap()[0], Vec3::ZERO)
            .unwrap();
        assert_eq!(
            registry
                .near(1, reach.area(0.0).unwrap().unwrap())
                .unwrap()
                .len(),
            2
        );
        registry.remove(2);
        registry.remove(2);
        assert_eq!(
            registry
                .near(1, reach.area(0.0).unwrap().unwrap())
                .unwrap()
                .len(),
            1
        );
    }
}

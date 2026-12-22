//! World-space lookup of the ambient occluders around a point.
//!
//! The mesh shader finds a pixel's occluders here instead of receiving a list
//! per mesh. Meshes keep sharing one instanced draw, and a receiver of any
//! size gets contact shading everywhere on it.
use super::{AmbientOccluder3D, Vec3};

/// Occluders evaluated per pixel: at most this many wide ones, which are
/// checked everywhere, plus this many from the pixel's own bucket.
const MAX_WIDE: usize = 32;
const MAX_PER_BUCKET: usize = 48;
/// An occluder reaching more cells than this counts as wide.
const WIDE_CELLS: u64 = 256;
/// Wide occluders beyond [`MAX_WIDE`] still go into the grid up to this size.
const MAX_CELLS: u64 = 16_384;

#[derive(Default)]
pub(crate) struct OccluderGrid3D {
    /// Wide occluders first.
    pub occluders: Vec<AmbientOccluder3D>,
    pub wide: usize,
    /// Start and count in `indices` for every bucket; a power of two long.
    pub buckets: Vec<[u32; 2]>,
    pub indices: Vec<u32>,
    /// Cell size across (X and Z) and up (Y).
    pub cell: [f32; 2],
}

/// Half extents along the world axes, undoing the occluder's turned frame.
fn world_half_extent(occluder: &AmbientOccluder3D) -> Vec3 {
    let half = occluder.max.sub(occluder.min).scale(0.5);
    if occluder.yaw == 0.0 {
        return half;
    }
    let (sin, cos) = occluder.yaw.sin_cos();
    Vec3::new(
        half.x * cos.abs() + half.z * sin.abs(),
        half.y,
        half.x * sin.abs() + half.z * cos.abs(),
    )
}

fn hash(cell: [i32; 3], mask: u32) -> usize {
    let hash = (cell[0] as u32).wrapping_mul(73_856_093)
        ^ (cell[1] as u32).wrapping_mul(19_349_663)
        ^ (cell[2] as u32).wrapping_mul(83_492_791);
    (hash & mask) as usize
}

/// The cells an occluder can darken: its bounds grown by the AO radius.
struct Reach {
    from: [i32; 3],
    to: [i32; 3],
    cells: u64,
}

impl OccluderGrid3D {
    pub(crate) fn new(occluders: &[AmbientOccluder3D], radius: f32) -> Self {
        let mut extents: Vec<f32> = occluders
            .iter()
            .map(|occluder| {
                let half = world_half_extent(occluder);
                half.x.max(half.z)
            })
            .collect();
        if extents.is_empty() {
            return Self {
                buckets: vec![[0; 2]],
                cell: [1.0; 2],
                ..Self::default()
            };
        }
        let middle = extents.len() / 2;
        let typical = *extents.select_nth_unstable_by(middle, f32::total_cmp).1;
        let across = radius.max(typical).max(1.0e-3);
        // Scenes are mostly flat, so taller cells mean fewer entries.
        let cell = [across, across * 4.0];
        let index = |value: f32, axis: usize| (value / cell[usize::from(axis == 1)]).floor() as i32;
        let reach = |occluder: &AmbientOccluder3D| {
            let half = world_half_extent(occluder).add(Vec3::new(radius, radius, radius));
            let (low, high) = (occluder.center.sub(half), occluder.center.add(half));
            let from = [index(low.x, 0), index(low.y, 1), index(low.z, 2)];
            let to = [index(high.x, 0), index(high.y, 1), index(high.z, 2)];
            let cells = (0..3).fold(1u64, |cells, axis| {
                cells.saturating_mul((to[axis] as i64 - from[axis] as i64 + 1).max(1) as u64)
            });
            Reach { from, to, cells }
        };

        let reaches: Vec<Reach> = occluders.iter().map(reach).collect();
        let mut wide: Vec<usize> = (0..occluders.len())
            .filter(|&index| reaches[index].cells > WIDE_CELLS)
            .collect();
        wide.sort_by_key(|&index| (std::cmp::Reverse(reaches[index].cells), index));
        wide.truncate(MAX_WIDE);
        let mut is_wide = vec![false; occluders.len()];
        for &index in &wide {
            is_wide[index] = true;
        }
        let gridded: Vec<usize> = (0..occluders.len())
            .filter(|&index| !is_wide[index] && reaches[index].cells <= MAX_CELLS)
            .collect();
        let sorted: Vec<AmbientOccluder3D> = wide
            .iter()
            .chain(&gridded)
            .map(|&index| occluders[index])
            .collect();

        // Two buckets per entry of a typical scene keeps unrelated cells apart.
        let entries: u64 = gridded.iter().map(|&index| reaches[index].cells).sum();
        let count = (entries.max(1) as usize).next_power_of_two().min(1 << 18);
        let mask = count as u32 - 1;
        let mut buckets = vec![[0u32; 2]; count];
        // Two cells of one occluder can share a bucket. `last` keeps it from
        // being listed, and so darkening, twice.
        let mut last = vec![u32::MAX; count];
        let visit = |last: &mut Vec<u32>, each: &mut dyn FnMut(usize, u32, [i32; 3])| {
            last.fill(u32::MAX);
            for (position, &index) in gridded.iter().enumerate() {
                let position = (wide.len() + position) as u32;
                let Reach { from, to, .. } = &reaches[index];
                for z in from[2]..=to[2] {
                    for y in from[1]..=to[1] {
                        for x in from[0]..=to[0] {
                            let bucket = hash([x, y, z], mask);
                            if last[bucket] != position {
                                last[bucket] = position;
                                each(bucket, position, [x, y, z]);
                            }
                        }
                    }
                }
            }
        };
        visit(&mut last, &mut |bucket, _, _| buckets[bucket][1] += 1);
        let mut start = 0;
        let mut crowded = false;
        for bucket in &mut buckets {
            let count = bucket[1];
            crowded |= count as usize > MAX_PER_BUCKET;
            *bucket = [start, 0];
            start += count;
        }
        let mut indices = vec![0u32; start as usize];
        // How far outside its cell an entry lies, to keep the closest.
        let mut distances = vec![0.0f32; if crowded { indices.len() } else { 0 }];
        visit(&mut last, &mut |bucket, position, at| {
            let [start, count] = &mut buckets[bucket];
            let slot = (*start + *count) as usize;
            indices[slot] = position;
            *count += 1;
            if crowded {
                let occluder = &sorted[position as usize];
                let half = world_half_extent(occluder);
                let outside = |axis: usize, center: f32, half: f32| {
                    let size = cell[usize::from(axis == 1)];
                    let low = at[axis] as f32 * size;
                    ((center - half) - (low + size))
                        .max(low - (center + half))
                        .max(0.0)
                };
                distances[slot] = Vec3::new(
                    outside(0, occluder.center.x, half.x),
                    outside(1, occluder.center.y, half.y),
                    outside(2, occluder.center.z, half.z),
                )
                .length_squared();
            }
        });
        if crowded {
            for [start, count] in &mut buckets {
                if *count as usize <= MAX_PER_BUCKET {
                    continue;
                }
                let range = *start as usize..(*start + *count) as usize;
                let mut ranked: Vec<(f32, u32)> = distances[range.clone()]
                    .iter()
                    .copied()
                    .zip(indices[range].iter().copied())
                    .collect();
                ranked.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                for (slot, (_, index)) in ranked.into_iter().take(MAX_PER_BUCKET).enumerate() {
                    indices[*start as usize + slot] = index;
                }
                *count = MAX_PER_BUCKET as u32;
            }
        }
        Self {
            occluders: sorted,
            wide: wide.len(),
            buckets,
            indices,
            cell,
        }
    }

    /// The occluders the shader evaluates at `point`.
    #[cfg(test)]
    fn at(&self, point: Vec3) -> Vec<AmbientOccluder3D> {
        let cell = [
            (point.x / self.cell[0]).floor() as i32,
            (point.y / self.cell[1]).floor() as i32,
            (point.z / self.cell[0]).floor() as i32,
        ];
        let [start, count] = self.buckets[hash(cell, self.buckets.len() as u32 - 1)];
        (0..self.wide as u32)
            .chain(
                self.indices[start as usize..(start + count) as usize]
                    .iter()
                    .copied(),
            )
            .map(|index| self.occluders[index as usize])
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn occluder(index: usize, center: Vec3, half: Vec3, yaw: f32) -> AmbientOccluder3D {
        AmbientOccluder3D {
            source_index: index,
            min: center.sub(half),
            max: center.add(half),
            center,
            yaw,
            ..Default::default()
        }
    }

    #[test]
    fn every_occluder_within_the_radius_of_a_point_is_found_once() {
        let mut random = 7u32;
        let mut next = |low: f32, high: f32| {
            random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            low + (random >> 8) as f32 / (1 << 24) as f32 * (high - low)
        };
        for radius in [0.2, 1.0, 2.5] {
            let mut occluders = vec![occluder(
                0,
                Vec3::new(0.0, -0.5, 0.0),
                Vec3::new(500.0, 0.5, 500.0),
                0.0,
            )];
            for index in 1..400 {
                let center = Vec3::new(next(-40.0, 40.0), next(-6.0, 6.0), next(-40.0, 40.0));
                let half = Vec3::new(next(0.1, 1.5), next(0.1, 1.5), next(0.1, 1.5));
                occluders.push(occluder(index, center, half, next(-3.0, 3.0)));
            }
            let grid = OccluderGrid3D::new(&occluders, radius);
            assert_eq!(grid.wide, 1, "the floor is checked everywhere");
            for _ in 0..500 {
                let point = Vec3::new(next(-45.0, 45.0), next(-7.0, 7.0), next(-45.0, 45.0));
                let found = grid.at(point);
                let mut ids: Vec<usize> =
                    found.iter().map(|occluder| occluder.source_index).collect();
                ids.sort_unstable();
                let unique = ids.len();
                ids.dedup();
                assert_eq!(ids.len(), unique, "an occluder must not darken twice");
                for occluder in &occluders {
                    if occluder.closest_point(point).sub(point).length_squared() <= radius * radius
                    {
                        assert!(ids.contains(&occluder.source_index));
                    }
                }
            }
        }
    }

    #[test]
    fn crowded_cells_keep_their_closest_occluders() {
        let occluders: Vec<_> = (0..500)
            .map(|index| {
                occluder(
                    index,
                    Vec3::new(index as f32 * 0.01, 0.5, 0.5),
                    Vec3::new(0.05, 0.05, 0.05),
                    0.0,
                )
            })
            .collect();
        let grid = OccluderGrid3D::new(&occluders, 1.0);
        let found = grid.at(Vec3::new(0.5, 0.5, 0.5));
        assert!(found.len() <= MAX_WIDE + MAX_PER_BUCKET);
        assert!(found.iter().all(|occluder| occluder.center.x < 1.2));
    }

    #[test]
    fn an_empty_scene_has_no_occluders() {
        assert!(OccluderGrid3D::new(&[], 2.5).at(Vec3::ZERO).is_empty());
    }
}

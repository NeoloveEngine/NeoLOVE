//! Which occluders lie in which direction from a light.
//!
//! All shadow rays of a point or spot light start at the light, so a ray only
//! has to look at the occluders in its own slice of the circle, nearest first.

use super::{OccluderIndex, PreparedOccluder, local_segment_hits, point_segment_dist_sq, to_local};

const SLICES: usize = 256;

struct Blocker<'a> {
    occluder: &'a PreparedOccluder,
    /// The light, as the occluder sees it.
    light: (f32, f32),
    /// Closer to the light than this, nothing can be behind the occluder.
    near_sq: f32,
}

pub(super) struct ShadowFan<'a> {
    light: (f32, f32),
    blockers: Vec<Blocker<'a>>,
    /// Where each slice starts in `slices`, and one more for the end.
    starts: Vec<u32>,
    slices: Vec<u32>,
}

/// A direction as a number from 0 to 4 that grows with its angle.
fn turn(x: f32, y: f32) -> f32 {
    let along = x / (x.abs() + y.abs());
    if along.is_nan() {
        return 0.0;
    }
    if y >= 0.0 { 1.0 - along } else { 3.0 + along }
}

fn slice_of(x: f32, y: f32) -> usize {
    ((turn(x, y) * (SLICES as f32 / 4.0)) as usize).min(SLICES - 1)
}

impl<'a> ShadowFan<'a> {
    /// `None` when a number is not finite: the general test covers those.
    pub(super) fn new(light: (f32, f32), reach: f32, index: &'a OccluderIndex) -> Option<Self> {
        if !light.0.is_finite() || !light.1.is_finite() || !reach.is_finite() {
            return None;
        }
        // The slices each blocker covers: the first, and how many more.
        let mut found = Vec::new();
        for occluder in &index.occluders {
            let (x, y) = (occluder.cx - light.0, occluder.cy - light.1);
            let (distance, radius) = ((x * x + y * y).sqrt(), occluder.bound_radius_sq.sqrt());
            if !distance.is_finite()
                || !radius.is_finite()
                || !occluder.half_w.is_finite()
                || !occluder.half_h.is_finite()
                || !occluder.cos_r.is_finite()
            {
                return None;
            }
            // Room for rounding, which grows with the numbers involved.
            let slack = (distance + radius + light.0.abs() + light.1.abs()) * 1.0e-5 + 1.0e-3;
            let near = distance - radius - slack;
            if near > reach {
                continue;
            }
            let (first, more) = if near <= slack {
                (0, SLICES - 1)
            } else {
                let half = ((radius + slack) / distance).min(1.0).asin() + 1.0e-3;
                let (sin, cos) = half.sin_cos();
                let first = slice_of(x * cos + y * sin, y * cos - x * sin);
                let last = slice_of(x * cos - y * sin, y * cos + x * sin);
                (first, (last + SLICES - first) % SLICES)
            };
            let blocker = Blocker {
                occluder,
                light: to_local(occluder, light.0, light.1),
                near_sq: near.max(0.0).powi(2),
            };
            found.push((blocker, first, more));
        }
        found.sort_by(|a, b| a.0.near_sq.total_cmp(&b.0.near_sq));

        let mut starts = vec![0u32; SLICES + 1];
        for (_, first, more) in &found {
            for step in 0..=*more {
                starts[(first + step) % SLICES + 1] += 1;
            }
        }
        for slice in 0..SLICES {
            starts[slice + 1] += starts[slice];
        }
        let mut next = starts.clone();
        let mut slices = vec![0u32; starts[SLICES] as usize];
        for (place, (_, first, more)) in found.iter().enumerate() {
            for step in 0..=*more {
                let slot = &mut next[(first + step) % SLICES];
                slices[*slot as usize] = place as u32;
                *slot += 1;
            }
        }
        let blockers = found.into_iter().map(|(blocker, ..)| blocker).collect();
        Some(Self {
            light,
            blockers,
            starts,
            slices,
        })
    }

    /// Whether an occluder is between the light and a pixel within its reach.
    pub(super) fn occluded(&self, pixel: (f32, f32)) -> bool {
        let (x, y) = (pixel.0 - self.light.0, pixel.1 - self.light.1);
        let distance_sq = x * x + y * y;
        let slice = slice_of(x, y);
        for place in &self.slices[self.starts[slice] as usize..self.starts[slice + 1] as usize] {
            let blocker = &self.blockers[*place as usize];
            if blocker.near_sq > distance_sq {
                return false;
            }
            let occluder = blocker.occluder;
            if point_segment_dist_sq(occluder.cx, occluder.cy, self.light, pixel)
                <= occluder.bound_radius_sq
                && local_segment_hits(
                    occluder,
                    blocker.light,
                    to_local(occluder, pixel.0, pixel.1),
                )
            {
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Occluder, OccluderShape};
    use super::*;

    #[test]
    fn the_fan_agrees_with_testing_the_whole_index() {
        let mut rng = crate::rng::Rng::from_seed(11);
        let mut random = |low: f32, high: f32| {
            low + (high - low) * (rng.next_u64() >> 40) as f32 / (1u64 << 24) as f32
        };
        let (mut hits, mut rays) = (0, 0);
        for scene in 0..60 {
            let occluders: Vec<_> = (0..40)
                .map(|index| Occluder {
                    cx: random(0.0, 600.0).round(),
                    cy: random(0.0, 600.0).round(),
                    half_w: random(0.0, 30.0),
                    half_h: random(1.0, if scene % 5 == 0 { 150.0 } else { 20.0 }),
                    rotation: if index % 2 == 0 {
                        0.0
                    } else {
                        random(0.0, 6.0)
                    },
                    shape: if index % 3 == 0 {
                        OccluderShape::Circle
                    } else {
                        OccluderShape::Box
                    },
                })
                .collect();
            let index = OccluderIndex::new(&occluders);
            // Also lights exactly on an occluder's centre and in line with one.
            let light = match scene % 4 {
                0 => (occluders[0].cx, occluders[0].cy),
                1 => (occluders[1].cx, random(0.0, 600.0).round()),
                _ => (random(0.0, 600.0), random(0.0, 600.0)),
            };
            let reach = 250.0;
            let fan = ShadowFan::new(light, reach, &index).unwrap();
            for y in (0..600).step_by(6) {
                for x in (0..600).step_by(6) {
                    let pixel = (x as f32, y as f32);
                    if (pixel.0 - light.0).hypot(pixel.1 - light.1) >= reach {
                        continue;
                    }
                    let expected = index.segment_occluded(light, pixel);
                    assert_eq!(
                        fan.occluded(pixel),
                        expected,
                        "scene {scene}: {light:?} to {pixel:?}"
                    );
                    rays += 1;
                    hits += usize::from(expected);
                }
            }
        }
        assert!(hits > rays / 10 && hits < rays, "{hits} of {rays}");
    }
}

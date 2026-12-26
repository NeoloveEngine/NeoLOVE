//! Where things are between the moments that the network tells about.
//!
//! Positions of entities on other computers arrive a few dozen times a second,
//! unevenly. They are kept with the time they belong to and shown a little later,
//! so that there are nearly always two to move between. When none comes in time,
//! the entity goes on as it did, and glides to the right place afterwards.
use std::collections::VecDeque;

/// x, y, position_z, rotation (radians), rotation_x, rotation_y, rotation_z (degrees).
pub const CHANNELS: usize = 7;
pub type Pose = [f64; CHANNELS];
/// A pose as whole numbers, the way it travels.
pub type Grid = [i64; CHANNELS];

const TURN: [f64; CHANNELS] = [0.0, 0.0, 0.0, std::f64::consts::TAU, 360.0, 360.0, 360.0];

pub fn to_grid(pose: &Pose, precision: f64) -> Grid {
    std::array::from_fn(|index| {
        let step = if index < 3 {
            precision
        } else {
            TURN[index] / 65536.0
        };
        let value = pose[index] / step;
        // Far outside of any world, and what a broken script writes.
        if value.is_finite() {
            value.clamp(-1.0e15, 1.0e15).round() as i64
        } else {
            0
        }
    })
}
pub fn from_grid(grid: &Grid, precision: f64) -> Pose {
    std::array::from_fn(|index| {
        grid[index] as f64
            * if index < 3 {
                precision
            } else {
                TURN[index] / 65536.0
            }
    })
}

/// The turn from one angle to another, the short way.
fn short(from: f64, to: f64, turn: f64) -> f64 {
    let way = (to - from) % turn;
    if way > turn / 2.0 {
        way - turn
    } else if way < -turn / 2.0 {
        way + turn
    } else {
        way
    }
}

type Quat = [f64; 4];
/// Turns around X, then Y, then Z, like the engine.
fn quat(euler: [f64; 3]) -> Quat {
    let [(sx, cx), (sy, cy), (sz, cz)] = euler.map(|angle| (angle.to_radians() / 2.0).sin_cos());
    [
        sx * cy * cz - cx * sy * sz,
        cx * sy * cz + sx * cy * sz,
        cx * cy * sz - sx * sy * cz,
        cx * cy * cz + sx * sy * sz,
    ]
}
fn mul(a: Quat, b: Quat) -> Quat {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}
/// `share` of the way from a to b; more than 1 goes on beyond b.
fn slerp(a: Quat, b: Quat, share: f64) -> Quat {
    let mut way = mul(b, [-a[0], -a[1], -a[2], a[3]]);
    if way[3] < 0.0 {
        way = way.map(|part| -part);
    }
    let length = (way[0] * way[0] + way[1] * way[1] + way[2] * way[2]).sqrt();
    if length < 1.0e-9 {
        return a;
    }
    let (sin, cos) = (length.atan2(way[3]) * share).sin_cos();
    let scale = sin / length;
    mul([way[0] * scale, way[1] * scale, way[2] * scale, cos], a)
}
/// The angles of a rotation that are closest to some others.
fn euler_near(q: Quat, near: [f64; 3]) -> [f64; 3] {
    let [x, y, z, w] = q;
    let m20 = 2.0 * (x * z - w * y);
    let m21 = 2.0 * (y * z + w * x);
    let m22 = 1.0 - 2.0 * (x * x + y * y);
    let level = m21.hypot(m22);
    let pitch = (-m20).atan2(level);
    let (roll, yaw) = if level > 1.0e-7 {
        (
            m21.atan2(m22),
            (2.0 * (x * y + w * z)).atan2(1.0 - 2.0 * (y * y + z * z)),
        )
    } else {
        let (m01, m11) = (2.0 * (x * y - w * z), 1.0 - 2.0 * (x * x + z * z));
        let roll = near[0].to_radians();
        if pitch > 0.0 {
            (roll, roll - m01.atan2(m11))
        } else {
            (roll, (-m01).atan2(m11) - roll)
        }
    };
    let (x, y, z) = (roll.to_degrees(), pitch.to_degrees(), yaw.to_degrees());
    let closest = |angles: [f64; 3]| -> [f64; 3] {
        std::array::from_fn(|i| near[i] + short(near[i], angles[i], 360.0))
    };
    let distance = |angles: [f64; 3]| -> f64 { (0..3).map(|i| (angles[i] - near[i]).abs()).sum() };
    let (first, second) = (
        closest([x, y, z]),
        closest([x + 180.0, 180.0 - y, z + 180.0]),
    );
    if distance(second) < distance(first) {
        second
    } else {
        first
    }
}

/// Angles between two poses. `share` may be more than 1.
fn turn(a: &Pose, b: &Pose, share: f64, out: &mut Pose) {
    out[3] = a[3] + short(a[3], b[3], TURN[3]) * share;
    let ways: [f64; 3] = std::array::from_fn(|i| short(a[4 + i], b[4 + i], 360.0));
    if ways.iter().filter(|way| way.abs() > 1.0e-6).count() <= 1 {
        for i in 0..3 {
            out[4 + i] = a[4 + i] + ways[i] * share;
        }
        return;
    }
    let (from, to) = ([a[4], a[5], a[6]], [b[4], b[5], b[6]]);
    let near = std::array::from_fn(|i| from[i] + ways[i] * share);
    out[4..].copy_from_slice(&euler_near(slerp(quat(from), quat(to), share), near));
}

/// Straight between two poses.
pub fn blend(a: &Pose, b: &Pose, share: f64) -> Pose {
    let mut out: Pose = std::array::from_fn(|i| a[i] + (b[i] - a[i]) * share);
    turn(a, b, share, &mut out);
    out
}

#[derive(Clone, Debug)]
pub struct Sample {
    pub at: f64,
    pub pose: Pose,
    /// Changes when the entity jumps, so that it isn't dragged across the world.
    pub jump: u8,
    /// Whether it goes on moving after this.
    pub moving: bool,
}

/// The recent past of an entity.
#[derive(Clone, Default)]
pub struct Track {
    samples: VecDeque<Sample>,
}

/// How long the past is kept, which is also how far `rewind` can go back.
pub const PAST: f64 = 1.2;
/// The longest an entity goes on without news.
const BEYOND: f64 = 0.25;

impl Track {
    pub fn clear(&mut self) {
        self.samples.clear();
    }
    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }
    /// Whether it will still change by itself after this time.
    #[cfg(test)]
    pub fn settled(&self, at: f64) -> bool {
        self.samples
            .back()
            .is_none_or(|last| !last.moving && at >= last.at)
    }
    /// Adds a sample. `since` is when it began to move, if that is known: until
    /// then it stood still, however long ago the sample before was.
    pub fn push(&mut self, sample: Sample, since: Option<f64>) {
        if let Some(last) = self.samples.back() {
            if sample.at <= last.at {
                // Late, but still good to move through.
                let place = self.samples.partition_point(|other| other.at < sample.at);
                if self
                    .samples
                    .get(place)
                    .is_some_and(|other| other.at == sample.at)
                {
                    return;
                }
                if place > 0 {
                    self.samples.insert(place, sample);
                }
                return;
            }
            if let Some(since) =
                since.filter(|since| *since > last.at + 1.0e-6 && *since < sample.at)
            {
                let rest = Sample {
                    at: since,
                    moving: true,
                    ..last.clone()
                };
                self.samples.push_back(rest);
            }
        }
        let old = sample.at - PAST;
        self.samples.push_back(sample);
        // The one before the oldest needed is where the movement starts.
        while self.samples.len() > 2 && (self.samples[1].at < old || self.samples.len() > 256) {
            self.samples.pop_front();
        }
    }

    fn speed(&self, index: usize) -> [f64; 3] {
        let here = &self.samples[index];
        if !here.moving {
            return [0.0; 3];
        }
        let before = index
            .checked_sub(1)
            .map(|i| &self.samples[i])
            .filter(|s| s.jump == here.jump);
        let after = self.samples.get(index + 1).filter(|s| s.jump == here.jump);
        let (a, b) = match (before, after) {
            (Some(a), Some(b)) => (a, b),
            (Some(a), None) => (a, here),
            (None, Some(b)) => (here, b),
            (None, None) => return [0.0; 3],
        };
        let time = (b.at - a.at).max(1.0e-4);
        std::array::from_fn(|i| (b.pose[i] - a.pose[i]) / time)
    }

    /// How fast it moves at a time, for each of x, y and z.
    pub fn speed_at(&self, at: f64) -> [f64; 3] {
        let (Some((a, _)), Some((b, _))) = (self.at(at - 0.02), self.at(at)) else {
            return [0.0; 3];
        };
        std::array::from_fn(|i| (b[i] - a[i]) / 0.02)
    }

    /// Where the entity was, or will probably be. Also says whether that is a guess.
    pub fn at(&self, at: f64) -> Option<(Pose, bool)> {
        let last = self.samples.back()?;
        if at >= last.at {
            let count = self.samples.len();
            if !last.moving || at == last.at || count < 2 {
                return Some((last.pose, false));
            }
            let before = &self.samples[count - 2];
            if before.jump != last.jump {
                return Some((last.pose, false));
            }
            // Slower and slower, as a guess gets worse with time.
            let ahead = BEYOND * (1.0 - (-(at - last.at) / BEYOND).exp());
            let time = (last.at - before.at).max(1.0e-4);
            let speed = self.speed(count - 1);
            let mut pose = last.pose;
            turn(
                &before.pose,
                &last.pose,
                1.0 + (ahead / time).min(4.0),
                &mut pose,
            );
            for i in 0..3 {
                pose[i] = last.pose[i] + speed[i] * ahead;
            }
            return Some((pose, true));
        }
        let next = self.samples.partition_point(|sample| sample.at <= at);
        if next == 0 {
            return Some((self.samples[0].pose, false));
        }
        let (a, b) = (&self.samples[next - 1], &self.samples[next]);
        if a.jump != b.jump {
            return Some((a.pose, false));
        }
        let time = b.at - a.at;
        let share = (at - a.at) / time;
        let mut pose = a.pose;
        turn(&a.pose, &b.pose, share, &mut pose);
        let (from, to) = (self.speed(next - 1), self.speed(next));
        for i in 0..3 {
            let way = b.pose[i] - a.pose[i];
            let line = way / time;
            // A curve through the points that never swings beyond them.
            let tame = |speed: f64| {
                if speed * line <= 0.0 {
                    0.0
                } else {
                    speed.abs().min(3.0 * line.abs()) * line.signum()
                }
            };
            let (m0, m1) = (tame(from[i]) * time, tame(to[i]) * time);
            let (s2, s3) = (share * share, share * share * share);
            pose[i] = a.pose[i]
                + (s3 - 2.0 * s2 + share) * m0
                + (3.0 * s2 - 2.0 * s3) * way
                + (s3 - s2) * m1;
        }
        Some((pose, false))
    }
}

/// How late the news from one computer is, and so how far in the past to show it.
#[derive(Clone)]
pub struct Delay {
    recent: VecDeque<f64>,
    target: f64,
    now: Option<f64>,
}

impl Default for Delay {
    fn default() -> Self {
        Self {
            recent: VecDeque::new(),
            target: 0.1,
            now: None,
        }
    }
}

impl Delay {
    /// A sample arrived that was `late` seconds old. They come every `interval`.
    pub fn arrived(&mut self, late: f64, interval: f64) {
        self.recent.push_back(late.clamp(0.0, 1.0));
        if self.recent.len() > 90 {
            self.recent.pop_front();
        }
        if self.recent.len() % 8 != 0 && self.now.is_some() && self.recent.len() < 90 {
            return;
        }
        let mut sorted: Vec<f64> = self.recent.iter().copied().collect();
        sorted.sort_by(f64::total_cmp);
        // Later than nearly all of them, and one lost packet long enough.
        let late = sorted[(sorted.len() - 1) * 19 / 20];
        self.target = (late + interval * 1.25 + 0.004).min(PAST * 0.6);
        self.now.get_or_insert(self.target);
    }
    /// Moves towards the right delay too slowly to be seen.
    pub fn advance(&mut self, dt: f64) {
        if let Some(now) = &mut self.now {
            let way = self.target - *now;
            if way.abs() > 0.4 {
                *now = self.target;
            } else {
                *now += way.clamp(-dt * 0.04, dt * 0.12);
            }
        }
    }
    pub fn get(&self) -> f64 {
        self.now.unwrap_or(self.target)
    }
}

/// The difference between what was shown and what is right, on its way to nothing.
#[derive(Clone, Default)]
pub struct Glide {
    offset: Pose,
    active: bool,
}

impl Glide {
    /// From now on the truth is `new`, but `shown` was on the screen.
    pub fn add(&mut self, shown: &Pose, new: &Pose, farthest: f64) {
        for i in 0..CHANNELS {
            self.offset[i] = if i < 3 {
                shown[i] - new[i]
            } else {
                short(new[i], shown[i], TURN[i])
            };
        }
        let distance = self.offset[..3]
            .iter()
            .map(|part| part * part)
            .sum::<f64>()
            .sqrt();
        self.active = distance <= farthest;
        if !self.active {
            self.offset = [0.0; CHANNELS];
        }
    }
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    pub fn is_active(&self) -> bool {
        self.active
    }
    pub fn apply(&self, pose: &mut Pose) {
        if self.active {
            for (value, offset) in pose.iter_mut().zip(&self.offset) {
                *value += offset;
            }
        }
    }
    pub fn advance(&mut self, dt: f64) {
        if self.active {
            let keep = (-dt * 12.0).exp();
            self.active = false;
            for offset in &mut self.offset {
                *offset *= keep;
                self.active |= offset.abs() > 1.0e-4;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(at: f64, x: f64, moving: bool) -> Sample {
        Sample {
            at,
            pose: [x, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            jump: 0,
            moving,
        }
    }

    #[test]
    fn moves_evenly_and_never_beyond_a_stop() {
        let mut track = Track::default();
        for i in 0..10 {
            track.push(sample(i as f64 * 0.1, i as f64 * 10.0, true), None);
        }
        track.push(sample(1.0, 90.0, false), None);
        for step in 0..=80 {
            let at = 0.1 + step as f64 * 0.01;
            let (pose, guess) = track.at(at).unwrap();
            assert!((pose[0] - at * 100.0).abs() < 0.8, "{at} {}", pose[0]);
            assert!(!guess);
        }
        for step in 0..50 {
            assert!(track.at(0.9 + step as f64 * 0.01).unwrap().0[0] <= 90.0 + 1e-9);
        }
        assert!(track.settled(1.0));
    }

    #[test]
    fn standing_still_is_not_slow_motion() {
        let mut track = Track::default();
        track.push(sample(0.0, 0.0, false), None);
        track.push(sample(1.0, 10.0, true), Some(0.95));
        assert_eq!(track.at(0.9).unwrap().0[0], 0.0);
        assert!(track.at(0.975).unwrap().0[0] > 1.0);
    }

    #[test]
    fn goes_on_for_a_moment_without_news() {
        let mut track = Track::default();
        track.push(sample(0.0, 0.0, true), None);
        track.push(sample(0.1, 10.0, true), None);
        let (pose, guess) = track.at(0.15).unwrap();
        assert!(guess && (14.0..15.1).contains(&pose[0]), "{}", pose[0]);
        assert!(track.at(9.0).unwrap().0[0] < 36.0);
    }

    #[test]
    fn jumps_are_not_drawn_out() {
        let mut track = Track::default();
        track.push(sample(0.0, 0.0, true), None);
        track.push(
            Sample {
                jump: 1,
                ..sample(0.1, 1000.0, true)
            },
            None,
        );
        assert_eq!(track.at(0.09).unwrap().0[0], 0.0);
        assert_eq!(track.at(0.1).unwrap().0[0], 1000.0);
        assert_eq!(track.at(0.2).unwrap().0[0], 1000.0);
    }

    #[test]
    fn angles_take_the_short_way() {
        let a = [0.0, 0.0, 0.0, 3.1, 0.0, 179.0, 0.0];
        let b = [0.0, 0.0, 0.0, -3.1, 0.0, -179.0, 0.0];
        let pose = blend(&a, &b, 0.5);
        assert!((pose[3] - std::f64::consts::PI).abs() < 1e-6, "{}", pose[3]);
        assert!((pose[5] - 180.0).abs() < 1e-6, "{}", pose[5]);
    }

    #[test]
    fn rotations_in_space_reach_both_ends() {
        let near = |a: Quat, b: Quat| {
            let dot: f64 = (0..4).map(|i| a[i] * b[i]).sum();
            assert!(dot.abs() > 0.999_999, "{a:?} {b:?}");
        };
        let mut seed = 5u64;
        let mut random = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 40) as f64 / (1u64 << 24) as f64 * 340.0 - 170.0
        };
        for _ in 0..500 {
            let mut a = [0.0; CHANNELS];
            let mut b = [0.0; CHANNELS];
            for i in 4..7 {
                a[i] = random();
                b[i] = random();
            }
            for (share, end) in [(0.0, a), (1.0, b)] {
                let pose = blend(&a, &b, share);
                near(
                    quat([pose[4], pose[5], pose[6]]),
                    quat([end[4], end[5], end[6]]),
                );
            }
        }
        // The same matrix as the engine's: Z after Y after X.
        let q = quat([90.0, 0.0, 90.0]);
        let v = mul(mul(q, [0.0, 1.0, 0.0, 0.0]), [-q[0], -q[1], -q[2], q[3]]);
        assert!((v[2] - 1.0).abs() < 1e-9, "{v:?}");
    }

    #[test]
    fn the_delay_follows_the_network() {
        let mut delay = Delay::default();
        for i in 0..200 {
            delay.arrived(0.05 + (i % 7) as f64 * 0.002, 1.0 / 30.0);
            delay.advance(1.0 / 30.0);
        }
        assert!((0.09..0.13).contains(&delay.get()), "{}", delay.get());
    }

    #[test]
    fn a_wrong_place_fades_away() {
        let mut glide = Glide::default();
        let (shown, new) = ([5.0; CHANNELS], [4.0; CHANNELS]);
        glide.add(&shown, &new, 100.0);
        let mut pose = new;
        glide.apply(&mut pose);
        assert!((pose[0] - 5.0).abs() < 1e-9);
        for _ in 0..200 {
            glide.advance(1.0 / 60.0);
        }
        assert!(!glide.is_active());
        glide.add(&shown, &[900.0; CHANNELS], 100.0);
        assert!(!glide.is_active());
    }
}

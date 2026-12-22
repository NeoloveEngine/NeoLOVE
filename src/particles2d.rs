//! The particles of a `ParticleSystem2D`.
//!
//! They live here rather than in a script table each: a full system moves
//! thousands of them every frame.

use mlua::UserData;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Particle2D {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub age: f32,
    pub lifetime: f32,
    pub rotation: f32,
    /// Radians per second.
    pub spin: f32,
}

#[derive(Default)]
pub(crate) struct ParticlePool2D(pub Vec<Particle2D>);

impl UserData for ParticlePool2D {}

impl ParticlePool2D {
    /// Age and move every particle, and drop those that are done or that go
    /// beyond `limit`. The others keep their order.
    pub(crate) fn step(&mut self, dt: f32, gravity: (f32, f32), limit: usize) {
        self.0.retain_mut(|particle| {
            particle.age += dt;
            if particle.age >= particle.lifetime {
                return false;
            }
            particle.vx += gravity.0 * dt;
            particle.vy += gravity.1 * dt;
            particle.x += particle.vx * dt;
            particle.y += particle.vy * dt;
            true
        });
        self.0.truncate(limit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn particles_move_age_and_leave_in_order() {
        let particle = |x, lifetime| Particle2D {
            x,
            y: 0.0,
            vx: 2.0,
            vy: 0.0,
            age: 0.0,
            lifetime,
            rotation: 0.0,
            spin: 0.0,
        };
        let mut pool = ParticlePool2D(vec![
            particle(1.0, 1.0),
            particle(2.0, 0.4),
            particle(3.0, 1.0),
            particle(4.0, 1.0),
        ]);
        pool.step(0.5, (0.0, 4.0), 2);
        let places: Vec<_> = pool
            .0
            .iter()
            .map(|particle| (particle.x, particle.y, particle.vy, particle.age))
            .collect();
        assert_eq!(places, [(2.0, 1.0, 2.0, 0.5), (4.0, 1.0, 2.0, 0.5)]);
    }
}

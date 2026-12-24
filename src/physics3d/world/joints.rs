//! The joints of `Joint3D` in the Rapier world.

use super::{Pose, SOLVER_ITERATIONS, STEP, World3D, rapier, vector};
use crate::render3d::Vec3;
use rapier::{GenericJoint, JointAxesMask, JointAxis, MotorModel};
use rapier3d::na::{Point3, UnitVector3, Vector3};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum JointKind {
    Fixed,
    Ball,
    Hinge,
    Slider,
    Rope,
    Spring,
}

impl JointKind {
    pub(crate) fn parse(name: &str) -> Option<Self> {
        Some(match name.to_ascii_lowercase().as_str() {
            "fixed" => Self::Fixed,
            "ball" => Self::Ball,
            "hinge" => Self::Hinge,
            "slider" => Self::Slider,
            "rope" => Self::Rope,
            "spring" => Self::Spring,
            _ => return None,
        })
    }

    /// The axis it moves along or turns around.
    fn axis(self) -> Option<JointAxis> {
        match self {
            Self::Hinge => Some(JointAxis::AngX),
            Self::Slider => Some(JointAxis::LinX),
            _ => None,
        }
    }
}

/// How a joint behaves. Angles are in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct JointSettings {
    pub limits: Option<[f32; 2]>,
    /// Speed and the most force the motor has.
    pub motor: Option<[f32; 2]>,
    /// Where a hinge or slider is pulled to, how strongly, and the damping.
    pub spring: Option<[f32; 3]>,
    /// The longest a rope gets, or how long a spring wants to be.
    pub length: f32,
    pub contacts: bool,
}

/// What decides where a joint holds its bodies. A change makes a new joint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct JointPlace {
    pub body: u64,
    /// `None` is the world.
    pub other: Option<u64>,
    pub kind: JointKind,
    /// As the component has them, to notice changes.
    pub fields: [f32; 9],
}

/// Where a new joint is in the world.
pub(crate) struct JointFrame {
    pub anchor: Vec3,
    pub axis: Vec3,
    /// The other end of a rope or spring.
    pub other_anchor: Vec3,
}

pub(super) struct Joint {
    handle: rapier::ImpulseJointHandle,
    place: JointPlace,
    bodies: [rapier::RigidBodyHandle; 2],
    settings: JointSettings,
    /// How long a rope or spring was at first.
    length: f32,
    seen: bool,
}

pub(crate) struct JointState {
    /// Degrees of a hinge, units of a slider, or the length of a rope or spring.
    pub position: f32,
    pub force: f32,
}

fn configure(data: &mut GenericJoint, kind: JointKind, settings: &JointSettings, first: f32) {
    data.limit_axes = JointAxesMask::empty();
    data.motor_axes = JointAxesMask::empty();
    data.set_contacts_enabled(settings.contacts);
    let length = if settings.length > 0.0 {
        settings.length
    } else {
        first
    };
    match kind {
        JointKind::Fixed => {}
        JointKind::Ball => {
            data.coupled_axes = JointAxesMask::empty();
            if let Some([_, most]) = settings.limits {
                data.coupled_axes = JointAxesMask::ANG_Y | JointAxesMask::ANG_Z;
                data.set_limits(JointAxis::AngY, [0.0, most.clamp(0.0, 179.0).to_radians()]);
            }
        }
        JointKind::Rope => {
            data.set_limits(JointAxis::LinX, [0.0, length]);
        }
        JointKind::Spring => {
            let [_, stiffness, damping] = settings.spring.unwrap_or_default();
            if stiffness > 0.0 || damping > 0.0 {
                data.set_motor_model(JointAxis::LinX, MotorModel::ForceBased);
                data.set_motor_position(JointAxis::LinX, length, stiffness, damping);
            }
        }
        JointKind::Hinge | JointKind::Slider => {
            let Some(axis) = kind.axis() else { return };
            let unit = |value: f32| match kind {
                JointKind::Hinge => value.to_radians(),
                _ => value,
            };
            if let Some([least, most]) = settings.limits {
                let mut limits = [least.min(most), least.max(most)];
                if kind == JointKind::Hinge {
                    limits = limits.map(|limit| limit.clamp(-179.0, 179.0));
                }
                data.set_limits(axis, limits.map(unit));
            }
            if let Some([target, stiffness, damping]) = settings.spring {
                data.set_motor_model(axis, MotorModel::ForceBased);
                data.set_motor_position(axis, unit(target), stiffness, damping);
            } else if let Some([speed, _]) = settings.motor {
                // Hard to hold back, up to its force.
                data.set_motor_model(axis, MotorModel::AccelerationBased);
                data.set_motor_velocity(axis, unit(speed), 1.0e4);
            }
            if let Some([_, force]) = settings.motor {
                data.set_motor_max_force(axis, force);
            }
        }
    }
}

impl World3D {
    /// Whether a frame has to be measured for this joint.
    pub(crate) fn joint_is_new(&self, key: usize, place: &JointPlace) -> bool {
        self.joints.get(&key).is_none_or(|joint| {
            joint.place != *place
                || self.joint_bodies(place) != Some(joint.bodies)
                || !self.impulse_joints.contains(joint.handle)
        })
    }

    fn joint_bodies(&self, place: &JointPlace) -> Option<[rapier::RigidBodyHandle; 2]> {
        let other = match place.other {
            Some(other) => self.bodies.get(&other)?.handle,
            None => self.fixed,
        };
        Some([other, self.bodies.get(&place.body)?.handle])
    }

    /// Create a joint, in place of the old one.
    pub(crate) fn add_joint(
        &mut self,
        key: usize,
        place: JointPlace,
        settings: JointSettings,
        frame: &JointFrame,
    ) {
        self.remove_joint(key);
        let Some(bodies) = self.joint_bodies(&place) else {
            return;
        };
        let other = place.other.and_then(|other| self.shown(other));
        let (Some(own), other) = (self.shown(place.body), other.unwrap_or_default()) else {
            return;
        };
        let locked = match place.kind {
            JointKind::Fixed => JointAxesMask::LOCKED_FIXED_AXES,
            JointKind::Ball => JointAxesMask::LOCKED_SPHERICAL_AXES,
            JointKind::Hinge => JointAxesMask::LOCKED_REVOLUTE_AXES,
            JointKind::Slider => JointAxesMask::LOCKED_PRISMATIC_AXES,
            JointKind::Rope | JointKind::Spring => JointAxesMask::empty(),
        };
        let mut data = GenericJoint::new(locked);
        let axis = UnitVector3::try_new(vector(frame.axis), 1.0e-6).unwrap_or(Vector3::y_axis());
        let world = Pose::from_parts(
            vector(frame.anchor).into(),
            GenericJoint::complete_ang_frame(axis),
        );
        data.set_local_frame2(own.inverse() * world);
        data.set_local_frame1(other.inverse() * world);
        let mut length = 0.0;
        if matches!(place.kind, JointKind::Rope | JointKind::Spring) {
            data.coupled_axes = JointAxesMask::LIN_AXES;
            let far = Point3::from(vector(frame.other_anchor));
            data.set_local_anchor1(other.inverse_transform_point(&far));
            length = (world.translation.vector - far.coords).norm().max(1.0e-3);
        }
        configure(&mut data, place.kind, &settings, length);
        let handle = self.impulse_joints.insert(bodies[0], bodies[1], data, true);
        self.joints.insert(
            key,
            Joint {
                handle,
                place,
                bodies,
                settings,
                length,
                seen: true,
            },
        );
    }

    /// Keep a joint for another frame.
    pub(crate) fn update_joint(&mut self, key: usize, settings: JointSettings) {
        let Some(joint) = self.joints.get_mut(&key) else {
            return;
        };
        joint.seen = true;
        if joint.settings == settings {
            return;
        }
        joint.settings = settings;
        if let Some(native) = self.impulse_joints.get_mut(joint.handle, true) {
            configure(&mut native.data, joint.place.kind, &settings, joint.length);
        }
        for body in joint.bodies {
            if body != self.fixed {
                self.islands.wake_up(&mut self.rapier_bodies, body, true);
            }
        }
    }

    fn remove_joint(&mut self, key: usize) {
        if let Some(joint) = self.joints.remove(&key) {
            self.impulse_joints.remove(joint.handle, true);
        }
    }

    /// Remove the joints that weren't mentioned since the last call.
    pub(crate) fn finish_joints(&mut self) {
        let gone: Vec<usize> = self
            .joints
            .iter_mut()
            .filter_map(|(key, joint)| (!std::mem::take(&mut joint.seen)).then_some(*key))
            .collect();
        for key in gone {
            self.remove_joint(key);
        }
    }

    pub(crate) fn joint_state(&self, key: usize) -> Option<JointState> {
        let joint = self.joints.get(&key)?;
        let native = self.impulse_joints.get(joint.handle)?;
        let [first, second] = joint.bodies.map(|body| self.rapier_bodies.get(body));
        let first = first?.position() * native.data.local_frame1;
        let second = second?.position() * native.data.local_frame2;
        let between = first.inverse() * second;
        let position = match joint.place.kind {
            JointKind::Hinge => {
                let turn = between.rotation;
                let half = turn.i.atan2(turn.w).to_degrees();
                // The short way round.
                (half * 2.0 + 180.0).rem_euclid(360.0) - 180.0
            }
            JointKind::Slider => between.translation.x,
            JointKind::Rope | JointKind::Spring => between.translation.vector.norm(),
            JointKind::Fixed | JointKind::Ball => 0.0,
        };
        let data = &native.data;
        let held = Vector3::new(native.impulses[0], native.impulses[1], native.impulses[2]);
        let slack = match joint.place.kind {
            JointKind::Hinge | JointKind::Ball | JointKind::Fixed => 0.0,
            _ => {
                let limited = data.limit_axes.contains(JointAxesMask::LIN_X);
                let moved = data.motor_axes.contains(JointAxesMask::LIN_X);
                (if limited { data.limits[0].impulse } else { 0.0 })
                    + if moved { data.motors[0].impulse } else { 0.0 }
            }
        };
        // The solver divides a step and keeps what it did in the last part.
        let seconds = STEP / SOLVER_ITERATIONS as f32;
        Some(JointState {
            position,
            force: held.norm().hypot(slack) / seconds,
        })
    }
}

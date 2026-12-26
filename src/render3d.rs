//! Backend-neutral 3D camera, lighting, transform, and mesh preparation.
//!
//! The editor and script runtime expose Euler angles because they are easy to
//! author. Rendering converts them to matrices once per entity. The resulting
//! projected triangles are shared by the Vulkan, software, and web presenters,
//! which keeps imported meshes deterministic on every supported platform.

pub(crate) mod box_mapping;
#[cfg(feature = "vulkan")]
pub(crate) mod occluder_grid;
mod software_shadow;
use crate::assets::ImageHandle;
use crate::mesh::{MaterialHandle, MaterialSnapshot, MeshBounds, MeshHandle, MeshMaterial};
use crate::platform::Color;
use image::RgbaImage;
pub(crate) use software_shadow::SoftwareShadow;
use std::sync::Arc;

const CLIP_EPSILON: f32 = 1.0e-5;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub(crate) const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    pub(crate) const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    fn from_array(value: [f32; 3]) -> Self {
        Self::new(value[0], value[1], value[2])
    }

    pub(crate) fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y, self.z - other.z)
    }

    pub(crate) fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y, self.z + other.z)
    }

    pub(crate) fn scale(self, amount: f32) -> Self {
        Self::new(self.x * amount, self.y * amount, self.z * amount)
    }

    pub(crate) fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    pub(crate) fn cross(self, other: Self) -> Self {
        Self::new(
            self.y * other.z - self.z * other.y,
            self.z * other.x - self.x * other.z,
            self.x * other.y - self.y * other.x,
        )
    }

    pub(crate) fn length_squared(self) -> f32 {
        self.dot(self)
    }

    pub(crate) fn normalized(self) -> Self {
        let length_squared = self.length_squared();
        if length_squared <= f32::EPSILON || !length_squared.is_finite() {
            Self::ZERO
        } else {
            self.scale(length_squared.sqrt().recip())
        }
    }
}

/// Row-major matrix multiplied by column vectors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Mat4 {
    pub values: [[f32; 4]; 4],
}

impl Default for Mat4 {
    fn default() -> Self {
        Self::identity()
    }
}

impl Mat4 {
    pub(crate) const fn identity() -> Self {
        Self {
            values: [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        }
    }

    pub(crate) fn translation(value: Vec3) -> Self {
        let mut out = Self::identity();
        out.values[0][3] = value.x;
        out.values[1][3] = value.y;
        out.values[2][3] = value.z;
        out
    }

    pub(crate) fn scale(value: Vec3) -> Self {
        Self {
            values: [
                [value.x, 0.0, 0.0, 0.0],
                [0.0, value.y, 0.0, 0.0],
                [0.0, 0.0, value.z, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        }
    }

    /// Build an XYZ Euler rotation. Angles are authored in degrees; the
    /// resulting matrix applies X, then Y, then Z rotations.
    pub(crate) fn rotation_euler_degrees(euler: Vec3) -> Self {
        let x = euler.x.to_radians();
        let y = euler.y.to_radians();
        let z = euler.z.to_radians();
        let (sx, cx) = x.sin_cos();
        let (sy, cy) = y.sin_cos();
        let (sz, cz) = z.sin_cos();
        let rx = Self {
            values: [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, cx, -sx, 0.0],
                [0.0, sx, cx, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        };
        let ry = Self {
            values: [
                [cy, 0.0, sy, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [-sy, 0.0, cy, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        };
        let rz = Self {
            values: [
                [cz, -sz, 0.0, 0.0],
                [sz, cz, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        };
        rz.mul(ry).mul(rx)
    }

    /// The angles that describe this rotation and are closest to `near`.
    pub(crate) fn euler_degrees_near(&self, near: Vec3) -> Vec3 {
        let m = self.values;
        let level = m[2][1].hypot(m[2][2]);
        let y = (-m[2][0]).atan2(level);
        let (x, z) = if level > 1.0e-6 {
            (m[2][1].atan2(m[2][2]), m[1][0].atan2(m[0][0]))
        } else {
            // X and Z turn around the same axis. Keep X.
            let x = near.x.to_radians();
            if y > 0.0 {
                (x, x - m[0][1].atan2(m[1][1]))
            } else {
                (x, (-m[0][1]).atan2(m[1][1]) - x)
            }
        };
        let closest = |angle: f32, near: f32| angle + ((near - angle) / 360.0).round() * 360.0;
        let angles = |x: f32, y: f32, z: f32| {
            Vec3::new(closest(x, near.x), closest(y, near.y), closest(z, near.z))
        };
        let distance = |angles: Vec3| {
            (angles.x - near.x).abs() + (angles.y - near.y).abs() + (angles.z - near.z).abs()
        };
        let (x, y, z) = (x.to_degrees(), y.to_degrees(), z.to_degrees());
        let first = angles(x, y, z);
        let second = angles(x + 180.0, 180.0 - y, z + 180.0);
        if distance(second) < distance(first) {
            second
        } else {
            first
        }
    }

    pub(crate) fn trs(position: Vec3, euler: Vec3, scale: Vec3) -> Self {
        Self::translation(position)
            .mul(Self::rotation_euler_degrees(euler))
            .mul(Self::scale(scale))
    }

    pub(crate) fn mul(self, rhs: Self) -> Self {
        // Whole rows at a time, which compiles to vector instructions.
        let [a, b, c, d] = rhs.values;
        Self {
            values: self.values.map(|[x, y, z, w]| {
                std::array::from_fn(|column| {
                    x * a[column] + y * b[column] + z * c[column] + w * d[column]
                })
            }),
        }
    }

    pub(crate) fn transform_vec4(self, value: [f32; 4]) -> [f32; 4] {
        let mut output = [0.0; 4];
        for (row, destination) in output.iter_mut().enumerate() {
            *destination = self.values[row][0] * value[0]
                + self.values[row][1] * value[1]
                + self.values[row][2] * value[2]
                + self.values[row][3] * value[3];
        }
        output
    }

    pub(crate) fn transform_point(self, value: Vec3) -> Vec3 {
        let transformed = self.transform_vec4([value.x, value.y, value.z, 1.0]);
        Vec3::new(transformed[0], transformed[1], transformed[2])
    }

    pub(crate) fn transform_direction(self, value: Vec3) -> Vec3 {
        let transformed = self.transform_vec4([value.x, value.y, value.z, 0.0]);
        Vec3::new(transformed[0], transformed[1], transformed[2])
    }

    /// Camera scale is intentionally ignored. This is the inverse of a
    /// translation followed by the authored Euler rotation.
    pub(crate) fn view(position: Vec3, euler: Vec3) -> Self {
        let rotation = Self::rotation_euler_degrees(euler);
        let mut inverse_rotation = Self::identity();
        for row in 0..3 {
            for column in 0..3 {
                inverse_rotation.values[row][column] = rotation.values[column][row];
            }
        }
        inverse_rotation.mul(Self::translation(position.scale(-1.0)))
    }

    /// Right-handed perspective matrix with Vulkan/WebGPU's zero-to-one depth.
    pub(crate) fn perspective(fov_degrees: f32, aspect: f32, near: f32, far: f32) -> Self {
        let near = near.max(0.0001);
        let far = far.max(near + 0.0001);
        let aspect = aspect.max(0.0001);
        let f = (fov_degrees.clamp(1.0, 179.0).to_radians() * 0.5)
            .tan()
            .recip();
        Self {
            values: [
                [f / aspect, 0.0, 0.0, 0.0],
                [0.0, f, 0.0, 0.0],
                [0.0, 0.0, far / (near - far), far * near / (near - far)],
                [0.0, 0.0, -1.0, 0.0],
            ],
        }
    }

    pub(crate) fn orthographic(size: f32, aspect: f32, near: f32, far: f32) -> Self {
        let half_height = size.max(0.0001);
        let half_width = half_height * aspect.max(0.0001);
        let near = near.max(0.0001);
        let far = far.max(near + 0.0001);
        Self {
            values: [
                [half_width.recip(), 0.0, 0.0, 0.0],
                [0.0, half_height.recip(), 0.0, 0.0],
                [0.0, 0.0, (near - far).recip(), near / (near - far)],
                [0.0, 0.0, 0.0, 1.0],
            ],
        }
    }
}

/// Inverse-transpose of a model matrix's upper-left 3x3. Normals cannot use
/// `transform_direction` when an entity has non-uniform scale: doing so tilts
/// them toward the largest scale axis and produces visibly incorrect light.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NormalMatrix {
    values: [[f32; 3]; 3],
}

impl NormalMatrix {
    pub(crate) fn from_model(model: Mat4) -> Self {
        let m = model.values;
        // Cofactor matrix. Dividing it by det(A) produces inverse-transpose(A).
        let cofactors = [
            [
                m[1][1] * m[2][2] - m[1][2] * m[2][1],
                m[1][2] * m[2][0] - m[1][0] * m[2][2],
                m[1][0] * m[2][1] - m[1][1] * m[2][0],
            ],
            [
                m[0][2] * m[2][1] - m[0][1] * m[2][2],
                m[0][0] * m[2][2] - m[0][2] * m[2][0],
                m[0][1] * m[2][0] - m[0][0] * m[2][1],
            ],
            [
                m[0][1] * m[1][2] - m[0][2] * m[1][1],
                m[0][2] * m[1][0] - m[0][0] * m[1][2],
                m[0][0] * m[1][1] - m[0][1] * m[1][0],
            ],
        ];
        let determinant =
            m[0][0] * cofactors[0][0] + m[0][1] * cofactors[0][1] + m[0][2] * cofactors[0][2];
        if determinant.abs() <= f32::EPSILON || !determinant.is_finite() {
            // A zero-scale transform has no mathematically valid normal
            // matrix. Falling back to the model's direction transform is
            // deterministic and keeps the remaining non-zero axes useful.
            return Self {
                values: [
                    [m[0][0], m[0][1], m[0][2]],
                    [m[1][0], m[1][1], m[1][2]],
                    [m[2][0], m[2][1], m[2][2]],
                ],
            };
        }
        let inverse_determinant = determinant.recip();
        let mut values = cofactors;
        for row in &mut values {
            for value in row {
                *value *= inverse_determinant;
            }
        }
        Self { values }
    }

    pub(crate) fn transform(self, normal: Vec3) -> Vec3 {
        Vec3::new(
            self.values[0][0] * normal.x
                + self.values[0][1] * normal.y
                + self.values[0][2] * normal.z,
            self.values[1][0] * normal.x
                + self.values[1][1] * normal.y
                + self.values[1][2] * normal.z,
            self.values[2][0] * normal.x
                + self.values[2][1] * normal.y
                + self.values[2][2] * normal.z,
        )
        .normalized()
    }

    #[cfg(feature = "vulkan")]
    pub(crate) fn values(self) -> [[f32; 3]; 3] {
        self.values
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Projection3D {
    Perspective,
    Orthographic,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Camera3D {
    pub position: Vec3,
    pub euler: Vec3,
    pub projection: Projection3D,
    pub fov: f32,
    pub orthographic_size: f32,
    pub near_clip: f32,
    pub far_clip: f32,
    /// Bit mask used to accept or reject authored RenderLayer3D components.
    /// The editor uses the same value when previewing through an authored
    /// camera, while its free Scene View camera defaults to every layer.
    pub render_mask: u32,
}

/// The editor exposes masks as signed 32-bit inspector integers, so reserve
/// the sign bit and provide 31 stable render layers on every target/Luau VM.
pub(crate) const ALL_RENDER_LAYERS_3D: u32 = i32::MAX as u32;

pub(crate) fn sanitize_render_mask_3d(value: i64) -> u32 {
    (value as u64 & ALL_RENDER_LAYERS_3D as u64) as u32
}

pub(crate) fn render_layers_intersect_3d(camera_mask: u32, entity_mask: u32) -> bool {
    camera_mask & entity_mask & ALL_RENDER_LAYERS_3D != 0
}

impl Default for Camera3D {
    fn default() -> Self {
        Self {
            position: Vec3::new(0.0, 0.0, 5.0),
            euler: Vec3::ZERO,
            projection: Projection3D::Perspective,
            fov: 60.0,
            orthographic_size: 10.0,
            near_clip: 0.1,
            far_clip: 1000.0,
            render_mask: ALL_RENDER_LAYERS_3D,
        }
    }
}

impl Camera3D {
    pub(crate) fn view_projection(self, aspect: f32) -> Mat4 {
        let projection = match self.projection {
            Projection3D::Perspective => {
                Mat4::perspective(self.fov, aspect, self.near_clip, self.far_clip)
            }
            Projection3D::Orthographic => Mat4::orthographic(
                self.orthographic_size,
                aspect,
                self.near_clip,
                self.far_clip,
            ),
        };
        projection.mul(Mat4::view(self.position, self.euler))
    }
    /// Project a point into logical screen pixels and return its visibility.
    pub(crate) fn world_to_screen(
        self,
        point: Vec3,
        width: f32,
        height: f32,
    ) -> Option<(Vec3, bool)> {
        let width = width.max(1.0);
        let height = height.max(1.0);
        let clip = self
            .view_projection(width / height)
            .transform_vec4([point.x, point.y, point.z, 1.0]);
        if !clip.iter().all(|v| v.is_finite()) || clip[3] <= CLIP_EPSILON {
            return None;
        }
        let [x, y, z, w] = clip;
        let depth = -Mat4::view(self.position, self.euler)
            .transform_point(point)
            .z;
        let visible = x.abs() <= w && y.abs() <= w && z >= 0.0 && z <= w;
        Some((
            Vec3::new(
                (x / w * 0.5 + 0.5) * width,
                (0.5 - y / w * 0.5) * height,
                depth,
            ),
            visible,
        ))
    }

    /// Convert pixels and forward camera depth (world units) to a world point.
    pub(crate) fn screen_to_world(self, point: Vec3, width: f32, height: f32) -> Vec3 {
        let width = width.max(1.0);
        let height = height.max(1.0);
        let vertical = match self.projection {
            Projection3D::Perspective => {
                point.z * (self.fov.clamp(1.0, 179.0).to_radians() * 0.5).tan()
            }
            Projection3D::Orthographic => self.orthographic_size.max(0.0001),
        };
        let local = Vec3::new(
            (point.x / width * 2.0 - 1.0) * vertical * width / height,
            (1.0 - point.y / height * 2.0) * vertical,
            -point.z,
        );
        self.position
            .add(Mat4::rotation_euler_degrees(self.euler).transform_direction(local))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LightKind3D {
    Directional,
    Point,
    Spot,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum LodForce3D {
    #[default]
    Automatic,
    Level(usize),
    Culled,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LodDistances3D {
    pub lod1: f32,
    pub lod2: f32,
    pub cull: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LodMeshSelection3D<'a> {
    pub requested_level: usize,
    pub active_level: usize,
    pub mesh_path: &'a str,
}

pub(crate) fn parse_lod_force_3d(value: &str) -> LodForce3D {
    match value.trim().to_ascii_lowercase().as_str() {
        "lod0" | "0" => LodForce3D::Level(0),
        "lod1" | "1" => LodForce3D::Level(1),
        "lod2" | "2" => LodForce3D::Level(2),
        "culled" | "cull" | "off" => LodForce3D::Culled,
        _ => LodForce3D::Automatic,
    }
}

pub(crate) fn lod_distances_3d(
    lod1_distance: f32,
    lod2_distance: f32,
    cull_distance: f32,
) -> LodDistances3D {
    let lod1 = if lod1_distance.is_finite() {
        lod1_distance.max(0.0)
    } else {
        20.0
    };
    let lod2 = if lod2_distance.is_finite() {
        lod2_distance.max(lod1)
    } else {
        50.0f32.max(lod1)
    };
    let cull = if cull_distance.is_finite() {
        cull_distance.max(lod2)
    } else {
        100.0f32.max(lod2)
    };
    LodDistances3D { lod1, lod2, cull }
}

/// Resolves the requested LOD to the nearest populated lower-detail source.
/// An empty LOD 0 path inherits MeshRenderer3D's base mesh path, preserving
/// existing scenes when an LOD group is added after the renderer.
pub(crate) fn resolve_lod_mesh_path_3d<'a>(
    base_mesh_path: &'a str,
    lod_mesh_paths: [&'a str; 3],
    requested_level: usize,
) -> LodMeshSelection3D<'a> {
    let requested_level = requested_level.min(2);
    for level in (0..=requested_level).rev() {
        let candidate = if level == 0 && lod_mesh_paths[0].trim().is_empty() {
            base_mesh_path
        } else {
            lod_mesh_paths[level]
        };
        if !candidate.trim().is_empty() {
            return LodMeshSelection3D {
                requested_level,
                active_level: level,
                mesh_path: candidate,
            };
        }
    }
    LodMeshSelection3D {
        requested_level,
        active_level: 0,
        mesh_path: base_mesh_path,
    }
}

pub(crate) fn select_lod_level_3d(
    distance: f32,
    lod1_distance: f32,
    lod2_distance: f32,
    cull_distance: f32,
    force: LodForce3D,
) -> Option<usize> {
    match force {
        LodForce3D::Level(level) => return Some(level.min(2)),
        LodForce3D::Culled => return None,
        LodForce3D::Automatic => {}
    }
    if !distance.is_finite() {
        return None;
    }
    let distances = lod_distances_3d(lod1_distance, lod2_distance, cull_distance);
    if distance >= distances.cull {
        None
    } else if distance >= distances.lod2 {
        Some(2)
    } else if distance >= distances.lod1 {
        Some(1)
    } else {
        Some(0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Light3D {
    pub kind: LightKind3D,
    pub position: Vec3,
    /// World-space direction in which the light points.
    pub direction: Vec3,
    pub color: Color,
    pub intensity: f32,
    pub range: f32,
    pub spot_angle_radians: f32,
    pub spot_softness: f32,
    /// Explicit inner cone angle in degrees, or -1 to use spot_softness.
    pub spot_inner_angle: f32,
    /// Point/spot shadow near plane in world units, or zero for automatic.
    pub shadow_near_clip: f32,
    pub falloff: f32,
    pub specular_strength: f32,
    pub casts_shadows: bool,
    pub shadow_bias: f32,
    pub shadow_distance: f32,
    pub shadow_strength: f32,
    pub shadow_softness: f32,
}

/// A local image-based-lighting volume. Reflection probes are queued by their
/// runtime components every frame, just like lights, so scene unloads and
/// visibility changes cannot leave stale renderer state behind.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ReflectionProbe3D {
    pub source_id: usize,
    pub cubemap: crate::assets::CubemapHandle,
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
    pub priority: i32,
    pub intensity: f32,
    pub rotation_degrees: f32,
    pub blend_distance: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ReflectionProbeSelection3D {
    pub index: usize,
    pub weight: f32,
}

impl ReflectionProbe3D {
    pub(crate) fn sanitized(mut self) -> Self {
        let fallback_min = Vec3::new(-5.0, -5.0, -5.0);
        let fallback_max = Vec3::new(5.0, 5.0, 5.0);
        if ![self.bounds_min.x, self.bounds_min.y, self.bounds_min.z]
            .into_iter()
            .all(f32::is_finite)
        {
            self.bounds_min = fallback_min;
        }
        if ![self.bounds_max.x, self.bounds_max.y, self.bounds_max.z]
            .into_iter()
            .all(f32::is_finite)
        {
            self.bounds_max = fallback_max;
        }
        let minimum = Vec3::new(
            self.bounds_min.x.min(self.bounds_max.x),
            self.bounds_min.y.min(self.bounds_max.y),
            self.bounds_min.z.min(self.bounds_max.z),
        );
        let maximum = Vec3::new(
            self.bounds_min.x.max(self.bounds_max.x),
            self.bounds_min.y.max(self.bounds_max.y),
            self.bounds_min.z.max(self.bounds_max.z),
        );
        self.bounds_min = minimum;
        self.bounds_max = maximum;
        self.intensity = if self.intensity.is_finite() {
            self.intensity.clamp(0.0, 64.0)
        } else {
            1.0
        };
        self.rotation_degrees = if self.rotation_degrees.is_finite() {
            self.rotation_degrees.rem_euclid(360.0)
        } else {
            0.0
        };
        let smallest_extent = maximum
            .sub(minimum)
            .scale(0.5)
            .x
            .min(maximum.sub(minimum).scale(0.5).y)
            .min(maximum.sub(minimum).scale(0.5).z)
            .max(0.0);
        self.blend_distance = if self.blend_distance.is_finite() {
            self.blend_distance.clamp(0.0, smallest_extent)
        } else {
            smallest_extent.min(1.0)
        };
        self
    }

    pub(crate) fn center(&self) -> Vec3 {
        self.bounds_min.add(self.bounds_max).scale(0.5)
    }
}

/// Select the strongest local probe at a receiver point. Higher priority wins;
/// ties prefer the volume with the greatest interior blend weight, then the
/// nearest center and stable source id. A point on a blended boundary has zero
/// local weight and therefore falls back cleanly to the global environment.
pub(crate) fn select_reflection_probe_3d(
    position: Vec3,
    probes: &[ReflectionProbe3D],
) -> Option<ReflectionProbeSelection3D> {
    let mut selected: Option<(usize, i32, f32, f32, usize)> = None;
    // RenderState sanitizes probes when they are queued. Keep this hot
    // per-mesh selection path allocation-free: cloning a probe also clones
    // its six reference-counted face handles for every probe/receiver pair.
    for (index, probe) in probes.iter().enumerate() {
        if position.x < probe.bounds_min.x
            || position.y < probe.bounds_min.y
            || position.z < probe.bounds_min.z
            || position.x > probe.bounds_max.x
            || position.y > probe.bounds_max.y
            || position.z > probe.bounds_max.z
        {
            continue;
        }
        let interior = (position.x - probe.bounds_min.x)
            .min(probe.bounds_max.x - position.x)
            .min(position.y - probe.bounds_min.y)
            .min(probe.bounds_max.y - position.y)
            .min(position.z - probe.bounds_min.z)
            .min(probe.bounds_max.z - position.z)
            .max(0.0);
        let weight = if probe.blend_distance <= f32::EPSILON {
            1.0
        } else {
            (interior / probe.blend_distance).clamp(0.0, 1.0)
        };
        if weight <= 0.0 {
            continue;
        }
        let distance = probe.center().sub(position).length_squared();
        let candidate = (index, probe.priority, weight, distance, probe.source_id);
        let replace = selected.is_none_or(|current| {
            candidate.1 > current.1
                || (candidate.1 == current.1
                    && (candidate.2 > current.2
                        || (candidate.2 == current.2
                            && (candidate.3 < current.3
                                || (candidate.3 == current.3 && candidate.4 < current.4)))))
        });
        if replace {
            selected = Some(candidate);
        }
    }
    selected.map(|(index, _, weight, _, _)| ReflectionProbeSelection3D { index, weight })
}

/// Runtime shadow projection plus its exact world-space frustum corners. The
/// editor consumes the corners for diagnostics while Vulkan consumes the
/// matrix, keeping both views tied to one calculation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ShadowProjection3D {
    pub view_projection: Mat4,
    pub corners: [Vec3; 8],
}

pub(crate) const MAX_SHADOW_MAPS_3D: usize = 12;
pub(crate) const NATIVE_SHADOW_TILE_SIZE: u32 = 1024;
#[cfg_attr(not(feature = "vulkan"), allow(dead_code))]
pub(crate) const SHADOW_ATLAS_COLUMNS: u32 = 4;
#[cfg_attr(not(feature = "vulkan"), allow(dead_code))]
pub(crate) const SHADOW_ATLAS_ROWS: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ShadowMap3D {
    pub light_index: usize,
    pub projection: ShadowProjection3D,
    pub bias: f32,
    pub strength: f32,
    pub softness: f32,
    pub point_face: bool,
}

impl ShadowMap3D {
    fn new(
        light_index: usize,
        light: Light3D,
        projection: ShadowProjection3D,
        point_face: bool,
    ) -> Self {
        Self {
            light_index,
            projection,
            bias: finite_shadow_value(light.shadow_bias, 0.0005, 0.0, 0.1),
            strength: finite_shadow_value(light.shadow_strength, 1.0, 0.0, 1.0),
            softness: finite_shadow_value(light.shadow_softness, 1.0, 0.0, 3.0),
            point_face,
        }
    }
}

/// Allocate four nested views for the primary directional light. Spot and
/// additional directional lights use single views. A point light requires
/// all six cube faces, so only allocate it when six slots are available.
pub(crate) fn shadow_maps_3d(
    lights: &[Light3D],
    camera: Camera3D,
    aspect: f32,
    resolution: u32,
) -> [Option<ShadowMap3D>; MAX_SHADOW_MAPS_3D] {
    let mut maps = [None; MAX_SHADOW_MAPS_3D];
    let mut count = 0;
    let eligible = |light: &Light3D| {
        light.casts_shadows && light.intensity > 0.0 && light.shadow_strength > 0.0
    };
    let lights = &lights[..lights.len().min(64)];
    let primary = lights
        .iter()
        .position(|light| eligible(light) && light.kind == LightKind3D::Directional);
    if let Some(index) = primary {
        let light = lights[index];
        let far = shadow_camera_far(light, camera);
        let fractions: &[f32] =
            if camera.projection == Projection3D::Perspective && far > camera.near_clip + 12.0 {
                &[0.08, 0.22, 0.5, 1.0]
            } else {
                &[1.0]
            };
        for &fraction in fractions {
            let mut cascade = camera;
            cascade.far_clip = camera.near_clip + (far - camera.near_clip) * fraction;
            if let Some(projection) =
                shadow_projection_at_resolution(light, cascade, aspect, resolution)
            {
                maps[count] = Some(ShadowMap3D::new(index, light, projection, false));
                count += 1;
            }
        }
    }
    // Keep the budget deterministic and avoid partially shadowed point lights.
    for (index, &light) in lights.iter().enumerate() {
        if Some(index) == primary || !eligible(&light) || light.kind == LightKind3D::Point {
            continue;
        }
        if count == maps.len() {
            break;
        }
        if let Some(projection) = shadow_projection_at_resolution(light, camera, aspect, resolution)
        {
            maps[count] = Some(ShadowMap3D::new(index, light, projection, false));
            count += 1;
        }
    }
    for (index, &light) in lights.iter().enumerate() {
        if !eligible(&light) || light.kind != LightKind3D::Point {
            continue;
        }
        if maps.len() - count < 6 {
            break;
        }
        for direction in [
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(-1.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.0, -1.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(0.0, 0.0, -1.0),
        ] {
            // Overlap cube faces slightly for filtering at the seams.
            let face = Light3D {
                kind: LightKind3D::Spot,
                direction,
                spot_angle_radians: 96.0_f32.to_radians(),
                ..light
            };
            if let Some(projection) =
                shadow_projection_at_resolution(face, camera, aspect, resolution)
            {
                maps[count] = Some(ShadowMap3D::new(index, light, projection, true));
                count += 1;
            }
        }
    }
    maps
}

fn finite_shadow_value(value: f32, fallback: f32, min: f32, max: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

fn shadow_camera_far(light: Light3D, camera: Camera3D) -> f32 {
    camera
        .far_clip
        .min(finite_shadow_value(
            light.shadow_distance,
            100.0,
            1.0,
            10_000.0,
        ))
        .max(camera.near_clip.max(0.05) + 0.1)
}

fn shadow_basis(direction: Vec3) -> (Vec3, Vec3, Vec3) {
    let mut forward = direction.normalized();
    if forward.length_squared() <= f32::EPSILON {
        forward = Vec3::new(0.0, 0.0, -1.0);
    }
    let up_seed = if forward.y.abs() > 0.95 {
        Vec3::new(1.0, 0.0, 0.0)
    } else {
        Vec3::new(0.0, 1.0, 0.0)
    };
    let right = forward.cross(up_seed).normalized();
    let up = right.cross(forward);
    (right, up, forward)
}

fn shadow_view_from_basis(position: Vec3, right: Vec3, up: Vec3, forward: Vec3) -> Mat4 {
    Mat4 {
        values: [
            [right.x, right.y, right.z, -right.dot(position)],
            [up.x, up.y, up.z, -up.dot(position)],
            [-forward.x, -forward.y, -forward.z, forward.dot(position)],
            [0.0, 0.0, 0.0, 1.0],
        ],
    }
}

fn shadow_frustum_corners(
    position: Vec3,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
    near: f32,
    far: f32,
    near_half: f32,
    far_half: f32,
) -> [Vec3; 8] {
    let plane = |distance: f32, half: f32| {
        let center = position.add(forward.scale(distance));
        [
            center.add(right.scale(-half)).add(up.scale(-half)),
            center.add(right.scale(half)).add(up.scale(-half)),
            center.add(right.scale(half)).add(up.scale(half)),
            center.add(right.scale(-half)).add(up.scale(half)),
        ]
    };
    let near_plane = plane(near, near_half);
    let far_plane = plane(far, far_half);
    [
        near_plane[0],
        near_plane[1],
        near_plane[2],
        near_plane[3],
        far_plane[0],
        far_plane[1],
        far_plane[2],
        far_plane[3],
    ]
}

#[cfg(test)]
pub(crate) fn shadow_projection_3d(
    light: Light3D,
    camera: Camera3D,
    aspect: f32,
) -> Option<ShadowProjection3D> {
    shadow_projection_at_resolution(light, camera, aspect, NATIVE_SHADOW_TILE_SIZE)
}

fn shadow_projection_at_resolution(
    light: Light3D,
    camera: Camera3D,
    aspect: f32,
    resolution: u32,
) -> Option<ShadowProjection3D> {
    let (right, up, direction) = shadow_basis(light.direction);
    match light.kind {
        LightKind3D::Point => None,
        LightKind3D::Spot => {
            let far = light.range.max(0.1);
            let automatic_near = (far * 0.001).clamp(0.001, 0.05);
            let near = if light.shadow_near_clip.is_finite() && light.shadow_near_clip > 0.0 {
                light.shadow_near_clip.clamp(0.0001, far * 0.95)
            } else {
                automatic_near
            };
            let half_tangent = (light
                .spot_angle_radians
                .clamp(0.1f32.to_radians(), 179.0f32.to_radians())
                * 0.5)
                .tan();
            Some(ShadowProjection3D {
                view_projection: Mat4::perspective(
                    light.spot_angle_radians.to_degrees(),
                    1.0,
                    near,
                    far,
                )
                .mul(shadow_view_from_basis(light.position, right, up, direction)),
                corners: shadow_frustum_corners(
                    light.position,
                    right,
                    up,
                    direction,
                    near,
                    far,
                    half_tangent * near,
                    half_tangent * far,
                ),
            })
        }
        LightKind3D::Directional => {
            let camera_rotation = Mat4::rotation_euler_degrees(camera.euler);
            let camera_right = camera_rotation.transform_direction(Vec3::new(1.0, 0.0, 0.0));
            let camera_up = camera_rotation.transform_direction(Vec3::new(0.0, 1.0, 0.0));
            let camera_forward = camera_rotation.transform_direction(Vec3::new(0.0, 0.0, -1.0));
            let camera_near = camera.near_clip.max(0.05);
            let camera_far = shadow_camera_far(light, camera);
            let mut camera_corners = Vec::with_capacity(8);
            for depth in [camera_near, camera_far] {
                let (half_width, half_height) = match camera.projection {
                    Projection3D::Perspective => {
                        let half_height =
                            (camera.fov.clamp(1.0, 179.0).to_radians() * 0.5).tan() * depth;
                        (half_height * aspect.max(0.0001), half_height)
                    }
                    Projection3D::Orthographic => {
                        let half_height = camera.orthographic_size.max(0.0001);
                        (half_height * aspect.max(0.0001), half_height)
                    }
                };
                let center = camera.position.add(camera_forward.scale(depth));
                for x in [-1.0, 1.0] {
                    for y in [-1.0, 1.0] {
                        camera_corners.push(
                            center
                                .add(camera_right.scale(half_width * x))
                                .add(camera_up.scale(half_height * y)),
                        );
                    }
                }
            }
            let center = camera_corners
                .iter()
                .copied()
                .fold(Vec3::ZERO, Vec3::add)
                .scale(1.0 / camera_corners.len() as f32);
            let radius = camera_corners
                .iter()
                .map(|corner| corner.sub(center).length_squared())
                .fold(1.0f32, f32::max)
                .sqrt()
                .max(1.0);
            let padding = radius * 0.1 + 1.0;
            let half = radius + padding;
            // Snap the light-space center to whole depth texels so small
            // camera translations do not cause the entire shadow to shimmer.
            let texel = half * 2.0 / resolution.max(1) as f32;
            let snap = |coordinate: f32| (coordinate / texel).round() * texel - coordinate;
            let center = center
                .add(right.scale(snap(right.dot(center))))
                .add(up.scale(snap(up.dot(center))));
            let caster_depth = finite_shadow_value(light.shadow_distance, 100.0, 1.0, 10_000.0);
            let position = center.sub(direction.scale(radius + padding + caster_depth));
            let near = 0.05;
            let far = radius * 2.0 + padding * 2.0 + caster_depth;
            Some(ShadowProjection3D {
                view_projection: Mat4::orthographic(half, 1.0, near, far)
                    .mul(shadow_view_from_basis(position, right, up, direction)),
                corners: shadow_frustum_corners(
                    position, right, up, direction, near, far, half, half,
                ),
            })
        }
    }
}

/// Reusable PBR defaults for meshes with no authored material. Keeping handles
/// stable avoids invalidating the native material/mesh caches every frame.
#[derive(Default)]
pub(crate) struct InlineMeshMaterialCache {
    entries: Vec<(InlineMaterialKey, MaterialHandle)>,
}

/// Metallic, roughness, normal map, and whether the component is textured.
type InlineMaterialKey = (u32, u32, Option<usize>, bool);

/// Inline materials shared between components. Renderers merge meshes that use
/// the same material handle into one instanced draw, so a thousand parts with
/// equal settings must not each own a handle. Nothing mutates these handles.
const SHARED_INLINE_MATERIAL_LIMIT: usize = 1024;

thread_local! {
    static SHARED_INLINE_MATERIALS: std::cell::RefCell<std::collections::HashMap<InlineMaterialKey, MaterialHandle>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

impl mlua::UserData for InlineMeshMaterialCache {}

impl InlineMeshMaterialCache {
    pub(crate) fn apply(
        &mut self,
        mesh: &MeshHandle,
        materials: &mut Vec<Option<MaterialHandle>>,
        metallic: f32,
        roughness: f32,
        normal: Option<ImageHandle>,
        textured: bool,
    ) -> Result<(), String> {
        if materials.iter().any(Option::is_some)
            || mesh
                .with_read(|mesh, _| !mesh.materials.is_empty())
                .map_err(|error| error.to_string())?
        {
            return Ok(());
        }
        let metallic = if metallic.is_finite() {
            metallic.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let roughness = if roughness.is_finite() {
            roughness.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let normal_id = normal
            .as_ref()
            .map(|image| image.id().map_err(|error| error.to_string()))
            .transpose()?;
        let key = (metallic.to_bits(), roughness.to_bits(), normal_id, textured);
        let material =
            if let Some((_, material)) = self.entries.iter().find(|(cached, _)| *cached == key) {
                material.clone()
            } else if let Some(material) =
                SHARED_INLINE_MATERIALS.with_borrow(|shared| shared.get(&key).cloned())
            {
                self.remember(key, material.clone());
                material
            } else {
                let mut value = crate::mesh::MeshMaterial::named("MeshRenderer3D fallback");
                value.metallic = metallic;
                value.roughness = roughness;
                value.normal_texture = normal.map(|image| crate::mesh::TextureBinding {
                    source: "component normal_texture".into(),
                    tex_coord: 0,
                    image: Some(image),
                });
                // Component textures historically retain their alpha without an
                // authored PBR alpha mode. Preserve that behavior for inline materials.
                value.alpha_mode = if textured {
                    crate::mesh::AlphaMode::Blend
                } else {
                    crate::mesh::AlphaMode::Opaque
                };
                let material = MaterialHandle::new(value).map_err(|error| error.to_string())?;
                SHARED_INLINE_MATERIALS.with_borrow_mut(|shared| {
                    // Animated roughness makes a new entry every frame.
                    if shared.len() >= SHARED_INLINE_MATERIAL_LIMIT {
                        shared.clear();
                    }
                    shared.insert(key, material.clone());
                });
                self.remember(key, material.clone());
                material
            };
        materials.clear();
        materials.push(Some(material));
        Ok(())
    }

    fn remember(&mut self, key: InlineMaterialKey, material: MaterialHandle) {
        if self.entries.len() >= 64 {
            self.entries.clear();
        }
        self.entries.push((key, material));
    }
}

/// Numeric values are also the Vulkan mesh uniform codes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum SurfaceShader {
    #[default]
    Pbr = 1,
    Toon = 2,
    Rim = 3,
    Unlit = 4,
}

impl SurfaceShader {
    pub(crate) fn parse(name: &str) -> Self {
        match name.trim() {
            "toon" => Self::Toon,
            "rim" => Self::Rim,
            "unlit" => Self::Unlit,
            _ => Self::Pbr,
        }
    }

    fn shade(self, light: [f32; 3], base: [f32; 4], facing: f32) -> [f32; 3] {
        match self {
            Self::Pbr => light,
            Self::Unlit => [base[0], base[1], base[2]],
            Self::Rim => {
                let edge = 0.75 * (1.0 - facing.clamp(0.0, 1.0)).powi(3);
                light.map(|value| value + edge)
            }
            Self::Toon => {
                // Quantize illumination relative to albedo, preserving texture detail.
                let luma = |c: &[f32]| c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722;
                let level = luma(&light) / luma(&base).max(0.001);
                let band = if level < 0.22 {
                    0.10
                } else if level < 0.48 {
                    0.32
                } else if level < 0.75 {
                    0.62
                } else {
                    1.0
                };
                [base[0] * band, base[1] * band, base[2] * band]
            }
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Mesh3DCommand {
    pub mesh: MeshHandle,
    pub model: Mat4,
    pub view_projection: Mat4,
    pub camera_position: Vec3,
    pub tint: Color,
    pub texture: Option<ImageHandle>,
    /// Optional reusable material overrides by zero-based imported material
    /// slot. `None` entries retain the mesh-embedded material.
    pub materials: Vec<Option<MaterialHandle>>,
    pub surface_shader: SurfaceShader,
    pub shader: Option<crate::shader::ShaderHandle>,
    pub double_sided: bool,
    pub casts_shadows: bool,
    pub receives_shadows: bool,
    /// Per-renderer texture filter override. `None` keeps the default
    /// (mipmapped smooth filtering on the GPU backend).
    #[cfg_attr(not(feature = "vulkan"), allow(dead_code))]
    pub filter: Option<crate::renderer::TextureFilter>,
}

impl Mesh3DCommand {
    pub(crate) fn material_override_snapshots(
        &self,
    ) -> Result<Vec<Option<MaterialSnapshot>>, String> {
        self.materials
            .iter()
            .map(|material| {
                material
                    .as_ref()
                    .map(|material| material.snapshot().map_err(|error| error.to_string()))
                    .transpose()
            })
            .collect()
    }

    /// Resolve imported base-color images once per draw command. The explicit
    /// component texture remains an override and is handled by each backend.
    pub(crate) fn material_base_color_textures(&self) -> Result<Vec<Option<ImageHandle>>, String> {
        let overrides = self.material_override_snapshots()?;
        self.mesh
            .with_read(|mesh, _| {
                let count = mesh.materials.len().max(overrides.len());
                (0..count)
                    .map(|index| {
                        overrides
                            .get(index)
                            .and_then(Option::as_ref)
                            .map(|snapshot| snapshot.material.as_ref())
                            .or_else(|| mesh.materials.get(index))
                            .and_then(|material| material.base_color_texture.as_ref())
                            .and_then(|binding| binding.image.clone())
                    })
                    .collect()
            })
            .map_err(|error| error.to_string())
    }

    pub(crate) fn resolved_materials(
        &self,
    ) -> Result<Vec<Option<std::sync::Arc<MeshMaterial>>>, String> {
        let overrides = self.material_override_snapshots()?;
        self.mesh
            .with_read(|mesh, _| {
                let count = mesh.materials.len().max(overrides.len());
                (0..count)
                    .map(|index| {
                        overrides
                            .get(index)
                            .and_then(Option::as_ref)
                            .map(|snapshot| snapshot.material.clone())
                            .or_else(|| mesh.materials.get(index).cloned().map(std::sync::Arc::new))
                    })
                    .collect()
            })
            .map_err(|error| error.to_string())
    }
}

pub(crate) const MAX_AMBIENT_OCCLUDERS_3D: usize = 32;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct AmbientOccluder3D {
    pub source_index: usize,
    pub min: Vec3,
    pub max: Vec3,
    pub center: Vec3,
    /// Shape inside the bounds; both zero is a plain box. See
    /// `MeshBounds::roundness` and `MeshBounds::sphericity`.
    pub roundness: f32,
    pub sphericity: f32,
    /// Turn about Y, in radians. `min` and `max` bound the shape in that
    /// turned frame (about `center`), so a part turned in place casts a
    /// footprint of its own shape rather than its larger world box.
    pub yaw: f32,
}

impl AmbientOccluder3D {
    /// `point` in the occluder's turned frame (and back, with `-yaw`).
    fn turn(&self, point: Vec3, yaw: f32) -> Vec3 {
        if yaw == 0.0 {
            return point;
        }
        let (sin, cos) = yaw.sin_cos();
        let offset = point.sub(self.center);
        Vec3::new(
            self.center.x + offset.x * cos + offset.z * sin,
            point.y,
            self.center.z - offset.x * sin + offset.z * cos,
        )
    }

    /// Closest point on the occluder's shape, in world space.
    pub(crate) fn closest_point(&self, point: Vec3) -> Vec3 {
        let local = self.turn(point, -self.yaw);
        self.turn(self.closest_point_local(local), self.yaw)
    }
    /// Approximate closest point on the occluder's shape: a box, a vertical
    /// elliptic cylinder, or an ellipsoid inscribed in the bounds, blended
    /// by `roundness` and `sphericity`. Mirrored by `occluder_closest` in the
    /// native mesh shader.
    fn closest_point_local(&self, point: Vec3) -> Vec3 {
        let boxed = Vec3::new(
            point.x.clamp(self.min.x, self.max.x),
            point.y.clamp(self.min.y, self.max.y),
            point.z.clamp(self.min.z, self.max.z),
        );
        let roundness = self.roundness.clamp(0.0, 1.0);
        let sphericity = self.sphericity.clamp(0.0, 1.0);
        if roundness <= 0.0 && sphericity <= 0.0 {
            return boxed;
        }
        let center = self.min.add(self.max).scale(0.5);
        let half = Vec3::new(
            ((self.max.x - self.min.x) * 0.5).max(1.0e-4),
            ((self.max.y - self.min.y) * 0.5).max(1.0e-4),
            ((self.max.z - self.min.z) * 0.5).max(1.0e-4),
        );
        let offset = point.sub(center);
        // Vertical prism with an elliptic cross-section.
        let u = offset.x / half.x;
        let v = offset.z / half.z;
        let norm = (u * u + v * v).sqrt();
        let (ellipse_x, ellipse_z) = if norm > 1.0 {
            (center.x + u / norm * half.x, center.z + v / norm * half.z)
        } else {
            (point.x, point.z)
        };
        let prism = Vec3::new(
            boxed.x + (ellipse_x - boxed.x) * roundness,
            boxed.y,
            boxed.z + (ellipse_z - boxed.z) * roundness,
        );
        // Inscribed ellipsoid (scaled-space projection).
        let scaled = Vec3::new(offset.x / half.x, offset.y / half.y, offset.z / half.z);
        let length = scaled.length_squared().sqrt();
        let ellipsoid = if length > 1.0 {
            center.add(offset.scale(1.0 / length))
        } else {
            point
        };
        prism.add(ellipsoid.sub(prism).scale(sphericity))
    }
}

pub(crate) fn mesh_world_bounds_3d(command: &Mesh3DCommand) -> Result<AmbientOccluder3D, String> {
    let snapshot = command.mesh.snapshot().map_err(|error| error.to_string())?;
    let bounds = snapshot.mesh.bounds;
    let mut min = Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY);
    let mut max = Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
    for x in [bounds.min[0], bounds.max[0]] {
        for y in [bounds.min[1], bounds.max[1]] {
            for z in [bounds.min[2], bounds.max[2]] {
                let point = command.model.transform_point(Vec3::new(x, y, z));
                min.x = min.x.min(point.x);
                min.y = min.y.min(point.y);
                min.z = min.z.min(point.z);
                max.x = max.x.max(point.x);
                max.y = max.y.max(point.y);
                max.z = max.z.max(point.z);
            }
        }
    }
    if ![min.x, min.y, min.z, max.x, max.y, max.z]
        .into_iter()
        .all(f32::is_finite)
    {
        return Err("mesh world bounds contain a non-finite transform".to_string());
    }
    let rotation_aligned = {
        // Shape hints describe the mesh's local axes. They stay meaningful
        // under any rotation about Y (round footprints are rotation
        // invariant) but not when the mesh is tipped over.
        let up = command
            .model
            .transform_direction(Vec3::new(0.0, 1.0, 0.0))
            .normalized();
        up.y.abs() > 0.97
    };
    // A part only turned about Y keeps its own footprint: bound it in its
    // turned frame. Tipped parts fall back to the world box.
    let mut yaw = 0.0;
    if rotation_aligned {
        let x_axis = command.model.transform_direction(Vec3::new(1.0, 0.0, 0.0));
        let turned = (-x_axis.z).atan2(x_axis.x);
        if turned.is_finite() && turned.abs() > 1.0e-4 {
            yaw = turned;
            let center = min.add(max).scale(0.5);
            let (sin, cos) = (-yaw).sin_cos();
            let mut local_min = Vec3::new(f32::INFINITY, min.y, f32::INFINITY);
            let mut local_max = Vec3::new(f32::NEG_INFINITY, max.y, f32::NEG_INFINITY);
            for x in [bounds.min[0], bounds.max[0]] {
                for z in [bounds.min[2], bounds.max[2]] {
                    let point = command
                        .model
                        .transform_point(Vec3::new(x, bounds.min[1], z));
                    let (dx, dz) = (point.x - center.x, point.z - center.z);
                    let lx = center.x + dx * cos + dz * sin;
                    let lz = center.z - dx * sin + dz * cos;
                    local_min.x = local_min.x.min(lx);
                    local_min.z = local_min.z.min(lz);
                    local_max.x = local_max.x.max(lx);
                    local_max.z = local_max.z.max(lz);
                }
            }
            min = local_min;
            max = local_max;
        }
    }
    Ok(AmbientOccluder3D {
        source_index: 0,
        min,
        max,
        center: min.add(max).scale(0.5),
        roundness: if rotation_aligned {
            bounds.roundness
        } else {
            0.0
        },
        sphericity: if rotation_aligned {
            bounds.sphericity
        } else {
            0.0
        },
        yaw,
    })
}

pub(crate) fn gather_ambient_occluders_3d<'a>(
    commands: impl IntoIterator<Item = &'a crate::renderer::DrawCommand>,
) -> Vec<AmbientOccluder3D> {
    commands
        .into_iter()
        .enumerate()
        .filter_map(|(source_index, command)| {
            let crate::renderer::DrawCommand::Mesh3D(command) = command else {
                return None;
            };
            if !command.casts_shadows {
                return None;
            }
            mesh_world_bounds_3d(command).ok().map(|mut bounds| {
                bounds.source_index = source_index;
                bounds
            })
        })
        .collect()
}

/// The occluders within `radius` of `receiver`, closest centres first.
pub(crate) fn select_ambient_occluders_3d(
    source_index: usize,
    receiver: AmbientOccluder3D,
    occluders: &[AmbientOccluder3D],
    radius: f32,
) -> Vec<AmbientOccluder3D> {
    // Bounding spheres hold for any turn about Y.
    let half = receiver.max.sub(receiver.min).scale(0.5);
    let sphere = |half: Vec3| half.length_squared().sqrt();
    let receiver_radius = sphere(half) + radius.max(0.0);
    let mut near: Vec<(f32, &AmbientOccluder3D)> = occluders
        .iter()
        .filter(|occluder| occluder.source_index != source_index)
        .filter_map(|occluder| {
            let distance = occluder.center.sub(receiver.center).length_squared();
            let reach = receiver_radius + sphere(occluder.max.sub(occluder.min).scale(0.5));
            (distance <= reach * reach).then_some((distance, occluder))
        })
        .collect();
    let order = |a: &(f32, &AmbientOccluder3D), b: &(f32, &AmbientOccluder3D)| {
        a.0.total_cmp(&b.0)
            .then_with(|| a.1.source_index.cmp(&b.1.source_index))
    };
    if near.len() > MAX_AMBIENT_OCCLUDERS_3D {
        near.select_nth_unstable_by(MAX_AMBIENT_OCCLUDERS_3D, order);
        near.truncate(MAX_AMBIENT_OCCLUDERS_3D);
    }
    near.sort_unstable_by(order);
    near.into_iter().map(|(_, occluder)| *occluder).collect()
}

pub(crate) fn ambient_occlusion_visibility_3d(
    settings: crate::environment3d::AmbientOcclusion3D,
    world_position: Vec3,
    world_normal: Vec3,
    occluders: &[AmbientOccluder3D],
) -> f32 {
    if !settings.enabled || occluders.is_empty() {
        return 1.0;
    }
    let settings = settings.sanitized();
    let normal = world_normal.normalized();
    if normal.length_squared() <= f32::EPSILON {
        return 1.0;
    }
    let mut visibility = 1.0;
    for occluder in occluders.iter().take(MAX_AMBIENT_OCCLUDERS_3D) {
        let closest = occluder.closest_point(world_position);
        let closest_delta = closest.sub(world_position);
        let distance = closest_delta.length_squared().sqrt();
        if distance > settings.radius {
            continue;
        }
        // Sample slightly inside the bounds. The closest point on a box
        // resting on a floor is tangent to it, hiding all contact shading.
        let inset = settings.radius * 0.12;
        let interior = occluder.center.sub(world_position).sub(closest_delta);
        let direction = closest_delta
            .add(Vec3::new(
                interior.x.clamp(-inset, inset),
                interior.y.clamp(-inset, inset),
                interior.z.clamp(-inset, inset),
            ))
            .normalized();
        // Half-weighted at right angles, so a wall darkens where it meets
        // a floor (the crease), as well as surfaces facing the occluder.
        // The inset leans towards the occluder's centre, which is behind
        // a wall standing on it: take the straight line when that is better.
        let mut facing = normal.dot(direction);
        if distance > 1.0e-6 {
            facing = facing.max(normal.dot(closest_delta.scale(distance.recip())));
        }
        // Raised so a right angle weighs about two thirds.
        let alignment = (facing * 0.5 + 0.5).clamp(0.0, 1.0).powf(0.6);
        if alignment <= 0.0 {
            continue;
        }
        let half_extent = occluder.max.sub(occluder.min).scale(0.5);
        let extent = half_extent.length_squared().sqrt().max(0.0001);
        let angular_size = (extent / (extent + distance.max(settings.bias))).clamp(0.0, 1.0);
        let proximity = (1.0
            - ((distance - settings.bias).max(0.0)
                / (settings.radius - settings.bias).max(0.0001)))
        .clamp(0.0, 1.0);
        // Smoothstep falloff: no visible rim where the halo ends.
        let falloff = proximity * proximity * (3.0 - 2.0 * proximity);
        let occlusion = alignment * falloff * angular_size * settings.intensity;
        visibility *= 1.0 - occlusion.clamp(0.0, settings.intensity);
    }
    visibility.max(1.0 - settings.intensity).clamp(0.0, 1.0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ProjectedVertex {
    /// Homogeneous clip-space position. Keeping W is required for
    /// perspective-correct attributes in software and by the GPU rasterizer.
    pub clip_position: [f32; 4],
    /// Normalized device coordinates; Z uses the zero-to-one depth range.
    pub ndc: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
    pub world_position: [f32; 3],
    pub world_normal: [f32; 3],
    pub world_tangent: [f32; 3],
    pub tangent_sign: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ProjectedTriangle {
    pub vertices: [ProjectedVertex; 3],
    pub depth: f32,
    /// Index into the source mesh's material array.
    pub material: Option<usize>,
    /// The tint and the material's colour, without light.
    pub base_color: [f32; 4],
}

impl ProjectedTriangle {
    /// What custom shaders can read at each corner.
    #[cfg_attr(
        not(any(feature = "vulkan", target_os = "emscripten")),
        allow(dead_code)
    )]
    pub(crate) fn surface(&self, camera: Vec3) -> [crate::shader::Surface; 3] {
        self.vertices.map(|vertex| {
            let [x, y, z] = vertex.world_position;
            crate::shader::Surface {
                position: vertex.world_position,
                normal: vertex.world_normal,
                view: [camera.x - x, camera.y - y, camera.z - z],
                base_color: self.base_color,
            }
        })
    }
}

/// With a constant normal and no textures or scene lighting, the default
/// matte fallback gives the entire triangle the same color.
/// Approximate world-space size of one screen pixel at `distance` for the
/// software renderer, which has no screen-space derivatives (about a 60°
/// field of view at 720 px). The native shader uses `fwidth` instead.
pub(crate) fn software_grid_pixel_footprint(distance: f32) -> f32 {
    (distance.max(0.0) * 0.0016).max(1.0e-5)
}

/// Brightness multiplier (0..1) for a procedural world-space grid at one
/// surface point. Each axis-aligned plane's grid is weighted by how squarely
/// the surface faces it, so floors, walls and curved parts all read cleanly.
/// `footprint` is the world size of a pixel: lines anti-alias over it and
/// fade out where cells would shimmer. Mirrored by `grid_factor` in the
/// native mesh shader.
pub(crate) fn world_grid_factor(
    grid: crate::mesh::MaterialGrid,
    position: [f32; 3],
    normal: [f32; 3],
    footprint: f32,
) -> f32 {
    let Some(grid) = grid.sanitized() else {
        return 1.0;
    };
    let length = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
    if !length.is_finite() || length <= 1.0e-6 {
        return 1.0;
    }
    let mut weights = normal.map(|value| (value / length).abs().powi(4));
    let total: f32 = weights.iter().sum();
    weights = weights.map(|weight| weight / total.max(1.0e-6));
    let cells = footprint.max(1.0e-6) / grid.cell_size;
    let line = |coordinate: f32, period: f32, half_width: f32, fade_start: f32| {
        let scaled = coordinate / period;
        let distance = ((scaled + 0.5).rem_euclid(1.0) - 0.5).abs() * period;
        let blur = cells.max(1.0e-4);
        let coverage = (0.5 - (distance - half_width) / blur).clamp(0.0, 1.0);
        // Fade lines once a cell spans only a few pixels to avoid moire.
        let per_pixel = cells / period;
        let fade = 1.0 - smoothstep(fade_start, fade_start * 3.5, per_pixel);
        coverage * fade
    };
    let darkness_for = |a: f32, b: f32| {
        let (a, b) = (a / grid.cell_size, b / grid.cell_size);
        let minor = line(a, 1.0, 0.018, 0.1).max(line(b, 1.0, 0.018, 0.1));
        let major = line(a, 4.0, 0.03, 0.1).max(line(b, 4.0, 0.03, 0.1));
        (minor * grid.line_strength).max(major * (grid.line_strength * 1.7).min(1.0))
    };
    let [x, y, z] = position;
    let darkness = weights[0] * darkness_for(y, z)
        + weights[1] * darkness_for(x, z)
        + weights[2] * darkness_for(x, y);
    (1.0 - darkness).clamp(0.0, 1.0)
}

fn smoothstep(edge0: f32, edge1: f32, value: f32) -> f32 {
    let t = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub(crate) fn flat_headlight_color(
    triangle: &ProjectedTriangle,
    material: &MeshMaterial,
    tint: [f32; 4],
) -> Option<[f32; 4]> {
    // A procedural grid varies across the face.
    if material.grid.is_some() {
        return None;
    }
    // Glossy reflections vary with the view direction even on a flat face.
    if material.roughness < 1.0 {
        return None;
    }
    let [a, b, c] = triangle.vertices;
    if a.world_normal != b.world_normal || a.world_normal != c.world_normal {
        return None;
    }
    let area = (b.ndc[0] - a.ndc[0]) * (c.ndc[1] - a.ndc[1])
        - (b.ndc[1] - a.ndc[1]) * (c.ndc[0] - a.ndc[0]);
    let normal = a
        .world_normal
        .map(|channel| if area < 0.0 { -channel } else { channel });
    shade_pbr_pixel(
        None,
        SurfaceShader::Pbr,
        material,
        tint,
        [1.0; 4],
        None,
        None,
        None,
        a.world_position,
        normal,
        a.world_tangent,
        a.tangent_sign,
        Vec3::ZERO,
        &[],
        None,
        1.0,
    )
}

fn color_channels(color: Color) -> [f32; 4] {
    [
        color.r as f32 / 255.0,
        color.g as f32 / 255.0,
        color.b as f32 / 255.0,
        color.a as f32 / 255.0,
    ]
}

// Neutral studio lighting for scenes without authored lights. Keep in sync
// with the native mesh fragment shader. The broad rear light separates the
// silhouette from the darker ground hemisphere.
const STUDIO_KEY: Vec3 = Vec3 {
    x: 0.48,
    y: 0.64,
    z: 0.60,
};

fn studio_diffuse(normal: Vec3) -> f32 {
    let key = normal.dot(STUDIO_KEY).max(0.0);
    let back = normal.dot(Vec3::new(-0.8, 0.36, -0.48)).max(0.0);
    0.24 + 0.13 * normal.y + 0.72 * key + 0.34 * back * back
}

// These values are constant across every vertex of a mesh.
pub(crate) struct PreparedLight3D {
    kind: LightKind3D,
    position: Vec3,
    direction: Vec3,
    color: [f32; 4],
    intensity: f32,
    range: f32,
    outer: f32,
    inner: f32,
    falloff: f32,
    specular_strength: f32,
}

/// Use the same angular cone in software, vertex lighting and the GPU fragment shader.
pub(crate) fn spot_inner_cosine(light: &Light3D) -> f32 {
    let outer = (light.spot_angle_radians.max(0.001) * 0.5).cos();
    if light.spot_inner_angle.is_finite() && light.spot_inner_angle >= 0.0 {
        (light
            .spot_inner_angle
            .to_radians()
            .min(light.spot_angle_radians)
            * 0.5)
            .cos()
            .max(outer)
    } else {
        let softness = light.spot_softness.clamp(0.0, 0.999);
        (outer + (1.0 - outer) * (1.0 - softness)).min(1.0)
    }
}

impl PreparedLight3D {
    pub(crate) fn prepare(light: &Light3D) -> Self {
        let direction = match light.kind {
            LightKind3D::Directional => light.direction.scale(-1.0).normalized(),
            LightKind3D::Spot => light.direction.normalized(),
            LightKind3D::Point => Vec3::ZERO,
        };
        let outer = if light.kind == LightKind3D::Spot {
            (light.spot_angle_radians.max(0.001) * 0.5).cos()
        } else {
            0.0
        };
        Self {
            kind: light.kind,
            position: light.position,
            direction,
            color: color_channels(light.color),
            intensity: light.intensity.max(0.0),
            range: light.range.max(0.0001),
            outer,
            inner: spot_inner_cosine(light),
            falloff: finite_shadow_value(light.falloff, 2.0, 0.1, 16.0),
            specular_strength: finite_shadow_value(light.specular_strength, 1.0, 0.0, 4.0),
        }
    }
}

fn light_vertex(position: Vec3, normal: Vec3, lights: &[PreparedLight3D]) -> [f32; 3] {
    let normal = normal.normalized();
    let mut illumination = [0.12; 3];

    // A mesh remains readable before the user adds a light, which is especially
    // useful in the editor and for imported-asset inspection.
    if lights.is_empty() {
        return [software_gamma_encode(studio_diffuse(normal)); 3];
    }

    for light in lights {
        let light_color = light.color;
        let (direction_to_light, attenuation) = match light.kind {
            LightKind3D::Directional => (light.direction, 1.0),
            LightKind3D::Point | LightKind3D::Spot => {
                let delta = light.position.sub(position);
                let distance_squared = delta.length_squared();
                let range = light.range;
                let distance = distance_squared.sqrt();
                let normalized_distance = (distance / range).clamp(0.0, 1.0);
                let attenuation =
                    (1.0 - normalized_distance * normalized_distance).powf(light.falloff);
                (delta.normalized(), attenuation)
            }
        };
        let mut contribution = normal.dot(direction_to_light).max(0.0) * attenuation;
        if light.kind == LightKind3D::Spot {
            let from_light = direction_to_light.scale(-1.0);
            let alignment = light.direction.dot(from_light);
            let outer = light.outer;
            let inner = light.inner;
            let spot = if inner <= outer + f32::EPSILON {
                (alignment >= outer) as u8 as f32
            } else {
                ((alignment - outer) / (inner - outer)).clamp(0.0, 1.0)
            };
            contribution *= spot;
        }
        contribution *= light.intensity;
        for channel in 0..3 {
            illumination[channel] += light_color[channel] * contribution;
        }
    }

    illumination
}

fn shade_material(
    illumination: [f32; 3],
    tint: [f32; 4],
    material: Option<&MeshMaterial>,
) -> [f32; 4] {
    let material_color = material.map(|value| value.base_color).unwrap_or([1.0; 4]);
    let emissive = material.map(|value| value.emissive).unwrap_or([0.0; 3]);
    [
        (tint[0] * material_color[0] * (illumination[0] + emissive[0])).clamp(0.0, 1.0),
        (tint[1] * material_color[1] * (illumination[1] + emissive[1])).clamp(0.0, 1.0),
        (tint[2] * material_color[2] * (illumination[2] + emissive[2])).clamp(0.0, 1.0),
        (tint[3] * material_color[3]).clamp(0.0, 1.0),
    ]
}

const SOFTWARE_GAMMA_LUT_SIZE: usize = 4096;

fn software_gamma_decode(value: f32) -> f32 {
    static TABLE: std::sync::OnceLock<[f32; SOFTWARE_GAMMA_LUT_SIZE]> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        std::array::from_fn(|index| (index as f32 / (SOFTWARE_GAMMA_LUT_SIZE - 1) as f32).powf(2.2))
    });
    let index = (value.clamp(0.0, 1.0) * (SOFTWARE_GAMMA_LUT_SIZE - 1) as f32).round() as usize;
    table[index]
}

fn software_gamma_encode(value: f32) -> f32 {
    static TABLE: std::sync::OnceLock<[f32; SOFTWARE_GAMMA_LUT_SIZE]> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        std::array::from_fn(|index| {
            (index as f32 / (SOFTWARE_GAMMA_LUT_SIZE - 1) as f32).powf(1.0 / 2.2)
        })
    });
    let index = (value.clamp(0.0, 1.0) * (SOFTWARE_GAMMA_LUT_SIZE - 1) as f32).round() as usize;
    table[index]
}

/// Blend an sRGB surface color toward the authored fog color in linear light.
/// Alpha is intentionally preserved so fog never turns masked/transparent
/// geometry opaque.
pub(crate) fn apply_fog_srgb(
    mut color: [f32; 4],
    world_position: [f32; 3],
    camera_position: Vec3,
    fog: crate::environment3d::Fog3D,
) -> [f32; 4] {
    let amount = fog.amount(camera_position, Vec3::from_array(world_position));
    if amount <= 0.0 {
        return color;
    }
    let fog_color = fog.color_channels();
    for channel in 0..3 {
        let surface_linear = software_gamma_decode(color[channel]);
        let fog_linear = software_gamma_decode(fog_color[channel]);
        color[channel] =
            software_gamma_encode(surface_linear + (fog_linear - surface_linear) * amount);
    }
    color
}

pub(crate) fn apply_ambient_occlusion_srgb(mut color: [f32; 4], visibility: f32) -> [f32; 4] {
    let visibility = visibility.clamp(0.0, 1.0);
    for channel in 0..3 {
        color[channel] = software_gamma_encode(software_gamma_decode(color[channel]) * visibility);
    }
    color
}

pub(crate) fn apply_ambient_occlusion_to_projected_triangles(
    triangles: &mut [ProjectedTriangle],
    settings: crate::environment3d::AmbientOcclusion3D,
    occluders: &[AmbientOccluder3D],
) {
    if !settings.enabled || occluders.is_empty() {
        return;
    }
    for triangle in triangles {
        for vertex in &mut triangle.vertices {
            let visibility = ambient_occlusion_visibility_3d(
                settings,
                Vec3::from_array(vertex.world_position),
                Vec3::from_array(vertex.world_normal),
                occluders,
            );
            vertex.color = apply_ambient_occlusion_srgb(vertex.color, visibility);
        }
    }
}

pub(crate) fn apply_fog_to_projected_triangles(
    triangles: &mut [ProjectedTriangle],
    camera_position: Vec3,
    fog: crate::environment3d::Fog3D,
) {
    if !fog.enabled {
        return;
    }
    for triangle in triangles {
        for vertex in &mut triangle.vertices {
            vertex.color =
                apply_fog_srgb(vertex.color, vertex.world_position, camera_position, fog);
        }
    }
}

/// Immutable environment snapshot shared by every software-rendered PBR draw
/// in a frame. Keeping images behind `Arc`s avoids copying pixels while also
/// making live image revisions deterministic for the duration of the frame.
#[derive(Clone)]
pub(crate) struct PbrEnvironment {
    source: PbrEnvironmentSource,
    intensity: f32,
    rotation_radians: f32,
    fallback: Option<Box<PbrEnvironment>>,
    blend_weight: f32,
    ambient: Option<[[f32; 3]; 2]>,
}

#[derive(Clone)]
enum PbrEnvironmentSource {
    Equirectangular(Arc<RgbaImage>),
    /// Has its own blurred levels, see `shade_hdr_sky`. The samples that other
    /// sources are lit with leave it out.
    Hdr(Arc<crate::hdri::HdrImage>),
    Cubemap([Arc<RgbaImage>; 6]),
    Hemisphere,
}

impl PbrEnvironment {
    pub(crate) fn new(image: Arc<RgbaImage>, intensity: f32, rotation_degrees: f32) -> Self {
        Self {
            source: PbrEnvironmentSource::Equirectangular(image),
            intensity: if intensity.is_finite() {
                intensity.max(0.0)
            } else {
                1.0
            },
            rotation_radians: if rotation_degrees.is_finite() {
                rotation_degrees.to_radians()
            } else {
                0.0
            },
            fallback: None,
            blend_weight: 1.0,
            ambient: None,
        }
    }

    /// An image that is a panorama of the sky, as light if it has any.
    pub(crate) fn from_panorama(
        image: &crate::assets::ImageHandle,
        intensity: f32,
        rotation_degrees: f32,
    ) -> Result<Self, String> {
        let Some(hdr) = image.hdr() else {
            let snapshot = image.snapshot().map_err(|error| error.to_string())?;
            return Ok(Self::new(
                snapshot.into_parts().2,
                intensity,
                rotation_degrees,
            ));
        };
        let mut environment = Self::new(Arc::default(), intensity, rotation_degrees);
        environment.source = PbrEnvironmentSource::Hdr(hdr);
        Ok(environment)
    }

    pub(crate) fn new_cubemap(
        faces: [Arc<RgbaImage>; 6],
        intensity: f32,
        rotation_degrees: f32,
    ) -> Self {
        let mut environment = Self::new(faces[0].clone(), intensity, rotation_degrees);
        environment.source = PbrEnvironmentSource::Cubemap(faces);
        environment
    }

    pub(crate) fn with_ambient(
        environment: Option<Self>,
        ambient: crate::environment3d::HemisphereLight3D,
    ) -> Option<Self> {
        let Some(ambient) = ambient.linear_colors() else {
            return environment;
        };
        let mut environment = environment.unwrap_or(Self {
            source: PbrEnvironmentSource::Hemisphere,
            intensity: 0.0,
            rotation_radians: 0.0,
            fallback: None,
            blend_weight: 1.0,
            ambient: None,
        });
        environment.ambient = Some(ambient);
        Some(environment)
    }

    /// Blend a local probe over the global environment. The local source stays
    /// primary so a missing global image naturally fades toward black rather
    /// than inventing a synthetic headlight at the probe boundary.
    pub(crate) fn blended(
        mut local: PbrEnvironment,
        fallback: Option<PbrEnvironment>,
        weight: f32,
    ) -> Self {
        local.fallback = fallback.map(Box::new);
        local.blend_weight = if weight.is_finite() {
            weight.clamp(0.0, 1.0)
        } else {
            1.0
        };
        local
    }

    fn sample_image(&self, image: &RgbaImage, uv: [f32; 2]) -> [f32; 3] {
        if image.width() == 0 || image.height() == 0 {
            return [0.0; 3];
        }
        let x = uv[0].clamp(0.0, 1.0) * image.width().saturating_sub(1) as f32;
        let y = uv[1].clamp(0.0, 1.0) * image.height().saturating_sub(1) as f32;
        let x0 = x.floor() as u32;
        let y0 = y.floor() as u32;
        let x1 = (x0 + 1).min(image.width() - 1);
        let y1 = (y0 + 1).min(image.height() - 1);
        let tx = x - x0 as f32;
        let ty = y - y0 as f32;
        let pixels = [
            image.get_pixel(x0, y0).0,
            image.get_pixel(x1, y0).0,
            image.get_pixel(x0, y1).0,
            image.get_pixel(x1, y1).0,
        ];
        std::array::from_fn(|channel| {
            let top = pixels[0][channel] as f32
                + (pixels[1][channel] as f32 - pixels[0][channel] as f32) * tx;
            let bottom = pixels[2][channel] as f32
                + (pixels[3][channel] as f32 - pixels[2][channel] as f32) * tx;
            software_gamma_decode((top + (bottom - top) * ty) / 255.0) * self.intensity
        })
    }

    fn sample_source(&self, input_direction: Vec3) -> [f32; 3] {
        let mut radiance = match &self.source {
            PbrEnvironmentSource::Equirectangular(image) => {
                let direction = input_direction.normalized();
                let (yaw_sin, yaw_cos) = self.rotation_radians.sin_cos();
                let rotated = Vec3::new(
                    direction.x * yaw_cos - direction.z * yaw_sin,
                    direction.y,
                    direction.x * yaw_sin + direction.z * yaw_cos,
                );
                let u = (rotated.z.atan2(rotated.x) / std::f32::consts::TAU + 0.5).rem_euclid(1.0);
                let v = (0.5 - rotated.y.clamp(-1.0, 1.0).asin() / std::f32::consts::PI)
                    .clamp(0.0, 1.0);
                self.sample_image(image, [u, v])
            }
            PbrEnvironmentSource::Cubemap(faces) => {
                let (face, uv) = crate::environment3d::cubemap_face_uv(
                    input_direction,
                    self.rotation_radians.to_degrees(),
                );
                self.sample_image(&faces[face], uv)
            }
            PbrEnvironmentSource::Hdr(_) | PbrEnvironmentSource::Hemisphere => [0.0; 3],
        };
        if let Some([sky, ground]) = self.ambient {
            let t = (input_direction.normalized().y * 0.5 + 0.5).clamp(0.0, 1.0);
            for channel in 0..3 {
                radiance[channel] += ground[channel] + (sky[channel] - ground[channel]) * t;
            }
        }
        radiance
    }

    fn sample(&self, input_direction: Vec3) -> [f32; 3] {
        let local = self.sample_source(input_direction);
        let Some(fallback) = self.fallback.as_deref() else {
            return local;
        };
        let global = fallback.sample(input_direction);
        std::array::from_fn(|channel| {
            global[channel] + (local[channel] - global[channel]) * self.blend_weight
        })
    }

    /// What an HDR sky adds to a surface: the light it scatters and the light
    /// it reflects. Mirrors `hdr_sky_light` in the mesh shader.
    fn shade_hdr_sky(
        &self,
        base: [f32; 4],
        f0: [f32; 3],
        metallic: f32,
        roughness: f32,
        normal: Vec3,
        reflected: Vec3,
        n_dot_v: f32,
    ) -> [f32; 3] {
        let (environment, share) = match self.fallback.as_deref() {
            Some(global) => (global, 1.0 - self.blend_weight),
            None => (self, 1.0),
        };
        let PbrEnvironmentSource::Hdr(image) = &environment.source else {
            return [0.0; 3];
        };
        let (yaw_sin, yaw_cos) = environment.rotation_radians.sin_cos();
        let light = |direction: Vec3, lod: f32| {
            let uv = crate::hdri::direction_uv([
                direction.x * yaw_cos - direction.z * yaw_sin,
                direction.y,
                direction.x * yaw_sin + direction.z * yaw_cos,
            ]);
            image.sample(uv, lod)
        };
        let roughest = image.roughest_level() as f32;
        let scattered = light(normal, roughest + 1.0);
        let mirrored = light(
            reflected,
            crate::hdri::reflection_level(roughest, roughness),
        );
        // How much of the light a rough surface reflects at this angle, fitted
        // by Brian Karis.
        let shadowing = (1.0 - roughness).powi(2).min((-9.28 * n_dot_v).exp2()) * (1.0 - roughness)
            + 0.0425
            - 0.0275 * roughness;
        let scale = -1.04 * shadowing + 1.04 - 0.572 * roughness;
        let offset = 1.04 * shadowing + 0.022 * roughness - 0.04;
        std::array::from_fn(|channel| {
            let reflectance = f0[channel] * scale + offset;
            let diffuse = base[channel] * (1.0 - metallic) * (1.0 - reflectance);
            (scattered[channel] * diffuse + mirrored[channel] * reflectance)
                * environment.intensity
                * share
        })
    }

    /// Whether anything but an HDR sky gives light.
    fn has_sampled_light(&self) -> bool {
        self.fallback.is_some()
            || self.ambient.is_some()
            || !matches!(self.source, PbrEnvironmentSource::Hdr(_))
    }

    fn sample_lobe(&self, direction: Vec3, spread: f32) -> [f32; 3] {
        let direction = direction.normalized();
        let helper = if direction.y.abs() < 0.95 {
            Vec3::new(0.0, 1.0, 0.0)
        } else {
            Vec3::new(1.0, 0.0, 0.0)
        };
        let tangent = helper.cross(direction).normalized();
        let bitangent = direction.cross(tangent);
        let spread = spread.clamp(0.0, 1.0);
        let samples = [
            (self.sample(direction), 4.0),
            (
                self.sample(direction.add(tangent.scale(spread)).normalized()),
                1.0,
            ),
            (
                self.sample(direction.sub(tangent.scale(spread)).normalized()),
                1.0,
            ),
            (
                self.sample(direction.add(bitangent.scale(spread)).normalized()),
                1.0,
            ),
            (
                self.sample(direction.sub(bitangent.scale(spread)).normalized()),
                1.0,
            ),
        ];
        std::array::from_fn(|channel| {
            samples
                .iter()
                .map(|(sample, weight)| sample[channel] * weight)
                .sum::<f32>()
                * 0.125
        })
    }
}

/// The procedural grid's frame for one mesh: world points are turned back
/// by the mesh's rotation about its origin, so the grid runs along a rotated
/// part's faces. Mirrors `v_grid_position` in the native mesh shader.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GridFrame3D {
    unrotate: [[f32; 3]; 3],
    origin: [f32; 3],
}

impl GridFrame3D {
    pub(crate) fn from_model(model: Mat4) -> Self {
        let m = model.values;
        let column = |c: usize| {
            let v = [m[0][c], m[1][c], m[2][c]];
            let length = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1.0e-8);
            v.map(|value| value / length)
        };
        // Rows of the inverse rotation are the model's unit axes.
        Self {
            unrotate: [column(0), column(1), column(2)],
            origin: [m[0][3], m[1][3], m[2][3]],
        }
    }

    pub(crate) fn apply(&self, position: [f32; 3], normal: [f32; 3]) -> ([f32; 3], [f32; 3]) {
        let rotate = |v: [f32; 3]| {
            self.unrotate
                .map(|row| row[0] * v[0] + row[1] * v[1] + row[2] * v[2])
        };
        let local = rotate([
            position[0] - self.origin[0],
            position[1] - self.origin[1],
            position[2] - self.origin[2],
        ]);
        (
            [
                local[0] + self.origin[0],
                local[1] + self.origin[1],
                local[2] + self.origin[2],
            ],
            rotate(normal),
        )
    }
}

/// What shadowed and occluded light fades towards, as linear RGB. Black
/// (the default) is a plain shadow; a colour tints it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct LightingTints3D {
    pub shadow: [f32; 3],
    pub occlusion: [f32; 3],
}

/// Software/Web built-in PBR evaluation. Texture samples are supplied by the
/// rasterizer so all attributes and maps remain perspective-correct per pixel.
#[allow(clippy::too_many_arguments)]
pub(crate) fn shade_pbr_pixel(
    shadow: Option<&SoftwareShadow>,
    surface: SurfaceShader,
    material: &MeshMaterial,
    tint: [f32; 4],
    base_sample: [f32; 4],
    normal_sample: Option<[f32; 3]>,
    metallic_roughness_sample: Option<[f32; 2]>,
    emissive_sample: Option<[f32; 3]>,
    world_position: [f32; 3],
    world_normal: [f32; 3],
    world_tangent: [f32; 3],
    tangent_sign: f32,
    camera_position: Vec3,
    lights: &[PreparedLight3D],
    environment: Option<&PbrEnvironment>,
    ambient_visibility: f32,
) -> Option<[f32; 4]> {
    shade_pbr_pixel_framed(
        shadow,
        surface,
        material,
        tint,
        base_sample,
        normal_sample,
        metallic_roughness_sample,
        emissive_sample,
        world_position,
        world_normal,
        world_tangent,
        tangent_sign,
        camera_position,
        lights,
        environment,
        ambient_visibility,
        None,
        LightingTints3D::default(),
    )
}

/// [`shade_pbr_pixel`] with the mesh's grid frame.
#[allow(clippy::too_many_arguments)]
pub(crate) fn shade_pbr_pixel_framed(
    shadow: Option<&SoftwareShadow>,
    surface: SurfaceShader,
    material: &MeshMaterial,
    tint: [f32; 4],
    base_sample: [f32; 4],
    normal_sample: Option<[f32; 3]>,
    metallic_roughness_sample: Option<[f32; 2]>,
    emissive_sample: Option<[f32; 3]>,
    world_position: [f32; 3],
    world_normal: [f32; 3],
    world_tangent: [f32; 3],
    tangent_sign: f32,
    camera_position: Vec3,
    lights: &[PreparedLight3D],
    environment: Option<&PbrEnvironment>,
    ambient_visibility: f32,
    grid_frame: Option<&GridFrame3D>,
    tints: LightingTints3D,
) -> Option<[f32; 4]> {
    let mut base = [
        software_gamma_decode(base_sample[0]) * material.base_color[0],
        software_gamma_decode(base_sample[1]) * material.base_color[1],
        software_gamma_decode(base_sample[2]) * material.base_color[2],
        base_sample[3] * material.base_color[3] * tint[3],
    ];
    if let Some(grid) = material.grid {
        let to_camera = camera_position.sub(Vec3::from_array(world_position));
        let distance = to_camera.length_squared().sqrt();
        // A surface seen at a grazing angle stretches each pixel along it,
        // which screen-space derivatives capture on the GPU.
        let facing = Vec3::from_array(world_normal)
            .normalized()
            .dot(to_camera.scale(1.0 / distance.max(1.0e-6)))
            .abs()
            .max(0.15);
        let (grid_position, grid_normal) = grid_frame
            .map_or((world_position, world_normal), |frame| {
                frame.apply(world_position, world_normal)
            });
        let factor = world_grid_factor(
            grid,
            grid_position,
            grid_normal,
            software_grid_pixel_footprint(distance) / facing,
        );
        for channel in &mut base[..3] {
            *channel *= factor;
        }
    }
    if material.alpha_mode == crate::mesh::AlphaMode::Mask && base[3] < material.alpha_cutoff {
        return None;
    }

    // Opaque materials ignore texture alpha; cutouts write full coverage after
    // the cutoff test. Renderer tint can still fade either material deliberately.
    if material.alpha_mode != crate::mesh::AlphaMode::Blend {
        base[3] = tint[3];
    }

    if surface == SurfaceShader::Unlit {
        return Some(finish_pbr_color(
            [base[0], base[1], base[2]],
            base[3],
            tint,
            material,
            emissive_sample,
            1.0,
            [0.0; 3],
        ));
    }

    let mut normal = Vec3::from_array(world_normal).normalized();
    if let Some(sample) = normal_sample {
        let world_tangent = Vec3::from_array(world_tangent);
        let mut tangent = world_tangent
            .sub(normal.scale(normal.dot(world_tangent)))
            .normalized();
        if tangent.length_squared() <= f32::EPSILON {
            let axis = if normal.x.abs() < 0.9 {
                Vec3::new(1.0, 0.0, 0.0)
            } else {
                Vec3::new(0.0, 1.0, 0.0)
            };
            tangent = axis.sub(normal.scale(normal.dot(axis))).normalized();
        }
        let mapped = Vec3::new(
            sample[0] * 2.0 - 1.0,
            sample[1] * 2.0 - 1.0,
            sample[2] * 2.0 - 1.0,
        )
        .normalized();
        let bitangent = normal.cross(tangent).scale(tangent_sign.signum());
        normal = tangent
            .scale(mapped.x)
            .add(bitangent.scale(mapped.y))
            .add(normal.scale(mapped.z))
            .normalized();
    }

    let [roughness_map, metallic_map] = metallic_roughness_sample.unwrap_or([1.0, 1.0]);
    let metallic = (material.metallic * metallic_map).clamp(0.0, 1.0);
    let roughness = (material.roughness * roughness_map).clamp(0.045, 1.0);
    let position = Vec3::from_array(world_position);
    let view_direction = camera_position.sub(position).normalized();
    let n_dot_v = normal.dot(view_direction).max(0.0001);
    let f0 = std::array::from_fn::<_, 3, _>(|channel| 0.04 + (base[channel] - 0.04) * metallic);
    if lights.is_empty() && environment.is_none() {
        let diffuse = studio_diffuse(normal);
        let gloss = 1.0 - roughness;
        let mut outgoing = std::array::from_fn(|channel| base[channel] * diffuse);
        if gloss > 0.0 {
            let reflected = normal.scale(2.0 * n_dot_v).sub(view_direction);
            let sky = 0.32 + 0.24 * reflected.y;
            let spot = reflected
                .dot(STUDIO_KEY)
                .max(0.0)
                .powf(4.0 + 96.0 * gloss * gloss);
            let fresnel = (1.0 - n_dot_v).powi(5);
            for channel in 0..3 {
                let specular = f0[channel] + (1.0 - f0[channel]) * fresnel;
                outgoing[channel] = outgoing[channel] * (1.0 - gloss * specular)
                    + gloss * specular * (sky + 2.5 * spot);
            }
        }
        return Some(finish_pbr_color(
            surface.shade(outgoing, base, n_dot_v),
            base[3],
            tint,
            material,
            emissive_sample,
            ambient_visibility,
            tints.occlusion,
        ));
    }

    let mut outgoing = if environment.is_some() {
        [0.0; 3]
    } else {
        std::array::from_fn::<_, 3, _>(|channel| 0.03 * base[channel] * (1.0 - metallic))
    };
    for (index, light) in lights.iter().take(64).enumerate() {
        let light_color = light.color;
        let (light_direction, mut attenuation) = match light.kind {
            LightKind3D::Directional => (light.direction, 1.0),
            LightKind3D::Point | LightKind3D::Spot => {
                let delta = light.position.sub(position);
                let distance_squared = delta.length_squared();
                let range = light.range;
                let distance = distance_squared.sqrt();
                if distance >= range {
                    continue;
                }
                let normalized_distance = (distance / range).clamp(0.0, 1.0);
                (
                    delta.normalized(),
                    (1.0 - normalized_distance * normalized_distance).powf(light.falloff),
                )
            }
        };
        if light.kind == LightKind3D::Spot {
            let alignment = light.direction.dot(light_direction.scale(-1.0));
            let outer = light.outer;
            let inner = light.inner;
            attenuation *= if inner <= outer + f32::EPSILON {
                (alignment >= outer) as u8 as f32
            } else {
                ((alignment - outer) / (inner - outer)).clamp(0.0, 1.0)
            };
        }
        let n_dot_l = normal.dot(light_direction).max(0.0);
        if n_dot_l <= 0.0 || attenuation <= 0.0 {
            continue;
        }
        // Shadowed light fades to the shadow colour, not to nothing.
        let mut lit = [1.0; 3];
        if let Some(map) = shadow {
            let visible = map.visibility(index, position, n_dot_l);
            if visible < 1.0 {
                lit = std::array::from_fn(|channel| {
                    visible + (1.0 - visible) * tints.shadow[channel]
                });
                if lit.iter().all(|value| *value <= 0.0) {
                    continue;
                }
            }
        }
        let half_direction = view_direction.add(light_direction).normalized();
        let n_dot_h = normal.dot(half_direction).max(0.0);
        let h_dot_v = half_direction.dot(view_direction).max(0.0);
        let alpha = roughness * roughness;
        let alpha_squared = alpha * alpha;
        let denominator = n_dot_h * n_dot_h * (alpha_squared - 1.0) + 1.0;
        let distribution =
            alpha_squared / (std::f32::consts::PI * denominator * denominator).max(0.000001);
        let geometry_k = (roughness + 1.0).powi(2) * 0.125;
        let geometry_view = n_dot_v / (n_dot_v * (1.0 - geometry_k) + geometry_k);
        let geometry_light = n_dot_l / (n_dot_l * (1.0 - geometry_k) + geometry_k);
        let fresnel_power = (1.0 - h_dot_v).powi(5);
        for channel in 0..3 {
            let fresnel = f0[channel] + (1.0 - f0[channel]) * fresnel_power;
            let specular = distribution * geometry_view * geometry_light * fresnel
                / (4.0 * n_dot_v * n_dot_l).max(0.0001);
            let diffuse_weight = (1.0 - fresnel) * (1.0 - metallic);
            let radiance = light_color[channel] * light.intensity * attenuation * lit[channel];
            outgoing[channel] += (diffuse_weight * base[channel] / std::f32::consts::PI
                + specular * light.specular_strength)
                * radiance
                * n_dot_l;
        }
    }
    if let Some(environment) = environment {
        let reflection_direction = normal
            .scale(2.0 * view_direction.dot(normal))
            .sub(view_direction)
            .normalized();
        if environment.has_sampled_light() {
            let diffuse_environment = environment.sample_lobe(normal, 0.8);
            let specular_environment =
                environment.sample_lobe(reflection_direction, roughness * roughness);
            let fresnel_power = (1.0 - n_dot_v).powi(5);
            for channel in 0..3 {
                let fresnel = f0[channel] + (1.0 - f0[channel]) * fresnel_power;
                outgoing[channel] +=
                    diffuse_environment[channel] * base[channel] * (1.0 - metallic) * 0.35;
                outgoing[channel] += specular_environment[channel] * fresnel;
            }
        }
        let sky = environment.shade_hdr_sky(
            base,
            f0,
            metallic,
            roughness,
            normal,
            reflection_direction,
            n_dot_v,
        );
        for channel in 0..3 {
            outgoing[channel] += sky[channel];
        }
    }
    Some(finish_pbr_color(
        surface.shade(outgoing, base, n_dot_v),
        base[3],
        tint,
        material,
        emissive_sample,
        ambient_visibility,
        tints.occlusion,
    ))
}

fn finish_pbr_color(
    mut outgoing: [f32; 3],
    alpha: f32,
    tint: [f32; 4],
    material: &MeshMaterial,
    emissive_sample: Option<[f32; 3]>,
    ambient_visibility: f32,
    occlusion_tint: [f32; 3],
) -> [f32; 4] {
    let ambient_visibility = ambient_visibility.clamp(0.0, 1.0);
    for (channel, value) in outgoing.iter_mut().enumerate() {
        *value *= ambient_visibility + (1.0 - ambient_visibility) * occlusion_tint[channel];
    }
    let emissive_sample = emissive_sample.unwrap_or([1.0; 3]);
    for channel in 0..3 {
        outgoing[channel] +=
            material.emissive[channel] * software_gamma_decode(emissive_sample[channel]);
    }
    [
        software_gamma_encode(outgoing[0] * tint[0]),
        software_gamma_encode(outgoing[1] * tint[1]),
        software_gamma_encode(outgoing[2] * tint[2]),
        alpha.clamp(0.0, 1.0),
    ]
}

const MAX_CLIPPED_VERTICES: usize = 12;

#[derive(Clone, Copy, Debug)]
struct ClipVertex {
    clip_position: [f32; 4],
    uv: [f32; 2],
    color: [f32; 4],
    world_position: [f32; 3],
    world_normal: [f32; 3],
    world_tangent: [f32; 3],
    tangent_sign: f32,
}

impl ClipVertex {
    const ZERO: Self = Self {
        clip_position: [0.0; 4],
        uv: [0.0; 2],
        color: [0.0; 4],
        world_position: [0.0; 3],
        world_normal: [0.0; 3],
        world_tangent: [0.0; 3],
        tangent_sign: 1.0,
    };

    fn interpolate(self, other: Self, amount: f32) -> Self {
        let amount = amount.clamp(0.0, 1.0);
        let mut result = Self::ZERO;
        for (channel, value) in result.clip_position.iter_mut().enumerate() {
            *value = self.clip_position[channel]
                + (other.clip_position[channel] - self.clip_position[channel]) * amount;
        }
        for (channel, value) in result.uv.iter_mut().enumerate() {
            *value = self.uv[channel] + (other.uv[channel] - self.uv[channel]) * amount;
        }
        for (channel, value) in result.color.iter_mut().enumerate() {
            *value = self.color[channel] + (other.color[channel] - self.color[channel]) * amount;
        }
        for (channel, value) in result.world_position.iter_mut().enumerate() {
            *value = self.world_position[channel]
                + (other.world_position[channel] - self.world_position[channel]) * amount;
            result.world_normal[channel] = self.world_normal[channel]
                + (other.world_normal[channel] - self.world_normal[channel]) * amount;
            result.world_tangent[channel] = self.world_tangent[channel]
                + (other.world_tangent[channel] - self.world_tangent[channel]) * amount;
        }
        result.tangent_sign = self.tangent_sign + (other.tangent_sign - self.tangent_sign) * amount;
        result
    }
}

fn clip_w(position: [f32; 4]) -> f32 {
    position[3] - CLIP_EPSILON
}

fn clip_left(position: [f32; 4]) -> f32 {
    position[0] + position[3]
}

fn clip_right(position: [f32; 4]) -> f32 {
    position[3] - position[0]
}

fn clip_bottom(position: [f32; 4]) -> f32 {
    position[1] + position[3]
}

fn clip_top(position: [f32; 4]) -> f32 {
    position[3] - position[1]
}

fn clip_near(position: [f32; 4]) -> f32 {
    position[2]
}

fn clip_far(position: [f32; 4]) -> f32 {
    position[3] - position[2]
}

const CLIP_PLANES: [fn([f32; 4]) -> f32; 7] = [
    clip_w,
    clip_left,
    clip_right,
    clip_bottom,
    clip_top,
    clip_near,
    clip_far,
];

fn clip_outcode(position: [f32; 4]) -> u8 {
    let mut outcode = 0;
    if clip_w(position) < 0.0 {
        outcode |= 1 << 0;
    }
    if clip_left(position) < 0.0 {
        outcode |= 1 << 1;
    }
    if clip_right(position) < 0.0 {
        outcode |= 1 << 2;
    }
    if clip_bottom(position) < 0.0 {
        outcode |= 1 << 3;
    }
    if clip_top(position) < 0.0 {
        outcode |= 1 << 4;
    }
    if clip_near(position) < 0.0 {
        outcode |= 1 << 5;
    }
    if clip_far(position) < 0.0 {
        outcode |= 1 << 6;
    }
    outcode
}

/// Clip a convex polygon against one homogeneous frustum plane without heap
/// allocation. A triangle can gain at most one vertex for each of the seven
/// planes, so the fixed scratch capacity is conservative.
fn clip_polygon_against_plane(
    input: &[ClipVertex; MAX_CLIPPED_VERTICES],
    input_len: usize,
    output: &mut [ClipVertex; MAX_CLIPPED_VERTICES],
    plane: fn([f32; 4]) -> f32,
) -> usize {
    if input_len == 0 {
        return 0;
    }

    let mut output_len = 0;
    let mut previous = input[input_len - 1];
    let mut previous_distance = plane(previous.clip_position);
    let mut previous_inside = previous_distance >= 0.0;
    for current in input.iter().take(input_len).copied() {
        let current_distance = plane(current.clip_position);
        let current_inside = current_distance >= 0.0;
        if current_inside != previous_inside {
            let denominator = previous_distance - current_distance;
            let amount = if denominator.abs() <= f32::EPSILON {
                0.0
            } else {
                previous_distance / denominator
            };
            debug_assert!(output_len < MAX_CLIPPED_VERTICES);
            output[output_len] = previous.interpolate(current, amount);
            output_len += 1;
        }
        if current_inside {
            debug_assert!(output_len < MAX_CLIPPED_VERTICES);
            output[output_len] = current;
            output_len += 1;
        }
        previous = current;
        previous_distance = current_distance;
        previous_inside = current_inside;
    }
    output_len
}

fn push_ready_triangle(
    projected: [ProjectedVertex; 3],
    double_sided: bool,
    material: Option<usize>,
    base_color: [f32; 4],
    output: &mut Vec<ProjectedTriangle>,
) {
    let signed_area = (projected[1].ndc[0] - projected[0].ndc[0])
        * (projected[2].ndc[1] - projected[0].ndc[1])
        - (projected[1].ndc[1] - projected[0].ndc[1]) * (projected[2].ndc[0] - projected[0].ndc[0]);
    if !double_sided && signed_area <= 0.0 {
        return;
    }
    output.push(ProjectedTriangle {
        vertices: projected,
        depth: (projected[0].ndc[2] + projected[1].ndc[2] + projected[2].ndc[2]) / 3.0,
        material,
        base_color,
    });
}

fn push_projected_triangle(
    clipped: [ClipVertex; 3],
    double_sided: bool,
    material: Option<usize>,
    base_color: [f32; 4],
    output: &mut Vec<ProjectedTriangle>,
) {
    let projected = clipped.map(|vertex| {
        let inverse_w = vertex.clip_position[3].recip();
        ProjectedVertex {
            clip_position: vertex.clip_position,
            ndc: [
                vertex.clip_position[0] * inverse_w,
                vertex.clip_position[1] * inverse_w,
                vertex.clip_position[2] * inverse_w,
            ],
            uv: vertex.uv,
            color: vertex.color,
            world_position: vertex.world_position,
            world_normal: vertex.world_normal,
            world_tangent: vertex.world_tangent,
            tangent_sign: vertex.tangent_sign,
        }
    });
    push_ready_triangle(projected, double_sided, material, base_color, output);
}

fn push_clipped_triangle(
    original: [ClipVertex; 3],
    double_sided: bool,
    material: Option<usize>,
    base_color: [f32; 4],
    output: &mut Vec<ProjectedTriangle>,
) {
    if original
        .iter()
        .any(|vertex| !vertex.clip_position.iter().all(|value| value.is_finite()))
    {
        return;
    }
    let outcodes = original.map(|vertex| clip_outcode(vertex.clip_position));
    let any_outcode = outcodes[0] | outcodes[1] | outcodes[2];
    if outcodes[0] & outcodes[1] & outcodes[2] != 0 {
        return;
    }
    if any_outcode == 0 {
        push_projected_triangle(original, double_sided, material, base_color, output);
        return;
    }

    let mut polygon_a = [ClipVertex::ZERO; MAX_CLIPPED_VERTICES];
    let mut polygon_b = [ClipVertex::ZERO; MAX_CLIPPED_VERTICES];
    polygon_a[..3].copy_from_slice(&original);
    let mut polygon_len = 3;
    for (plane_index, plane) in CLIP_PLANES.iter().copied().enumerate() {
        if any_outcode & (1 << plane_index) == 0 {
            continue;
        }
        polygon_len = clip_polygon_against_plane(&polygon_a, polygon_len, &mut polygon_b, plane);
        if polygon_len < 3 {
            return;
        }
        std::mem::swap(&mut polygon_a, &mut polygon_b);
    }
    for fan_index in 1..polygon_len.saturating_sub(1) {
        push_projected_triangle(
            [polygon_a[0], polygon_a[fan_index], polygon_a[fan_index + 1]],
            double_sided,
            material,
            base_color,
            output,
        );
    }
}

/// The camera-facing square of one particle: its centre, and the halves of its
/// sides that point right and up on screen.
struct ParticleSquare {
    center: Vec3,
    right: Vec3,
    up: Vec3,
}

impl ParticleSquare {
    fn corner(&self, right: f32, up: f32) -> Vec3 {
        Vec3::new(
            self.center.x + self.right.x * right + self.up.x * up,
            self.center.y + self.right.y * right + self.up.y * up,
            self.center.z + self.right.z * right + self.up.z * up,
        )
    }
}

/// How far right and up each corner of a particle is, and its texture place.
const PARTICLE_CORNERS: [([f32; 2], [f32; 2]); 4] = [
    ([-1.0, 1.0], [0.0, 0.0]),
    ([-1.0, -1.0], [0.0, 1.0]),
    ([1.0, -1.0], [1.0, 1.0]),
    ([1.0, 1.0], [1.0, 0.0]),
];

/// The particles of an emitter as a camera sees them.
#[cfg_attr(not(feature = "vulkan"), allow(dead_code))]
pub(crate) struct ParticleView {
    particles: Vec<crate::particles3d::RenderParticle3D>,
    right: Vec3,
    up: Vec3,
    view_projection: Mat4,
    camera_position: Vec3,
}

/// A corner of a particle in clip space. The corners come in the order of
/// [`PARTICLE_CORNERS`].
#[cfg(feature = "vulkan")]
#[derive(Clone, Copy)]
pub(crate) struct ParticleCorner {
    pub clip_position: [f32; 4],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

impl ParticleView {
    pub(crate) fn new(
        command: &crate::particles3d::ParticleSystem3DCommand,
    ) -> Result<Self, String> {
        let camera_rotation = Mat4::rotation_euler_degrees(command.camera_euler);
        let mut particles = command.emitter.render_particles()?;
        particles.retain(|particle| {
            particle.size > 0.0 && particle.size.is_finite() && particle.color.a != 0
        });
        Ok(Self {
            particles,
            right: camera_rotation.transform_direction(Vec3::new(1.0, 0.0, 0.0)),
            up: camera_rotation.transform_direction(Vec3::new(0.0, 1.0, 0.0)),
            view_projection: command.view_projection,
            camera_position: command.camera_position,
        })
    }

    #[inline]
    fn square(&self, particle: &crate::particles3d::RenderParticle3D) -> ParticleSquare {
        let (sin, cos) = match particle.rotation_degrees {
            0.0 => (0.0, 1.0),
            degrees => degrees.to_radians().sin_cos(),
        };
        let half = particle.size * 0.5;
        let (right, up) = (self.right, self.up);
        ParticleSquare {
            center: particle.position,
            right: Vec3::new(
                (right.x * cos + up.x * sin) * half,
                (right.y * cos + up.y * sin) * half,
                (right.z * cos + up.z * sin) * half,
            ),
            up: Vec3::new(
                (-right.x * sin + up.x * cos) * half,
                (-right.y * sin + up.y * cos) * half,
                (-right.z * sin + up.z * cos) * half,
            ),
        }
    }

    /// The depth of each particle, or `None` if it can't be on screen.
    #[cfg(feature = "vulkan")]
    pub(crate) fn depths(&self) -> impl Iterator<Item = Option<f32>> {
        let [x, y, z, w] = self.view_projection.values;
        // Clip space is inside all of these.
        let planes = [
            std::array::from_fn(|i| w[i] + x[i]),
            std::array::from_fn(|i| w[i] - x[i]),
            std::array::from_fn(|i| w[i] + y[i]),
            std::array::from_fn(|i| w[i] - y[i]),
            z,
            std::array::from_fn(|i| w[i] - z[i]),
        ]
        .map(|plane: [f32; 4]| {
            // How far inside a corner may be when the centre is outside: the
            // half diagonal of the square, and room for rounding.
            let length = (plane[0] * plane[0] + plane[1] * plane[1] + plane[2] * plane[2]).sqrt();
            (plane, length * std::f32::consts::FRAC_1_SQRT_2 * 1.001)
        });
        self.particles.iter().map(move |particle| {
            let Vec3 {
                x: px,
                y: py,
                z: pz,
            } = particle.position;
            let dot = |row: &[f32; 4]| row[0] * px + row[1] * py + row[2] * pz + row[3];
            for (plane, reach) in &planes {
                if dot(plane) < -reach * particle.size - CLIP_EPSILON {
                    return None;
                }
            }
            Some(dot(&z) / dot(&w)).filter(|depth| depth.is_finite())
        })
    }

    #[cfg(feature = "vulkan")]
    pub(crate) fn corners(
        &self,
        index: usize,
        fog: Option<crate::environment3d::Fog3D>,
    ) -> [ParticleCorner; 4] {
        let particle = &self.particles[index];
        let square = self.square(particle);
        let rows = &self.view_projection.values;
        let mut center = [0.0; 4];
        let mut right = [0.0; 4];
        let mut up = [0.0; 4];
        for axis in 0..4 {
            let row = &rows[axis];
            let dot = |vector: Vec3| row[0] * vector.x + row[1] * vector.y + row[2] * vector.z;
            center[axis] = dot(square.center) + row[3];
            right[axis] = dot(square.right);
            up[axis] = dot(square.up);
        }
        let color = color_channels(particle.color);
        let mut corners = [ParticleCorner {
            clip_position: center,
            uv: [0.0; 2],
            color,
        }; 4];
        for (corner, ([across, along], uv)) in corners.iter_mut().zip(PARTICLE_CORNERS) {
            for axis in 0..4 {
                corner.clip_position[axis] += right[axis] * across + up[axis] * along;
            }
            corner.uv = uv;
            if let Some(fog) = fog.filter(|fog| fog.enabled) {
                let place = square.corner(across, along);
                corner.color = apply_fog_srgb(
                    color,
                    [place.x, place.y, place.z],
                    self.camera_position,
                    fog,
                );
            }
        }
        corners
    }
}

/// Expand a fixed-capacity emitter into camera-facing quads. All particles in
/// one component share the same texture and view-projection, so backends can
/// upload/draw the resulting vertices as one batch.
pub(crate) fn project_particles(
    command: &crate::particles3d::ParticleSystem3DCommand,
) -> Result<Vec<ProjectedTriangle>, String> {
    let view = ParticleView::new(command)?;
    let mut output = Vec::with_capacity(view.particles.len().saturating_mul(2));
    for particle in &view.particles {
        let square = view.square(particle);
        let color = color_channels(particle.color);
        let vertices = PARTICLE_CORNERS.map(|([right, up], uv)| {
            let place = square.corner(right, up);
            ClipVertex {
                clip_position: command
                    .view_projection
                    .transform_vec4([place.x, place.y, place.z, 1.0]),
                uv,
                color,
                world_position: [place.x, place.y, place.z],
                ..ClipVertex::ZERO
            }
        });
        push_clipped_triangle(
            [vertices[0], vertices[1], vertices[2]],
            true,
            None,
            [1.0; 4],
            &mut output,
        );
        push_clipped_triangle(
            [vertices[0], vertices[2], vertices[3]],
            true,
            None,
            [1.0; 4],
            &mut output,
        );
    }
    output.sort_by(|left, right| right.depth.total_cmp(&left.depth));
    Ok(output)
}

/// Conservatively reject an entire mesh before transforming or lighting its
/// vertices. Testing the eight cached AABB corners in homogeneous space works
/// for both perspective and orthographic cameras and does not reject meshes
/// that cross a frustum plane.
fn bounds_outside_clip(bounds: MeshBounds, model_view_projection: Mat4) -> bool {
    // The corner furthest inside each clip plane decides, and centre and half
    // size give its distance directly. Anything not finite compares as inside.
    let [x, y, z, w] = model_view_projection.values;
    let center: [f32; 3] = std::array::from_fn(|axis| (bounds.min[axis] + bounds.max[axis]) * 0.5);
    let half: [f32; 3] = std::array::from_fn(|axis| (bounds.max[axis] - bounds.min[axis]) * 0.5);
    let furthest = |plane: [f32; 4]| {
        plane[0] * center[0]
            + plane[1] * center[1]
            + plane[2] * center[2]
            + plane[3]
            + plane[0].abs() * half[0]
            + plane[1].abs() * half[1]
            + plane[2].abs() * half[2]
    };
    let add = |row: [f32; 4]| std::array::from_fn(|index| w[index] + row[index]);
    let subtract = |row: [f32; 4]| std::array::from_fn(|index| w[index] - row[index]);
    [add(x), subtract(x), add(y), subtract(y), z, subtract(z)]
        .into_iter()
        .any(|plane| furthest(plane) < -CLIP_EPSILON)
}

/// The corner-by-corner definition [`bounds_outside_clip`] must agree with.
#[cfg(test)]
fn corners_outside_clip(bounds: MeshBounds, model_view_projection: Mat4) -> bool {
    let mut outside = 0b11_1111;
    for x in [bounds.min[0], bounds.max[0]] {
        for y in [bounds.min[1], bounds.max[1]] {
            for z in [bounds.min[2], bounds.max[2]] {
                let clip = model_view_projection.transform_vec4([x, y, z, 1.0]);
                if !clip.iter().all(|value| value.is_finite()) {
                    return false;
                }
                outside &= ((clip_left(clip) < -CLIP_EPSILON) as u8)
                    | (((clip_right(clip) < -CLIP_EPSILON) as u8) << 1)
                    | (((clip_bottom(clip) < -CLIP_EPSILON) as u8) << 2)
                    | (((clip_top(clip) < -CLIP_EPSILON) as u8) << 3)
                    | (((clip_near(clip) < -CLIP_EPSILON) as u8) << 4)
                    | (((clip_far(clip) < -CLIP_EPSILON) as u8) << 5);
                if outside == 0 {
                    return false;
                }
            }
        }
    }
    true
}

/// Conservative visibility query for GPU-native paths. It only rejects a mesh
/// when every bounds corner lies outside the same clip plane.
#[cfg(feature = "vulkan")]
pub(crate) fn bounds_visible(bounds: MeshBounds, model_view_projection: Mat4) -> bool {
    !bounds_outside_clip(bounds, model_view_projection)
}

#[derive(Clone, Copy, Debug)]
struct PreparedVertex {
    clip_position: [f32; 4],
    ndc: [f32; 3],
    uv: [f32; 2],
    illumination: [f32; 3],
    world_position: [f32; 3],
    world_normal: [f32; 3],
    world_tangent: [f32; 3],
    tangent_sign: f32,
    finite: bool,
    outcode: u8,
}

/// Transform, light, cull, and project a mesh for any rendering backend.
pub(crate) fn project_mesh(
    command: &Mesh3DCommand,
    lights: &[Light3D],
) -> Result<Vec<ProjectedTriangle>, String> {
    let snapshot = command.mesh.snapshot().map_err(|error| error.to_string())?;
    let mesh = snapshot.mesh;
    let model_view_projection = command.view_projection.mul(command.model);
    if bounds_outside_clip(mesh.bounds, model_view_projection) {
        return Ok(Vec::new());
    }
    let tint = color_channels(command.tint);
    let material_overrides = command.material_override_snapshots()?;
    let mut output = Vec::with_capacity(mesh.indices.len() / 3);

    // Imported meshes heavily share indexed vertices. Prepare every unique
    // vertex once per entity instead of repeating transforms and every light
    // evaluation for each triangle corner.
    let normal_matrix = NormalMatrix::from_model(command.model);
    let lights: Vec<_> = lights.iter().map(PreparedLight3D::prepare).collect();
    let mut prepared = Vec::with_capacity(mesh.vertices.len());
    for vertex in &mesh.vertices {
        let local_position = Vec3::from_array(vertex.position);
        let world_position = command.model.transform_point(local_position);
        let world_normal = normal_matrix.transform(Vec3::from_array(vertex.normal));
        let world_tangent = normal_matrix.transform(Vec3::new(
            vertex.tangent[0],
            vertex.tangent[1],
            vertex.tangent[2],
        ));
        let clip_position = model_view_projection.transform_vec4([
            local_position.x,
            local_position.y,
            local_position.z,
            1.0,
        ]);
        let finite = clip_position.iter().all(|value| value.is_finite());
        let outcode = if finite {
            clip_outcode(clip_position)
        } else {
            u8::MAX
        };
        let ndc = if outcode == 0 {
            let inverse_w = clip_position[3].recip();
            [
                clip_position[0] * inverse_w,
                clip_position[1] * inverse_w,
                clip_position[2] * inverse_w,
            ]
        } else {
            [0.0; 3]
        };
        prepared.push(PreparedVertex {
            clip_position,
            ndc,
            uv: vertex.uv,
            illumination: light_vertex(world_position, world_normal, &lights),
            world_position: [world_position.x, world_position.y, world_position.z],
            world_normal: [world_normal.x, world_normal.y, world_normal.z],
            world_tangent: [world_tangent.x, world_tangent.y, world_tangent.z],
            tangent_sign: vertex.tangent[3],
            finite,
            outcode,
        });
    }

    for submesh in &mesh.submeshes {
        let first = submesh.first_index as usize;
        let end = first.saturating_add(submesh.index_count as usize);
        let Some(indices) = mesh.indices.get(first..end) else {
            return Err("mesh submesh range changed after validation".to_string());
        };
        // Resolve a submesh's material once. Per-vertex lighting above is
        // material-independent, so shared vertices never repeat light work.
        let material_slot = submesh.material.or_else(|| {
            material_overrides
                .first()
                .and_then(Option::as_ref)
                .map(|_| 0)
        });
        let material = material_slot.and_then(|material_index| {
            material_overrides
                .get(material_index)
                .and_then(Option::as_ref)
                .map(|snapshot| snapshot.material.as_ref())
                .or_else(|| mesh.materials.get(material_index))
        });
        let double_sided =
            command.double_sided || material.map(|value| value.double_sided).unwrap_or(false);

        let material_color = material.map_or([1.0; 4], |value| value.base_color);
        let base_color = std::array::from_fn(|i| (tint[i] * material_color[i]).clamp(0.0, 1.0));

        for triangle in indices.chunks_exact(3) {
            let fetch = |index: u32| {
                prepared
                    .get(index as usize)
                    .ok_or_else(|| format!("mesh triangle references missing vertex {index}"))
            };
            let vertices = [
                fetch(triangle[0])?,
                fetch(triangle[1])?,
                fetch(triangle[2])?,
            ];
            let [a, b, c] = vertices;
            let any_outcode = a.outcode | b.outcode | c.outcode;
            if any_outcode == 0 {
                // The common case needs neither a clipping polygon nor a
                // second copy of each corner's world-space attributes.
                let project = |vertex: &PreparedVertex| ProjectedVertex {
                    clip_position: vertex.clip_position,
                    ndc: vertex.ndc,
                    uv: vertex.uv,
                    color: shade_material(vertex.illumination, tint, material),
                    world_position: vertex.world_position,
                    world_normal: vertex.world_normal,
                    world_tangent: vertex.world_tangent,
                    tangent_sign: vertex.tangent_sign,
                };
                push_ready_triangle(
                    [project(a), project(b), project(c)],
                    double_sided,
                    material_slot,
                    base_color,
                    &mut output,
                );
                continue;
            }
            if a.outcode & b.outcode & c.outcode != 0 || !a.finite || !b.finite || !c.finite {
                continue;
            }
            let original = vertices.map(|vertex| ClipVertex {
                clip_position: vertex.clip_position,
                uv: vertex.uv,
                color: shade_material(vertex.illumination, tint, material),
                world_position: vertex.world_position,
                world_normal: vertex.world_normal,
                world_tangent: vertex.world_tangent,
                tangent_sign: vertex.tangent_sign,
            });

            let mut polygon_a = [ClipVertex::ZERO; MAX_CLIPPED_VERTICES];
            let mut polygon_b = [ClipVertex::ZERO; MAX_CLIPPED_VERTICES];
            polygon_a[..3].copy_from_slice(&original);
            let mut polygon_len = 3;
            for (plane_index, plane) in CLIP_PLANES.iter().copied().enumerate() {
                if any_outcode & (1 << plane_index) == 0 {
                    continue;
                }
                polygon_len =
                    clip_polygon_against_plane(&polygon_a, polygon_len, &mut polygon_b, plane);
                if polygon_len < 3 {
                    break;
                }
                std::mem::swap(&mut polygon_a, &mut polygon_b);
            }

            for fan_index in 1..polygon_len.saturating_sub(1) {
                push_projected_triangle(
                    [polygon_a[0], polygon_a[fan_index], polygon_a[fan_index + 1]],
                    double_sided,
                    material_slot,
                    base_color,
                    &mut output,
                );
            }
        }
    }

    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn culling_by_centre_and_half_size_matches_testing_every_corner() {
        let mut random = 3u32;
        let mut next = |low: f32, high: f32| {
            random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            low + (random >> 8) as f32 / (1 << 24) as f32 * (high - low)
        };
        let camera = Camera3D {
            position: Vec3::new(2.0, 3.0, 8.0),
            ..Camera3D::default()
        };
        let mut culled = 0;
        for _ in 0..4000 {
            let model = Mat4::trs(
                Vec3::new(next(-60.0, 60.0), next(-60.0, 60.0), next(-60.0, 60.0)),
                Vec3::new(next(0.0, 360.0), next(0.0, 360.0), next(0.0, 360.0)),
                Vec3::new(next(-3.0, 3.0), next(0.0, 9.0), next(0.1, 9.0)),
            );
            let bounds = MeshBounds {
                min: [-0.5, -1.0, -0.25],
                max: [0.5, 0.0, 2.0],
                ..MeshBounds::default()
            };
            let matrix = camera.view_projection(1.6).mul(model);
            let outside = bounds_outside_clip(bounds, matrix);
            assert_eq!(outside, corners_outside_clip(bounds, matrix));
            culled += usize::from(outside);
        }
        assert!(
            (500..3500).contains(&culled),
            "both outcomes must be covered: {culled}"
        );
        let mut broken = Mat4::identity();
        broken.values[0][0] = f32::NAN;
        assert!(!bounds_outside_clip(MeshBounds::default(), broken));
    }

    #[test]
    fn matrix_product_combines_rows_with_columns() {
        let numbered = |start: f32| Mat4 {
            values: std::array::from_fn(|row| {
                std::array::from_fn(|column| start + (row * 4 + column) as f32)
            }),
        };
        let (a, b) = (numbered(1.0), numbered(-7.0));
        let product = a.mul(b);
        for row in 0..4 {
            for column in 0..4 {
                let expected: f32 = (0..4)
                    .map(|index| a.values[row][index] * b.values[index][column])
                    .sum();
                assert_eq!(product.values[row][column], expected);
            }
        }
    }
    use crate::mesh::{MaterialHandle, MeshData, MeshMaterial, Submesh, Vertex};
    use image::{Rgba, RgbaImage};

    fn triangle_mesh() -> MeshHandle {
        let vertices = vec![
            Vertex::from_position([-0.5, -0.5, 0.0]),
            Vertex::from_position([0.5, -0.5, 0.0]),
            Vertex::from_position([0.0, 0.5, 0.0]),
        ];
        let mesh = MeshData::new(
            "triangle",
            vertices,
            vec![0, 1, 2],
            vec![Submesh {
                name: "triangle".into(),
                first_index: 0,
                index_count: 3,
                material: None,
            }],
            Vec::new(),
            true,
        )
        .expect("triangle mesh");
        MeshHandle::new(mesh).expect("mesh handle")
    }

    #[test]
    fn camera_screen_world_round_trip_perspective_and_orthographic() {
        for projection in [Projection3D::Perspective, Projection3D::Orthographic] {
            let camera = Camera3D {
                projection,
                position: Vec3::new(4.0, 2.0, 8.0),
                euler: Vec3::new(15.0, 30.0, 5.0),
                ..Default::default()
            };
            let point = Vec3::new(220.0, 150.0, 5.0);
            let world = camera.screen_to_world(point, 800.0, 600.0);
            let (screen, visible) = camera.world_to_screen(world, 800.0, 600.0).unwrap();
            assert!(visible);
            assert!(screen.sub(point).length_squared() < 0.001, "{screen:?}");
        }
    }

    #[test]
    fn euler_trs_transforms_points_in_authored_axes() {
        let model = Mat4::trs(
            Vec3::new(2.0, 3.0, 4.0),
            Vec3::new(0.0, 0.0, 90.0),
            Vec3::new(2.0, 1.0, 1.0),
        );
        let point = model.transform_point(Vec3::new(1.0, 0.0, 0.0));
        assert!((point.x - 2.0).abs() < 0.0001);
        assert!((point.y - 5.0).abs() < 0.0001);
        assert!((point.z - 4.0).abs() < 0.0001);
    }

    #[test]
    fn perspective_maps_near_and_far_planes_to_zero_and_one() {
        let projection = Mat4::perspective(60.0, 16.0 / 9.0, 0.1, 100.0);
        for (z, expected) in [(-0.1, 0.0), (-100.0, 1.0)] {
            let clip = projection.transform_vec4([0.0, 0.0, z, 1.0]);
            let depth = clip[2] / clip[3];
            assert!((depth - expected).abs() < 0.0001, "depth={depth}");
        }
    }

    #[test]
    fn shared_fog_blends_in_linear_light_and_preserves_alpha() {
        let fog = crate::environment3d::Fog3D {
            enabled: true,
            color: Color::rgba(255, 0, 0, 255),
            start_distance: 0.0,
            end_distance: 10.0,
            ..crate::environment3d::Fog3D::default()
        };
        let color = apply_fog_srgb([0.0, 0.0, 1.0, 0.35], [0.0, 0.0, -10.0], Vec3::ZERO, fog);
        assert!(color[0] > 0.999);
        assert!(color[1] < 0.001);
        assert!(color[2] < 0.001);
        assert!((color[3] - 0.35).abs() < 0.0001);
    }

    #[test]
    fn ambient_occlusion_is_world_space_directional_bounded_and_self_excluding() {
        let settings = crate::environment3d::AmbientOcclusion3D {
            enabled: true,
            radius: 3.0,
            intensity: 0.75,
            bias: 0.01,
            ..Default::default()
        };
        let receiver = AmbientOccluder3D {
            source_index: 7,
            min: Vec3::new(-1.0, -0.1, -1.0),
            max: Vec3::new(1.0, 0.1, 1.0),
            center: Vec3::ZERO,
            ..Default::default()
        };
        let nearby = AmbientOccluder3D {
            source_index: 8,
            min: Vec3::new(-0.5, 0.1, -0.5),
            max: Vec3::new(0.5, 1.1, 0.5),
            center: Vec3::new(0.0, 0.6, 0.0),
            ..Default::default()
        };
        let far = AmbientOccluder3D {
            source_index: 9,
            min: Vec3::new(20.0, 20.0, 20.0),
            max: Vec3::new(21.0, 21.0, 21.0),
            center: Vec3::new(20.5, 20.5, 20.5),
            ..Default::default()
        };
        let selected =
            select_ambient_occluders_3d(7, receiver, &[receiver, far, nearby], settings.radius);
        assert_eq!(
            selected.len(),
            1,
            "neither the receiver nor what is out of reach"
        );
        assert_eq!(selected[0].source_index, 8);
        let upward = ambient_occlusion_visibility_3d(
            settings,
            Vec3::new(0.0, 0.1, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            &selected,
        );
        let downward = ambient_occlusion_visibility_3d(
            settings,
            Vec3::new(0.0, 0.1, 0.0),
            Vec3::new(0.0, -1.0, 0.0),
            &selected,
        );
        assert!(
            upward < 0.5,
            "nearby upper occluder should darken: {upward}"
        );
        assert_eq!(downward, 1.0);
        let floor = |x| {
            ambient_occlusion_visibility_3d(
                settings,
                Vec3::new(x, 0.1, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
                &selected,
            )
        };
        assert!(floor(0.6) < floor(1.2) && floor(1.2) < 1.0);
        assert_eq!(floor(4.0), 1.0);
        assert!(upward >= 1.0 - settings.intensity);
    }

    #[test]
    fn world_grid_darkens_cell_edges_and_fades_with_distance() {
        let grid = crate::mesh::MaterialGrid::default();
        let up = [0.0, 1.0, 0.0];
        let near = software_grid_pixel_footprint(2.0);
        let centre = world_grid_factor(grid, [0.5, 0.0, 0.5], up, near);
        let minor = world_grid_factor(grid, [1.0, 0.0, 0.5], up, near);
        let major = world_grid_factor(grid, [4.0, 0.0, 0.5], up, near);
        assert_eq!(centre, 1.0, "cell interiors keep the base colour");
        assert!(minor < 0.8 && major < minor, "minor {minor} major {major}");
        // Floors use X/Z, walls facing +X use Y/Z: a line at y = 1 shows on
        // the wall but not on the floor.
        assert_eq!(world_grid_factor(grid, [0.5, 1.0, 0.5], up, near), 1.0);
        assert!(world_grid_factor(grid, [0.0, 1.0, 0.5], [1.0, 0.0, 0.0], near) < 0.8);
        // Far away, cells are smaller than a few pixels and the grid fades out.
        let far = world_grid_factor(
            grid,
            [1.0, 0.0, 0.5],
            up,
            software_grid_pixel_footprint(500.0),
        );
        assert!(far > 0.99, "distant lines must fade: {far}");
        let disabled = crate::mesh::MaterialGrid {
            cell_size: 1.0,
            line_strength: 0.0,
        };
        assert_eq!(world_grid_factor(disabled, [1.0, 0.0, 0.5], up, near), 1.0);
    }

    #[test]
    fn walls_standing_on_a_floor_shade_towards_it() {
        let settings = crate::environment3d::AmbientOcclusion3D {
            enabled: true,
            radius: 2.0,
            intensity: 0.9,
            bias: 0.025,
            ..Default::default()
        };
        let floor = AmbientOccluder3D {
            source_index: 0,
            min: Vec3::new(-7.0, -0.5, -7.0),
            max: Vec3::new(7.0, 0.0, 7.0),
            center: Vec3::new(0.0, -0.25, 0.0),
            ..Default::default()
        };
        let wall = |y| {
            ambient_occlusion_visibility_3d(
                settings,
                Vec3::new(1.0, y, 0.0),
                Vec3::new(1.0, 0.0, 0.0),
                &[floor],
            )
        };
        assert!(wall(0.05) < 0.6, "the crease is dark: {}", wall(0.05));
        assert!(wall(0.05) < wall(1.0) && wall(1.0) < wall(1.8));
        assert_eq!(wall(2.5), 1.0);
    }

    #[test]
    fn turned_occluders_keep_their_own_footprint() {
        // A unit block turned 45° about Y: a diamond, not its larger square.
        let turned = AmbientOccluder3D {
            source_index: 1,
            min: Vec3::new(-0.5, 0.0, -0.5),
            max: Vec3::new(0.5, 1.0, 0.5),
            center: Vec3::new(0.0, 0.5, 0.0),
            yaw: std::f32::consts::FRAC_PI_4,
            ..Default::default()
        };
        let gap = |point: Vec3| {
            turned
                .closest_point(point)
                .sub(point)
                .length_squared()
                .sqrt()
        };
        // On the X axis the diamond's corner reaches 0.707.
        assert!(gap(Vec3::new(0.65, 0.5, 0.0)) < 1.0e-4);
        // Inside the unturned box but past the diamond's edge.
        assert!(gap(Vec3::new(0.45, 0.5, 0.45)) > 0.1);
        let square = AmbientOccluder3D { yaw: 0.0, ..turned };
        assert!(
            square
                .closest_point(Vec3::new(0.45, 0.5, 0.45))
                .sub(Vec3::new(0.45, 0.5, 0.45))
                .length_squared()
                < 1.0e-8
        );
    }

    #[test]
    fn round_occluders_cast_round_contact_halos() {
        let settings = crate::environment3d::AmbientOcclusion3D {
            enabled: true,
            radius: 1.0,
            intensity: 1.0,
            bias: 0.0,
            ..Default::default()
        };
        let occluder = |roundness, sphericity| AmbientOccluder3D {
            source_index: 1,
            min: Vec3::new(-0.5, 0.0, -0.5),
            max: Vec3::new(0.5, 1.0, 0.5),
            center: Vec3::new(0.0, 0.5, 0.0),
            roundness,
            sphericity,
            yaw: 0.0,
        };
        let up = Vec3::new(0.0, 1.0, 0.0);
        // Floor points 0.8 from the centre: straight out and diagonally.
        let straight = Vec3::new(0.8, 0.0, 0.0);
        let diagonal = Vec3::new(0.8 * 0.5f32.sqrt(), 0.0, 0.8 * 0.5f32.sqrt());
        let halo = |shape: AmbientOccluder3D, point| {
            ambient_occlusion_visibility_3d(settings, point, up, &[shape])
        };
        let cylinder = occluder(1.0, 0.0);
        let difference = (halo(cylinder, straight) - halo(cylinder, diagonal)).abs();
        assert!(
            difference < 0.03,
            "cylinder halo must be round: {difference}"
        );
        let cube = occluder(0.0, 0.0);
        assert!(
            (halo(cube, straight) - halo(cube, diagonal)).abs() > difference * 5.0,
            "a box keeps its squarer halo"
        );
        // A sphere's closest point lies on its surface, not the box corner.
        let sphere = occluder(1.0, 1.0);
        let surface = sphere.closest_point(straight);
        assert!((surface.sub(sphere.center).length_squared().sqrt() - 0.5).abs() < 1.0e-4);
        assert_eq!(
            cylinder.closest_point(Vec3::new(0.1, 0.5, 0.1)),
            Vec3::new(0.1, 0.5, 0.1)
        );
    }

    #[test]
    fn reflection_probes_select_priority_and_blend_at_volume_edges() {
        let face = crate::assets::ImageHandle::from_rgba_image(RgbaImage::from_pixel(
            1,
            1,
            Rgba([255, 255, 255, 255]),
        ));
        let cubemap = crate::assets::CubemapHandle::new(std::array::from_fn(|_| face.clone()))
            .expect("valid probe cubemap");
        let probe = |source_id, priority, min, max, blend_distance| ReflectionProbe3D {
            source_id,
            cubemap: cubemap.clone(),
            bounds_min: min,
            bounds_max: max,
            priority,
            intensity: 1.0,
            rotation_degrees: 0.0,
            blend_distance,
        };
        let broad = probe(
            20,
            0,
            Vec3::new(-5.0, -5.0, -5.0),
            Vec3::new(5.0, 5.0, 5.0),
            2.0,
        );
        let priority = probe(
            10,
            4,
            Vec3::new(-2.0, -2.0, -2.0),
            Vec3::new(2.0, 2.0, 2.0),
            1.0,
        );
        let probes = [broad, priority];
        let center = select_reflection_probe_3d(Vec3::ZERO, &probes).expect("center probe");
        assert_eq!(center.index, 1, "higher priority must win overlap");
        assert_eq!(center.weight, 1.0);

        let edge = select_reflection_probe_3d(Vec3::new(1.5, 0.0, 0.0), &probes)
            .expect("blended edge probe");
        assert_eq!(edge.index, 1);
        assert!((edge.weight - 0.5).abs() < 0.0001);

        let outside = select_reflection_probe_3d(Vec3::new(8.0, 0.0, 0.0), &probes);
        assert!(outside.is_none());
    }

    #[test]
    fn lod_selection_sanitizes_thresholds_and_resolves_populated_fallbacks() {
        for (distance, expected) in [
            (0.0, Some(0)),
            (19.999, Some(0)),
            (20.0, Some(1)),
            (50.0, Some(2)),
            (99.999, Some(2)),
            (100.0, None),
        ] {
            assert_eq!(
                select_lod_level_3d(distance, 20.0, 50.0, 100.0, LodForce3D::Automatic),
                expected,
                "distance {distance}"
            );
        }
        assert_eq!(
            select_lod_level_3d(10_000.0, 20.0, 50.0, 100.0, LodForce3D::Level(1)),
            Some(1)
        );
        assert_eq!(
            select_lod_level_3d(0.0, 20.0, 50.0, 100.0, LodForce3D::Culled),
            None
        );
        assert_eq!(
            lod_distances_3d(50.0, 10.0, 5.0),
            LodDistances3D {
                lod1: 50.0,
                lod2: 50.0,
                cull: 50.0,
            }
        );
        assert_eq!(
            select_lod_level_3d(50.0, 50.0, 10.0, 5.0, LodForce3D::Automatic),
            None
        );

        let inherited = resolve_lod_mesh_path_3d("base.mesh", ["", "", ""], 2);
        assert_eq!(inherited.active_level, 0);
        assert_eq!(inherited.mesh_path, "base.mesh");
        let fallback = resolve_lod_mesh_path_3d("base.mesh", ["high.mesh", "mid.mesh", ""], 2);
        assert_eq!(fallback.requested_level, 2);
        assert_eq!(fallback.active_level, 1);
        assert_eq!(fallback.mesh_path, "mid.mesh");
        let exact = resolve_lod_mesh_path_3d("base.mesh", ["", "", "low.mesh"], 2);
        assert_eq!(exact.active_level, 2);
        assert_eq!(exact.mesh_path, "low.mesh");
    }

    #[test]
    fn render_layer_masks_are_bounded_and_intersect_by_bit() {
        assert_eq!(sanitize_render_mask_3d(-1), ALL_RENDER_LAYERS_3D);
        assert_eq!(sanitize_render_mask_3d(1i64 << 31), 0);
        assert!(render_layers_intersect_3d(0b0110, 0b0010));
        assert!(render_layers_intersect_3d(0b0110, 0b0100));
        assert!(!render_layers_intersect_3d(0b0110, 0b0001));
        assert!(!render_layers_intersect_3d(ALL_RENDER_LAYERS_3D, 0));
        assert_eq!(Camera3D::default().render_mask, ALL_RENDER_LAYERS_3D);
    }

    #[test]
    fn light_falloff_and_explicit_spot_cone_and_shadow_near_plane() {
        let mut light = Light3D {
            kind: LightKind3D::Spot,
            position: Vec3::ZERO,
            direction: Vec3::new(0.0, 0.0, -1.0),
            color: Color::WHITE,
            intensity: 1.0,
            range: 10.0,
            spot_angle_radians: 60.0_f32.to_radians(),
            spot_softness: 0.15,
            spot_inner_angle: 30.0,
            shadow_near_clip: 0.5,
            falloff: 2.0,
            specular_strength: 0.5,
            casts_shadows: true,
            shadow_bias: 0.0005,
            shadow_distance: 100.0,
            shadow_strength: 1.0,
            shadow_softness: 1.0,
        };
        assert!((spot_inner_cosine(&light) - 15.0_f32.to_radians().cos()).abs() < 1e-6);
        let projection = shadow_projection_3d(light, Camera3D::default(), 1.0).unwrap();
        let clip = projection
            .view_projection
            .transform_vec4([0.0, 0.0, -0.5, 1.0]);
        assert!(clip[2].abs() < 1e-6);
        let point = Vec3::new(0.0, 0.0, -5.0);
        let normal = Vec3::new(0.0, 0.0, 1.0);
        let first = light_vertex(point, normal, &[PreparedLight3D::prepare(&light)]);
        light.falloff = 8.0;
        let second = light_vertex(point, normal, &[PreparedLight3D::prepare(&light)]);
        assert!(second[0] < first[0]);
    }

    #[test]
    fn shared_shadow_projection_corners_match_runtime_clip_volume() {
        let camera = Camera3D::default();
        for kind in [LightKind3D::Spot, LightKind3D::Directional] {
            let light = Light3D {
                kind,
                position: Vec3::new(0.0, 1.0, 2.0),
                direction: Vec3::new(0.15, -0.25, -1.0),
                color: Color::WHITE,
                intensity: 1.0,
                range: 12.0,
                spot_angle_radians: 50.0f32.to_radians(),
                spot_softness: 0.15,
                spot_inner_angle: -1.0,
                shadow_near_clip: 0.0,
                falloff: 2.0,
                specular_strength: 1.0,
                casts_shadows: true,
                shadow_bias: 0.005,
                shadow_distance: 100.0,
                shadow_strength: 1.0,
                shadow_softness: 1.0,
            };
            let shadow =
                shadow_projection_3d(light, camera, 16.0 / 9.0).expect("shadow projection");
            for (index, corner) in shadow.corners.into_iter().enumerate() {
                let clip = shadow
                    .view_projection
                    .transform_vec4([corner.x, corner.y, corner.z, 1.0]);
                assert!(clip.into_iter().all(f32::is_finite));
                let x = clip[0] / clip[3];
                let y = clip[1] / clip[3];
                let z = clip[2] / clip[3];
                assert!((x.abs() - 1.0).abs() < 0.001, "{kind:?} x={x}");
                assert!((y.abs() - 1.0).abs() < 0.001, "{kind:?} y={y}");
                let expected_z = if index < 4 { 0.0 } else { 1.0 };
                assert!((z - expected_z).abs() < 0.001, "{kind:?} z={z}");
            }
        }
        assert!(
            shadow_projection_3d(
                Light3D {
                    kind: LightKind3D::Point,
                    position: Vec3::ZERO,
                    direction: Vec3::new(0.0, 0.0, -1.0),
                    color: Color::WHITE,
                    intensity: 1.0,
                    range: 10.0,
                    spot_angle_radians: 1.0,
                    spot_softness: 0.0,
                    spot_inner_angle: -1.0,
                    shadow_near_clip: 0.0,
                    falloff: 2.0,
                    specular_strength: 1.0,
                    casts_shadows: true,
                    shadow_bias: 0.005,
                    shadow_distance: 100.0,
                    shadow_strength: 1.0,
                    shadow_softness: 1.0,
                },
                camera,
                1.0,
            )
            .is_none()
        );
    }

    #[test]
    fn hemisphere_light_has_independent_sky_and_ground_radiance() {
        let ambient = crate::environment3d::HemisphereLight3D {
            sky: Color::rgba(0, 0, 255, 255),
            ground: Color::rgba(255, 0, 0, 255),
            intensity: 0.6,
        };
        let environment = PbrEnvironment::with_ambient(None, ambient).unwrap();
        assert_eq!(
            environment.sample(Vec3::new(0.0, 1.0, 0.0)),
            [0.0, 0.0, 0.6]
        );
        assert_eq!(
            environment.sample(Vec3::new(0.0, -1.0, 0.0)),
            [0.6, 0.0, 0.0]
        );
        assert!(PbrEnvironment::with_ambient(None, Default::default()).is_none());
    }

    #[test]
    fn unlit_surface_preserves_sample_alpha_and_ignores_occlusion() {
        let mut material = MeshMaterial::named("unlit");
        material.alpha_mode = crate::mesh::AlphaMode::Blend;
        let color = shade_pbr_pixel(
            None,
            SurfaceShader::Unlit,
            &material,
            [1.0; 4],
            [0.25, 0.5, 0.75, 0.4],
            None,
            None,
            None,
            [0.0; 3],
            [0.0, -1.0, 0.0],
            [1.0, 0.0, 0.0],
            1.0,
            Vec3::ZERO,
            &[],
            None,
            0.0,
        )
        .unwrap();
        for (actual, expected) in color.into_iter().zip([0.25, 0.5, 0.75, 0.4]) {
            assert!((actual - expected).abs() < 0.002);
        }
    }

    #[test]
    fn studio_lighting_separates_faces_and_tracks_glossy_reflections() {
        let up = Vec3::new(0.0, 1.0, 0.0);
        assert!(studio_diffuse(up) > studio_diffuse(up.scale(-1.0)) + 0.5);
        let shade = |roughness, camera| {
            let mut material = MeshMaterial::named("studio");
            material.roughness = roughness;
            material.metallic = 1.0;
            material.base_color = [0.25, 0.25, 0.25, 1.0];
            shade_pbr_pixel(
                None,
                SurfaceShader::Pbr,
                &material,
                [1.0; 4],
                [1.0; 4],
                None,
                None,
                None,
                [0.0; 3],
                [0.0, 0.0, 1.0],
                [1.0, 0.0, 0.0],
                1.0,
                camera,
                &[],
                None,
                1.0,
            )
            .unwrap()[0]
        };
        let mirror = Vec3::new(-0.48, -0.64, 0.60);
        let front = Vec3::new(0.0, 0.0, 1.0);
        assert!(shade(0.1, mirror) > shade(0.1, front) + 0.3);
        assert_eq!(shade(1.0, mirror), shade(1.0, front));
    }

    #[test]
    fn pbr_alpha_modes_distinguish_cutout_and_blending() {
        let mut material = MeshMaterial::named("alpha modes");
        let shade = |material: &MeshMaterial, alpha| {
            shade_pbr_pixel(
                None,
                SurfaceShader::Pbr,
                material,
                [1.0; 4],
                [1.0, 1.0, 1.0, alpha],
                None,
                None,
                None,
                [0.0; 3],
                [0.0, 0.0, 1.0],
                [1.0, 0.0, 0.0],
                1.0,
                Vec3::new(0.0, 0.0, 5.0),
                &[],
                None,
                1.0,
            )
        };
        assert_eq!(shade(&material, 0.2).unwrap()[3], 1.0);
        material.alpha_mode = crate::mesh::AlphaMode::Mask;
        material.alpha_cutoff = 0.5;
        assert!(shade(&material, 0.2).is_none());
        assert_eq!(shade(&material, 0.8).unwrap()[3], 1.0);
        material.alpha_mode = crate::mesh::AlphaMode::Blend;
        assert_eq!(shade(&material, 0.2).unwrap()[3], 0.2);
    }

    #[test]
    fn software_pbr_honors_alpha_mask_and_all_texture_channels() {
        let mut material = MeshMaterial::named("mapped");
        material.base_color = [0.8, 0.6, 0.4, 1.0];
        material.emissive = [0.6, 0.3, 0.1];
        material.metallic = 1.0;
        material.roughness = 1.0;
        material.alpha_mode = crate::mesh::AlphaMode::Mask;
        material.alpha_cutoff = 0.5;
        let common = (
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
            Vec3::new(0.0, 0.0, 5.0),
        );

        assert!(
            shade_pbr_pixel(
                None,
                SurfaceShader::Pbr,
                &material,
                [1.0; 4],
                [1.0, 1.0, 1.0, 0.49],
                None,
                None,
                None,
                common.0,
                common.1,
                common.2,
                1.0,
                common.3,
                &[],
                None,
                1.0,
            )
            .is_none()
        );

        let baseline = shade_pbr_pixel(
            None,
            SurfaceShader::Pbr,
            &material,
            [1.0; 4],
            [0.75, 0.5, 0.25, 1.0],
            Some([0.5, 0.5, 1.0]),
            Some([1.0, 1.0]),
            Some([1.0, 1.0, 1.0]),
            common.0,
            common.1,
            common.2,
            1.0,
            common.3,
            &[],
            None,
            1.0,
        )
        .expect("opaque mapped pixel");
        let changed = shade_pbr_pixel(
            None,
            SurfaceShader::Pbr,
            &material,
            [1.0; 4],
            [0.25, 0.75, 0.5, 1.0],
            Some([1.0, 0.5, 0.5]),
            Some([0.15, 0.0]),
            Some([0.0, 1.0, 0.0]),
            common.0,
            common.1,
            common.2,
            1.0,
            common.3,
            &[],
            None,
            1.0,
        )
        .expect("alternate mapped pixel");
        assert_ne!(baseline, changed);
        assert!(changed[1] > changed[0], "emissive/base maps were ignored");
    }

    #[test]
    fn software_pbr_renderer_tint_constrains_bright_specular_channels() {
        let material = MeshMaterial::named("bright dielectric");
        let light = Light3D {
            kind: LightKind3D::Directional,
            position: Vec3::ZERO,
            direction: Vec3::new(0.0, 0.0, -1.0),
            color: Color::WHITE,
            intensity: 200.0,
            range: 10.0,
            spot_angle_radians: 1.0,
            spot_softness: 0.0,
            spot_inner_angle: -1.0,
            shadow_near_clip: 0.0,
            falloff: 2.0,
            specular_strength: 1.0,
            casts_shadows: false,
            shadow_bias: 0.005,
            shadow_distance: 100.0,
            shadow_strength: 1.0,
            shadow_softness: 1.0,
        };
        let shaded = shade_pbr_pixel(
            None,
            SurfaceShader::Pbr,
            &material,
            [1.0, 0.0, 0.0, 1.0],
            [1.0; 4],
            None,
            None,
            None,
            [0.0; 3],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
            1.0,
            Vec3::new(0.0, 0.0, 5.0),
            &[PreparedLight3D::prepare(&light)],
            None,
            1.0,
        )
        .expect("bright tinted pixel");

        assert!(
            shaded[0] > 0.99,
            "red channel should remain saturated: {shaded:?}"
        );
        assert_eq!(shaded[1], 0.0, "green specular bypassed renderer tint");
        assert_eq!(shaded[2], 0.0, "blue specular bypassed renderer tint");
    }

    #[test]
    fn software_pbr_samples_rotated_environment_for_metallic_reflections() {
        let panorama = Arc::new(RgbaImage::from_fn(8, 4, |x, _| {
            if x < 4 {
                Rgba([16, 32, 255, 255])
            } else {
                Rgba([255, 24, 12, 255])
            }
        }));
        let unrotated = PbrEnvironment::new(panorama.clone(), 1.0, 0.0);
        let rotated = PbrEnvironment::new(panorama, 1.0, 180.0);
        let mut material = MeshMaterial::named("environment mirror");
        material.base_color = [1.0; 4];
        material.metallic = 1.0;
        material.roughness = 0.045;
        let shade = |environment| {
            shade_pbr_pixel(
                None,
                SurfaceShader::Pbr,
                &material,
                [1.0; 4],
                [1.0; 4],
                None,
                None,
                None,
                [0.0; 3],
                [0.0, 0.0, 1.0],
                [1.0, 0.0, 0.0],
                1.0,
                Vec3::new(0.0, 0.0, 5.0),
                &[],
                Some(environment),
                1.0,
            )
            .expect("environment-lit pixel")
        };

        let red_facing = shade(&unrotated);
        let blue_facing = shade(&rotated);
        assert!(red_facing[0] > red_facing[2] * 2.0, "{red_facing:?}");
        assert!(blue_facing[2] > blue_facing[0] * 2.0, "{blue_facing:?}");
    }

    #[test]
    fn an_hdr_sky_lights_with_more_than_white() {
        let light = |file: &[u8], intensity: f32| {
            PbrEnvironment::from_panorama(&crate::assets::tests::hdr_image(file), intensity, 0.0)
                .expect("sky")
        };
        let shade =
            |environment: &PbrEnvironment, normal: [f32; 3], metallic: f32, roughness: f32| {
                let mut material = MeshMaterial::named("under the sky");
                material.base_color = [1.0; 4];
                material.metallic = metallic;
                material.roughness = roughness;
                shade_pbr_pixel(
                    None,
                    SurfaceShader::Pbr,
                    &material,
                    [1.0; 4],
                    [1.0; 4],
                    None,
                    None,
                    None,
                    [0.0; 3],
                    normal,
                    [0.0, 0.0, 1.0],
                    1.0,
                    Vec3::from_array(normal).scale(5.0),
                    &[],
                    Some(environment),
                    1.0,
                )
                .expect("lit pixel")
            };
        // Under an even sky a white surface is as bright as the sky itself.
        let even = light(
            &crate::hdri::tests::radiance(8, 4, |_, _| [2.0, 1.0, 0.5]),
            0.25,
        );
        for (metallic, roughness) in [(0.0, 1.0), (0.0, 0.3), (1.0, 0.05)] {
            let seen = shade(&even, [0.0, 1.0, 0.0], metallic, roughness);
            for (seen, sky) in seen.into_iter().zip([0.5f32, 0.25, 0.125]) {
                let seen = seen.powf(2.2);
                assert!(
                    (seen - sky).abs() < sky * 0.12,
                    "{metallic} {roughness}: {seen}, {sky}"
                );
            }
        }
        // The sun is a hundredth of a percent of the sky, and most of its light.
        let sunny = light(&crate::hdri::tests::sunny_sky(1024), 0.5);
        let diagonal = std::f32::consts::FRAC_1_SQRT_2;
        let facing = shade(&sunny, [diagonal, diagonal, 0.0], 0.0, 1.0);
        let behind = shade(&sunny, [-diagonal, diagonal, 0.0], 0.0, 1.0);
        assert!(facing[0] > behind[0] * 2.0, "{facing:?} {behind:?}");
    }

    #[test]
    fn software_pbr_samples_rotated_cubemap_for_metallic_reflections() {
        let faces = std::array::from_fn(|index| {
            Arc::new(RgbaImage::from_pixel(
                4,
                4,
                match index {
                    4 => Rgba([255, 16, 8, 255]),
                    5 => Rgba([8, 24, 255, 255]),
                    _ => Rgba([12, 12, 12, 255]),
                },
            ))
        });
        let unrotated = PbrEnvironment::new_cubemap(faces.clone(), 1.0, 0.0);
        let rotated = PbrEnvironment::new_cubemap(faces, 1.0, 180.0);
        let mut material = MeshMaterial::named("cubemap mirror");
        material.base_color = [1.0; 4];
        material.metallic = 1.0;
        material.roughness = 0.045;
        let shade = |environment| {
            shade_pbr_pixel(
                None,
                SurfaceShader::Pbr,
                &material,
                [1.0; 4],
                [1.0; 4],
                None,
                None,
                None,
                [0.0; 3],
                [0.0, 0.0, 1.0],
                [1.0, 0.0, 0.0],
                1.0,
                Vec3::new(0.0, 0.0, 5.0),
                &[],
                Some(environment),
                1.0,
            )
            .expect("cubemap-lit pixel")
        };

        let positive_z = shade(&unrotated);
        let negative_z = shade(&rotated);
        assert!(positive_z[0] > positive_z[2] * 2.0, "{positive_z:?}");
        assert!(negative_z[2] > negative_z[0] * 2.0, "{negative_z:?}");
    }

    #[test]
    fn mesh_projection_produces_finite_visible_triangle() {
        let camera = Camera3D::default();
        let command = Mesh3DCommand {
            mesh: triangle_mesh(),
            model: Mat4::identity(),
            view_projection: camera.view_projection(16.0 / 9.0),
            camera_position: camera.position,
            tint: Color::WHITE,
            texture: None,
            materials: Vec::new(),
            surface_shader: Default::default(),
            shader: None,
            double_sided: true,
            casts_shadows: true,
            receives_shadows: true,
            filter: None,
        };
        let triangles = project_mesh(&command, &[]).expect("project mesh");
        assert_eq!(triangles.len(), 1);
        assert!(
            triangles[0]
                .vertices
                .iter()
                .flat_map(|vertex| vertex.ndc)
                .all(f32::is_finite)
        );
        assert!(
            triangles[0]
                .vertices
                .iter()
                .all(|vertex| vertex.clip_position[3] > 0.0)
        );
    }

    #[cfg(feature = "vulkan")]
    #[test]
    fn particle_quads_cover_what_clipping_leaves() {
        use crate::particles3d::{
            EmissionShape3D, ParticleConfig3D, ParticleEmitterHandle, ParticleSystem3DCommand,
        };
        let emitter = ParticleEmitterHandle::new(600, 5);
        let config = ParticleConfig3D {
            shape: EmissionShape3D::Sphere,
            sphere_radius: 14.0,
            start_size: 1.5,
            end_size: 3.0,
            start_rotation_degrees: 25.0,
            max_particles: 600,
            ..ParticleConfig3D::default()
        };
        emitter.emit(600).unwrap();
        emitter.step(0.01, Vec3::ZERO, Vec3::ZERO, &config).unwrap();
        let camera = Camera3D {
            position: Vec3::new(2.0, 1.0, 9.0),
            euler: Vec3::new(5.0, 20.0, 0.0),
            ..Camera3D::default()
        };
        let command = ParticleSystem3DCommand {
            emitter,
            view_projection: camera.view_projection(16.0 / 9.0),
            camera_position: camera.position,
            camera_euler: camera.euler,
            texture: None,
            filter: crate::renderer::TextureFilter::Linear,
        };
        let view = ParticleView::new(&command).unwrap();
        let triangles = project_particles(&command).unwrap();
        let mut shown = 0;
        let mut unclipped = 0;
        for (index, depth) in view.depths().enumerate() {
            let corners = view.corners(index, None);
            let codes = corners.map(|corner| clip_outcode(corner.clip_position));
            let visible = codes.iter().fold(u8::MAX, |all, code| all & code) == 0;
            assert!(depth.is_some() || !visible, "particle {index} is missing");
            shown += usize::from(depth.is_some());
            if codes != [0; 4] {
                continue;
            }
            // Fully on screen: the same corners as the triangles have.
            unclipped += 1;
            let depth = depth.unwrap();
            let close =
                |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4);
            let twin = triangles.iter().find(|triangle| {
                triangle
                    .vertices
                    .iter()
                    .zip([0, 1, 2])
                    .all(|(vertex, corner)| {
                        close(vertex.clip_position, corners[corner].clip_position)
                            && vertex.uv == corners[corner].uv
                            && vertex.color == corners[corner].color
                    })
            });
            assert!((twin.expect("the particle's triangle").depth - depth).abs() < 1e-5);
        }
        assert!(
            unclipped > 20 && shown > unclipped && shown < 550,
            "{unclipped} {shown}"
        );
    }

    #[test]
    fn particle_billboards_project_as_one_batched_quad() {
        let emitter = crate::particles3d::ParticleEmitterHandle::new(4, 11);
        emitter.emit(1).expect("emit particle");
        let config = crate::particles3d::ParticleConfig3D {
            max_particles: 4,
            playing: false,
            lifetime_min: 10.0,
            lifetime_max: 10.0,
            speed_min: 0.0,
            speed_max: 0.0,
            gravity: Vec3::ZERO,
            start_size: 1.0,
            end_size: 1.0,
            ..crate::particles3d::ParticleConfig3D::default()
        };
        emitter
            .step(0.0, Vec3::ZERO, Vec3::ZERO, &config)
            .expect("spawn particle");
        let camera = Camera3D::default();
        let triangles = project_particles(&crate::particles3d::ParticleSystem3DCommand {
            emitter,
            view_projection: camera.view_projection(1.0),
            camera_position: camera.position,
            camera_euler: camera.euler,
            texture: None,
            filter: crate::renderer::TextureFilter::Linear,
        })
        .expect("project particle batch");
        assert_eq!(triangles.len(), 2);
        assert!(
            triangles
                .iter()
                .flat_map(|triangle| triangle.vertices)
                .all(|vertex| vertex.ndc.iter().all(|value| value.is_finite()))
        );
    }

    #[test]
    fn triangle_crossing_near_plane_is_clipped_instead_of_disappearing() {
        let mut vertices = vec![
            Vertex::from_position([-0.02, -0.02, 4.95]),
            Vertex::from_position([0.3, -0.3, 4.0]),
            Vertex::from_position([0.0, 0.3, 4.0]),
        ];
        vertices[0].uv = [0.0, 0.0];
        vertices[1].uv = [1.0, 0.0];
        vertices[2].uv = [0.5, 1.0];
        let mesh = MeshHandle::new(
            MeshData::new(
                "near-plane triangle",
                vertices,
                vec![0, 1, 2],
                Vec::new(),
                Vec::new(),
                true,
            )
            .expect("near-plane mesh"),
        )
        .expect("near-plane handle");
        let command = Mesh3DCommand {
            mesh,
            model: Mat4::identity(),
            view_projection: Camera3D::default().view_projection(1.0),
            camera_position: Camera3D::default().position,
            tint: Color::WHITE,
            texture: None,
            materials: Vec::new(),
            surface_shader: Default::default(),
            shader: None,
            double_sided: true,
            casts_shadows: true,
            receives_shadows: true,
            filter: None,
        };

        let triangles = project_mesh(&command, &[]).expect("clip near-plane triangle");
        assert_eq!(
            triangles.len(),
            2,
            "a clipped quad should triangulate twice"
        );
        for vertex in triangles.iter().flat_map(|triangle| triangle.vertices) {
            assert!(vertex.clip_position[3] >= CLIP_EPSILON);
            assert!((-0.0001..=1.0001).contains(&vertex.ndc[2]));
            assert!(vertex.ndc.iter().all(|value| value.is_finite()));
            assert!(vertex.uv.iter().all(|value| value.is_finite()));
        }
    }

    #[test]
    fn mesh_bounds_reject_wholly_off_frustum_entity() {
        let camera = Camera3D::default();
        let command = Mesh3DCommand {
            mesh: triangle_mesh(),
            model: Mat4::translation(Vec3::new(10_000.0, 0.0, 0.0)),
            view_projection: camera.view_projection(1.0),
            camera_position: camera.position,
            tint: Color::WHITE,
            texture: None,
            materials: Vec::new(),
            surface_shader: Default::default(),
            shader: None,
            double_sided: true,
            casts_shadows: true,
            receives_shadows: true,
            filter: None,
        };
        assert!(
            project_mesh(&command, &[])
                .expect("project offscreen mesh")
                .is_empty()
        );
    }

    #[test]
    fn nonuniform_scale_uses_inverse_transpose_normals_for_lighting() {
        let authored_normal = Vec3::new(1.0, 1.0, 0.0).normalized();
        let mut vertices = vec![
            Vertex::from_position([-0.5, -0.5, 0.0]),
            Vertex::from_position([0.5, -0.5, 0.0]),
            Vertex::from_position([0.0, 0.5, 0.0]),
        ];
        for vertex in &mut vertices {
            vertex.normal = [authored_normal.x, authored_normal.y, authored_normal.z];
        }
        let mesh = MeshHandle::new(
            MeshData::new(
                "nonuniform normal",
                vertices,
                vec![0, 1, 2],
                vec![Submesh {
                    name: "triangle".into(),
                    first_index: 0,
                    index_count: 3,
                    material: None,
                }],
                Vec::new(),
                false,
            )
            .expect("normal mesh"),
        )
        .expect("normal mesh handle");
        let light = Light3D {
            kind: LightKind3D::Directional,
            position: Vec3::ZERO,
            direction: Vec3::new(0.0, -1.0, 0.0),
            color: Color::WHITE,
            intensity: 0.5,
            range: 1.0,
            spot_angle_radians: 1.0,
            spot_softness: 0.0,
            spot_inner_angle: -1.0,
            shadow_near_clip: 0.0,
            falloff: 2.0,
            specular_strength: 1.0,
            casts_shadows: false,
            shadow_bias: 0.005,
            shadow_distance: 100.0,
            shadow_strength: 1.0,
            shadow_softness: 1.0,
        };
        let command = Mesh3DCommand {
            mesh,
            model: Mat4::scale(Vec3::new(2.0, 1.0, 1.0)),
            view_projection: Camera3D::default().view_projection(1.0),
            camera_position: Camera3D::default().position,
            tint: Color::WHITE,
            texture: None,
            materials: Vec::new(),
            surface_shader: Default::default(),
            shader: None,
            double_sided: true,
            casts_shadows: true,
            receives_shadows: true,
            filter: None,
        };
        let triangles = project_mesh(&command, &[light]).expect("project lit mesh");
        let red = triangles[0].vertices[0].color[0];
        // inverse-transpose(scale(2, 1, 1)) maps (1, 1, 0) to
        // normalize(0.5, 1, 0), whose Y contribution is ~0.894.
        assert!((red - 0.5672).abs() < 0.002, "unexpected light value {red}");
    }

    #[test]
    fn reusable_material_override_updates_unassigned_submesh_live() {
        let mut red = MeshMaterial::named("Live override");
        red.metallic = 0.0;
        red.base_color = [1.0, 0.1, 0.1, 1.0];
        let material = MaterialHandle::new(red).expect("material handle");
        let command = Mesh3DCommand {
            mesh: triangle_mesh(),
            model: Mat4::identity(),
            view_projection: Camera3D::default().view_projection(1.0),
            camera_position: Camera3D::default().position,
            tint: Color::WHITE,
            texture: None,
            materials: vec![Some(material.clone())],
            surface_shader: Default::default(),
            shader: None,
            double_sided: true,
            casts_shadows: true,
            receives_shadows: true,
            filter: None,
        };
        let first = project_mesh(&command, &[]).expect("red material projection");
        assert_eq!(first[0].material, Some(0));
        assert!(first[0].vertices[0].color[0] > first[0].vertices[0].color[2] * 5.0);

        material
            .mutate(|material| {
                material.base_color = [0.1, 0.1, 1.0, 1.0];
                Ok(())
            })
            .expect("live blue mutation");
        let second = project_mesh(&command, &[]).expect("blue material projection");
        assert!(second[0].vertices[0].color[2] > second[0].vertices[0].color[0] * 5.0);
    }

    #[test]
    fn projection_preserves_distinct_clip_w_values() {
        let mesh = MeshHandle::new(
            MeshData::new(
                "depth varying triangle",
                vec![
                    Vertex::from_position([-0.5, -0.5, 0.0]),
                    Vertex::from_position([0.5, -0.5, -2.0]),
                    Vertex::from_position([0.0, 0.5, -1.0]),
                ],
                vec![0, 1, 2],
                vec![Submesh {
                    name: "triangle".into(),
                    first_index: 0,
                    index_count: 3,
                    material: None,
                }],
                Vec::new(),
                true,
            )
            .expect("varying depth mesh"),
        )
        .expect("varying depth handle");
        let command = Mesh3DCommand {
            mesh,
            model: Mat4::identity(),
            view_projection: Camera3D::default().view_projection(1.0),
            camera_position: Camera3D::default().position,
            tint: Color::WHITE,
            texture: None,
            materials: Vec::new(),
            surface_shader: Default::default(),
            shader: None,
            double_sided: true,
            casts_shadows: true,
            receives_shadows: true,
            filter: None,
        };
        let triangles = project_mesh(&command, &[]).expect("project varying depth mesh");
        let vertices = triangles[0].vertices;
        assert!((vertices[0].clip_position[3] - 5.0).abs() < 0.0001);
        assert!((vertices[1].clip_position[3] - 7.0).abs() < 0.0001);
        assert!((vertices[2].clip_position[3] - 6.0).abs() < 0.0001);
        for vertex in vertices {
            assert!(
                (vertex.ndc[0] - vertex.clip_position[0] / vertex.clip_position[3]).abs() < 1e-6
            );
        }
    }

    #[test]
    #[ignore = "release-only 3D preparation diagnostic"]
    fn benchmark_shared_index_mesh_many_entities() {
        use std::time::Instant;

        const CELLS: usize = 48;
        const ENTITIES: usize = 48;
        let mut shared_vertices = Vec::with_capacity((CELLS + 1) * (CELLS + 1));
        for y in 0..=CELLS {
            for x in 0..=CELLS {
                let mut vertex = Vertex::from_position([
                    x as f32 / CELLS as f32 * 2.0 - 1.0,
                    y as f32 / CELLS as f32 * 2.0 - 1.0,
                    0.0,
                ]);
                vertex.normal = [0.0, 0.0, 1.0];
                shared_vertices.push(vertex);
            }
        }
        let mut shared_indices = Vec::with_capacity(CELLS * CELLS * 6);
        for y in 0..CELLS {
            for x in 0..CELLS {
                let top_left = (y * (CELLS + 1) + x) as u32;
                let top_right = top_left + 1;
                let bottom_left = top_left + (CELLS + 1) as u32;
                let bottom_right = bottom_left + 1;
                shared_indices.extend_from_slice(&[
                    top_left,
                    top_right,
                    bottom_right,
                    top_left,
                    bottom_right,
                    bottom_left,
                ]);
            }
        }
        let expanded_vertices: Vec<Vertex> = shared_indices
            .iter()
            .map(|index| shared_vertices[*index as usize])
            .collect();
        let expanded_indices: Vec<u32> = (0..expanded_vertices.len() as u32).collect();
        let make_mesh = |name: &str, vertices, indices: Vec<u32>| {
            MeshHandle::new(
                MeshData::new(name, vertices, indices, Vec::new(), Vec::new(), false)
                    .expect("benchmark mesh"),
            )
            .expect("benchmark mesh handle")
        };
        let shared = make_mesh("shared grid", shared_vertices, shared_indices);
        let expanded = make_mesh("expanded grid", expanded_vertices, expanded_indices);
        let lights: Vec<Light3D> = (0..8)
            .map(|index| Light3D {
                kind: LightKind3D::Directional,
                position: Vec3::ZERO,
                direction: Vec3::new(index as f32 * 0.05, -0.25, -1.0),
                color: Color::WHITE,
                intensity: 0.1,
                range: 10.0,
                spot_angle_radians: 1.0,
                spot_softness: 0.0,
                spot_inner_angle: -1.0,
                shadow_near_clip: 0.0,
                falloff: 2.0,
                specular_strength: 1.0,
                casts_shadows: false,
                shadow_bias: 0.005,
                shadow_distance: 100.0,
                shadow_strength: 1.0,
                shadow_softness: 1.0,
            })
            .collect();
        let camera = Camera3D::default().view_projection(1.0);
        let run = |mesh: &MeshHandle| {
            let started = Instant::now();
            let mut triangles = 0;
            for entity in 0..ENTITIES {
                let command = Mesh3DCommand {
                    mesh: mesh.clone(),
                    model: Mat4::translation(Vec3::new(
                        (entity % 3) as f32 * 0.002,
                        (entity % 5) as f32 * 0.002,
                        0.0,
                    )),
                    view_projection: camera,
                    camera_position: Camera3D::default().position,
                    tint: Color::WHITE,
                    texture: None,
                    materials: Vec::new(),
                    surface_shader: Default::default(),
                    shader: None,
                    double_sided: true,
                    casts_shadows: true,
                    receives_shadows: true,
                    filter: None,
                };
                triangles += project_mesh(&command, &lights)
                    .expect("benchmark projection")
                    .len();
            }
            (started.elapsed(), triangles)
        };
        let (shared_time, shared_triangles) = run(&shared);
        let (expanded_time, expanded_triangles) = run(&expanded);
        assert_eq!(shared_triangles, expanded_triangles);
        eprintln!(
            "3D preparation, {ENTITIES} entities / {shared_triangles} triangles: shared-index={shared_time:?}, expanded={expanded_time:?}, speedup={:.2}x",
            expanded_time.as_secs_f64() / shared_time.as_secs_f64()
        );
    }
}

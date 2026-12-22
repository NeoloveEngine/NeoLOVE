//! Boolean operations on closed, consistently wound static triangle meshes.
use super::{MeshData, MeshError, MeshHandle, MeshResult, Submesh, Vertex};
use crate::render3d::{Mat4, NormalMatrix, Vec3};

const EPSILON: f32 = 1e-5;
const MAX_DEPTH: usize = 512;
const MAX_POLYGONS: usize = 200_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Operation {
    Union,
    Difference,
    Intersection,
}

impl Operation {
    pub(crate) fn parse(value: &str) -> MeshResult<Self> {
        match value {
            "union" => Ok(Self::Union),
            "difference" | "subtract" => Ok(Self::Difference),
            "intersection" | "intersect" => Ok(Self::Intersection),
            _ => Err(MeshError::InvalidData(
                "CSG expects union, difference, or intersection".into(),
            )),
        }
    }
}

#[derive(Clone, Copy)]
struct Plane {
    normal: Vec3,
    distance: f32,
}

fn vector(value: [f32; 3]) -> Vec3 {
    Vec3::new(value[0], value[1], value[2])
}

fn array(value: Vec3) -> [f32; 3] {
    [value.x, value.y, value.z]
}

fn interpolate(a: Vertex, b: Vertex, t: f32) -> Vertex {
    let lerp = |a: f32, b: f32| a + (b - a) * t;
    Vertex {
        position: std::array::from_fn(|i| lerp(a.position[i], b.position[i])),
        normal: array(
            vector(a.normal)
                .scale(1.0 - t)
                .add(vector(b.normal).scale(t))
                .normalized(),
        ),
        uv: std::array::from_fn(|i| lerp(a.uv[i], b.uv[i])),
        tangent: std::array::from_fn(|i| lerp(a.tangent[i], b.tangent[i])),
    }
}

#[derive(Clone)]
struct Polygon {
    plane: Plane,
    vertices: Vec<Vertex>,
    material: Option<usize>,
}

impl Polygon {
    fn triangle(vertices: [Vertex; 3], material: Option<usize>) -> Option<Self> {
        let a = vector(vertices[0].position);
        let b = vector(vertices[1].position);
        let c = vector(vertices[2].position);
        let cross = b.sub(a).cross(c.sub(a));
        let length = cross.length_squared().sqrt();
        if length <= EPSILON * EPSILON || !length.is_finite() {
            return None;
        }
        let normal = cross.scale(length.recip());
        Some(Self {
            plane: Plane {
                normal,
                distance: normal.dot(a),
            },
            vertices: vertices.to_vec(),
            material,
        })
    }

    fn flip(&mut self) {
        self.vertices.reverse();
        for vertex in &mut self.vertices {
            vertex.normal = vertex.normal.map(|v| -v);
            vertex.tangent[3] = -vertex.tangent[3];
        }
        self.plane = self.plane.flipped();
    }
}

impl Plane {
    fn flipped(self) -> Self {
        Self {
            normal: self.normal.scale(-1.0),
            distance: -self.distance,
        }
    }

    fn split(
        self,
        polygon: Polygon,
        coplanar_front: &mut Vec<Polygon>,
        coplanar_back: &mut Vec<Polygon>,
        front: &mut Vec<Polygon>,
        back: &mut Vec<Polygon>,
    ) {
        let distances: Vec<_> = polygon
            .vertices
            .iter()
            .map(|v| self.normal.dot(vector(v.position)) - self.distance)
            .collect();
        let has_front = distances.iter().any(|d| *d > EPSILON);
        let has_back = distances.iter().any(|d| *d < -EPSILON);
        match (has_front, has_back) {
            (false, false) => {
                if self.normal.dot(polygon.plane.normal) >= 0.0 {
                    coplanar_front.push(polygon);
                } else {
                    coplanar_back.push(polygon);
                }
            }
            (true, false) => front.push(polygon),
            (false, true) => back.push(polygon),
            (true, true) => {
                let mut f = Vec::new();
                let mut b = Vec::new();
                for i in 0..polygon.vertices.len() {
                    let j = (i + 1) % polygon.vertices.len();
                    let a = polygon.vertices[i];
                    let da = distances[i];
                    let db = distances[j];
                    if da >= -EPSILON {
                        f.push(a);
                    }
                    if da <= EPSILON {
                        b.push(a);
                    }
                    if (da > EPSILON && db < -EPSILON) || (da < -EPSILON && db > EPSILON) {
                        let vertex = interpolate(a, polygon.vertices[j], da / (da - db));
                        f.push(vertex);
                        b.push(vertex);
                    }
                }
                if f.len() >= 3 {
                    front.push(Polygon {
                        vertices: f,
                        plane: polygon.plane,
                        material: polygon.material,
                    });
                }
                if b.len() >= 3 {
                    back.push(Polygon {
                        vertices: b,
                        plane: polygon.plane,
                        material: polygon.material,
                    });
                }
            }
        }
    }
}

#[derive(Default)]
struct Bsp {
    plane: Option<Plane>,
    polygons: Vec<Polygon>,
    front: Option<Box<Bsp>>,
    back: Option<Box<Bsp>>,
}

fn complexity_error() -> MeshError {
    MeshError::InvalidData("CSG mesh is too complex; reduce the brush tessellation".into())
}

impl Bsp {
    fn build(
        &mut self,
        polygons: Vec<Polygon>,
        depth: usize,
        budget: &mut usize,
    ) -> MeshResult<()> {
        if polygons.is_empty() {
            return Ok(());
        }
        if depth >= MAX_DEPTH || polygons.len() > *budget {
            return Err(complexity_error());
        }
        *budget -= polygons.len();
        let plane = *self.plane.get_or_insert(polygons[polygons.len() / 2].plane);
        let mut front = Vec::new();
        let mut back = Vec::new();
        let mut coplanar_back = Vec::new();
        for polygon in polygons {
            plane.split(
                polygon,
                &mut self.polygons,
                &mut coplanar_back,
                &mut front,
                &mut back,
            );
        }
        self.polygons.extend(coplanar_back);
        if !front.is_empty() {
            self.front
                .get_or_insert_with(Default::default)
                .build(front, depth + 1, budget)?;
        }
        if !back.is_empty() {
            self.back
                .get_or_insert_with(Default::default)
                .build(back, depth + 1, budget)?;
        }
        Ok(())
    }

    fn invert(&mut self) {
        for polygon in &mut self.polygons {
            polygon.flip();
        }
        self.plane = self.plane.map(Plane::flipped);
        if let Some(front) = &mut self.front {
            front.invert();
        }
        if let Some(back) = &mut self.back {
            back.invert();
        }
        std::mem::swap(&mut self.front, &mut self.back);
    }

    fn clip_polygons(
        &self,
        polygons: Vec<Polygon>,
        budget: &mut usize,
    ) -> MeshResult<Vec<Polygon>> {
        let Some(plane) = self.plane else {
            return Ok(polygons);
        };
        if polygons.len() > *budget {
            return Err(complexity_error());
        }
        *budget -= polygons.len();
        let mut front = Vec::new();
        let mut back = Vec::new();
        let mut coplanar_front = Vec::new();
        let mut coplanar_back = Vec::new();
        for polygon in polygons {
            plane.split(
                polygon,
                &mut coplanar_front,
                &mut coplanar_back,
                &mut front,
                &mut back,
            );
        }
        front.extend(coplanar_front);
        back.extend(coplanar_back);
        if let Some(child) = &self.front {
            front = child.clip_polygons(front, budget)?;
        }
        if let Some(child) = &self.back {
            front.extend(child.clip_polygons(back, budget)?);
        }
        Ok(front)
    }

    fn clip_to(&mut self, other: &Self, budget: &mut usize) -> MeshResult<()> {
        self.polygons = other.clip_polygons(std::mem::take(&mut self.polygons), budget)?;
        if let Some(front) = &mut self.front {
            front.clip_to(other, budget)?;
        }
        if let Some(back) = &mut self.back {
            back.clip_to(other, budget)?;
        }
        Ok(())
    }

    fn collect(self, polygons: &mut Vec<Polygon>) {
        polygons.extend(self.polygons);
        if let Some(front) = self.front {
            front.collect(polygons);
        }
        if let Some(back) = self.back {
            back.collect(polygons);
        }
    }
}

fn polygons(mesh: &MeshData, transform: Mat4, material_offset: usize) -> Vec<Polygon> {
    let normal_matrix = NormalMatrix::from_model(transform);
    let vertices: Vec<_> = mesh
        .vertices
        .iter()
        .map(|vertex| {
            let mut vertex = *vertex;
            vertex.position = array(transform.transform_point(vector(vertex.position)));
            vertex.normal = array(normal_matrix.transform(vector(vertex.normal)));
            let tangent = transform
                .transform_direction(Vec3::new(
                    vertex.tangent[0],
                    vertex.tangent[1],
                    vertex.tangent[2],
                ))
                .normalized();
            vertex.tangent = [tangent.x, tangent.y, tangent.z, vertex.tangent[3]];
            vertex
        })
        .collect();
    mesh.submeshes
        .iter()
        .flat_map(|submesh| {
            let material = submesh.material.map(|i| i + material_offset);
            let first = submesh.first_index as usize;
            let end = first + submesh.index_count as usize;
            let vertices = &vertices;
            mesh.indices[first..end]
                .chunks_exact(3)
                .filter_map(move |tri| {
                    Polygon::triangle(
                        [
                            vertices[tri[0] as usize],
                            vertices[tri[1] as usize],
                            vertices[tri[2] as usize],
                        ],
                        material,
                    )
                })
        })
        .collect()
}

/// Canonicalize almost identical intersection points without merging their UV
/// and normal attributes. BSP pieces of a cut often compute the same endpoint
/// along different edges, with slightly different floating-point rounding.
fn weld_polygon_positions(polygons: &mut [Polygon]) {
    use std::collections::HashMap;
    let mut grid: HashMap<[i64; 3], Vec<[f32; 3]>> = HashMap::new();
    for vertex in polygons
        .iter_mut()
        .flat_map(|polygon| &mut polygon.vertices)
    {
        let point = vertex.position;
        let cell = point.map(|v| (v as f64 / EPSILON as f64).floor() as i64);
        let mut nearest = None;
        let mut distance = EPSILON * EPSILON;
        for dx in -1_i64..=1 {
            for dy in -1_i64..=1 {
                for dz in -1_i64..=1 {
                    let key = [
                        cell[0].saturating_add(dx),
                        cell[1].saturating_add(dy),
                        cell[2].saturating_add(dz),
                    ];
                    if let Some(points) = grid.get(&key) {
                        for &candidate in points {
                            let d = vector(point).sub(vector(candidate)).length_squared();
                            if d <= distance {
                                nearest = Some(candidate);
                                distance = d;
                            }
                        }
                    }
                }
            }
        }
        if let Some(nearest) = nearest {
            vertex.position = nearest;
        } else {
            grid.entry(cell).or_default().push(point);
        }
    }
    for polygon in polygons {
        polygon.vertices.dedup_by(|a, b| a.position == b.position);
        if polygon.vertices.len() >= 2
            && polygon.vertices[0].position == polygon.vertices[polygon.vertices.len() - 1].position
        {
            polygon.vertices.pop();
        }
    }
}

/// BSP clipping subdivides faces independently. Insert vertices that lie
/// along adjacent polygon edges so welded geometry has matching edge segments.
fn stitch_edges(polygons: &mut [Polygon]) -> MeshResult<()> {
    let mut points: Vec<[f32; 3]> = polygons
        .iter()
        .flat_map(|polygon| polygon.vertices.iter().map(|vertex| vertex.position))
        .collect();
    if points.len() > MAX_POLYGONS * 6 {
        return Err(complexity_error());
    }
    points.sort_by(|a, b| {
        a[0].total_cmp(&b[0])
            .then_with(|| a[1].total_cmp(&b[1]))
            .then_with(|| a[2].total_cmp(&b[2]))
    });
    points.dedup();
    let sorted: [Vec<_>; 3] = std::array::from_fn(|axis| {
        let mut points = points.clone();
        points.sort_by(|a, b| a[axis].total_cmp(&b[axis]));
        points
    });
    let mut budget = MAX_POLYGONS * 100;
    for polygon in polygons {
        let mut vertices = Vec::new();
        for i in 0..polygon.vertices.len() {
            let a = polygon.vertices[i];
            let b = polygon.vertices[(i + 1) % polygon.vertices.len()];
            vertices.push(a);
            let delta = vector(b.position).sub(vector(a.position));
            let length_squared = delta.length_squared();
            if length_squared <= EPSILON * EPSILON {
                continue;
            }
            let axis = (0..3)
                .max_by(|&i, &j| array(delta)[i].abs().total_cmp(&array(delta)[j].abs()))
                .unwrap_or(0);
            let low = a.position[axis].min(b.position[axis]) - EPSILON;
            let high = a.position[axis].max(b.position[axis]) + EPSILON;
            let points = &sorted[axis];
            let start = points.partition_point(|point| point[axis] < low);
            let end = points.partition_point(|point| point[axis] <= high);
            if end - start > budget {
                return Err(complexity_error());
            }
            budget -= end - start;
            let mut splits = Vec::new();
            for &point in &points[start..end] {
                let offset = vector(point).sub(vector(a.position));
                let t = offset.dot(delta) / length_squared;
                if t <= 0.0
                    || t >= 1.0
                    || offset.length_squared() <= EPSILON * EPSILON
                    || vector(point).sub(vector(b.position)).length_squared() <= EPSILON * EPSILON
                {
                    continue;
                }
                if offset.sub(delta.scale(t)).length_squared() <= EPSILON * EPSILON {
                    splits.push((t, point));
                }
            }
            splits.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut previous = a.position;
            for (t, point) in splits {
                if vector(point).sub(vector(previous)).length_squared() <= EPSILON * EPSILON {
                    continue;
                }
                let mut vertex = interpolate(a, b, t);
                vertex.position = point;
                vertices.push(vertex);
                previous = point;
            }
        }
        polygon.vertices = vertices;
    }
    Ok(())
}

fn polygon_center(vertices: &[Vertex]) -> Vertex {
    let mut center = vertices[0];
    for (index, &vertex) in vertices.iter().enumerate().skip(1) {
        center = interpolate(center, vertex, 1.0 / (index + 1) as f32);
    }
    center
}

/// The second operand's transform is expressed in the first mesh's coordinates.
pub(crate) fn boolean(
    a: &MeshHandle,
    b: &MeshHandle,
    operation: Operation,
    position: Vec3,
    rotation: Vec3,
    scale: Vec3,
) -> MeshResult<MeshHandle> {
    if ![
        position.x, position.y, position.z, rotation.x, rotation.y, rotation.z, scale.x, scale.y,
        scale.z,
    ]
    .iter()
    .all(|v| v.is_finite())
        || scale.x <= 0.0
        || scale.y <= 0.0
        || scale.z <= 0.0
    {
        return Err(MeshError::InvalidData(
            "CSG transform must be finite with positive scale".into(),
        ));
    }
    let a = a.snapshot()?.mesh;
    let b = b.snapshot()?.mesh;
    if a.armature.is_some() || b.armature.is_some() {
        return Err(MeshError::UnsupportedFormat(
            "CSG requires static meshes".into(),
        ));
    }
    if a.indices.len() / 3 + b.indices.len() / 3 > MAX_POLYGONS {
        return Err(complexity_error());
    }
    let left = polygons(&a, Mat4::identity(), 0);
    let right = polygons(&b, Mat4::trs(position, rotation, scale), a.materials.len());
    let mut materials = a.materials.clone();
    materials.extend(b.materials.iter().cloned());

    let mut result = Vec::new();
    if left.is_empty() || right.is_empty() {
        match operation {
            Operation::Union => {
                result.extend(left);
                result.extend(right);
            }
            Operation::Difference => result.extend(left),
            Operation::Intersection => {}
        }
    } else {
        let mut budget = MAX_POLYGONS * 20;
        let mut left_bsp = Bsp::default();
        let mut right_bsp = Bsp::default();
        left_bsp.build(left, 0, &mut budget)?;
        right_bsp.build(right, 0, &mut budget)?;
        match operation {
            Operation::Union => {
                left_bsp.clip_to(&right_bsp, &mut budget)?;
                right_bsp.clip_to(&left_bsp, &mut budget)?;
                right_bsp.invert();
                right_bsp.clip_to(&left_bsp, &mut budget)?;
                right_bsp.invert();
            }
            Operation::Difference => {
                left_bsp.invert();
                left_bsp.clip_to(&right_bsp, &mut budget)?;
                right_bsp.clip_to(&left_bsp, &mut budget)?;
                right_bsp.invert();
                right_bsp.clip_to(&left_bsp, &mut budget)?;
                right_bsp.invert();
            }
            Operation::Intersection => {
                left_bsp.invert();
                right_bsp.clip_to(&left_bsp, &mut budget)?;
                right_bsp.invert();
                left_bsp.clip_to(&right_bsp, &mut budget)?;
                right_bsp.clip_to(&left_bsp, &mut budget)?;
            }
        }
        let mut remaining = Vec::new();
        right_bsp.collect(&mut remaining);
        left_bsp.build(remaining, 0, &mut budget)?;
        if operation != Operation::Union {
            left_bsp.invert();
        }
        left_bsp.collect(&mut result);
    }

    weld_polygon_positions(&mut result);
    result.retain(|polygon| polygon.vertices.len() >= 3);
    stitch_edges(&mut result)?;
    result.sort_by_key(|polygon| polygon.material);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let mut submeshes: Vec<Submesh> = Vec::new();
    for polygon in result {
        let first = indices.len() as u32;
        // A centroid fan preserves every subdivided boundary edge, even when
        // several consecutive vertices are collinear.
        let center = polygon_center(&polygon.vertices);
        let count = polygon.vertices.len();
        let triangles = if count == 3 { 1 } else { count };
        for i in 0..triangles {
            let triangle = if count == 3 {
                [
                    polygon.vertices[0],
                    polygon.vertices[1],
                    polygon.vertices[2],
                ]
            } else {
                [
                    center,
                    polygon.vertices[i],
                    polygon.vertices[(i + 1) % count],
                ]
            };
            if Polygon::triangle(triangle, polygon.material).is_none() {
                continue;
            }
            if vertices.len() >= MAX_POLYGONS * 6 {
                return Err(complexity_error());
            }
            let start = vertices.len() as u32;
            vertices.extend(triangle);
            indices.extend([start, start + 1, start + 2]);
        }
        let count = indices.len() as u32 - first;
        if count == 0 {
            continue;
        }
        if let Some(last) = submeshes
            .last_mut()
            .filter(|s| s.material == polygon.material)
        {
            last.index_count += count;
        } else {
            submeshes.push(Submesh {
                name: "CSG".into(),
                first_index: first,
                index_count: count,
                material: polygon.material,
            });
        }
    }
    MeshHandle::new(MeshData::new(
        "CSG", vertices, indices, submeshes, materials, false,
    )?)
}

/// A single editable primitive brush, cached across viewport and runtime draws.
#[derive(Clone, Debug)]
pub(crate) struct Brush {
    pub operation: Operation,
    pub primitive: String,
    pub position: Vec3,
    pub rotation: Vec3,
    pub scale: Vec3,
}

impl Brush {
    pub(crate) fn cache_key(&self) -> String {
        format!(
            "csg:{:?}:{}:{:?}:{:?}:{:?}",
            self.operation,
            self.primitive,
            array(self.position).map(f32::to_bits),
            array(self.rotation).map(f32::to_bits),
            array(self.scale).map(f32::to_bits)
        )
    }

    pub(crate) fn apply(&self, base: &MeshHandle) -> MeshResult<MeshHandle> {
        use std::collections::VecDeque;
        use std::sync::{Mutex, OnceLock};
        type CacheEntry = ((usize, u64, String), MeshHandle, MeshResult<MeshHandle>);
        static CACHE: OnceLock<Mutex<VecDeque<CacheEntry>>> = OnceLock::new();
        let key = (base.identity(), base.revision()?, self.cache_key());
        let cache = CACHE.get_or_init(Default::default);
        {
            let cache = cache.lock().map_err(|_| MeshError::LockPoisoned)?;
            if let Some((_, _, result)) = cache.iter().find(|(entry, _, _)| *entry == key) {
                return result.clone();
            }
        }
        let operand = super::primitive_mesh(
            &self.primitive,
            super::PrimitiveOptions {
                segments: 16,
                rings: 8,
                ..Default::default()
            },
        )?;
        let result = boolean(
            base,
            &operand,
            self.operation,
            self.position,
            self.rotation,
            self.scale,
        );
        let mut cache = cache.lock().map_err(|_| MeshError::LockPoisoned)?;
        if cache.len() >= 32 {
            cache.pop_front();
        }
        cache.push_back((key, base.clone(), result.clone()));
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn volume(mesh: &MeshHandle) -> f32 {
        let snapshot = mesh.snapshot().unwrap();
        snapshot
            .mesh
            .indices
            .chunks_exact(3)
            .map(|tri| {
                let [a, b, c] = std::array::from_fn(|i| {
                    vector(snapshot.mesh.vertices[tri[i] as usize].position)
                });
                a.dot(b.cross(c)) / 6.0
            })
            .sum::<f32>()
            .abs()
    }

    fn closed_edges(mesh: &MeshHandle) -> bool {
        use std::collections::HashMap;
        let snapshot = mesh.snapshot().unwrap();
        let mesh = &snapshot.mesh;
        let mut edges = HashMap::new();
        let point = |index: u32| {
            mesh.vertices[index as usize]
                .position
                .map(|v| (v / EPSILON).round() as i32)
        };
        for tri in mesh.indices.chunks_exact(3) {
            for i in 0..3 {
                let a = point(tri[i]);
                let b = point(tri[(i + 1) % 3]);
                if a == b {
                    continue;
                }
                let (key, sign) = if a < b { ((a, b), 1) } else { ((b, a), -1) };
                *edges.entry(key).or_insert(0) += sign;
            }
        }
        edges.values().all(|&count| count == 0)
    }

    #[test]
    fn cylinder_brush_cuts_a_closed_hole_and_can_be_used_again() {
        let cube = super::super::primitive_mesh(
            "cube",
            super::super::PrimitiveOptions {
                size: [3.0, 2.4, 0.8],
                ..Default::default()
            },
        )
        .unwrap();
        let cylinder = super::super::primitive_mesh(
            "cylinder",
            super::super::PrimitiveOptions {
                segments: 16,
                ..Default::default()
            },
        )
        .unwrap();
        let result = boolean(
            &cube,
            &cylinder,
            Operation::Difference,
            Vec3::ZERO,
            Vec3::new(90.0, 0.0, 0.0),
            Vec3::new(1.6, 2.0, 1.6),
        )
        .unwrap();
        assert!(volume(&result) < volume(&cube));
        assert!(volume(&result) > 1.0);
        assert!(closed_edges(&result));
        let clipped = boolean(
            &result,
            &cube,
            Operation::Intersection,
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::ZERO,
            Vec3::new(1.0, 1.0, 1.0),
        )
        .unwrap();
        assert!(volume(&clipped) < volume(&result));
        assert!(closed_edges(&clipped));
    }

    #[test]
    fn cube_boolean_volumes_and_empty_intersection() {
        let cube = super::super::primitive_mesh("cube", Default::default()).unwrap();
        let scale = Vec3::new(1.0, 1.0, 1.0);
        for (operation, expected) in [
            (Operation::Union, 1.5),
            (Operation::Difference, 0.5),
            (Operation::Intersection, 0.5),
        ] {
            let result = boolean(
                &cube,
                &cube,
                operation,
                Vec3::new(0.5, 0.0, 0.0),
                Vec3::ZERO,
                scale,
            )
            .unwrap();
            assert!(
                (volume(&result) - expected).abs() < 1e-4,
                "{operation:?}: {}",
                volume(&result)
            );
            result.snapshot().unwrap().mesh.validate().unwrap();
            assert!(
                closed_edges(&result),
                "{operation:?} has unmatched boundary edges"
            );
        }
        let result = boolean(
            &cube,
            &cube,
            Operation::Intersection,
            Vec3::new(3.0, 0.0, 0.0),
            Vec3::ZERO,
            scale,
        )
        .unwrap();
        assert!(result.snapshot().unwrap().mesh.indices.is_empty());
    }
}

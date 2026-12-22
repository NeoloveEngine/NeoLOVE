//! Box-mapped texture coordinates for materials with
//! [`MaterialBoxMapping`](crate::mesh::MaterialBoxMapping).
//!
//! Both backends sample textures through mesh UVs, so box mapping is applied
//! before a draw reaches them: the command's mesh is swapped for a derived
//! copy whose UVs and tangents come from the object's scaled local position.
//! Each triangle projects along the dominant axis of its own face normal, so
//! flat faces never stretch. Derived meshes are cached by source mesh,
//! revision, object scale and tile sizes, so a static scene builds each one
//! once.

use std::cell::RefCell;
use std::hash::{Hash, Hasher};

use crate::mesh::{MeshData, MeshHandle, Submesh, Vertex};

use super::{Mat4, Mesh3DCommand};
use crate::generation_cache::GenerationCache;

/// Vertices kept for reuse per thread. Parts missing from the cache are mapped and
/// uploaded again every frame.
const CACHE_VERTICES: usize = 4 * 1024 * 1024;
/// Scale is quantized so tiny float noise from transforms still hits the cache.
const SCALE_QUANTUM: f32 = 1.0e-4;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct CacheKey {
    mesh: u64,
    revision: u64,
    scale: [i64; 3],
    tiles: u64,
}

thread_local! {
    static CACHE: RefCell<GenerationCache<CacheKey, MeshHandle>> = RefCell::new(GenerationCache::new(CACHE_VERTICES));
}

/// The world-space length of each local axis of a model matrix.
pub(crate) fn model_axis_scale(model: &Mat4) -> [f32; 3] {
    std::array::from_fn(|column| {
        let x = model.values[0][column];
        let y = model.values[1][column];
        let z = model.values[2][column];
        (x * x + y * y + z * z).sqrt()
    })
}

/// Swap the command's mesh for a box-mapped copy when any material it draws
/// with asks for box mapping. Commands without such a material, skinned
/// meshes, and meshes that fail to rebuild are left untouched.
pub(crate) fn apply_box_mapping(command: &mut Mesh3DCommand) {
    // Every drawn mesh comes through here and almost none are box mapped.
    let mapped = |material: &crate::mesh::MeshMaterial| material.box_mapping.is_some();
    let overridden = command.materials.iter().flatten().any(|material| {
        material
            .snapshot()
            .is_ok_and(|snapshot| mapped(&snapshot.material))
    });
    if !overridden
        && !command
            .mesh
            .with_read(|mesh, _| mesh.materials.iter().any(mapped))
            .unwrap_or(false)
    {
        return;
    }
    let Ok(materials) = command.resolved_materials() else {
        return;
    };
    let tiles: Vec<Option<[f32; 2]>> = materials
        .iter()
        .map(|material| {
            material
                .as_ref()
                .and_then(|material| material.box_mapping)
                .map(|mapping| mapping.sanitized_tile())
        })
        .collect();
    if tiles.iter().all(Option::is_none) {
        return;
    }
    let first_override = command.materials.first().is_some_and(Option::is_some);
    let scale = model_axis_scale(&command.model).map(|value| {
        if value.is_finite() && value > 1.0e-6 {
            value
        } else {
            1.0
        }
    });
    // The geometry identity is a process-unique counter, unlike the handle's
    // address, which a new mesh can reuse after an old one is freed (an edited
    // OBJ reloading, say) and would then hit the old mesh's cache entry.
    let Ok(snapshot) = command.mesh.snapshot() else {
        return;
    };
    let revision = snapshot.revision;
    let geometry = snapshot.geometry_identity;
    drop(snapshot);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for tile in &tiles {
        tile.map(|tile| tile.map(f32::to_bits)).hash(&mut hasher);
    }
    first_override.hash(&mut hasher);
    let key = CacheKey {
        mesh: geometry,
        revision,
        scale: scale.map(|value| (value / SCALE_QUANTUM).round() as i64),
        tiles: hasher.finish(),
    };
    if let Some(mesh) = CACHE.with(|cache| cache.borrow_mut().get(&key)) {
        command.mesh = mesh;
        return;
    }
    let derived = command
        .mesh
        .with_read(|mesh, _| box_mapped_mesh(mesh, &tiles, first_override, scale))
        .ok()
        .flatten();
    let Some(derived) = derived.and_then(|mesh| MeshHandle::new(mesh).ok()) else {
        return;
    };
    CACHE.with(|cache| {
        let vertices = derived
            .with_read(|mesh, _| mesh.vertices.len())
            .unwrap_or_default();
        cache
            .borrow_mut()
            .insert(key, derived.clone(), vertices + 64);
    });
    command.mesh = derived;
}

/// Box-projected UV and tangent for one corner of a triangle whose scaled
/// face normal is `normal`.
fn box_uv(position: [f32; 3], normal: [f32; 3], tile: [f32; 2]) -> ([f32; 2], [f32; 4]) {
    let abs = normal.map(f32::abs);
    // Walls read upright: V runs down the world Y axis on X and Z faces.
    let (u, v, tangent, bitangent) = if abs[1] >= abs[0] && abs[1] >= abs[2] {
        let sign = if normal[1] >= 0.0 { 1.0 } else { -1.0 };
        (
            position[0],
            position[2] * sign,
            [1.0, 0.0, 0.0],
            [0.0, 0.0, sign],
        )
    } else if abs[0] >= abs[2] {
        let sign = if normal[0] >= 0.0 { 1.0 } else { -1.0 };
        (
            -position[2] * sign,
            -position[1],
            [0.0, 0.0, -sign],
            [0.0, -1.0, 0.0],
        )
    } else {
        let sign = if normal[2] >= 0.0 { 1.0 } else { -1.0 };
        (
            position[0] * sign,
            -position[1],
            [sign, 0.0, 0.0],
            [0.0, -1.0, 0.0],
        )
    };
    // Handedness makes `cross(normal, tangent) * w` follow +V.
    let unit_normal = {
        let length = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2])
            .sqrt()
            .max(1.0e-12);
        normal.map(|value| value / length)
    };
    let cross = [
        unit_normal[1] * tangent[2] - unit_normal[2] * tangent[1],
        unit_normal[2] * tangent[0] - unit_normal[0] * tangent[2],
        unit_normal[0] * tangent[1] - unit_normal[1] * tangent[0],
    ];
    let along = cross[0] * bitangent[0] + cross[1] * bitangent[1] + cross[2] * bitangent[2];
    let handedness = if along >= 0.0 { 1.0 } else { -1.0 };
    (
        [u / tile[0], v / tile[1]],
        [tangent[0], tangent[1], tangent[2], handedness],
    )
}

fn box_mapped_mesh(
    mesh: &MeshData,
    tiles: &[Option<[f32; 2]>],
    first_override: bool,
    scale: [f32; 3],
) -> Option<MeshData> {
    // Skinned vertices move every frame; their authored UVs stay.
    if mesh.armature.is_some() {
        return None;
    }
    let mut vertices = Vec::with_capacity(mesh.indices.len());
    let mut indices = Vec::with_capacity(mesh.indices.len());
    let mut submeshes = Vec::with_capacity(mesh.submeshes.len());
    for submesh in &mesh.submeshes {
        let first = submesh.first_index as usize;
        let end = first.checked_add(submesh.index_count as usize)?;
        let source = mesh.indices.get(first..end)?;
        let slot = submesh.material.or(first_override.then_some(0));
        let tile = slot.and_then(|slot| tiles.get(slot).copied().flatten());
        let first_index = u32::try_from(indices.len()).ok()?;
        for triangle in source.chunks_exact(3) {
            let corners: [Vertex; 3] = [
                *mesh.vertices.get(triangle[0] as usize)?,
                *mesh.vertices.get(triangle[1] as usize)?,
                *mesh.vertices.get(triangle[2] as usize)?,
            ];
            let Some(tile) = tile else {
                for vertex in corners {
                    indices.push(u32::try_from(vertices.len()).ok()?);
                    vertices.push(vertex);
                }
                continue;
            };
            let scaled = corners.map(|vertex| {
                std::array::from_fn::<f32, 3, _>(|axis| vertex.position[axis] * scale[axis])
            });
            let edge_a = std::array::from_fn::<f32, 3, _>(|axis| scaled[1][axis] - scaled[0][axis]);
            let edge_b = std::array::from_fn::<f32, 3, _>(|axis| scaled[2][axis] - scaled[0][axis]);
            let mut face = [
                edge_a[1] * edge_b[2] - edge_a[2] * edge_b[1],
                edge_a[2] * edge_b[0] - edge_a[0] * edge_b[2],
                edge_a[0] * edge_b[1] - edge_a[1] * edge_b[0],
            ];
            // Degenerate triangles fall back to their first vertex normal.
            if face.iter().all(|value| value.abs() <= 1.0e-12) {
                face = std::array::from_fn(|axis| corners[0].normal[axis] / scale[axis]);
            }
            for (vertex, position) in corners.into_iter().zip(scaled) {
                let (uv, tangent) = box_uv(position, face, tile);
                indices.push(u32::try_from(vertices.len()).ok()?);
                vertices.push(Vertex {
                    uv,
                    tangent,
                    ..vertex
                });
            }
        }
        submeshes.push(Submesh {
            name: submesh.name.clone(),
            first_index,
            index_count: u32::try_from(indices.len()).ok()? - first_index,
            material: submesh.material,
        });
    }
    MeshData::new(
        mesh.name.clone(),
        vertices,
        indices,
        submeshes,
        mesh.materials.clone(),
        false,
    )
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_uvs_tile_in_world_units_and_keep_walls_upright() {
        // A +Z wall: U grows with X, V grows downward.
        let (uv, tangent) = box_uv([2.0, 1.0, 0.5], [0.0, 0.0, 1.0], [4.0, 2.0]);
        assert_eq!(uv, [0.5, -0.5]);
        assert_eq!(&tangent[..3], &[1.0, 0.0, 0.0]);
        // The bitangent (normal x tangent * w) must point down -Y with V.
        assert_eq!(tangent[3], -1.0);
        // A floor: U along X, V along Z.
        let (uv, _) = box_uv([3.0, 0.0, 1.0], [0.0, 1.0, 0.0], [1.0, 1.0]);
        assert_eq!(uv, [3.0, 1.0]);
        // A -X wall mirrors U so textures do not read backwards.
        let (uv, _) = box_uv([0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], [1.0, 1.0]);
        assert_eq!(uv[0], 1.0);
    }

    #[test]
    fn scaled_cubes_get_more_repeats_instead_of_stretching() {
        use crate::mesh::{MaterialBoxMapping, MaterialHandle, MeshMaterial};
        let mesh = crate::mesh::primitive_mesh("cube", Default::default()).expect("cube primitive");
        let material = MaterialHandle::new(MeshMaterial {
            box_mapping: Some(MaterialBoxMapping { tile: [1.0, 1.0] }),
            ..MeshMaterial::default()
        })
        .expect("material");
        let camera = super::super::Camera3D::default();
        let mut command = Mesh3DCommand {
            mesh: mesh.clone(),
            model: Mat4::scale(super::super::Vec3::new(8.0, 1.0, 2.0)),
            view_projection: camera.view_projection(1.0),
            camera_position: camera.position,
            tint: crate::platform::Color::WHITE,
            texture: None,
            materials: vec![Some(material)],
            surface_shader: Default::default(),
            shader: None,
            double_sided: false,
            casts_shadows: true,
            receives_shadows: true,
            filter: None,
        };
        apply_box_mapping(&mut command);
        assert_ne!(command.mesh.identity(), mesh.identity());
        let span = command
            .mesh
            .with_read(|data, _| {
                let us = data.vertices.iter().map(|vertex| vertex.uv[0]);
                let min = us.clone().fold(f32::INFINITY, f32::min);
                let max = us.fold(f32::NEG_INFINITY, f32::max);
                max - min
            })
            .expect("read");
        // 8 units wide at 1 unit per repeat: 8 repeats across the long faces.
        assert!((span - 8.0).abs() < 1.0e-3, "span {span}");
        // A second draw of the same size reuses the cached copy.
        let first = command.mesh.identity();
        command.mesh = mesh;
        apply_box_mapping(&mut command);
        assert_eq!(command.mesh.identity(), first);
    }
}

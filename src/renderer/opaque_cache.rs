//! Reuse only the opaque layer. Custom fragments, billboards, UI, and
//! post-processing still run every frame and use the restored depth buffer.
use super::*;
use crate::render3d::{Light3D, Mat4, SurfaceShader, Vec3};

#[derive(PartialEq)]
struct MeshKey {
    geometry: Geometry,
    model: Mat4,
    projection: Mat4,
    camera: Vec3,
    tint: Color,
    surface: SurfaceShader,
    custom: bool,
    casts: bool,
    receives: bool,
    double_sided: bool,
    materials: Vec<Option<Arc<crate::mesh::MeshMaterial>>>,
}

// Hold the immutable snapshot so allocator address reuse cannot produce a hit.
struct Geometry(Arc<crate::mesh::MeshData>);
impl PartialEq for Geometry {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(PartialEq)]
pub(super) struct Key {
    meshes: Vec<MeshKey>,
    lights: Vec<Light3D>,
    fog: Option<crate::environment3d::Fog3D>,
    ao: Option<crate::environment3d::AmbientOcclusion3D>,
}

impl Key {
    pub(super) fn capture<'a>(
        commands: impl Iterator<Item = &'a DrawCommand>,
        lights: &[Light3D],
        fog: Option<crate::environment3d::Fog3D>,
        ao: Option<crate::environment3d::AmbientOcclusion3D>,
    ) -> Option<Self> {
        let mut meshes = Vec::new();
        for command in commands {
            let DrawCommand::Mesh3D(m) = command else {
                continue;
            };
            // Mutable image bindings and blended materials require fresh
            // sampling or sorting. Leave these scenes on the normal path.
            if m.texture.is_some() || m.tint.a != 255 {
                return None;
            }
            let materials = m.resolved_materials().ok()?;
            if materials.iter().flatten().any(|mat| {
                mat.alpha_mode != crate::mesh::AlphaMode::Opaque
                    || mat.base_color[3] != 1.0
                    || mat.base_color_texture.is_some()
                    || mat.normal_texture.is_some()
                    || mat.emissive_texture.is_some()
                    || mat.metallic_roughness_texture.is_some()
            }) {
                return None;
            }
            meshes.push(MeshKey {
                geometry: Geometry(m.mesh.snapshot().ok()?.mesh),
                model: m.model,
                projection: m.view_projection,
                camera: m.camera_position,
                tint: m.tint,
                surface: m.surface_shader,
                custom: m.shader.is_some(),
                casts: m.casts_shadows,
                receives: m.receives_shadows,
                double_sided: m.double_sided,
                materials,
            });
        }
        meshes.iter().any(|m| !m.custom).then(|| Self {
            meshes,
            lights: lights.to_vec(),
            fog,
            ao,
        })
    }
}

#[derive(Default)]
pub(super) struct Cache {
    pub(super) key: Option<Key>,
    pixels: Vec<u8>,
    depth: Vec<f32>,
    spans: Option<Vec<std::ops::Range<usize>>>,
    bounds: Option<(u32, u32, u32, u32)>,
}

impl SoftwareRenderer {
    pub(super) fn restore_opaque(&mut self) -> bool {
        let cache = &self.opaque_cache;
        if cache.depth.is_empty() {
            return false;
        }
        if self.depth.len() != cache.depth.len() {
            return false;
        }
        self.depth.copy_from_slice(&cache.depth);
        self.three_d_aa_bounds = cache.bounds;
        // Copy only covered runs, leaving the current background untouched.
        if let Some(spans) = &cache.spans {
            for span in spans {
                self.pixels[span.clone()].copy_from_slice(&cache.pixels[span.clone()]);
            }
            return true;
        }
        // Highly fragmented coverage uses the original depth mask.
        for ((out, saved), z) in self
            .pixels
            .chunks_exact_mut(4)
            .zip(cache.pixels.chunks_exact(4))
            .zip(&cache.depth)
        {
            if z.is_finite() {
                out.copy_from_slice(saved);
            }
        }
        true
    }

    pub(super) fn save_opaque(&mut self) {
        self.opaque_cache.pixels.clone_from(&self.pixels);
        self.opaque_cache.depth.clone_from(&self.depth);
        self.opaque_cache.bounds = self.three_d_aa_bounds;
        self.opaque_cache.spans = None;
        let mut spans = Vec::new();
        let mut offset = 0;
        for run in self.depth.chunk_by(|a, b| a.is_finite() == b.is_finite()) {
            let end = offset + run.len() * 4;
            if run[0].is_finite() {
                if spans.len() >= self.depth.len() / 32 {
                    return;
                }
                spans.push(offset..end);
            }
            offset = end;
        }
        self.opaque_cache.spans = Some(spans);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_frames_match_and_tint_changes_invalidate() {
        let platform = crate::platform::new_shared_platform_state();
        let mut renderer = SoftwareRenderer::new(256, 256);
        let camera = crate::render3d::Camera3D::default();
        let mut mesh = crate::render3d::Mesh3DCommand {
            mesh: crate::mesh::primitive_mesh("cube", Default::default()).unwrap(),
            model: Mat4::translation(Vec3::new(0., 0., 2.)),
            view_projection: camera.view_projection(1.),
            camera_position: camera.position,
            tint: Color::rgba(255, 255, 255, 255),
            texture: None,
            materials: vec![],
            surface_shader: Default::default(),
            shader: None,
            double_sided: true,
            casts_shadows: true,
            receives_shadows: true,
            filter: None,
        };
        let commands = [DrawCommand::Mesh3D(mesh.clone())];
        renderer.render_commands(&platform, &commands).unwrap();
        let original = renderer.pixels.clone();
        renderer.render_commands(&platform, &commands).unwrap();
        assert!(!renderer.opaque_cache.depth.is_empty());
        renderer.render_commands(&platform, &commands).unwrap();
        assert_eq!(renderer.pixels(), original.as_slice());
        mesh.tint = Color::rgba(255, 0, 0, 255);
        renderer
            .render_commands(&platform, &[DrawCommand::Mesh3D(mesh)])
            .unwrap();
        assert!(renderer.opaque_cache.depth.is_empty());
        assert!(renderer.pixels() != original.as_slice());
    }
}

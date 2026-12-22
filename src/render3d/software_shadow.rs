//! Bounded depth maps for software and ordinary Web meshes.
use super::*;
use crate::renderer::DrawCommand;

const SIZE: usize = 512;

pub(crate) struct SoftwareShadow {
    maps: Vec<DepthMap>,
}

struct DepthMap {
    config: ShadowMap3D,
    depth: Vec<f32>,
}

enum Coverage {
    Opaque,
    Mask {
        factor: f32,
        cutoff: f32,
        texture: Option<Arc<RgbaImage>>,
    },
    Transparent,
}

impl Coverage {
    fn from_material(
        material: &MeshMaterial,
        explicit: Option<&ImageHandle>,
    ) -> Result<Self, String> {
        Ok(match material.alpha_mode {
            crate::mesh::AlphaMode::Opaque => Self::Opaque,
            crate::mesh::AlphaMode::Blend => {
                let texture = crate::renderer::software_image_pixels(explicit.or_else(|| {
                    material
                        .base_color_texture
                        .as_ref()
                        .and_then(|binding| binding.image.as_ref())
                }))?;
                if material.base_color[3] >= 1.0
                    && texture.is_none_or(|image| image.pixels().all(|pixel| pixel[3] == 255))
                {
                    Self::Opaque
                } else {
                    Self::Transparent
                }
            }
            crate::mesh::AlphaMode::Mask => Self::Mask {
                factor: material.base_color[3],
                cutoff: material.alpha_cutoff,
                texture: crate::renderer::software_image_pixels(explicit.or_else(|| {
                    material
                        .base_color_texture
                        .as_ref()
                        .and_then(|binding| binding.image.as_ref())
                }))?,
            },
        })
    }
}

impl SoftwareShadow {
    pub fn build<'a>(
        commands: impl Iterator<Item = &'a DrawCommand>,
        lights: &[Light3D],
        camera: Camera3D,
        aspect: f32,
    ) -> Result<Option<Self>, String> {
        let configurations = shadow_maps_3d(lights, camera, aspect, SIZE as u32);
        if configurations[0].is_none() {
            return Ok(None);
        }
        let mut maps: Vec<_> = configurations
            .into_iter()
            .flatten()
            .map(|config| DepthMap {
                config,
                depth: vec![1.0; SIZE * SIZE],
            })
            .collect();
        let mut has_casters = false;
        for command in commands {
            let DrawCommand::Mesh3D(command) = command else {
                continue;
            };
            if !command.casts_shadows || command.tint.a < 255 {
                continue;
            }
            let materials = command
                .resolved_materials()?
                .into_iter()
                .map(|material| {
                    material
                        .as_deref()
                        .map(|material| Coverage::from_material(material, command.texture.as_ref()))
                        .transpose()
                })
                .collect::<Result<Vec<_>, String>>()?;
            let fallback = if crate::renderer::software_image_pixels(command.texture.as_ref())?
                .is_some_and(|image| image.pixels().any(|pixel| pixel[3] < 255))
            {
                Coverage::Transparent
            } else {
                Coverage::Opaque
            };
            let mut draw = command.clone();
            draw.double_sided = true;
            for map in &mut maps {
                draw.view_projection = map.config.projection.view_projection;
                for triangle in project_mesh(&draw, &[])? {
                    let coverage = triangle
                        .material
                        .and_then(|index| materials.get(index))
                        .and_then(Option::as_ref)
                        .unwrap_or(&fallback);
                    if !matches!(coverage, Coverage::Transparent) {
                        map.write(triangle.vertices, coverage);
                        has_casters = true;
                    }
                }
            }
        }
        Ok(has_casters.then_some(Self { maps }))
    }

    pub fn visibility(&self, light: usize, position: Vec3, cosine: f32) -> f32 {
        let mut visibility = 1.0;
        let mut remaining = 1.0;
        let mut point_margin = -1.0;
        for map in self
            .maps
            .iter()
            .filter(|map| map.config.light_index == light)
        {
            if let Some((sample, margin)) = map.visibility(position, cosine) {
                let covered = (1.0 - sample) * map.config.strength;
                if map.config.point_face {
                    if margin > point_margin {
                        point_margin = margin;
                        visibility = 1.0 - covered;
                    }
                } else {
                    let weight = (margin * 10.0).clamp(0.0, 1.0);
                    visibility -= covered * weight * remaining;
                    remaining *= 1.0 - weight;
                    if remaining <= 0.0 {
                        break;
                    }
                }
            }
        }
        visibility.clamp(0.0, 1.0)
    }
}

impl DepthMap {
    fn write(&mut self, vertices: [ProjectedVertex; 3], coverage: &Coverage) {
        let [a, b, c] = vertices.map(|vertex| {
            let [x, y, z] = vertex.ndc;
            [
                (x * 0.5 + 0.5) * SIZE as f32,
                (y * 0.5 + 0.5) * SIZE as f32,
                z,
            ]
        });
        let edge = |p: [f32; 3], q: [f32; 3], x: f32, y: f32| {
            (q[0] - p[0]) * (y - p[1]) - (q[1] - p[1]) * (x - p[0])
        };
        let area = edge(a, b, c[0], c[1]);
        if area.abs() < 1e-6 {
            return;
        }
        let range = |i: usize| {
            (a[i].min(b[i]).min(c[i]) as usize)
                ..(a[i].max(b[i]).max(c[i]).ceil() as usize).min(SIZE)
        };
        for y in range(1) {
            for x in range(0) {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let u = edge(b, c, px, py) / area;
                let v = edge(c, a, px, py) / area;
                let w = 1.0 - u - v;
                if u.min(v).min(w) < -0.00001 {
                    continue;
                }
                let depth = a[2] * u + b[2] * v + c[2] * w;
                let target = &mut self.depth[y * SIZE + x];
                if depth >= *target {
                    continue;
                }
                if let Coverage::Mask {
                    factor,
                    cutoff,
                    texture,
                } = coverage
                {
                    let alpha = texture.as_ref().map_or(1.0, |texture| {
                        let weights = [u, v, w];
                        let weights = std::array::from_fn::<_, 3, _>(|i| {
                            weights[i] / vertices[i].clip_position[3]
                        });
                        let total: f32 = weights.iter().sum();
                        let uv = std::array::from_fn(|axis| {
                            (0..3)
                                .map(|i| weights[i] * vertices[i].uv[axis])
                                .sum::<f32>()
                                / total
                        });
                        crate::renderer::sample_software_texture(texture, uv)[3]
                    });
                    if alpha * factor < *cutoff {
                        continue;
                    }
                }
                *target = depth;
            }
        }
    }

    fn visibility(&self, position: Vec3, cosine: f32) -> Option<(f32, f32)> {
        let [x, y, z, w] = self
            .config
            .projection
            .view_projection
            .transform_vec4([position.x, position.y, position.z, 1.0]);
        if w <= 0.0 {
            return None;
        }
        let (x, y, z) = (x / w, y / w, z / w);
        if x.abs() >= 1.0 || y.abs() >= 1.0 || !(0.0..=1.0).contains(&z) {
            return None;
        }
        let margin = 1.0 - x.abs().max(y.abs());
        let x = (x * 0.5 + 0.5) * SIZE as f32 - 0.5;
        let y = (y * 0.5 + 0.5) * SIZE as f32 - 0.5;
        let slope = (1.0 - cosine * cosine).max(0.0).sqrt() / cosine.max(0.15);
        // The filter compares against texels up to `reach` away, so a sloped
        // receiver needs that much more depth bias or it shadows itself in
        // stripes (acne). Matches the Vulkan shader.
        let reach = 0.5 + self.config.softness.max(0.0);
        let m = self.config.projection.view_projection.values;
        let depth = if m[3][0].abs() + m[3][1].abs() + m[3][2].abs() < 1.0e-6 {
            let length =
                |row: [f32; 4]| (row[0] * row[0] + row[1] * row[1] + row[2] * row[2]).sqrt();
            let texel_world = 2.0 / (SIZE as f32 * length(m[0]).max(1.0e-6));
            z - self.config.bias - slope * reach * texel_world * length(m[2])
        } else {
            z - (self.config.bias + slope * reach * 0.5 / SIZE as f32) / (w * w).max(1.0)
        };
        if self.config.softness <= 0.0 {
            let texel = |pixel: f32| (pixel.round() as i32).clamp(0, SIZE as i32 - 1) as usize;
            let visible = (depth <= self.depth[texel(y) * SIZE + texel(x)]) as u8 as f32;
            return Some((visible, margin));
        }
        // A 3x3 tent of bilinear comparisons spaced `softness` texels apart.
        // Each comparison varies continuously with the sample position, so
        // the penumbra stays smooth at any softness (snapping taps to whole
        // texels made grainy, streaky edges whenever softness wasn't 1).
        let occluded = |tx: f32, ty: f32| -> f32 {
            let (fx, fy) = (tx.floor(), ty.floor());
            let (ax, ay) = (tx - fx, ty - fy);
            let at = |x: f32, y: f32| {
                let col = (x as i32).clamp(0, SIZE as i32 - 1) as usize;
                let row = (y as i32).clamp(0, SIZE as i32 - 1) as usize;
                (depth > self.depth[row * SIZE + col]) as u8 as f32
            };
            let top = at(fx, fy) * (1.0 - ax) + at(fx + 1.0, fy) * ax;
            let bottom = at(fx, fy + 1.0) * (1.0 - ax) + at(fx + 1.0, fy + 1.0) * ax;
            top * (1.0 - ay) + bottom * ay
        };
        const TENT: [f32; 3] = [1.0, 2.0, 1.0];
        let spacing = self.config.softness;
        let mut covered = 0.0;
        for (j, row_weight) in TENT.iter().enumerate() {
            for (i, column_weight) in TENT.iter().enumerate() {
                covered += column_weight
                    * row_weight
                    * occluded(
                        x + (i as f32 - 1.0) * spacing,
                        y + (j as f32 - 1.0) * spacing,
                    );
            }
        }
        Some(((1.0 - covered / 16.0).clamp(0.0, 1.0), margin))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_shadow_casting_meshes_occlude_the_directional_light() {
        let mut light = Light3D {
            kind: LightKind3D::Directional,
            position: Vec3::ZERO,
            direction: Vec3::new(0.0, -1.0, 0.0),
            color: Color::WHITE,
            intensity: 1.0,
            range: 10.0,
            spot_angle_radians: 0.5,
            spot_softness: 0.1,
            spot_inner_angle: -1.0,
            shadow_near_clip: 0.0,
            falloff: 2.0,
            specular_strength: 1.0,
            casts_shadows: true,
            shadow_bias: 0.0005,
            shadow_distance: 100.0,
            shadow_strength: 1.0,
            shadow_softness: 1.0,
        };
        let mut caster = Mesh3DCommand {
            mesh: crate::mesh::primitive_mesh("cube", Default::default()).unwrap(),
            model: Mat4::identity(),
            view_projection: Mat4::identity(),
            camera_position: Vec3::ZERO,
            tint: Color::WHITE,
            texture: None,
            materials: vec![],
            surface_shader: Default::default(),
            shader: None,
            double_sided: false,
            casts_shadows: true,
            receives_shadows: true,
            filter: None,
        };
        let build = |cmd, light| {
            SoftwareShadow::build(
                [DrawCommand::Mesh3D(cmd)].iter(),
                &[light],
                Camera3D::default(),
                1.0,
            )
            .unwrap()
        };
        let map = build(caster.clone(), light).unwrap();
        assert_eq!(map.visibility(0, Vec3::new(0.0, -1.0, 0.0), 1.0), 0.0);
        assert_eq!(map.visibility(0, Vec3::new(0.0, 1.0, 0.0), 1.0), 1.0);
        assert_eq!(map.visibility(0, Vec3::new(2.0, -1.0, 0.0), 1.0), 1.0);
        light.casts_shadows = false;
        assert!(build(caster.clone(), light).is_none());
        light.casts_shadows = true;
        caster.casts_shadows = false;
        assert!(build(caster, light).is_none());
    }
    #[test]
    fn spot_point_and_cutout_shadows_respect_strength_and_material_coverage() {
        let mut spot = Light3D {
            kind: LightKind3D::Spot,
            position: Vec3::new(0.0, 3.0, 0.0),
            direction: Vec3::new(0.0, -1.0, 0.0),
            color: Color::WHITE,
            intensity: 4.0,
            range: 12.0,
            spot_angle_radians: 80.0f32.to_radians(),
            spot_softness: 0.1,
            spot_inner_angle: -1.0,
            shadow_near_clip: 0.0,
            falloff: 2.0,
            specular_strength: 1.0,
            casts_shadows: true,
            shadow_bias: 0.0005,
            shadow_distance: 100.0,
            shadow_strength: 0.6,
            shadow_softness: 0.0,
        };
        let mut caster = Mesh3DCommand {
            mesh: crate::mesh::primitive_mesh("cube", Default::default()).unwrap(),
            model: Mat4::identity(),
            view_projection: Mat4::identity(),
            camera_position: Vec3::ZERO,
            tint: Color::WHITE,
            texture: None,
            materials: vec![],
            surface_shader: Default::default(),
            shader: None,
            double_sided: false,
            casts_shadows: true,
            receives_shadows: true,
            filter: None,
        };
        let build = |cmd, light| {
            SoftwareShadow::build(
                [DrawCommand::Mesh3D(cmd)].iter(),
                &[light],
                Camera3D::default(),
                1.0,
            )
            .unwrap()
            .unwrap()
        };
        let receiver = Vec3::new(0.0, -1.0, 0.0);
        for kind in [LightKind3D::Spot, LightKind3D::Point] {
            spot.kind = kind;
            let map = build(caster.clone(), spot);
            assert!((map.visibility(0, receiver, 1.0) - 0.4).abs() < 0.001);
            assert_eq!(map.visibility(0, Vec3::new(1.7, -1.0, 0.0), 1.0), 1.0);
        }

        let mut material = MeshMaterial::named("cutout");
        material.alpha_mode = crate::mesh::AlphaMode::Mask;
        caster
            .materials
            .push(Some(MaterialHandle::new(material).unwrap()));
        caster.texture = Some(ImageHandle::from_rgba_image(RgbaImage::from_pixel(
            2,
            2,
            image::Rgba([255, 255, 255, 0]),
        )));
        assert_eq!(
            build(caster.clone(), spot).visibility(0, receiver, 1.0),
            1.0
        );
        caster.texture = Some(ImageHandle::from_rgba_image(RgbaImage::from_pixel(
            2,
            2,
            image::Rgba([255, 255, 255, 255]),
        )));
        assert!((build(caster, spot).visibility(0, receiver, 1.0) - 0.4).abs() < 0.001);
    }
}

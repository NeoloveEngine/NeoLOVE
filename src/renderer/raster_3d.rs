//! Independent scanline sets share immutable draw data. Each worker sees the
//! original draw order and exclusively owns its rows of both frame buffers.
use super::*;

struct Scanlines<'a> {
    width: u32,
    height: u32,
    rows: Vec<(&'a mut [u8], &'a mut [f32])>,
    lane: u32,
    stride: u32,
    three_d_aa_bounds: Option<(u32, u32, u32, u32)>,
    shadow_tint_3d: [f32; 3],
}

impl SoftwareRenderer {
    pub(super) fn rasterize_3d(
        &mut self,
        opaque: &[PreparedTriangle],
        transparent: &[PreparedTriangle],
        lights: &[crate::render3d::Light3D],
        fog: Option<crate::environment3d::Fog3D>,
        shadow: Option<&crate::render3d::SoftwareShadow>,
    ) -> Result<(), String> {
        if self.width == 0 || self.height == 0 || (opaque.is_empty() && transparent.is_empty()) {
            return Ok(());
        }
        #[cfg(target_arch = "wasm32")]
        let lanes = 1;
        #[cfg(not(target_arch = "wasm32"))]
        let lanes = if self.depth.len() < 128 * 1024 {
            1
        } else {
            std::thread::available_parallelism().map_or(1, |n| n.get().min(12))
        };
        let mut workers: Vec<_> = (0..lanes)
            .map(|i| Scanlines {
                width: self.width,
                height: self.height,
                rows: Vec::with_capacity((self.height as usize).div_ceil(lanes)),
                lane: i as u32,
                stride: lanes as u32,
                three_d_aa_bounds: self.three_d_aa_bounds,
                shadow_tint_3d: self.shadow_tint_3d,
            })
            .collect();
        let width = self.width as usize;
        for (y, row) in self
            .pixels
            .chunks_exact_mut(width * 4)
            .zip(self.depth.chunks_exact_mut(width))
            .enumerate()
        {
            workers[y % lanes].rows.push(row);
        }
        // Preserve the original light indices for shadow lookup.
        let lights: Vec<_> = lights
            .iter()
            .take(64)
            .map(crate::render3d::PreparedLight3D::prepare)
            .collect();
        let draw = |worker: &mut Scanlines<'_>| {
            worker.draw(opaque, &lights, fog, shadow, true)?;
            worker.draw(transparent, &lights, fog, shadow, false)
        };
        #[cfg(not(target_arch = "wasm32"))]
        if lanes > 1 {
            std::thread::scope(|scope| {
                let (main, others) = workers.split_first_mut().expect("one worker per lane");
                let handles: Vec<_> = others
                    .iter_mut()
                    .map(|worker| scope.spawn(move || draw(worker)))
                    .collect();
                draw(main)?;
                for handle in handles {
                    handle.join().map_err(|_| "3D raster worker panicked")??;
                }
                Ok::<_, String>(())
            })?;
        }
        if lanes == 1 {
            draw(&mut workers[0])?;
        }
        // Bounds are computed before clipping to a worker's rows.
        self.three_d_aa_bounds = workers[0].three_d_aa_bounds;
        Ok(())
    }
}

impl Scanlines<'_> {
    fn draw(
        &mut self,
        triangles: &[PreparedTriangle],
        lights_3d: &[crate::render3d::PreparedLight3D],
        fog: Option<crate::environment3d::Fog3D>,
        shadow: Option<&crate::render3d::SoftwareShadow>,
        write_depth: bool,
    ) -> Result<(), String> {
        let mut registers = Vec::new();
        // Reuse the interpreter and image snapshots across adjacent triangles
        // without disturbing the back-to-front order of translucent surfaces.
        for group in triangles.chunk_by(|a, b| match (&a.fragment, &b.fragment) {
            (Some(left), Some(right)) => Arc::ptr_eq(left, right),
            (None, None) => true,
            _ => false,
        }) {
            let mut shader = group[0]
                .fragment
                .as_ref()
                .map(|binding| {
                    binding.shader.prepare_software(
                        &mut registers,
                        binding
                            .texture
                            .as_ref()
                            .map(|image| (image, binding.filter)),
                    )
                })
                .transpose()?;
            for draw in group {
                self.rasterize_projected_triangle(
                    &draw.triangle,
                    draw.texture.as_ref(),
                    draw.material.as_deref(),
                    draw.tint,
                    draw.camera,
                    if draw.lit { lights_3d } else { &[] },
                    draw.environment.as_deref(),
                    if draw.fragment.is_some() { None } else { fog },
                    draw.ambient_occlusion,
                    &draw.occluders,
                    draw.grid_frame.as_ref(),
                    shadow.filter(|_| draw.receives_shadows),
                    draw.surface,
                    shader.as_mut(),
                    write_depth,
                )?;
            }
        }
        Ok(())
    }
    fn include_3d_aa_bounds(&mut self, min_x: u32, min_y: u32, max_x: u32, max_y: u32) {
        self.three_d_aa_bounds = Some(match self.three_d_aa_bounds {
            Some((old_min_x, old_min_y, old_max_x, old_max_y)) => (
                old_min_x.min(min_x),
                old_min_y.min(min_y),
                old_max_x.max(max_x),
                old_max_y.max(max_y),
            ),
            None => (min_x, min_y, max_x, max_y),
        });
    }

    fn rasterize_projected_triangle(
        &mut self,
        triangle: &crate::render3d::ProjectedTriangle,
        texture: Option<&Arc<RgbaImage>>,
        pbr: Option<&SoftwarePbrMaterial>,
        tint: [f32; 4],
        camera_position: crate::render3d::Vec3,
        lights: &[crate::render3d::PreparedLight3D],
        environment: Option<&crate::render3d::PbrEnvironment>,
        fog: Option<crate::environment3d::Fog3D>,
        ambient_occlusion: Option<crate::environment3d::AmbientOcclusion3D>,
        ambient_occluders: &[crate::render3d::AmbientOccluder3D],
        grid_frame: Option<&crate::render3d::GridFrame3D>,
        shadow: Option<&crate::render3d::SoftwareShadow>,
        surface: crate::render3d::SurfaceShader,
        mut shader: Option<&mut crate::shader::SoftwareShader<'_>>,
        write_depth: bool,
    ) -> Result<(), String> {
        let to_screen = |ndc: [f32; 3]| -> [f32; 3] {
            [
                (ndc[0] * 0.5 + 0.5) * self.width as f32,
                (0.5 - ndc[1] * 0.5) * self.height as f32,
                ndc[2],
            ]
        };
        let points = [
            to_screen(triangle.vertices[0].ndc),
            to_screen(triangle.vertices[1].ndc),
            to_screen(triangle.vertices[2].ndc),
        ];
        let edge = |a: [f32; 3], b: [f32; 3], x: f32, y: f32| {
            (x - a[0]) * (b[1] - a[1]) - (y - a[1]) * (b[0] - a[0])
        };
        let area = edge(points[0], points[1], points[2][0], points[2][1]);
        if area.abs() <= f32::EPSILON || !area.is_finite() {
            return Ok(());
        }
        let min_x = points
            .iter()
            .map(|point| point[0])
            .fold(f32::INFINITY, f32::min)
            .floor()
            .max(0.0) as u32;
        let max_x = points
            .iter()
            .map(|point| point[0])
            .fold(f32::NEG_INFINITY, f32::max)
            .ceil()
            .min(self.width.saturating_sub(1) as f32) as u32;
        let min_y = points
            .iter()
            .map(|point| point[1])
            .fold(f32::INFINITY, f32::min)
            .floor()
            .max(0.0) as u32;
        let max_y = points
            .iter()
            .map(|point| point[1])
            .fold(f32::NEG_INFINITY, f32::max)
            .ceil()
            .min(self.height.saturating_sub(1) as f32) as u32;
        if min_x > max_x || min_y > max_y {
            return Ok(());
        }
        self.include_3d_aa_bounds(min_x, min_y, max_x, max_y);

        let first = min_y + (self.lane + self.stride - min_y % self.stride) % self.stride;
        if first > max_y {
            return Ok(());
        }
        let unlit = surface == crate::render3d::SurfaceShader::Unlit && pbr.is_some();
        let ambient_occlusion =
            ambient_occlusion.filter(|_| !unlit && !ambient_occluders.is_empty());
        let flat_color = pbr
            .filter(|pbr| {
                surface == crate::render3d::SurfaceShader::Pbr
                    && texture.is_none()
                    && lights.is_empty()
                    && environment.is_none()
                    && fog.is_none()
                    && ambient_occlusion.is_none()
                    && pbr.normal.is_none()
                    && pbr.metallic_roughness.is_none()
                    && pbr.emissive.is_none()
                    && pbr.material.alpha_mode == crate::mesh::AlphaMode::Opaque
                    && tint[3] == 1.0
            })
            .and_then(|pbr| crate::render3d::flat_headlight_color(triangle, &pbr.material, tint))
            .map(|color| color.map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u8));
        let needs_uv = shader.is_some()
            || texture.is_some()
            || pbr.is_some_and(|p| {
                p.normal.is_some() || p.metallic_roughness.is_some() || p.emissive.is_some()
            });
        let needs_tangent = !unlit && pbr.is_some_and(|p| p.normal.is_some());
        let grid = pbr.is_some_and(|pbr| pbr.material.grid.is_some());
        let shader_reads_surface = shader.as_ref().is_some_and(|shader| shader.reads_surface());
        let needs_world_position = shader_reads_surface
            || (pbr.is_some() && !unlit)
            || grid
            || fog.is_some()
            || ambient_occlusion.is_some();
        let needs_world_normal = shader_reads_surface
            || (pbr.is_some() && !unlit)
            || grid
            || ambient_occlusion.is_some();
        // Mip chains for minified textures; flat 1-colour maps need none.
        let mipped = |texture: &SoftwarePbrTexture| {
            texture
                .solid
                .is_none()
                .then(|| super::texture_mips::mips_for(&texture.image))
                .filter(|chain| chain.has_levels())
        };
        let base_mips = texture
            .map(super::texture_mips::mips_for)
            .filter(|chain| chain.has_levels());
        let normal_mips = pbr
            .filter(|_| !unlit)
            .and_then(|pbr| pbr.normal.as_ref())
            .and_then(mipped);
        let orm_mips = pbr
            .filter(|_| !unlit)
            .and_then(|pbr| pbr.metallic_roughness.as_ref())
            .and_then(mipped);
        let emissive_mips = pbr.and_then(|pbr| pbr.emissive.as_ref()).and_then(mipped);
        let needs_footprint = needs_uv
            && (base_mips.is_some()
                || normal_mips.is_some()
                || orm_mips.is_some()
                || emissive_mips.is_some());
        // UV at another sample point, for screen-space UV derivatives.
        let uv_at = |x: f32, y: f32| -> Option<[f32; 2]> {
            let w0 = edge(points[1], points[2], x, y) / area;
            let w1 = edge(points[2], points[0], x, y) / area;
            let weights = perspective_correct_weights(&triangle.vertices, [w0, w1, 1.0 - w0 - w1])?;
            let mut uv = [0.0; 2];
            for corner in 0..3 {
                for axis in 0..2 {
                    uv[axis] += triangle.vertices[corner].uv[axis] * weights[corner];
                }
            }
            Some(uv)
        };
        for y in (first..=max_y).step_by(self.stride as usize) {
            let (pixels, depths) = &mut self.rows[(y / self.stride) as usize];
            for x in min_x..=max_x {
                let sample_x = x as f32 + 0.5;
                let sample_y = y as f32 + 0.5;
                let w0 = edge(points[1], points[2], sample_x, sample_y) / area;
                let w1 = edge(points[2], points[0], sample_x, sample_y) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < -0.0001 || w1 < -0.0001 || w2 < -0.0001 {
                    continue;
                }
                let depth = points[0][2] * w0 + points[1][2] * w1 + points[2][2] * w2;
                if !(0.0..=1.0).contains(&depth) {
                    continue;
                }
                let pixel_index = x as usize;
                if depth >= depths[pixel_index] {
                    continue;
                }

                if let Some(color) = flat_color {
                    let offset = pixel_index * 4;
                    pixels[offset..offset + 4].copy_from_slice(&color);
                    if write_depth {
                        depths[pixel_index] = depth;
                    }
                    continue;
                }

                let Some(attribute_weights) =
                    perspective_correct_weights(&triangle.vertices, [w0, w1, w2])
                else {
                    continue;
                };
                let mut color = [0.0; 4];
                let mut uv = [0.0; 2];
                let mut world_position = [0.0; 3];
                let mut world_normal = [0.0; 3];
                let mut world_tangent = [0.0; 3];
                let mut tangent_sign = 0.0;
                for corner in 0..3 {
                    let weight = attribute_weights[corner];
                    let vertex = &triangle.vertices[corner];
                    if pbr.is_none() {
                        for channel in 0..4 {
                            color[channel] += vertex.color[channel] * weight;
                        }
                    }
                    if needs_uv {
                        for axis in 0..2 {
                            uv[axis] += vertex.uv[axis] * weight;
                        }
                    }
                    if needs_world_position {
                        for axis in 0..3 {
                            world_position[axis] += vertex.world_position[axis] * weight;
                        }
                    }
                    if needs_world_normal {
                        for axis in 0..3 {
                            world_normal[axis] += vertex.world_normal[axis] * weight;
                        }
                    }
                    if needs_tangent {
                        for axis in 0..3 {
                            world_tangent[axis] += vertex.world_tangent[axis] * weight;
                        }
                        tangent_sign += vertex.tangent_sign * weight;
                    }
                }
                // Match Vulkan's gl_FrontFacing behavior for two-sided PBR
                // materials so normal maps illuminate the back face from the
                // physically opposite side.
                if area < 0.0 && needs_world_normal {
                    for axis in 0..3 {
                        world_normal[axis] = -world_normal[axis];
                        world_tangent[axis] = -world_tangent[axis];
                    }
                }
                let ambient_visibility = ambient_occlusion.map_or(1.0, |settings| {
                    crate::render3d::ambient_occlusion_visibility_3d(
                        settings,
                        crate::render3d::Vec3::new(
                            world_position[0],
                            world_position[1],
                            world_position[2],
                        ),
                        crate::render3d::Vec3::new(
                            world_normal[0],
                            world_normal[1],
                            world_normal[2],
                        ),
                        ambient_occluders,
                    )
                });
                // UV units covered by one pixel, from finite differences.
                let footprint = if needs_footprint {
                    let span = |other: Option<[f32; 2]>| {
                        other.map_or(0.0, |other| {
                            let du = other[0] - uv[0];
                            let dv = other[1] - uv[1];
                            (du * du + dv * dv).sqrt()
                        })
                    };
                    span(uv_at(sample_x + 1.0, sample_y)).max(span(uv_at(sample_x, sample_y + 1.0)))
                } else {
                    0.0
                };
                let sample_pbr =
                    |texture: &SoftwarePbrTexture,
                     chain: &Option<Arc<super::texture_mips::MipChain>>| {
                        chain
                            .as_ref()
                            .map_or_else(|| texture.sample(uv), |chain| chain.sample(uv, footprint))
                    };
                if let Some(pbr) = pbr {
                    let base = match (&base_mips, texture) {
                        (Some(chain), _) => chain.sample(uv, footprint),
                        (None, Some(texture)) => sample_software_texture(texture, uv),
                        (None, None) => [1.0; 4],
                    };
                    let normal = pbr.normal.as_ref().filter(|_| !unlit).map(|texture| {
                        let sample = sample_pbr(texture, &normal_mips);
                        [sample[0], sample[1], sample[2]]
                    });
                    let orm = pbr
                        .metallic_roughness
                        .as_ref()
                        .filter(|_| !unlit)
                        .map(|texture| {
                            let sample = sample_pbr(texture, &orm_mips);
                            [sample[1], sample[2]]
                        });
                    let emissive = pbr.emissive.as_ref().map(|texture| {
                        let sample = sample_pbr(texture, &emissive_mips);
                        [sample[0], sample[1], sample[2]]
                    });
                    let Some(shaded) = crate::render3d::shade_pbr_pixel_framed(
                        shadow,
                        surface,
                        &pbr.material,
                        tint,
                        base,
                        normal,
                        orm,
                        emissive,
                        world_position,
                        world_normal,
                        world_tangent,
                        tangent_sign,
                        camera_position,
                        lights,
                        environment,
                        ambient_visibility,
                        grid_frame,
                        crate::render3d::LightingTints3D {
                            shadow: self.shadow_tint_3d,
                            occlusion: ambient_occlusion.map_or([0.0; 3], |settings| {
                                crate::environment3d::linear_rgb(settings.color)
                            }),
                        },
                    ) else {
                        continue;
                    };
                    color = shaded;
                } else if let Some(texture) = texture {
                    let texel = match &base_mips {
                        Some(chain) => chain.sample(uv, footprint),
                        None => sample_software_texture(texture, uv),
                    };
                    for channel in 0..4 {
                        color[channel] *= texel[channel];
                    }
                }
                if pbr.is_none() && ambient_visibility < 1.0 {
                    color =
                        crate::render3d::apply_ambient_occlusion_srgb(color, ambient_visibility);
                }
                if let Some(fog) = fog {
                    color = crate::render3d::apply_fog_srgb(
                        color,
                        world_position,
                        camera_position,
                        fog,
                    );
                }
                if let Some(fragment) = shader.as_deref_mut() {
                    fragment.set_color(color);
                    let Some(shaded) = fragment.run(crate::shader::FragmentInput {
                        uv,
                        coord: [sample_x, self.height as f32 - sample_y],
                        front_facing: area > 0.0,
                        surface: Some(crate::shader::Surface {
                            position: world_position,
                            normal: world_normal,
                            view: std::array::from_fn(|i| {
                                [camera_position.x, camera_position.y, camera_position.z][i]
                                    - world_position[i]
                            }),
                            base_color: triangle.base_color,
                        }),
                    })?
                    else {
                        continue;
                    };
                    color = shaded;
                }
                let source = Color::rgba(
                    (color[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                    (color[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                    (color[2].clamp(0.0, 1.0) * 255.0).round() as u8,
                    (color[3].clamp(0.0, 1.0) * 255.0).round() as u8,
                );
                let offset = pixel_index * 4;
                blend(&mut pixels[offset..offset + 4], source);
                if write_depth && source.a > 0 {
                    depths[pixel_index] = depth;
                }
            }
        }
        Ok(())
    }
}

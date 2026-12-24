use super::*;
use crate::shader::{FragmentInput, ShaderHandle, SoftwareShader};

type Vertex = (Vec2, [f32; 2]);

pub(super) enum Geometry {
    Quad([Vertex; 4]),
    Triangle([Vertex; 3]),
    Circle { center: Vec2, radius: f32 },
}

pub(crate) struct Shaded2D<'a> {
    geometry: Geometry,
    pub(crate) shader: &'a ShaderHandle,
    pub(crate) color: Color,
    pub(crate) texture: Option<(&'a ImageHandle, TextureFilter)>,
}

impl<'a> Shaded2D<'a> {
    pub(crate) fn from_command(command: &'a DrawCommand) -> Result<Option<Self>, String> {
        let (geometry, shader, color, texture) = match command {
            DrawCommand::Rect {
                x,
                y,
                w,
                h,
                rotation,
                offset,
                color,
                shader: Some(shader),
            } => {
                let dest = Rect {
                    x: *x,
                    y: *y,
                    w: *w,
                    h: *h,
                };
                let pivot = Vec2 {
                    x: x + w * offset.x,
                    y: y + h * offset.y,
                };
                (
                    Geometry::quad(dest, pivot, *rotation, [0.0, 0.0], [1.0, 1.0]),
                    shader,
                    *color,
                    None,
                )
            }
            DrawCommand::Triangle {
                a,
                b,
                c,
                color,
                shader: Some(shader),
            } => (
                Geometry::Triangle([(*a, [0.0, 0.0]), (*b, [1.0, 0.0]), (*c, [0.5, 1.0])]),
                shader,
                *color,
                None,
            ),
            DrawCommand::Circle {
                center,
                radius,
                color,
                shader: Some(shader),
            } => (
                Geometry::Circle {
                    center: *center,
                    radius: *radius,
                },
                shader,
                *color,
                None,
            ),
            DrawCommand::Image {
                image,
                dest,
                source,
                rotation,
                pivot,
                tint,
                filter,
                shader: Some(shader),
            } => {
                let (width, height) = image.dimensions().map_err(|err| err.to_string())?;
                let start_end = source.map_or(([0.0, 0.0], [1.0, 1.0]), |source| {
                    let width = width.max(1) as f32;
                    let height = height.max(1) as f32;
                    (
                        [source.x / width, source.y / height],
                        [
                            (source.x + source.w) / width,
                            (source.y + source.h) / height,
                        ],
                    )
                });
                (
                    Geometry::quad(*dest, *pivot, *rotation, start_end.0, start_end.1),
                    shader,
                    *tint,
                    Some((image, *filter)),
                )
            }
            _ => return Ok(None),
        };
        Ok(Some(Self {
            geometry,
            shader,
            color,
            texture,
        }))
    }

    #[cfg(target_os = "emscripten")]
    pub(crate) fn write_vertices(&self, result: &mut Vec<f32>) {
        result.clear();
        let rgba = self.rgba();
        let _: Result<_, std::convert::Infallible> = self.geometry.triangles(|triangle| {
            for (point, uv) in triangle {
                result.extend_from_slice(&[
                    point.x, point.y, 0.0, uv[0], uv[1], rgba[0], rgba[1], rgba[2], rgba[3],
                ]);
            }
            Ok(())
        });
    }

    fn rgba(&self) -> [f32; 4] {
        [self.color.r, self.color.g, self.color.b, self.color.a].map(|x| x as f32 / 255.0)
    }
}

impl Geometry {
    fn quad(
        dest: Rect,
        pivot: Vec2,
        rotation: f32,
        [u0, v0]: [f32; 2],
        [u1, v1]: [f32; 2],
    ) -> Self {
        let corners = rotated_rect_corners(dest, pivot, rotation);
        let uv = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]];
        Self::Quad(std::array::from_fn(|i| (corners[i], uv[i])))
    }

    fn triangles<E>(&self, mut draw: impl FnMut([Vertex; 3]) -> Result<(), E>) -> Result<(), E> {
        match *self {
            Self::Quad([a, b, c, d]) => {
                draw([a, b, c])?;
                draw([a, c, d])
            }
            Self::Triangle(vertices) => draw(vertices),
            Self::Circle { center, radius } => {
                let segments =
                    ((radius * std::f32::consts::TAU / 4.0).ceil() as usize).clamp(24, 128);
                let mut point = Vec2 {
                    x: center.x + radius,
                    y: center.y,
                };
                let first = point;
                for i in 1..=segments {
                    let next = if i == segments {
                        first
                    } else {
                        let (sin, cos) =
                            (i as f32 / segments as f32 * std::f32::consts::TAU).sin_cos();
                        Vec2 {
                            x: center.x + cos * radius,
                            y: center.y + sin * radius,
                        }
                    };
                    draw([
                        (center, [0.5, 0.5]),
                        (point, [1.0, 0.0]),
                        (next, [0.0, 1.0]),
                    ])?;
                    point = next;
                }
                Ok(())
            }
        }
    }
}

impl SoftwareRenderer {
    pub(crate) fn draw_shaded_2d(
        &mut self,
        command: Shaded2D<'_>,
        origin: (u32, u32),
        viewport_height: u32,
    ) -> Result<(), String> {
        let mut registers = std::mem::take(&mut self.shader_registers);
        let result = self.raster_shaded_2d(command, origin, viewport_height, &mut registers);
        self.shader_registers = registers;
        result
    }

    fn raster_shaded_2d(
        &mut self,
        command: Shaded2D<'_>,
        origin: (u32, u32),
        viewport_height: u32,
        registers: &mut Vec<u32>,
    ) -> Result<(), String> {
        let mut shader = command
            .shader
            .prepare_software(registers, command.texture)?;
        shader.set_color(command.rgba());
        let pass = match command.geometry {
            Geometry::Quad([(a, uv0), (b, uv1), _, (d, uv2)])
                if a.y == b.y && a.x == d.x && b.x > a.x && d.y > a.y =>
            {
                self.raster_shaded_rect(
                    a,
                    b.x,
                    d.y,
                    uv0,
                    [uv1[0], uv2[1]],
                    &mut shader,
                    origin,
                    viewport_height,
                )
            }
            _ => {
                let mut constant = None;
                command.geometry.triangles(|vertices| {
                    self.raster_shaded_triangle(
                        vertices,
                        &mut shader,
                        &mut constant,
                        origin,
                        viewport_height,
                    )
                })
            }
        };
        pass.map_err(str::to_owned)
    }

    fn raster_shaded_rect(
        &mut self,
        a: Vec2,
        right: f32,
        bottom: f32,
        uv0: [f32; 2],
        uv1: [f32; 2],
        shader: &mut SoftwareShader<'_>,
        origin: (u32, u32),
        viewport_height: u32,
    ) -> Result<(), &'static str> {
        let left = sample_start(a.x, self.width);
        let top = sample_start(a.y, self.height);
        let end_x = sample_start(right, self.width);
        let end_y = sample_start(bottom, self.height);
        if left >= end_x || top >= end_y {
            return Ok(());
        }
        if !shader.varies_across_primitive() {
            if let Some(color) = shade(shader, [0.0; 2], [0.0; 2], false)? {
                if color.a == 255 {
                    self.fill_axis_aligned_rect(
                        left as f32,
                        top as f32,
                        (end_x - left) as f32,
                        (end_y - top) as f32,
                        color,
                    );
                } else if color.a != 0 {
                    for y in top..end_y {
                        for x in left..end_x {
                            self.put_pixel(x, y, color);
                        }
                    }
                }
            }
            return Ok(());
        }

        let du = (uv1[0] - uv0[0]) / (right - a.x);
        let dv = (uv1[1] - uv0[1]) / (bottom - a.y);
        for y in top..end_y {
            let py = y as f32 + 0.5;
            let v = uv0[1] + (py - a.y) * dv;
            let screen_y = viewport_height as f32 - origin.1 as f32 - py;
            for x in left..end_x {
                let px = x as f32 + 0.5;
                let u = uv0[0] + (px - a.x) * du;
                if let Some(color) = shade(shader, [u, v], [origin.0 as f32 + px, screen_y], false)?
                    && color.a != 0
                {
                    self.put_pixel(x, y, color);
                }
            }
        }
        Ok(())
    }

    fn raster_shaded_triangle(
        &mut self,
        vertices: [Vertex; 3],
        shader: &mut SoftwareShader<'_>,
        constant: &mut Option<Option<Color>>,
        origin: (u32, u32),
        viewport_height: u32,
    ) -> Result<(), &'static str> {
        let [(a, uv_a), (b, uv_b), (c, uv_c)] = vertices;
        let area = Self::edge(a, b, c);
        if !area.is_finite() || area == 0.0 {
            return Ok(());
        }
        let front = area > 0.0;
        let top = sample_start(a.y.min(b.y).min(c.y), self.height);
        let bottom = sample_start(a.y.max(b.y).max(c.y), self.height);
        if top >= bottom {
            return Ok(());
        }

        if !shader.varies_across_primitive() && constant.is_none() {
            *constant = Some(shade(shader, [0.0; 2], [0.0; 2], front)?);
        }
        if let Some(None) = constant {
            return Ok(());
        }
        let edges = [
            ScanEdge::new(a, b),
            ScanEdge::new(b, c),
            ScanEdge::new(c, a),
        ];
        let dx: [f32; 2] = std::array::from_fn(|i| {
            ((uv_b[i] - uv_a[i]) * (a.y - c.y) + (uv_c[i] - uv_a[i]) * (b.y - a.y)) / area
        });
        let dy: [f32; 2] = std::array::from_fn(|i| {
            ((uv_b[i] - uv_a[i]) * (c.x - a.x) + (uv_c[i] - uv_a[i]) * (a.x - b.x)) / area
        });
        for y in top..bottom {
            let py = y as f32 + 0.5;
            let mut crossings = edges.iter().filter_map(|edge| edge.crossing(py));
            let (Some(x0), Some(x1)) = (crossings.next(), crossings.next()) else {
                continue;
            };
            let left = sample_start(x0.min(x1), self.width);
            let right = sample_start(x0.max(x1), self.width);
            let screen_y = viewport_height as f32 - origin.1 as f32 - py;
            let row_uv = std::array::from_fn::<_, 2, _>(|i| uv_a[i] + dy[i] * (py - a.y));

            for x in left..right {
                let color = if let Some(color) = *constant {
                    color
                } else {
                    let px = x as f32 + 0.5;
                    let uv = std::array::from_fn(|i| row_uv[i] + dx[i] * (px - a.x));
                    shade(shader, uv, [origin.0 as f32 + px, screen_y], front)?
                };
                if let Some(color) = color
                    && color.a != 0
                {
                    self.put_pixel(x, y, color);
                }
            }
        }
        Ok(())
    }
}

// Sort each edge by y so adjacent triangles compute exactly the same shared
// crossing. Half-open scanlines give the crossing to just one triangle.
struct ScanEdge {
    start: Vec2,
    end_y: f32,
    slope: f32,
}

impl ScanEdge {
    fn new(mut a: Vec2, mut b: Vec2) -> Self {
        if a.y > b.y {
            std::mem::swap(&mut a, &mut b);
        }
        Self {
            start: a,
            end_y: b.y,
            slope: (b.x - a.x) / (b.y - a.y),
        }
    }

    #[inline]
    fn crossing(&self, y: f32) -> Option<f32> {
        (self.start.y <= y && y < self.end_y)
            .then(|| self.start.x + (y - self.start.y) * self.slope)
    }
}

#[inline]
fn sample_start(coordinate: f32, max: u32) -> u32 {
    (coordinate - 0.5).ceil().clamp(0.0, max as f32) as u32
}

#[inline]
fn shade(
    shader: &mut SoftwareShader<'_>,
    uv: [f32; 2],
    coord: [f32; 2],
    front_facing: bool,
) -> Result<Option<Color>, &'static str> {
    Ok(shader
        .run(FragmentInput {
            uv,
            coord,
            front_facing,
            surface: None,
        })?
        .map(|rgba| {
            let [r, g, b, a] = rgba.map(|value| (value.clamp(0.0, 1.0) * 255.0).round() as u8);
            Color::rgba(r, g, b, a)
        }))
}

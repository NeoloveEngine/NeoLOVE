//! Settings and CPU implementation of the stylistic, lens and focus effects.
//!
//! `gpu_renderer/screen_effects.rs` has the same formulas as a shader. Keep
//! the two in step: a test compares them on machines with a GPU.

use super::*;

macro_rules! configs {
    ($($(#[$doc:meta])* $name:ident { $($(#[$field_doc:meta])* $field:ident: $type:ty = $default:expr,)* })*) => {
        $(
            $(#[$doc])*
            #[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
            #[serde(default)]
            pub struct $name { $($(#[$field_doc])* pub $field: $type,)* }

            impl Default for $name {
                fn default() -> Self {
                    Self { $($field: $default,)* }
                }
            }
        )*
    };
}

configs! {
    /// Raises the contrast between neighbouring pixels.
    SharpenConfig { strength: f32 = 0.5, }

    /// Blurs the whole frame, for pause menus and transitions.
    BlurConfig {
        /// Reach in pixels, up to 64.
        radius: u32 = 8,
    }

    /// Smooths jagged edges of the finished image, including those that
    /// multisampling cannot see, such as cut-out textures.
    FxaaConfig { strength: f32 = 1.0, }

    FilmGrainConfig {
        intensity: f32 = 0.12,
        /// Width of one grain in pixels.
        size: f32 = 1.5,
        colored: bool = false,
    }

    ColorGradeConfig {
        /// Cool blue at -1, warm orange at 1.
        temperature: f32 = 0.0,
        /// Green at -1, magenta at 1.
        tint: f32 = 0.0,
        hue_degrees: f32 = 0.0,
        /// Saturation that spares colours which are already strong.
        vibrance: f32 = 0.0,
        /// Raises or lowers the darkest tones.
        lift: f32 = 0.0,
        midtones: f32 = 0.0,
        /// Scales the brightest tones.
        gain: f32 = 0.0,
    }

    /// Replaces colours by a blend from shadow to highlight. Defaults to sepia.
    DuotoneConfig {
        shadow_color: [u8; 4] = [38, 22, 12, 255],
        highlight_color: [u8; 4] = [255, 238, 208, 255],
        amount: f32 = 1.0,
    }

    /// Draws a line where neighbouring colours differ.
    OutlineConfig {
        /// How different two colours must be, from 0 to 1.
        threshold: f32 = 0.12,
        thickness: f32 = 1.0,
        strength: f32 = 1.0,
        color: [u8; 4] = [16, 14, 22, 255],
    }

    CrtConfig {
        curvature: f32 = 0.08,
        scanlines: f32 = 0.35,
        /// Height of one scanline in pixels.
        line_size: f32 = 3.0,
        /// Strength of the red, green and blue phosphor stripes.
        mask: f32 = 0.2,
    }

    /// Bulges the image at positive amounts and pinches it at negative ones.
    LensDistortionConfig {
        amount: f32 = 0.25,
        zoom: f32 = 1.0,
    }

    /// Ripples the image, for water, heat and dizziness.
    WaveConfig {
        amplitude: f32 = 4.0,
        wavelength: f32 = 120.0,
        /// Cycles per second.
        speed: f32 = 0.5,
    }

    /// Smears the image away from a point, for speed and impacts.
    RadialBlurConfig {
        strength: f32 = 0.15,
        center_x: f32 = 0.5,
        center_y: f32 = 0.5,
    }

    /// Streaks of light from bright areas, away from a source on screen.
    LightShaftsConfig {
        intensity: f32 = 0.8,
        /// Only pixels brighter than this cast shafts.
        threshold: f32 = 0.7,
        /// How far toward the source each pixel looks, from 0 to 1.
        length: f32 = 0.8,
        center_x: f32 = 0.5,
        center_y: f32 = 0.2,
        color: [u8; 4] = [255, 244, 220, 255],
    }

    /// Keeps a horizontal band sharp, which makes scenes look like models.
    TiltShiftConfig {
        center_y: f32 = 0.55,
        /// Height of the sharp band as a share of the frame.
        focus_range: f32 = 0.25,
        radius: f32 = 8.0,
    }

    /// Blurs what is nearer or farther than the focus. Needs 3D depth.
    DepthOfFieldConfig {
        focus_distance: f32 = 10.0,
        /// Depth of the sharp zone, centred on the focus distance.
        focus_range: f32 = 4.0,
        radius: f32 = 8.0,
    }

    GlitchConfig {
        strength: f32 = 0.5,
        /// Height of the torn bands in pixels.
        block_size: u32 = 18,
        /// How many times a second the pattern changes.
        speed: f32 = 10.0,
    }

    HalftoneConfig {
        size: f32 = 6.0,
        angle_degrees: f32 = 30.0,
        amount: f32 = 1.0,
    }

    /// Limits the frame to the colours of an old machine.
    PaletteConfig {
        palette: PaletteKind = PaletteKind::Gameboy,
        dither_strength: f32 = 0.5,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaletteKind {
    #[default]
    Gameboy,
    Cga,
    Pico8,
    C64,
    Gray4,
    Mono,
}

impl PaletteKind {
    /// At most sixteen colours, as `0xRRGGBB`.
    pub fn colors(self) -> &'static [u32] {
        match self {
            Self::Gameboy => &[0x0f380f, 0x306230, 0x8bac0f, 0x9bbc0f],
            Self::Cga => &[0x000000, 0x55ffff, 0xff55ff, 0xffffff],
            Self::Pico8 => &[
                0x000000, 0x1d2b53, 0x7e2553, 0x008751, 0xab5236, 0x5f574f, 0xc2c3c7, 0xfff1e8,
                0xff004d, 0xffa300, 0xffec27, 0x00e436, 0x29adff, 0x83769c, 0xff77a8, 0xffccaa,
            ],
            Self::C64 => &[
                0x000000, 0xffffff, 0x813338, 0x75cec8, 0x8e3c97, 0x56ac4d, 0x2e2c9b, 0xedf171,
                0x8e5029, 0x553800, 0xc46c71, 0x4a4a4a, 0x7b7b7b, 0xa9ff9f, 0x706deb, 0xb2b2b2,
            ],
            Self::Gray4 => &[0x000000, 0x555555, 0xaaaaaa, 0xffffff],
            Self::Mono => &[0x000000, 0xffffff],
        }
    }
}

/// The distance of every pixel from the camera, for effects that need it.
pub struct DepthFrame<'a> {
    /// Values from 0 at the near plane to 1 at the far plane. Anything
    /// larger is background.
    pub values: &'a [f32],
    pub lens: DepthLens,
}

/// Turns stored depth into distance along the view direction.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DepthLens {
    pub orthographic: bool,
    pub near: f32,
    pub far: f32,
}

impl DepthLens {
    pub fn distance(self, depth: f32) -> f32 {
        let near = self.near.max(0.0001);
        let far = self.far.max(near + 0.0001);
        let depth = depth.clamp(0.0, 1.0);
        if self.orthographic {
            near + depth * (far - near)
        } else {
            far * near / (far - depth * (far - near)).max(1e-6)
        }
    }
}

type Rgb = [f32; 3];

fn add(a: Rgb, b: Rgb, scale: f32) -> Rgb {
    std::array::from_fn(|i| a[i] + b[i] * scale)
}

fn mix(a: Rgb, b: Rgb, amount: f32) -> Rgb {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * amount)
}

fn luma_of(c: Rgb) -> f32 {
    luma(c[0], c[1], c[2])
}

fn smoothstep(low: f32, high: f32, value: f32) -> f32 {
    let t = ((value - low) / (high - low).max(1e-6)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn unit_rgb(color: [u8; 4]) -> Rgb {
    std::array::from_fn(|i| f32::from(color[i]) / 255.0)
}

/// A repeatable random number from 0 to 1 for a cell.
pub(crate) fn random(x: i32, y: i32, z: i32) -> f32 {
    let mut hash = (x as u32).wrapping_mul(0x8da6_b343)
        ^ (y as u32).wrapping_mul(0xd816_3841)
        ^ (z as u32).wrapping_mul(0xcb1a_b31f);
    hash ^= hash >> 13;
    hash = hash.wrapping_mul(0x5bd1_e995);
    hash ^= hash >> 15;
    (hash & 0xff_ffff) as f32 / 16_777_216.0
}

/// An unchanging copy of the frame that effects read from.
struct Source<'a> {
    width: usize,
    height: usize,
    pixels: &'a [u8],
}

impl Source<'_> {
    fn fetch(&self, x: i32, y: i32) -> Rgb {
        let x = x.clamp(0, self.width as i32 - 1) as usize;
        let y = y.clamp(0, self.height as i32 - 1) as usize;
        let pixel = &self.pixels[(y * self.width + x) * 4..][..3];
        std::array::from_fn(|i| f32::from(pixel[i]) / 255.0)
    }

    /// Bilinear colour at a point, where pixel centres are at half steps.
    fn sample(&self, x: f32, y: f32) -> Rgb {
        let (x, y) = (x - 0.5, y - 0.5);
        let (left, top) = (x.floor(), y.floor());
        let (fx, fy) = (x - left, y - top);
        let (left, top) = (left as i32, top as i32);
        let upper = mix(self.fetch(left, top), self.fetch(left + 1, top), fx);
        let lower = mix(self.fetch(left, top + 1), self.fetch(left + 1, top + 1), fx);
        mix(upper, lower, fy)
    }
}

/// Recolours every pixel from a copy of the frame. Alpha is kept.
fn shade(
    width: usize,
    height: usize,
    pixels: &mut [u8],
    copy: &mut Vec<u8>,
    color: impl Fn(&Source, usize, usize) -> Rgb + Sync,
) {
    resize_buffer(copy, pixels.len());
    copy.copy_from_slice(pixels);
    let source = Source {
        width,
        height,
        pixels: copy,
    };
    frame_bands(pixels, width, |first, band| {
        for (row, line) in band.chunks_exact_mut(width * 4).enumerate() {
            for (x, pixel) in line.chunks_exact_mut(4).enumerate() {
                let shaded = color(&source, x, first + row);
                for channel in 0..3 {
                    pixel[channel] = byte_from_unit(shaded[channel]);
                }
            }
        }
    });
}

/// Recolours pixels that need no neighbours, without a copy of the frame.
fn recolor(width: usize, pixels: &mut [u8], color: impl Fn(Rgb, usize, usize) -> Rgb + Sync) {
    frame_bands(pixels, width, |first, band| {
        for (row, line) in band.chunks_exact_mut(width * 4).enumerate() {
            for (x, pixel) in line.chunks_exact_mut(4).enumerate() {
                let original = std::array::from_fn(|i| f32::from(pixel[i]) / 255.0);
                let shaded = color(original, x, first + row);
                for channel in 0..3 {
                    pixel[channel] = byte_from_unit(shaded[channel]);
                }
            }
        }
    });
}

pub(super) fn sharpen(w: usize, h: usize, pixels: &mut [u8], copy: &mut Vec<u8>, c: SharpenConfig) {
    if c.strength == 0.0 {
        return;
    }
    shade(w, h, pixels, copy, |source, x, y| {
        let (x, y) = (x as i32, y as i32);
        let center = source.fetch(x, y);
        let around = [(1, 0), (-1, 0), (0, 1), (0, -1)]
            .iter()
            .fold([0.0; 3], |sum, (dx, dy)| {
                add(sum, source.fetch(x + dx, y + dy), 0.25)
            });
        std::array::from_fn(|i| center[i] + (center[i] - around[i]) * c.strength)
    });
}

pub(super) fn fxaa(w: usize, h: usize, pixels: &mut [u8], copy: &mut Vec<u8>, c: FxaaConfig) {
    if c.strength == 0.0 {
        return;
    }
    shade(w, h, pixels, copy, |source, x, y| {
        let (column, row) = (x as i32, y as i32);
        let center = source.fetch(column, row);
        let corner = |dx, dy| luma_of(source.fetch(column + dx, row + dy));
        let (nw, ne, sw, se) = (corner(-1, -1), corner(1, -1), corner(-1, 1), corner(1, 1));
        let middle = luma_of(center);
        let low = nw.min(ne).min(sw).min(se).min(middle);
        let high = nw.max(ne).max(sw).max(se).max(middle);
        if high - low < (high * 0.125).max(0.0312) {
            return center;
        }
        let across = [(sw + se) - (nw + ne), (nw + sw) - (ne + se)];
        let reduce = ((nw + ne + sw + se) * 0.03125).max(1.0 / 128.0);
        let scale = 1.0 / (across[0].abs().min(across[1].abs()) + reduce);
        let step = across.map(|value| (value * scale).clamp(-8.0, 8.0));
        let at = |t: f32| source.sample(x as f32 + 0.5 + step[0] * t, y as f32 + 0.5 + step[1] * t);
        let near = mix(at(-1.0 / 6.0), at(1.0 / 6.0), 0.5);
        let wide = mix(near, mix(at(-0.5), at(0.5), 0.5), 0.5);
        let level = luma_of(wide);
        let smooth = if level < low || level > high {
            near
        } else {
            wide
        };
        mix(center, smooth, c.strength)
    });
}

pub(super) fn film_grain(w: usize, pixels: &mut [u8], time: f32, c: FilmGrainConfig) {
    if c.intensity == 0.0 {
        return;
    }
    let frame = (time * 24.0).floor() as i32;
    recolor(w, pixels, |color, x, y| {
        // The nudge keeps pixel centres off cell borders, where the GPU and
        // the CPU could round to different cells.
        let cell_x = ((x as f32 + 0.5) / c.size + 0.001).floor() as i32;
        let cell_y = ((y as f32 + 0.5) / c.size + 0.001).floor() as i32;
        // Film shows grain least in deep shadows and bright highlights.
        let weight = c.intensity * (1.0 - 0.7 * (2.0 * luma_of(color) - 1.0).abs());
        let noise = |layer: i32| (random(cell_x, cell_y, frame * 3 + layer) * 2.0 - 1.0) * weight;
        let first = noise(0);
        if c.colored {
            [color[0] + first, color[1] + noise(1), color[2] + noise(2)]
        } else {
            color.map(|channel| channel + first)
        }
    });
}

pub(super) fn color_grade(w: usize, pixels: &mut [u8], c: ColorGradeConfig) {
    if c == (ColorGradeConfig {
        ..Default::default()
    }) {
        return;
    }
    let balance = [
        (1.0 + 0.25 * c.temperature) * (1.0 + 0.1 * c.tint),
        1.0 - 0.2 * c.tint,
        (1.0 - 0.25 * c.temperature) * (1.0 + 0.1 * c.tint),
    ];
    let (sin, cos) = c.hue_degrees.to_radians().sin_cos();
    let gamma = (-c.midtones).exp2();
    recolor(w, pixels, |color, _, _| {
        let before = luma_of(color);
        let mut rgb: Rgb = std::array::from_fn(|i| color[i] * balance[i]);
        // White balance changes the colour of light, not its strength.
        let keep = before / luma_of(rgb).max(1e-4);
        rgb = rgb.map(|channel| channel * keep);
        if sin != 0.0 || cos != 1.0 {
            let gray = (rgb[0] + rgb[1] + rgb[2]) / 3.0 * (1.0 - cos);
            let turn = sin * 0.577_350_3;
            rgb = [
                rgb[0] * cos + (rgb[2] - rgb[1]) * turn + gray,
                rgb[1] * cos + (rgb[0] - rgb[2]) * turn + gray,
                rgb[2] * cos + (rgb[1] - rgb[0]) * turn + gray,
            ];
        }
        let strongest = rgb[0].max(rgb[1]).max(rgb[2]);
        let weakest = rgb[0].min(rgb[1]).min(rgb[2]);
        let level = luma_of(rgb);
        let saturation = 1.0 + c.vibrance * (1.0 - (strongest - weakest).clamp(0.0, 1.0));
        rgb.map(|channel| {
            let channel = level + (channel - level) * saturation;
            let channel = channel * (1.0 + c.gain) + c.lift * 0.5 * (1.0 - channel);
            channel.clamp(0.0, 1.0).powf(gamma)
        })
    });
}

pub(super) fn duotone(w: usize, pixels: &mut [u8], c: DuotoneConfig) {
    let (shadow, highlight) = (unit_rgb(c.shadow_color), unit_rgb(c.highlight_color));
    if c.amount == 0.0 {
        return;
    }
    recolor(w, pixels, |color, _, _| {
        mix(color, mix(shadow, highlight, luma_of(color)), c.amount)
    });
}

pub(super) fn outline(w: usize, h: usize, pixels: &mut [u8], copy: &mut Vec<u8>, c: OutlineConfig) {
    let ink = unit_rgb(c.color);
    let strength = c.strength * f32::from(c.color[3]) / 255.0;
    if strength == 0.0 {
        return;
    }
    shade(w, h, pixels, copy, |source, x, y| {
        let at = |dx: f32, dy: f32| {
            source.sample(
                x as f32 + 0.5 + dx * c.thickness,
                y as f32 + 0.5 + dy * c.thickness,
            )
        };
        let [nw, n, ne] = [at(-1.0, -1.0), at(0.0, -1.0), at(1.0, -1.0)];
        let [west, east] = [at(-1.0, 0.0), at(1.0, 0.0)];
        let [sw, s, se] = [at(-1.0, 1.0), at(0.0, 1.0), at(1.0, 1.0)];
        let mut edge = 0.0;
        for i in 0..3 {
            let across = (ne[i] + 2.0 * east[i] + se[i]) - (nw[i] + 2.0 * west[i] + sw[i]);
            let down = (sw[i] + 2.0 * s[i] + se[i]) - (nw[i] + 2.0 * n[i] + ne[i]);
            edge += across * across + down * down;
        }
        let edge = edge.sqrt() * 0.25;
        let line = smoothstep(c.threshold, c.threshold * 1.5 + 0.05, edge);
        mix(source.fetch(x as i32, y as i32), ink, line * strength)
    });
}

pub(super) fn crt(w: usize, h: usize, pixels: &mut [u8], copy: &mut Vec<u8>, c: CrtConfig) {
    let size = [w as f32, h as f32];
    shade(w, h, pixels, copy, |source, x, y| {
        let nx = (x as f32 + 0.5) / size[0] * 2.0 - 1.0;
        let ny = (y as f32 + 0.5) / size[1] * 2.0 - 1.0;
        let sx = (nx * (1.0 + c.curvature * ny * ny) * 0.5 + 0.5) * size[0];
        let sy = (ny * (1.0 + c.curvature * nx * nx) * 0.5 + 0.5) * size[1];
        // The tube's border, softened over about a pixel.
        let edge = sx.min(sy).min(size[0] - sx).min(size[1] - sy);
        let inside = (edge + 0.5).clamp(0.0, 1.0);
        let line = 0.5 + 0.5 * (std::f32::consts::TAU * sy / c.line_size).cos();
        let level = (1.0 - c.scanlines * line) * (1.0 + 0.5 * c.scanlines) * inside;
        let color = source.sample(sx, sy);
        std::array::from_fn(|i| {
            let phosphor = if x % 3 == i { 1.0 } else { 1.0 - c.mask };
            color[i] * level * phosphor * (1.0 + 0.6 * c.mask)
        })
    });
}

pub(super) fn lens_distortion(
    w: usize,
    h: usize,
    pixels: &mut [u8],
    copy: &mut Vec<u8>,
    c: LensDistortionConfig,
) {
    if c.amount == 0.0 && c.zoom == 1.0 {
        return;
    }
    let (cx, cy) = (w as f32 * 0.5, h as f32 * 0.5);
    let corner = cx * cx + cy * cy;
    // Bulging keeps the corners in place, so no edge shows.
    let scale = 1.0 / ((1.0 + c.amount.max(0.0)) * c.zoom);
    shade(w, h, pixels, copy, |source, x, y| {
        let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
        let factor = (1.0 + c.amount * (dx * dx + dy * dy) / corner) * scale;
        source.sample(cx + dx * factor, cy + dy * factor)
    });
}

pub(super) fn wave(
    w: usize,
    h: usize,
    pixels: &mut [u8],
    copy: &mut Vec<u8>,
    time: f32,
    c: WaveConfig,
) {
    if c.amplitude == 0.0 {
        return;
    }
    let tau = std::f32::consts::TAU;
    let phase = (time * c.speed).fract() * tau;
    shade(w, h, pixels, copy, |source, x, y| {
        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
        let dx = (py / c.wavelength * tau + phase).sin() * c.amplitude;
        let dy = (px / (c.wavelength * 1.3) * tau + phase).cos() * c.amplitude * 0.6;
        source.sample(px + dx, py + dy)
    });
}

pub(super) const RADIAL_TAPS: usize = 16;

pub(super) fn radial_blur(
    w: usize,
    h: usize,
    pixels: &mut [u8],
    copy: &mut Vec<u8>,
    c: RadialBlurConfig,
) {
    if c.strength == 0.0 {
        return;
    }
    let (cx, cy) = (c.center_x * w as f32, c.center_y * h as f32);
    shade(w, h, pixels, copy, |source, x, y| {
        let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
        (0..RADIAL_TAPS).fold([0.0; 3], |sum, tap| {
            let t = 1.0 - c.strength * tap as f32 / (RADIAL_TAPS - 1) as f32;
            add(
                sum,
                source.sample(cx + dx * t, cy + dy * t),
                1.0 / RADIAL_TAPS as f32,
            )
        })
    });
}

pub(super) const SHAFT_TAPS: usize = 48;
const SHAFT_DECAY: f32 = 0.955;

/// Marches at quarter size: shafts are soft, and a full-size march would
/// read every pixel forty-eight times.
pub(super) fn light_shafts(
    w: usize,
    h: usize,
    pixels: &mut [u8],
    bright: &mut Vec<u8>,
    shafts: &mut Vec<u8>,
    c: LightShaftsConfig,
) {
    let strength = c.intensity * f32::from(c.color[3]) / 255.0;
    if strength == 0.0 || c.length == 0.0 {
        return;
    }
    const SHRINK: usize = 4;
    let (small_w, small_h) = (w.div_ceil(SHRINK), h.div_ceil(SHRINK));
    resize_buffer(bright, small_w * small_h * 4);
    resize_buffer(shafts, small_w * small_h * 4);
    let full = Source {
        width: w,
        height: h,
        pixels,
    };
    frame_bands(bright, small_w, |first, band| {
        for (row, line) in band.chunks_exact_mut(small_w * 4).enumerate() {
            for (x, out) in line.chunks_exact_mut(4).enumerate() {
                let (left, top) = ((x * SHRINK) as i32, ((first + row) * SHRINK) as i32);
                let mut sum = [0.0; 3];
                for (dx, dy) in [(0, 0), (2, 0), (0, 2), (2, 2)] {
                    let color = full.fetch(left + dx, top + dy);
                    let peak = color[0].max(color[1]).max(color[2]);
                    sum = add(sum, color, 0.25 * smoothstep(c.threshold, 1.0, peak));
                }
                for channel in 0..3 {
                    out[channel] = byte_from_unit(sum[channel]);
                }
            }
        }
    });
    let source = Source {
        width: small_w,
        height: small_h,
        pixels: bright,
    };
    let (cx, cy) = (c.center_x * small_w as f32, c.center_y * small_h as f32);
    frame_bands(shafts, small_w, |first, band| {
        for (row, line) in band.chunks_exact_mut(small_w * 4).enumerate() {
            for (x, out) in line.chunks_exact_mut(4).enumerate() {
                let (px, py) = (x as f32 + 0.5, (first + row) as f32 + 0.5);
                let step = c.length / SHAFT_TAPS as f32;
                let mut weight = 1.0;
                let mut sum = [0.0; 3];
                for tap in 0..SHAFT_TAPS {
                    let t = step * tap as f32;
                    let color = source.sample(px + (cx - px) * t, py + (cy - py) * t);
                    sum = add(sum, color, weight);
                    weight *= SHAFT_DECAY;
                }
                // The weights add up to about twenty.
                for channel in 0..3 {
                    out[channel] = byte_from_unit(sum[channel] / 20.0);
                }
            }
        }
    });
    let shafts = Source {
        width: small_w,
        height: small_h,
        pixels: shafts,
    };
    let tint = unit_rgb(c.color);
    recolor(w, pixels, |color, x, y| {
        let light = shafts.sample(
            (x as f32 + 0.5) / SHRINK as f32,
            (y as f32 + 0.5) / SHRINK as f32,
        );
        std::array::from_fn(|i| color[i] + light[i] * tint[i] * strength)
    });
}

pub(super) const TILT_TAPS: i32 = 8;

pub(super) fn tilt_shift(
    w: usize,
    h: usize,
    pixels: &mut [u8],
    copy: &mut Vec<u8>,
    c: TiltShiftConfig,
) {
    if c.radius == 0.0 {
        return;
    }
    let reach = |y: usize| {
        let away = ((y as f32 + 0.5) / h as f32 - c.center_y).abs();
        smoothstep(c.focus_range * 0.5, c.focus_range * 0.5 + 0.35, away) * c.radius
    };
    for axis in [[1.0, 0.0], [0.0, 1.0]] {
        shade(w, h, pixels, copy, |source, x, y| {
            let radius = reach(y);
            if radius < 0.25 {
                return source.fetch(x as i32, y as i32);
            }
            let mut sum = [0.0; 3];
            let mut total = 0.0;
            for tap in -TILT_TAPS..=TILT_TAPS {
                let weight = (TILT_TAPS + 1 - tap.abs()) as f32;
                let offset = tap as f32 / TILT_TAPS as f32 * radius;
                let color = source.sample(
                    x as f32 + 0.5 + axis[0] * offset,
                    y as f32 + 0.5 + axis[1] * offset,
                );
                sum = add(sum, color, weight);
                total += weight;
            }
            sum.map(|channel| channel / total)
        });
    }
}

pub(super) const FOCUS_TAPS: usize = 40;
/// Successive points of a sunflower spiral cover a disc evenly.
pub(super) const GOLDEN_ANGLE: f32 = 2.399_963_2;

pub(super) fn depth_of_field(
    w: usize,
    h: usize,
    pixels: &mut [u8],
    copy: &mut Vec<u8>,
    depth: &DepthFrame<'_>,
    c: DepthOfFieldConfig,
) {
    if c.radius == 0.0 || depth.values.len() != w * h {
        return;
    }
    let distance_at = |x: i32, y: i32| {
        let x = x.clamp(0, w as i32 - 1) as usize;
        let y = y.clamp(0, h as i32 - 1) as usize;
        depth.lens.distance(depth.values[y * w + x])
    };
    let falloff = c.focus_distance.max(c.focus_range).max(0.01);
    let blur_at = |distance: f32| {
        let away = (distance - c.focus_distance).abs() - c.focus_range * 0.5;
        (away / falloff).clamp(0.0, 1.0) * c.radius
    };
    let spiral: [[f32; 3]; FOCUS_TAPS] = std::array::from_fn(|tap| {
        let radius = ((tap as f32 + 0.5) / FOCUS_TAPS as f32).sqrt() * c.radius;
        let (sin, cos) = (tap as f32 * GOLDEN_ANGLE).sin_cos();
        [cos * radius, sin * radius, radius]
    });
    shade(w, h, pixels, copy, |source, x, y| {
        let here = distance_at(x as i32, y as i32);
        let blur_here = blur_at(here);
        let mut sum = source.fetch(x as i32, y as i32);
        let mut count = 1.0;
        for [dx, dy, radius] in spiral {
            let (sx, sy) = (x as f32 + 0.5 + dx, y as f32 + 0.5 + dy);
            let there = distance_at(sx.floor() as i32, sy.floor() as i32);
            let mut blur = blur_at(there);
            // A blurred background must not bleed over something sharp.
            if there > here {
                blur = blur.min(blur_here * 2.0);
            }
            let reaches = smoothstep(radius - 1.0, radius + 1.0, blur);
            let average = sum.map(|channel| channel / count);
            sum = add(sum, mix(average, source.sample(sx, sy), reaches), 1.0);
            count += 1.0;
        }
        sum.map(|channel| channel / count)
    });
}

pub(super) fn glitch(
    w: usize,
    h: usize,
    pixels: &mut [u8],
    copy: &mut Vec<u8>,
    time: f32,
    c: GlitchConfig,
) {
    if c.strength == 0.0 {
        return;
    }
    let frame = (time * c.speed).floor() as i32;
    let split = c.strength * 5.0 * random(0, frame, 3);
    shade(w, h, pixels, copy, |source, x, y| {
        let band = (y as u32 / c.block_size.max(1)) as i32;
        let torn = random(band, frame, 1) < c.strength * 0.35;
        let shift = if torn {
            (random(band, frame, 2) * 2.0 - 1.0) * c.strength * w as f32 * 0.08
        } else {
            0.0
        };
        let split = if torn { split * 2.0 } else { split };
        let at = |offset: f32| source.sample(x as f32 + 0.5 + shift + offset, y as f32 + 0.5);
        [at(split)[0], at(0.0)[1], at(-split)[2]]
    });
}

pub(super) fn halftone(
    w: usize,
    h: usize,
    pixels: &mut [u8],
    copy: &mut Vec<u8>,
    c: HalftoneConfig,
) {
    if c.amount == 0.0 {
        return;
    }
    let (sin, cos) = c.angle_degrees.to_radians().sin_cos();
    shade(w, h, pixels, copy, |source, x, y| {
        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
        let qx = (px * cos + py * sin) / c.size;
        let qy = (py * cos - px * sin) / c.size;
        let (cell_x, cell_y) = (qx.floor() + 0.5, qy.floor() + 0.5);
        let printed = source.sample(
            (cell_x * cos - cell_y * sin) * c.size,
            (cell_y * cos + cell_x * sin) * c.size,
        );
        let peak = printed[0].max(printed[1]).max(printed[2]);
        // Bigger dots of ink where the image is darker.
        let radius = (1.0 - peak).max(0.0).sqrt() * 0.55;
        let from_center = ((qx - cell_x).powi(2) + (qy - cell_y).powi(2)).sqrt();
        let soft = 0.7 / c.size;
        let paper = smoothstep(radius - soft, radius + soft, from_center);
        let ink_free = printed.map(|channel| channel / peak.max(0.001) * paper);
        mix(source.fetch(x as i32, y as i32), ink_free, c.amount)
    });
}

pub(super) fn palette(w: usize, pixels: &mut [u8], c: PaletteConfig) {
    let colors: Vec<Rgb> = c
        .palette
        .colors()
        .iter()
        .map(|hex| [hex >> 16 & 255, hex >> 8 & 255, hex & 255].map(|byte| byte as f32 / 255.0))
        .collect();
    recolor(w, pixels, |color, x, y| {
        let threshold = (BAYER_4X4[(y % 4) * 4 + x % 4] + 0.5) / 16.0 - 0.5;
        let color = color.map(|channel| channel + threshold * c.dither_strength * 0.3);
        let mut nearest = (f32::INFINITY, color);
        for candidate in &colors {
            let distance = 0.30 * (color[0] - candidate[0]).powi(2)
                + 0.59 * (color[1] - candidate[1]).powi(2)
                + 0.11 * (color[2] - candidate[2]).powi(2);
            if distance < nearest.0 {
                nearest = (distance, *candidate);
            }
        }
        nearest.1
    });
}

/// Compresses linear light into the displayable range.
pub(crate) fn tonemap(operator: TonemapOperator, color: Rgb) -> Rgb {
    match operator {
        TonemapOperator::None => color,
        TonemapOperator::Reinhard => color.map(|x| x / (1.0 + x)),
        TonemapOperator::Aces => color
            .map(|x| ((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14)).clamp(0.0, 1.0)),
        TonemapOperator::Hable => {
            let curve = |x: f32| {
                (x * (0.15 * x + 0.05) + 0.004) / (x * (0.15 * x + 0.5) + 0.06) - 0.02 / 0.3
            };
            let white = curve(11.2);
            color.map(|x| (curve(x * 2.0) / white).clamp(0.0, 1.0))
        }
        TonemapOperator::Agx => {
            let inset = [
                [0.842_479_06, 0.078_433_6, 0.079_223_745],
                [0.042_328_24, 0.878_468_6, 0.079_166_13],
                [0.042_375_655, 0.078_433_6, 0.879_142_97],
            ];
            let outset = [
                [1.196_879, -0.098_020_88, -0.099_029_74],
                [-0.052_896_85, 1.151_903_1, -0.098_961_18],
                [-0.052_971_635, -0.098_043_45, 1.151_073_7],
            ];
            let times = |matrix: [[f32; 3]; 3], v: Rgb| {
                matrix.map(|row| row[0] * v[0] + row[1] * v[1] + row[2] * v[2])
            };
            let curved = times(inset, color).map(|x| {
                let x = ((x.max(1e-10).log2() + 12.473_93) / 16.5).clamp(0.0, 1.0);
                let (x2, x4) = (x * x, x * x * x * x);
                15.5 * x4 * x2 - 40.14 * x4 * x + 31.96 * x4 - 6.868 * x2 * x
                    + 0.4298 * x2
                    + 0.1191 * x
                    - 0.00232
            });
            times(outset, curved).map(|x| x.clamp(0.0, 1.0).powf(2.2))
        }
        TonemapOperator::Neutral => {
            let low = color[0].min(color[1]).min(color[2]);
            let offset = if low < 0.08 {
                low - 6.25 * low * low
            } else {
                0.04
            };
            let color = color.map(|x| x - offset);
            let peak = color[0].max(color[1]).max(color[2]);
            const START: f32 = 0.76;
            if peak < START {
                return color;
            }
            let span = 1.0 - START;
            let new_peak = 1.0 - span * span / (peak + span - START);
            let fade = 1.0 - 1.0 / (0.15 * (peak - new_peak) + 1.0);
            color.map(|x| {
                let scaled = x * new_peak / peak;
                scaled + (new_peak - scaled) * fade
            })
        }
    }
}

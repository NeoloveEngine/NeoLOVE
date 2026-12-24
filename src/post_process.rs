//! Backend-neutral post-processing for RGBA8 framebuffers.
//!
//! The CPU implementation is useful as a software-renderer path and as a
//! deterministic reference for GPU implementations. Runtime buffers grow only
//! when necessary, are reused between frames, and are excluded from serialized
//! project settings.

use serde::{Deserialize, Serialize};
use std::fmt;

mod effects;
mod params;

pub use effects::*;
pub use params::*;

/// The default safety ceiling is large enough for an 8K framebuffer.
pub const DEFAULT_MAX_POST_PROCESS_PIXELS: usize = 33_554_432;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    content = "settings",
    rename_all = "snake_case",
    remote = "Self"
)]
pub enum Effect {
    Bloom(BloomConfig),
    Pixelate(PixelateConfig),
    ChromaticAberration(ChromaticAberrationConfig),
    MotionBlur(MotionBlurConfig),
    Quantization(QuantizationConfig),
    Vignette(VignetteConfig),
    Grayscale(GrayscaleConfig),
    Invert(InvertConfig),
    BrightnessContrastSaturation(BrightnessContrastSaturationConfig),
    ExposureTonemap(ExposureTonemapConfig),
    Sharpen(SharpenConfig),
    Blur(BlurConfig),
    Fxaa(FxaaConfig),
    FilmGrain(FilmGrainConfig),
    ColorGrade(ColorGradeConfig),
    Duotone(DuotoneConfig),
    Outline(OutlineConfig),
    Crt(CrtConfig),
    LensDistortion(LensDistortionConfig),
    Wave(WaveConfig),
    RadialBlur(RadialBlurConfig),
    LightShafts(LightShaftsConfig),
    TiltShift(TiltShiftConfig),
    DepthOfField(DepthOfFieldConfig),
    Glitch(GlitchConfig),
    Halftone(HalftoneConfig),
    Palette(PaletteConfig),
}

impl Serialize for Effect {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // The derived function, which `remote` makes an inherent one.
        Self::serialize(self, serializer)
    }
}

/// Reads any format through a JSON value. The derived code for these 27 types
/// is large, and would otherwise be compiled again for every format, twice.
impl<'de> Deserialize<'de> for Effect {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut effect = serde_json::Value::deserialize(deserializer)?;
        // JSON has no NaN or infinity. Use the default instead of failing.
        if let Some(settings) = effect
            .get_mut("settings")
            .and_then(|value| value.as_object_mut())
        {
            settings.retain(|_, value| !value.is_null());
        }
        Self::deserialize(effect).map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BloomConfig {
    /// Ease highlights into a tent-filtered halo.
    pub soft: bool,
    /// Pixels below this luminance do not contribute to the bloom buffer.
    pub threshold: f32,
    /// Strength of the blurred light added to the original image.
    pub intensity: f32,
    /// Box-blur radius in pixels. Runtime work is capped at 64 pixels.
    pub radius: u32,
}

impl Default for BloomConfig {
    fn default() -> Self {
        Self {
            soft: false,
            threshold: 0.75,
            intensity: 0.8,
            radius: 6,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PixelateConfig {
    /// Width and height of each square pixel block.
    pub block_size: u32,
}

impl Default for PixelateConfig {
    fn default() -> Self {
        Self { block_size: 4 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChromaticAberrationConfig {
    /// Red and blue channel displacement in pixels.
    pub offset_pixels: f32,
    /// Direction of the displacement in degrees.
    pub angle_degrees: f32,
}

impl Default for ChromaticAberrationConfig {
    fn default() -> Self {
        Self {
            offset_pixels: 2.0,
            angle_degrees: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MotionBlurConfig {
    /// Contribution of the preceding frame, from 0 (current only) to 1.
    pub strength: f32,
}

impl Default for MotionBlurConfig {
    fn default() -> Self {
        Self { strength: 0.5 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuantizationConfig {
    /// Number of output values per RGB channel. Values below two use two.
    pub levels: u8,
    /// Ordered-dither amplitude in output-level steps. Zero disables dithering.
    pub dither_strength: f32,
}

impl Default for QuantizationConfig {
    fn default() -> Self {
        Self {
            levels: 8,
            dither_strength: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VignetteConfig {
    pub strength: f32,
    /// Normalized radius at which darkening begins.
    pub radius: f32,
    /// Width of the transition toward the corners.
    pub softness: f32,
}

impl Default for VignetteConfig {
    fn default() -> Self {
        Self {
            strength: 0.5,
            radius: 0.35,
            softness: 0.55,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GrayscaleConfig {
    pub amount: f32,
}

impl Default for GrayscaleConfig {
    fn default() -> Self {
        Self { amount: 1.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InvertConfig {
    pub amount: f32,
}

impl Default for InvertConfig {
    fn default() -> Self {
        Self { amount: 1.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BrightnessContrastSaturationConfig {
    /// Additive brightness in normalized color space. Zero is unchanged.
    pub brightness: f32,
    /// Contrast adjustment where zero is unchanged and one doubles contrast.
    pub contrast: f32,
    /// Saturation adjustment where zero is unchanged and -1 is grayscale.
    pub saturation: f32,
}

impl Default for BrightnessContrastSaturationConfig {
    fn default() -> Self {
        Self {
            brightness: 0.0,
            contrast: 0.0,
            saturation: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TonemapOperator {
    #[default]
    None,
    Reinhard,
    Aces,
    /// The filmic curve made for Uncharted 2: soft shoulder, gentle contrast.
    Hable,
    /// Bright colours fade to white instead of shifting hue.
    Agx,
    /// Khronos PBR Neutral: leaves all but the brightest colours alone.
    Neutral,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExposureTonemapConfig {
    /// Exposure in photographic stops.
    pub exposure: f32,
    pub operator: TonemapOperator,
    /// Gamma used to decode and encode the RGBA8 input. Must be positive.
    pub gamma: f32,
}

impl Default for ExposureTonemapConfig {
    fn default() -> Self {
        Self {
            exposure: 0.0,
            operator: TonemapOperator::Reinhard,
            gamma: 2.2,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EffectPass {
    pub enabled: bool,
    pub effect: Effect,
}

impl EffectPass {
    pub fn new(effect: Effect) -> Self {
        Self {
            enabled: true,
            effect,
        }
    }
}

impl From<Effect> for EffectPass {
    fn from(effect: Effect) -> Self {
        Self::new(effect)
    }
}

impl Default for EffectPass {
    fn default() -> Self {
        Self::new(Effect::Grayscale(GrayscaleConfig::default()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PostProcessError {
    DimensionOverflow { width: usize, height: usize },
    LengthMismatch { expected: usize, actual: usize },
    PixelLimitExceeded { pixels: usize, limit: usize },
}

impl fmt::Display for PostProcessError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DimensionOverflow { width, height } => {
                write!(formatter, "RGBA8 dimensions {width}x{height} overflow")
            }
            Self::LengthMismatch { expected, actual } => write!(
                formatter,
                "RGBA8 framebuffer has {actual} bytes, expected {expected}"
            ),
            Self::PixelLimitExceeded { pixels, limit } => write!(
                formatter,
                "post-process framebuffer has {pixels} pixels, exceeding limit {limit}"
            ),
        }
    }
}

impl std::error::Error for PostProcessError {}

/// An ordered, serializable post-process pipeline.
///
/// Frame buffers retain capacity across frames, but never grow beyond
/// `max_pixels * 4` bytes through [`Self::apply_in_place`]. Bloom also retains
/// three integer running sums per framebuffer column.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct PostProcessStack {
    pub enabled: bool,
    /// Effects are evaluated from first to last.
    pub effects: Vec<EffectPass>,
    pub max_pixels: usize,
    #[serde(skip)]
    scratch_a: Vec<u8>,
    #[serde(skip)]
    scratch_b: Vec<u8>,
    #[serde(skip)]
    bloom_sums: Vec<[u32; 3]>,
    #[serde(skip)]
    history: Vec<u8>,
    #[serde(skip)]
    history_dimensions: Option<(usize, usize)>,
    /// Seconds of game time, which animated effects follow.
    #[serde(skip)]
    time: f32,
    /// Changes whenever temporal state is dropped, for GPU copies of it.
    #[serde(skip)]
    history_epoch: u32,
}

impl Default for PostProcessStack {
    fn default() -> Self {
        Self {
            enabled: true,
            effects: Vec::new(),
            max_pixels: DEFAULT_MAX_POST_PROCESS_PIXELS,
            scratch_a: Vec::new(),
            scratch_b: Vec::new(),
            bloom_sums: Vec::new(),
            history: Vec::new(),
            history_dimensions: None,
            time: 0.0,
            history_epoch: 0,
        }
    }
}

impl PostProcessStack {
    #[cfg(test)]
    pub fn new() -> Self {
        Self::default()
    }

    #[cfg(test)]
    pub fn with_effects(effects: impl IntoIterator<Item = Effect>) -> Self {
        Self {
            effects: effects.into_iter().map(EffectPass::new).collect(),
            ..Self::default()
        }
    }

    pub fn push(&mut self, effect: Effect) -> usize {
        let index = self.effects.len();
        self.effects.push(EffectPass::new(effect));
        index
    }

    pub fn move_effect(&mut self, from: usize, to: usize) -> bool {
        if from >= self.effects.len() || to >= self.effects.len() || from == to {
            return from == to && from < self.effects.len();
        }
        let effect = self.effects.remove(from);
        self.effects.insert(to, effect);
        true
    }

    pub fn remove(&mut self, index: usize) -> Option<EffectPass> {
        (index < self.effects.len()).then(|| self.effects.remove(index))
    }

    /// Drops temporal state without changing configured effects.
    pub fn clear_history(&mut self) {
        self.history.clear();
        self.history_dimensions = None;
        self.history_epoch = self.history_epoch.wrapping_add(1);
    }

    /// Moves animated effects on by a frame. The clock restarts every hour to
    /// keep its precision.
    pub fn advance(&mut self, seconds: f32) {
        self.time = (self.time + seconds) % 3600.0;
    }

    #[cfg(feature = "vulkan")]
    pub fn time(&self) -> f32 {
        self.time
    }

    #[cfg(feature = "vulkan")]
    pub fn history_epoch(&self) -> u32 {
        self.history_epoch
    }

    /// Replaces the whole stack by a ready-made look, or changes nothing if
    /// there is no such look.
    pub fn apply_preset(&mut self, name: &str) -> bool {
        let Some(effects) = preset(name) else {
            return false;
        };
        self.effects = effects.into_iter().map(EffectPass::new).collect();
        self.enabled = true;
        self.clear_history();
        true
    }

    /// Frees all reusable runtime allocations without changing configuration.
    #[cfg(test)]
    pub fn clear_runtime_buffers(&mut self) {
        self.scratch_a = Vec::new();
        self.scratch_b = Vec::new();
        self.bloom_sums = Vec::new();
        self.clear_history();
    }

    /// Applies all enabled passes to a tightly packed RGBA8 framebuffer.
    ///
    /// Alpha is preserved by every built-in effect. Motion blur remembers the
    /// input at its position in the pipeline and starts with an identity frame.
    #[cfg(test)]
    pub fn apply_in_place(
        &mut self,
        width: usize,
        height: usize,
        pixels: &mut [u8],
    ) -> Result<(), PostProcessError> {
        self.apply_with_depth(width, height, pixels, None)
    }

    /// Like [`Self::apply_in_place`], with the 3D depth that focus effects
    /// need. Without it they leave the frame alone.
    pub fn apply_with_depth(
        &mut self,
        width: usize,
        height: usize,
        pixels: &mut [u8],
        depth: Option<&DepthFrame<'_>>,
    ) -> Result<(), PostProcessError> {
        let pixel_count = width
            .checked_mul(height)
            .ok_or(PostProcessError::DimensionOverflow { width, height })?;
        let expected = pixel_count
            .checked_mul(4)
            .ok_or(PostProcessError::DimensionOverflow { width, height })?;
        if expected != pixels.len() {
            return Err(PostProcessError::LengthMismatch {
                expected,
                actual: pixels.len(),
            });
        }
        if pixel_count > self.max_pixels {
            return Err(PostProcessError::PixelLimitExceeded {
                pixels: pixel_count,
                limit: self.max_pixels,
            });
        }
        if self
            .history_dimensions
            .is_some_and(|dimensions| dimensions != (width, height))
        {
            self.clear_history();
        }
        if pixel_count == 0 || !self.enabled {
            return Ok(());
        }

        // Effect and config types are Copy, so walking the ordered list does
        // not allocate and does not hold a borrow across runtime-buffer writes.
        for index in 0..self.effects.len() {
            let pass = self.effects[index];
            if !pass.enabled {
                continue;
            }
            let time = self.time;
            let (copy, spare) = (&mut self.scratch_a, &mut self.scratch_b);
            match pass.effect.sanitized() {
                Effect::Sharpen(config) => sharpen(width, height, pixels, copy, config),
                Effect::Blur(config) => {
                    apply_blur(width, height, pixels, copy, &mut self.bloom_sums, config)
                }
                Effect::Fxaa(config) => fxaa(width, height, pixels, copy, config),
                Effect::FilmGrain(config) => film_grain(width, pixels, time, config),
                Effect::ColorGrade(config) => color_grade(width, pixels, config),
                Effect::Duotone(config) => duotone(width, pixels, config),
                Effect::Outline(config) => outline(width, height, pixels, copy, config),
                Effect::Crt(config) => crt(width, height, pixels, copy, config),
                Effect::LensDistortion(config) => {
                    lens_distortion(width, height, pixels, copy, config)
                }
                Effect::Wave(config) => wave(width, height, pixels, copy, time, config),
                Effect::RadialBlur(config) => radial_blur(width, height, pixels, copy, config),
                Effect::LightShafts(config) => {
                    light_shafts(width, height, pixels, copy, spare, config)
                }
                Effect::TiltShift(config) => tilt_shift(width, height, pixels, copy, config),
                Effect::DepthOfField(config) => {
                    if let Some(depth) = depth {
                        depth_of_field(width, height, pixels, copy, depth, config);
                    }
                }
                Effect::Glitch(config) => glitch(width, height, pixels, copy, time, config),
                Effect::Halftone(config) => halftone(width, height, pixels, copy, config),
                Effect::Palette(config) => palette(width, pixels, config),
                Effect::Bloom(config) => apply_bloom(
                    width,
                    height,
                    pixels,
                    &mut self.scratch_a,
                    &mut self.scratch_b,
                    &mut self.bloom_sums,
                    config,
                ),
                Effect::Pixelate(config) => apply_pixelate(width, height, pixels, config),
                Effect::ChromaticAberration(config) => {
                    apply_chromatic_aberration(width, height, pixels, &mut self.scratch_a, config)
                }
                Effect::MotionBlur(config) => {
                    apply_motion_blur(pixels, &mut self.scratch_a, &mut self.history, config);
                    self.history_dimensions = Some((width, height));
                }
                Effect::Quantization(config) => {
                    apply_quantization(width, pixels, config);
                }
                Effect::Vignette(config) => apply_vignette(width, height, pixels, config),
                Effect::Grayscale(config) => apply_grayscale(pixels, config),
                Effect::Invert(config) => apply_invert(pixels, config),
                Effect::BrightnessContrastSaturation(config) => {
                    apply_brightness_contrast_saturation(pixels, config)
                }
                Effect::ExposureTonemap(config) => apply_exposure_tonemap(width, pixels, config),
            }
        }
        Ok(())
    }
}

fn resize_buffer(buffer: &mut Vec<u8>, len: usize) {
    if buffer.len() != len {
        buffer.resize(len, 0);
    }
}

fn finite_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

fn clamp01(value: f32) -> f32 {
    finite_or(value, 0.0).clamp(0.0, 1.0)
}

fn byte_from_unit(value: f32) -> u8 {
    (clamp01(value) * 255.0).round() as u8
}

fn mix_byte(from: u8, to: u8, amount: f32) -> u8 {
    let amount = clamp01(amount);
    (from as f32 + (to as f32 - from as f32) * amount).round() as u8
}

fn luma(red: f32, green: f32, blue: f32) -> f32 {
    red * 0.2126 + green * 0.7152 + blue * 0.0722
}

// Keep small images and WebAssembly on the calling thread. Each band
// reads the same immutable input and owns disjoint destination rows.
#[cfg_attr(target_arch = "wasm32", allow(unused_variables))]
fn frame_band_rows(width: usize, height: usize) -> usize {
    #[cfg(not(target_arch = "wasm32"))]
    if width * height >= 256 * 1024 && height >= 128 {
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
        return height.div_ceil(workers).max(64);
    }
    height
}

#[cfg_attr(target_arch = "wasm32", allow(unused_variables))]
pub(crate) fn frame_bands(pixels: &mut [u8], width: usize, work: impl Fn(usize, &mut [u8]) + Sync) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let height = pixels.len() / (width * 4);
        let rows = frame_band_rows(width, height);
        if rows < height {
            std::thread::scope(|scope| {
                for (index, band) in pixels.chunks_mut(rows * width * 4).enumerate() {
                    let work = &work;
                    scope.spawn(move || work(index * rows, band));
                }
            });
            return;
        }
    }
    work(0, pixels);
}

fn apply_bloom(
    width: usize,
    height: usize,
    pixels: &mut [u8],
    thresholded: &mut Vec<u8>,
    blurred: &mut Vec<u8>,
    column_sums: &mut Vec<[u32; 3]>,
    config: BloomConfig,
) {
    let radius = config.radius.min(64) as usize;
    let intensity = finite_or(config.intensity, 0.0).max(0.0);
    if radius == 0 || intensity == 0.0 {
        return;
    }
    let threshold = clamp01(config.threshold);
    resize_buffer(thresholded, pixels.len());
    resize_buffer(blurred, pixels.len());

    let threshold_span = (1.0 - threshold).max(1.0 / 255.0);
    let knee = if config.soft {
        0.15 * threshold.min(threshold_span)
    } else {
        0.0
    };
    let minimum = (threshold - knee) * 255.0;
    frame_bands(thresholded, width, |start, output| {
        for (source, destination) in pixels[start * width * 4..]
            .chunks_exact(4)
            .zip(output.chunks_exact_mut(4))
        {
            if (source[0].max(source[1]).max(source[2]) as f32) < minimum {
                destination.fill(0);
                continue;
            }
            let luminance = luma(
                source[0] as f32 / 255.0,
                source[1] as f32 / 255.0,
                source[2] as f32 / 255.0,
            );
            let excess = luminance - threshold;
            let excess = if config.soft {
                let ramp = (excess + knee).clamp(0.0, 2.0 * knee);
                excess.max(ramp * ramp / (4.0 * knee).max(1e-6))
            } else {
                excess
            };
            let contribution = (excess / threshold_span).clamp(0.0, 1.0);
            destination[0] = (source[0] as f32 * contribution).round() as u8;
            destination[1] = (source[1] as f32 * contribution).round() as u8;
            destination[2] = (source[2] as f32 * contribution).round() as u8;
            destination[3] = source[3];
        }
    });
    // Two smaller boxes approximate a tent without extra frame buffers.
    if config.soft && radius > 1 {
        blur_bloom(
            width,
            height,
            radius / 2,
            thresholded,
            blurred,
            column_sums,
            None,
        );
    }
    let radius = if config.soft {
        radius.div_ceil(2)
    } else {
        radius
    };
    blur_bloom(
        width,
        height,
        radius,
        thresholded,
        blurred,
        column_sums,
        Some((pixels, intensity)),
    );
}

/// Two box blurs, which together look like a smooth falloff.
fn apply_blur(
    width: usize,
    height: usize,
    pixels: &mut [u8],
    spare: &mut Vec<u8>,
    column_sums: &mut Vec<[u32; 3]>,
    config: BlurConfig,
) {
    let radius = config.radius as usize;
    if radius == 0 {
        return;
    }
    resize_buffer(spare, pixels.len());
    if radius > 1 {
        blur_bloom(width, height, radius / 2, pixels, spare, column_sums, None);
    }
    blur_bloom(
        width,
        height,
        radius.div_ceil(2),
        pixels,
        spare,
        column_sums,
        None,
    );
}

fn blur_bloom(
    width: usize,
    height: usize,
    radius: usize,
    source: &mut [u8],
    blurred: &mut [u8],
    column_sums: &mut Vec<[u32; 3]>,
    output: Option<(&mut [u8], f32)>,
) {
    // A separable sliding box blur keeps cost linear in framebuffer size and
    // independent of the configured radius.
    frame_bands(blurred, width, |start, band| {
        for (source_row, destination_row) in source[start * width * 4..]
            .chunks_exact(width * 4)
            .zip(band.chunks_exact_mut(width * 4))
        {
            let mut sum = [0u32; 3];
            for pixel in source_row[..(radius.min(width - 1) + 1) * 4].chunks_exact(4) {
                for channel in 0..3 {
                    sum[channel] += pixel[channel] as u32;
                }
            }
            for (x, pixel) in destination_row.chunks_exact_mut(4).enumerate() {
                let left = x.saturating_sub(radius);
                let right = x.saturating_add(radius).min(width - 1);
                let count = (right - left + 1) as u32;
                for channel in 0..3 {
                    pixel[channel] = (sum[channel] / count) as u8;
                }
                if x >= radius {
                    let leaving = &source_row[(x - radius) * 4..][..3];
                    for channel in 0..3 {
                        sum[channel] -= leaving[channel] as u32;
                    }
                }
                if x + radius + 1 < width {
                    let entering = &source_row[(x + radius + 1) * 4..][..3];
                    for channel in 0..3 {
                        sum[channel] += entering[channel] as u32;
                    }
                }
            }
        }
    });
    let (pixels, intensity, additive) = match output {
        Some((pixels, intensity)) => (pixels, intensity, true),
        None => (source, 1.0, false),
    };
    // Keep one running sum per column so the vertical pass streams contiguous
    // rows instead of striding through the framebuffer separately per channel.
    let band_rows = frame_band_rows(width, height);
    column_sums.resize(width * height.div_ceil(band_rows), [0; 3]);
    let vertical = |start: usize, band: &mut [u8], column_sums: &mut [[u32; 3]]| {
        column_sums.fill([0; 3]);
        for row in blurred
            [start.saturating_sub(radius) * width * 4..(start + radius + 1).min(height) * width * 4]
            .chunks_exact(width * 4)
        {
            for (sum, pixel) in column_sums.iter_mut().zip(row.chunks_exact(4)) {
                for channel in 0..3 {
                    sum[channel] += pixel[channel] as u32;
                }
            }
        }
        for (local_y, row) in band.chunks_exact_mut(width * 4).enumerate() {
            let y = start + local_y;
            let top = y.saturating_sub(radius);
            let bottom = y.saturating_add(radius).min(height - 1);
            let count = (bottom - top + 1) as f32;
            for (pixel, sum) in row.chunks_exact_mut(4).zip(column_sums.iter()) {
                for channel in 0..3 {
                    let bloom = sum[channel] as f32 / count * intensity;
                    let base = if additive { pixel[channel] as f32 } else { 0.0 };
                    pixel[channel] = (base + bloom).clamp(0.0, 255.0).round() as u8;
                }
            }
            if y >= radius {
                let leaving = &blurred[(y - radius) * width * 4..][..width * 4];
                for (sum, pixel) in column_sums.iter_mut().zip(leaving.chunks_exact(4)) {
                    for channel in 0..3 {
                        sum[channel] -= pixel[channel] as u32;
                    }
                }
            }
            if y + radius + 1 < height {
                let entering = &blurred[(y + radius + 1) * width * 4..][..width * 4];
                for (sum, pixel) in column_sums.iter_mut().zip(entering.chunks_exact(4)) {
                    for channel in 0..3 {
                        sum[channel] += pixel[channel] as u32;
                    }
                }
            }
        }
    };
    #[cfg(not(target_arch = "wasm32"))]
    if band_rows < height {
        std::thread::scope(|scope| {
            for (index, (band, sums)) in pixels
                .chunks_mut(band_rows * width * 4)
                .zip(column_sums.chunks_mut(width))
                .enumerate()
            {
                let work = &vertical;
                scope.spawn(move || work(index * band_rows, band, sums));
            }
        });
        return;
    }
    vertical(0, pixels, column_sums);
}

fn apply_pixelate(width: usize, height: usize, pixels: &mut [u8], config: PixelateConfig) {
    let block_size = (config.block_size.max(1) as usize).min(width.max(height));
    if block_size <= 1 {
        return;
    }
    // Blocks do not overlap, so their first pixel can be sampled in place.
    for block_y in (0..height).step_by(block_size) {
        for block_x in (0..width).step_by(block_size) {
            let sample = (block_y * width + block_x) * 4;
            let color = [
                pixels[sample],
                pixels[sample + 1],
                pixels[sample + 2],
                pixels[sample + 3],
            ];
            let end_y = block_y.saturating_add(block_size).min(height);
            let end_x = block_x.saturating_add(block_size).min(width);
            for y in block_y..end_y {
                let row = &mut pixels[(y * width + block_x) * 4..(y * width + end_x) * 4];
                for pixel in row.chunks_exact_mut(4) {
                    pixel.copy_from_slice(&color);
                }
            }
        }
    }
}

fn apply_chromatic_aberration(
    width: usize,
    height: usize,
    pixels: &mut [u8],
    source: &mut Vec<u8>,
    config: ChromaticAberrationConfig,
) {
    let distance = finite_or(config.offset_pixels, 0.0).clamp(-4096.0, 4096.0);
    if distance.abs() < 0.5 {
        return;
    }
    let angle = finite_or(config.angle_degrees, 0.0).to_radians();
    let dx = (distance * angle.cos()).round() as isize;
    let dy = (distance * angle.sin()).round() as isize;
    if dx == 0 && dy == 0 {
        return;
    }
    resize_buffer(source, pixels.len());
    source.copy_from_slice(pixels);
    let max_x = width.saturating_sub(1) as isize;
    let max_y = height.saturating_sub(1) as isize;
    for y in 0..height {
        for x in 0..width {
            let red_x = (x as isize + dx).clamp(0, max_x) as usize;
            let red_y = (y as isize + dy).clamp(0, max_y) as usize;
            let blue_x = (x as isize - dx).clamp(0, max_x) as usize;
            let blue_y = (y as isize - dy).clamp(0, max_y) as usize;
            let destination = (y * width + x) * 4;
            pixels[destination] = source[(red_y * width + red_x) * 4];
            pixels[destination + 2] = source[(blue_y * width + blue_x) * 4 + 2];
        }
    }
}

fn apply_motion_blur(
    pixels: &mut [u8],
    blend_table: &mut Vec<u8>,
    history: &mut Vec<u8>,
    config: MotionBlurConfig,
) {
    let strength = clamp01(config.strength);
    if history.len() != pixels.len() || strength == 0.0 {
        resize_buffer(history, pixels.len());
        history.copy_from_slice(pixels);
        return;
    }
    if strength == 0.5 {
        // Half-strength blending is an exact rounded integer average for RGBA8.
        for (pixel, previous) in pixels.chunks_exact_mut(4).zip(history.chunks_exact_mut(4)) {
            let current = [pixel[0], pixel[1], pixel[2], pixel[3]];
            for channel in 0..3 {
                pixel[channel] =
                    ((u16::from(current[channel]) + u16::from(previous[channel]) + 1) / 2) as u8;
            }
            previous.copy_from_slice(&current);
        }
        return;
    }
    if strength == 1.0 {
        for (pixel, previous) in pixels.chunks_exact_mut(4).zip(history.chunks_exact_mut(4)) {
            let current = [pixel[0], pixel[1], pixel[2], pixel[3]];
            pixel[..3].copy_from_slice(&previous[..3]);
            previous.copy_from_slice(&current);
        }
        return;
    }
    if pixels.len() >= 65_536 * 4 {
        // Large frames amortize all 256 x 256 channel pairs. Reuse the stack's
        // scratch storage, and rebuild for the current strength on each pass.
        resize_buffer(blend_table, 65_536);
        for (index, value) in blend_table.iter_mut().enumerate() {
            *value = mix_byte((index >> 8) as u8, index as u8, strength);
        }
        for (pixel, previous) in pixels.chunks_exact_mut(4).zip(history.chunks_exact_mut(4)) {
            let current = [pixel[0], pixel[1], pixel[2], pixel[3]];
            for channel in 0..3 {
                let index = ((current[channel] as usize) << 8) | previous[channel] as usize;
                pixel[channel] = blend_table[index];
            }
            previous.copy_from_slice(&current);
        }
        return;
    }
    // Save each input pixel before blending, avoiding two full-frame copies.
    for (pixel, previous) in pixels.chunks_exact_mut(4).zip(history.chunks_exact_mut(4)) {
        let current = [pixel[0], pixel[1], pixel[2], pixel[3]];
        pixel[0] = mix_byte(current[0], previous[0], strength);
        pixel[1] = mix_byte(current[1], previous[1], strength);
        pixel[2] = mix_byte(current[2], previous[2], strength);
        previous.copy_from_slice(&current);
    }
}

// RGBA8 has only 256 possible values per channel. Evaluate expensive transfer
// functions once per value, while retaining the direct path for small images.
fn map_rgb(pixels: &mut [u8], transform: impl Fn(u8) -> u8) {
    if pixels.len() < 256 * 4 {
        for pixel in pixels.chunks_exact_mut(4) {
            for channel in &mut pixel[..3] {
                *channel = transform(*channel);
            }
        }
        return;
    }
    let table: [u8; 256] = std::array::from_fn(|value| transform(value as u8));
    for pixel in pixels.chunks_exact_mut(4) {
        pixel[0] = table[pixel[0] as usize];
        pixel[1] = table[pixel[1] as usize];
        pixel[2] = table[pixel[2] as usize];
    }
}

/// Ordered-dither thresholds.
const BAYER_4X4: [f32; 16] = [
    0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0,
];

fn apply_quantization(width: usize, pixels: &mut [u8], config: QuantizationConfig) {
    let levels = config.levels.max(2) as f32;
    let steps = levels - 1.0;
    let dither_strength = finite_or(config.dither_strength, 0.0).clamp(0.0, 1.0);
    let quantize = |value: u8, dither: f32| {
        let normalized = (value as f32 / 255.0 + dither).clamp(0.0, 1.0);
        byte_from_unit((normalized * steps).round() / steps)
    };
    if dither_strength == 0.0 {
        map_rgb(pixels, |value| quantize(value, 0.0));
        return;
    }
    let dithers = BAYER_4X4.map(|value| ((value + 0.5) / 16.0 - 0.5) * dither_strength / steps);
    if pixels.len() < 4096 * 4 {
        for (y, row) in pixels.chunks_exact_mut(width * 4).enumerate() {
            for (x, pixel) in row.chunks_exact_mut(4).enumerate() {
                let dither = dithers[(y % 4) * 4 + x % 4];
                for channel in &mut pixel[..3] {
                    *channel = quantize(*channel, dither);
                }
            }
        }
        return;
    }
    let tables: [[u8; 256]; 16] = std::array::from_fn(|index| {
        std::array::from_fn(|value| quantize(value as u8, dithers[index]))
    });
    for (y, row) in pixels.chunks_exact_mut(width * 4).enumerate() {
        let row_tables = &tables[(y % 4) * 4..][..4];
        for (x, pixel) in row.chunks_exact_mut(4).enumerate() {
            let table = &row_tables[x % 4];
            pixel[0] = table[pixel[0] as usize];
            pixel[1] = table[pixel[1] as usize];
            pixel[2] = table[pixel[2] as usize];
        }
    }
}

fn apply_vignette(width: usize, height: usize, pixels: &mut [u8], config: VignetteConfig) {
    let strength = clamp01(config.strength);
    if strength == 0.0 {
        return;
    }
    let radius = clamp01(config.radius);
    let softness = finite_or(config.softness, 0.0).clamp(0.0001, 1.0);
    let width_denominator = width.saturating_sub(1).max(1) as f32;
    let height_denominator = height.saturating_sub(1).max(1) as f32;
    for y in 0..height {
        let normalized_y = y as f32 / height_denominator * 2.0 - 1.0;
        for x in 0..width {
            let normalized_x = x as f32 / width_denominator * 2.0 - 1.0;
            let distance = (normalized_x * normalized_x + normalized_y * normalized_y).sqrt()
                / std::f32::consts::SQRT_2;
            let transition = ((distance - radius) / softness).clamp(0.0, 1.0);
            let smooth = transition * transition * (3.0 - 2.0 * transition);
            let multiplier = 1.0 - smooth * strength;
            let index = (y * width + x) * 4;
            pixels[index] = (pixels[index] as f32 * multiplier).round() as u8;
            pixels[index + 1] = (pixels[index + 1] as f32 * multiplier).round() as u8;
            pixels[index + 2] = (pixels[index + 2] as f32 * multiplier).round() as u8;
        }
    }
}

fn apply_grayscale(pixels: &mut [u8], config: GrayscaleConfig) {
    let amount = clamp01(config.amount);
    if amount == 0.0 {
        return;
    }
    if amount == 1.0 {
        for pixel in pixels.chunks_exact_mut(4) {
            let gray = luma(pixel[0] as f32, pixel[1] as f32, pixel[2] as f32).round() as u8;
            pixel[..3].fill(gray);
        }
        return;
    }
    for pixel in pixels.chunks_exact_mut(4) {
        let gray = luma(pixel[0] as f32, pixel[1] as f32, pixel[2] as f32).round() as u8;
        pixel[0] = mix_byte(pixel[0], gray, amount);
        pixel[1] = mix_byte(pixel[1], gray, amount);
        pixel[2] = mix_byte(pixel[2], gray, amount);
    }
}

fn apply_invert(pixels: &mut [u8], config: InvertConfig) {
    let amount = clamp01(config.amount);
    if amount == 0.0 {
        return;
    }
    if amount == 1.0 {
        for pixel in pixels.chunks_exact_mut(4) {
            pixel[0] = 255 - pixel[0];
            pixel[1] = 255 - pixel[1];
            pixel[2] = 255 - pixel[2];
        }
    } else {
        map_rgb(pixels, |value| mix_byte(value, 255 - value, amount));
    }
}

fn apply_brightness_contrast_saturation(
    pixels: &mut [u8],
    config: BrightnessContrastSaturationConfig,
) {
    let brightness = finite_or(config.brightness, 0.0).clamp(-1.0, 1.0);
    let contrast = finite_or(config.contrast, 0.0).clamp(-1.0, 4.0) + 1.0;
    let saturation = finite_or(config.saturation, 0.0).clamp(-1.0, 4.0) + 1.0;
    if brightness == 0.0 && contrast == 1.0 && saturation == 1.0 {
        return;
    }
    for pixel in pixels.chunks_exact_mut(4) {
        let mut red = (pixel[0] as f32 / 255.0 - 0.5) * contrast + 0.5 + brightness;
        let mut green = (pixel[1] as f32 / 255.0 - 0.5) * contrast + 0.5 + brightness;
        let mut blue = (pixel[2] as f32 / 255.0 - 0.5) * contrast + 0.5 + brightness;
        let gray = luma(red, green, blue);
        red = gray + (red - gray) * saturation;
        green = gray + (green - gray) * saturation;
        blue = gray + (blue - gray) * saturation;
        pixel[0] = byte_from_unit(red);
        pixel[1] = byte_from_unit(green);
        pixel[2] = byte_from_unit(blue);
    }
}

fn apply_exposure_tonemap(width: usize, pixels: &mut [u8], config: ExposureTonemapConfig) {
    let exposure = finite_or(config.exposure, 0.0).clamp(-24.0, 24.0).exp2();
    let gamma = finite_or(config.gamma, 2.2).clamp(0.1, 8.0);
    let encode = |value: f32| byte_from_unit(value.max(0.0).powf(1.0 / gamma));
    if matches!(
        config.operator,
        TonemapOperator::Agx | TonemapOperator::Neutral
    ) {
        // These mix the channels, so one table per channel can't hold them.
        let decode: [f32; 256] =
            std::array::from_fn(|value| (value as f32 / 255.0).powf(gamma) * exposure);
        frame_bands(pixels, width, |_, band| {
            for pixel in band.chunks_exact_mut(4) {
                let linear = std::array::from_fn(|i| decode[pixel[i] as usize]);
                let mapped = tonemap(config.operator, linear);
                for channel in 0..3 {
                    pixel[channel] = encode(mapped[channel]);
                }
            }
        });
        return;
    }
    map_rgb(pixels, |value| {
        let linear = (value as f32 / 255.0).powf(gamma) * exposure;
        encode(tonemap(config.operator, [linear; 3])[0])
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effects_load_from_every_scene_format() {
        let bloom = Effect::Bloom(BloomConfig {
            threshold: 0.123,
            ..Default::default()
        });
        for effect in Effect::all().into_iter().chain([bloom]) {
            let json = serde_json::to_string(&effect).expect("write JSON");
            assert_eq!(
                serde_json::from_str::<Effect>(&json).expect("read JSON"),
                effect
            );
            let mut packed = Vec::new();
            effect
                .serialize(&mut rmp_serde::Serializer::new(&mut packed).with_struct_map())
                .expect("write MessagePack");
            assert_eq!(
                rmp_serde::from_slice::<Effect>(&packed).expect("read"),
                effect
            );
        }
        let reordered = r#"{"settings": {"threshold": 0.123}, "type": "bloom"}"#;
        assert_eq!(
            serde_json::from_str::<Effect>(reordered).expect("any order"),
            bloom
        );
        assert!(serde_json::from_str::<Effect>(r#"{"type": "nonsense"}"#).is_err());

        let broken = Effect::Bloom(BloomConfig {
            threshold: f32::NAN,
            ..Default::default()
        });
        let packed = rmp_serde::to_vec_named(&broken).expect("write NaN");
        let loaded = rmp_serde::from_slice::<Effect>(&packed).expect("NaN becomes the default");
        assert_eq!(loaded, Effect::Bloom(Default::default()));
    }

    fn apply(effect: Effect, width: usize, height: usize, pixels: &mut [u8]) {
        PostProcessStack::with_effects([effect])
            .apply_in_place(width, height, pixels)
            .expect("post-process effect should apply");
    }

    #[test]
    fn empty_or_disabled_stack_is_identity() {
        let original = vec![10, 20, 30, 40, 100, 110, 120, 130];
        let mut pixels = original.clone();
        PostProcessStack::new()
            .apply_in_place(2, 1, &mut pixels)
            .expect("empty stack should apply");
        assert_eq!(pixels, original);

        let mut stack = PostProcessStack::with_effects([Effect::Invert(InvertConfig::default())]);
        stack.enabled = false;
        stack
            .apply_in_place(2, 1, &mut pixels)
            .expect("disabled stack should apply");
        assert_eq!(pixels, original);
    }

    #[test]
    fn dimensions_and_pixel_limit_are_validated() {
        let mut stack = PostProcessStack::new();
        assert!(matches!(
            stack.apply_in_place(2, 2, &mut [0; 8]),
            Err(PostProcessError::LengthMismatch { .. })
        ));
        assert!(matches!(
            stack.apply_in_place(usize::MAX, 2, &mut []),
            Err(PostProcessError::DimensionOverflow { .. })
        ));
        stack.max_pixels = 1;
        assert!(matches!(
            stack.apply_in_place(2, 1, &mut [0; 8]),
            Err(PostProcessError::PixelLimitExceeded { .. })
        ));
    }

    #[test]
    fn bloom_band_boundaries_match_single_column() {
        let mut column = patterned_pixels(1, 515);
        let mut wide: Vec<u8> = column.chunks_exact(4).flat_map(|p| p.repeat(513)).collect();
        let bloom = BloomConfig {
            threshold: 0.4,
            intensity: 0.7,
            radius: 13,
            soft: true,
        };
        apply(Effect::Bloom(bloom), 1, 515, &mut column);
        apply(Effect::Bloom(bloom), 513, 515, &mut wide);
        for (row, expected) in wide.chunks_exact(513 * 4).zip(column.chunks_exact(4)) {
            assert!(row.chunks_exact(4).all(|pixel| pixel == expected));
        }
    }

    #[test]
    fn soft_bloom_fades_toward_edges_and_preserves_alpha() {
        let mut pixels = [0, 0, 0, 92].repeat(15);
        pixels[28..31].fill(255);
        apply(
            Effect::Bloom(BloomConfig {
                threshold: 0.5,
                intensity: 1.0,
                radius: 4,
                soft: true,
            }),
            15,
            1,
            &mut pixels,
        );
        assert!(pixels[32] > pixels[40] && pixels[40] > pixels[44]);
        assert_eq!(pixels[48], 0);
        assert!(pixels.chunks_exact(4).all(|p| p[3] == 92));
    }

    #[test]
    fn bloom_spreads_bright_pixels_without_changing_alpha() {
        let mut pixels = vec![0, 0, 0, 17, 255, 255, 255, 23, 0, 0, 0, 31];
        apply(
            Effect::Bloom(BloomConfig {
                soft: false,
                threshold: 0.5,
                intensity: 1.0,
                radius: 1,
            }),
            3,
            1,
            &mut pixels,
        );
        assert!(pixels[0] > 0 && pixels[8] > 0);
        assert_eq!([pixels[3], pixels[7], pixels[11]], [17, 23, 31]);
    }

    #[test]
    fn pixelate_repeats_the_first_color_in_each_block() {
        let mut pixels = vec![10, 20, 30, 40, 200, 210, 220, 230];
        apply(
            Effect::Pixelate(PixelateConfig { block_size: 2 }),
            2,
            1,
            &mut pixels,
        );
        assert_eq!(pixels, vec![10, 20, 30, 40, 10, 20, 30, 40]);
    }

    #[test]
    fn chromatic_aberration_offsets_red_and_blue_in_opposite_directions() {
        let mut pixels = vec![0, 0, 200, 255, 0, 50, 0, 255, 100, 0, 0, 255];
        apply(
            Effect::ChromaticAberration(ChromaticAberrationConfig {
                offset_pixels: 1.0,
                angle_degrees: 0.0,
            }),
            3,
            1,
            &mut pixels,
        );
        assert_eq!(&pixels[4..8], &[100, 50, 200, 255]);
    }

    #[test]
    fn motion_blur_uses_previous_frame_and_resets_on_resize() {
        let mut stack = PostProcessStack::with_effects([Effect::MotionBlur(MotionBlurConfig {
            strength: 0.5,
        })]);
        let mut first = vec![0, 0, 0, 33];
        stack
            .apply_in_place(1, 1, &mut first)
            .expect("first temporal frame should apply");
        assert_eq!(first, vec![0, 0, 0, 33]);

        let mut second = vec![255, 255, 255, 44];
        stack
            .apply_in_place(1, 1, &mut second)
            .expect("second temporal frame should apply");
        assert_eq!(second, vec![128, 128, 128, 44]);

        let mut resized = vec![200, 100, 50, 10, 20, 30, 40, 50];
        let expected = resized.clone();
        stack
            .apply_in_place(2, 1, &mut resized)
            .expect("resized temporal frame should apply");
        assert_eq!(resized, expected);
    }

    #[test]
    fn quantization_reduces_channel_levels() {
        let mut pixels = vec![64, 190, 255, 99];
        apply(
            Effect::Quantization(QuantizationConfig {
                levels: 2,
                dither_strength: 0.0,
            }),
            1,
            1,
            &mut pixels,
        );
        assert_eq!(pixels, vec![0, 255, 255, 99]);
    }

    #[test]
    fn vignette_darkens_corners_more_than_the_center() {
        let mut pixels = vec![255; 5 * 5 * 4];
        apply(
            Effect::Vignette(VignetteConfig {
                strength: 1.0,
                radius: 0.0,
                softness: 1.0,
            }),
            5,
            5,
            &mut pixels,
        );
        let corner = pixels[0];
        let center = pixels[(2 * 5 + 2) * 4];
        assert!(center > corner);
        assert!(pixels.chunks_exact(4).all(|pixel| pixel[3] == 255));
    }

    #[test]
    fn grayscale_uses_luminance_and_preserves_alpha() {
        let mut pixels = vec![255, 0, 0, 71];
        apply(
            Effect::Grayscale(GrayscaleConfig::default()),
            1,
            1,
            &mut pixels,
        );
        assert_eq!(pixels[0], pixels[1]);
        assert_eq!(pixels[1], pixels[2]);
        assert_eq!(pixels[3], 71);
    }

    #[test]
    fn invert_supports_partial_blending() {
        let mut pixels = vec![0, 100, 255, 19];
        apply(
            Effect::Invert(InvertConfig { amount: 1.0 }),
            1,
            1,
            &mut pixels,
        );
        assert_eq!(pixels, vec![255, 155, 0, 19]);
    }

    #[test]
    fn brightness_contrast_saturation_adjusts_rgb_only() {
        let mut pixels = vec![0, 0, 0, 12];
        apply(
            Effect::BrightnessContrastSaturation(BrightnessContrastSaturationConfig {
                brightness: 0.25,
                ..BrightnessContrastSaturationConfig::default()
            }),
            1,
            1,
            &mut pixels,
        );
        assert_eq!(pixels, vec![64, 64, 64, 12]);
    }

    #[test]
    fn exposure_and_tonemap_compress_highlights() {
        let mut pixels = vec![255, 255, 255, 101];
        apply(
            Effect::ExposureTonemap(ExposureTonemapConfig {
                exposure: 1.0,
                operator: TonemapOperator::Reinhard,
                gamma: 2.2,
            }),
            1,
            1,
            &mut pixels,
        );
        assert!(pixels[0] > 128 && pixels[0] < 255);
        assert_eq!(pixels[3], 101);
    }

    #[test]
    fn pass_order_is_observable_and_disabled_passes_are_skipped() {
        let quantize = Effect::Quantization(QuantizationConfig {
            levels: 2,
            dither_strength: 0.0,
        });
        let brighten = Effect::BrightnessContrastSaturation(BrightnessContrastSaturationConfig {
            brightness: 0.25,
            ..BrightnessContrastSaturationConfig::default()
        });
        let mut quantize_then_brighten = PostProcessStack::with_effects([quantize, brighten]);
        let mut brighten_then_quantize = PostProcessStack::with_effects([brighten, quantize]);
        let mut first = vec![64, 64, 64, 255];
        let mut second = first.clone();
        quantize_then_brighten
            .apply_in_place(1, 1, &mut first)
            .expect("ordered stack should apply");
        brighten_then_quantize
            .apply_in_place(1, 1, &mut second)
            .expect("reversed stack should apply");
        assert_ne!(first, second);

        quantize_then_brighten.effects[0].enabled = false;
        let mut disabled = vec![64, 64, 64, 255];
        quantize_then_brighten
            .apply_in_place(1, 1, &mut disabled)
            .expect("stack with disabled pass should apply");
        assert_eq!(disabled, vec![128, 128, 128, 255]);
    }

    #[test]
    fn scratch_capacity_is_reused_across_frames() {
        let mut stack = PostProcessStack::with_effects([Effect::Bloom(BloomConfig {
            soft: false,
            threshold: 0.1,
            intensity: 1.0,
            radius: 2,
        })]);
        let mut large = vec![128; 8 * 8 * 4];
        stack
            .apply_in_place(8, 8, &mut large)
            .expect("large frame should apply");
        let capacities = (
            stack.scratch_a.capacity(),
            stack.scratch_b.capacity(),
            stack.bloom_sums.capacity(),
        );
        stack
            .apply_in_place(8, 8, &mut large)
            .expect("same-size frame should reuse storage");
        assert_eq!(
            capacities,
            (
                stack.scratch_a.capacity(),
                stack.scratch_b.capacity(),
                stack.bloom_sums.capacity()
            )
        );

        let mut small = vec![128; 2 * 2 * 4];
        stack
            .apply_in_place(2, 2, &mut small)
            .expect("smaller frame should apply");
        assert_eq!(
            capacities,
            (
                stack.scratch_a.capacity(),
                stack.scratch_b.capacity(),
                stack.bloom_sums.capacity()
            )
        );
    }
    fn patterned_pixels(width: usize, height: usize) -> Vec<u8> {
        (0..width * height * 4)
            .map(|index| (index * 37 + index / 11) as u8)
            .collect()
    }

    #[test]
    fn tonemap_matches_scalar_math_for_all_byte_values_and_parameter_extremes() {
        for operator in [
            TonemapOperator::None,
            TonemapOperator::Reinhard,
            TonemapOperator::Aces,
        ] {
            for exposure in [-30.0, -2.0, 0.0, 1.25, 30.0, f32::NAN, f32::INFINITY] {
                for gamma in [-1.0, 0.1, 1.0, 2.2, 8.0, 10.0, f32::NAN] {
                    let config = ExposureTonemapConfig {
                        operator,
                        exposure,
                        gamma,
                    };
                    let mut pixels: Vec<u8> = (0..256)
                        .flat_map(|v| [v as u8, 255 - v as u8, v as u8, v as u8])
                        .collect();
                    let mut expected = pixels.clone();
                    let exposure = finite_or(exposure, 0.0).clamp(-24.0, 24.0).exp2();
                    let gamma = finite_or(gamma, 2.2).clamp(0.1, 8.0);
                    for pixel in expected.chunks_exact_mut(4) {
                        for channel in &mut pixel[..3] {
                            let linear = (*channel as f32 / 255.0).powf(gamma) * exposure;
                            let mapped = match operator {
                                TonemapOperator::None => linear,
                                TonemapOperator::Reinhard => linear / (1.0 + linear),
                                TonemapOperator::Aces => ((linear * (2.51 * linear + 0.03))
                                    / (linear * (2.43 * linear + 0.59) + 0.14))
                                    .clamp(0.0, 1.0),
                                _ => unreachable!("covered by other tests"),
                            };
                            *channel = byte_from_unit(mapped.max(0.0).powf(1.0 / gamma));
                        }
                    }
                    apply_exposure_tonemap(256, &mut pixels, config);
                    assert_eq!(pixels, expected, "{config:?}");
                }
            }
        }
    }

    #[test]
    fn quantization_matches_scalar_math_across_rows_and_lookup_thresholds() {
        const BAYER: [f32; 16] = [
            0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0,
        ];
        for (width, height) in [(1, 1), (17, 15), (16, 16), (63, 65), (64, 64), (67, 69)] {
            for levels in [0, 2, 3, 8, 127, 255] {
                for strength in [-1.0, 0.0, 0.3, 1.0, 2.0, f32::NAN, f32::INFINITY] {
                    let mut pixels = patterned_pixels(width, height);
                    let mut expected = pixels.clone();
                    let steps = levels.max(2) as f32 - 1.0;
                    let dither_strength = finite_or(strength, 0.0).clamp(0.0, 1.0);
                    for (index, pixel) in expected.chunks_exact_mut(4).enumerate() {
                        let x = index % width;
                        let y = index / width;
                        let dither = ((BAYER[(y % 4) * 4 + x % 4] + 0.5) / 16.0 - 0.5)
                            * dither_strength
                            / steps;
                        for channel in &mut pixel[..3] {
                            let normalized = (*channel as f32 / 255.0 + dither).clamp(0.0, 1.0);
                            *channel = byte_from_unit((normalized * steps).round() / steps);
                        }
                    }
                    apply_quantization(
                        width,
                        &mut pixels,
                        QuantizationConfig {
                            levels,
                            dither_strength: strength,
                        },
                    );
                    assert_eq!(
                        pixels, expected,
                        "{width}x{height}, {levels} levels, {strength} dither"
                    );
                }
            }
        }
    }

    #[test]
    fn pixelation_matches_original_block_samples_without_scratch_storage() {
        for (width, height) in [(1, 19), (23, 1), (13, 17), (32, 24)] {
            for block_size in [0, 1, 2, 4, 16, u32::MAX] {
                let original = patterned_pixels(width, height);
                let mut pixels = original.clone();
                let mut stack =
                    PostProcessStack::with_effects([Effect::Pixelate(PixelateConfig {
                        block_size,
                    })]);
                stack.apply_in_place(width, height, &mut pixels).unwrap();
                let block = (block_size.max(1) as usize).min(width.max(height));
                for y in 0..height {
                    for x in 0..width {
                        let source = ((y / block * block) * width + x / block * block) * 4;
                        let destination = (y * width + x) * 4;
                        assert_eq!(
                            pixels[destination..destination + 4],
                            original[source..source + 4]
                        );
                    }
                }
                assert!(stack.scratch_a.is_empty());
            }
        }
    }

    #[test]
    fn motion_blur_keeps_unblended_history_when_strength_changes() {
        let mut stack =
            PostProcessStack::with_effects([Effect::MotionBlur(MotionBlurConfig::default())]);
        let mut previous: Option<Vec<u8>> = None;
        for (frame, strength) in [0.5, 0.0, 0.5, 1.0, 0.3, f32::NAN, 0.75]
            .into_iter()
            .enumerate()
        {
            stack.effects[0].effect = Effect::MotionBlur(MotionBlurConfig { strength });
            let original: Vec<u8> = patterned_pixels(19, 13)
                .into_iter()
                .map(|v| v.wrapping_add(frame as u8 * 31))
                .collect();
            // A setting that is not a number falls back to its default.
            let strength = finite_or(strength, MotionBlurConfig::default().strength);
            let mut expected = original.clone();
            if let Some(previous) = &previous {
                for (pixel, old) in expected.chunks_exact_mut(4).zip(previous.chunks_exact(4)) {
                    for channel in 0..3 {
                        pixel[channel] = mix_byte(pixel[channel], old[channel], strength);
                    }
                }
            }
            let mut pixels = original.clone();
            stack.apply_in_place(19, 13, &mut pixels).unwrap();
            assert_eq!(pixels, expected);
            assert_eq!(stack.history, original);
            assert!(stack.scratch_a.is_empty());
            previous = Some(original);
        }
    }

    #[test]
    fn bloom_matches_naive_separable_blur_for_edges_and_reused_buffers() {
        let mut stack = PostProcessStack::new();
        for (width, height) in [(1, 1), (1, 19), (23, 1), (13, 17), (32, 24), (7, 5)] {
            for radius in [1, 2, 6, 64, u32::MAX] {
                for threshold in [0.0, 0.4, 1.0] {
                    let config = BloomConfig {
                        soft: false,
                        threshold,
                        intensity: 0.7,
                        radius,
                    };
                    stack.effects = vec![Effect::Bloom(config).into()];
                    let mut pixels = patterned_pixels(width, height);
                    let mut expected = pixels.clone();
                    let mut bright = pixels.clone();
                    for pixel in bright.chunks_exact_mut(4) {
                        let luminance = luma(
                            pixel[0] as f32 / 255.0,
                            pixel[1] as f32 / 255.0,
                            pixel[2] as f32 / 255.0,
                        );
                        let contribution = ((luminance - threshold)
                            / (1.0 - threshold).max(1.0 / 255.0))
                        .clamp(0.0, 1.0);
                        for channel in &mut pixel[..3] {
                            *channel = (*channel as f32 * contribution).round() as u8;
                        }
                    }
                    let radius = radius.min(64) as usize;
                    let mut horizontal = bright.clone();
                    for y in 0..height {
                        for x in 0..width {
                            let left = x.saturating_sub(radius);
                            let right = (x + radius).min(width - 1);
                            for channel in 0..3 {
                                let sum: u32 = (left..=right)
                                    .map(|xx| bright[(y * width + xx) * 4 + channel] as u32)
                                    .sum();
                                horizontal[(y * width + x) * 4 + channel] =
                                    (sum / (right - left + 1) as u32) as u8;
                            }
                        }
                    }
                    for y in 0..height {
                        let top = y.saturating_sub(radius);
                        let bottom = (y + radius).min(height - 1);
                        for x in 0..width {
                            for channel in 0..3 {
                                let sum: u32 = (top..=bottom)
                                    .map(|yy| horizontal[(yy * width + x) * 4 + channel] as u32)
                                    .sum();
                                let bloom =
                                    sum as f32 / (bottom - top + 1) as f32 * config.intensity;
                                let index = (y * width + x) * 4 + channel;
                                expected[index] =
                                    (expected[index] as f32 + bloom).clamp(0.0, 255.0).round()
                                        as u8;
                            }
                        }
                    }
                    stack.apply_in_place(width, height, &mut pixels).unwrap();
                    assert_eq!(pixels, expected, "{width}x{height}, {config:?}");
                }
            }
        }
        stack.clear_runtime_buffers();
        assert_eq!(stack.bloom_sums.capacity(), 0);
    }

    #[test]
    #[ignore = "performance benchmark; run in release mode with --ignored --nocapture"]
    fn benchmark_post_process_1080p() {
        use std::{
            hint::black_box,
            time::{Duration, Instant},
        };
        for (name, effect) in [
            (
                "tonemap",
                Effect::ExposureTonemap(ExposureTonemapConfig::default()),
            ),
            (
                "quantization",
                Effect::Quantization(QuantizationConfig::default()),
            ),
            (
                "dither",
                Effect::Quantization(QuantizationConfig {
                    levels: 8,
                    dither_strength: 0.7,
                }),
            ),
            ("pixelate", Effect::Pixelate(PixelateConfig::default())),
            (
                "motion_blur",
                Effect::MotionBlur(MotionBlurConfig::default()),
            ),
            ("bloom", Effect::Bloom(BloomConfig::default())),
        ] {
            let mut stack = PostProcessStack::with_effects([effect]);
            let mut pixels = patterned_pixels(1920, 1080);
            stack.apply_in_place(1920, 1080, &mut pixels).unwrap();
            let start = Instant::now();
            let mut count = 0;
            while start.elapsed() < Duration::from_millis(500) {
                stack
                    .apply_in_place(1920, 1080, black_box(&mut pixels))
                    .unwrap();
                black_box(&pixels);
                count += 1;
            }
            eprintln!(
                "{name}: {:.3} ms/frame ({count} frames)",
                start.elapsed().as_secs_f64() * 1000.0 / count as f64
            );
        }
    }

    #[test]
    fn half_strength_motion_blur_matches_scalar_rounding_for_every_byte_pair() {
        let mut pixels: Vec<u8> = (0..=255)
            .flat_map(|current| {
                (0..=255).flat_map(move |previous| {
                    [current as u8, previous as u8, current as u8, previous as u8]
                })
            })
            .collect();
        let mut history: Vec<u8> = (0..=255)
            .flat_map(|current| {
                (0..=255).flat_map(move |previous| {
                    [previous as u8, current as u8, previous as u8, current as u8]
                })
            })
            .collect();
        let original = pixels.clone();
        let mut expected = pixels.clone();
        for (pixel, previous) in expected.chunks_exact_mut(4).zip(history.chunks_exact(4)) {
            for channel in 0..3 {
                pixel[channel] = mix_byte(pixel[channel], previous[channel], 0.5);
            }
        }
        apply_motion_blur(
            &mut pixels,
            &mut Vec::new(),
            &mut history,
            MotionBlurConfig { strength: 0.5 },
        );
        assert_eq!(pixels, expected);
        assert_eq!(history, original);
    }

    #[test]
    fn invert_lookup_and_grayscale_fast_path_match_scalar_blending() {
        for amount in [-1.0, 0.0, 0.3, 0.5, 1.0, 2.0, f32::NAN, f32::INFINITY] {
            for count in [17, 256, 1024] {
                let original = patterned_pixels(count, 1);
                let mut expected_invert = original.clone();
                let mut expected_gray = original.clone();
                for pixel in expected_invert.chunks_exact_mut(4) {
                    for channel in &mut pixel[..3] {
                        *channel = mix_byte(*channel, 255 - *channel, amount);
                    }
                }
                for pixel in expected_gray.chunks_exact_mut(4) {
                    let gray =
                        luma(pixel[0] as f32, pixel[1] as f32, pixel[2] as f32).round() as u8;
                    for channel in &mut pixel[..3] {
                        *channel = mix_byte(*channel, gray, amount);
                    }
                }
                let mut inverted = original.clone();
                apply_invert(&mut inverted, InvertConfig { amount });
                let mut grayscale = original;
                apply_grayscale(&mut grayscale, GrayscaleConfig { amount });
                assert_eq!(inverted, expected_invert);
                assert_eq!(grayscale, expected_gray);
            }
        }
    }

    #[test]
    fn motion_blur_lookup_matches_every_byte_pair_and_rebuilds_for_strength_changes() {
        let current: Vec<u8> = (0..=255)
            .flat_map(|from| {
                (0..=255).flat_map(move |to| [from as u8, to as u8, from as u8, to as u8])
            })
            .collect();
        let previous: Vec<u8> = (0..=255)
            .flat_map(|from| {
                (0..=255).flat_map(move |to| [to as u8, from as u8, to as u8, from as u8])
            })
            .collect();
        let mut table = Vec::new();
        for strength in [
            0.3,
            0.7,
            f32::EPSILON,
            1.0 - f32::EPSILON,
            0.0,
            0.5,
            1.0,
            f32::NAN,
        ] {
            let mut expected = current.clone();
            for (pixel, old) in expected.chunks_exact_mut(4).zip(previous.chunks_exact(4)) {
                for channel in 0..3 {
                    pixel[channel] = mix_byte(pixel[channel], old[channel], strength);
                }
            }
            let mut actual = current.clone();
            let mut history = previous.clone();
            apply_motion_blur(
                &mut actual,
                &mut table,
                &mut history,
                MotionBlurConfig { strength },
            );
            assert_eq!(actual, expected, "strength {strength}");
            assert_eq!(history, current);
            assert_eq!(table.capacity(), 65_536);
        }
    }
}

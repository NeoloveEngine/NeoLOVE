//! High dynamic range images, for skies that light a scene.
//!
//! An 8-bit image can't tell the sun from a white wall. These keep the light
//! itself, as linear RGB in one shared-exponent word per pixel, which is what
//! a Radiance file holds and what every GPU can filter.
//!
//! A sky also needs blurred copies of itself: rough materials reflect a wide
//! part of it, and diffuse ones collect half of it. `level` makes them the
//! first time an image is used as a sky, and every renderer shares them.

mod decode;
mod lighting;

use decode::{decode, is_hdr};
pub(crate) use lighting::reflection_level;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::SystemTime;

/// The brightest value a pixel can have.
pub(crate) const MAX_RADIANCE: f32 = 65_408.0;
/// Larger images are halved while they load.
const MAX_PIXELS: usize = 1 << 25;
const MAX_WIDTH: usize = 8192;
const MAX_FILE_BYTES: u64 = 1 << 30;

/// Reads an image file. The last one stays loaded, because the editor makes
/// the scene anew for every change to it, and a large sky takes a while.
pub(crate) fn load(path: &Path) -> Result<Arc<HdrImage>, String> {
    type Loaded = (PathBuf, u64, Option<SystemTime>, Arc<HdrImage>);
    static LAST: Mutex<Option<Loaded>> = Mutex::new(None);

    let file = std::fs::metadata(path).map_err(|error| error.to_string())?;
    let (length, modified) = (file.len(), file.modified().ok());
    if length > MAX_FILE_BYTES {
        return Err(format!(
            "the file is larger than {} MB",
            MAX_FILE_BYTES >> 20
        ));
    }
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((known, known_length, known_time, image)) = &*last
        && (known.as_path(), *known_length, *known_time) == (path, length, modified)
        && modified.is_some()
    {
        return Ok(image.clone());
    }
    // Never two large images for a moment where one will do.
    *last = None;
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    let image = Arc::new(decode(&bytes)?);
    if cfg!(not(neolove_packaged)) {
        *last = Some((path.to_path_buf(), length, modified, image.clone()));
    }
    Ok(image)
}

/// Whether a file starts like an HDR image.
pub(crate) fn is_hdr_file(path: &Path) -> bool {
    use std::io::Read;
    let mut start = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(4).read_to_end(&mut start))
        .is_ok_and(|_| is_hdr(&start))
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Level {
    pub width: usize,
    pub height: usize,
    /// Five bits of exponent over nine each of blue, green and red.
    pub pixels: Vec<u32>,
}

#[derive(Debug)]
pub(crate) struct HdrImage {
    base: Level,
    sky: OnceLock<lighting::Levels>,
}

pub(crate) fn pack(color: [f32; 3]) -> u32 {
    // Not a number and negative light are both darkness.
    let color = color.map(|value| {
        if value > 0.0 {
            value.min(MAX_RADIANCE)
        } else {
            0.0
        }
    });
    let largest = color[0].max(color[1]).max(color[2]);
    let mut exponent = ((largest.to_bits() >> 23) as i32 - 127).max(-16) + 16;
    let scale = |exponent: i32| f32::from_bits(((127 + 24 - exponent) as u32) << 23);
    if (largest * scale(exponent) + 0.5) as u32 == 512 {
        exponent += 1;
    }
    let scale = scale(exponent);
    let [red, green, blue] = color.map(|value| (value * scale + 0.5) as u32);
    red | green << 9 | blue << 18 | (exponent as u32) << 27
}

pub(crate) fn unpack(pixel: u32) -> [f32; 3] {
    let scale = f32::from_bits((127 - 24 + (pixel >> 27)) << 23);
    [pixel & 511, pixel >> 9 & 511, pixel >> 18 & 511].map(|value| value as f32 * scale)
}

/// The longitude and latitude of a direction, each `0..1` over the image.
pub(crate) fn direction_uv([x, y, z]: [f32; 3]) -> [f32; 2] {
    let length = (x * x + y * y + z * z).sqrt().max(f32::EPSILON);
    [
        (z.atan2(x) / std::f32::consts::TAU + 0.5).rem_euclid(1.0),
        0.5 - (y / length).clamp(-1.0, 1.0).asin() / std::f32::consts::PI,
    ]
}

impl Level {
    /// Filtered between pixels, around the seam but not over the poles.
    pub(crate) fn sample(&self, [u, v]: [f32; 2]) -> [f32; 3] {
        if self.pixels.is_empty() {
            return [0.0; 3];
        }
        let x = u * self.width as f32 - 0.5;
        let y = (v * self.height as f32 - 0.5).clamp(0.0, (self.height - 1) as f32);
        let (left, top) = (x.floor(), y as usize);
        let (across, down) = (x - left, y - top as f32);
        let left = (left as i64).rem_euclid(self.width as i64) as usize;
        let right = if left + 1 == self.width { 0 } else { left + 1 };
        let bottom = (top + 1).min(self.height - 1);
        let pixel = |x: usize, y: usize| unpack(self.pixels[y * self.width + x]);
        let corners = [
            pixel(left, top),
            pixel(right, top),
            pixel(left, bottom),
            pixel(right, bottom),
        ];
        std::array::from_fn(|channel| {
            let [a, b, c, d] = corners.map(|corner| corner[channel]);
            let (upper, lower) = (a + (b - a) * across, c + (d - c) * across);
            upper + (lower - upper) * down
        })
    }
}

impl HdrImage {
    pub(crate) fn new(width: usize, height: usize, pixels: Vec<u32>) -> Self {
        debug_assert_eq!(pixels.len(), width * height);
        Self {
            base: Level {
                width,
                height,
                pixels,
            },
            sky: OnceLock::new(),
        }
    }

    pub(crate) fn width(&self) -> u32 {
        self.base.width as u32
    }

    pub(crate) fn height(&self) -> u32 {
        self.base.height as u32
    }

    fn sky(&self) -> &lighting::Levels {
        self.sky.get_or_init(|| lighting::Levels::new(&self.base))
    }

    /// The sky itself is level 0. Each further one is half as wide.
    pub(crate) fn level(&self, index: usize) -> &Level {
        self.sky().get(&self.base, index)
    }

    /// The last level for reflections, that of the roughest materials. The one
    /// after it, which is the last of all, holds the light on diffuse surfaces.
    pub(crate) fn roughest_level(&self) -> usize {
        self.sky().len() - 2
    }

    /// Mirrors `hdr_sky` in the mesh shader.
    pub(crate) fn sample(&self, [u, v]: [f32; 2], lod: f32) -> [f32; 3] {
        let lod = lod.clamp(0.0, (self.sky().len() - 1) as f32);
        // A pole is between the pixels on both sides of it.
        let edge = 0.5 / self.level(lod.ceil() as usize).height as f32;
        let inside = v.clamp(edge, 1.0 - edge);
        let light = self.sample_inside([u, inside], lod);
        let beyond = (v - inside).abs() / (2.0 * edge);
        if beyond == 0.0 {
            return light;
        }
        let other = self.sample_inside([(u + 0.5).fract(), inside], lod);
        std::array::from_fn(|channel| light[channel] + (other[channel] - light[channel]) * beyond)
    }

    fn sample_inside(&self, uv: [f32; 2], lod: f32) -> [f32; 3] {
        let near = self.level(lod as usize).sample(uv);
        if lod.fract() == 0.0 {
            return near;
        }
        let far = self.level(lod as usize + 1).sample(uv);
        std::array::from_fn(|channel| near[channel] + (far[channel] - near[channel]) * lod.fract())
    }

    /// What code that knows only 8-bit images sees: display colours, with
    /// everything brighter than white cut off.
    pub(crate) fn to_rgba8(&self) -> image::RgbaImage {
        display_colors(&self.base)
    }

    /// The same, at most `width` pixels wide.
    #[cfg_attr(neolove_packaged, allow(dead_code))]
    pub(crate) fn preview(&self, width: usize) -> image::RgbaImage {
        let mut smaller: Option<Level> = None;
        loop {
            let level = smaller.as_ref().unwrap_or(&self.base);
            if level.width <= width.max(1) || level.height < 2 {
                return display_colors(level);
            }
            smaller = Some(lighting::halved(level));
        }
    }
}

fn display_colors(level: &Level) -> image::RgbaImage {
    let mut bytes = vec![255; level.pixels.len() * 4];
    if !bytes.is_empty() {
        crate::post_process::frame_bands(&mut bytes, level.width, |first, band| {
            let source = &level.pixels[first * level.width..];
            for (pixel, &packed) in band.chunks_exact_mut(4).zip(source) {
                pixel[..3].copy_from_slice(&unpack(packed).map(display_byte));
            }
        });
    }
    image::RgbaImage::from_raw(level.width as u32, level.height as u32, bytes).unwrap_or_default()
}

/// Encodes light for the screen like the renderers do.
pub(crate) fn display_byte(light: f32) -> u8 {
    (light.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0 + 0.5) as u8
}

#[cfg(test)]
pub(crate) mod tests;

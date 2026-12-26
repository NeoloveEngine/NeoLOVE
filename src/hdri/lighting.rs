//! The blurred copies of a sky that light materials.
//!
//! Smooth materials use the sky and its plain halves. From 512 pixels across
//! down to 64, the levels hold what materials of roughness 0.25, 0.5, 0.75 and
//! 1 reflect, and the last one, of 32, holds the light on diffuse surfaces.
//!
//! All of them turn with the sky, so the directions one pixel gathers light
//! from are the same for every pixel of its row, only further around.
use super::{Level, direction_uv, pack, unpack};
use std::f32::consts::{PI, TAU};

/// The roughest level for reflections is at least this wide.
const ROUGHEST_WIDTH: usize = 64;
/// The roughness of each level for reflections, and how many samples each of its
/// pixels takes.
const ROUGHNESS: [(f32, usize); 4] = [(0.25, 64), (0.5, 128), (0.75, 128), (1.0, 128)];
/// How many of the brightest pixels are followed one by one, in a copy of the
/// sky that is this wide.
const SUNS: usize = 256;
const SUNS_WIDTH: usize = 256;

#[derive(Debug)]
pub(super) struct Levels {
    /// The image itself is the first level, and `rest` starts with the second.
    has_base: bool,
    rest: Vec<Level>,
}

impl Levels {
    pub(super) fn new(base: &Level) -> Self {
        // Small images, and ones that aren't twice as wide as high, are drawn
        // at a size that can be halved down to the last level.
        let last = levels_for(base.width);
        let has_base = base.width >= 1024
            && base.width == base.height * 2
            && base.width.trailing_zeros() as usize >= last + 1;
        let mut rest = Vec::new();
        if !has_base {
            let width = base
                .width
                .max(base.height * 2)
                .clamp(1024, super::MAX_WIDTH);
            rest.push(resized(base, width.next_power_of_two()));
        }
        let first = if has_base { base } else { &rest[0] };
        let count = levels_for(first.width);
        let mut halves = vec![Floats::halved(first)];
        while halves.len() < count {
            let next = halves[halves.len() - 1].half();
            halves.push(next);
        }
        let (suns, dimmed) = without_suns(&halves);
        for index in 1..=count {
            rest.push(if index == count {
                diffuse(&halves[count - 3])
            } else if index + ROUGHNESS.len() >= count {
                let (roughness, samples) = ROUGHNESS[index + ROUGHNESS.len() - count];
                reflection(&dimmed, &suns, halves[index - 1].width, roughness, samples)
            } else {
                halves[index - 1].packed()
            });
        }
        Self { has_base, rest }
    }

    pub(super) fn len(&self) -> usize {
        self.rest.len() + usize::from(self.has_base)
    }

    pub(super) fn get<'a>(&'a self, base: &'a Level, index: usize) -> &'a Level {
        match index.checked_sub(usize::from(self.has_base)) {
            Some(index) => &self.rest[index],
            None => base,
        }
    }
}

/// How many times a sky is halved, down to the diffuse level.
fn levels_for(width: usize) -> usize {
    (width / ROUGHEST_WIDTH).max(1).ilog2() as usize + 1
}

/// Which level a material reflects, between levels too. Mirrors
/// `hdr_reflection_level` in the mesh shader.
pub(crate) fn reflection_level(roughest: f32, roughness: f32) -> f32 {
    // One pixel of a sky wider than 2048 is less than a screen shows.
    let sharpest = (roughest - 5.0).max(0.0);
    let first = roughest - 3.0;
    if roughness < 0.25 {
        sharpest + (first - sharpest) * roughness * 4.0
    } else {
        first + (roughness.min(1.0) - 0.25) * 4.0
    }
}

struct Floats {
    width: usize,
    height: usize,
    pixels: Vec<[f32; 3]>,
}

/// Makes an image row by row. `samples` is how much is read for one pixel,
/// which decides whether threads are worth it.
fn fill_rows<T: Copy + Default + Send>(
    width: usize,
    height: usize,
    samples: usize,
    row: impl Fn(usize, &mut [T]) + Sync,
) -> Vec<T> {
    let mut pixels = vec![T::default(); width * height];
    #[cfg(not(target_arch = "wasm32"))]
    let threads = if width * height * samples > 1 << 18 {
        std::thread::available_parallelism().map_or(1, |count| count.get().min(8))
    } else {
        1
    };
    #[cfg(target_arch = "wasm32")]
    let threads = 1;
    let rows = height.div_ceil(threads);
    let work = |first: usize, band: &mut [T]| {
        for (index, pixels) in band.chunks_exact_mut(width).enumerate() {
            row(first + index, pixels);
        }
    };
    if threads == 1 {
        work(0, &mut pixels);
    } else {
        std::thread::scope(|scope| {
            for (index, band) in pixels.chunks_mut(rows * width).enumerate() {
                let work = &work;
                scope.spawn(move || work(index * rows, band));
            }
        });
    }
    pixels
}

fn latitude(row: f32, height: usize) -> f32 {
    (0.5 - row / height as f32) * PI
}

/// Halves an image. Its rows count by how much of the sky they cover.
fn halve(width: usize, height: usize, pixel: impl Fn(usize, usize) -> [f32; 3] + Sync) -> Floats {
    let (half_width, half_height) = ((width / 2).max(1), (height / 2).max(1));
    let pixels = fill_rows(half_width, half_height, 4, |row, output| {
        let upper = latitude(row as f32 * 2.0 + 0.5, height).cos().max(1.0e-6);
        let lower = latitude(row as f32 * 2.0 + 1.5, height).cos().max(1.0e-6);
        let (upper, lower) = (upper / (upper + lower) * 0.5, lower / (upper + lower) * 0.5);
        let below = (row * 2 + 1).min(height - 1);
        for (column, output) in output.iter_mut().enumerate() {
            let (left, right) = (column * 2, (column * 2 + 1).min(width - 1));
            let [a, b] = [pixel(left, row * 2), pixel(right, row * 2)];
            let [c, d] = [pixel(left, below), pixel(right, below)];
            *output = std::array::from_fn(|i| (a[i] + b[i]) * upper + (c[i] + d[i]) * lower);
        }
    });
    Floats {
        width: half_width,
        height: half_height,
        pixels,
    }
}

pub(super) fn halved(level: &Level) -> Level {
    Floats::halved(level).packed()
}

fn resized(level: &Level, width: usize) -> Level {
    let height = width / 2;
    let pixels = fill_rows(width, height, 4, |row, output: &mut [u32]| {
        for (column, output) in output.iter_mut().enumerate() {
            let u = (column as f32 + 0.5) / width as f32;
            *output = pack(level.sample([u, (row as f32 + 0.5) / height as f32]));
        }
    });
    Level {
        width,
        height,
        pixels,
    }
}

impl Floats {
    fn halved(level: &Level) -> Self {
        halve(level.width, level.height, |x, y| {
            unpack(level.pixels[y * level.width + x])
        })
    }

    fn half(&self) -> Self {
        halve(self.width, self.height, |x, y| {
            self.pixels[y * self.width + x]
        })
    }

    fn packed(&self) -> Level {
        let pixels = self.pixels.iter().map(|&color| pack(color)).collect();
        Level {
            width: self.width,
            height: self.height,
            pixels,
        }
    }
}

/// A bright pixel: its direction, and the light above that of the others times
/// its part of the sky.
struct Sun {
    direction: [f32; 3],
    light: [f32; 3],
}

/// Takes the brightest light out of the sky. A few samples would miss a sun or
/// show it many times, so `reflection` spreads it by itself. Returns the rest of
/// the sky from 1024 pixels across down.
fn without_suns(halves: &[Floats]) -> (Vec<Sun>, Vec<Floats>) {
    let widest = |width| {
        halves
            .iter()
            .position(|level| level.width <= width)
            .unwrap_or(0)
    };
    let source = &halves[widest(SUNS_WIDTH)];
    let brightness = |pixel: &[f32; 3]| pixel[0].max(pixel[1]).max(pixel[2]);
    let mut sorted: Vec<f32> = source.pixels.iter().map(brightness).collect();
    let rank = SUNS.min(sorted.len() - 1);
    let limit = *sorted.select_nth_unstable_by(rank, |a, b| b.total_cmp(a)).1;

    let mut suns = Vec::new();
    let mut calm = source.pixels.clone();
    for (index, pixel) in calm.iter_mut().enumerate() {
        let bright = brightness(pixel);
        if bright <= limit {
            continue;
        }
        let (row, column) = (index / source.width, index % source.width);
        let (up, out) = latitude(row as f32 + 0.5, source.height).sin_cos();
        let (z, x) = (((column as f32 + 0.5) / source.width as f32 - 0.5) * TAU).sin_cos();
        let area = TAU * PI / (source.width * source.height) as f32 * out;
        suns.push(Sun {
            direction: [x * out, up, z * out],
            light: pixel.map(|value| value * (1.0 - limit / bright) * area),
        });
        *pixel = pixel.map(|value| value * limit / bright);
    }

    // The same pixels of the finer copies become as dim, and even.
    let finest = &halves[widest(1024)];
    let step = finest.width / source.width;
    let mut pixels = finest.pixels.clone();
    for (index, pixel) in pixels.iter_mut().enumerate() {
        let parent = index / finest.width / step * source.width + index % finest.width / step;
        if calm[parent] != source.pixels[parent] {
            *pixel = calm[parent];
        }
    }
    let mut dimmed = vec![Floats {
        width: finest.width,
        height: finest.height,
        pixels,
    }];
    while dimmed[dimmed.len() - 1].width > ROUGHEST_WIDTH / 2 {
        let next = dimmed[dimmed.len() - 1].half();
        dimmed.push(next);
    }
    (suns, dimmed)
}

/// What a rough mirror shows of the sky, for every direction it reflects.
fn reflection(
    halves: &[Floats],
    suns: &[Sun],
    width: usize,
    roughness: f32,
    count: usize,
) -> Level {
    let height = width / 2;
    let alpha = roughness * roughness;
    let source_area = 4.0 * PI / (halves[0].width * halves[0].height) as f32;
    // Directions around the pole, spread like the microfacets that reflect.
    let mut samples = Vec::with_capacity(count);
    for sample in 0..count {
        let across = (sample as f32 + 0.5) / count as f32;
        let around = (sample as u32).reverse_bits() as f32 / 2.0f32.powi(32) * TAU;
        let cosine = ((1.0 - across) / (1.0 + (alpha * alpha - 1.0) * across)).sqrt();
        let sine = (1.0 - cosine * cosine).max(0.0).sqrt();
        let light = 2.0 * cosine * cosine - 1.0;
        if light <= 0.0 {
            continue;
        }
        let spread = cosine * cosine * (alpha * alpha - 1.0) + 1.0;
        let density = alpha * alpha / (PI * spread * spread) * 0.25;
        // Each sample stands for a part of the sky, and reads the level where
        // that part is about two pixels wide.
        let area = 1.0 / (count as f32 * density);
        let lod = (0.5 * (area / source_area).log2() + 1.0).max(0.0) as usize;
        let level = &halves[lod.min(halves.len() - 1)];
        let sideways = 2.0 * cosine * sine;
        samples.push((
            [around.cos() * sideways, light, around.sin() * sideways],
            level,
        ));
    }
    let total: f32 = samples.iter().map(|(direction, _)| direction[1]).sum();
    // How much of a sun arrives from an angle, by its cosine. The whole sky adds
    // up to 1.
    let share = |light: f32| {
        // The microfacet that reflects it is halfway.
        let spread = (1.0 + light) * 0.5 * (alpha * alpha - 1.0) + 1.0;
        light / (spread * spread)
    };
    const STEPS: usize = 1 << 14;
    let whole: f32 = (0..STEPS)
        .map(|step| share((step as f32 + 0.5) / STEPS as f32))
        .sum();
    let scale = STEPS as f32 / (TAU * whole);
    let pixels = fill_rows(
        width,
        height,
        count + suns.len(),
        |row, output: &mut [u32]| {
            let (up, out) = latitude(row as f32 + 0.5, height).sin_cos();
            let taken: Vec<_> = samples
                .iter()
                .map(|&([x, y, z], level)| {
                    // Turn the pole towards this row, at longitude 0.
                    let [u, v] = direction_uv([x * up + y * out, y * up - x * out, z]);
                    (level, u - 0.5, v, y / total)
                })
                .collect();
            for (column, output) in output.iter_mut().enumerate() {
                let around = (column as f32 + 0.5) / width as f32;
                let mut sum = [0.0; 3];
                for &(level, u, v, weight) in &taken {
                    let color = level.sample(around + u, v);
                    for (sum, value) in sum.iter_mut().zip(color) {
                        *sum += value * weight;
                    }
                }
                let (z, x) = ((around - 0.5) * TAU).sin_cos();
                for Sun { direction, light } in suns {
                    let facing = (x * direction[0] + z * direction[2]) * out + up * direction[1];
                    if facing > 0.0 {
                        let share = share(facing) * scale;
                        for (sum, value) in sum.iter_mut().zip(light) {
                            *sum += value * share;
                        }
                    }
                }
                *output = pack(sum);
            }
        },
    );
    Level {
        width,
        height,
        pixels,
    }
}

impl Floats {
    fn sample(&self, u: f32, v: f32) -> [f32; 3] {
        let x = u.rem_euclid(1.0) * self.width as f32 + self.width as f32 - 0.5;
        let y = (v * self.height as f32 - 0.5).clamp(0.0, (self.height - 1) as f32);
        let (left, top) = (x as usize, y as usize);
        let (across, down) = (x - left as f32, y - top as f32);
        let bottom = (top + 1).min(self.height - 1) * self.width;
        let top = top * self.width;
        let (left, right) = (left % self.width, (left + 1) % self.width);
        let corners = [
            self.pixels[top + left],
            self.pixels[top + right],
            self.pixels[bottom + left],
            self.pixels[bottom + right],
        ];
        std::array::from_fn(|channel| {
            let [a, b, c, d] = corners.map(|corner| corner[channel]);
            let (upper, lower) = (a + (b - a) * across, c + (d - c) * across);
            upper + (lower - upper) * down
        })
    }
}

/// The mean of the sky over each hemisphere, weighted by the cosine: what a
/// white diffuse surface that faces a direction sends back. `source` is four
/// times as wide as the result.
fn diffuse(source: &Floats) -> Level {
    let (width, height) = (source.width / 4, source.height / 4);
    let pixels = fill_rows(
        width,
        height,
        source.pixels.len(),
        |row, output: &mut [u32]| {
            let (up, out) = latitude(row as f32 + 0.5, height).sin_cos();
            let mut weights = Vec::with_capacity(source.pixels.len());
            for y in 0..source.height {
                let (sine, cosine) = latitude(y as f32 + 0.5, source.height).sin_cos();
                for x in 0..source.width {
                    // How far around it is from the first column of the result.
                    let around = (x as f32 + 0.5 - 2.0) / source.width as f32 * TAU;
                    let facing = sine * up + cosine * out * around.cos();
                    weights.push(facing.max(0.0) * cosine);
                }
            }
            let total: f32 = weights.iter().sum();
            for (column, output) in output.iter_mut().enumerate() {
                let mut sum = [0.0; 3];
                let shift = column * 4;
                for (colors, weights) in source
                    .pixels
                    .chunks_exact(source.width)
                    .zip(weights.chunks_exact(source.width))
                {
                    let (before, after) = colors.split_at(shift);
                    for (color, weight) in after.iter().chain(before).zip(weights) {
                        for (sum, value) in sum.iter_mut().zip(color) {
                            *sum += value * weight;
                        }
                    }
                }
                *output = pack(sum.map(|value| value / total));
            }
        },
    );
    Level {
        width,
        height,
        pixels,
    }
}

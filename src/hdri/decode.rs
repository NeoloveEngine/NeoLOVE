//! Reads Radiance (`.hdr`, `.pic`) and OpenEXR (`.exr`) files.
use super::{HdrImage, MAX_PIXELS, MAX_WIDTH, pack};

/// Neither side of a file may be longer.
const MAX_SIDE: usize = 32_768;
/// A 16K panorama. Nothing larger is of use, and a few bytes can claim it.
const MAX_FILE_PIXELS: usize = 16_384 * 8_192;
const MAX_HEADER: usize = 64 * 1024;

const EXR: &[u8] = b"\x76\x2f\x31\x01";

pub(crate) fn is_hdr(bytes: &[u8]) -> bool {
    bytes.starts_with(b"#?") || bytes.starts_with(EXR)
}

pub(crate) fn decode(bytes: &[u8]) -> Result<HdrImage, String> {
    if bytes.starts_with(EXR) {
        openexr(bytes)
    } else {
        radiance(bytes)
    }
}

fn check_size(width: usize, height: usize) -> Result<(), String> {
    if width == 0 || height == 0 {
        return Err("the image is empty".into());
    }
    if width > MAX_SIDE || height > MAX_SIDE || width * height > MAX_FILE_PIXELS {
        return Err(format!(
            "{width}x{height} pixels is too large; the most is 16384x8192"
        ));
    }
    Ok(())
}

fn too_large(width: usize, height: usize) -> bool {
    width > MAX_WIDTH || width * height > MAX_PIXELS
}

/// Takes rows from top to bottom, and halves images that are too large.
struct Rows {
    width: usize,
    pixels: Vec<u32>,
    /// The sum of the rows that make one row of a halved image.
    halved: Option<(Vec<[f32; 3]>, bool)>,
}

impl Rows {
    fn new(width: usize, height: usize) -> Result<Self, String> {
        let halve = too_large(width, height) && height > 1;
        let (columns, rows) = if halve {
            (width / 2, height / 2)
        } else {
            (width, height)
        };
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(columns * rows)
            .map_err(|_| format!("not enough memory for {width}x{height} pixels"))?;
        Ok(Self {
            width: columns,
            pixels,
            halved: halve.then(|| (vec![[0.0; 3]; columns], false)),
        })
    }

    fn push(&mut self, row: impl Iterator<Item = [f32; 3]>) {
        let Some((sum, second)) = &mut self.halved else {
            self.pixels.extend(row.map(pack));
            return;
        };
        for (column, color) in row.enumerate() {
            if let Some(sum) = sum.get_mut(column / 2) {
                for (sum, value) in sum.iter_mut().zip(color) {
                    *sum += value * 0.25;
                }
            }
        }
        if *second {
            self.pixels.extend(sum.iter().map(|&color| pack(color)));
            sum.fill([0.0; 3]);
        }
        *second = !*second;
    }

    fn finish(self) -> HdrImage {
        HdrImage::new(self.width, self.pixels.len() / self.width, self.pixels)
    }
}

const TRUNCATED: &str = "the file ends too early";

fn radiance(bytes: &[u8]) -> Result<HdrImage, String> {
    let mut rest = bytes;
    let mut line = || -> Result<&str, String> {
        let limit = rest.len().min(MAX_HEADER);
        let end = rest[..limit]
            .iter()
            .position(|&byte| byte == b'\n')
            .ok_or("the header has no end")?;
        let line = &rest[..end];
        rest = &rest[end + 1..];
        std::str::from_utf8(line)
            .map(str::trim_end)
            .map_err(|_| "the header isn't text".to_string())
    };
    if !line()?.starts_with("#?") {
        return Err("not a Radiance file".into());
    }
    let mut xyz = false;
    for number in 0.. {
        let text = line()?;
        if text.is_empty() {
            break;
        }
        if number > 1000 {
            return Err("the header has no end".into());
        }
        if let Some(format) = text.strip_prefix("FORMAT=") {
            xyz = match format.trim() {
                "32-bit_rle_rgbe" => false,
                "32-bit_rle_xyze" => true,
                other => return Err(format!("unknown pixel format \"{other}\"")),
            };
        }
    }
    let resolution = line()?;
    let parts: Vec<&str> = resolution.split_ascii_whitespace().collect();
    let unusable = || {
        format!(
            "unusable size \"{}\"",
            resolution.chars().take(60).collect::<String>()
        )
    };
    let [vertical, height, horizontal, width] = parts[..] else {
        return Err(unusable());
    };
    let (bottom_up, mirrored) = match (vertical, horizontal) {
        ("-Y", "+X") => (false, false),
        ("+Y", "+X") => (true, false),
        ("-Y", "-X") => (false, true),
        ("+Y", "-X") => (true, true),
        ("+X" | "-X", "+Y" | "-Y") => {
            return Err("the image is stored in columns; save it again in rows".into());
        }
        _ => return Err(unusable()),
    };
    let width: usize = width.parse().map_err(|_| unusable())?;
    let height: usize = height.parse().map_err(|_| unusable())?;
    check_size(width, height)?;
    // The shortest row there can be repeats one pixel.
    if rest.len() < height * 4 {
        return Err(TRUNCATED.into());
    }

    let scales: [f32; 256] = std::array::from_fn(|exponent| {
        if exponent == 0 {
            0.0
        } else {
            (exponent as f32 - 136.0).exp2()
        }
    });
    let mut scanline = vec![[0u8; 4]; width];
    let mut rows = Rows::new(width, height)?;
    for _ in 0..height {
        read_scanline(&mut rest, &mut scanline)?;
        if mirrored {
            scanline.reverse();
        }
        rows.push(scanline.iter().map(|&[red, green, blue, exponent]| {
            let scale = scales[exponent as usize];
            let color = [red, green, blue].map(|value| f32::from(value) * scale);
            if xyz { xyz_to_rgb(color) } else { color }
        }));
    }
    if bottom_up {
        let mut pixels = Vec::with_capacity(rows.pixels.len());
        for row in rows.pixels.rchunks_exact(rows.width) {
            pixels.extend_from_slice(row);
        }
        rows.pixels = pixels;
    }
    Ok(rows.finish())
}

fn xyz_to_rgb([x, y, z]: [f32; 3]) -> [f32; 3] {
    [
        3.240_454_2 * x - 1.537_138_5 * y - 0.498_531_4 * z,
        -0.969_266 * x + 1.876_010_8 * y + 0.041_556 * z,
        0.055_643_4 * x - 0.204_025_9 * y + 1.057_225_2 * z,
    ]
}

fn take<'a>(rest: &mut &'a [u8], count: usize) -> Result<&'a [u8], String> {
    if rest.len() < count {
        return Err(TRUNCATED.into());
    }
    let (taken, after) = rest.split_at(count);
    *rest = after;
    Ok(taken)
}

fn read_scanline(rest: &mut &[u8], row: &mut [[u8; 4]]) -> Result<(), String> {
    if (8..0x8000).contains(&row.len())
        && let [2, 2, high, low, ..] = **rest
        && high < 128
    {
        if usize::from(high) << 8 | usize::from(low) != row.len() {
            return Err("a row has the wrong length".into());
        }
        *rest = &rest[4..];
        return read_channels(rest, row);
    }
    // Plain pixels, where 1, 1, 1 stands for more of the last one.
    let mut column = 0;
    let mut shift = 0;
    while column < row.len() {
        let pixel = take(rest, 4)?;
        if pixel[..3] == [1, 1, 1] {
            let count = usize::from(pixel[3])
                .checked_shl(shift)
                .unwrap_or(usize::MAX);
            if column == 0 || count > row.len() - column {
                return Err("a repeated pixel doesn't fit its row".into());
            }
            let last = row[column - 1];
            row[column..column + count].fill(last);
            column += count;
            shift = (shift + 8).min(24);
        } else {
            row[column] = [pixel[0], pixel[1], pixel[2], pixel[3]];
            column += 1;
            shift = 0;
        }
    }
    Ok(())
}

/// A row with all of its red first, then green, blue and the exponents.
fn read_channels(rest: &mut &[u8], row: &mut [[u8; 4]]) -> Result<(), String> {
    for channel in 0..4 {
        let mut column = 0;
        while column < row.len() {
            let count = usize::from(take(rest, 1)?[0]);
            let run = count > 128;
            let count = if run { count - 128 } else { count };
            if count == 0 || count > row.len() - column {
                return Err("a run doesn't fit its row".into());
            }
            let pixels = &mut row[column..column + count];
            if run {
                let value = take(rest, 1)?[0];
                pixels.iter_mut().for_each(|pixel| pixel[channel] = value);
            } else {
                for (pixel, value) in pixels.iter_mut().zip(take(rest, count)?) {
                    pixel[channel] = *value;
                }
            }
            column += count;
        }
    }
    Ok(())
}

#[cfg(not(feature = "exr"))]
fn openexr(_: &[u8]) -> Result<HdrImage, String> {
    Err("this build can't read OpenEXR images".into())
}

#[cfg(feature = "exr")]
fn openexr(bytes: &[u8]) -> Result<HdrImage, String> {
    use exr::prelude::*;
    use std::io::Cursor;

    let headers = exr::meta::MetaData::read_from_buffered(Cursor::new(bytes), true)
        .map_err(|error| error.to_string())?
        .headers;
    for header in &headers {
        check_size(header.layer_size.0, header.layer_size.1)?;
        // Even a plain colour takes a few bytes for every block of rows.
        if bytes.len() < header.layer_size.0 * header.layer_size.1 / 4096 {
            return Err(TRUNCATED.into());
        }
    }
    let image = read()
        .no_deep_data()
        .largest_resolution_level()
        .rgba_channels(
            |size, _| (size.0, vec![0u32; size.0 * size.1]),
            |(width, pixels): &mut (usize, Vec<u32>),
             at,
             (red, green, blue, _): (f32, f32, f32, f32)| {
                if let Some(pixel) = pixels.get_mut(at.1 * *width + at.0) {
                    *pixel = pack([red, green, blue]);
                }
            },
        )
        .first_valid_layer()
        .all_attributes()
        .non_parallel()
        .from_buffered(Cursor::new(bytes))
        .map_err(|error| match error {
            Error::NotSupported(what) => {
                format!("this kind of OpenEXR image isn't supported: {what}")
            }
            other => other.to_string(),
        })?;
    let (width, pixels) = image.layer_data.channel_data.pixels;
    let height = pixels.len() / width.max(1);
    if !too_large(width, height) {
        return Ok(HdrImage::new(width, height, pixels));
    }
    let mut rows = Rows::new(width, height)?;
    for row in pixels.chunks_exact(width) {
        rows.push(row.iter().map(|&pixel| super::unpack(pixel)));
    }
    Ok(rows.finish())
}

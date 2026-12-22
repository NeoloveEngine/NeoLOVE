//! CPU-side texture preparation for high-quality sprite scaling.
//!
//! Two problems make scaled sprites look bad on the GPU:
//!
//! * **Halos.** Fully transparent texels usually store black (or white) RGB.
//!   Bilinear filtering blends that color into the visible edge, leaving a
//!   dark fringe around every sprite. [`bleed_transparent_edges`] copies the
//!   nearest visible color into those texels; their alpha stays zero, so the
//!   image looks identical when sampled with nearest filtering.
//! * **Jagged or shimmering downscaling.** Without mipmaps, a sprite drawn at
//!   half size or smaller skips source texels entirely. [`build_mip_chain`]
//!   builds alpha-weighted box-filtered levels that the GPU's trilinear
//!   sampler blends between.

use image::RgbaImage;

/// Passes of edge dilation per level. Bilinear filtering only reaches one
/// texel past a visible edge, and each mip level is re-bled, so two passes
/// cover trilinear sampling without walking the whole image.
const BLEED_PASSES: usize = 2;

/// Returns the full mip chain, level 0 first, ending at 1x1. Every level has
/// its transparent edges bled.
pub(crate) fn build_mip_chain(source: &RgbaImage) -> Vec<RgbaImage> {
    let mut base = source.clone();
    bleed_transparent_edges(&mut base);
    let mut levels = vec![base];
    loop {
        let previous = levels.last().expect("mip chain starts with level 0");
        if previous.width() <= 1 && previous.height() <= 1 {
            break;
        }
        let mut next = downsample_half(previous);
        bleed_transparent_edges(&mut next);
        levels.push(next);
    }
    levels
}

/// Halves an image with a 2x2 alpha-weighted box filter. Odd edges fold the
/// last row or column into the final texel so no source texel is skipped.
fn downsample_half(source: &RgbaImage) -> RgbaImage {
    let (src_w, src_h) = source.dimensions();
    let width = (src_w / 2).max(1);
    let height = (src_h / 2).max(1);
    let raw = source.as_raw();
    let mut out = RgbaImage::new(width, height);
    let span = |dest: u32, dest_len: u32, src_len: u32| {
        let start = dest * 2;
        let end = if dest + 1 == dest_len { src_len } else { (start + 2).min(src_len) };
        start.min(src_len - 1)..end.max(start.min(src_len - 1) + 1)
    };
    for y in 0..height {
        let ys = span(y, height, src_h);
        for x in 0..width {
            let xs = span(x, width, src_w);
            let mut premultiplied = [0u32; 3];
            let mut alpha = 0u32;
            let mut count = 0u32;
            for sy in ys.clone() {
                for sx in xs.clone() {
                    let index = (sy as usize * src_w as usize + sx as usize) * 4;
                    let a = raw[index + 3] as u32;
                    premultiplied[0] += raw[index] as u32 * a;
                    premultiplied[1] += raw[index + 1] as u32 * a;
                    premultiplied[2] += raw[index + 2] as u32 * a;
                    alpha += a;
                    count += 1;
                }
            }
            let pixel = if alpha == 0 {
                [0, 0, 0, 0]
            } else {
                [
                    ((premultiplied[0] + alpha / 2) / alpha) as u8,
                    ((premultiplied[1] + alpha / 2) / alpha) as u8,
                    ((premultiplied[2] + alpha / 2) / alpha) as u8,
                    ((alpha + count / 2) / count) as u8,
                ]
            };
            out.put_pixel(x, y, image::Rgba(pixel));
        }
    }
    out
}

/// Gives fully transparent texels next to visible ones the average color of
/// their visible neighbours, leaving alpha untouched.
pub(crate) fn bleed_transparent_edges(image: &mut RgbaImage) {
    let (width, height) = image.dimensions();
    let (width, height) = (width as usize, height as usize);
    if width == 0 || height == 0 {
        return;
    }
    let raw: &mut [u8] = image;
    // `true` where the texel's color is meaningful (visible, or filled by an
    // earlier pass).
    let mut known: Vec<bool> = raw.chunks_exact(4).map(|pixel| pixel[3] > 0).collect();
    if known.iter().all(|&k| k) || !known.iter().any(|&k| k) {
        return;
    }
    let mut filled = Vec::new();
    for _ in 0..BLEED_PASSES {
        filled.clear();
        for y in 0..height {
            for x in 0..width {
                let index = y * width + x;
                if known[index] {
                    continue;
                }
                let mut sum = [0u32; 3];
                let mut count = 0u32;
                for ny in y.saturating_sub(1)..=(y + 1).min(height - 1) {
                    for nx in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                        let neighbour = ny * width + nx;
                        if known[neighbour] {
                            let at = neighbour * 4;
                            sum[0] += raw[at] as u32;
                            sum[1] += raw[at + 1] as u32;
                            sum[2] += raw[at + 2] as u32;
                            count += 1;
                        }
                    }
                }
                if count > 0 {
                    filled.push((
                        index,
                        [
                            (sum[0] / count) as u8,
                            (sum[1] / count) as u8,
                            (sum[2] / count) as u8,
                        ],
                    ));
                }
            }
        }
        if filled.is_empty() {
            break;
        }
        for &(index, [r, g, b]) in &filled {
            let at = index * 4;
            raw[at] = r;
            raw[at + 1] = g;
            raw[at + 2] = b;
            known[index] = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mip_chain_ends_at_one_pixel() {
        let image = RgbaImage::from_pixel(13, 6, image::Rgba([10, 20, 30, 255]));
        let levels = build_mip_chain(&image);
        let sizes: Vec<_> = levels.iter().map(|level| level.dimensions()).collect();
        assert_eq!(sizes, vec![(13, 6), (6, 3), (3, 1), (1, 1)]);
        assert!(levels.iter().all(|level| level.get_pixel(0, 0).0 == [10, 20, 30, 255]));
    }

    #[test]
    fn downsampling_ignores_color_of_transparent_texels() {
        let mut image = RgbaImage::from_pixel(2, 2, image::Rgba([0, 0, 0, 0]));
        image.put_pixel(0, 0, image::Rgba([255, 255, 255, 255]));
        let half = downsample_half(&image);
        // White, a quarter covered: no gray from the black transparent texels.
        assert_eq!(half.get_pixel(0, 0).0, [255, 255, 255, 64]);
    }

    #[test]
    fn bleeding_colors_edges_but_keeps_alpha() {
        let mut image = RgbaImage::from_pixel(4, 1, image::Rgba([0, 0, 0, 0]));
        image.put_pixel(0, 0, image::Rgba([200, 100, 50, 255]));
        bleed_transparent_edges(&mut image);
        assert_eq!(image.get_pixel(1, 0).0, [200, 100, 50, 0]);
        assert_eq!(image.get_pixel(2, 0).0, [200, 100, 50, 0]);
        // Beyond the bleed radius the texel is untouched.
        assert_eq!(image.get_pixel(3, 0).0, [0, 0, 0, 0]);
    }
}

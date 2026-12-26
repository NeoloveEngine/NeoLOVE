//! Rows of pixels, for the software renderer. Shapes find where each row starts
//! and ends and blend it in one go, instead of testing every pixel around them.

use super::*;

/// `value / 255`, exact for the sums that blending makes: at most 255 * 255 + 127.
#[inline(always)]
fn divide(value: u16) -> u8 {
    ((value + 1 + (value >> 8)) >> 8) as u8
}

/// Blend one color over a row. Gives the same bytes as [`blend`] on each pixel.
pub(super) fn blend_color(pixels: &mut [[u8; 4]], color: Color) {
    let source = match color.a {
        0 => return,
        255 => return pixels.fill([color.r, color.g, color.b, 255]),
        alpha => [color.r, color.g, color.b, 255].map(|c| u16::from(c) * u16::from(alpha) + 127),
    };
    if cfg!(all(target_arch = "wasm32", not(target_feature = "simd128"))) {
        blend_pairs(pixels, source, 255 - color.a);
    } else {
        blend_blocks(pixels, source, 255 - color.a);
    }
}

/// Four pixels at a time.
fn blend_blocks(pixels: &mut [[u8; 4]], source: [u16; 4], inverse: u8) {
    let source: [u16; 16] = std::array::from_fn(|index| source[index % 4]);
    let inverse = u16::from(inverse);
    let (blocks, rest) = pixels.as_flattened_mut().as_chunks_mut::<16>();
    for block in blocks {
        blend_block(block, &source, inverse);
    }
    for (byte, source) in rest.iter_mut().zip(source) {
        *byte = divide(u16::from(*byte) * inverse + source);
    }
}

/// Compiles to vector instructions, but only as a function of its own: inlined,
/// the compiler handles one byte at a time, which takes four times as long.
#[inline(never)]
fn blend_block(block: &mut [u8; 16], source: &[u16; 16], inverse: u16) {
    for (byte, source) in block.iter_mut().zip(source) {
        *byte = divide(u16::from(*byte) * inverse + source);
    }
}

/// Two pixels at a time in ordinary registers.
fn blend_pairs(pixels: &mut [[u8; 4]], source: [u16; 4], inverse: u8) {
    const EVEN_BYTES: u64 = 0x00ff_00ff_00ff_00ff;
    let [red, green, blue, alpha] = source.map(u64::from);
    let red_blue = (red | blue << 16) * 0x1_0000_0001;
    let green_alpha = (green | alpha << 16) * 0x1_0000_0001;
    // `divide` in all four lanes. The result is in the high byte of each.
    let divide = |lanes: u64| lanes + 0x0001_0001_0001_0001 + ((lanes >> 8) & EVEN_BYTES);
    let mix = |two: u64| {
        let even = divide((two & EVEN_BYTES) * u64::from(inverse) + red_blue);
        let odd = divide(((two >> 8) & EVEN_BYTES) * u64::from(inverse) + green_alpha);
        ((even >> 8) & EVEN_BYTES) | (odd & !EVEN_BYTES)
    };
    let (pairs, last) = pixels.as_flattened_mut().as_chunks_mut::<8>();
    for pair in pairs {
        *pair = mix(u64::from_le_bytes(*pair)).to_le_bytes();
    }
    if let Some(pixel) = last.first_chunk_mut::<4>() {
        *pixel = (mix(u64::from(u32::from_le_bytes(*pixel))) as u32).to_le_bytes();
    }
}

/// Blend a row of tinted pixels over another, with the same bytes as [`modulate`]
/// and [`blend`].
pub(super) fn blend_pixels(pixels: &mut [[u8; 4]], source: &[[u8; 4]], tint: Color) {
    let color = |[r, g, b, a]: [u8; 4]| Color::rgba(r, g, b, a);
    if tint == Color::WHITE {
        for (pixel, source) in pixels.iter_mut().zip(source) {
            blend(pixel, color(*source));
        }
        return;
    }
    let tint = [tint.r, tint.g, tint.b, tint.a].map(u16::from);
    for (pixel, source) in pixels.iter_mut().zip(source) {
        let tinted = std::array::from_fn(|c| divide(u16::from(source[c]) * tint[c]));
        blend(pixel, color(tinted));
    }
}

/// Divide each color by its alpha, rounding like the browser's `Uint8ClampedArray`.
#[cfg(any(test, target_os = "emscripten"))]
pub(super) fn unpremultiply(pixels: &mut [[u8; 4]]) {
    use std::sync::OnceLock;
    static TABLE: OnceLock<Vec<[u8; 256]>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        (0..=255u8)
            .map(|alpha| {
                let scale = 255.0 / f64::from(alpha);
                std::array::from_fn(|color| (color as f64 * scale).round_ties_even() as u8)
            })
            .collect()
    });
    for pixel in pixels {
        let [red, green, blue, alpha] = *pixel;
        if !matches!(alpha, 0 | 255) {
            let row = &table[usize::from(alpha)];
            *pixel = [
                row[usize::from(red)],
                row[usize::from(green)],
                row[usize::from(blue)],
                alpha,
            ];
        }
    }
}

/// Where `inside` turns true in `start..end`, given that it stays true from there
/// on. Gives `end` if it never does. `guess` only saves time.
pub(super) fn first_inside(start: i32, end: i32, guess: f32, inside: impl Fn(i32) -> bool) -> i32 {
    if start >= end {
        return end;
    }
    // Rounding puts a good guess at most one pixel off.
    let near = (guess as i32).clamp(start, end);
    let (mut low, mut high) = (start, end);
    for x in [near, near.saturating_sub(1), near.saturating_add(1)] {
        if (low..high).contains(&x) {
            if inside(x) {
                high = x;
            } else {
                low = x + 1;
            }
        }
    }
    while low < high {
        let middle = low + (high - low) / 2;
        if inside(middle) {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    low
}

/// The part of `start..end` where `inside` is true, given that it is one piece and
/// contains `center` unless it is empty. `reach` is a guess of its half width.
pub(super) fn span_around(
    start: i32,
    end: i32,
    center: f32,
    reach: f32,
    inside: impl Fn(i32) -> bool,
) -> (i32, i32) {
    // Pixel centers right of this one move away from the center of the shape.
    let middle = first_inside(start, end, center, |x| x as f32 + 0.5 - center >= 0.0);
    let left = first_inside(start, middle, center - reach, &inside);
    let right = first_inside(middle, end, center + reach, |x| !inside(x));
    (left, right)
}

/// The most antialiasing samples along one side of a pixel.
pub(super) const MAX_SAMPLES: usize = 6;

/// `(x + 0.5) / count` for each antialiasing sample along one side of a pixel.
pub(super) fn sample_offsets(count: usize) -> [f32; MAX_SAMPLES] {
    std::array::from_fn(|index| (index as f32 + 0.5) / count as f32)
}

/// How many of the `samples` by `samples` points in a pixel pass a test of a value
/// for their column and one for their row.
#[inline(always)]
pub(super) fn count_samples<C: Copy, R: Copy>(
    samples: usize,
    columns: &[C; MAX_SAMPLES],
    rows: &[R; MAX_SAMPLES],
    inside: impl Fn(C, R) -> bool,
) -> u32 {
    // Fixed counts let the compiler unroll the loops.
    #[inline(always)]
    fn count<const N: usize, C: Copy, R: Copy>(
        columns: &[C; MAX_SAMPLES],
        rows: &[R; MAX_SAMPLES],
        inside: impl Fn(C, R) -> bool,
    ) -> u32 {
        let mut covered = 0;
        for row in &rows[..N] {
            for column in &columns[..N] {
                covered += u32::from(inside(*column, *row));
            }
        }
        covered
    }
    match samples {
        2 => count::<2, _, _>(columns, rows, inside),
        4 => count::<4, _, _>(columns, rows, inside),
        6 => count::<6, _, _>(columns, rows, inside),
        _ => count::<1, _, _>(columns, rows, inside),
    }
}

impl SoftwareRenderer {
    /// The pixels from `left` to `right` in a row that is on the screen.
    #[inline]
    pub(super) fn row(&mut self, y: i32, left: i32, right: i32) -> &mut [[u8; 4]] {
        let start = y as usize * self.width as usize;
        let (pixels, _) = self.pixels.as_chunks_mut::<4>();
        &mut pixels[start + left as usize..start + right.max(left) as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_blend_like_single_pixels() {
        for alpha in 0..=255u8 {
            for (length, seed) in [(0, 1), (1, 3), (2, 5), (7, 11), (256, 1)] {
                let color = Color::rgba(alpha.wrapping_mul(31), 255, alpha ^ 0x5a, alpha);
                let mut row: Vec<[u8; 4]> = (0..length)
                    .map(|x| [x as u8, (x * seed) as u8, 255 - x as u8, (x * 7) as u8])
                    .collect();
                let mut expected = row.clone();
                for pixel in &mut expected {
                    blend(pixel, color);
                }
                let source =
                    [color.r, color.g, color.b, 255].map(|c| u16::from(c) * u16::from(alpha) + 127);
                let mut pairs = row.clone();
                blend_pairs(&mut pairs, source, 255 - alpha);
                assert_eq!(pairs, expected, "alpha {alpha}");
                blend_color(&mut row, color);
                assert_eq!(row, expected, "alpha {alpha}");
            }
        }
    }

    #[test]
    fn rows_of_pixels_blend_like_single_pixels() {
        let image: Vec<[u8; 4]> = (0..=255u8)
            .flat_map(|alpha| [[alpha, 255, 7, alpha], [200, alpha, 90, 255 - alpha]])
            .collect();
        for tint in [
            Color::WHITE,
            Color::rgba(255, 128, 3, 201),
            Color::rgba(9, 0, 255, 0),
        ] {
            let mut row: Vec<[u8; 4]> = (0..512)
                .map(|x| [x as u8, 40, 255, (x / 2) as u8])
                .collect();
            let mut expected = row.clone();
            for (pixel, &[r, g, b, a]) in expected.iter_mut().zip(&image) {
                blend(pixel, modulate(Color::rgba(r, g, b, a), tint));
            }
            blend_pixels(&mut row, &image, tint);
            assert_eq!(row, expected, "{tint:?}");
        }
    }

    #[test]
    fn colors_are_divided_by_their_alpha() {
        let mut row = [[0, 0, 0, 0], [9, 8, 7, 255], [100, 3, 1, 200], [2, 1, 0, 3]];
        unpremultiply(&mut row);
        assert_eq!(
            row,
            [
                [0, 0, 0, 0],
                [9, 8, 7, 255],
                [127, 4, 1, 200],
                [170, 85, 0, 3]
            ]
        );
    }

    #[test]
    fn searches_find_edges_whatever_the_guess() {
        for guess in [
            f32::NAN,
            f32::NEG_INFINITY,
            -3.0,
            0.0,
            6.2,
            9.0,
            40.0,
            f32::INFINITY,
        ] {
            for edge in 0..=12 {
                assert_eq!(first_inside(0, 12, guess, |x| x >= edge), edge);
            }
            assert_eq!(first_inside(5, 5, guess, |_| true), 5);
            assert_eq!(
                span_around(0, 20, 9.0, guess, |x| (6..12).contains(&x)),
                (6, 12)
            );
        }
        assert_eq!(span_around(0, 20, 30.0, 4.0, |_| false).1, 20);
    }
}

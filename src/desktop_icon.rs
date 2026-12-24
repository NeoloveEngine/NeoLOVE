use image::{DynamicImage, RgbaImage, imageops::FilterType};

pub(crate) const LOGO_PNG: &[u8] = include_bytes!("../logo.png");
const WINDOWS_ICON: &[u8] = include_bytes!("editor/assets/neolove.ico");

pub(crate) fn fit_square(image: &DynamicImage, size: u32) -> RgbaImage {
    let resized = image.resize(size, size, FilterType::Lanczos3).into_rgba8();
    let mut square = RgbaImage::new(size, size);
    let x = (size - resized.width()) / 2;
    let y = (size - resized.height()) / 2;
    image::imageops::replace(&mut square, &resized, i64::from(x), i64::from(y));
    square
}

/// `image` as a PNG file for the Dock, or NeoLOVE's icon if that fails.
#[cfg(target_os = "macos")]
pub(crate) fn png(image: &DynamicImage) -> Vec<u8> {
    let mut png = Vec::new();
    let square = DynamicImage::ImageRgba8(fit_square(image, 512));
    match square.write_to(&mut std::io::Cursor::new(&mut png), image::ImageOutputFormat::Png) {
        Ok(()) => png,
        Err(_) => LOGO_PNG.to_vec(),
    }
}

pub(crate) fn with_window_icons(
    builder: winit::window::WindowBuilder,
    image: &DynamicImage,
) -> winit::window::WindowBuilder {
    let make_icon =
        |size| winit::window::Icon::from_rgba(fit_square(image, size).into_raw(), size, size).ok();
    #[cfg(target_os = "windows")]
    let builder = {
        use winit::platform::windows::WindowBuilderExtWindows;
        builder.with_taskbar_icon(make_icon(64))
    };
    builder.with_window_icon(make_icon(if cfg!(target_os = "windows") {
        32
    } else {
        128
    }))
}

/// The linker copies the embedded ICO's fixed-size, uncompressed frames into
/// RT_ICON resources. Replace each frame in place to preserve the PE resource
/// offsets and allow cross-exports without a platform resource editor.
pub(crate) fn set_windows_executable_icon(
    executable: &mut [u8],
    icon: &DynamicImage,
) -> Result<(), String> {
    let number =
        |bytes: &[u8]| bytes.iter().rev().fold(0, |number, byte| number << 8 | usize::from(*byte));
    let count = number(&WINDOWS_ICON[4..6]);
    for entry in WINDOWS_ICON[6..6 + count * 16].chunks_exact(16) {
        let size = u32::from(entry[0]);
        let length = number(&entry[8..12]);
        let offset = number(&entry[12..16]);
        let frame = &WINDOWS_ICON[offset..offset + length];
        let header = &frame[..40];
        let position = executable
            .windows(header.len())
            .enumerate()
            .find(|(index, bytes)| {
                *bytes == header && executable.get(*index..*index + length) == Some(frame)
            })
            .map(|(index, _)| index)
            .ok_or_else(|| {
                format!("Windows launcher is missing its {size}×{size} icon resource")
            })?;

        let pixels = fit_square(icon, size);
        let size = size as usize;
        let mask_stride = size.div_ceil(32) * 4;
        let data = &mut executable[position + header.len()..position + length];
        let (bitmap, mask) = data.split_at_mut(size * size * 4);
        mask.fill(0);
        for (x, y, pixel) in pixels.enumerate_pixels() {
            let x = x as usize;
            let row = size - 1 - y as usize;
            let at = (row * size + x) * 4;
            let [r, g, b, a] = pixel.0;
            bitmap[at..at + 4].copy_from_slice(&[b, g, r, a]);
            if a == 0 {
                mask[row * mask_stride + x / 8] |= 0x80 >> (x % 8);
            }
        }
    }
    Ok(())
}

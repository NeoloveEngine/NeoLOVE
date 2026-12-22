//! Bundled language logos shown in the Hub.
//!
//! The marks ship as small PNGs and are drawn through [`Painter::draw_image`],
//! which samples with nearest-neighbour. Icons are therefore resized once per
//! requested pixel size and cached, so a 64px mark never gets point-sampled
//! down to an 18px row.
use std::collections::HashMap;

use image::RgbaImage;

use super::ui::{Painter, Rect};
use crate::ProjectLanguage;

const LUAU_LOGO: &[u8] = include_bytes!("assets/luau-logo.png");
const PYTHON_LOGO: &[u8] = include_bytes!("assets/python-logo.png");
const CSHARP_LOGO: &[u8] = include_bytes!("assets/csharp-logo.png");
const JAVASCRIPT_LOGO: &[u8] = include_bytes!("assets/javascript-logo.png");
const TYPESCRIPT_LOGO: &[u8] = include_bytes!("assets/typescript-logo.png");
/// Rasterised in white: the official mark is single-colour, so it is tinted
/// with the theme's text colour to stay visible on light and dark themes.
const RUST_LOGO: &[u8] = include_bytes!("assets/rust-logo.png");
const C_LOGO: &[u8] = include_bytes!("assets/c-logo.png");
const CPP_LOGO: &[u8] = include_bytes!("assets/cpp-logo.png");

fn source_bytes(language: ProjectLanguage) -> &'static [u8] {
    match language {
        ProjectLanguage::Luau => LUAU_LOGO,
        ProjectLanguage::Python => PYTHON_LOGO,
        ProjectLanguage::CSharp => CSHARP_LOGO,
        ProjectLanguage::JavaScript => JAVASCRIPT_LOGO,
        ProjectLanguage::TypeScript => TYPESCRIPT_LOGO,
        ProjectLanguage::Rust => RUST_LOGO,
        ProjectLanguage::C => C_LOGO,
        ProjectLanguage::Cpp => CPP_LOGO,
    }
}

/// Resize in premultiplied alpha so the transparent border of a logo does not
/// bleed dark fringes into its edges at icon sizes.
fn resize_premultiplied(source: &RgbaImage, w: u32, h: u32) -> RgbaImage {
    let mut premultiplied = source.clone();
    for pixel in premultiplied.pixels_mut() {
        let a = pixel.0[3] as u32;
        for channel in 0..3 {
            pixel.0[channel] = (pixel.0[channel] as u32 * a / 255) as u8;
        }
    }
    let mut resized = image::imageops::resize(
        &premultiplied,
        w.max(1),
        h.max(1),
        image::imageops::FilterType::Triangle,
    );
    for pixel in resized.pixels_mut() {
        let a = pixel.0[3] as u32;
        if a == 0 {
            continue;
        }
        for channel in 0..3 {
            pixel.0[channel] = ((pixel.0[channel] as u32 * 255 / a).min(255)) as u8;
        }
    }
    resized
}

/// Decoded and size-cached language marks. One instance lives on the Hub.
#[derive(Default)]
pub(crate) struct LanguageIcons {
    sources: HashMap<&'static str, RgbaImage>,
    scaled: HashMap<(&'static str, u32, u32), RgbaImage>,
}

impl LanguageIcons {
    /// Draw `language`'s logo centred in `rect`, preserving its aspect ratio.
    /// Single-colour marks (Rust) are drawn in `ink`, the surrounding text
    /// colour. Silently draws nothing if the bundled PNG fails to decode.
    pub fn draw(&mut self, painter: &mut Painter, rect: Rect, language: ProjectLanguage, ink: [u8; 4]) {
        if rect.w < 1.0 || rect.h < 1.0 {
            return;
        }
        let key = language.as_str();
        if !self.sources.contains_key(key) {
            let Ok(image) = image::load_from_memory(source_bytes(language)) else {
                return;
            };
            self.sources.insert(key, image.to_rgba8());
        }
        let source = &self.sources[key];
        let scale = (rect.w / source.width() as f32).min(rect.h / source.height() as f32);
        let w = (source.width() as f32 * scale).round().max(1.0);
        let h = (source.height() as f32 * scale).round().max(1.0);
        let scaled = self
            .scaled
            .entry((key, w as u32, h as u32))
            .or_insert_with(|| resize_premultiplied(source, w as u32, h as u32));
        let dest = Rect::new(
            rect.x + (rect.w - w) * 0.5,
            rect.y + (rect.h - h) * 0.5,
            w,
            h,
        );
        let tint = if language == ProjectLanguage::Rust { ink } else { [255; 4] };
        painter.draw_image(scaled, dest, None, tint);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_logo_decodes_and_paints_within_its_box() {
        let fonts = super::super::ui::load_fonts().unwrap();
        let mut icons = LanguageIcons::default();
        for language in ProjectLanguage::ALL {
            let mut pixels = vec![0u32; 40 * 40];
            let mut painter = Painter::new(&mut pixels, 40, 40, fonts.clone());
            icons.draw(&mut painter, Rect::new(11.0, 11.0, 18.0, 18.0), language, [255; 4]);
            assert!(
                pixels.iter().any(|pixel| *pixel != 0),
                "{} logo painted nothing",
                language.as_str()
            );
            let outside = (0..40 * 40).filter(|index| {
                let (x, y) = (index % 40, index / 40);
                if pixels[*index] == 0 {
                    return false;
                }
                !(11..29).contains(&x) || !(11..29).contains(&y)
            });
            assert_eq!(
                outside.count(),
                0,
                "{} logo painted outside its box",
                language.as_str()
            );
        }
    }
}

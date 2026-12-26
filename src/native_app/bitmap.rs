//! Pixels for Image and Canvas controls.
//!
//! Both are drawn here, in Rust, and handed to the toolkit as plain RGBA, so
//! a canvas looks identical on every OS and the backends only need a view that
//! shows a bitmap and reports the mouse.

use super::form::Fit;
use std::path::Path;
use tiny_skia::{
    Color, FillRule, Paint, PathBuilder, Pixmap, PixmapPaint, Rect, Stroke, Transform,
};

/// Straight (not premultiplied) RGBA pixels.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Bitmap {
    pub(crate) fn from_pixmap(pixmap: &Pixmap) -> Self {
        let mut rgba = pixmap.data().to_vec();
        for pixel in rgba.chunks_exact_mut(4) {
            let alpha = pixel[3] as u32;
            if alpha != 0 && alpha != 255 {
                for channel in &mut pixel[..3] {
                    *channel = ((*channel as u32 * 255 + alpha / 2) / alpha).min(255) as u8;
                }
            }
        }
        Self {
            width: pixmap.width(),
            height: pixmap.height(),
            rgba,
        }
    }
}

/// Image controls are rendered at twice their size so they stay sharp on
/// high-DPI screens; the toolkit scales them into the control.
pub(crate) const IMAGE_SCALE: f32 = 2.0;

pub(crate) fn load_image(path: &Path) -> Result<Pixmap, String> {
    let image = image::open(path)
        .map_err(|error| format!("could not load image {}: {error}", path.display()))?
        .to_rgba8();
    pixmap_from_rgba(image.width(), image.height(), image.into_raw())
        .ok_or_else(|| format!("{} has no pixels", path.display()))
}

fn pixmap_from_rgba(width: u32, height: u32, mut rgba: Vec<u8>) -> Option<Pixmap> {
    for pixel in rgba.chunks_exact_mut(4) {
        let alpha = pixel[3] as u32;
        for channel in &mut pixel[..3] {
            *channel = ((*channel as u32 * alpha + 127) / 255) as u8;
        }
    }
    let mut pixmap = Pixmap::new(width, height)?;
    pixmap.data_mut().copy_from_slice(&rgba);
    Some(pixmap)
}

pub(crate) fn pixmap_of(bitmap: Bitmap) -> Option<Pixmap> {
    pixmap_from_rgba(bitmap.width, bitmap.height, bitmap.rgba)
}

/// Lay `source` out in a `width` x `height` control (logical pixels).
pub(crate) fn fit_image(source: &Pixmap, width: f32, height: f32, fit: Fit) -> Bitmap {
    let out_w = (width * IMAGE_SCALE).round().max(1.0) as u32;
    let out_h = (height * IMAGE_SCALE).round().max(1.0) as u32;
    let mut target = Pixmap::new(out_w, out_h).expect("non-zero size");
    let (sw, sh) = (source.width() as f32, source.height() as f32);
    let (tw, th) = (out_w as f32, out_h as f32);
    let (scale_x, scale_y) = match fit {
        Fit::Stretch => (tw / sw, th / sh),
        Fit::Contain => {
            let scale = (tw / sw).min(th / sh);
            (scale, scale)
        }
        Fit::Cover => {
            let scale = (tw / sw).max(th / sh);
            (scale, scale)
        }
        Fit::Center => (IMAGE_SCALE, IMAGE_SCALE),
    };
    let offset_x = (tw - sw * scale_x) / 2.0;
    let offset_y = (th - sh * scale_y) / 2.0;
    let paint = PixmapPaint {
        quality: tiny_skia::FilterQuality::Bicubic,
        ..PixmapPaint::default()
    };
    target.draw_pixmap(
        0,
        0,
        source.as_ref(),
        &paint,
        Transform::from_row(scale_x, 0.0, 0.0, scale_y, offset_x, offset_y),
        None,
    );
    Bitmap::from_pixmap(&target)
}

/// An empty, transparent bitmap the size of a control.
pub(crate) fn blank(width: f32, height: f32) -> Bitmap {
    let (w, h) = (width.round().max(1.0) as u32, height.round().max(1.0) as u32);
    Bitmap {
        width: w,
        height: h,
        rgba: vec![0; (w * h * 4) as usize],
    }
}

/// A color button's picture: the color in a thin frame.
pub(crate) fn swatch(width: f32, height: f32, color: [u8; 4]) -> Bitmap {
    let (w, h) = (width.max(4.0) * IMAGE_SCALE, height.max(4.0) * IMAGE_SCALE);
    let mut canvas = Canvas::new(w, h);
    canvas.clear([255, 255, 255, 255]);
    canvas.fill_rect(0.0, 0.0, w, h, color);
    canvas.stroke_rect(1.0, 1.0, w - 2.0, h - 2.0, [128, 128, 128, 255], 2.0);
    canvas.bitmap()
}

/// The bar between split panes: dots that say it can be dragged.
pub(crate) fn grip(width: f32, height: f32) -> Bitmap {
    let mut canvas = Canvas::new(width * IMAGE_SCALE, height * IMAGE_SCALE);
    canvas.clear([0, 0, 0, 0]);
    let (x, y) = (width * IMAGE_SCALE / 2.0, height * IMAGE_SCALE / 2.0);
    for step in [-2.0, -1.0, 0.0, 1.0, 2.0] {
        let along = step * 5.0 * IMAGE_SCALE;
        let (dx, dy) = if width > height { (along, 0.0) } else { (0.0, along) };
        canvas.fill_circle(x + dx, y + dy, 2.4, [128, 128, 128, 200]);
    }
    canvas.bitmap()
}

/// Parse `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa` or a few color names.
pub(crate) fn parse_color(text: &str) -> Option<[u8; 4]> {
    let text = text.trim();
    let named = match text.to_ascii_lowercase().as_str() {
        "black" => Some([0, 0, 0, 255]),
        "white" => Some([255, 255, 255, 255]),
        "red" => Some([220, 38, 38, 255]),
        "green" => Some([22, 163, 74, 255]),
        "blue" => Some([37, 99, 235, 255]),
        "yellow" => Some([250, 204, 21, 255]),
        "orange" => Some([249, 115, 22, 255]),
        "purple" => Some([147, 51, 234, 255]),
        "gray" | "grey" => Some([128, 128, 128, 255]),
        "transparent" => Some([0, 0, 0, 0]),
        _ => None,
    };
    if named.is_some() {
        return named;
    }
    let hex = text.strip_prefix('#')?;
    let digit = |index: usize| u8::from_str_radix(hex.get(index..index + 1)?, 16).ok();
    let pair = |index: usize| u8::from_str_radix(hex.get(index..index + 2)?, 16).ok();
    match hex.len() {
        3 | 4 => {
            let mut color = [255; 4];
            for (index, channel) in color.iter_mut().enumerate().take(hex.len()) {
                *channel = digit(index)? * 17;
            }
            Some(color)
        }
        6 | 8 => {
            let mut color = [255; 4];
            for (index, channel) in color.iter_mut().enumerate().take(hex.len() / 2) {
                *channel = pair(index * 2)?;
            }
            Some(color)
        }
        _ => None,
    }
}

pub(crate) fn format_color(color: [u8; 4]) -> String {
    format!(
        "#{:02x}{:02x}{:02x}{:02x}",
        color[0], color[1], color[2], color[3]
    )
}

const FONT_BYTES: &[u8] = include_bytes!("../editor/assets/OpenSans-Regular.ttf");

thread_local! {
    static FONT: fontdue::Font =
        fontdue::Font::from_bytes(FONT_BYTES, fontdue::FontSettings::default())
            .expect("bundled font parses");
}

/// A drawing surface owned by a Canvas control.
pub(crate) struct Canvas {
    pub pixmap: Pixmap,
    /// Changed since the toolkit last showed it.
    pub dirty: bool,
}

fn paint(color: [u8; 4]) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(color[0], color[1], color[2], color[3]);
    paint.anti_alias = true;
    paint
}

impl Canvas {
    pub(crate) fn new(width: f32, height: f32) -> Self {
        let mut pixmap = Pixmap::new(
            width.round().max(1.0) as u32,
            height.round().max(1.0) as u32,
        )
        .expect("non-zero size");
        pixmap.fill(Color::WHITE);
        Self {
            pixmap,
            dirty: true,
        }
    }

    /// Change size, keeping the drawing at the top-left.
    pub(crate) fn resize(&mut self, width: f32, height: f32) {
        let mut next = Self::new(width, height);
        next.pixmap.draw_pixmap(
            0,
            0,
            self.pixmap.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
        *self = next;
    }

    pub(crate) fn bitmap(&self) -> Bitmap {
        Bitmap::from_pixmap(&self.pixmap)
    }

    pub(crate) fn clear(&mut self, color: [u8; 4]) {
        self.pixmap.fill(Color::from_rgba8(color[0], color[1], color[2], color[3]));
        self.dirty = true;
    }

    pub(crate) fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: [u8; 4]) {
        if let Some(rect) = Rect::from_xywh(x, y, w, h) {
            self.pixmap
                .fill_rect(rect, &paint(color), Transform::identity(), None);
            self.dirty = true;
        }
    }

    fn stroke(&mut self, path: Option<tiny_skia::Path>, color: [u8; 4], width: f32) {
        if let Some(path) = path {
            let stroke = Stroke {
                width: width.max(0.1),
                line_cap: tiny_skia::LineCap::Round,
                line_join: tiny_skia::LineJoin::Round,
                ..Stroke::default()
            };
            self.pixmap
                .stroke_path(&path, &paint(color), &stroke, Transform::identity(), None);
            self.dirty = true;
        }
    }

    fn fill(&mut self, path: Option<tiny_skia::Path>, color: [u8; 4]) {
        if let Some(path) = path {
            self.pixmap.fill_path(
                &path,
                &paint(color),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
            self.dirty = true;
        }
    }

    pub(crate) fn stroke_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: [u8; 4], width: f32) {
        let path = Rect::from_xywh(x, y, w, h).map(PathBuilder::from_rect);
        self.stroke(path, color, width);
    }

    pub(crate) fn line(&mut self, points: &[(f32, f32)], color: [u8; 4], width: f32) {
        let mut builder = PathBuilder::new();
        for (index, &(x, y)) in points.iter().enumerate() {
            if index == 0 {
                builder.move_to(x, y);
            } else {
                builder.line_to(x, y);
            }
        }
        self.stroke(builder.finish(), color, width);
    }

    pub(crate) fn fill_circle(&mut self, x: f32, y: f32, radius: f32, color: [u8; 4]) {
        self.fill(PathBuilder::from_circle(x, y, radius.max(0.01)), color);
    }

    pub(crate) fn stroke_circle(&mut self, x: f32, y: f32, radius: f32, color: [u8; 4], width: f32) {
        self.stroke(PathBuilder::from_circle(x, y, radius.max(0.01)), color, width);
    }

    pub(crate) fn fill_polygon(&mut self, points: &[(f32, f32)], color: [u8; 4]) {
        let mut builder = PathBuilder::new();
        for (index, &(x, y)) in points.iter().enumerate() {
            if index == 0 {
                builder.move_to(x, y);
            } else {
                builder.line_to(x, y);
            }
        }
        builder.close();
        self.fill(builder.finish(), color);
    }

    pub(crate) fn set_pixel(&mut self, x: i32, y: i32, color: [u8; 4]) {
        let (width, height) = (self.pixmap.width() as i32, self.pixmap.height() as i32);
        if x < 0 || y < 0 || x >= width || y >= height {
            return;
        }
        let alpha = color[3] as u32;
        let index = ((y * width + x) * 4) as usize;
        let data = self.pixmap.data_mut();
        for channel in 0..3 {
            data[index + channel] = ((color[channel] as u32 * alpha + 127) / 255) as u8;
        }
        data[index + 3] = color[3];
        self.dirty = true;
    }

    pub(crate) fn pixel(&self, x: i32, y: i32) -> Option<[u8; 4]> {
        let (width, height) = (self.pixmap.width() as i32, self.pixmap.height() as i32);
        if x < 0 || y < 0 || x >= width || y >= height {
            return None;
        }
        let pixel = self.pixmap.pixel(x as u32, y as u32)?.demultiply();
        Some([pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()])
    }

    /// Draw `source` with its top-left at (x, y), optionally scaled to w x h.
    pub(crate) fn draw_image(&mut self, source: &Pixmap, x: f32, y: f32, size: Option<(f32, f32)>) {
        let (sx, sy) = match size {
            Some((w, h)) => (w / source.width() as f32, h / source.height() as f32),
            None => (1.0, 1.0),
        };
        let paint = PixmapPaint {
            quality: tiny_skia::FilterQuality::Bilinear,
            ..PixmapPaint::default()
        };
        self.pixmap.draw_pixmap(
            0,
            0,
            source.as_ref(),
            &paint,
            Transform::from_row(sx, 0.0, 0.0, sy, x, y),
            None,
        );
        self.dirty = true;
    }

    /// Draw text with its top-left at (x, y) in the bundled sans-serif font.
    pub(crate) fn text(&mut self, text: &str, x: f32, y: f32, size: f32, color: [u8; 4]) {
        let size = size.clamp(1.0, 512.0);
        let (width, height) = (self.pixmap.width() as i32, self.pixmap.height() as i32);
        FONT.with(|font| {
            let ascent = font
                .horizontal_line_metrics(size)
                .map(|metrics| metrics.ascent)
                .unwrap_or(size * 0.8);
            let line_height = font
                .horizontal_line_metrics(size)
                .map(|metrics| metrics.new_line_size)
                .unwrap_or(size * 1.25);
            let data = self.pixmap.data_mut();
            for (line_index, line) in text.split('\n').enumerate() {
                let baseline = y + ascent + line_height * line_index as f32;
                let mut pen = x;
                for character in line.chars() {
                    let (metrics, coverage) = font.rasterize(character, size);
                    let left = (pen + metrics.xmin as f32).round() as i32;
                    let top = (baseline - metrics.height as f32 - metrics.ymin as f32).round() as i32;
                    for row in 0..metrics.height as i32 {
                        for column in 0..metrics.width as i32 {
                            let (px, py) = (left + column, top + row);
                            if px < 0 || py < 0 || px >= width || py >= height {
                                continue;
                            }
                            let cover = coverage[(row * metrics.width as i32 + column) as usize] as u32;
                            let alpha = cover * color[3] as u32 / 255;
                            if alpha == 0 {
                                continue;
                            }
                            let index = ((py * width + px) * 4) as usize;
                            let keep = 255 - alpha;
                            for channel in 0..3 {
                                let source = color[channel] as u32 * alpha / 255;
                                data[index + channel] =
                                    (source + data[index + channel] as u32 * keep / 255).min(255) as u8;
                            }
                            data[index + 3] = (alpha + data[index + 3] as u32 * keep / 255).min(255) as u8;
                        }
                    }
                    pen += metrics.advance_width;
                }
            }
        });
        self.dirty = true;
    }

    pub(crate) fn save(&self, path: &Path) -> Result<(), String> {
        let bitmap = self.bitmap();
        if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("could not create {}: {error}", parent.display()))?;
        }
        image::RgbaImage::from_raw(bitmap.width, bitmap.height, bitmap.rgba)
            .ok_or("canvas size mismatch")?
            .save(path)
            .map_err(|error| format!("could not save {}: {error}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_parse_in_every_form() {
        assert_eq!(parse_color("#f00"), Some([255, 0, 0, 255]));
        assert_eq!(parse_color("#ff000080"), Some([255, 0, 0, 128]));
        assert_eq!(parse_color("#00ff00"), Some([0, 255, 0, 255]));
        assert_eq!(parse_color("white"), Some([255, 255, 255, 255]));
        assert_eq!(parse_color("nope"), None);
        assert_eq!(format_color([1, 2, 3, 4]), "#01020304");
    }

    #[test]
    fn canvas_draws_and_reads_pixels() {
        let mut canvas = Canvas::new(40.0, 30.0);
        assert_eq!(canvas.pixel(0, 0), Some([255, 255, 255, 255]));
        canvas.fill_rect(10.0, 10.0, 10.0, 10.0, [255, 0, 0, 255]);
        assert_eq!(canvas.pixel(15, 15), Some([255, 0, 0, 255]));
        canvas.set_pixel(1, 1, [0, 0, 255, 255]);
        assert_eq!(canvas.pixel(1, 1), Some([0, 0, 255, 255]));
        canvas.text("Hi", 22.0, 2.0, 16.0, [0, 0, 0, 255]);
        let dark = (22..40).flat_map(|x| (2..22).map(move |y| (x, y))).any(|(x, y)| {
            canvas.pixel(x, y).is_some_and(|p| p[0] < 128)
        });
        assert!(dark, "text should leave dark pixels");
        canvas.resize(50.0, 50.0);
        assert_eq!(canvas.pixel(15, 15), Some([255, 0, 0, 255]));
        assert_eq!(canvas.bitmap().width, 50);
        assert_eq!(canvas.pixel(60, 0), None);
    }

    #[test]
    fn images_fit_their_control() {
        let source = pixmap_from_rgba(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255]).unwrap();
        let contain = fit_image(&source, 10.0, 10.0, Fit::Contain);
        assert_eq!((contain.width, contain.height), (20, 20));
        // Letterboxed: the top row is transparent, the middle is the picture.
        assert_eq!(contain.rgba[3], 0);
        let middle = (10 * 20 + 2) * 4;
        assert_eq!(contain.rgba[middle + 3], 255);
        let stretch = fit_image(&source, 10.0, 10.0, Fit::Stretch);
        assert_eq!(stretch.rgba[3], 255);
    }
}

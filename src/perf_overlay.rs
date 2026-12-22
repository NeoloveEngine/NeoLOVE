use std::time::{Duration, Instant};

use image::RgbaImage;

use crate::platform::Color;
use crate::renderer::{
    self, DrawCommand, FontHandle, Rect, SharedRenderState, SoftwareRenderer, TextAlignX,
    TextAlignY, TextAntialiasing, TextRenderRequest, TextScaleMode, TextWrapMode, Vec2,
};

pub(crate) const INSET: u32 = 8;
const WIDTH: u32 = 196;
const HEIGHT: u32 = 120;
const REFRESH_INTERVAL: Duration = Duration::from_millis(250);

pub(crate) struct PerfOverlay {
    renderer: SoftwareRenderer,
    pub(crate) image: RgbaImage,
    pub(crate) revision: u64,
    last_frame: Option<Instant>,
    elapsed: Duration,
    update_total: Duration,
    render_total: Duration,
    frames: u32,
}

impl PerfOverlay {
    pub(crate) fn new() -> Self {
        Self {
            renderer: SoftwareRenderer::new(WIDTH, HEIGHT),
            image: RgbaImage::new(WIDTH, HEIGHT),
            revision: 0,
            last_frame: None,
            elapsed: Duration::ZERO,
            update_total: Duration::ZERO,
            render_total: Duration::ZERO,
            frames: 0,
        }
    }

    pub(crate) fn record_frame(
        &mut self,
        now: Instant,
        update: Duration,
        render: Duration,
        backend: &str,
        render_state: &SharedRenderState,
    ) -> Result<(), String> {
        let Some(last_frame) = self.last_frame.replace(now) else {
            return Ok(());
        };
        self.elapsed += now.saturating_duration_since(last_frame);
        self.update_total += update;
        self.render_total += render;
        self.frames += 1;
        if self.elapsed < REFRESH_INTERVAL && self.revision != 0 {
            return Ok(());
        }
        if self.elapsed.is_zero() {
            return Ok(());
        }

        let frames = f64::from(self.frames);
        let fps = frames / self.elapsed.as_secs_f64();
        let frame_ms = 1000.0 / fps;
        let update_ms = self.update_total.as_secs_f64() * 1000.0 / frames;
        let render_ms = self.render_total.as_secs_f64() * 1000.0 / frames;
        let commands = renderer::last_frame_commands(render_state)?.map_or(0, |commands| {
            commands
                .iter()
                .filter(|command| !matches!(command, DrawCommand::Clip(_)))
                .count()
        });
        let backend = match backend {
            "vulkan" | "vulkan-embedded" => "Vulkan",
            _ => "Software",
        };
        self.renderer.clear_transparent();
        let label = text(format!(
            "{fps:.0} FPS\nFrame {frame_ms:.2} ms\nUpdate {update_ms:.2} ms\nRender {render_ms:.2} ms\n{backend}\nDraw commands {commands}"
        ));
        self.renderer
            .draw_commands_with_3d_lights(&[label], &[], None)?;
        outline_text(self.renderer.pixels(), &mut self.image);
        self.revision += 1;
        self.elapsed = Duration::ZERO;
        self.update_total = Duration::ZERO;
        self.render_total = Duration::ZERO;
        self.frames = 0;
        Ok(())
    }

    // The HUD renderer produces premultiplied RGBA, just like the scene renderer.
    pub(crate) fn composite_software(&self, renderer: &mut SoftwareRenderer) {
        if self.revision == 0 {
            return;
        }
        let (width, height) = renderer.dimensions();
        let columns = width.saturating_sub(INSET).min(WIDTH) as usize;
        let rows = height.saturating_sub(INSET).min(HEIGHT);
        if columns == 0 || rows == 0 {
            return;
        }
        for y in 0..rows as usize {
            let stride = width as usize * 4;
            let corner = (y + INSET as usize) * stride + INSET as usize * 4;
            let pixels = &mut renderer.pixels_mut()[corner..corner + columns * 4];
            let row = &self.image.as_raw()[y * WIDTH as usize * 4..][..columns * 4];
            for (dest, src) in pixels.chunks_exact_mut(4).zip(row.chunks_exact(4)) {
                let inverse_alpha = 255 - u16::from(src[3]);
                for (dest, &src) in dest.iter_mut().zip(src) {
                    *dest =
                        src.saturating_add(((u16::from(*dest) * inverse_alpha + 127) / 255) as u8);
                }
            }
        }
    }
}

fn outline_text(text: &[u8], image: &mut RgbaImage) {
    // Dilate the glyph coverage by one pixel, then composite white text over
    // the black outline. Both the software blit and Vulkan expect premultiplied pixels.
    let (width, height) = image.dimensions();
    let alpha_at = |x, y| text[((y * width + x) * 4 + 3) as usize];
    for (x, y, dest) in image.enumerate_pixels_mut() {
        let index = ((y * width + x) * 4) as usize;
        let [r, g, b, alpha] = text[index..index + 4]
            .try_into()
            .expect("four color channels");
        let mut stroke = 0;
        for sy in y.saturating_sub(1)..=(y + 1).min(height - 1) {
            for sx in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                stroke = stroke.max(alpha_at(sx, sy));
            }
        }
        let outline = (u16::from(stroke) * (255 - u16::from(alpha)) + 127) / 255;
        dest.0 = [r, g, b, alpha + outline as u8];
    }
}

fn text(text: String) -> DrawCommand {
    DrawCommand::Text(TextRenderRequest {
        text,
        bounds: Rect {
            x: 2.0,
            y: 2.0,
            w: (WIDTH - 4) as f32,
            h: (HEIGHT - 4) as f32,
        },
        rotation: 0.0,
        pivot: Vec2::default(),
        color: Color::WHITE,
        font: FontHandle::Default,
        scale: 14.0,
        min_scale: 14.0,
        text_scale: TextScaleMode::None,
        align_x: TextAlignX::Left,
        align_y: TextAlignY::Top,
        wrap: TextWrapMode::None,
        padding_x: 0.0,
        padding_y: 0.0,
        line_spacing: 1.0,
        letter_spacing: 0.0,
        tab_size: 4.0,
        stretch_width: 0.0,
        stretch_height: 0.0,
        rich_text: Vec::new(),
        antialiasing: TextAntialiasing::Standard,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_updates_at_intervals_and_clips_to_the_framebuffer() {
        let state = renderer::new_shared_render_state();
        let mut overlay = PerfOverlay::new();
        let start = Instant::now();
        for (time, revision) in [(0, 0), (20, 1), (40, 1), (280, 2)] {
            overlay
                .record_frame(
                    start + Duration::from_millis(time),
                    Duration::from_millis(1),
                    Duration::from_millis(2),
                    "software",
                    &state,
                )
                .expect("record overlay frame");
            assert_eq!(overlay.revision, revision);
        }

        let background = Color::rgba(8, 16, 32, 255);
        let mut framebuffer = SoftwareRenderer::new(41, 31);
        framebuffer.clear_to_color(background);
        overlay.composite_software(&mut framebuffer);
        assert_eq!(&framebuffer.pixels()[..4], &[8, 16, 32, 255]);
        assert!(
            framebuffer
                .pixels()
                .chunks_exact(4)
                .any(|pixel| pixel[0] > 128)
        );
        assert!(
            overlay
                .image
                .pixels()
                .any(|pixel| pixel.0[..3] == [0; 3] && pixel.0[3] > 0)
        );
        assert_eq!(overlay.image.get_pixel(0, 0).0, [0; 4]);

        let mut small = SoftwareRenderer::new(4, 16);
        overlay.composite_software(&mut small);
        assert!(small.pixels().iter().all(|&byte| byte == 0));
    }
}

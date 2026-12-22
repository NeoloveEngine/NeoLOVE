//! Editor draw recording. All output is ordinary engine DrawCommands: game
//! shaders, texture caching, batching, HDR compositing and presentation apply.
use super::ui::{CachedGlyph, Rect, Rgba, RotXform};
use crate::assets::ImageHandle;
use crate::platform::SharedPlatformState;
use crate::renderer::{CanvasDraw, CanvasVertex, DrawCommand, SharedRenderState};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

pub(super) struct SceneFrame {
    pub image: ImageHandle,
    pub platform: SharedPlatformState,
    pub state: SharedRenderState,
    pub physical: [u32; 2],
    pub logical: [u32; 2],
}

struct AtlasEntry {
    _glyph: Arc<CachedGlyph>,
    source: Rect,
}

pub(super) struct Canvas {
    pub commands: Vec<DrawCommand>,
    pub scenes: Vec<SceneFrame>,
    pub clear: Rgba,
    scale: [f32; 4],
    images: HashMap<(u32, u32, u64), (ImageHandle, u64)>,
    serial: u64,
    glyphs: HashMap<usize, AtlasEntry>,
    atlas: image::RgbaImage,
    atlas_image: ImageHandle,
    atlas_dirty: bool,
    atlas_reset: bool,
    atlas_x: u32,
    atlas_y: u32,
    atlas_row: u32,
    scene_image: Option<(ImageHandle, [u32; 2])>,
    /// Which scene frame `scene_image` holds.
    scene_serial: Option<u64>,
    /// Live images (the Game View's streamed frames): one reused texture per
    /// stream, re-uploaded when its revision changes instead of hashing and
    /// caching every frame.
    streams: HashMap<u64, (ImageHandle, u64)>,
}

impl Default for Canvas {
    fn default() -> Self {
        let atlas = image::RgbaImage::new(1024, 1024);
        Self {
            commands: Vec::new(),
            scenes: Vec::new(),
            clear: [0, 0, 0, 255],
            scale: [1.0; 4],
            images: HashMap::new(),
            serial: 0,
            glyphs: HashMap::new(),
            atlas_image: ImageHandle::from_rgba_image(atlas.clone()),
            atlas,
            atlas_dirty: false,
            atlas_reset: false,
            atlas_x: 1,
            atlas_y: 1,
            atlas_row: 0,
            scene_image: None,
            scene_serial: None,
            streams: HashMap::new(),
        }
    }
}

impl Canvas {
    pub fn font_scale(&self) -> f32 {
        ((self.scale[0].max(self.scale[1]) * 64.0).round() / 64.0).max(1.0)
    }
    pub fn begin(&mut self, logical: [u32; 2], physical: [u32; 2]) {
        self.commands.clear();
        self.scenes.clear();
        self.scale = [
            physical[0] as f32 / logical[0].max(1) as f32,
            physical[1] as f32 / logical[1].max(1) as f32,
            0.0,
            0.0,
        ];
        self.serial = self.serial.wrapping_add(1);
        if self.atlas_reset {
            self.glyphs.clear();
            self.atlas.fill(0);
            self.atlas_dirty = true;
            self.atlas_x = 1;
            self.atlas_y = 1;
            self.atlas_row = 0;
            self.atlas_reset = false;
        }
        if self.images.len() > 256 {
            let mut entries = self
                .images
                .iter()
                .map(|(key, (_, frame))| (*key, *frame))
                .collect::<Vec<_>>();
            entries.sort_unstable_by_key(|(_, frame)| *frame);
            for (key, _) in entries.into_iter().take(self.images.len() - 256) {
                self.images.remove(&key);
            }
        }
    }
    pub fn finish(&mut self) -> Result<(), String> {
        if self.atlas_dirty {
            self.atlas_image
                .replace_rgba_image(self.atlas.clone())
                .map_err(|error| error.to_string())?;
            self.atlas_dirty = false;
        }
        Ok(())
    }
    pub fn shape(
        &mut self,
        rect: Rect,
        radius: f32,
        kind: f32,
        color: Rgba,
        clip: [i64; 4],
        rot: Option<RotXform>,
        line: [f32; 4],
    ) {
        if color[3] == 0
            || rect.w <= 0.0
            || rect.h <= 0.0
            || clip[0] >= clip[2]
            || clip[1] >= clip[3]
        {
            return;
        }
        let params = [rect.w, rect.h, radius.max(0.0), kind];
        let dest = if kind == 1.0 { rect.shrink(-1.0) } else { rect };
        let points = [
            (dest.x, dest.y),
            (dest.right(), dest.y),
            (dest.right(), dest.bottom()),
            (dest.x, dest.bottom()),
        ]
        .map(|point| transform(point, rot));
        self.quad(
            self.atlas_image.clone(),
            points,
            [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
            color,
            clip,
            params,
            line,
        );
    }

    pub fn rect(&mut self, rect: Rect, color: Rgba, clip: [i64; 4], rot: Option<RotXform>) {
        if rect.w <= 0.0 || rect.h <= 0.0 || color[3] == 0 {
            return;
        }
        let p = [
            (rect.x, rect.y),
            (rect.right(), rect.y),
            (rect.right(), rect.bottom()),
            (rect.x, rect.bottom()),
        ];
        self.triangle([p[0], p[1], p[2]], color, clip, rot);
        self.triangle([p[0], p[2], p[3]], color, clip, rot);
    }

    pub fn line(
        &mut self,
        start: (f32, f32),
        end: (f32, f32),
        color: Rgba,
        clip: [i64; 4],
        rot: Option<RotXform>,
    ) {
        if color[3] == 0 || clip[0] >= clip[2] || clip[1] >= clip[3] {
            return;
        }
        let (start, end) = (transform(start, rot), transform(end, rot));
        let Some((start, end)) = clip_line(start, end, clip) else {
            return;
        };
        let dx = end.0 - start.0;
        let dy = end.1 - start.1;
        let length = dx.hypot(dy);
        let (tx, ty) = if length > 0.0001 {
            (dx / length, dy / length)
        } else {
            (1.0, 0.0)
        };
        // Rasterize a two-pixel strip, including the antialiased end caps.
        // An axis-aligned quad makes diagonal lines cost width * height as
        // zoomed selection/collider edges span the viewport.
        let points = [
            (start.0 - tx + ty, start.1 - ty - tx),
            (end.0 + tx + ty, end.1 + ty - tx),
            (end.0 + tx - ty, end.1 + ty + tx),
            (start.0 - tx - ty, start.1 - ty + tx),
        ];
        self.quad(
            self.atlas_image.clone(),
            points,
            [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
            color,
            clip,
            [length + 2.0, 2.0, 0.0, 3.0],
            [1.0, 1.0, length + 1.0, 1.0],
        );
    }
    pub fn triangle(
        &mut self,
        points: [(f32, f32); 3],
        color: Rgba,
        clip: [i64; 4],
        rot: Option<RotXform>,
    ) {
        if color[3] == 0 {
            return;
        }
        let p = points.map(|p| transform(p, rot));
        let vertices = p.map(|point| CanvasVertex {
            position: [point.0, point.1, point.0, point.1],
            color: color.map(|c| c as f32 / 255.0),
            uv: [0.0; 2],
            clip: clip.map(|c| c as f32),
            shape: [0.0, 0.0, 0.0, -2.0],
            line: [0.0; 4],
        });
        self.append(self.atlas_image.clone(), &vertices);
    }

    pub fn image(
        &mut self,
        pixels: &[u8],
        dimensions: [u32; 2],
        rect: Rect,
        source: Option<Rect>,
        color: Rgba,
        clip: [i64; 4],
        rot: Option<RotXform>,
    ) {
        if dimensions.contains(&0)
            || rect.w <= 0.0
            || rect.h <= 0.0
            || color[3] == 0
            || source.is_some_and(|s| s.w <= 0.0 || s.h <= 0.0)
        {
            return;
        }
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        pixels.hash(&mut hash);
        let key = (dimensions[0], dimensions[1], hash.finish());
        let serial = self.serial;
        let image = self.images.entry(key).or_insert_with(|| {
            let image = image::RgbaImage::from_raw(dimensions[0], dimensions[1], pixels.to_vec())
                .expect("validated image dimensions");
            (ImageHandle::from_rgba_image(image), serial)
        });
        image.1 = serial;
        let handle = image.0.clone();
        self.image_command(handle, rect, source, color, clip, rot);
    }
    /// Draw frame `revision` of a live image stream.
    #[allow(clippy::too_many_arguments)]
    pub fn stream_image(
        &mut self,
        stream: u64,
        revision: u64,
        image: &image::RgbaImage,
        rect: Rect,
        source: Option<Rect>,
        color: Rgba,
        clip: [i64; 4],
        rot: Option<RotXform>,
    ) {
        if image.width() == 0 || image.height() == 0 || rect.w <= 0.0 || rect.h <= 0.0 || color[3] == 0 {
            return;
        }
        let entry = self
            .streams
            .entry(stream)
            .or_insert_with(|| (ImageHandle::from_rgba_image(image.clone()), revision));
        if entry.1 != revision {
            entry.0.replace_rgba_image(image.clone()).expect("stream image lock");
            entry.1 = revision;
        }
        let handle = entry.0.clone();
        self.image_command(handle, rect, source, color, clip, rot);
    }
    pub fn glyph(
        &mut self,
        glyph: Arc<CachedGlyph>,
        rect: Rect,
        color: Rgba,
        clip: [i64; 4],
        rot: Option<RotXform>,
    ) {
        let identity = Arc::as_ptr(&glyph) as usize;
        if !self.glyphs.contains_key(&identity) {
            let w = glyph.metrics.width as u32;
            let h = glyph.metrics.height as u32;
            if self.atlas_x + w + 1 >= self.atlas.width() {
                self.atlas_x = 1;
                self.atlas_y += self.atlas_row + 1;
                self.atlas_row = 0;
            }
            if self.atlas_y + h + 1 >= self.atlas.height() || w + 2 >= self.atlas.width() {
                // An unusually large font still renders correctly; recycle the
                // bounded atlas next frame after the current commands retire.
                let pixels = glyph
                    .bitmap
                    .iter()
                    .flat_map(|alpha| [255, 255, 255, *alpha])
                    .collect::<Vec<_>>();
                self.image(&pixels, [w, h], rect, None, color, clip, rot);
                self.atlas_reset = true;
                return;
            }
            let source = Rect::new(self.atlas_x as f32, self.atlas_y as f32, w as f32, h as f32);
            for y in 0..h {
                for x in 0..w {
                    self.atlas.put_pixel(
                        self.atlas_x + x,
                        self.atlas_y + y,
                        image::Rgba([
                            255,
                            255,
                            255,
                            glyph.bitmap[y as usize * w as usize + x as usize],
                        ]),
                    );
                }
            }
            self.atlas_x += w + 1;
            self.atlas_row = self.atlas_row.max(h);
            self.atlas_dirty = true;
            self.glyphs.insert(
                identity,
                AtlasEntry {
                    _glyph: glyph.clone(),
                    source,
                },
            );
        }
        let source = self.glyphs[&identity].source;
        self.image_command(
            self.atlas_image.clone(),
            rect,
            Some(source),
            color,
            clip,
            rot,
        );
    }
    /// Draw scene frame `serial` again if it is the one last rendered at this size.
    pub fn reuse_scene(&mut self, serial: u64, rect: Rect, clip: [i64; 4]) -> bool {
        let physical = self.scene_size(rect);
        match &self.scene_image {
            Some((image, size)) if *size == physical && self.scene_serial == Some(serial) => {
                let image = image.clone();
                self.image_command(image, rect, None, [255; 4], clip, None);
                true
            }
            _ => false,
        }
    }

    /// Rendering failed: the scene image can't be drawn again.
    pub fn forget_scene(&mut self) {
        self.scene_serial = None;
    }

    fn scene_size(&self, rect: Rect) -> [u32; 2] {
        [
            (rect.w * self.scale[0]).round().max(1.0) as u32,
            (rect.h * self.scale[1]).round().max(1.0) as u32,
        ]
    }

    pub fn scene(
        &mut self,
        serial: u64,
        platform: SharedPlatformState,
        state: SharedRenderState,
        rect: Rect,
        logical: [u32; 2],
        clip: [i64; 4],
    ) {
        let physical = self.scene_size(rect);
        self.scene_serial = Some(serial);
        if self
            .scene_image
            .as_ref()
            .is_none_or(|(_, size)| *size != physical)
        {
            if let Some((image, size)) = self.scene_image.as_mut() {
                image
                    .replace_rgba_image(image::RgbaImage::new(physical[0], physical[1]))
                    .expect("scene image lock");
                *size = physical;
            } else {
                self.scene_image = Some((
                    ImageHandle::from_rgba_image(image::RgbaImage::new(physical[0], physical[1])),
                    physical,
                ));
            }
        }
        let image = self.scene_image.as_ref().expect("made above").0.clone();
        self.scenes.push(SceneFrame {
            image: image.clone(),
            platform,
            state,
            physical,
            logical,
        });
        self.image_command(image, rect, None, [255; 4], clip, None);
    }
    fn image_command(
        &mut self,
        image: ImageHandle,
        rect: Rect,
        source: Option<Rect>,
        color: Rgba,
        clip: [i64; 4],
        rot: Option<RotXform>,
    ) {
        let (iw, ih) = image.dimensions().expect("cached canvas image");
        let source = source.unwrap_or(Rect::new(0.0, 0.0, iw as f32, ih as f32));
        let uv = [
            [source.x / iw as f32, source.y / ih as f32],
            [source.right() / iw as f32, source.y / ih as f32],
            [source.right() / iw as f32, source.bottom() / ih as f32],
            [source.x / iw as f32, source.bottom() / ih as f32],
        ];
        let points = [
            (rect.x, rect.y),
            (rect.right(), rect.y),
            (rect.right(), rect.bottom()),
            (rect.x, rect.bottom()),
        ]
        .map(|point| transform(point, rot));
        self.quad(
            image,
            points,
            uv,
            color,
            clip,
            [0.0, 0.0, 0.0, -1.0],
            [0.0; 4],
        );
    }
    fn quad(
        &mut self,
        image: ImageHandle,
        points: [(f32, f32); 4],
        uv: [[f32; 2]; 4],
        color: Rgba,
        clip: [i64; 4],
        shape: [f32; 4],
        line: [f32; 4],
    ) {
        if points.iter().all(|p| p.0 < clip[0] as f32)
            || points.iter().all(|p| p.0 >= clip[2] as f32)
            || points.iter().all(|p| p.1 < clip[1] as f32)
            || points.iter().all(|p| p.1 >= clip[3] as f32)
        {
            return;
        }
        let vertices = [0, 1, 2, 0, 2, 3].map(|index| CanvasVertex {
            position: [
                points[index].0,
                points[index].1,
                points[index].0,
                points[index].1,
            ],
            color: color.map(|c| c as f32 / 255.0),
            uv: uv[index],
            clip: clip.map(|c| c as f32),
            shape,
            line,
        });
        self.append(image, &vertices);
    }
    fn append(&mut self, image: ImageHandle, vertices: &[CanvasVertex]) {
        if let Some(DrawCommand::Canvas(previous)) = self.commands.last_mut() {
            if previous.image == image {
                previous.vertices.extend_from_slice(vertices);
                return;
            }
        }
        self.commands.push(DrawCommand::Canvas(CanvasDraw {
            image,
            vertices: vertices.to_vec(),
        }));
    }
}
fn transform(p: (f32, f32), rot: Option<RotXform>) -> (f32, f32) {
    rot.map(|r| {
        let dx = p.0 - r.px;
        let dy = p.1 - r.py;
        (
            r.px + dx * r.cos - dy * r.sin,
            r.py + dx * r.sin + dy * r.cos,
        )
    })
    .unwrap_or(p)
}

fn clip_line(
    start: (f32, f32),
    end: (f32, f32),
    clip: [i64; 4],
) -> Option<((f32, f32), (f32, f32))> {
    if ![start.0, start.1, end.0, end.1]
        .iter()
        .all(|value| value.is_finite())
    {
        return None;
    }
    let origin = [start.0 as f64, start.1 as f64];
    let delta = [end.0 as f64 - origin[0], end.1 as f64 - origin[1]];
    let (mut enter, mut exit) = (0.0_f64, 1.0_f64);
    for axis in 0..2 {
        // New caps stay outside the clip, retaining the original coverage.
        let low = clip[axis] as f64 - 2.0;
        let high = clip[axis + 2] as f64 + 2.0;
        if delta[axis] == 0.0 {
            if origin[axis] < low || origin[axis] > high {
                return None;
            }
        } else {
            let a = (low - origin[axis]) / delta[axis];
            let b = (high - origin[axis]) / delta[axis];
            enter = enter.max(a.min(b));
            exit = exit.min(a.max(b));
        }
    }
    if enter > exit {
        return None;
    }
    let point = |t| {
        (
            (origin[0] + delta[0] * t) as f32,
            (origin[1] + delta[1] * t) as f32,
        )
    };
    Some((point(enter), point(exit)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::ui::{Painter, load_fonts};

    #[test]
    fn zoomed_diagonals_rasterize_only_a_clipped_narrow_strip() {
        let mut canvas = Canvas::default();
        canvas.begin([1000, 1000], [1000, 1000]);
        canvas.line(
            (-1.0e8, -1.0e8),
            (1.0e8, 1.0e8),
            [255; 4],
            [0, 0, 1000, 1000],
            None,
        );
        let DrawCommand::Canvas(batch) = &canvas.commands[0] else {
            panic!("canvas batch")
        };
        let area: f32 = batch
            .vertices
            .chunks_exact(3)
            .map(|triangle| {
                let p: [_; 3] = std::array::from_fn(|i| triangle[i].position);
                ((p[1][0] - p[0][0]) * (p[2][1] - p[0][1])
                    - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]))
                    .abs()
                    * 0.5
            })
            .sum();
        assert!(
            area < 3000.0,
            "a diagonal must cover a strip, not a million-pixel rectangle: {area}"
        );
        assert!(batch.vertices.iter().all(|v| v.position[0] >= -4.0
            && v.position[0] <= 1004.0
            && v.position[1] >= -4.0
            && v.position[1] <= 1004.0));
        canvas.begin([1000, 1000], [1000, 1000]);
        canvas.line(
            (-100.0, 50.0),
            (50.0, -100.0),
            [255; 4],
            [0, 0, 1000, 1000],
            None,
        );
        canvas.line(
            (f32::NAN, 0.0),
            (100.0, 100.0),
            [255; 4],
            [0, 0, 1000, 1000],
            None,
        );
        assert!(
            canvas.commands.is_empty(),
            "invisible/invalid edges must emit no fragments"
        );
    }

    #[test]
    fn many_controls_and_gizmo_lines_share_one_engine_batch() {
        let mut canvas = Canvas::default();
        canvas.begin([1280, 760], [1280, 760]);
        let fonts = load_fonts().unwrap();
        let mut painter = Painter::recording(&mut canvas, 1280, 760, fonts);
        for i in 0..300 {
            let x = (i % 30) as f32 * 30.0;
            let y = (i / 30) as f32 * 30.0;
            painter.fill_round_rect(Rect::new(x, y, 26.0, 22.0), 7.0, [100, 120, 140, 255]);
            painter.stroke_line(x, y, x + 24.0, y + 20.0, [220, 230, 240, 120]);
        }
        painter.text(
            10.0,
            400.0,
            "Glyphs use the same batched engine path",
            14.0,
            [255; 4],
        );
        drop(painter);
        assert_eq!(
            canvas.commands.len(),
            1,
            "per-widget or per-line draws must not return"
        );
        assert!(
            crate::renderer::command_intersects_viewport(&canvas.commands[0], 1280, 760),
            "the engine must not cull recorded UI batches"
        );
        let DrawCommand::Canvas(batch) = &canvas.commands[0] else {
            panic!("engine canvas batch");
        };
        assert!(batch.vertices.len() > 3600);
        assert!(batch.vertices.iter().any(|vertex| vertex.shape[3] == 3.0));
        assert!(batch.vertices.iter().any(|vertex| vertex.shape[3] == -1.0));
    }

    #[test]
    fn glyph_atlas_stays_resident_and_rasterizes_at_display_dpi() {
        let mut canvas = Canvas::default();
        let fonts = load_fonts().unwrap();
        canvas.begin([200, 100], [400, 200]);
        {
            let mut painter = Painter::recording(&mut canvas, 200, 100, fonts.clone());
            painter.text(10.0, 10.0, "GPU", 14.0, [255; 4]);
        }
        canvas.finish().unwrap();
        let revision = canvas.atlas_image.revision().unwrap();
        assert!(
            canvas
                .glyphs
                .values()
                .any(|entry| entry._glyph.metrics.height >= 18),
            "2x display needs physical-resolution glyphs"
        );
        canvas.begin([200, 100], [400, 200]);
        {
            let mut painter = Painter::recording(&mut canvas, 200, 100, fonts);
            painter.text(10.0, 10.0, "GPU", 14.0, [255; 4]);
        }
        canvas.finish().unwrap();
        assert_eq!(
            canvas.atlas_image.revision().unwrap(),
            revision,
            "warm glyphs must not upload every frame"
        );
    }
}

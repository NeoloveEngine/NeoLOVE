//! 2D drawing with the browser's Canvas.
//!
//! A frame's commands become one list of numbers, which JavaScript draws in a single
//! call. Images, laid out text and software-drawn shapes stay in the browser and the
//! list names them by slot. A list equal to the previous frame's isn't drawn at all.

use std::collections::HashMap;
use std::ffi::{CString, c_char};
use std::hash::{Hash, Hasher};

use crate::platform::Color;
use crate::renderer::{
    self, DirtyBounds, DrawCommand, FontHandle, Rect, SoftwareRenderer, TextRenderRequest,
    TextureFilter,
};

unsafe extern "C" {
    fn neolove_web_draw_list(words: *const u32, count: usize);
    fn neolove_web_take_redraw() -> i32;
    fn neolove_web_set_image(
        slot: u32,
        pixels: *const u8,
        width: u32,
        height: u32,
        tint: u32,
    );
    fn neolove_web_free_images(slots: *const u32, count: usize);
    fn neolove_web_set_text(
        slot: u32,
        text: *const c_char,
        font_path: *const c_char,
        numbers: *const f32,
    );
    fn neolove_web_free_texts(slots: *const u32, count: usize);
}

// These match neolove_js_draw_list in web_bridge.c.
const CLEAR: u32 = 0;
const CLIP: u32 = 1;
const RECT: u32 = 2;
const ROUNDED_RECT: u32 = 3;
const TRIANGLE: u32 = 4;
const CIRCLE: u32 = 5;
const IMAGE: u32 = 6;
const TEXT: u32 = 7;

/// Pixels of images that aren't on the screen, kept in case they come back.
const SPARE_IMAGE_BYTES: usize = 64 * 1024 * 1024;
const SPARE_IMAGES: usize = 2048;
const SPARE_TEXTS: usize = 512;
const SPARE_CHUNKS: usize = 4;

/// Hands out the lowest numbers that aren't in use.
#[derive(Default)]
struct Slots {
    free: Vec<u32>,
    next: u32,
}

impl Slots {
    fn take(&mut self) -> u32 {
        self.free.pop().unwrap_or_else(|| {
            self.next += 1;
            self.next - 1
        })
    }
}

struct CachedImage {
    slot: u32,
    revision: u64,
    bytes: usize,
    last_frame: u64,
}

struct CachedText {
    slot: u32,
    text: String,
    font: FontHandle,
    layout: [f32; TEXT_NUMBERS],
    last_frame: u64,
}

/// Everything that decides how a text is laid out, in the order that
/// `neolove_js_set_text` reads it.
const TEXT_NUMBERS: usize = 13;

fn text_layout(request: &TextRenderRequest) -> [f32; TEXT_NUMBERS] {
    [
        request.bounds.w,
        request.bounds.h,
        request.scale,
        request.min_scale,
        request.align_x as u32 as f32,
        request.align_y as u32 as f32,
        request.text_scale as u32 as f32,
        request.wrap as u32 as f32,
        request.padding_x,
        request.padding_y,
        request.line_spacing,
        request.letter_spacing,
        f32::from(request.font != FontHandle::Default),
    ]
}

/// The result of drawing a run of shapes in software, on a canvas of its own.
struct Chunk {
    slot: u32,
    /// Changes with the pixels, so that lists with old and new pixels differ.
    version: u32,
    /// What was drawn. Empty if it can't be compared.
    shapes: Vec<u32>,
}

#[derive(Default)]
pub(crate) struct WebCanvas {
    list: Vec<u32>,
    /// The list whose result the canvas shows. Empty if something else drew too.
    shown: Vec<u32>,
    drew_directly: bool,
    frame: u64,
    image_slots: Slots,
    /// By identity and the red, green and blue of the tint.
    images: HashMap<(usize, u32), CachedImage>,
    image_bytes: usize,
    text_slots: Slots,
    texts: HashMap<u64, CachedText>,
    chunks: Vec<Chunk>,
    used_chunks: usize,
    chunk_shapes: Vec<u32>,
}

impl WebCanvas {
    pub(crate) fn begin_frame(&mut self) {
        self.frame += 1;
        self.list.clear();
        self.used_chunks = 0;
        // Resizing clears the canvas, and a font that finished loading changes text.
        if unsafe { neolove_web_take_redraw() } != 0 {
            self.shown.clear();
        }
        self.drew_directly = false;
    }

    /// Draw what was added so far, before something else draws on the canvas.
    pub(crate) fn draw_directly(&mut self) {
        self.draw_list();
        self.list.clear();
        self.drew_directly = true;
    }

    fn draw_list(&self) {
        if !self.list.is_empty() {
            unsafe { neolove_web_draw_list(self.list.as_ptr(), self.list.len()) };
        }
    }

    pub(crate) fn end_frame(&mut self) {
        if self.drew_directly {
            self.draw_list();
            self.shown.clear();
        } else if self.list != self.shown {
            self.draw_list();
            std::mem::swap(&mut self.list, &mut self.shown);
        }
        self.free_unused();
    }

    fn floats(&mut self, values: impl IntoIterator<Item = f32>) {
        self.list.extend(values.into_iter().map(f32::to_bits));
    }

    pub(crate) fn clear(&mut self, color: Color) {
        self.list.extend([CLEAR, pack(color)]);
    }

    pub(crate) fn set_clip(&mut self, clip: Option<Rect>) {
        self.list.extend([CLIP, u32::from(clip.is_some())]);
        let Rect { x, y, w, h } = clip.unwrap_or_default();
        self.floats([x, y, w, h]);
    }

    /// Add a shape without a shader.
    pub(crate) fn add_shape(&mut self, command: &DrawCommand) {
        encode_shape(&mut self.list, command);
    }

    /// With antialiasing off the browser can't draw most shapes, but it can fill an
    /// opaque rectangle of whole pixels. False if the command isn't one.
    pub(crate) fn add_pixel_rect(&mut self, command: &DrawCommand, viewport: (u32, u32)) -> bool {
        let DrawCommand::Rect {
            x,
            y,
            w,
            h,
            rotation,
            color,
            shader: None,
            ..
        } = command
        else {
            return false;
        };
        if color.a != 255 || rotation.abs() > 0.0001 {
            return false;
        }
        let screen = [0, 0, viewport.0 as i32, viewport.1 as i32];
        let rect = Rect {
            x: *x,
            y: *y,
            w: *w,
            h: *h,
        };
        let [left, top, right, bottom] = renderer::covered_pixels(rect, screen);
        if right > left && bottom > top {
            self.list.extend([RECT, pack(*color)]);
            self.floats([left, top, right - left, bottom - top].map(|value| value as f32));
            self.floats([0.0; 3]);
        }
        true
    }

    pub(crate) fn add_image(&mut self, command: &DrawCommand) -> Result<(), String> {
        let DrawCommand::Image {
            image,
            dest,
            source,
            rotation,
            pivot,
            tint,
            filter,
            shader: None,
        } = command
        else {
            return Ok(());
        };
        let (identity, revision, pixels) = image
            .snapshot()
            .map_err(|error| error.to_string())?
            .into_parts();
        let (width, height) = pixels.dimensions();
        let source = source.unwrap_or(Rect {
            x: 0.0,
            y: 0.0,
            w: width as f32,
            h: height as f32,
        });
        if width == 0
            || height == 0
            || source.w <= 0.0
            || source.h <= 0.0
            || dest.w <= 0.0
            || dest.h <= 0.0
            || tint.a == 0
        {
            return Ok(());
        }

        let rgb = pack(*tint) & 0xff_ffff;
        let cached = self
            .images
            .entry((identity, rgb))
            .or_insert_with(|| CachedImage {
                slot: self.image_slots.take(),
                revision: !revision,
                bytes: 0,
                last_frame: 0,
            });
        cached.last_frame = self.frame;
        if cached.revision != revision {
            cached.revision = revision;
            self.image_bytes += pixels.as_raw().len();
            self.image_bytes -= std::mem::replace(&mut cached.bytes, pixels.as_raw().len());
            unsafe {
                neolove_web_set_image(cached.slot, pixels.as_raw().as_ptr(), width, height, rgb);
            }
        }
        let smoothing = match filter {
            TextureFilter::Nearest => 0,
            TextureFilter::Linear => 1,
            TextureFilter::Smooth => 2,
        };
        let slot = cached.slot;
        self.add_slot(slot, revision as u32, smoothing, tint.a);
        self.floats([source.x, source.y, source.w, source.h]);
        self.floats([dest.x, dest.y, dest.w, dest.h]);
        self.floats([*rotation, pivot.x, pivot.y]);
        Ok(())
    }

    fn add_slot(&mut self, slot: u32, version: u32, smoothing: u32, alpha: u8) {
        self.list
            .extend([IMAGE, slot, version, smoothing, u32::from(alpha)]);
    }

    pub(crate) fn add_text(&mut self, request: &TextRenderRequest) {
        if request.text.is_empty() || request.color.a == 0 {
            return;
        }
        let layout = text_layout(request);
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        request.text.hash(&mut hasher);
        request.font.hash(&mut hasher);
        layout.map(f32::to_bits).hash(&mut hasher);
        let mut key = hasher.finish();
        // Another text with the same hash moves this one to the next key.
        while self.texts.get(&key).is_some_and(|cached| {
            cached.text != request.text
                || cached.font != request.font
                || cached.layout.map(f32::to_bits) != layout.map(f32::to_bits)
        }) {
            key = key.wrapping_add(1);
        }
        let cached = self.texts.entry(key).or_insert_with(|| {
            let slot = self.text_slots.take();
            let c_string = |text: &str| CString::new(text.replace('\0', " ")).unwrap_or_default();
            let text = c_string(&request.text);
            let font_path = match &request.font {
                FontHandle::Default => CString::default(),
                FontHandle::Path(path) => c_string(path),
            };
            unsafe {
                neolove_web_set_text(slot, text.as_ptr(), font_path.as_ptr(), layout.as_ptr());
            }
            CachedText {
                slot,
                text: request.text.clone(),
                font: request.font.clone(),
                layout,
                last_frame: 0,
            }
        });
        cached.last_frame = self.frame;
        self.list.extend([TEXT, cached.slot, pack(request.color)]);
        self.floats([
            request.bounds.x,
            request.bounds.y,
            request.rotation,
            request.pivot.x,
            request.pivot.y,
        ]);
    }

    /// Draw commands in software and add the result. `draw` gets a renderer of the
    /// size of `bounds` and does the drawing, unless `shapes` are all there is and
    /// the previous frame had the same ones.
    pub(crate) fn add_software(
        &mut self,
        renderer: &mut SoftwareRenderer,
        bounds: DirtyBounds,
        shapes: Option<&[&DrawCommand]>,
        draw: impl FnOnce(&mut SoftwareRenderer) -> Result<(), String>,
    ) -> Result<(), String> {
        let DirtyBounds { x, y, w, h } = bounds;
        self.chunk_shapes.clear();
        if let Some(shapes) = shapes {
            self.chunk_shapes
                .extend([x, y, w, h, renderer.antialiasing() as u32]);
            let encoded = shapes
                .iter()
                .all(|shape| encode_shape(&mut self.chunk_shapes, shape));
            if !encoded {
                self.chunk_shapes.clear();
            }
        }
        if self.used_chunks == self.chunks.len() {
            self.chunks.push(Chunk {
                slot: self.image_slots.take(),
                version: 0,
                shapes: Vec::new(),
            });
        }
        let chunk = &mut self.chunks[self.used_chunks];
        self.used_chunks += 1;
        if chunk.shapes.is_empty() || chunk.shapes != self.chunk_shapes {
            std::mem::swap(&mut chunk.shapes, &mut self.chunk_shapes);
            chunk.version = chunk.version.wrapping_add(1);
            renderer.resize(w, h);
            renderer.clear_transparent();
            draw(renderer)?;
            renderer.unpremultiply();
            let pixels = renderer.pixels().as_ptr();
            unsafe { neolove_web_set_image(chunk.slot, pixels, w, h, 0xff_ffff) };
        }
        let (slot, version) = (chunk.slot, chunk.version);
        self.add_slot(slot, version, 0, 255);
        let [x, y, w, h] = [x, y, w, h].map(|value| value as f32);
        self.floats([0.0, 0.0, w, h, x, y, w, h, 0.0, 0.0, 0.0]);
        Ok(())
    }

    fn free_unused(&mut self) {
        let mut images: Vec<u32> = self
            .chunks
            .drain((self.used_chunks + SPARE_CHUNKS).min(self.chunks.len())..)
            .map(|chunk| chunk.slot)
            .collect();
        if self.image_bytes > SPARE_IMAGE_BYTES || self.images.len() > SPARE_IMAGES {
            // Oldest first, but never what is on the screen.
            let mut unused: Vec<_> = self
                .images
                .iter()
                .filter(|(_, image)| image.last_frame != self.frame)
                .map(|(key, image)| (image.last_frame, *key))
                .collect();
            unused.sort_unstable();
            for (_, key) in unused {
                if self.image_bytes <= SPARE_IMAGE_BYTES / 2 && self.images.len() <= SPARE_IMAGES / 2
                {
                    break;
                }
                if let Some(image) = self.images.remove(&key) {
                    self.image_bytes -= image.bytes;
                    images.push(image.slot);
                }
            }
        }
        if !images.is_empty() {
            unsafe { neolove_web_free_images(images.as_ptr(), images.len()) };
            self.image_slots.free.extend(images);
        }

        if self.texts.len() > SPARE_TEXTS {
            // Text that changes every frame leaves many that are never used again.
            let mut texts = Vec::new();
            self.texts.retain(|_, text| {
                let used = text.last_frame == self.frame;
                if !used {
                    texts.push(text.slot);
                }
                used
            });
            if !texts.is_empty() {
                unsafe { neolove_web_free_texts(texts.as_ptr(), texts.len()) };
                self.text_slots.free.extend(texts);
            }
        }
    }
}

fn pack(color: Color) -> u32 {
    u32::from_le_bytes([color.r, color.g, color.b, color.a])
}

fn encode_shape(list: &mut Vec<u32>, command: &DrawCommand) -> bool {
    let (kind, color, geometry): (_, _, &[f32]) = match command {
        DrawCommand::Rect {
            x,
            y,
            w,
            h,
            rotation,
            offset,
            color,
            shader: None,
        } => (
            RECT,
            color,
            &[*x, *y, *w, *h, *rotation, x + w * offset.x, y + h * offset.y],
        ),
        DrawCommand::RoundedRect {
            bounds: Rect { x, y, w, h },
            pivot,
            rotation,
            color,
            radius,
        } => (
            ROUNDED_RECT,
            color,
            &[*x, *y, *w, *h, *rotation, pivot.x, pivot.y, *radius],
        ),
        DrawCommand::Triangle {
            a,
            b,
            c,
            color,
            shader: None,
        } => (TRIANGLE, color, &[a.x, a.y, b.x, b.y, c.x, c.y]),
        DrawCommand::Circle {
            center,
            radius,
            color,
            shader: None,
        } => (CIRCLE, color, &[center.x, center.y, *radius]),
        _ => return false,
    };
    list.extend([kind, pack(*color)]);
    list.extend(geometry.iter().map(|value| value.to_bits()));
    true
}

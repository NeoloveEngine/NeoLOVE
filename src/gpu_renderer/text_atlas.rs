//! One texture for the small texts of a frame.
//!
//! A texture for each text means a draw for each, and an upload that waits for
//! the GPU whenever a text changes. Here texts share a texture, so neighbours
//! share a draw, and new ones are copied into it by the frame that shows them.

use super::{GPU_TEXTURE_IDLE_FRAMES, TextureKey, VulkanPresenter};
use image::RgbaImage;
use std::collections::HashMap;
use std::sync::Arc;
use vulkano::buffer::{Buffer, BufferCreateInfo, BufferUsage};
use vulkano::command_buffer::{
    AutoCommandBufferBuilder, BufferImageCopy, CopyBufferToImageInfo, PrimaryAutoCommandBuffer,
};
use vulkano::format::Format;
use vulkano::image::view::ImageView;
use vulkano::image::{Image, ImageCreateInfo, ImageSubresourceLayers, ImageUsage};
use vulkano::memory::allocator::{AllocationCreateInfo, MemoryTypeFilter};

/// Sides of the texture: the usual one, and the largest it grows to.
const SIZES: [u32; 2] = [1024, 2048];
/// Larger texts get a texture of their own.
const LARGEST: [u32; 2] = [768, 192];
/// A copy of the outermost pixels, as filters read one pixel further.
const BORDER: u32 = 1;

/// Where a text is within the texture, as left, top, right and bottom.
pub(super) type Place = [f32; 4];

struct Entry {
    place: Place,
    area: u64,
    last_used: u64,
}

/// A row of texts of about the same height.
struct Shelf {
    top: u32,
    height: u32,
    right: u32,
}

/// Which parts of the square are taken. Does not know the GPU.
struct Packer {
    size: u32,
    shelves: Vec<Shelf>,
    entries: HashMap<u64, Entry>,
    /// Pixels of the texts used in the frame `frame`.
    used: u64,
    frame: u64,
    /// Some text did not fit.
    full: bool,
}

impl Packer {
    fn new(size: u32) -> Self {
        Self { size, shelves: Vec::new(), entries: HashMap::new(), used: 0, frame: 0, full: false }
    }

    /// Start a frame. Says whether the texts must be packed anew, and how
    /// large the square should be then.
    fn begin(&mut self, frame: u64) -> Option<u32> {
        let used = std::mem::take(&mut self.used);
        self.frame = frame;
        if !std::mem::take(&mut self.full) {
            return None;
        }
        // Old texts are in the way, or there are too many for this size.
        let room = u64::from(self.size) * u64::from(self.size);
        if used * 2 < room {
            Some(self.size)
        } else {
            SIZES.into_iter().find(|size| *size > self.size)
        }
    }

    fn find(&mut self, text: u64) -> Option<Place> {
        let entry = self.entries.get_mut(&text)?;
        if std::mem::replace(&mut entry.last_used, self.frame) != self.frame {
            self.used += entry.area;
        }
        Some(entry.place)
    }

    /// Room for a new text of `size`: its place and its corner, without the
    /// border.
    fn add(&mut self, text: u64, size: [u32; 2]) -> Option<(Place, [u32; 2])> {
        let [width, height] = size.map(|side| side + BORDER * 2);
        // The lowest shelf that is high enough, unless it wastes a lot.
        let shelf = self
            .shelves
            .iter_mut()
            .filter(|shelf| shelf.height >= height && shelf.height <= height * 2 && self.size - shelf.right >= width)
            .min_by_key(|shelf| shelf.height);
        let shelf = match shelf {
            Some(shelf) => shelf,
            None => {
                let top = self.shelves.last().map_or(0, |shelf| shelf.top + shelf.height);
                // Round up, so that similar heights share shelves.
                let rounded = height.next_multiple_of(4).min(self.size - top);
                if rounded < height || width > self.size {
                    self.full = true;
                    return None;
                }
                self.shelves.push(Shelf { top, height: rounded, right: 0 });
                self.shelves.last_mut()?
            }
        };
        let corner = [shelf.right + BORDER, shelf.top + BORDER];
        shelf.right += width;
        let part = |value: u32| value as f32 / self.size as f32;
        let place = [part(corner[0]), part(corner[1]), part(corner[0] + size[0]), part(corner[1] + size[1])];
        let area = u64::from(width) * u64::from(height);
        self.used += area;
        self.entries.insert(text, Entry { place, area, last_used: self.frame });
        Some((place, corner))
    }
}

pub(super) struct TextAtlas {
    packer: Packer,
    texture: Option<(TextureKey, Arc<Image>)>,
    /// Texts the texture does not have yet.
    pixels: Vec<u8>,
    copies: Vec<BufferImageCopy>,
    /// Copies are recorded, but the GPU did not get them yet.
    recorded: bool,
}

impl Default for TextAtlas {
    fn default() -> Self {
        Self { packer: Packer::new(SIZES[0]), texture: None, pixels: Vec::new(), copies: Vec::new(), recorded: false }
    }
}

impl TextAtlas {
    pub(super) fn submitted(&mut self) {
        self.recorded = false;
    }

    /// Drop texts, and the texture too if its size changes.
    fn reset(&mut self, size: u32) -> Option<TextureKey> {
        let same = size == self.packer.size;
        let frame = self.packer.frame;
        self.packer = Packer::new(size);
        self.packer.frame = frame;
        self.pixels.clear();
        self.copies.clear();
        if same { None } else { self.texture.take().map(|(key, _)| key) }
    }

    /// Queue the pixels of a text with its border.
    fn queue(&mut self, rgba: &RgbaImage, corner: [u32; 2]) {
        let (width, height) = rgba.dimensions();
        let (full_width, full_height) = (width + BORDER * 2, height + BORDER * 2);
        self.copies.push(BufferImageCopy {
            buffer_offset: self.pixels.len() as u64,
            image_subresource: ImageSubresourceLayers {
                aspects: vulkano::image::ImageAspects::COLOR,
                mip_level: 0,
                array_layers: 0..1,
            },
            image_offset: [corner[0] - BORDER, corner[1] - BORDER, 0],
            image_extent: [full_width, full_height, 1],
            ..Default::default()
        });
        self.pixels.reserve((full_width * full_height * 4) as usize);
        let row_bytes = width as usize * 4;
        for y in 0..full_height {
            let y = y.saturating_sub(BORDER).min(height - 1) as usize;
            let row = &rgba.as_raw()[y * row_bytes..][..row_bytes];
            self.pixels.extend_from_slice(&row[..4]);
            self.pixels.extend_from_slice(row);
            self.pixels.extend_from_slice(&row[row_bytes - 4..]);
        }
    }
}

impl VulkanPresenter {
    pub(super) fn begin_text_atlas(&mut self) {
        let frame = self.frame_serial;
        let idle = self.text_atlas.texture.is_some()
            && self.text_atlas.packer.entries.values().all(|entry| {
                frame.wrapping_sub(entry.last_used) > GPU_TEXTURE_IDLE_FRAMES
            });
        let dropped = if idle {
            // Nothing shows text any more: give the memory back.
            self.text_atlas.reset(SIZES[0]);
            self.text_atlas.texture.take().map(|(key, _)| key)
        } else {
            let mut size = self.text_atlas.packer.begin(frame);
            if std::mem::take(&mut self.text_atlas.recorded) {
                // The last frame never reached the GPU, nor did its texts.
                size = size.or(Some(self.text_atlas.packer.size));
            }
            size.and_then(|size| self.text_atlas.reset(size))
        };
        self.text_atlas.packer.frame = frame;
        if let Some(key) = dropped {
            self.texture_cache.remove(&key);
        }
    }

    /// The texture with a text and where it is there. `None` if the text needs
    /// a texture of its own.
    pub(super) fn place_text(&mut self, text: u64, rgba: &RgbaImage) -> Result<Option<(TextureKey, Place)>, String> {
        if let Some((key, _)) = self.text_atlas.texture
            && let Some(place) = self.text_atlas.packer.find(text)
        {
            return Ok(Some((key, place)));
        }
        let (width, height) = rgba.dimensions();
        if width == 0 || height == 0 || width > LARGEST[0] || height > LARGEST[1] {
            return Ok(None);
        }
        let key = match self.text_atlas.texture {
            Some((key, _)) => key,
            None => {
                let size = self.text_atlas.packer.size;
                let image = Image::new(
                    self.memory_allocator.clone(),
                    ImageCreateInfo {
                        format: Format::R8G8B8A8_UNORM,
                        extent: [size, size, 1],
                        usage: ImageUsage::TRANSFER_DST | ImageUsage::SAMPLED,
                        ..Default::default()
                    },
                    AllocationCreateInfo {
                        memory_type_filter: MemoryTypeFilter::PREFER_DEVICE,
                        ..Default::default()
                    },
                )
                .map_err(|error| error.to_string())?;
                let key = self.allocate_texture_key();
                let view = ImageView::new_default(image.clone()).map_err(|error| error.to_string())?;
                self.cache_texture_view(key, 0, true, view)?;
                self.text_atlas.texture = Some((key, image));
                key
            }
        };
        let Some((place, corner)) = self.text_atlas.packer.add(text, [width, height]) else {
            return Ok(None);
        };
        self.text_atlas.queue(rgba, corner);
        Ok(Some((key, place)))
    }

    /// Record the copy of new texts, before anything draws them.
    pub(super) fn upload_text_atlas(
        &mut self,
        builder: &mut AutoCommandBufferBuilder<PrimaryAutoCommandBuffer>,
    ) -> Result<(), String> {
        let Some((_, image)) = &self.text_atlas.texture else { return Ok(()) };
        if self.text_atlas.copies.is_empty() {
            return Ok(());
        }
        let buffer = Buffer::new_slice::<u8>(
            self.memory_allocator.clone(),
            BufferCreateInfo { usage: BufferUsage::TRANSFER_SRC, ..Default::default() },
            AllocationCreateInfo {
                memory_type_filter: MemoryTypeFilter::PREFER_HOST | MemoryTypeFilter::HOST_SEQUENTIAL_WRITE,
                ..Default::default()
            },
            self.text_atlas.pixels.len() as u64,
        )
        .map_err(|error| format!("text upload allocation failed: {error}"))?;
        buffer
            .write()
            .map_err(|error| format!("text upload failed: {error}"))?
            .copy_from_slice(&self.text_atlas.pixels);
        let mut copy = CopyBufferToImageInfo::buffer_image(buffer, image.clone());
        copy.regions = self.text_atlas.copies.drain(..).collect();
        self.text_atlas.pixels.clear();
        self.text_atlas.recorded = true;
        builder.copy_buffer_to_image(copy).map_err(|error| format!("text upload failed: {error}"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_never_overlap_and_old_ones_make_way() {
        let mut rng = crate::rng::Rng::from_seed(3);
        let mut packer = Packer::new(256);
        let mut taken: Vec<[u32; 4]> = Vec::new();
        let mut resets = 0;
        for frame in 1..400u64 {
            if let Some(size) = packer.begin(frame) {
                assert_eq!(size, 256, "texts in use fit, so it does not grow");
                packer = Packer::new(size);
                packer.frame = frame;
                taken.clear();
                resets += 1;
            }
            // Three that stay, and one new text in every frame.
            for text in [1, 2, 3, 1000 + frame] {
                if packer.find(text).is_some() {
                    continue;
                }
                let size = [1 + (rng.next_u64() % 60) as u32, 1 + (rng.next_u64() % 30) as u32];
                let Some((place, corner)) = packer.add(text, size) else { continue };
                let area = [corner[0] - 1, corner[1] - 1, corner[0] + size[0] + 1, corner[1] + size[1] + 1];
                assert!(area[2] <= 256 && area[3] <= 256);
                assert!(taken.iter().all(|other| {
                    area[0] >= other[2] || other[0] >= area[2] || area[1] >= other[3] || other[1] >= area[3]
                }));
                assert_eq!(place[2] * 256.0, (corner[0] + size[0]) as f32);
                taken.push(area);
            }
        }
        assert!(resets > 3 && resets < 40, "{resets}");
    }

    #[test]
    fn too_many_texts_at_once_ask_for_a_larger_square() {
        let mut packer = Packer::new(SIZES[0]);
        packer.begin(1);
        let mut text = 0;
        while packer.add(text, [100, 30]).is_some() {
            text += 1;
        }
        assert!(text > 250, "{text}");
        assert_eq!(packer.begin(2), Some(SIZES[1]));
        assert_eq!(packer.begin(3), None);
    }

    #[test]
    fn the_border_repeats_the_edge() {
        let mut atlas = TextAtlas::default();
        let rgba = RgbaImage::from_fn(2, 1, |x, _| image::Rgba([x as u8 + 1; 4]));
        atlas.queue(&rgba, [5, 9]);
        let row = [1, 1, 2, 2].map(|value: u8| [value; 4]).concat();
        assert_eq!(atlas.pixels, row.repeat(3));
        assert_eq!((atlas.copies[0].image_offset, atlas.copies[0].image_extent), ([4, 8, 0], [4, 3, 1]));
    }
}

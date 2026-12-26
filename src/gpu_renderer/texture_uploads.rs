//! Brings images to the GPU.
//!
//! The frame that shows an image also copies it, so a changed image doesn't
//! make the CPU wait for the GPU.
use super::*;

/// The pixels of `hdri::HdrImage`. Every Vulkan device can filter it.
pub(super) const HDR_FORMAT: Format = Format::E5B9G9R9_UFLOAT_PACK32;

/// Copies that no frame has made yet. Many images at once, like those of a
/// loading screen, are copied right away when they take more memory than this.
const PENDING_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Default)]
pub(super) struct PendingUploads {
    copies: Vec<CopyBufferToImageInfo>,
    bytes: u64,
}

impl PendingUploads {
    /// The GPU got the frame that has the copies.
    pub(super) fn submitted(&mut self) {
        self.copies.clear();
        self.bytes = 0;
    }

    pub(super) fn record(
        &self,
        builder: &mut AutoCommandBufferBuilder<PrimaryAutoCommandBuffer>,
    ) -> Result<(), String> {
        for copy in &self.copies {
            builder
                .copy_buffer_to_image(copy.clone())
                .map_err(|error| format!("texture upload failed: {error}"))?;
        }
        Ok(())
    }
}

impl VulkanPresenter {
    pub(super) fn upload_rgba_texture(
        &mut self,
        key: TextureKey,
        revision: u64,
        rgba: &RgbaImage,
    ) -> Result<TextureKey, String> {
        self.upload_texture_levels(key, revision, &[rgba])
    }

    /// Uploads an image of the game. Transparent texels get their neighbours'
    /// colors, so filtering never pulls a dark halo into a sprite edge. With
    /// `mipmaps` it has the alpha-weighted mip chain for
    /// `TextureFilter::Smooth`; other samplers only read level 0.
    pub(super) fn upload_sprite_texture(
        &mut self,
        key: TextureKey,
        revision: u64,
        mut rgba: RgbaImage,
        mipmaps: bool,
    ) -> Result<TextureKey, String> {
        if mipmaps && rgba.width() > 0 && rgba.height() > 0 {
            let levels = crate::texture_quality::build_mip_chain(&rgba);
            return self.upload_texture_levels(key, revision, &levels.iter().collect::<Vec<_>>());
        }
        crate::texture_quality::bleed_transparent_edges(&mut rgba);
        self.upload_texture_levels(key, revision, &[&rgba])
    }

    /// Queues the copy of an image and its smaller versions.
    fn upload_texture_levels(
        &mut self,
        key: TextureKey,
        revision: u64,
        levels: &[&RgbaImage],
    ) -> Result<TextureKey, String> {
        let has_alpha = levels[0].pixels().any(|pixel| pixel[3] < 255);
        let levels: Vec<_> = levels
            .iter()
            .map(|level| (level.width(), level.height(), level.as_raw().as_slice()))
            .collect();
        self.upload_levels(key, revision, has_alpha, Format::R8G8B8A8_UNORM, &levels)
    }

    /// A sky, and the level that the roughest materials reflect if it is light
    /// rather than display colours.
    pub(super) fn texture_for_panorama(
        &mut self,
        image: &ImageHandle,
    ) -> Result<(TextureKey, Option<f32>), String> {
        let Some(hdr) = image.hdr() else {
            return Ok((self.texture_for_image(image)?, None));
        };
        let limit = self.device.physical_device().properties().max_image_dimension2_d;
        let last = hdr.roughest_level() + 1;
        let first = (0..last)
            .find(|&index| hdr.level(index).width as u32 <= limit)
            .unwrap_or(last);
        let level = (last - first) as f32 - 1.0;
        let id = image.id().map_err(|error| error.to_string())?;
        let known = self.hdr_textures.get(&id).map(|(key, _)| *key);
        let key = match known.filter(|key| self.texture_cache.contains_key(key)) {
            Some(key) => key,
            None => {
                let key = self.allocate_texture_key();
                let levels: Vec<_> = (first..=last)
                    .map(|index| {
                        let level = hdr.level(index);
                        (level.width as u32, level.height as u32, bytemuck::cast_slice(&level.pixels))
                    })
                    .collect();
                self.upload_levels(key, 0, false, HDR_FORMAT, &levels)?
            }
        };
        self.hdr_textures.insert(id, (key, self.frame_serial));
        Ok((key, Some(level)))
    }

    /// Every level is its width, height and pixels.
    fn upload_levels(
        &mut self,
        key: TextureKey,
        revision: u64,
        has_alpha: bool,
        format: Format,
        levels: &[(u32, u32, &[u8])],
    ) -> Result<TextureKey, String> {
        let extent = [levels[0].0.max(1), levels[0].1.max(1), 1];
        let mip_levels = levels.len() as u32;
        let usage = ImageUsage::TRANSFER_DST | ImageUsage::SAMPLED;
        // Frames follow each other on the GPU, so the last one is done with an
        // image before this copy changes it.
        let reused = self.texture_cache.get_mut(&key).filter(|cached| {
            let image = cached.view.image();
            image.extent() == extent
                && image.mip_levels() == mip_levels
                && image.format() == format
                && image.usage() == usage
        });
        let image = if let Some(cached) = reused {
            (cached.revision, cached.has_alpha) = (revision, has_alpha);
            cached.view.image().clone()
        } else {
            let image = Image::new(
                self.memory_allocator.clone(),
                ImageCreateInfo {
                    format,
                    extent,
                    mip_levels,
                    usage,
                    ..Default::default()
                },
                AllocationCreateInfo {
                    memory_type_filter: MemoryTypeFilter::PREFER_DEVICE,
                    ..Default::default()
                },
            )
            .map_err(|e| e.to_string())?;
            let view = ImageView::new_default(image.clone()).map_err(|e| e.to_string())?;
            self.cache_texture_view(key, revision, has_alpha, view)?;
            image
        };

        let bytes = levels.iter().map(|level| level.2.len() as u64).sum::<u64>();
        if bytes == 0 {
            return Ok(key);
        }
        let upload = Buffer::new_slice::<u8>(
            self.memory_allocator.clone(),
            BufferCreateInfo { usage: BufferUsage::TRANSFER_SRC, ..Default::default() },
            AllocationCreateInfo {
                memory_type_filter: MemoryTypeFilter::PREFER_HOST
                    | MemoryTypeFilter::HOST_SEQUENTIAL_WRITE,
                ..Default::default()
            },
            bytes,
        )
        .map_err(|e| e.to_string())?;
        let mut copy = CopyBufferToImageInfo::buffer_image(upload.clone(), image.clone());
        copy.regions.clear();
        {
            let mut mapped = upload.write().map_err(|e| e.to_string())?;
            let mut offset = 0;
            for (mip_level, &(width, height, pixels)) in levels.iter().enumerate() {
                mapped[offset..offset + pixels.len()].copy_from_slice(pixels);
                copy.regions.push(BufferImageCopy {
                    buffer_offset: offset as u64,
                    image_subresource: ImageSubresourceLayers {
                        aspects: ImageAspects::COLOR,
                        mip_level: mip_level as u32,
                        array_layers: 0..1,
                    },
                    image_extent: [width, height, 1],
                    ..Default::default()
                });
                offset += pixels.len();
            }
        }
        let pending = &mut self.pending_uploads;
        // Only the newest pixels of an image matter.
        pending.copies.retain(|other| other.dst_image != image);
        pending.copies.push(copy);
        pending.bytes += bytes;
        if pending.bytes > PENDING_BYTES {
            self.upload_pending_now()?;
        }
        Ok(key)
    }

    fn upload_pending_now(&mut self) -> Result<(), String> {
        let mut builder = AutoCommandBufferBuilder::primary(
            &self.command_buffer_allocator,
            self.queue.queue_family_index(),
            CommandBufferUsage::OneTimeSubmit,
        )
        .map_err(|e| e.to_string())?;
        self.pending_uploads.record(&mut builder)?;
        let command_buffer = builder.build().map_err(|e| e.to_string())?;
        // A reused image can still be in use by the last frame.
        self.wait_for_previous_submission()?;
        sync::now(self.device.clone())
            .then_execute(self.queue.clone(), command_buffer)
            .map_err(|e| e.to_string())?
            .then_signal_fence_and_flush()
            .map_err(|e| e.to_string())?
            .wait(None)
            .map_err(|e| e.to_string())?;
        self.pending_uploads.submitted();
        Ok(())
    }
}

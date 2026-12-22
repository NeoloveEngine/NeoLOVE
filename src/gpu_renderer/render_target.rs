//! Render-to-texture through the game's complete frame graph. No readback,
//! second renderer, or separate material/lighting implementation.
use super::*;

pub(super) struct RenderTarget {
    extent: [u32; 2],
    hdr_framebuffer: Arc<Framebuffer>,
    hdr_view: Arc<ImageView>,
    present_framebuffers: Vec<Arc<Framebuffer>>,
    bloom_framebuffers: [Arc<Framebuffer>; 2],
    bloom_views: [Arc<ImageView>; 2],
    bloom_extent: [u32; 2],
    effect_targets: Option<screen_effects::EffectTargets>,
    output: Arc<ImageView>,
    texture: TextureKey,
}

impl RenderTarget {
    fn new(presenter: &mut VulkanPresenter, extent: [u32; 2]) -> Result<Self, String> {
        let (hdr_framebuffer, hdr_view) = VulkanPresenter::create_hdr_framebuffer(
            presenter.render_pass.clone(),
            presenter.memory_allocator.clone(),
            [extent[0], extent[1], 1],
            presenter.msaa_samples,
        )?;
        let image = Image::new(
            presenter.memory_allocator.clone(),
            ImageCreateInfo {
                format: presenter.swapchain.image_format(),
                extent: [extent[0], extent[1], 1],
                usage: ImageUsage::COLOR_ATTACHMENT | ImageUsage::SAMPLED,
                ..Default::default()
            },
            AllocationCreateInfo {
                memory_type_filter: MemoryTypeFilter::PREFER_DEVICE,
                ..Default::default()
            },
        )
        .map_err(|error| error.to_string())?;
        let output = ImageView::new_default(image).map_err(|error| error.to_string())?;
        let framebuffer = Framebuffer::new(
            presenter.offscreen_render_pass.clone(),
            FramebufferCreateInfo {
                attachments: vec![output.clone()],
                ..Default::default()
            },
        )
        .map_err(|error| error.to_string())?;
        let bloom_extent = VulkanPresenter::bloom_extent(extent[0], extent[1]);
        let (bloom_framebuffers, bloom_views) = VulkanPresenter::create_bloom_targets(
            presenter.bloom_render_pass.clone(),
            presenter.memory_allocator.clone(),
            bloom_extent,
        )?;
        let texture = presenter.allocate_texture_key();
        Ok(Self {
            extent,
            hdr_framebuffer,
            hdr_view,
            present_framebuffers: vec![framebuffer],
            bloom_framebuffers,
            bloom_views,
            bloom_extent,
            effect_targets: None,
            output,
            texture,
        })
    }

    fn exchange(&mut self, presenter: &mut VulkanPresenter) {
        std::mem::swap(&mut self.hdr_framebuffer, &mut presenter.hdr_framebuffer);
        std::mem::swap(&mut self.hdr_view, &mut presenter.hdr_view);
        std::mem::swap(
            &mut self.present_framebuffers,
            &mut presenter.present_framebuffers,
        );
        std::mem::swap(
            &mut self.bloom_framebuffers,
            &mut presenter.bloom_framebuffers,
        );
        std::mem::swap(&mut self.bloom_views, &mut presenter.bloom_views);
        std::mem::swap(&mut self.bloom_extent, &mut presenter.bloom_extent);
        std::mem::swap(&mut self.effect_targets, &mut presenter.effect_targets);
    }
}

impl VulkanPresenter {
    pub(crate) fn render_to_texture(
        &mut self,
        image: &ImageHandle,
        platform: &SharedPlatformState,
        state: &SharedRenderState,
        physical: [u32; 2],
        logical: [u32; 2],
    ) -> Result<(), String> {
        let id = image.id().map_err(|error| error.to_string())?;
        let extent = physical.map(|value| value.max(1));
        let mut target = match self.offscreen_targets.remove(&id) {
            Some(target) if target.extent == extent => target,
            Some(old) => {
                self.texture_cache.remove(&old.texture);
                RenderTarget::new(self, extent)?
            }
            None => RenderTarget::new(self, extent)?,
        };
        target.exchange(self);
        let capture = self.capture_enabled;
        self.capture_enabled = false;
        let result = self.render_frame(
            platform, state, extent[0], extent[1], logical[0], logical[1], false, None,
        );
        self.capture_enabled = capture;
        target.exchange(self);
        // Restore the window's targets even on an error. The next frame can
        // report the error without presenting a viewport-sized swapchain.
        if result.is_ok() {
            let layout = self.pipeline.layout().set_layouts()[0].clone();
            let descriptor = |sampler| {
                PersistentDescriptorSet::new(
                    &self.descriptor_set_allocator,
                    layout.clone(),
                    [
                        WriteDescriptorSet::image_view(0, target.output.clone()),
                        WriteDescriptorSet::sampler(1, sampler),
                    ],
                    [],
                )
                .map_err(|error| error.to_string())
            };
            let cached = CachedTexture {
                revision: image.revision().map_err(|error| error.to_string())?,
                has_alpha: true,
                view: target.output.clone(),
                descriptor_nearest: descriptor(self.nearest_sampler.clone())?,
                descriptor_linear: descriptor(self.linear_sampler.clone())?,
                // Render targets have a single level, so smooth sampling is
                // plain bilinear here.
                descriptor_smooth: descriptor(self.smooth_sampler.clone())?,
            };
            self.texture_cache.insert(target.texture, cached);
            self.image_cache_keys.insert(id, target.texture);
            self.image_cache_last_used.insert(id, self.frame_serial);
        }
        self.offscreen_targets.insert(id, target);
        result
    }
}

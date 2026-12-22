//! Mipmaps for software 3D texture sampling.
//!
//! The software rasterizer samples nearest texels. Without mipmaps, detailed
//! textures (bricks, grass, planks) shimmer into noise once a surface is far
//! enough away that one pixel spans many texels. Box-filtered levels are
//! built once per image and shared by every raster lane, and each pixel picks
//! the level that matches its texel footprint, like GPU trilinear sampling
//! without the blend between levels.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock, RwLock, Weak};

use image::RgbaImage;

/// Images smaller than this on both axes sample their only level.
const MIN_MIPPED_SIZE: u32 = 32;
/// Stale entries are swept once the cache grows past this.
const SWEEP_AT: usize = 512;

/// Level 0 is the original image; each next level halves both axes.
pub(crate) struct MipChain {
    levels: Vec<Arc<RgbaImage>>,
}

type Cache = RwLock<HashMap<usize, (Weak<RgbaImage>, Arc<MipChain>)>>;

fn cache() -> &'static Cache {
    static CACHE: OnceLock<Cache> = OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

fn downsample(image: &RgbaImage) -> RgbaImage {
    let width = (image.width() / 2).max(1);
    let height = (image.height() / 2).max(1);
    RgbaImage::from_fn(width, height, |x, y| {
        let x0 = (x * 2).min(image.width() - 1);
        let y0 = (y * 2).min(image.height() - 1);
        let x1 = (x0 + 1).min(image.width() - 1);
        let y1 = (y0 + 1).min(image.height() - 1);
        let mut sum = [0u32; 4];
        for (sx, sy) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
            for (channel, value) in image.get_pixel(sx, sy).0.iter().enumerate() {
                sum[channel] += *value as u32;
            }
        }
        image::Rgba(sum.map(|value| ((value + 2) / 4) as u8))
    })
}

impl MipChain {
    fn build(image: Arc<RgbaImage>) -> Self {
        let mut levels = vec![image];
        while let Some(last) = levels.last() {
            if last.width() <= 1 && last.height() <= 1 {
                break;
            }
            if last.width() < MIN_MIPPED_SIZE && last.height() < MIN_MIPPED_SIZE {
                break;
            }
            let next = downsample(last);
            levels.push(Arc::new(next));
        }
        Self { levels }
    }

    /// Whether any level beyond the original exists.
    pub(crate) fn has_levels(&self) -> bool {
        self.levels.len() > 1
    }

    /// The larger side of the original image, in texels.
    pub(crate) fn size(&self) -> f32 {
        let base = &self.levels[0];
        base.width().max(base.height()) as f32
    }

    /// Sample with a footprint given in UV units per pixel.
    pub(crate) fn sample(&self, uv: [f32; 2], uv_per_pixel: f32) -> [f32; 4] {
        let texels = uv_per_pixel * self.size();
        // Switch levels a little late so close surfaces stay crisp.
        let level = if texels > 1.0 && texels.is_finite() {
            (texels.log2() - 0.25).max(0.0).round() as usize
        } else {
            0
        };
        let image = &self.levels[level.min(self.levels.len() - 1)];
        super::sample_software_texture(image, uv)
    }
}

/// The shared mip chain for an image, built on first use.
pub(crate) fn mips_for(image: &Arc<RgbaImage>) -> Arc<MipChain> {
    let key = Arc::as_ptr(image) as usize;
    if let Ok(cache) = cache().read()
        && let Some((weak, chain)) = cache.get(&key)
        && weak
            .upgrade()
            .is_some_and(|alive| Arc::ptr_eq(&alive, image))
    {
        return chain.clone();
    }
    let chain = Arc::new(MipChain::build(image.clone()));
    if let Ok(mut cache) = cache().write() {
        if cache.len() >= SWEEP_AT {
            cache.retain(|_, (weak, _)| weak.strong_count() > 0);
        }
        cache.insert(key, (Arc::downgrade(image), chain.clone()));
    }
    chain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distant_pixels_sample_averaged_levels() {
        // A one-texel checkerboard averages to grey once minified.
        let image = Arc::new(RgbaImage::from_fn(64, 64, |x, y| {
            if (x + y) % 2 == 0 {
                image::Rgba([255, 255, 255, 255])
            } else {
                image::Rgba([0, 0, 0, 255])
            }
        }));
        let chain = mips_for(&image);
        assert!(chain.has_levels());
        let near = chain.sample([0.3, 0.3], 1.0 / 64.0);
        assert!(near[0] == 0.0 || near[0] == 1.0, "close pixels stay crisp");
        let far = chain.sample([0.3, 0.3], 8.0 / 64.0);
        assert!((far[0] - 0.5).abs() < 0.05, "far pixels average: {far:?}");
        // The same image reuses its chain.
        assert!(Arc::ptr_eq(&chain, &mips_for(&image)));
    }
}

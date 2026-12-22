//! A generated sky: sun, haze, clouds and stars, drawn into a panorama.
//!
//! Every renderer already shows panoramas and lights surfaces with them, so
//! they all get the same sky, and pay for it only when a setting changes.

use crate::assets::ImageHandle;
use crate::platform::Color;
use crate::render3d::Vec3;
use image::RgbaImage;

const WIDTH: usize = 1024;
const HEIGHT: usize = 512;
/// The sun's direction is rounded to this many steps a unit, about a third of
/// a degree, so a slowly moving sun doesn't redraw the sky every frame.
const SUN_STEPS: f32 = 180.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Sky3D {
    /// Put the sun where the scene's first directional light shines from.
    pub sun_from_light: bool,
    /// Degrees above the horizon, when no light decides.
    pub sun_elevation: f32,
    /// Degrees around the horizon: 0 is -Z, 90 is +X.
    pub sun_azimuth: f32,
    /// Diameter in degrees. 0 hides the disc.
    pub sun_size: f32,
    /// The daytime sky straight up.
    pub color: Color,
    pub ground: Color,
    pub haze: f32,
    pub clouds: f32,
    pub stars: f32,
}

impl Default for Sky3D {
    fn default() -> Self {
        Self {
            sun_from_light: true,
            sun_elevation: 35.0,
            sun_azimuth: 30.0,
            sun_size: 2.5,
            color: Color::rgba(52, 104, 190, 255),
            ground: Color::rgba(94, 88, 80, 255),
            haze: 0.3,
            clouds: 0.35,
            stars: 1.0,
        }
    }
}

impl Sky3D {
    fn sanitized(self) -> Self {
        let defaults = Self::default();
        let number = |value: f32, default: f32, min: f32, max: f32| {
            if value.is_finite() {
                value.clamp(min, max)
            } else {
                default
            }
        };
        Self {
            sun_elevation: number(self.sun_elevation, defaults.sun_elevation, -90.0, 90.0),
            sun_azimuth: number(self.sun_azimuth, defaults.sun_azimuth, -1.0e6, 1.0e6),
            sun_size: number(self.sun_size, defaults.sun_size, 0.0, 45.0),
            haze: number(self.haze, defaults.haze, 0.0, 1.0),
            clouds: number(self.clouds, defaults.clouds, 0.0, 1.0),
            stars: number(self.stars, defaults.stars, 0.0, 1.0),
            ..self
        }
    }

    /// The direction towards the sun. `light` is where the scene's directional
    /// light shines to.
    fn sun(&self, light: Option<Vec3>) -> Vec3 {
        if self.sun_from_light
            && let Some(light) = light
            && light.length_squared() > 0.0001
        {
            return Vec3::new(-light.x, -light.y, -light.z).normalized();
        }
        let (elevation, azimuth) = (
            self.sun_elevation.to_radians(),
            self.sun_azimuth.to_radians(),
        );
        Vec3::new(
            azimuth.sin() * elevation.cos(),
            elevation.sin(),
            -azimuth.cos() * elevation.cos(),
        )
    }
}

/// The last sky drawn, kept until something about it changes.
#[derive(Default)]
pub(crate) struct SkyCache {
    drawn: Option<(Sky3D, [i32; 3], ImageHandle)>,
}

impl SkyCache {
    pub(crate) fn image(&mut self, sky: Sky3D, light: Option<Vec3>) -> ImageHandle {
        let mut sky = sky.sanitized();
        let sun = sky.sun(light);
        let steps = [sun.x, sun.y, sun.z].map(|axis| (axis * SUN_STEPS).round() as i32);
        // Where the sun is said to be doesn't matter while a light decides.
        (sky.sun_from_light, sky.sun_elevation, sky.sun_azimuth) = (false, 0.0, 0.0);
        if let Some((drawn, at, image)) = &self.drawn
            && *drawn == sky
            && *at == steps
        {
            return image.clone();
        }
        let sun = Vec3::new(steps[0] as f32, steps[1] as f32, steps[2] as f32).normalized();
        let panorama = draw(&sky, sun, WIDTH, HEIGHT);
        let image = match self.drawn.take() {
            // Renderers keep one texture for one image, so reuse it.
            Some((_, _, image)) if image.replace_rgba_image(panorama.clone()).is_ok() => image,
            _ => ImageHandle::from_rgba_image(panorama),
        };
        self.drawn = Some((sky, steps, image.clone()));
        image
    }
}

fn ease(low: f32, high: f32, value: f32) -> f32 {
    let t = ((value - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: [f32; 3], b: [f32; 3], amount: f32) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * amount)
}

fn unit(color: Color) -> [f32; 3] {
    [color.r, color.g, color.b].map(|channel| f32::from(channel) / 255.0)
}

/// Smooth noise from 0 to 1.
fn noise(x: f32, y: f32, layer: i32) -> f32 {
    let (left, top) = (x.floor(), y.floor());
    let (fx, fy) = (ease(0.0, 1.0, x - left), ease(0.0, 1.0, y - top));
    let at =
        |dx: i32, dy: i32| crate::post_process::random(left as i32 + dx, top as i32 + dy, layer);
    let upper = at(0, 0) + (at(1, 0) - at(0, 0)) * fx;
    let lower = at(0, 1) + (at(1, 1) - at(0, 1)) * fx;
    upper + (lower - upper) * fy
}

/// What a whole sky has in common.
struct Palette {
    sun: Vec3,
    zenith: [f32; 3],
    horizon: [f32; 3],
    ground: [f32; 3],
    sunlight: [f32; 3],
    /// 0 at night, 1 by day.
    day: f32,
    /// 1 while the sun is at the horizon.
    dusk: f32,
}

impl Palette {
    fn new(sky: &Sky3D, sun: Vec3) -> Self {
        let day = ease(-0.18, 0.2, sun.y);
        let dusk = (-(sun.y / 0.22).powi(2)).exp();
        let zenith = unit(sky.color);
        let pale = mix(zenith, [0.83, 0.9, 0.97], 0.72 + 0.2 * sky.haze);
        let light = 0.12 + 0.88 * day;
        Self {
            sun,
            zenith: mix([0.012, 0.018, 0.05], zenith.map(|c| c * light), day),
            horizon: mix([0.04, 0.055, 0.11], pale.map(|c| c * light), day),
            ground: mix(
                [0.015, 0.018, 0.03],
                unit(sky.ground).map(|c| c * light),
                day,
            ),
            sunlight: mix([1.0, 0.97, 0.9], [1.0, 0.55, 0.25], dusk),
            day,
            dusk,
        }
    }
}

fn sky_color(sky: &Sky3D, palette: &Palette, direction: Vec3) -> [f32; 3] {
    let sun = palette.sun;
    let up = direction.y;
    let toward = (direction.x * sun.x + up * sun.y + direction.z * sun.z).clamp(-1.0, 1.0);
    // Thicker air near the horizon.
    let air = (1.0 - up.max(0.0)).powf(7.0 - 4.5 * sky.haze);
    let mut color = mix(palette.zenith, palette.horizon, air);

    // The horizon under a low sun burns; the rest of it only warms up.
    let side = ease(-0.4, 1.0, toward);
    let glow = palette.dusk * air * (0.25 + 0.75 * side);
    color = mix(color, [0.98, 0.5, 0.24], glow * 0.85);

    if up > 0.0 && sky.stars > 0.0 && palette.day < 1.0 {
        let cell = [direction.x, up, direction.z].map(|axis| (axis * 190.0).floor() as i32);
        let star = crate::post_process::random(cell[0], cell[1], cell[2]);
        if star > 0.9985 {
            let bright = (star - 0.9985) / 0.0015 * sky.stars * (1.0 - palette.day) * (1.0 - air);
            color = color.map(|channel| channel + bright);
        }
    }

    let visible = ease(-0.12, 0.02, sun.y);
    let halo = toward.max(0.0);
    let shine = (halo.powf(350.0) * 0.55 + halo.powi(24) * (0.1 + 0.25 * sky.haze)) * visible;
    color = std::array::from_fn(|i| color[i] + palette.sunlight[i] * shine);
    let radius = (sky.sun_size * 0.5).to_radians();
    if radius > 0.0 {
        let away = toward.acos();
        let disc = 1.0 - ease(radius * 0.85, radius * 1.15 + 0.002, away);
        color = mix(color, palette.sunlight.map(|c| c * 1.4), disc * visible);
    }

    if sky.clouds > 0.0 && up > 0.0 {
        // A flat layer overhead, so clouds shrink towards the horizon.
        let scale = 1.6 / (up + 0.12);
        let (x, y) = (direction.x * scale, direction.z * scale);
        let puffs = |x: f32, y: f32| {
            noise(x, y, 1) * 0.52
                + noise(x * 2.1, y * 2.1, 2) * 0.27
                + noise(x * 4.3, y * 4.3, 3) * 0.14
                + noise(x * 8.9, y * 8.9, 4) * 0.07
        };
        let edge = 0.78 - 0.6 * sky.clouds;
        let thickness = puffs(x, y);
        let cover = ease(edge, edge + 0.2, thickness) * ease(0.0, 0.16, up);
        if cover > 0.0 {
            // Denser parts, and the side away from the sun, are darker.
            let behind = puffs(x + sun.x * 0.25, y + sun.z * 0.25);
            let shade = (0.98 - (behind - edge).max(0.0) * 0.75).clamp(0.5, 1.0);
            let lit = mix([0.05, 0.06, 0.09], [1.0, 1.0, 1.0], palette.day);
            let warm = mix(lit, [1.0, 0.62, 0.42], palette.dusk * (0.35 + 0.45 * side));
            color = mix(color, warm.map(|c| c * shade), cover * 0.92);
        }
    }

    // The ground fades in just below the horizon.
    mix(
        color,
        palette.ground,
        ease(0.0, -0.06 - 0.12 * sky.haze, up),
    )
}

fn draw(sky: &Sky3D, sun: Vec3, width: usize, height: usize) -> RgbaImage {
    let palette = Palette::new(sky, sun);
    let columns: Vec<(f32, f32)> = (0..width)
        .map(|x| (((x as f32 + 0.5) / width as f32 - 0.5) * std::f32::consts::TAU).sin_cos())
        .collect();
    let mut pixels = vec![255; width * height * 4];
    crate::post_process::frame_bands(&mut pixels, width, |first, band| {
        for (row, line) in band.chunks_exact_mut(width * 4).enumerate() {
            // See `sample_panorama`, which reads this back.
            let latitude =
                (0.5 - ((first + row) as f32 + 0.5) / height as f32) * std::f32::consts::PI;
            let (y, level) = latitude.sin_cos();
            for (pixel, (z, x)) in line.chunks_exact_mut(4).zip(&columns) {
                let color = sky_color(sky, &palette, Vec3::new(x * level, y, z * level));
                for (channel, value) in pixel.iter_mut().zip(color) {
                    *channel = (value.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                }
            }
        }
    });
    RgbaImage::from_raw(width as u32, height as u32, pixels).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(sky: &Sky3D, sun: Vec3, direction: Vec3) -> [f32; 3] {
        let image = draw(sky, sun, 256, 128);
        let color = super::super::sample_panorama(&image, direction, 0.0);
        unit(color)
    }

    #[test]
    fn the_sun_shines_from_where_the_light_does() {
        let sky = Sky3D {
            clouds: 0.0,
            sun_size: 6.0,
            ..Default::default()
        };
        // A light shining down and towards +X comes from the upper -X side.
        let sun = sky.sun(Some(Vec3::new(1.0, -1.0, 0.0)));
        assert!(sun.x < -0.7 && sun.y > 0.7, "{sun:?}");
        let bright = at(&sky, sun, sun);
        let opposite = at(&sky, sun, Vec3::new(-sun.x, sun.y, -sun.z));
        assert!(bright.iter().all(|&channel| channel > 0.85), "{bright:?}");
        assert!(opposite[0] < 0.6, "{opposite:?}");

        // Without a light, the angles decide: 90 degrees is +X.
        let sky = Sky3D {
            sun_elevation: 0.0,
            sun_azimuth: 90.0,
            ..sky
        };
        assert!(sky.sun(None).x > 0.999);
        let sky = Sky3D {
            sun_from_light: false,
            ..sky
        };
        assert!(sky.sun(Some(Vec3::new(0.0, -1.0, 0.0))).x > 0.999);
    }

    #[test]
    fn nights_are_dark_and_bad_settings_are_harmless() {
        let up = Vec3::new(0.0, 1.0, 0.0);
        let sky = Sky3D {
            clouds: 0.0,
            stars: 0.0,
            ..Default::default()
        };
        let day = at(&sky, Vec3::new(0.0, 0.8, 0.6), up);
        let night = at(&sky, Vec3::new(0.0, -0.8, 0.6), up);
        assert!(day[2] > night[2] * 5.0, "{day:?} {night:?}");

        let broken = Sky3D {
            sun_elevation: f32::NAN,
            sun_size: f32::INFINITY,
            haze: -4.0,
            clouds: f32::NAN,
            ..Default::default()
        }
        .sanitized();
        assert_eq!(broken.sun_elevation, Sky3D::default().sun_elevation);
        assert_eq!((broken.haze, broken.clouds), (0.0, Sky3D::default().clouds));
    }

    #[test]
    fn an_unchanged_sky_is_drawn_once() {
        let mut cache = SkyCache::default();
        let light = Vec3::new(0.3, -0.8, 0.2);
        let first = cache.image(Sky3D::default(), Some(light));
        let drawn = first.test_identity_revision();
        // Neither a tiny turn of the light nor the unused angles matter.
        let nudged = Vec3::new(0.3001, -0.8, 0.2);
        let angles = Sky3D {
            sun_elevation: 5.0,
            ..Default::default()
        };
        assert_eq!(
            cache.image(angles, Some(nudged)).test_identity_revision(),
            drawn
        );
        let moved = cache.image(Sky3D::default(), Some(Vec3::new(1.0, -0.3, 0.0)));
        assert_eq!(moved.test_identity_revision(), (drawn.0, drawn.1 + 1));
    }

    #[test]
    #[ignore = "prints how long a sky takes; run in release mode with --ignored --nocapture"]
    fn benchmark_sky() {
        let started = std::time::Instant::now();
        for step in 0..20 {
            let sun = Vec3::new(0.2, step as f32 * 0.05 - 0.2, -0.8).normalized();
            std::hint::black_box(draw(&Sky3D::default(), sun, WIDTH, HEIGHT));
        }
        println!("{:.2} ms a sky", started.elapsed().as_secs_f64() * 50.0);
    }
}

//! Runs the post-process stack as a chain of full-screen passes, in order.
//!
//! The present shader handles a few simple effects by itself. As soon as the
//! stack holds one that reads neighbouring pixels, depth or the last frame,
//! the scene is tone-mapped into a target here and every effect then runs as
//! its own pass. The formulas match `post_process/effects.rs`.
//!
//! 2D scenes without shaders of their own are drawn in display colours, and
//! all their effects run here, bloom and tone mapping included.
use super::*;
use crate::post_process::{DepthLens, Effect, PostProcessStack};

/// One full-screen pass: which branch of the shader, and its settings.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct ScreenPass {
    kind: u32,
    settings: [[f32; 4]; 3],
    palette: &'static [u32],
}

/// The passes of a frame and what they need to know about it. Without passes
/// the frame is only tone-mapped into a target of its own.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct FrameEffects {
    passes: Vec<ScreenPass>,
    /// The scene is drawn in display colours instead of linear light.
    display_colors: bool,
    time: f32,
    history_epoch: u32,
    lens: DepthLens,
}

const KIND_COPY: u32 = 0;
const KIND_MOTION_BLUR: u32 = 6;
const KIND_DEPTH_OF_FIELD: u32 = 22;
/// Bloom of a frame in display colours. The highlights go to a target of
/// their own, are blurred there, and return with the last blur.
const KIND_BLOOM_HIGHLIGHTS: u32 = 26;
const KIND_BLOOM_BLUR: u32 = 27;
const KIND_BLOOM_ADD: u32 = 28;
/// Drawn by the tone-map shader: exposure, operator and gamma.
const KIND_TONEMAP: u32 = 29;

impl FrameEffects {
    /// The chain for a stack, or `None` when the present shader can do it all.
    pub(super) fn new(stack: &PostProcessStack, lens: DepthLens) -> Option<Self> {
        if !stack.enabled {
            return None;
        }
        let active = || stack.effects.iter().filter(|pass| pass.enabled);
        let needs_chain = active().any(|pass| {
            !matches!(
                pass.effect,
                Effect::Bloom(_)
                    | Effect::ExposureTonemap(_)
                    | Effect::Pixelate(_)
                    | Effect::ChromaticAberration(_)
                    | Effect::Quantization(_)
                    | Effect::Vignette(_)
                    | Effect::Grayscale(_)
                    | Effect::Invert(_)
                    | Effect::BrightnessContrastSaturation(_)
            )
        });
        if !needs_chain {
            return None;
        }
        let mut passes = Vec::new();
        for pass in active() {
            push_passes(pass.effect.sanitized(), &mut passes);
        }
        Some(Self {
            passes,
            display_colors: false,
            time: stack.time(),
            history_epoch: stack.history_epoch(),
            lens,
        })
    }

    /// The whole stack, in its order, for a 2D scene in display colours.
    pub(super) fn in_display_colors(stack: &PostProcessStack) -> Self {
        let mut passes = Vec::new();
        for pass in stack.effects.iter().filter(|pass| pass.enabled) {
            match pass.effect.sanitized() {
                Effect::Bloom(config) => push_bloom(config, &mut passes),
                Effect::ExposureTonemap(config) => {
                    let tonemap = NativeTonemapSettings::from(config);
                    passes.push(ScreenPass {
                        kind: KIND_TONEMAP,
                        settings: [
                            [tonemap.exposure, tonemap.operator, tonemap.gamma, 0.0],
                            [0.0; 4],
                            [0.0; 4],
                        ],
                        palette: &[],
                    });
                }
                // Nothing in 2D has a distance.
                Effect::DepthOfField(_) => {}
                effect => push_passes(effect, &mut passes),
            }
        }
        Self {
            passes,
            display_colors: true,
            time: stack.time(),
            history_epoch: stack.history_epoch(),
            lens: DepthLens::default(),
        }
    }

    pub(super) fn starts_in_display_colors(&self) -> bool {
        self.display_colors
    }

    pub(super) fn needs_depth(&self) -> bool {
        self.passes.iter().any(|pass| pass.kind == KIND_DEPTH_OF_FIELD)
    }

    fn keeps_history(&self) -> bool {
        self.passes.iter().any(|pass| pass.kind == KIND_MOTION_BLUR)
    }

    fn has_bloom(&self) -> bool {
        self.passes.iter().any(|pass| pass.kind == KIND_BLOOM_HIGHLIGHTS)
    }
}

/// The passes of `post_process::apply_bloom`.
fn push_bloom(config: crate::post_process::BloomConfig, passes: &mut Vec<ScreenPass>) {
    let radius = config.radius.min(64);
    let intensity = if config.intensity.is_finite() { config.intensity.max(0.0) } else { 0.0 };
    if radius == 0 || intensity == 0.0 {
        return;
    }
    let threshold = if config.threshold.is_finite() { config.threshold.clamp(0.0, 1.0) } else { 0.0 };
    let span = (1.0 - threshold).max(1.0 / 255.0);
    let knee = if config.soft { 0.15 * threshold.min(span) } else { 0.0 };
    let mut push = |kind, settings| {
        passes.push(ScreenPass { kind, settings: [settings, [0.0; 4], [0.0; 4]], palette: &[] });
    };
    push(KIND_BLOOM_HIGHLIGHTS, [threshold, span, knee, 0.0]);
    let last = if config.soft { radius.div_ceil(2) } else { radius };
    if config.soft && radius > 1 {
        push(KIND_BLOOM_BLUR, [1.0, 0.0, (radius / 2) as f32, 0.0]);
        push(KIND_BLOOM_BLUR, [0.0, 1.0, (radius / 2) as f32, 0.0]);
    }
    push(KIND_BLOOM_BLUR, [1.0, 0.0, last as f32, 0.0]);
    push(KIND_BLOOM_ADD, [0.0, 1.0, last as f32, intensity]);
}

fn push_passes(effect: Effect, passes: &mut Vec<ScreenPass>) {
    let color = |color: [u8; 4]| color.map(|channel| f32::from(channel) / 255.0);
    let none = [0.0; 4];
    let mut push = |kind, a, b, c| {
        passes.push(ScreenPass { kind, settings: [a, b, c], palette: &[] });
    };
    match effect {
        // Both happen while a 3D scene is developed, in linear light.
        Effect::Bloom(_) | Effect::ExposureTonemap(_) => {}
        Effect::Quantization(c) => push(1, [f32::from(c.levels), c.dither_strength, 0.0, 0.0], none, none),
        Effect::Vignette(c) => push(2, [c.strength, c.radius, c.softness.max(0.0001), 0.0], none, none),
        Effect::Grayscale(c) => push(3, [c.amount, 0.0, 0.0, 0.0], none, none),
        Effect::Invert(c) => push(4, [c.amount, 0.0, 0.0, 0.0], none, none),
        Effect::BrightnessContrastSaturation(c) => {
            push(5, [c.brightness, c.contrast, c.saturation, 0.0], none, none)
        }
        Effect::MotionBlur(c) => push(KIND_MOTION_BLUR, [c.strength, 0.0, 0.0, 0.0], none, none),
        Effect::Pixelate(c) => push(7, [c.block_size.max(1) as f32, 0.0, 0.0, 0.0], none, none),
        Effect::ChromaticAberration(c) => {
            let (sin, cos) = c.angle_degrees.to_radians().sin_cos();
            let offset = [cos, sin].map(|axis| (axis * c.offset_pixels).round());
            push(8, [offset[0], offset[1], 0.0, 0.0], none, none);
        }
        Effect::Sharpen(c) => push(9, [c.strength, 0.0, 0.0, 0.0], none, none),
        Effect::Fxaa(c) => push(10, [c.strength, 0.0, 0.0, 0.0], none, none),
        Effect::FilmGrain(c) => {
            push(11, [c.intensity, c.size, c.colored as u8 as f32, 0.0], none, none)
        }
        Effect::ColorGrade(c) => {
            let (sin, cos) = c.hue_degrees.to_radians().sin_cos();
            push(
                12,
                [c.temperature, c.tint, c.vibrance, c.lift],
                [sin, cos, c.gain, (-c.midtones).exp2()],
                none,
            );
        }
        Effect::Duotone(c) => push(
            13,
            [c.amount, 0.0, 0.0, 0.0],
            color(c.shadow_color),
            color(c.highlight_color),
        ),
        Effect::Outline(c) => {
            push(14, [c.threshold, c.thickness, c.strength, 0.0], color(c.color), none)
        }
        Effect::Crt(c) => push(15, [c.curvature, c.scanlines, c.line_size, c.mask], none, none),
        Effect::LensDistortion(c) => push(16, [c.amount, c.zoom, 0.0, 0.0], none, none),
        Effect::Wave(c) => push(17, [c.amplitude, c.wavelength, c.speed, 0.0], none, none),
        Effect::RadialBlur(c) => push(18, [c.strength, c.center_x, c.center_y, 0.0], none, none),
        Effect::LightShafts(c) => push(
            19,
            [c.intensity, c.threshold, c.length, 0.0],
            [c.center_x, c.center_y, 0.0, 0.0],
            color(c.color),
        ),
        Effect::Blur(c) => {
            if c.radius > 0 {
                push(20, [1.0, 0.0, c.radius as f32, 0.0], none, none);
                push(20, [0.0, 1.0, c.radius as f32, 0.0], none, none);
            }
        }
        Effect::TiltShift(c) => {
            for axis in [[1.0, 0.0], [0.0, 1.0]] {
                push(21, [axis[0], axis[1], c.radius, c.center_y], [c.focus_range, 0.0, 0.0, 0.0], none);
            }
        }
        Effect::DepthOfField(c) => {
            if c.radius > 0.0 {
                push(
                    KIND_DEPTH_OF_FIELD,
                    [c.focus_distance, c.focus_range, c.radius, 0.0],
                    none,
                    none,
                );
            }
        }
        Effect::Glitch(c) => push(23, [c.strength, c.block_size as f32, c.speed, 0.0], none, none),
        Effect::Halftone(c) => {
            let (sin, cos) = c.angle_degrees.to_radians().sin_cos();
            push(24, [c.size, sin, cos, c.amount], none, none);
        }
        Effect::Palette(c) => passes.push(ScreenPass {
            kind: 25,
            settings: [[c.dither_strength, 0.0, 0.0, 0.0], none, none],
            palette: c.palette.colors(),
        }),
    }
}

#[repr(C)]
#[derive(Clone, Copy, BufferContents)]
struct ScreenEffectUniforms {
    /// Logical width and height, time in seconds, and the kind of pass.
    frame: [f32; 4],
    settings: [[f32; 4]; 3],
    /// Near and far plane, 1 if orthographic, and the palette's size.
    lens: [f32; 4],
    palette: [[f32; 4]; 16],
}

pub(super) const SCREEN_EFFECT_FRAGMENT_SHADER: &str = r#"#version 450
layout(binding = 0) uniform texture2D Source;
layout(binding = 1) uniform sampler SourceSampler;
layout(binding = 2) uniform ScreenEffectUniforms {
    vec4 frame;
    vec4 a;
    vec4 b;
    vec4 c;
    vec4 lens;
    vec4 palette[16];
};
layout(binding = 3) uniform texture2D History;
layout(binding = 4) uniform texture2D SceneDepth;

layout(location = 0) in vec4 color;
layout(location = 1) in vec2 uv;
layout(location = 0) out vec4 f_color;

const float TAU = 6.28318530718;

// Positions are logical pixels, so effects look alike at every resolution.
vec3 at(vec2 position) {
    return textureLod(sampler2D(Source, SourceSampler), position / frame.xy, 0.0).rgb;
}

float luma(vec3 value) { return dot(value, vec3(0.2126, 0.7152, 0.0722)); }

float ease(float low, float high, float value) {
    float t = clamp((value - low) / max(high - low, 0.000001), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

float random(int x, int y, int z) {
    uint hash = uint(x) * 2376512323u ^ uint(y) * 3625334849u ^ uint(z) * 3407524639u;
    hash = hash ^ (hash >> 13u);
    hash = hash * 1540483477u;
    hash = hash ^ (hash >> 15u);
    return float(hash & 16777215u) / 16777216.0;
}

float bayer_threshold(vec2 p) {
    float bayer[16] = float[16](0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0,
        3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
    ivec2 cell = ivec2(mod(floor(p), 4.0));
    return (bayer[cell.y * 4 + cell.x] + 0.5) / 16.0 - 0.5;
}

float distance_at(vec2 position) {
    ivec2 size = textureSize(sampler2D(SceneDepth, SourceSampler), 0);
    ivec2 pixel = clamp(ivec2(floor(position / frame.xy * vec2(size))), ivec2(0), size - ivec2(1));
    float depth = clamp(texelFetch(sampler2D(SceneDepth, SourceSampler), pixel, 0).r, 0.0, 1.0);
    if (lens.z > 0.5) return lens.x + depth * (lens.y - lens.x);
    return lens.y * lens.x / max(lens.y - depth * (lens.y - lens.x), 0.000001);
}

float focus_blur(float distance) {
    float away = abs(distance - a.x) - a.y * 0.5;
    return clamp(away / max(max(a.x, a.y), 0.01), 0.0, 1.0) * a.z;
}

vec3 recolored(vec3 base, vec2 p, int kind) {
    if (kind == 1) {
        float steps = max(a.x, 2.0) - 1.0;
        float dither = bayer_threshold(p) * a.y / steps;
        return floor(clamp(base + dither, 0.0, 1.0) * steps + 0.5) / steps;
    } else if (kind == 2) {
        vec2 n = floor(p) / max(frame.xy - vec2(1.0), vec2(1.0)) * 2.0 - 1.0;
        return base * (1.0 - ease(a.y, a.y + a.z, length(n) / sqrt(2.0)) * a.x);
    } else if (kind == 3) {
        return mix(base, vec3(luma(base)), a.x);
    } else if (kind == 4) {
        return mix(base, vec3(1.0) - base, a.x);
    } else if (kind == 5) {
        vec3 value = (base - 0.5) * (a.y + 1.0) + 0.5 + a.x;
        float gray = luma(value);
        return gray + (value - gray) * (a.z + 1.0);
    } else if (kind == 11) {
        ivec2 cell = ivec2(floor(p / a.y + 0.001));
        int moment = int(floor(frame.z * 24.0)) * 3;
        float weight = a.x * (1.0 - 0.7 * abs(2.0 * luma(base) - 1.0));
        float first = random(cell.x, cell.y, moment);
        vec3 noise = vec3(first);
        if (a.z > 0.5) {
            noise = vec3(first, random(cell.x, cell.y, moment + 1), random(cell.x, cell.y, moment + 2));
        }
        return base + (noise * 2.0 - 1.0) * weight;
    } else if (kind == 12) {
        vec3 balance = vec3(
            (1.0 + 0.25 * a.x) * (1.0 + 0.1 * a.y),
            1.0 - 0.2 * a.y,
            (1.0 - 0.25 * a.x) * (1.0 + 0.1 * a.y)
        );
        vec3 value = base * balance;
        value *= luma(base) / max(luma(value), 0.0001);
        float gray = (value.r + value.g + value.b) / 3.0 * (1.0 - b.y);
        value = value * b.y + (value.brg - value.gbr) * b.x * 0.5773503 + gray;
        float strongest = max(value.r, max(value.g, value.b));
        float weakest = min(value.r, min(value.g, value.b));
        float level = luma(value);
        value = level + (value - level) * (1.0 + a.z * (1.0 - clamp(strongest - weakest, 0.0, 1.0)));
        value = value * (1.0 + b.z) + a.w * 0.5 * (1.0 - value);
        return pow(clamp(value, 0.0, 1.0), vec3(b.w));
    } else if (kind == 13) {
        return mix(base, mix(b.rgb, c.rgb, luma(base)), a.x);
    } else if (kind == 25) {
        vec3 value = base + bayer_threshold(p) * a.x * 0.3;
        int count = int(lens.w + 0.5);
        float nearest = 1000.0;
        vec3 chosen = value;
        for (int i = 0; i < 16; i++) {
            if (i >= count) break;
            vec3 away = value - palette[i].rgb;
            float distance = dot(away * away, vec3(0.30, 0.59, 0.11));
            if (distance < nearest) {
                nearest = distance;
                chosen = palette[i].rgb;
            }
        }
        return chosen;
    }
    return base;
}

vec3 resampled(vec3 base, vec2 p, int kind) {
    // One pixel of the target, in logical pixels.
    vec2 texel = frame.xy / vec2(textureSize(sampler2D(Source, SourceSampler), 0));
    if (kind == 7) {
        return a.x <= 1.0 ? base : at(floor(p / a.x) * a.x + vec2(0.5));
    } else if (kind == 8) {
        return vec3(at(p + a.xy).r, base.g, at(p - a.xy).b);
    } else if (kind == 9) {
        vec3 around = at(p + vec2(texel.x, 0.0)) + at(p - vec2(texel.x, 0.0))
            + at(p + vec2(0.0, texel.y)) + at(p - vec2(0.0, texel.y));
        return base + (base - around * 0.25) * a.x;
    } else if (kind == 10) {
        float nw = luma(at(p + vec2(-texel.x, -texel.y)));
        float ne = luma(at(p + vec2(texel.x, -texel.y)));
        float sw = luma(at(p + vec2(-texel.x, texel.y)));
        float se = luma(at(p + texel));
        float middle = luma(base);
        float low = min(middle, min(min(nw, ne), min(sw, se)));
        float high = max(middle, max(max(nw, ne), max(sw, se)));
        if (high - low < max(high * 0.125, 0.0312)) return base;
        vec2 across = vec2((sw + se) - (nw + ne), (nw + sw) - (ne + se));
        float reduce = max((nw + ne + sw + se) * 0.03125, 1.0 / 128.0);
        float scale = 1.0 / (min(abs(across.x), abs(across.y)) + reduce);
        vec2 along = clamp(across * scale, vec2(-8.0), vec2(8.0)) * texel;
        vec3 near = (at(p - along / 6.0) + at(p + along / 6.0)) * 0.5;
        vec3 wide = near * 0.5 + (at(p - along * 0.5) + at(p + along * 0.5)) * 0.25;
        float level = luma(wide);
        return mix(base, level < low || level > high ? near : wide, a.x);
    } else if (kind == 14) {
        vec2 e = vec2(a.y);
        vec3 nw = at(p - e);
        vec3 n = at(p - vec2(0.0, e.y));
        vec3 ne = at(p + vec2(e.x, -e.y));
        vec3 west = at(p - vec2(e.x, 0.0));
        vec3 east = at(p + vec2(e.x, 0.0));
        vec3 sw = at(p + vec2(-e.x, e.y));
        vec3 s = at(p + vec2(0.0, e.y));
        vec3 se = at(p + e);
        vec3 across = (ne + 2.0 * east + se) - (nw + 2.0 * west + sw);
        vec3 down = (sw + 2.0 * s + se) - (nw + 2.0 * n + ne);
        float edge = sqrt(dot(across, across) + dot(down, down)) * 0.25;
        return mix(base, b.rgb, ease(a.x, a.x * 1.5 + 0.05, edge) * a.z * b.a);
    } else if (kind == 15) {
        vec2 n = p / frame.xy * 2.0 - 1.0;
        vec2 s = (n * (1.0 + a.x * n.yx * n.yx) * 0.5 + 0.5) * frame.xy;
        float border = min(min(s.x, s.y), min(frame.x - s.x, frame.y - s.y));
        float inside = clamp(border + 0.5, 0.0, 1.0);
        float line = 0.5 + 0.5 * cos(TAU * s.y / a.z);
        float level = (1.0 - a.y * line) * (1.0 + 0.5 * a.y) * inside;
        int stripe = int(mod(floor(p.x), 3.0));
        vec3 phosphor = vec3(1.0 - a.w);
        if (stripe == 0) phosphor.r = 1.0;
        else if (stripe == 1) phosphor.g = 1.0;
        else phosphor.b = 1.0;
        return at(s) * level * phosphor * (1.0 + 0.6 * a.w);
    } else if (kind == 16) {
        vec2 center = frame.xy * 0.5;
        vec2 away = p - center;
        float factor = (1.0 + a.x * dot(away, away) / dot(center, center))
            / ((1.0 + max(a.x, 0.0)) * a.y);
        return at(center + away * factor);
    } else if (kind == 17) {
        float phase = fract(frame.z * a.z) * TAU;
        return at(p + vec2(
            sin(p.y / a.y * TAU + phase) * a.x,
            cos(p.x / (a.y * 1.3) * TAU + phase) * a.x * 0.6
        ));
    } else if (kind == 23) {
        int moment = int(floor(frame.z * a.z));
        int band = int(floor(floor(p.y) / a.y));
        bool torn = random(band, moment, 1) < a.x * 0.35;
        float shift = torn ? (random(band, moment, 2) * 2.0 - 1.0) * a.x * frame.x * 0.08 : 0.0;
        float split = a.x * 5.0 * random(0, moment, 3) * (torn ? 2.0 : 1.0);
        vec2 q = p + vec2(shift, 0.0);
        return vec3(at(q + vec2(split, 0.0)).r, at(q).g, at(q - vec2(split, 0.0)).b);
    } else if (kind == 24) {
        vec2 q = vec2(p.x * a.z + p.y * a.y, p.y * a.z - p.x * a.y) / a.x;
        vec2 cell = floor(q) + 0.5;
        vec3 printed = at(vec2(cell.x * a.z - cell.y * a.y, cell.y * a.z + cell.x * a.y) * a.x);
        float peak = max(printed.r, max(printed.g, printed.b));
        float radius = sqrt(max(1.0 - peak, 0.0)) * 0.55;
        float soft = 0.7 / a.x;
        float paper = ease(radius - soft, radius + soft, length(q - cell));
        return mix(base, printed / max(peak, 0.001) * paper, a.w);
    }
    return base;
}

vec3 blurred(vec3 base, vec2 p, int kind) {
    if (kind == 18) {
        vec2 center = a.yz * frame.xy;
        vec3 total = vec3(0.0);
        for (int i = 0; i < 16; i++) {
            total += at(center + (p - center) * (1.0 - a.x * float(i) / 15.0));
        }
        return total / 16.0;
    } else if (kind == 19) {
        vec2 center = b.xy * frame.xy;
        float weight = 1.0;
        vec3 total = vec3(0.0);
        for (int i = 0; i < 48; i++) {
            vec3 value = at(p + (center - p) * (a.z / 48.0 * float(i)));
            float peak = max(value.r, max(value.g, value.b));
            total += value * ease(a.y, 1.0, peak) * weight;
            weight *= 0.955;
        }
        return base + min(total / 20.0, vec3(1.0)) * c.rgb * a.x * c.a;
    } else if (kind == 20) {
        // At most 32 steps a side; wide blurs space them out.
        int steps = int(min(ceil(a.z), 32.0));
        vec2 along = a.xy * a.z / float(steps);
        vec3 total = vec3(0.0);
        float weights = 0.0;
        for (int i = -32; i <= 32; i++) {
            if (abs(i) > steps) continue;
            float weight = float(steps + 1 - abs(i));
            total += at(p + along * float(i)) * weight;
            weights += weight;
        }
        return total / weights;
    } else if (kind == 21) {
        float away = abs(p.y / frame.y - a.w);
        float radius = ease(b.x * 0.5, b.x * 0.5 + 0.35, away) * a.z;
        if (radius < 0.25) return base;
        vec3 total = vec3(0.0);
        for (int i = -8; i <= 8; i++) {
            total += at(p + a.xy * (float(i) / 8.0 * radius)) * float(9 - abs(i));
        }
        return total / 81.0;
    } else if (kind == 22) {
        float here = distance_at(p);
        float blur_here = focus_blur(here);
        vec3 total = base;
        float count = 1.0;
        for (int i = 0; i < 40; i++) {
            float radius = sqrt((float(i) + 0.5) / 40.0) * a.z;
            float angle = float(i) * 2.3999632;
            vec2 q = p + vec2(cos(angle), sin(angle)) * radius;
            float there = distance_at(q);
            float blur = focus_blur(there);
            // A blurred background must not bleed over something sharp.
            if (there > here) blur = min(blur, blur_here * 2.0);
            total += mix(total / count, at(q), ease(radius - 1.0, radius + 1.0, blur));
            count += 1.0;
        }
        return total / count;
    }
    return base;
}

// To the nearest of the 256 steps the CPU stack keeps between its passes.
vec3 stepped(vec3 value) { return floor(value * 255.0 + 0.5) / 255.0; }

vec3 bloom_highlights(vec3 base) {
    float excess = luma(base) - a.x;
    if (a.z > 0.0) {
        float ramp = clamp(excess + a.z, 0.0, 2.0 * a.z);
        excess = max(excess, ramp * ramp / max(4.0 * a.z, 0.000001));
    }
    return stepped(base * clamp(excess / a.y, 0.0, 1.0));
}

// The average of the pixels up to a.z away along an axis, inside the frame.
// Sampling between two pixels reads both at once.
vec3 box_blurred(vec2 p) {
    float here = floor(dot(p, a.xy));
    float first = max(here - a.z, 0.0);
    float last = min(here + a.z, dot(frame.xy, a.xy) - 1.0);
    vec3 total = vec3(0.0);
    for (int i = 0; i <= 64; i++) {
        float pixel = first + float(i) * 2.0;
        if (pixel > last) break;
        float both = pixel < last ? 1.0 : 0.0;
        total += at(p + a.xy * (pixel + 0.5 * both - here)) * (1.0 + both);
    }
    return total / (last - first + 1.0);
}

void main() {
    vec2 p = uv * frame.xy;
    vec4 source = textureLod(sampler2D(Source, SourceSampler), uv, 0.0);
    int kind = int(frame.w + 0.5);
    vec3 result = source.rgb;
    if (kind == 6) {
        result = mix(result, textureLod(sampler2D(History, SourceSampler), uv, 0.0).rgb, a.x);
    } else if (kind <= 5 || (kind >= 11 && kind <= 13) || kind == 25) {
        result = recolored(result, p, kind);
    } else if (kind >= 18 && kind <= 22) {
        result = blurred(result, p, kind);
    } else if (kind == 26) {
        result = bloom_highlights(result);
    } else if (kind == 27) {
        vec3 value = box_blurred(p) * 255.0;
        // The CPU rounds down along rows, which keeps faint glows short.
        result = floor(value + (a.x > 0.5 ? 0.01 : 0.5)) / 255.0;
    } else if (kind == 28) {
        vec4 scene = textureLod(sampler2D(History, SourceSampler), uv, 0.0);
        result = scene.rgb + box_blurred(p) * a.w;
        source.a = scene.a;
    } else {
        result = resampled(result, p, kind);
    }
    f_color = vec4(clamp(result, 0.0, 1.0), source.a);
}
"#;

/// Copies scene depth into a texture effects can read, one sample a pixel.
pub(super) const DEPTH_COPY_FRAGMENT_SHADER: &str = r#"#version 450
layout(binding = 0) uniform texture2D Depth;
layout(binding = 1) uniform sampler DepthSampler;
layout(location = 0) in vec4 color;
layout(location = 1) in vec2 uv;
layout(location = 0) out vec4 f_color;
void main() {
    f_color = vec4(texelFetch(sampler2D(Depth, DepthSampler), ivec2(gl_FragCoord.xy), 0).r);
}
"#;

pub(super) const DEPTH_COPY_MULTISAMPLED_FRAGMENT_SHADER: &str = r#"#version 450
layout(binding = 0) uniform texture2DMS Depth;
layout(binding = 1) uniform sampler DepthSampler;
layout(location = 0) in vec4 color;
layout(location = 1) in vec2 uv;
layout(location = 0) out vec4 f_color;
void main() {
    f_color = vec4(texelFetch(sampler2DMS(Depth, DepthSampler), ivec2(gl_FragCoord.xy), 0).r);
}
"#;

type Target = (Arc<Framebuffer>, Arc<ImageView>);

/// Images the chain draws into. Each render target of the presenter has its
/// own, because the history belongs to one view.
pub(super) struct EffectTargets {
    extent: [u32; 2],
    colors: [Target; 2],
    /// Highlights of a bloom that is part of the chain.
    bloom: Option<[Target; 2]>,
    history: Option<Target>,
    /// The epoch and use of the history the target holds.
    history_epoch: Option<u32>,
    depth: Option<Target>,
}

pub(super) struct EffectPipelines {
    develop: Arc<GraphicsPipeline>,
    effect: Arc<GraphicsPipeline>,
    /// Keyed by the samples of the depth it reads.
    depth: Option<(SampleCount, Arc<GraphicsPipeline>, Arc<RenderPass>)>,
}

type Commands = AutoCommandBufferBuilder<PrimaryAutoCommandBuffer>;

impl VulkanPresenter {
    fn effect_target(&self, format: Format, render_pass: Arc<RenderPass>, extent: [u32; 2]) -> Result<Target, String> {
        let image = Image::new(
            self.memory_allocator.clone(),
            ImageCreateInfo {
                format,
                extent: [extent[0].max(1), extent[1].max(1), 1],
                usage: ImageUsage::COLOR_ATTACHMENT | ImageUsage::SAMPLED,
                ..Default::default()
            },
            AllocationCreateInfo {
                memory_type_filter: MemoryTypeFilter::PREFER_DEVICE,
                ..Default::default()
            },
        )
        .map_err(|error| format!("effect image creation failed: {error}"))?;
        let view = ImageView::new_default(image).map_err(|error| error.to_string())?;
        let framebuffer = Framebuffer::new(
            render_pass,
            FramebufferCreateInfo { attachments: vec![view.clone()], ..Default::default() },
        )
        .map_err(|error| error.to_string())?;
        Ok((framebuffer, view))
    }

    fn scene_sized_target(&self, extent: [u32; 2]) -> Result<Target, String> {
        self.effect_target(HDR_SCENE_FORMAT, self.bloom_render_pass.clone(), extent)
    }

    fn effect_descriptor(
        &self,
        pipeline: &Arc<GraphicsPipeline>,
        writes: Vec<WriteDescriptorSet>,
    ) -> Result<Arc<PersistentDescriptorSet>, String> {
        let layout = pipeline
            .layout()
            .set_layouts()
            .first()
            .cloned()
            .ok_or("effect pipeline has no descriptors")?;
        PersistentDescriptorSet::new(&self.descriptor_set_allocator, layout, writes, [])
            .map_err(|error| format!("effect descriptor failed: {error:?}"))
    }

    fn draw_effect(
        &self,
        builder: &mut Commands,
        target: &Target,
        pipeline: &Arc<GraphicsPipeline>,
        descriptor: Arc<PersistentDescriptorSet>,
    ) -> Result<(), String> {
        let extent = target.0.extent();
        let draw = |error: Box<vulkano::ValidationError>| format!("effect pass failed: {error}");
        builder
            .begin_render_pass(
                RenderPassBeginInfo {
                    clear_values: vec![None],
                    ..RenderPassBeginInfo::framebuffer(target.0.clone())
                },
                SubpassBeginInfo { contents: SubpassContents::Inline, ..Default::default() },
            )
            .map_err(draw)?
            .set_viewport(
                0,
                [Viewport {
                    offset: [0.0, 0.0],
                    extent: [extent[0] as f32, extent[1] as f32],
                    depth_range: 0.0..=1.0,
                }]
                .into_iter()
                .collect(),
            )
            .map_err(draw)?
            .bind_pipeline_graphics(pipeline.clone())
            .map_err(draw)?
            .bind_descriptor_sets(
                PipelineBindPoint::Graphics,
                pipeline.layout().clone(),
                0,
                descriptor,
            )
            .map_err(draw)?
            .bind_vertex_buffers(0, self.present_vertex_buffer.clone())
            .map_err(draw)?
            .draw(6, 1, 0, 0)
            .map_err(draw)?
            .end_render_pass(SubpassEndInfo::default())
            .map_err(draw)?;
        Ok(())
    }

    /// Builds what this frame's chain needs and does not have yet.
    fn prepare_effect_chain(&mut self, effects: &FrameEffects) -> Result<(), String> {
        let extent: [u32; 2] = {
            let extent = self.hdr_framebuffer.extent();
            [extent[0], extent[1]]
        };
        if self.effect_pipelines.is_none() {
            let pipeline = |source| {
                Self::create_bloom_pipeline(
                    self.device.clone(),
                    self.bloom_render_pass.clone(),
                    extent,
                    source,
                )
            };
            self.effect_pipelines = Some(EffectPipelines {
                develop: pipeline(BuiltinShader::Tonemap)?,
                effect: pipeline(BuiltinShader::ScreenEffect)?,
                depth: None,
            });
        }
        if self.effect_targets.as_ref().is_none_or(|targets| targets.extent != extent) {
            let colors = [self.scene_sized_target(extent)?, self.scene_sized_target(extent)?];
            self.effect_targets = Some(EffectTargets {
                extent,
                colors,
                bloom: None,
                history: None,
                history_epoch: None,
                depth: None,
            });
        }
        if effects.has_bloom()
            && self.effect_targets.as_ref().is_some_and(|targets| targets.bloom.is_none())
        {
            let bloom = [self.scene_sized_target(extent)?, self.scene_sized_target(extent)?];
            if let Some(targets) = &mut self.effect_targets {
                targets.bloom = Some(bloom);
            }
        }
        if effects.keeps_history()
            && self.effect_targets.as_ref().is_some_and(|targets| targets.history.is_none())
        {
            let history = self.scene_sized_target(extent)?;
            if let Some(targets) = &mut self.effect_targets {
                targets.history = Some(history);
            }
        }
        if effects.needs_depth() {
            let samples = self.msaa_samples;
            let known = self.effect_pipelines.as_ref().and_then(|pipelines| pipelines.depth.as_ref());
            let render_pass = match known {
                Some((known, _, render_pass)) if *known == samples => render_pass.clone(),
                _ => {
                    let render_pass = single_pass_renderpass!(
                        self.device.clone(),
                        attachments: {
                            depth: {
                                format: Format::R32_SFLOAT,
                                samples: 1,
                                load_op: DontCare,
                                store_op: Store,
                                final_layout: ImageLayout::ShaderReadOnlyOptimal,
                            }
                        },
                        pass: { color: [depth], depth_stencil: {} }
                    )
                    .map_err(|error| error.to_string())?;
                    let source = if samples == SampleCount::Sample1 {
                        BuiltinShader::DepthCopy
                    } else {
                        BuiltinShader::DepthCopyMultisampled
                    };
                    let pipeline = Self::create_bloom_pipeline(
                        self.device.clone(),
                        render_pass.clone(),
                        extent,
                        source,
                    )?;
                    if let Some(pipelines) = &mut self.effect_pipelines {
                        pipelines.depth = Some((samples, pipeline, render_pass.clone()));
                    }
                    render_pass
                }
            };
            if self.effect_targets.as_ref().is_some_and(|targets| targets.depth.is_none()) {
                let depth = self.effect_target(Format::R32_SFLOAT, render_pass, extent)?;
                if let Some(targets) = &mut self.effect_targets {
                    targets.depth = Some(depth);
                }
            }
        }
        Ok(())
    }

    /// Records the chain and returns the finished, display-encoded frame.
    pub(super) fn record_effect_chain(
        &mut self,
        builder: &mut Commands,
        effects: &FrameEffects,
        tonemap: NativeTonemapSettings,
        bloom: Option<&(Arc<ImageView>, f32)>,
        lit: bool,
    ) -> Result<Arc<ImageView>, String> {
        self.prepare_effect_chain(effects)?;
        let (Some(pipelines), Some(targets)) = (&self.effect_pipelines, &self.effect_targets) else {
            return Err("effect chain was not prepared".into());
        };
        let develop = |builder: &mut Commands,
                       source: &Arc<ImageView>,
                       settings: NativeTonemapSettings,
                       target: &Target| {
            let stage = if effects.display_colors {
                TonemapStage::DevelopDisplay
            } else {
                TonemapStage::Develop
            };
            let pipeline = &pipelines.develop;
            let descriptor =
                self.descriptor_for_tonemap(pipeline.clone(), source, stage, settings, bloom, None)?;
            self.draw_effect(builder, target, pipeline, descriptor)
        };
        // The frame so far, and which target is free for the next pass.
        let mut shown = &self.hdr_view;
        let mut free = 0;
        // Display colours are ready for the first effect, except that lights
        // can make them brighter than white and a transparent window multiplies
        // them by their alpha.
        if !effects.display_colors || lit || self.transparent_window || effects.passes.is_empty() {
            develop(builder, shown, tonemap, &targets.colors[0])?;
            (shown, free) = (&targets.colors[0].1, 1);
        }

        let white = self
            .texture_cache
            .get(&self.white_texture)
            .map(|texture| texture.view.clone())
            .ok_or("white fallback texture is missing")?;
        let depth = match (&targets.depth, &pipelines.depth) {
            (Some(target), Some((_, pipeline, _))) if effects.needs_depth() => {
                let descriptor = self.effect_descriptor(
                    pipeline,
                    // Fetching texels leaves the shader's sampler unused.
                    vec![WriteDescriptorSet::image_view(0, self.scene_depth_view()?)],
                )?;
                self.draw_effect(builder, target, pipeline, descriptor)?;
                target.1.clone()
            }
            _ => white.clone(),
        };

        let draw = |builder: &mut Commands,
                    pass: &ScreenPass,
                    source: &Arc<ImageView>,
                    history: &Arc<ImageView>,
                    target: &Target| {
            let mut palette = [[0.0; 4]; 16];
            for (slot, hex) in palette.iter_mut().zip(pass.palette) {
                *slot = [hex >> 16 & 255, hex >> 8 & 255, hex & 255, 255]
                    .map(|byte| byte as f32 / 255.0);
            }
            let [width, height] = self.screen_effects_size;
            let near = effects.lens.near.max(0.0001);
            let uniforms = ScreenEffectUniforms {
                frame: [width as f32, height as f32, effects.time, pass.kind as f32],
                settings: pass.settings,
                lens: [
                    near,
                    effects.lens.far.max(near + 0.0001),
                    effects.lens.orthographic as u8 as f32,
                    pass.palette.len() as f32,
                ],
                palette,
            };
            let uniforms = Buffer::from_data(
                self.memory_allocator.clone(),
                BufferCreateInfo { usage: BufferUsage::UNIFORM_BUFFER, ..Default::default() },
                AllocationCreateInfo {
                    memory_type_filter: MemoryTypeFilter::PREFER_HOST
                        | MemoryTypeFilter::HOST_SEQUENTIAL_WRITE,
                    ..Default::default()
                },
                uniforms,
            )
            .map_err(|error| error.to_string())?;
            let descriptor = self.effect_descriptor(
                &pipelines.effect,
                vec![
                    WriteDescriptorSet::image_view(0, source.clone()),
                    WriteDescriptorSet::sampler(1, self.linear_sampler.clone()),
                    WriteDescriptorSet::buffer(2, uniforms),
                    WriteDescriptorSet::image_view(3, history.clone()),
                    WriteDescriptorSet::image_view(4, depth.clone()),
                ],
            )?;
            self.draw_effect(builder, target, &pipelines.effect, descriptor)
        };

        let mut kept = None;
        // Which bloom target holds the highlights.
        let mut glow = 0;
        for pass in &effects.passes {
            let target = &targets.colors[free];
            match (pass.kind, &targets.bloom, &targets.history) {
                (KIND_BLOOM_HIGHLIGHTS, Some(bloom), _) => {
                    draw(builder, pass, shown, &white, &bloom[0])?;
                    glow = 0;
                    continue;
                }
                (KIND_BLOOM_BLUR, Some(bloom), _) => {
                    draw(builder, pass, &bloom[glow].1, &white, &bloom[1 - glow])?;
                    glow = 1 - glow;
                    continue;
                }
                (KIND_BLOOM_ADD, Some(bloom), _) => {
                    draw(builder, pass, &bloom[glow].1, shown, target)?;
                }
                (KIND_MOTION_BLUR, _, Some(history)) => {
                    let known = kept.or(targets.history_epoch) == Some(effects.history_epoch);
                    // Without an earlier frame to blend with, this one passes through.
                    let blend = if known { *pass } else { ScreenPass::default() };
                    draw(builder, &blend, shown, &history.1, target)?;
                    // Remember the frame as it came in, before the blend.
                    let copy = ScreenPass { kind: KIND_COPY, ..Default::default() };
                    draw(builder, &copy, shown, &white, history)?;
                    kept = Some(effects.history_epoch);
                }
                (KIND_TONEMAP, ..) => {
                    let [exposure, operator, gamma, _] = pass.settings[0];
                    let settings = NativeTonemapSettings { exposure, operator, gamma };
                    develop(builder, shown, settings, target)?;
                }
                (KIND_BLOOM_HIGHLIGHTS | KIND_BLOOM_BLUR | KIND_BLOOM_ADD | KIND_MOTION_BLUR, ..) => continue,
                _ => draw(builder, pass, shown, &white, target)?,
            }
            shown = &target.1;
            free = 1 - free;
        }
        let finished = shown.clone();
        if let Some(targets) = &mut self.effect_targets {
            targets.history_epoch = kept;
        }
        Ok(finished)
    }

    /// The depth attachment the scene was just drawn with.
    fn scene_depth_view(&self) -> Result<Arc<ImageView>, String> {
        self.hdr_framebuffer
            .attachments()
            .iter()
            .find(|view| view.format().aspects().intersects(ImageAspects::DEPTH))
            .cloned()
            .ok_or_else(|| "scene has no depth attachment".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::post_process::{BloomConfig, EffectPass};

    #[test]
    fn effects_in_display_colors_keep_their_order() {
        let mut stack = PostProcessStack::with_effects([
            Effect::Invert(Default::default()),
            Effect::DepthOfField(Default::default()),
            Effect::ExposureTonemap(Default::default()),
            Effect::Bloom(BloomConfig { radius: 9, intensity: 1.0, soft: true, ..Default::default() }),
        ]);
        let mut hidden = EffectPass::new(Effect::MotionBlur(Default::default()));
        hidden.enabled = false;
        stack.effects.push(hidden);
        let effects = FrameEffects::in_display_colors(&stack);
        let kinds = effects.passes.iter().map(|pass| pass.kind).collect::<Vec<_>>();
        assert_eq!(kinds[1..], [
            KIND_TONEMAP,
            KIND_BLOOM_HIGHLIGHTS,
            KIND_BLOOM_BLUR,
            KIND_BLOOM_BLUR,
            KIND_BLOOM_BLUR,
            KIND_BLOOM_ADD,
        ]);
        assert!(effects.starts_in_display_colors() && effects.has_bloom());
        assert!(!effects.needs_depth() && !effects.keeps_history());
    }

    #[test]
    fn bloom_that_adds_nothing_has_no_passes() {
        for (radius, intensity) in [(0, 1.0), (8, 0.0), (8, f32::NAN)] {
            let mut passes = Vec::new();
            push_bloom(BloomConfig { radius, intensity, ..Default::default() }, &mut passes);
            assert!(passes.is_empty());
        }
    }
}

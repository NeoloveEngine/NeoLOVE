//! One description of every effect's settings. Scripts, the editor, scene
//! export and range checks all read it, so a new setting is added only here.

use super::*;

/// A setting of an effect: its script name, editor label and value.
pub struct Param<'a> {
    pub name: &'static str,
    pub label: &'static str,
    pub value: ParamMut<'a>,
}

pub enum ParamMut<'a> {
    Number {
        value: &'a mut f32,
        min: f32,
        max: f32,
    },
    Count {
        value: &'a mut u32,
        min: u32,
        max: u32,
    },
    /// Quantization's colour levels, 2 to 255.
    Levels(&'a mut u8),
    Toggle(&'a mut bool),
    Color(&'a mut [u8; 4]),
    Choice(&'a mut dyn Choice),
}

/// A setting picked from a fixed list.
pub trait Choice {
    /// Script name and editor label of each option.
    fn options(&self) -> &'static [(&'static str, &'static str)];
    fn index(&self) -> usize;
    fn set_index(&mut self, index: usize);

    fn name(&self) -> &'static str {
        self.options()[self.index()].0
    }

    fn label(&self) -> &'static str {
        self.options()[self.index()].1
    }

    /// Selects an option by script name. Unknown names change nothing.
    fn set_name(&mut self, name: &str) {
        let name = normalized(name);
        let name = match name.as_str() {
            "off" => "none",
            "aces_filmic" => "aces",
            "uncharted2" | "filmic" => "hable",
            "game_boy" => "gameboy",
            "pico_8" => "pico8",
            "one_bit" | "1bit" => "mono",
            other => other,
        };
        if let Some(index) = self
            .options()
            .iter()
            .position(|(option, _)| *option == name)
        {
            self.set_index(index);
        }
    }
}

macro_rules! choice {
    ($type:ident { $($variant:ident $name:literal $label:literal,)* }) => {
        impl Choice for $type {
            fn options(&self) -> &'static [(&'static str, &'static str)] {
                &[$(($name, $label)),*]
            }
            fn index(&self) -> usize {
                *self as usize
            }
            fn set_index(&mut self, index: usize) {
                if let Some(value) = [$(Self::$variant),*].get(index) {
                    *self = *value;
                }
            }
        }
    };
}

choice!(TonemapOperator {
    None "none" "None",
    Reinhard "reinhard" "Reinhard",
    Aces "aces" "ACES",
    Hable "hable" "Hable (filmic)",
    Agx "agx" "AgX",
    Neutral "neutral" "Neutral",
});

choice!(PaletteKind {
    Gameboy "gameboy" "Game Boy",
    Cga "cga" "CGA",
    Pico8 "pico8" "PICO-8",
    C64 "c64" "Commodore 64",
    Gray4 "gray4" "Four grays",
    Mono "mono" "Black and white",
});

fn normalized(name: &str) -> String {
    name.trim().to_ascii_lowercase().replace(['-', ' '], "_")
}

macro_rules! params {
    ($($config:expr => { $($field:ident $label:literal $kind:ident $(($min:expr, $max:expr))?),* $(,)? })*) => {
        vec![$($(Param {
            name: stringify!($field),
            label: $label,
            value: params!(@$kind $config, $field $(, $min, $max)?),
        }),*)*]
    };
    (@number $config:expr, $field:ident, $min:expr, $max:expr) => {
        ParamMut::Number { value: &mut $config.$field, min: $min, max: $max }
    };
    (@count $config:expr, $field:ident, $min:expr, $max:expr) => {
        ParamMut::Count { value: &mut $config.$field, min: $min, max: $max }
    };
    (@levels $config:expr, $field:ident) => { ParamMut::Levels(&mut $config.$field) };
    (@toggle $config:expr, $field:ident) => { ParamMut::Toggle(&mut $config.$field) };
    (@color $config:expr, $field:ident) => { ParamMut::Color(&mut $config.$field) };
    (@choice $config:expr, $field:ident) => { ParamMut::Choice(&mut $config.$field) };
}

/// Where the editor lists an effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectGroup {
    Light,
    Color,
    Focus,
    Lens,
    Style,
}

impl Effect {
    /// Every effect with its default settings, grouped for menus.
    pub fn all() -> [Effect; 27] {
        [
            Effect::Bloom(Default::default()),
            Effect::LightShafts(Default::default()),
            Effect::ExposureTonemap(Default::default()),
            Effect::ColorGrade(Default::default()),
            Effect::BrightnessContrastSaturation(Default::default()),
            Effect::Duotone(Default::default()),
            Effect::Grayscale(Default::default()),
            Effect::Invert(Default::default()),
            Effect::Fxaa(Default::default()),
            Effect::Sharpen(Default::default()),
            Effect::Blur(Default::default()),
            Effect::DepthOfField(Default::default()),
            Effect::TiltShift(Default::default()),
            Effect::MotionBlur(Default::default()),
            Effect::RadialBlur(Default::default()),
            Effect::Vignette(Default::default()),
            Effect::ChromaticAberration(Default::default()),
            Effect::LensDistortion(Default::default()),
            Effect::FilmGrain(Default::default()),
            Effect::Outline(Default::default()),
            Effect::Halftone(Default::default()),
            Effect::Pixelate(Default::default()),
            Effect::Palette(Default::default()),
            Effect::Quantization(Default::default()),
            Effect::Crt(Default::default()),
            Effect::Glitch(Default::default()),
            Effect::Wave(Default::default()),
        ]
    }

    /// The effect scripts call `name`, with its default settings.
    pub fn from_name(name: &str) -> Option<Effect> {
        let name = normalized(name);
        let name = match name.as_str() {
            "pixelated" | "pixelation" => "pixelate",
            "chromatic_abberation" | "chromatic" => "chromatic_aberration",
            "motionblur" => "motion_blur",
            "quantize" | "posterize" => "quantization",
            "greyscale" => "grayscale",
            "negative" => "invert",
            "brightness_contrast_saturation" | "bcs" => "color_adjust",
            "exposure" | "tonemap" => "exposure_tonemap",
            "antialias" => "fxaa",
            "grain" | "noise" => "film_grain",
            "sepia" | "gradient_map" => "duotone",
            "god_rays" => "light_shafts",
            "zoom_blur" => "radial_blur",
            "dof" => "depth_of_field",
            "fisheye" => "lens_distortion",
            other => other,
        };
        Effect::all()
            .into_iter()
            .find(|effect| effect.name() == name)
    }

    /// The name scripts pass to `postprocess.add`.
    pub fn name(&self) -> &'static str {
        self.describe().0
    }

    /// The name the editor shows.
    pub fn label(&self) -> &'static str {
        self.describe().1
    }

    pub fn group(&self) -> EffectGroup {
        self.describe().2
    }

    fn describe(&self) -> (&'static str, &'static str, EffectGroup) {
        use EffectGroup::*;
        match self {
            Effect::Bloom(_) => ("bloom", "Bloom", Light),
            Effect::LightShafts(_) => ("light_shafts", "Light Shafts", Light),
            Effect::ExposureTonemap(_) => ("exposure_tonemap", "Exposure / Tonemap", Light),
            Effect::ColorGrade(_) => ("color_grade", "Color Grade", Color),
            Effect::BrightnessContrastSaturation(_) => ("color_adjust", "Color Adjustment", Color),
            Effect::Duotone(_) => ("duotone", "Duotone / Sepia", Color),
            Effect::Grayscale(_) => ("grayscale", "Grayscale", Color),
            Effect::Invert(_) => ("invert", "Invert", Color),
            Effect::Fxaa(_) => ("fxaa", "Edge Smoothing (FXAA)", Focus),
            Effect::Sharpen(_) => ("sharpen", "Sharpen", Focus),
            Effect::Blur(_) => ("blur", "Blur", Focus),
            Effect::DepthOfField(_) => ("depth_of_field", "Depth of Field (3D)", Focus),
            Effect::TiltShift(_) => ("tilt_shift", "Tilt Shift", Focus),
            Effect::MotionBlur(_) => ("motion_blur", "Motion Blur", Focus),
            Effect::RadialBlur(_) => ("radial_blur", "Radial Blur", Focus),
            Effect::Vignette(_) => ("vignette", "Vignette", Lens),
            Effect::ChromaticAberration(_) => {
                ("chromatic_aberration", "Chromatic Aberration", Lens)
            }
            Effect::LensDistortion(_) => ("lens_distortion", "Lens Distortion", Lens),
            Effect::FilmGrain(_) => ("film_grain", "Film Grain", Lens),
            Effect::Outline(_) => ("outline", "Outline", Style),
            Effect::Halftone(_) => ("halftone", "Halftone", Style),
            Effect::Pixelate(_) => ("pixelate", "Pixelate", Style),
            Effect::Palette(_) => ("palette", "Retro Palette", Style),
            Effect::Quantization(_) => ("quantization", "Quantization", Style),
            Effect::Crt(_) => ("crt", "CRT Screen", Style),
            Effect::Glitch(_) => ("glitch", "Glitch", Style),
            Effect::Wave(_) => ("wave", "Wave", Style),
        }
    }

    /// The effect's settings, in the order the editor and exports list them.
    pub fn params(&mut self) -> Vec<Param<'_>> {
        const TURN: f32 = 36_000.0;
        match self {
            Effect::Bloom(c) => params!(c => {
                threshold "Threshold" number(0.0, 1.0),
                intensity "Intensity" number(0.0, 64.0),
                radius "Radius" count(0, 64),
                soft "Soft bloom" toggle,
            }),
            Effect::Pixelate(c) => params!(c => { block_size "Block Size" count(1, 4096) }),
            Effect::ChromaticAberration(c) => params!(c => {
                offset_pixels "Offset px" number(-4096.0, 4096.0),
                angle_degrees "Angle deg" number(-TURN, TURN),
            }),
            Effect::MotionBlur(c) => params!(c => { strength "Strength" number(0.0, 1.0) }),
            Effect::Quantization(c) => params!(c => {
                levels "Levels" levels,
                dither_strength "Dither" number(0.0, 1.0),
            }),
            Effect::Vignette(c) => params!(c => {
                strength "Strength" number(0.0, 1.0),
                radius "Radius" number(0.0, 1.0),
                softness "Softness" number(0.0, 1.0),
            }),
            Effect::Grayscale(c) => params!(c => { amount "Amount" number(0.0, 1.0) }),
            Effect::Invert(c) => params!(c => { amount "Amount" number(0.0, 1.0) }),
            Effect::BrightnessContrastSaturation(c) => params!(c => {
                brightness "Brightness" number(-1.0, 1.0),
                contrast "Contrast" number(-1.0, 4.0),
                saturation "Saturation" number(-1.0, 4.0),
            }),
            Effect::ExposureTonemap(c) => params!(c => {
                exposure "Exposure" number(-24.0, 24.0),
                operator "Operator" choice,
                gamma "Gamma" number(0.1, 8.0),
            }),
            Effect::Sharpen(c) => params!(c => { strength "Strength" number(0.0, 4.0) }),
            Effect::Blur(c) => params!(c => { radius "Radius px" count(0, 64) }),
            Effect::Fxaa(c) => params!(c => { strength "Strength" number(0.0, 1.0) }),
            Effect::FilmGrain(c) => params!(c => {
                intensity "Intensity" number(0.0, 1.0),
                size "Grain Size px" number(1.0, 16.0),
                colored "Colored" toggle,
            }),
            Effect::ColorGrade(c) => params!(c => {
                temperature "Temperature" number(-1.0, 1.0),
                tint "Tint" number(-1.0, 1.0),
                hue_degrees "Hue deg" number(-TURN, TURN),
                vibrance "Vibrance" number(-1.0, 1.0),
                lift "Shadows" number(-1.0, 1.0),
                midtones "Midtones" number(-1.0, 1.0),
                gain "Highlights" number(-1.0, 1.0),
            }),
            Effect::Duotone(c) => params!(c => {
                shadow_color "Shadows" color,
                highlight_color "Highlights" color,
                amount "Amount" number(0.0, 1.0),
            }),
            Effect::Outline(c) => params!(c => {
                threshold "Threshold" number(0.0, 1.0),
                thickness "Thickness px" number(0.5, 8.0),
                strength "Strength" number(0.0, 1.0),
                color "Color" color,
            }),
            Effect::Crt(c) => params!(c => {
                curvature "Curvature" number(0.0, 0.5),
                scanlines "Scanlines" number(0.0, 1.0),
                line_size "Line Size px" number(2.0, 32.0),
                mask "Phosphor Mask" number(0.0, 1.0),
            }),
            Effect::LensDistortion(c) => params!(c => {
                amount "Amount" number(-0.9, 2.0),
                zoom "Zoom" number(0.25, 4.0),
            }),
            Effect::Wave(c) => params!(c => {
                amplitude "Amplitude px" number(0.0, 256.0),
                wavelength "Wavelength px" number(4.0, 8192.0),
                speed "Speed" number(-20.0, 20.0),
            }),
            Effect::RadialBlur(c) => params!(c => {
                strength "Strength" number(0.0, 1.0),
                center_x "Center X" number(-1.0, 2.0),
                center_y "Center Y" number(-1.0, 2.0),
            }),
            Effect::LightShafts(c) => params!(c => {
                intensity "Intensity" number(0.0, 8.0),
                threshold "Threshold" number(0.0, 1.0),
                length "Length" number(0.0, 1.0),
                center_x "Source X" number(-1.0, 2.0),
                center_y "Source Y" number(-1.0, 2.0),
                color "Color" color,
            }),
            Effect::TiltShift(c) => params!(c => {
                center_y "Focus Y" number(0.0, 1.0),
                focus_range "Focus Height" number(0.0, 1.0),
                radius "Blur px" number(0.0, 32.0),
            }),
            Effect::DepthOfField(c) => params!(c => {
                focus_distance "Focus Distance" number(0.0, 100_000.0),
                focus_range "Focus Range" number(0.0, 100_000.0),
                radius "Blur px" number(0.0, 32.0),
            }),
            Effect::Glitch(c) => params!(c => {
                strength "Strength" number(0.0, 1.0),
                block_size "Band Height" count(1, 4096),
                speed "Changes / s" number(0.0, 60.0),
            }),
            Effect::Halftone(c) => params!(c => {
                size "Dot Size px" number(2.0, 64.0),
                angle_degrees "Angle deg" number(-TURN, TURN),
                amount "Amount" number(0.0, 1.0),
            }),
            Effect::Palette(c) => params!(c => {
                palette "Palette" choice,
                dither_strength "Dither" number(0.0, 1.0),
            }),
        }
    }

    /// The effect with every setting inside its range.
    pub fn sanitized(mut self) -> Effect {
        let mut defaults = Effect::from_name(self.name()).unwrap_or(self);
        for (param, default) in self.params().into_iter().zip(defaults.params()) {
            match (param.value, default.value) {
                (ParamMut::Number { value, min, max }, ParamMut::Number { value: default, .. }) => {
                    *value = finite_or(*value, *default).clamp(min, max);
                }
                (ParamMut::Count { value, min, max }, _) => *value = (*value).clamp(min, max),
                (ParamMut::Levels(value), _) => *value = (*value).max(2),
                _ => {}
            }
        }
        self
    }
}

/// Ready-made looks: script name, editor label and what they are for.
pub const PRESETS: [(&str, &str, &str); 11] = [
    (
        "cinematic",
        "Cinematic",
        "Filmic contrast, soft glow, light grain",
    ),
    ("vivid", "Vivid", "Brighter, crisper colours"),
    ("dream", "Dream", "Hazy glow and gentle warmth"),
    ("noir", "Noir", "High-contrast black and white film"),
    ("horror", "Horror", "Cold, drained and dark at the edges"),
    ("vintage", "Vintage", "Faded sepia photograph"),
    ("comic", "Comic", "Inked outlines and printed dots"),
    ("retro_crt", "Retro CRT", "Curved tube with scanlines"),
    (
        "vhs",
        "VHS",
        "Worn tape with colour bleed and tracking errors",
    ),
    ("handheld", "Handheld", "Chunky pixels in four greens"),
    ("miniature", "Miniature", "Tilt-shift model village"),
];

/// The passes of a ready-made look.
pub fn preset(name: &str) -> Option<Vec<Effect>> {
    let grade = |temperature, vibrance, lift| {
        Effect::ColorGrade(ColorGradeConfig {
            temperature,
            vibrance,
            lift,
            ..Default::default()
        })
    };
    let bloom = |threshold, intensity, radius| {
        Effect::Bloom(BloomConfig {
            soft: true,
            threshold,
            intensity,
            radius,
        })
    };
    let vignette = |strength| {
        Effect::Vignette(VignetteConfig {
            strength,
            ..Default::default()
        })
    };
    let grain = |intensity| {
        Effect::FilmGrain(FilmGrainConfig {
            intensity,
            ..Default::default()
        })
    };
    let adjust = |brightness, contrast, saturation| {
        Effect::BrightnessContrastSaturation(BrightnessContrastSaturationConfig {
            brightness,
            contrast,
            saturation,
        })
    };
    Some(match normalized(name).as_str() {
        "cinematic" => vec![
            bloom(0.7, 0.45, 24),
            grade(0.08, 0.15, 0.0),
            adjust(0.0, 0.12, 0.0),
            vignette(0.35),
            grain(0.05),
        ],
        "vivid" => vec![
            grade(0.03, 0.5, 0.0),
            adjust(0.01, 0.1, 0.1),
            Effect::Sharpen(SharpenConfig { strength: 0.35 }),
        ],
        "dream" => vec![bloom(0.45, 0.7, 48), grade(0.12, 0.1, 0.08), vignette(0.2)],
        "noir" => vec![
            Effect::Grayscale(GrayscaleConfig { amount: 1.0 }),
            adjust(-0.02, 0.45, 0.0),
            vignette(0.6),
            grain(0.08),
        ],
        "horror" => vec![
            grade(-0.3, 0.0, -0.05),
            adjust(-0.05, 0.2, -0.55),
            Effect::ChromaticAberration(ChromaticAberrationConfig {
                offset_pixels: 1.5,
                angle_degrees: 0.0,
            }),
            vignette(0.8),
            grain(0.1),
        ],
        "vintage" => vec![
            Effect::Duotone(DuotoneConfig {
                amount: 0.65,
                ..Default::default()
            }),
            adjust(0.03, -0.12, 0.0),
            vignette(0.45),
            grain(0.06),
        ],
        "comic" => vec![
            adjust(0.08, 0.05, 0.4),
            // Inked first, or the outline would trace every dot.
            Effect::Outline(OutlineConfig::default()),
            Effect::Halftone(HalftoneConfig {
                amount: 0.4,
                ..Default::default()
            }),
        ],
        "retro_crt" => vec![bloom(0.6, 0.35, 10), Effect::Crt(CrtConfig::default())],
        "vhs" => vec![
            Effect::ChromaticAberration(ChromaticAberrationConfig {
                offset_pixels: 3.0,
                angle_degrees: 0.0,
            }),
            adjust(0.02, -0.08, -0.15),
            Effect::Glitch(GlitchConfig {
                strength: 0.18,
                ..Default::default()
            }),
            Effect::Crt(CrtConfig {
                curvature: 0.0,
                scanlines: 0.18,
                mask: 0.0,
                ..Default::default()
            }),
            Effect::FilmGrain(FilmGrainConfig {
                intensity: 0.12,
                size: 2.0,
                colored: true,
            }),
        ],
        "handheld" => vec![
            Effect::Pixelate(PixelateConfig { block_size: 4 }),
            Effect::Palette(PaletteConfig {
                palette: PaletteKind::Gameboy,
                dither_strength: 0.0,
            }),
        ],
        "miniature" => vec![
            Effect::TiltShift(TiltShiftConfig::default()),
            grade(0.05, 0.6, 0.0),
            adjust(0.02, 0.12, 0.15),
        ],
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every effect's settings and defaults, as the manual writes them.
    fn documented_settings(effect: &mut Effect) -> String {
        let settings: Vec<String> = effect
            .params()
            .into_iter()
            .map(|param| {
                let value = match param.value {
                    ParamMut::Number { value, .. } => value.to_string(),
                    ParamMut::Count { value, .. } => value.to_string(),
                    ParamMut::Levels(value) => value.to_string(),
                    ParamMut::Toggle(value) => value.to_string(),
                    ParamMut::Color([r, g, b, _]) => format!("{r}, {g}, {b}"),
                    ParamMut::Choice(choice) => choice.options()[choice.index()].0.to_string(),
                };
                format!("`{}` ({value})", param.name)
            })
            .collect();
        settings.join(", ")
    }

    #[test]
    fn the_manual_lists_every_effect_and_preset() {
        let page = include_str!("../../docs/manual/post-processing.md");
        for mut effect in Effect::all() {
            let row = format!("| `{}` |", effect.name());
            let settings = format!("| {} |", documented_settings(&mut effect));
            assert!(
                page.lines()
                    .any(|line| line.starts_with(&row) && line.ends_with(&settings)),
                "docs/manual/post-processing.md needs a row {row} ... {settings}"
            );
        }
        for (name, ..) in PRESETS {
            assert!(page.contains(&format!("| `{name}` |")), "{name} is missing");
        }
    }
}

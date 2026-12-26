//! Editor themes: the presets, the user's own themes, contrast checks,
//! generating a theme from one color, sharing themes as text, and the light or
//! dark setting of the operating system.

use serde::{Deserialize, Serialize};

use super::app::EditorConfig;
use super::ui::{Rgba, Theme, contrast_ratio, relative_luminance};

/// `EditorSettings::theme_name` while one of the user's own themes is active.
pub(crate) const CUSTOM: &str = "custom";
/// Starts a reference to one of the user's own themes.
const CUSTOM_PREFIX: &str = "custom:";
/// File extension of an exported theme.
pub(crate) const THEME_EXTENSION: &str = "neotheme";
const MAX_THEME_TEXT: usize = 64 * 1024;
pub(crate) const MAX_NAME: usize = 40;

/// One of the user's own themes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NamedTheme {
    pub name: String,
    pub theme: Theme,
}

// ---- Presets ---------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PresetKind {
    Dark,
    Light,
    HighContrast,
}

impl PresetKind {
    pub(crate) const ALL: [Self; 3] = [Self::Dark, Self::Light, Self::HighContrast];

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Light => "Light",
            Self::HighContrast => "High contrast",
        }
    }
}

pub(crate) struct Preset {
    pub id: &'static str,
    pub label: &'static str,
    pub kind: PresetKind,
    colors: Palette,
}

struct Palette {
    panel: u32,
    panel_alt: u32,
    toolbar: u32,
    header: u32,
    viewport_bg: u32,
    border: u32,
    text: u32,
    text_dim: u32,
    button: u32,
    button_hover: u32,
    button_active: u32,
    field: u32,
    field_focus: u32,
    accent: u32,
    selection: u32,
    danger: u32,
}

const fn hex(value: u32) -> Rgba {
    [(value >> 16) as u8, (value >> 8) as u8, value as u8, 255]
}

impl Preset {
    pub(crate) fn theme(&self) -> Theme {
        let c = &self.colors;
        let text = hex(c.text);
        Theme {
            panel: hex(c.panel),
            panel_alt: hex(c.panel_alt),
            toolbar: hex(c.toolbar),
            viewport_bg: hex(c.viewport_bg),
            border: hex(c.border),
            text,
            text_dim: hex(c.text_dim),
            button: hex(c.button),
            button_hover: hex(c.button_hover),
            button_active: hex(c.button_active),
            field: hex(c.field),
            field_focus: hex(c.field_focus),
            accent: hex(c.accent),
            selection: hex(c.selection),
            danger: hex(c.danger),
            splitter: hex(c.border),
            splitter_hover: hex(c.accent),
            header: hex(c.header),
            grid: [text[0], text[1], text[2], 18],
            corner_radius: 4.0,
        }
    }
}

macro_rules! preset {
    ($id:literal, $label:literal, $kind:ident,
     surfaces $panel:literal $panel_alt:literal $toolbar:literal $header:literal $viewport:literal $border:literal,
     text $text:literal $dim:literal,
     buttons $button:literal $hover:literal $active:literal,
     fields $field:literal $focus:literal,
     marks $accent:literal $selection:literal $danger:literal) => {
        Preset {
            id: $id,
            label: $label,
            kind: PresetKind::$kind,
            colors: Palette {
                panel: $panel,
                panel_alt: $panel_alt,
                toolbar: $toolbar,
                header: $header,
                viewport_bg: $viewport,
                border: $border,
                text: $text,
                text_dim: $dim,
                button: $button,
                button_hover: $hover,
                button_active: $active,
                field: $field,
                field_focus: $focus,
                accent: $accent,
                selection: $selection,
                danger: $danger,
            },
        }
    };
}

/// Every preset. Ids are stored in `editor.json`, so keep them.
pub(crate) const PRESETS: &[Preset] = &[
    preset!("dark_plus", "Dark+", Dark,
        surfaces 0x252526 0x2d2d2d 0x3c3c3c 0x333333 0x1e1e1e 0x454545,
        text 0xd4d4d4 0xa6a6a6,
        buttons 0x0e639c 0x1177bb 0x094771,
        fields 0x3c3c3c 0x2d2d2d,
        marks 0x007acc 0xffc759 0xff6b6b),
    preset!("graphite", "Graphite", Dark,
        surfaces 0x1c1c1c 0x272727 0x141414 0x212121 0x0d0d0d 0x3a3a3a,
        text 0xe6e6e6 0xa3a3a3,
        buttons 0x3a3a3a 0x484848 0x37455f,
        fields 0x121212 0x171717,
        marks 0x8fb1ff 0xffcc66 0xff6b6b),
    preset!("slate", "Slate", Dark,
        surfaces 0x282c34 0x31363f 0x21252b 0x2c313a 0x1e2127 0x434956,
        text 0xd7dae0 0xa3abb9,
        buttons 0x3d6aa3 0x4a7dbd 0x36506f,
        fields 0x1d2026 0x21252b,
        marks 0x61afef 0xe5c07b 0xf0828a),
    preset!("midnight", "Midnight", Dark,
        surfaces 0x161b2e 0x1f2640 0x111626 0x1b2138 0x0c101c 0x313a5c,
        text 0xdfe5f7 0x97a2c4,
        buttons 0x34407a 0x414f94 0x2a3567,
        fields 0x0f1424 0x131a2f,
        marks 0x7aa2f7 0xffc777 0xf7768e),
    preset!("arctic", "Arctic", Dark,
        surfaces 0x2e3440 0x3b4252 0x272c36 0x343b49 0x242933 0x4c566a,
        text 0xeceff4 0xb4bdcd,
        buttons 0x4c6a91 0x5a7ba7 0x43597a,
        fields 0x272c36 0x2b303b,
        marks 0x88c0d0 0xebcb8b 0xf08d95),
    preset!("evergreen", "Evergreen", Dark,
        surfaces 0x1f2a26 0x293732 0x19221f 0x24302c 0x131a18 0x3c4d46,
        text 0xdfe9e2 0x9db3a7,
        buttons 0x2f6b55 0x3a8066 0x2a5546,
        fields 0x161f1c 0x1a2521,
        marks 0x7fd1ae 0xf2c879 0xf0807a),
    preset!("rosewood", "Rosewood", Dark,
        surfaces 0x211d2e 0x2b2640 0x1a1725 0x262137 0x171421 0x443d5c,
        text 0xe6e0f4 0xa8a0c2,
        buttons 0x6b4a7d 0x7d5892 0x4a3a5e,
        fields 0x171421 0x1c1829,
        marks 0xebbcba 0xf6c177 0xeb6f92),
    preset!("ember", "Ember", Dark,
        surfaces 0x2a211c 0x362b25 0x211a16 0x302620 0x1a1410 0x504138,
        text 0xf0e4d8 0xb9a695,
        buttons 0x8a4b2a 0xa05a35 0x5f3a26,
        fields 0x1d1612 0x241b16,
        marks 0xf59e5b 0xffd479 0xff7066),
    preset!("gruvbox_dark", "Gruvbox Dark", Dark,
        surfaces 0x282828 0x32302f 0x3c3836 0x32302f 0x1d2021 0x504945,
        text 0xebdbb2 0xb5a595,
        buttons 0x458588 0x689d6a 0x076678,
        fields 0x3c3836 0x32302f,
        marks 0xfabd2f 0xfabd2f 0xff7a66),
    preset!("dracula", "Dracula", Dark,
        surfaces 0x282a36 0x303241 0x21222c 0x21222c 0x1e1f28 0x44475a,
        text 0xf8f8f2 0xbfc2cd,
        buttons 0x6272a4 0x7987be 0x44475a,
        fields 0x353746 0x44475a,
        marks 0xffb86c 0x8be9fd 0xff6e6e),
    preset!("monokai", "Monokai", Dark,
        surfaces 0x272822 0x30312b 0x20211c 0x20211c 0x1c1d19 0x49483e,
        text 0xf8f8f2 0xbbb596,
        buttons 0x49869c 0x5aa0b8 0x49483e,
        fields 0x373830 0x414239,
        marks 0xfd971f 0xfd971f 0xff6a9c),
    preset!("solarized_dark", "Solarized Dark", Dark,
        surfaces 0x002b36 0x073642 0x00212a 0x00212a 0x001b22 0x586e75,
        text 0xd3dee0 0x93a6aa,
        buttons 0x268bd2 0x2aa198 0x0e4b5a,
        fields 0x073642 0x002b36,
        marks 0xcb9900 0x2aa198 0xf2685f),
    preset!("light_plus", "Light+", Light,
        surfaces 0xf3f3f3 0xe6e6e6 0xdddddd 0xe6e6e6 0xfafafa 0xc6c6c6,
        text 0x1e1e1e 0x565656,
        buttons 0x0069b4 0x1177bb 0xcce8ff,
        fields 0xffffff 0xf5f5f5,
        marks 0x0072c2 0xb46a00 0xb82416),
    preset!("paper", "Paper", Light,
        surfaces 0xf7f5f1 0xebe8e2 0xe4e0d8 0xefece6 0xfcfbf9 0xcfc9be,
        text 0x2b2925 0x5c574e,
        buttons 0x44617b 0x52738f 0xd5e0ea,
        fields 0xffffff 0xffffff,
        marks 0x2f6f9f 0xa85a06 0xb3261e),
    preset!("meadow", "Meadow", Light,
        surfaces 0xf1f7f1 0xe2ede3 0xd6e5d8 0xe8f1e9 0xf9fcf9 0xb9ccbc,
        text 0x1f2d24 0x4a5e50,
        buttons 0x2b7a4f 0x33905d 0xc3e3ce,
        fields 0xffffff 0xfbfefb,
        marks 0x1f7a49 0xa85d00 0xb3261e),
    preset!("lilac", "Lilac", Light,
        surfaces 0xf5f3fb 0xe9e5f5 0xdfd9f0 0xeeebf8 0xfcfbfe 0xc6bde0,
        text 0x2a2440 0x5a5274,
        buttons 0x6a4fb3 0x7a5fc6 0xd9cff5,
        fields 0xffffff 0xfdfcff,
        marks 0x6a4fc4 0xa85d00 0xb3214a),
    preset!("gruvbox_light", "Gruvbox Light", Light,
        surfaces 0xf2e5bc 0xebdbb2 0xe0cfa6 0xe6d6ac 0xfbf1c7 0xc5b18d,
        text 0x3c3836 0x5a504a,
        buttons 0x076678 0x0b7a8f 0xd0c196,
        fields 0xfbf1c7 0xfff8d8,
        marks 0xaf3a03 0x9a6200 0x9d0006),
    preset!("solarized_light", "Solarized Light", Light,
        surfaces 0xf7f0dc 0xeee8d5 0xe6dfca 0xebe4cf 0xfdf6e3 0xcdc5ae,
        text 0x264650 0x4d6066,
        buttons 0x1f76b4 0x2f87c9 0xc9dfe9,
        fields 0xfffbef 0xfffdf6,
        marks 0x1f76b4 0x966f00 0xb8261f),
    preset!("contrast_dark", "Contrast Dark", HighContrast,
        surfaces 0x000000 0x1a1a1a 0x000000 0x0d0d0d 0x000000 0xb8b8b8,
        text 0xffffff 0xdadada,
        buttons 0x003a70 0x00529e 0x004c8c,
        fields 0x000000 0x101010,
        marks 0xffd60a 0x00e5ff 0xff8f8f),
    preset!("contrast_light", "Contrast Light", HighContrast,
        surfaces 0xffffff 0xececec 0xffffff 0xf2f2f2 0xffffff 0x3c3c3c,
        text 0x000000 0x303030,
        buttons 0x00418a 0x0053b0 0xb8d8ff,
        fields 0xffffff 0xffffff,
        marks 0x0043a8 0x8a3700 0xa00000),
];

pub(crate) fn theme_preset(name: &str) -> Option<Theme> {
    PRESETS
        .iter()
        .find(|preset| preset.id == name)
        .map(Preset::theme)
}

/// Dark themes have text that is lighter than their panels.
pub(crate) fn is_dark(theme: &Theme) -> bool {
    relative_luminance(theme.panel) < relative_luminance(theme.text)
}

// ---- What each color is for ------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Slot {
    Panel,
    PanelAlt,
    Toolbar,
    Header,
    Viewport,
    Text,
    TextDim,
    Button,
    ButtonHover,
    ButtonActive,
    Field,
    FieldFocus,
    Accent,
    Selection,
    Danger,
    Border,
    Splitter,
    SplitterHover,
    Grid,
}

/// The colors by group, each with its name and what it colors.
pub(crate) const SLOTS: &[(&str, &[(Slot, &str, &str)])] = &[
    (
        "Surfaces",
        &[
            (Slot::Panel, "Panels", "Side panels, menus and dialogs"),
            (
                Slot::PanelAlt,
                "Raised",
                "Rows, cards and the gaps between panels",
            ),
            (Slot::Toolbar, "Toolbar", "The top bar and the status bar"),
            (Slot::Header, "Headers", "Panel titles and folding sections"),
            (Slot::Viewport, "Backdrop", "Behind the scene and the Hub"),
        ],
    ),
    (
        "Text",
        &[
            (Slot::Text, "Text", "Names, values and labels"),
            (
                Slot::TextDim,
                "Quiet text",
                "Hints, paths and icons at rest",
            ),
        ],
    ),
    (
        "Controls",
        &[
            (Slot::Button, "Buttons", "The face of buttons and dropdowns"),
            (
                Slot::ButtonHover,
                "Buttons under the pointer",
                "Dropdowns in the Hub",
            ),
            (
                Slot::ButtonActive,
                "Selected rows",
                "The chosen row in lists and menus",
            ),
            (Slot::Field, "Fields", "Text fields, sliders and checkboxes"),
            (
                Slot::FieldFocus,
                "Fields being edited",
                "The text field that has the caret",
            ),
        ],
    ),
    (
        "Highlights",
        &[
            (
                Slot::Accent,
                "Accent",
                "Active tools, focus and section icons",
            ),
            (
                Slot::Selection,
                "Scene selection",
                "Outlines of what is selected in the scene",
            ),
            (Slot::Danger, "Danger", "Errors and anything that deletes"),
        ],
    ),
    (
        "Lines",
        &[
            (Slot::Border, "Borders", "Lines around panels and fields"),
            (
                Slot::Splitter,
                "Panel edges",
                "The handles between docked panels",
            ),
            (
                Slot::SplitterHover,
                "Panel edges, dragged",
                "The handle under the pointer",
            ),
            (Slot::Grid, "Scene grid", "Grid lines in 2D scenes"),
        ],
    ),
];

pub(crate) fn slot_label(slot: Slot) -> (&'static str, &'static str) {
    SLOTS
        .iter()
        .flat_map(|(_, slots)| slots.iter())
        .find(|(candidate, ..)| *candidate == slot)
        .map_or(("", ""), |(_, label, help)| (label, help))
}

/// Every slot, in the order the editor lists them.
pub(crate) fn all_slots() -> impl Iterator<Item = Slot> {
    SLOTS
        .iter()
        .flat_map(|(_, slots)| slots.iter().map(|(slot, ..)| *slot))
}

impl Slot {
    /// Names used in exported themes: the fields of [`Theme`].
    fn key(self) -> &'static str {
        match self {
            Self::Panel => "panel",
            Self::PanelAlt => "panel_alt",
            Self::Toolbar => "toolbar",
            Self::Header => "header",
            Self::Viewport => "viewport_bg",
            Self::Text => "text",
            Self::TextDim => "text_dim",
            Self::Button => "button",
            Self::ButtonHover => "button_hover",
            Self::ButtonActive => "button_active",
            Self::Field => "field",
            Self::FieldFocus => "field_focus",
            Self::Accent => "accent",
            Self::Selection => "selection",
            Self::Danger => "danger",
            Self::Border => "border",
            Self::Splitter => "splitter",
            Self::SplitterHover => "splitter_hover",
            Self::Grid => "grid",
        }
    }

    pub(crate) fn get(self, theme: &Theme) -> Rgba {
        *self.of(&mut theme.clone())
    }

    pub(crate) fn of(self, theme: &mut Theme) -> &mut Rgba {
        match self {
            Self::Panel => &mut theme.panel,
            Self::PanelAlt => &mut theme.panel_alt,
            Self::Toolbar => &mut theme.toolbar,
            Self::Header => &mut theme.header,
            Self::Viewport => &mut theme.viewport_bg,
            Self::Text => &mut theme.text,
            Self::TextDim => &mut theme.text_dim,
            Self::Button => &mut theme.button,
            Self::ButtonHover => &mut theme.button_hover,
            Self::ButtonActive => &mut theme.button_active,
            Self::Field => &mut theme.field,
            Self::FieldFocus => &mut theme.field_focus,
            Self::Accent => &mut theme.accent,
            Self::Selection => &mut theme.selection,
            Self::Danger => &mut theme.danger,
            Self::Border => &mut theme.border,
            Self::Splitter => &mut theme.splitter,
            Self::SplitterHover => &mut theme.splitter_hover,
            Self::Grid => &mut theme.grid,
        }
    }

    /// Only the grid is drawn over something that should show through.
    pub(crate) fn has_alpha(self) -> bool {
        self == Self::Grid
    }

    /// What this color is drawn on, and the contrast WCAG 2.2 asks for there:
    /// 4.5 for text, 3 for outlines and icons.
    fn drawn_on(self) -> (&'static [Slot], f32) {
        match self {
            Self::Text => (
                &[
                    Slot::Panel,
                    Slot::PanelAlt,
                    Slot::Toolbar,
                    Slot::Header,
                    Slot::Field,
                    Slot::FieldFocus,
                ],
                4.5,
            ),
            Self::TextDim => (
                &[Slot::Panel, Slot::PanelAlt, Slot::Toolbar, Slot::Header],
                4.5,
            ),
            Self::Danger => (&[Slot::Panel], 4.5),
            Self::Accent => (&[Slot::Panel, Slot::PanelAlt], 3.0),
            Self::Selection => (&[Slot::Viewport], 3.0),
            _ => (&[], 0.0),
        }
    }
}

// ---- Contrast --------------------------------------------------------------

/// The background on which a color is hardest to see.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Contrast {
    pub on: Slot,
    pub ratio: f32,
    pub needed: f32,
}

impl Contrast {
    pub(crate) fn passes(&self) -> bool {
        self.ratio >= self.needed
    }
}

/// `None` for colors that nothing has to be read in.
pub(crate) fn contrast_of(theme: &Theme, slot: Slot) -> Option<Contrast> {
    let (backgrounds, needed) = slot.drawn_on();
    let color = slot.get(theme);
    backgrounds
        .iter()
        .map(|on| Contrast {
            on: *on,
            ratio: contrast_ratio(color, on.get(theme)),
            needed,
        })
        .min_by(|a, b| a.ratio.total_cmp(&b.ratio))
}

pub(crate) fn contrast_problems(theme: &Theme) -> Vec<Slot> {
    all_slots()
        .filter(|slot| contrast_of(theme, *slot).is_some_and(|contrast| !contrast.passes()))
        .collect()
}

/// The nearest shade of a color that can be read on everything it is drawn on.
/// Surfaces that are themselves too different get the best shade there is.
pub(crate) fn readable_shade(theme: &Theme, slot: Slot) -> Rgba {
    let (backgrounds, needed) = slot.drawn_on();
    let color = slot.get(theme);
    let worst = |candidate: Rgba| {
        backgrounds
            .iter()
            .map(|on| contrast_ratio(candidate, on.get(theme)))
            .fold(f32::INFINITY, f32::min)
    };
    let (lightness, chroma, hue) = to_oklch(color);
    let mut best = (worst(color), color);
    // Look further and further from where it is, both lighter and darker.
    for step in 0..=100 {
        let distance = step as f32 * 0.01;
        for target in [lightness + distance, lightness - distance] {
            if !(0.0..=1.0).contains(&target) {
                continue;
            }
            let mut candidate = from_oklch(target, chroma, hue);
            candidate[3] = color[3];
            let ratio = worst(candidate);
            if ratio >= needed {
                return candidate;
            }
            if ratio > best.0 {
                best = (ratio, candidate);
            }
        }
    }
    best.1
}

/// Make everything readable. Returns how many colors changed.
pub(crate) fn fix_contrast(theme: &mut Theme) -> usize {
    let problems = contrast_problems(theme);
    for slot in &problems {
        let color = readable_shade(theme, *slot);
        *slot.of(theme) = color;
    }
    problems.len()
}

// ---- OKLCH -----------------------------------------------------------------

fn to_linear(channel: u8) -> f32 {
    let value = channel as f32 / 255.0;
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn from_linear(value: f32) -> f32 {
    if value <= 0.003_130_8 {
        value * 12.92
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    }
}

/// Perceived lightness (0-1), colorfulness (0-0.4) and hue in degrees.
pub(crate) fn to_oklch(color: Rgba) -> (f32, f32, f32) {
    let [r, g, b] = [
        to_linear(color[0]),
        to_linear(color[1]),
        to_linear(color[2]),
    ];
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    let lightness = 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s;
    let a = 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s;
    let b = 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s;
    (
        lightness,
        a.hypot(b),
        b.atan2(a).to_degrees().rem_euclid(360.0),
    )
}

fn oklch_channels(lightness: f32, chroma: f32, hue: f32) -> [f32; 3] {
    let (sin, cos) = hue.to_radians().sin_cos();
    let (a, b) = (chroma * cos, chroma * sin);
    let l = (lightness + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (lightness - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (lightness - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_4 * s,
        -0.004_196_086 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
}

/// The closest color a display can show: too colorful ones lose colorfulness
/// rather than change hue.
pub(crate) fn from_oklch(lightness: f32, chroma: f32, hue: f32) -> Rgba {
    let lightness = lightness.clamp(0.0, 1.0);
    let fits = |chroma: f32| {
        oklch_channels(lightness, chroma, hue)
            .iter()
            .all(|value| (-0.0005..=1.0005).contains(value))
    };
    let mut chroma = chroma.max(0.0);
    if !fits(chroma) {
        let (mut low, mut high) = (0.0, chroma);
        for _ in 0..16 {
            let middle = (low + high) * 0.5;
            if fits(middle) {
                low = middle
            } else {
                high = middle
            }
        }
        chroma = low;
    }
    let [r, g, b] = oklch_channels(lightness, chroma, hue)
        .map(|value| (from_linear(value.clamp(0.0, 1.0)) * 255.0).round() as u8);
    [r, g, b, 255]
}

// ---- A theme from one color ------------------------------------------------

/// A whole theme around `accent`. `tint` (0-1) is how much of the accent's hue
/// the surfaces take on.
pub(crate) fn generate(accent: Rgba, dark: bool, tint: f32) -> Theme {
    let (accent_l, accent_c, hue) = to_oklch(accent);
    // A grey accent has no hue to share.
    let has_hue = accent_c > 0.02;
    let surface_c = if has_hue {
        0.035 * tint.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let vivid = if has_hue {
        accent_c.clamp(0.06, 0.2)
    } else {
        0.0
    };
    let surface = |lightness: f32| from_oklch(lightness, surface_c, hue);
    // Selection outlines have to stand out from accent-colored things.
    let warm = 80.0_f32;
    let apart = (hue - warm + 180.0).rem_euclid(360.0) - 180.0;
    let selection_hue = if has_hue && apart.abs() < 40.0 {
        220.0
    } else {
        warm
    };
    let mut theme = if dark {
        Theme {
            panel: surface(0.265),
            panel_alt: surface(0.31),
            toolbar: surface(0.235),
            header: surface(0.29),
            viewport_bg: surface(0.2),
            border: surface(0.4),
            text: from_oklch(0.93, surface_c * 0.3, hue),
            text_dim: from_oklch(0.74, surface_c * 0.8, hue),
            button: from_oklch(0.45, vivid * 0.75, hue),
            button_hover: from_oklch(0.51, vivid * 0.8, hue),
            button_active: from_oklch(0.4, vivid * 0.55, hue),
            field: surface(0.215),
            field_focus: surface(0.235),
            accent: from_oklch(accent_l.clamp(0.66, 0.88), accent_c, hue),
            selection: from_oklch(0.85, 0.13, selection_hue),
            danger: from_oklch(0.72, 0.17, 22.0),
            ..Theme::default()
        }
    } else {
        Theme {
            panel: surface(0.965),
            panel_alt: surface(0.93),
            toolbar: surface(0.905),
            header: surface(0.945),
            viewport_bg: surface(0.985),
            border: surface(0.82),
            text: from_oklch(0.25, surface_c * 0.8, hue),
            text_dim: from_oklch(0.44, surface_c, hue),
            button: from_oklch(0.5, vivid * 0.85, hue),
            button_hover: from_oklch(0.56, vivid * 0.9, hue),
            button_active: from_oklch(0.88, vivid * 0.4, hue),
            field: from_oklch(1.0, 0.0, 0.0),
            field_focus: from_oklch(1.0, 0.0, 0.0),
            accent: from_oklch(accent_l.clamp(0.4, 0.58), accent_c, hue),
            selection: from_oklch(0.55, 0.12, selection_hue),
            danger: from_oklch(0.5, 0.18, 27.0),
            ..Theme::default()
        }
    };
    theme.splitter = theme.border;
    theme.splitter_hover = theme.accent;
    theme.grid = [theme.text[0], theme.text[1], theme.text[2], 18];
    fix_contrast(&mut theme);
    theme.splitter_hover = theme.accent;
    theme
}

// ---- Sharing ---------------------------------------------------------------

/// `#RRGGBB`, or `#RRGGBBAA` when it is see-through.
pub(crate) fn hex_text(color: Rgba) -> String {
    let [r, g, b, a] = color;
    if a == 255 {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
    }
}

/// Reads `#RGB`, `#RRGGBB` and `#RRGGBBAA`, with or without the `#`.
pub(crate) fn parse_hex_color(text: &str) -> Option<Rgba> {
    let digits = text.trim().trim_start_matches('#');
    let values: Vec<u8> = digits
        .chars()
        .map(|digit| digit.to_digit(16).map(|value| value as u8))
        .collect::<Option<_>>()?;
    let pair = |index: usize| values[index] * 16 + values[index + 1];
    match values.len() {
        3 => Some([values[0] * 17, values[1] * 17, values[2] * 17, 255]),
        6 => Some([pair(0), pair(2), pair(4), 255]),
        8 => Some([pair(0), pair(2), pair(4), pair(6)]),
        _ => None,
    }
}

/// The text form of a theme, for files and the clipboard.
pub(crate) fn theme_to_text(named: &NamedTheme) -> String {
    let mut lines = vec![
        "{".to_string(),
        "  \"neolove_theme\": 1,".to_string(),
        format!(
            "  \"name\": {},",
            serde_json::Value::from(named.name.as_str())
        ),
        format!("  \"corner_radius\": {},", named.theme.corner_radius),
        "  \"colors\": {".to_string(),
    ];
    let slots: Vec<Slot> = all_slots().collect();
    for (index, slot) in slots.iter().enumerate() {
        let comma = if index + 1 == slots.len() { "" } else { "," };
        lines.push(format!(
            "    \"{}\": \"{}\"{comma}",
            slot.key(),
            hex_text(slot.get(&named.theme))
        ));
    }
    lines.extend(["  }".to_string(), "}\n".to_string()]);
    lines.join("\n")
}

/// Reads what [`theme_to_text`] writes. Colors that are missing are taken from
/// a preset with a similar panel color; unknown ones are ignored, so themes
/// from newer versions still load.
pub(crate) fn theme_from_text(text: &str) -> Result<NamedTheme, String> {
    if text.trim().is_empty() {
        return Err("There is no theme here. Copy a theme's text first.".to_string());
    }
    if text.len() > MAX_THEME_TEXT {
        return Err("This is too long to be a theme.".to_string());
    }
    let not_a_theme = "This isn't a NeoLOVE theme. A theme is a block of text that starts with { \"neolove_theme\"";
    let value: serde_json::Value =
        serde_json::from_str(text.trim()).map_err(|_| not_a_theme.to_string())?;
    let object = value.as_object().ok_or(not_a_theme)?;
    let colors = match object.get("colors") {
        Some(colors) => colors
            .as_object()
            .ok_or("The theme's \"colors\" must be a list of names and colors.")?,
        // The theme part of an editor.json.
        None => object,
    };
    let mut found = Vec::new();
    for slot in all_slots() {
        let Some(value) = colors.get(slot.key()) else {
            continue;
        };
        let color = match value {
            serde_json::Value::String(text) => parse_hex_color(text),
            other => serde_json::from_value::<Rgba>(other.clone()).ok(),
        };
        let color = color.ok_or_else(|| {
            format!(
                "The color \"{}\" is {value}. Write it like \"#3A6EA5\".",
                slot.key()
            )
        })?;
        found.push((slot, color));
    }
    if found.is_empty() {
        return Err(not_a_theme.to_string());
    }
    let light = found
        .iter()
        .find(|(slot, _)| *slot == Slot::Panel)
        .is_some_and(|(_, color)| relative_luminance(*color) > 0.3);
    let mut theme =
        theme_preset(if light { "light_plus" } else { "dark_plus" }).unwrap_or_default();
    for (slot, color) in found {
        *slot.of(&mut theme) = color;
    }
    let radius = object
        .get("corner_radius")
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(4.0);
    theme.corner_radius = clean_radius(radius as f32);
    let name = object
        .get("name")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let name = clean_name(name).unwrap_or_else(|| "Imported theme".to_string());
    Ok(NamedTheme { name, theme })
}

pub(crate) fn clean_radius(radius: f32) -> f32 {
    if radius.is_finite() {
        radius.clamp(0.0, 11.0)
    } else {
        4.0
    }
}

/// A name without control characters, no longer than [`MAX_NAME`].
fn clean_name(name: &str) -> Option<String> {
    let name: String = name.chars().filter(|c| !c.is_control()).collect();
    let name: String = name.trim().chars().take(MAX_NAME).collect();
    let name = name.trim_end().to_string();
    (!name.is_empty()).then_some(name)
}

// ---- The user's themes -----------------------------------------------------

/// The theme settings of the editor: which theme is used, and the user's own.
///
/// A theme is referred to by a preset's id, or by `custom:` and the name of one
/// of the user's own.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ThemeLibrary {
    pub active: String,
    pub customs: Vec<NamedTheme>,
    /// Use `light` or `dark`, whichever the system is set to.
    pub follow_system: bool,
    pub light: String,
    pub dark: String,
    /// Retained when there are no custom themes, as older versions did.
    legacy: Theme,
}

pub(crate) fn custom_ref(name: &str) -> String {
    format!("{CUSTOM_PREFIX}{name}")
}

impl ThemeLibrary {
    pub(crate) fn from_config(config: &EditorConfig) -> Self {
        let settings = &config.settings;
        let mut customs: Vec<NamedTheme> = Vec::new();
        for named in &config.custom_themes {
            let mut named = named.clone();
            named.name = clean_name(&named.name).unwrap_or_else(|| "My theme".to_string());
            named.name = unique_name(&customs, &named.name, None);
            customs.push(named);
        }
        let mut active = settings.theme_name.trim().to_string();
        if active == CUSTOM {
            // `custom_theme` is the only custom theme that older versions know,
            // so it is what they may have edited last.
            let name =
                clean_name(&settings.custom_theme_name).unwrap_or_else(|| "My theme".to_string());
            match customs.iter_mut().find(|named| named.name == name) {
                Some(named) => named.theme = config.custom_theme.clone(),
                None => customs.push(NamedTheme {
                    name: name.clone(),
                    theme: config.custom_theme.clone(),
                }),
            }
            active = custom_ref(&name);
        } else if customs.is_empty() && config.custom_theme != Theme::default() {
            // The palette someone made before there could be several.
            customs.push(NamedTheme {
                name: "My theme".to_string(),
                theme: config.custom_theme.clone(),
            });
        }
        let mut library = Self {
            active,
            customs,
            follow_system: settings.theme_follow_system,
            light: settings.theme_light.clone(),
            dark: settings.theme_dark.clone(),
            legacy: config.custom_theme.clone(),
        };
        library.repair();
        library
    }

    /// Replace references to themes that don't exist.
    fn repair(&mut self) {
        let missing = [&self.active, &self.light, &self.dark].map(|name| self.find(name).is_none());
        if missing[0] {
            self.active = "dark_plus".to_string();
        }
        if missing[1] {
            self.light = "light_plus".to_string();
        }
        if missing[2] {
            self.dark = "dark_plus".to_string();
        }
    }

    pub(crate) fn store(&self, config: &mut EditorConfig) {
        config.custom_themes = self.customs.clone();
        config.settings.theme_follow_system = self.follow_system;
        config.settings.theme_light = self.light.clone();
        config.settings.theme_dark = self.dark.clone();
        config.custom_theme = self.legacy.clone();
        match self.active.strip_prefix(CUSTOM_PREFIX) {
            Some(name) => {
                config.settings.theme_name = CUSTOM.to_string();
                config.settings.custom_theme_name = name.to_string();
                config.custom_theme = self.find(&self.active).unwrap_or_default();
            }
            None => config.settings.theme_name = self.active.clone(),
        }
        config.theme = self.current();
    }

    pub(crate) fn find(&self, reference: &str) -> Option<Theme> {
        match reference.strip_prefix(CUSTOM_PREFIX) {
            Some(name) => self
                .customs
                .iter()
                .find(|named| named.name == name)
                .map(|named| named.theme.clone()),
            None => theme_preset(reference),
        }
    }

    pub(crate) fn label(&self, reference: &str) -> String {
        match reference.strip_prefix(CUSTOM_PREFIX) {
            Some(name) => name.to_string(),
            None => PRESETS
                .iter()
                .find(|preset| preset.id == reference)
                .map_or("Dark+", |preset| preset.label)
                .to_string(),
        }
    }

    /// The reference of the theme on screen.
    pub(crate) fn current_ref(&self) -> &str {
        match (self.follow_system, system::prefers_dark()) {
            (true, Some(true)) => &self.dark,
            (true, Some(false)) => &self.light,
            _ => &self.active,
        }
    }

    pub(crate) fn current(&self) -> Theme {
        self.find(self.current_ref()).unwrap_or_default()
    }

    /// Use a theme. While following the system, it is used for the setting that
    /// matches it.
    pub(crate) fn choose(&mut self, reference: &str) {
        let Some(theme) = self.find(reference) else {
            return;
        };
        if self.follow_system {
            if is_dark(&theme) {
                self.dark = reference.to_string();
            } else {
                self.light = reference.to_string();
            }
            if system::prefers_dark().is_some_and(|dark| dark != is_dark(&theme)) {
                return;
            }
        }
        self.active = reference.to_string();
    }

    /// Add a theme under a free name and return its index.
    pub(crate) fn add(&mut self, named: NamedTheme) -> usize {
        let name = clean_name(&named.name).unwrap_or_else(|| "My theme".to_string());
        let name = unique_name(&self.customs, &name, None);
        self.customs.push(NamedTheme {
            name,
            theme: named.theme,
        });
        self.customs.len() - 1
    }

    pub(crate) fn rename(&mut self, index: usize, name: &str) -> Result<(), String> {
        let Some(old) = self.customs.get(index).map(|named| named.name.clone()) else {
            return Err("That theme is gone.".to_string());
        };
        let name = clean_name(name).ok_or("A theme needs a name.")?;
        if unique_name(&self.customs, &name, Some(index)) != name {
            return Err(format!("There already is a theme named \"{name}\"."));
        }
        self.customs[index].name = name.clone();
        let (old, new) = (custom_ref(&old), custom_ref(&name));
        for reference in [&mut self.active, &mut self.light, &mut self.dark] {
            if *reference == old {
                *reference = new.clone();
            }
        }
        Ok(())
    }

    pub(crate) fn delete(&mut self, index: usize) {
        if index < self.customs.len() {
            // Fall back to a preset of the same brightness.
            let dark = is_dark(&self.customs[index].theme);
            let reference = custom_ref(&self.customs[index].name);
            self.customs.remove(index);
            if self.active == reference {
                self.active = if dark { "dark_plus" } else { "light_plus" }.to_string();
            }
            if self.customs.is_empty() {
                self.legacy = Theme::default();
            }
            self.repair();
        }
    }

    pub(crate) fn custom_index(&self, reference: &str) -> Option<usize> {
        let name = reference.strip_prefix(CUSTOM_PREFIX)?;
        self.customs.iter().position(|named| named.name == name)
    }
}

/// `name`, or `name 2` and so on if another theme has it.
fn unique_name(customs: &[NamedTheme], name: &str, except: Option<usize>) -> String {
    let taken = |name: &str| {
        customs
            .iter()
            .enumerate()
            .any(|(index, named)| Some(index) != except && named.name.eq_ignore_ascii_case(name))
    };
    if !taken(name) {
        return name.to_string();
    }
    let stem: String = name.chars().take(MAX_NAME - 4).collect();
    (2..)
        .map(|number| format!("{} {number}", stem.trim_end()))
        .find(|name| !taken(name))
        .unwrap_or_default()
}

/// The theme that `config` asks for.
pub(crate) fn resolve(config: &EditorConfig) -> Theme {
    ThemeLibrary::from_config(config).current()
}

/// Bring the theme settings of a loaded config up to date.
pub(crate) fn normalize(config: &mut EditorConfig) {
    let library = ThemeLibrary::from_config(config);
    if library.follow_system {
        system::refresh();
    }
    library.store(config);
}

// ---- The system's light or dark setting ------------------------------------

pub(crate) mod system {
    use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

    const UNKNOWN: u8 = 0;
    const LIGHT: u8 = 1;
    const DARK: u8 = 2;

    static SETTING: AtomicU8 = AtomicU8::new(UNKNOWN);
    static ASKING: AtomicBool = AtomicBool::new(false);

    /// Whether the system is set to dark. `None` if it doesn't say.
    pub(crate) fn prefers_dark() -> Option<bool> {
        match SETTING.load(Ordering::Relaxed) {
            LIGHT => Some(false),
            DARK => Some(true),
            _ => None,
        }
    }

    /// Windows and macOS tell their windows.
    pub(crate) fn window_says(theme: Option<winit::window::Theme>) {
        if let Some(theme) = theme {
            let dark = theme == winit::window::Theme::Dark;
            SETTING.store(if dark { DARK } else { LIGHT }, Ordering::Relaxed);
        }
    }

    /// An answer is on its way.
    pub(crate) fn asking() -> bool {
        ASKING.load(Ordering::Relaxed)
    }

    /// Ask a Linux desktop, on a thread of its own.
    pub(crate) fn refresh() {
        if cfg!(test) || !cfg!(target_os = "linux") || ASKING.swap(true, Ordering::Relaxed) {
            return;
        }
        let asked = std::thread::Builder::new()
            .name("system-theme".to_string())
            .spawn(|| {
                if let Some(dark) = ask_desktop() {
                    SETTING.store(if dark { DARK } else { LIGHT }, Ordering::Relaxed);
                }
                ASKING.store(false, Ordering::Relaxed);
            });
        if asked.is_err() {
            ASKING.store(false, Ordering::Relaxed);
        }
    }

    fn ask_desktop() -> Option<bool> {
        let run = |program: &str, arguments: &[&str]| {
            std::process::Command::new(program)
                .args(arguments)
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output()
                .ok()
                .filter(|output| output.status.success())
                .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        };
        run(
            "gdbus",
            &[
                "call",
                "--session",
                "--timeout=2",
                "--dest=org.freedesktop.portal.Desktop",
                "--object-path=/org/freedesktop/portal/desktop",
                "--method=org.freedesktop.portal.Settings.Read",
                "org.freedesktop.appearance",
                "color-scheme",
            ],
        )
        .and_then(|answer| read_portal(&answer))
        .or_else(|| {
            run(
                "gsettings",
                &["get", "org.gnome.desktop.interface", "color-scheme"],
            )
            .and_then(|answer| read_gsettings(&answer))
        })
    }

    /// `(<<uint32 1>>,)`: 1 is dark, 2 is light, 0 is no preference.
    pub(super) fn read_portal(answer: &str) -> Option<bool> {
        let (_, value) = answer.split_once("uint32")?;
        let digits: String = value
            .trim_start()
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        match digits.as_str() {
            "1" => Some(true),
            "2" => Some(false),
            _ => None,
        }
    }

    pub(super) fn read_gsettings(answer: &str) -> Option<bool> {
        match answer.trim().trim_matches('\'') {
            "prefer-dark" => Some(true),
            "prefer-light" | "default" => Some(false),
            _ => None,
        }
    }

    #[cfg(test)]
    pub(crate) fn set_for_test(dark: Option<bool>) {
        let value = dark.map_or(UNKNOWN, |dark| if dark { DARK } else { LIGHT });
        SETTING.store(value, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_are_distinct_and_readable() {
        for (index, preset) in PRESETS.iter().enumerate() {
            let theme = preset.theme();
            assert!(
                PRESETS[..index]
                    .iter()
                    .all(|other| other.id != preset.id && other.label != preset.label)
            );
            let problems = contrast_problems(&theme);
            assert!(problems.is_empty(), "{}: {problems:?}", preset.label);
            match preset.kind {
                PresetKind::Dark => assert!(is_dark(&theme), "{}", preset.label),
                PresetKind::Light => assert!(!is_dark(&theme), "{}", preset.label),
                PresetKind::HighContrast => {
                    for slot in [Slot::Text, Slot::TextDim] {
                        assert!(
                            contrast_of(&theme, slot).unwrap().ratio >= 7.0,
                            "{}",
                            preset.label
                        );
                    }
                }
            }
        }
        assert_eq!(theme_preset("dark_plus"), Some(Theme::default()));
    }

    #[test]
    fn oklch_round_trips_and_stays_in_range() {
        for color in [
            [0, 0, 0, 255],
            [255, 255, 255, 255],
            [14, 99, 156, 255],
            [255, 0, 0, 255],
            [3, 200, 120, 255],
        ] {
            let (l, c, h) = to_oklch(color);
            let back = from_oklch(l, c, h);
            for channel in 0..3 {
                assert!(
                    (i32::from(back[channel]) - i32::from(color[channel])).abs() <= 1,
                    "{color:?} {back:?}"
                );
            }
        }
        // Far more colorful than a display can show: the hue stays.
        let (_, _, hue) = to_oklch(from_oklch(0.6, 0.9, 250.0));
        assert!((hue - 250.0).abs() < 3.0, "{hue}");
    }

    #[test]
    fn any_accent_makes_a_readable_theme() {
        for hue in (0..360).step_by(30) {
            for (lightness, chroma) in [(0.1, 0.05), (0.5, 0.0), (0.6, 0.2), (0.98, 0.02)] {
                for dark in [true, false] {
                    for tint in [0.0, 1.0] {
                        let theme = generate(from_oklch(lightness, chroma, hue as f32), dark, tint);
                        assert_eq!(is_dark(&theme), dark);
                        assert!(
                            contrast_problems(&theme).is_empty(),
                            "{hue} {lightness} {dark}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn fixing_contrast_keeps_the_hue_and_changes_little_else() {
        let mut theme = Theme::default();
        theme.text_dim = [90, 90, 90, 255];
        theme.danger = [120, 20, 20, 255];
        assert_eq!(contrast_problems(&theme), vec![Slot::TextDim, Slot::Danger]);
        let before = theme.clone();
        assert_eq!(fix_contrast(&mut theme), 2);
        assert!(contrast_problems(&theme).is_empty());
        assert_eq!(theme.text, before.text);
        let hues = [before.danger, theme.danger].map(|color| to_oklch(color).2);
        assert!((hues[0] - hues[1]).abs() < 12.0, "{hues:?}");
        // Black and white surfaces at once: nothing reads on both, but it ends.
        theme.panel = [0, 0, 0, 255];
        theme.panel_alt = [255, 255, 255, 255];
        fix_contrast(&mut theme);
        assert!(contrast_of(&theme, Slot::Text).unwrap().ratio > 3.0);
    }

    #[test]
    fn themes_survive_being_shared_as_text() {
        let named = NamedTheme {
            name: "Sea \"deep\"".to_string(),
            theme: generate([20, 120, 160, 255], true, 0.7),
        };
        let text = theme_to_text(&named);
        assert_eq!(theme_from_text(&text).unwrap(), named);
        // Part of a theme is completed from a similar preset.
        let partial = theme_from_text(r##"{"colors":{"panel":"#fff","later":"#000"}}"##).unwrap();
        assert_eq!(partial.theme.panel, [255; 4]);
        assert_eq!(partial.theme.text, theme_preset("light_plus").unwrap().text);
        assert_eq!(partial.name, "Imported theme");
        // The way editor.json writes colors.
        assert_eq!(
            theme_from_text(r#"{"panel":[1,2,3,255]}"#)
                .unwrap()
                .theme
                .panel,
            [1, 2, 3, 255]
        );
        for (text, message) in [
            ("", "no theme"),
            ("hello", "isn't a NeoLOVE theme"),
            ("[1]", "isn't a NeoLOVE theme"),
            ("{}", "isn't a NeoLOVE theme"),
            (r#"{"colors":3}"#, "must be a list"),
            (r#"{"colors":{"panel":"blue"}}"#, "\"panel\""),
            (r#"{"colors":{"panel":[1,2]}}"#, "\"panel\""),
        ] {
            let error = theme_from_text(text).unwrap_err();
            assert!(error.contains(message), "{text}: {error}");
        }
        assert!(theme_from_text(&" ".repeat(MAX_THEME_TEXT)).is_err());
        assert!(
            theme_from_text(&"x".repeat(MAX_THEME_TEXT + 1))
                .unwrap_err()
                .contains("too long")
        );
    }

    #[test]
    fn hex_colors_accept_what_people_type() {
        assert_eq!(parse_hex_color(" #0af "), Some([0, 170, 255, 255]));
        assert_eq!(parse_hex_color("3A6EA5"), Some([58, 110, 165, 255]));
        assert_eq!(parse_hex_color("#3A6EA580"), Some([58, 110, 165, 128]));
        for text in ["", "#", "12", "1234567", "aé345", "zzzzzz"] {
            assert_eq!(parse_hex_color(text), None, "{text}");
        }
        assert_eq!(hex_text([58, 110, 165, 128]), "#3A6EA580");
    }

    #[test]
    fn library_manages_several_custom_themes() {
        let mut library = ThemeLibrary::from_config(&EditorConfig::default());
        assert!(library.customs.is_empty());
        let first = library.add(NamedTheme {
            name: "Sea".to_string(),
            theme: generate([0, 90, 200, 255], true, 0.5),
        });
        let second = library.add(NamedTheme {
            name: "sea".to_string(),
            theme: generate([0, 90, 200, 255], false, 0.5),
        });
        assert_eq!(library.customs[second].name, "sea 2");
        library.choose("custom:Sea");
        library.dark = "custom:Sea".to_string();
        assert!(library.rename(first, "  ").is_err());
        assert!(
            library
                .rename(first, "SEA 2")
                .unwrap_err()
                .contains("already")
        );
        library.rename(first, "Deep").unwrap();
        assert_eq!(
            (library.active.as_str(), library.dark.as_str()),
            ("custom:Deep", "custom:Deep")
        );

        let mut config = EditorConfig::default();
        library.store(&mut config);
        // What versions with a single custom theme read.
        assert_eq!(config.settings.theme_name, CUSTOM);
        assert_eq!(config.custom_theme, library.customs[first].theme);
        let text = serde_json::to_string(&config).unwrap();
        let config: EditorConfig = serde_json::from_str(&text).unwrap();
        library.legacy = config.custom_theme.clone();
        assert_eq!(ThemeLibrary::from_config(&config), library);

        library.delete(first);
        assert_eq!(
            (library.active.as_str(), library.dark.as_str()),
            ("dark_plus", "dark_plus")
        );
        library.delete(7);
        assert_eq!(library.customs.len(), 1);
    }

    #[test]
    fn a_single_custom_theme_from_an_older_version_is_kept() {
        // It was edited by the older version after this one had saved it.
        let mut config = EditorConfig::default();
        let mut library = ThemeLibrary::from_config(&config);
        library.add(NamedTheme {
            name: "Mine".to_string(),
            theme: Theme::default(),
        });
        library.choose("custom:Mine");
        library.store(&mut config);
        config.custom_theme.panel = [9, 9, 9, 255];
        let library = ThemeLibrary::from_config(&config);
        assert_eq!(library.customs.len(), 1);
        assert_eq!(library.current().panel, [9, 9, 9, 255]);

        // A named preset is active, and a palette was made before.
        let mut config = EditorConfig::default();
        config.custom_theme.panel = [1, 2, 3, 255];
        let library = ThemeLibrary::from_config(&config);
        assert_eq!(library.customs[0].theme.panel, [1, 2, 3, 255]);
        assert_eq!(library.active, "dark_plus");
    }

    #[test]
    fn desktop_answers_are_understood() {
        assert_eq!(system::read_portal("(<<uint32 1>>,)\n"), Some(true));
        assert_eq!(system::read_portal("(<<uint32 2>>,)"), Some(false));
        assert_eq!(system::read_portal("(<<uint32 0>>,)"), None);
        assert_eq!(system::read_portal("Error"), None);
        assert_eq!(system::read_gsettings("'prefer-dark'\n"), Some(true));
        assert_eq!(system::read_gsettings("'default'\n"), Some(false));
        assert_eq!(system::read_gsettings(""), None);
    }

    #[test]
    fn following_the_system_uses_a_theme_for_each_setting() {
        // Tests share the setting, so this is the only one that changes it.
        let mut library = ThemeLibrary::from_config(&EditorConfig::default());
        library.follow_system = true;
        system::set_for_test(Some(false));
        assert_eq!(library.current_ref(), "light_plus");
        library.choose("paper");
        assert_eq!(
            (library.light.as_str(), library.active.as_str()),
            ("paper", "paper")
        );
        // A dark theme is kept for later.
        library.choose("midnight");
        assert_eq!(
            (library.dark.as_str(), library.current_ref()),
            ("midnight", "paper")
        );
        system::set_for_test(Some(true));
        assert_eq!(library.current_ref(), "midnight");
        system::set_for_test(None);
        assert_eq!(library.current_ref(), "paper");
    }
}

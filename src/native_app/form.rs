//! The `.form.json` document shared by the Native designer and the runtime.
//!
//! A form is a window with absolutely positioned controls, the same model as
//! a WinForms designer surface. Coordinates are logical pixels from the
//! window's top-left corner; every backend scales them for the display.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Where a Native project keeps its main window.
pub(crate) const MAIN_FORM: &str = "forms/main.form.json";

pub(crate) fn main_form_path(project_root: &Path) -> PathBuf {
    project_root.join(MAIN_FORM)
}

/// The main form's name; other forms in `forms/` open as extra windows.
pub(crate) const MAIN: &str = "main";

pub(crate) fn form_path(project_root: &Path, name: &str) -> PathBuf {
    project_root.join("forms").join(format!("{name}.form.json"))
}

/// Every form in the project: `main` first, then the others by name.
pub(crate) fn form_names(project_root: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(project_root.join("forms"))
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let name = entry.ok()?.file_name().into_string().ok()?;
            let stem = name.strip_suffix(".form.json")?;
            (is_valid_name(stem) && stem != MAIN).then(|| stem.to_string())
        })
        .collect();
    names.sort();
    names.insert(0, MAIN.to_string());
    names
}

/// The project root for a form file in `<root>/forms/`.
pub(crate) fn project_root_of(form_path: &Path) -> PathBuf {
    form_path
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// A control type in the designer toolbox.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ControlKind {
    Label,
    Button,
    TextBox,
    TextArea,
    CheckBox,
    RadioButton,
    ComboBox,
    ListBox,
    ProgressBar,
    Slider,
    NumberBox,
    GroupBox,
    Image,
    Canvas,
    Panel,
    /// A container whose contents scroll when they extend past its edges.
    #[serde(rename = "scrollbox")]
    ScrollBox,
    /// A path text box with a Browse... button that opens the OS dialog.
    #[serde(rename = "filepicker")]
    FilePicker,
}

impl ControlKind {
    pub(crate) const ALL: [ControlKind; 17] = [
        Self::Label,
        Self::Button,
        Self::TextBox,
        Self::TextArea,
        Self::CheckBox,
        Self::RadioButton,
        Self::ComboBox,
        Self::ListBox,
        Self::ProgressBar,
        Self::Slider,
        Self::NumberBox,
        Self::GroupBox,
        Self::Image,
        Self::Canvas,
        Self::Panel,
        Self::ScrollBox,
        Self::FilePicker,
    ];

    /// The stable id passed across the C ABI to the backends.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn code(self) -> i32 {
        Self::ALL.iter().position(|kind| *kind == self).unwrap_or(0) as i32
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Label => "Label",
            Self::Button => "Button",
            Self::TextBox => "Text Box",
            Self::TextArea => "Text Area",
            Self::CheckBox => "Check Box",
            Self::RadioButton => "Radio Button",
            Self::ComboBox => "Combo Box",
            Self::ListBox => "List Box",
            Self::ProgressBar => "Progress Bar",
            Self::Slider => "Slider",
            Self::NumberBox => "Number Box",
            Self::GroupBox => "Group Box",
            Self::Image => "Image",
            Self::Canvas => "Canvas",
            Self::Panel => "Panel",
            Self::ScrollBox => "Scroll Box",
            Self::FilePicker => "File Picker",
        }
    }

    /// Prefix used for generated control names (`button1`, `textBox2`, ...).
    pub(crate) fn name_prefix(self) -> &'static str {
        match self {
            Self::Label => "label",
            Self::Button => "button",
            Self::TextBox => "textBox",
            Self::TextArea => "textArea",
            Self::CheckBox => "checkBox",
            Self::RadioButton => "radioButton",
            Self::ComboBox => "comboBox",
            Self::ListBox => "listBox",
            Self::ProgressBar => "progressBar",
            Self::Slider => "slider",
            Self::NumberBox => "numberBox",
            Self::GroupBox => "groupBox",
            Self::Image => "image",
            Self::Canvas => "canvas",
            Self::Panel => "panel",
            Self::ScrollBox => "scrollBox",
            Self::FilePicker => "filePicker",
        }
    }

    pub(crate) fn default_size(self) -> (f32, f32) {
        match self {
            Self::Label => (120.0, 22.0),
            Self::Button => (96.0, 30.0),
            Self::TextBox => (180.0, 28.0),
            Self::TextArea => (240.0, 120.0),
            Self::CheckBox | Self::RadioButton => (140.0, 24.0),
            Self::ComboBox => (180.0, 28.0),
            Self::ListBox => (180.0, 120.0),
            Self::ProgressBar => (200.0, 20.0),
            Self::Slider => (200.0, 28.0),
            Self::NumberBox => (110.0, 28.0),
            Self::GroupBox => (240.0, 150.0),
            Self::Image => (160.0, 120.0),
            Self::Canvas => (240.0, 160.0),
            Self::Panel => (260.0, 180.0),
            Self::ScrollBox => (260.0, 180.0),
            Self::FilePicker => (300.0, 28.0),
        }
    }

    pub(crate) fn has_text(self) -> bool {
        !matches!(
            self,
            Self::ComboBox
                | Self::ListBox
                | Self::ProgressBar
                | Self::Slider
                | Self::NumberBox
                | Self::Image
                | Self::Canvas
                | Self::Panel
                | Self::ScrollBox
        )
    }

    pub(crate) fn has_items(self) -> bool {
        matches!(self, Self::ComboBox | Self::ListBox)
    }

    pub(crate) fn has_range(self) -> bool {
        matches!(self, Self::ProgressBar | Self::Slider | Self::NumberBox)
    }

    /// Panels, group boxes and scroll boxes hold other controls
    /// (`Control::parent`).
    pub(crate) fn is_container(self) -> bool {
        matches!(self, Self::Panel | Self::GroupBox | Self::ScrollBox)
    }

    /// Controls that show pixels: an image file, or a script-drawn canvas.
    pub(crate) fn is_bitmap(self) -> bool {
        matches!(self, Self::Image | Self::Canvas)
    }

    pub(crate) fn has_checked(self) -> bool {
        matches!(self, Self::CheckBox | Self::RadioButton)
    }

    /// The events a control raises, for the designer's handler generator.
    pub(crate) fn default_event(self) -> Option<&'static str> {
        match self {
            Self::Button | Self::CheckBox | Self::RadioButton => Some("click"),
            Self::TextBox
            | Self::TextArea
            | Self::ComboBox
            | Self::ListBox
            | Self::Slider
            | Self::NumberBox
            | Self::FilePicker => Some("change"),
            Self::Image | Self::Canvas => Some("click"),
            Self::Label | Self::ProgressBar | Self::GroupBox | Self::Panel | Self::ScrollBox => None,
        }
    }

    /// Every event the control can raise, for the designer's event list.
    pub(crate) fn events(self) -> &'static [&'static str] {
        match self {
            Self::Button => &["click"],
            Self::CheckBox | Self::RadioButton => &["click", "change"],
            Self::TextBox
            | Self::TextArea
            | Self::ComboBox
            | Self::ListBox
            | Self::Slider
            | Self::NumberBox
            | Self::FilePicker => &["change"],
            Self::Image => &["click", "mousedown", "mouseup"],
            Self::Canvas => &["click", "mousedown", "mousemove", "mouseup"],
            Self::Label | Self::ProgressBar | Self::GroupBox | Self::Panel | Self::ScrollBox => &[],
        }
    }
}

/// One control on a form. Properties that do not apply to the control's kind
/// are kept (and ignored) so switching kinds in the designer never loses data.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Control {
    pub name: String,
    pub kind: ControlKind,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub text: String,
    pub enabled: bool,
    pub visible: bool,
    pub checked: bool,
    pub value: f64,
    pub min: f64,
    pub max: f64,
    pub items: Vec<String>,
    /// Selected item index for combo/list boxes; -1 selects nothing.
    pub selected: i32,
    /// Radio buttons with the same group are mutually exclusive.
    pub group: String,
    /// The panel or group box this control sits in; `x`/`y` are then relative
    /// to that container, which also hides, disables and moves it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub parent: String,
    /// Image controls: a project-relative picture. Canvases start with it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub image: String,
    /// How an image fills its control.
    #[serde(skip_serializing_if = "Fit::is_default")]
    pub fit: Fit,
    /// Panels and scroll boxes: draw a frame around them.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub border: bool,
    /// File pickers: which dialog Browse... opens.
    #[serde(skip_serializing_if = "PickMode::is_default")]
    pub mode: PickMode,
    /// File pickers: file types, as "Images: png jpg | Text: txt".
    #[serde(skip_serializing_if = "String::is_empty")]
    pub filter: String,
}

/// The dialog a File Picker's Browse... button opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub(crate) enum PickMode {
    /// Pick an existing file.
    #[default]
    Open,
    /// Choose where to save a file.
    Save,
    /// Pick a folder.
    Folder,
}

impl PickMode {
    pub(crate) const ALL: [PickMode; 3] = [Self::Open, Self::Save, Self::Folder];

    fn is_default(&self) -> bool {
        *self == Self::Open
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Save => "save",
            Self::Folder => "folder",
        }
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.as_str() == text)
    }
}

/// Parse a File Picker filter, "Images: png jpg | All files: *", into
/// (description, extensions). A group without a description is named after
/// its extensions.
pub(crate) fn parse_filter(text: &str) -> Vec<(String, Vec<String>)> {
    text.split('|')
        .filter_map(|group| {
            let (name, extensions) = match group.split_once(':') {
                Some((name, extensions)) => (name.trim().to_string(), extensions),
                None => (String::new(), group),
            };
            let extensions: Vec<String> = extensions
                .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
                .map(|extension| extension.trim().trim_start_matches("*.").trim_start_matches('.'))
                .filter(|extension| !extension.is_empty())
                .map(str::to_string)
                .collect();
            if extensions.is_empty() {
                return None;
            }
            let name = if name.is_empty() { extensions.join(", ") } else { name };
            Some((name, extensions))
        })
        .collect()
}

/// How an Image control scales its picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Fit {
    /// Whole picture, keeping its shape (letterboxed).
    #[default]
    Contain,
    /// Fill the control, keeping its shape (cropped).
    Cover,
    /// Fill the control exactly (distorted).
    Stretch,
    /// Original size, centered.
    Center,
}

impl Fit {
    pub(crate) const ALL: [Fit; 4] = [Self::Contain, Self::Cover, Self::Stretch, Self::Center];

    fn is_default(&self) -> bool {
        *self == Self::Contain
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Contain => "contain",
            Self::Cover => "cover",
            Self::Stretch => "stretch",
            Self::Center => "center",
        }
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|fit| fit.as_str() == text)
    }
}

impl Default for Control {
    fn default() -> Self {
        Self {
            name: String::new(),
            kind: ControlKind::Label,
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 24.0,
            text: String::new(),
            enabled: true,
            visible: true,
            checked: false,
            value: 0.0,
            min: 0.0,
            max: 100.0,
            items: Vec::new(),
            selected: -1,
            group: String::new(),
            parent: String::new(),
            image: String::new(),
            fit: Fit::Contain,
            border: false,
            mode: PickMode::Open,
            filter: String::new(),
        }
    }
}

impl Control {
    pub(crate) fn new(kind: ControlKind, name: String, x: f32, y: f32) -> Self {
        let (width, height) = kind.default_size();
        let text = match kind {
            ControlKind::Label
            | ControlKind::Button
            | ControlKind::CheckBox
            | ControlKind::RadioButton
            | ControlKind::GroupBox => name.clone(),
            _ => String::new(),
        };
        let items = if kind.has_items() {
            vec!["Item 1".to_string(), "Item 2".to_string(), "Item 3".to_string()]
        } else {
            Vec::new()
        };
        let value = if kind == ControlKind::ProgressBar { 40.0 } else { 0.0 };
        Self {
            name,
            kind,
            x,
            y,
            width,
            height,
            text,
            items,
            value,
            selected: if kind.has_items() { 0 } else { -1 },
            border: matches!(kind, ControlKind::Panel | ControlKind::ScrollBox),
            ..Self::default()
        }
    }
}

/// A host look the designer previews and the runtime can unify on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Platform {
    Windows,
    #[serde(rename = "macos")]
    MacOs,
    #[default]
    Linux,
}

impl Platform {
    pub(crate) const ALL: [Platform; 3] = [Self::Windows, Self::MacOs, Self::Linux];

    pub(crate) fn host() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Linux
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::MacOs => "macos",
            Self::Linux => "linux",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Windows => "Windows",
            Self::MacOs => "macOS",
            Self::Linux => "Linux (Qt)",
        }
    }
}

/// "Unify UI": render every OS with one look, taken from `base`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub(crate) struct Unify {
    pub enabled: bool,
    pub base: Platform,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Form {
    pub title: String,
    pub width: f32,
    pub height: f32,
    pub resizable: bool,
    /// Dialog forms: block the other windows while open.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub modal: bool,
    pub unify: Unify,
    pub controls: Vec<Control>,
}

impl Default for Form {
    fn default() -> Self {
        Self {
            title: "Form1".to_string(),
            width: 640.0,
            height: 420.0,
            resizable: true,
            modal: false,
            unify: Unify::default(),
            controls: Vec::new(),
        }
    }
}

impl Form {
    /// The starter window a new Native project opens with.
    pub(crate) fn starter(title: &str) -> Self {
        let mut form = Self {
            title: title.to_string(),
            ..Self::default()
        };
        let mut label = Control::new(ControlKind::Label, "greeting".into(), 24.0, 24.0);
        label.text = "What's your name?".into();
        label.width = 260.0;
        let mut name = Control::new(ControlKind::TextBox, "nameBox".into(), 24.0, 54.0);
        name.width = 260.0;
        let mut button = Control::new(ControlKind::Button, "helloButton".into(), 296.0, 53.0);
        button.text = "Say hello".into();
        button.width = 110.0;
        let mut output = Control::new(ControlKind::Label, "output".into(), 24.0, 96.0);
        output.text = String::new();
        output.width = 380.0;
        form.controls = vec![label, name, button, output];
        form
    }

    pub(crate) fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|error| format!("could not read {}: {error}", path.display()))?;
        let form: Form = serde_json::from_str(&text)
            .map_err(|error| format!("{} is not a valid form: {error}", path.display()))?;
        form.validate()?;
        Ok(form)
    }

    pub(crate) fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("could not create {}: {error}", parent.display()))?;
        }
        let text = serde_json::to_string_pretty(self)
            .map_err(|error| format!("could not encode form: {error}"))?;
        std::fs::write(path, text + "\n")
            .map_err(|error| format!("could not write {}: {error}", path.display()))
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        let mut seen = std::collections::HashSet::new();
        for control in &self.controls {
            if !is_valid_name(&control.name) {
                return Err(format!(
                    "control name {:?} must start with a letter or _ and contain only letters, digits and _",
                    control.name
                ));
            }
            if !seen.insert(control.name.as_str()) {
                return Err(format!("two controls are named {:?}", control.name));
            }
        }
        for control in &self.controls {
            if control.parent.is_empty() {
                continue;
            }
            let Some(parent) = self.find(&control.parent) else {
                return Err(format!(
                    "{} is inside {:?}, which is not on this form",
                    control.name, control.parent
                ));
            };
            if !self.controls[parent].kind.is_container() {
                return Err(format!(
                    "{} is inside {}, which is a {}; only panels and group boxes hold controls",
                    control.name,
                    control.parent,
                    self.controls[parent].kind.label()
                ));
            }
        }
        for index in 0..self.controls.len() {
            if self.depth(index).is_none() {
                return Err(format!(
                    "{} is inside itself (its containers form a loop)",
                    self.controls[index].name
                ));
            }
        }
        Ok(())
    }

    /// How many containers `index` sits in; `None` when parents form a loop.
    pub(crate) fn depth(&self, index: usize) -> Option<usize> {
        let mut depth = 0;
        let mut current = index;
        while let Some(parent) = self.parent_of(current) {
            depth += 1;
            if depth > self.controls.len() {
                return None;
            }
            current = parent;
        }
        Some(depth)
    }

    pub(crate) fn parent_of(&self, index: usize) -> Option<usize> {
        let parent = &self.controls.get(index)?.parent;
        if parent.is_empty() { None } else { self.find(parent) }
    }

    /// `index` and everything inside it, containers before their contents.
    pub(crate) fn subtree(&self, index: usize) -> Vec<usize> {
        let mut result = vec![index];
        let mut cursor = 0;
        while cursor < result.len() {
            let name = self.controls[result[cursor]].name.clone();
            for (child, control) in self.controls.iter().enumerate() {
                if control.parent == name && !result.contains(&child) {
                    result.push(child);
                }
            }
            cursor += 1;
        }
        result
    }

    pub(crate) fn find(&self, name: &str) -> Option<usize> {
        self.controls.iter().position(|control| control.name == name)
    }

    /// The first free `prefixN` name, WinForms style.
    pub(crate) fn next_name(&self, kind: ControlKind) -> String {
        let prefix = kind.name_prefix();
        (1..)
            .map(|index| format!("{prefix}{index}"))
            .find(|name| self.find(name).is_none())
            .expect("unbounded range")
    }

    /// Controls in creation order: containers before what they hold (and
    /// before other controls at their level) so they sit behind them.
    pub(crate) fn creation_order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.controls.len()).collect();
        order.sort_by_key(|&index| {
            (
                self.depth(index).unwrap_or(0),
                !self.controls[index].kind.is_container(),
            )
        });
        order
    }
}

pub(crate) fn is_valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Colors and metrics of a host look. The designer previews with these and the
/// runtime applies the `unify.base` look to every backend.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Look {
    pub window: [u8; 4],
    pub text: [u8; 4],
    pub text_dim: [u8; 4],
    pub button: [u8; 4],
    pub button_border: [u8; 4],
    pub field: [u8; 4],
    pub field_border: [u8; 4],
    pub accent: [u8; 4],
    pub track: [u8; 4],
    pub radius: f32,
    pub font_size: f32,
    pub font_family: &'static str,
    pub title_bar: [u8; 4],
    pub title_text: [u8; 4],
}

impl Look {
    pub(crate) fn of(platform: Platform) -> Self {
        match platform {
            // Windows 11 (WinUI / Fluent) light theme.
            Platform::Windows => Self {
                window: [243, 243, 243, 255],
                text: [27, 27, 27, 255],
                text_dim: [96, 96, 96, 255],
                button: [253, 253, 253, 255],
                button_border: [208, 208, 208, 255],
                field: [255, 255, 255, 255],
                field_border: [138, 138, 138, 255],
                accent: [0, 103, 192, 255],
                track: [196, 196, 196, 255],
                radius: 4.0,
                font_size: 13.0,
                font_family: "Segoe UI",
                title_bar: [238, 238, 238, 255],
                title_text: [27, 27, 27, 255],
            },
            // macOS Aqua light appearance.
            Platform::MacOs => Self {
                window: [236, 236, 236, 255],
                text: [38, 38, 38, 255],
                text_dim: [128, 128, 128, 255],
                button: [255, 255, 255, 255],
                button_border: [196, 196, 196, 255],
                field: [255, 255, 255, 255],
                field_border: [190, 190, 190, 255],
                accent: [0, 122, 255, 255],
                track: [215, 215, 215, 255],
                radius: 6.0,
                font_size: 13.0,
                font_family: "Helvetica Neue",
                title_bar: [229, 229, 229, 255],
                title_text: [77, 77, 77, 255],
            },
            // KDE Breeze, the common Qt look on Linux desktops.
            Platform::Linux => Self {
                window: [239, 240, 241, 255],
                text: [35, 38, 41, 255],
                text_dim: [112, 125, 138, 255],
                button: [252, 252, 252, 255],
                button_border: [188, 190, 191, 255],
                field: [252, 252, 252, 255],
                field_border: [188, 190, 191, 255],
                accent: [61, 174, 233, 255],
                track: [200, 202, 204, 255],
                radius: 3.0,
                font_size: 13.0,
                font_family: "Noto Sans",
                title_bar: [222, 224, 226, 255],
                title_text: [35, 38, 41, 255],
            },
        }
    }

    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn rgb(color: [u8; 4]) -> u32 {
        ((color[0] as u32) << 16) | ((color[1] as u32) << 8) | color[2] as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starter_form_round_trips_and_validates() {
        let form = Form::starter("Demo");
        form.validate().unwrap();
        let text = serde_json::to_string(&form).unwrap();
        let back: Form = serde_json::from_str(&text).unwrap();
        assert_eq!(back, form);
        assert!(text.contains("\"kind\":\"textbox\""));
    }

    #[test]
    fn missing_fields_take_defaults() {
        let form: Form = serde_json::from_str(
            r#"{"title":"x","controls":[{"name":"b","kind":"button"}],"unify":{"enabled":true,"base":"macos"}}"#,
        )
        .unwrap();
        assert_eq!(form.width, 640.0);
        assert!(form.controls[0].enabled);
        assert_eq!(form.unify.base, Platform::MacOs);
    }

    #[test]
    fn names_are_validated_and_generated() {
        let mut form = Form::default();
        assert_eq!(form.next_name(ControlKind::Button), "button1");
        form.controls.push(Control::new(ControlKind::Button, "button1".into(), 0.0, 0.0));
        assert_eq!(form.next_name(ControlKind::Button), "button2");
        form.controls.push(Control::new(ControlKind::Label, "bad name".into(), 0.0, 0.0));
        assert!(form.validate().is_err());
    }

    #[test]
    fn group_boxes_are_created_first() {
        let mut form = Form::default();
        form.controls.push(Control::new(ControlKind::Button, "b".into(), 0.0, 0.0));
        form.controls.push(Control::new(ControlKind::GroupBox, "g".into(), 0.0, 0.0));
        assert_eq!(form.creation_order(), vec![1, 0]);
    }
}

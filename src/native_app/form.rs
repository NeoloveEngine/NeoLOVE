//! The `.form.json` document shared by the Native designer and the runtime.
//!
//! A form is a window with absolutely positioned controls, the same model as
//! a WinForms designer surface. Coordinates are logical pixels from the
//! window's top-left corner; every backend scales them for the display.

use super::menu::MenuItem;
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
    /// Pages of controls behind a row of tabs.
    Tabs,
    /// Two panes with a bar between them that the user drags.
    Split,
    /// Rows and columns with a header.
    Table,
    /// Items inside items.
    Tree,
    DatePicker,
    TimePicker,
    /// Text that opens a web page or raises "click".
    Link,
    /// A thin line, upright when it is taller than wide.
    Separator,
    /// A button that shows a color and opens the color dialog.
    ColorButton,
    /// An on/off switch.
    Toggle,
}

impl ControlKind {
    pub(crate) const ALL: [ControlKind; 27] = [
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
        Self::Tabs,
        Self::Split,
        Self::Table,
        Self::Tree,
        Self::DatePicker,
        Self::TimePicker,
        Self::Link,
        Self::Separator,
        Self::ColorButton,
        Self::Toggle,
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
            Self::Tabs => "Tabs",
            Self::Split => "Split Panes",
            Self::Table => "Table",
            Self::Tree => "Tree",
            Self::DatePicker => "Date Picker",
            Self::TimePicker => "Time Picker",
            Self::Link => "Link",
            Self::Separator => "Separator",
            Self::ColorButton => "Color Button",
            Self::Toggle => "Toggle",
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
            Self::Tabs => "tabs",
            Self::Split => "split",
            Self::Table => "table",
            Self::Tree => "tree",
            Self::DatePicker => "datePicker",
            Self::TimePicker => "timePicker",
            Self::Link => "link",
            Self::Separator => "separator",
            Self::ColorButton => "colorButton",
            Self::Toggle => "toggle",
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
            Self::Tabs => (320.0, 220.0),
            Self::Split => (320.0, 200.0),
            Self::Table => (320.0, 180.0),
            Self::Tree => (200.0, 180.0),
            Self::DatePicker => (140.0, 28.0),
            Self::TimePicker => (100.0, 28.0),
            Self::Link => (140.0, 22.0),
            Self::Separator => (200.0, 4.0),
            Self::ColorButton => (64.0, 28.0),
            Self::Toggle => (48.0, 26.0),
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
                | Self::Tabs
                | Self::Split
                | Self::Table
                | Self::Tree
                | Self::Separator
                | Self::Toggle
        )
    }

    /// What form files and `forms.create` call it.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Label => "label",
            Self::Button => "button",
            Self::TextBox => "textbox",
            Self::TextArea => "textarea",
            Self::CheckBox => "checkbox",
            Self::RadioButton => "radiobutton",
            Self::ComboBox => "combobox",
            Self::ListBox => "listbox",
            Self::ProgressBar => "progressbar",
            Self::Slider => "slider",
            Self::NumberBox => "numberbox",
            Self::GroupBox => "groupbox",
            Self::Image => "image",
            Self::Canvas => "canvas",
            Self::Panel => "panel",
            Self::ScrollBox => "scrollbox",
            Self::FilePicker => "filepicker",
            Self::Tabs => "tabs",
            Self::Split => "split",
            Self::Table => "table",
            Self::Tree => "tree",
            Self::DatePicker => "datepicker",
            Self::TimePicker => "timepicker",
            Self::Link => "link",
            Self::Separator => "separator",
            Self::ColorButton => "colorbutton",
            Self::Toggle => "toggle",
        }
    }

    pub(crate) fn parse(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.word() == word)
    }

    pub(crate) fn has_items(self) -> bool {
        matches!(self, Self::ComboBox | Self::ListBox | Self::Tabs | Self::Tree)
    }

    /// `selectedIndex` works on it.
    pub(crate) fn has_selection(self) -> bool {
        self.has_items() || self == Self::Table
    }

    /// Several rows can be selected (`multi`).
    pub(crate) fn has_multi(self) -> bool {
        matches!(self, Self::ListBox | Self::Table)
    }

    /// The user types text in it.
    pub(crate) fn is_text_input(self) -> bool {
        matches!(self, Self::TextBox | Self::TextArea | Self::NumberBox | Self::FilePicker)
    }

    pub(crate) fn has_range(self) -> bool {
        matches!(self, Self::ProgressBar | Self::Slider | Self::NumberBox)
    }

    /// Panels, group boxes, scroll boxes, tabs and split panes hold other
    /// controls (`Control::parent`).
    pub(crate) fn is_container(self) -> bool {
        matches!(
            self,
            Self::Panel | Self::GroupBox | Self::ScrollBox | Self::Tabs | Self::Split
        )
    }

    /// Controls that show pixels: an image file, or a script-drawn canvas.
    pub(crate) fn is_bitmap(self) -> bool {
        matches!(self, Self::Image | Self::Canvas)
    }

    pub(crate) fn has_checked(self) -> bool {
        matches!(self, Self::CheckBox | Self::RadioButton | Self::Toggle)
    }

    /// The events a control raises, for the designer's handler generator.
    pub(crate) fn default_event(self) -> Option<&'static str> {
        self.events().first().copied()
    }

    /// The control's own events, the main one first, for the designer's list.
    pub(crate) fn events(self) -> &'static [&'static str] {
        match self {
            Self::Button | Self::Link => &["click"],
            Self::CheckBox | Self::RadioButton => &["click", "change"],
            Self::TextBox
            | Self::TextArea
            | Self::ComboBox
            | Self::ListBox
            | Self::Slider
            | Self::NumberBox
            | Self::FilePicker
            | Self::Tabs
            | Self::Split
            | Self::Tree
            | Self::DatePicker
            | Self::TimePicker
            | Self::ColorButton
            | Self::Toggle => &["change"],
            Self::Table => &["change", "doubleclick", "columnclick", "edit"],
            Self::Image => &["click", "mousedown", "mouseup"],
            Self::Canvas => &["click", "mousedown", "mousemove", "mouseup"],
            Self::Label | Self::ProgressBar | Self::GroupBox | Self::Panel | Self::ScrollBox | Self::Separator => &[],
        }
    }

    /// Events every kind of control raises besides its own.
    pub(crate) const COMMON_EVENTS: [&'static str; 15] = [
        "click",
        "doubleclick",
        "rightclick",
        "mousedown",
        "mousemove",
        "mouseup",
        "mouseenter",
        "mouseleave",
        "wheel",
        "keydown",
        "keyup",
        "focus",
        "blur",
        "drop",
        "resize",
    ];

    pub(crate) fn raises(self, event: &str) -> bool {
        self.events().contains(&event) || Self::COMMON_EVENTS.contains(&event)
    }

    /// Handlers for `event` get the mouse position.
    pub(crate) fn passes_position(self, event: &str) -> bool {
        match event {
            "click" => self.is_bitmap(),
            "doubleclick" | "rightclick" | "mousedown" | "mousemove" | "mouseup" | "wheel" | "drop" => true,
            _ => false,
        }
    }
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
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

    // Layout.
    /// The edges of its container (or window) it keeps its distance to.
    #[serde(skip_serializing_if = "is_default")]
    pub anchor: Anchor,
    /// Fill one side, or the rest, of its container.
    #[serde(skip_serializing_if = "is_default")]
    pub dock: Dock,
    /// Containers: space around docked controls.
    #[serde(skip_serializing_if = "is_default")]
    pub padding: f32,
    /// Inside tabs and split panes: which page or pane, from 0.
    #[serde(skip_serializing_if = "is_default")]
    pub page: i32,

    // Look.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub tooltip: String,
    /// Font family; empty for the system's.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub font: String,
    /// In form pixels; 0 for the system's.
    #[serde(rename = "fontSize", skip_serializing_if = "is_default")]
    pub font_size: f32,
    #[serde(skip_serializing_if = "is_default")]
    pub bold: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub italic: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub underline: bool,
    /// Text color, like "#2563eb"; empty for the system's.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub color: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub background: String,
    #[serde(skip_serializing_if = "is_default")]
    pub align: Align,
    #[serde(skip_serializing_if = "is_default")]
    pub cursor: Cursor,

    // Behavior.
    /// Shown in an empty text box.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub placeholder: String,
    #[serde(skip_serializing_if = "is_default")]
    pub password: bool,
    #[serde(rename = "readOnly", skip_serializing_if = "is_default")]
    pub read_only: bool,
    /// The most characters a text box takes; 0 for any number.
    #[serde(rename = "maxLength", skip_serializing_if = "is_default")]
    pub max_length: u32,
    /// Text areas: scroll sideways instead of wrapping lines.
    #[serde(rename = "noWrap", skip_serializing_if = "is_default")]
    pub no_wrap: bool,
    /// List boxes and tables: several rows can be selected.
    #[serde(skip_serializing_if = "is_default")]
    pub multi: bool,
    /// Combo boxes: any text can be typed. Tables: cells can be edited.
    #[serde(skip_serializing_if = "is_default")]
    pub editable: bool,
    /// Sliders: upright. Split panes: one above the other.
    #[serde(skip_serializing_if = "is_default")]
    pub vertical: bool,
    /// Progress bars: busy, without a value.
    #[serde(skip_serializing_if = "is_default")]
    pub indeterminate: bool,
    /// Number boxes: what the arrows add; 0 means 1.
    #[serde(skip_serializing_if = "is_default")]
    pub step: f64,
    /// Number boxes: digits after the point.
    #[serde(skip_serializing_if = "is_default")]
    pub decimals: u32,
    /// Links: opened when clicked.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub url: String,
    /// Tables: "Title", "Title:width" or "Title:width:right".
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<Vec<String>>,
    /// Tables: clicking a header sorts by that column.
    #[serde(skip_serializing_if = "is_default")]
    pub sortable: bool,
    /// Order of the Tab key; controls with the same number go in form order.
    #[serde(rename = "tabIndex", skip_serializing_if = "is_default")]
    pub tab_index: i32,
    /// The form's context menu that a right click shows.
    #[serde(rename = "contextMenu", skip_serializing_if = "String::is_empty")]
    pub context_menu: String,
}

/// The edges a control keeps its distance to, written as "left top".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub(crate) struct Anchor {
    pub left: bool,
    pub top: bool,
    pub right: bool,
    pub bottom: bool,
}

impl Default for Anchor {
    fn default() -> Self {
        Self { left: true, top: true, right: false, bottom: false }
    }
}

impl TryFrom<String> for Anchor {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let mut anchor = Self { left: false, top: false, right: false, bottom: false };
        for word in text.split([' ', ',', '|']).filter(|word| !word.is_empty()) {
            match word {
                "left" => anchor.left = true,
                "top" => anchor.top = true,
                "right" => anchor.right = true,
                "bottom" => anchor.bottom = true,
                "all" => anchor = Self { left: true, top: true, right: true, bottom: true },
                "none" => {}
                _ => return Err(format!("anchor lists left, top, right and bottom (or all, none), not {word:?}")),
            }
        }
        Ok(anchor)
    }
}

impl From<Anchor> for String {
    fn from(anchor: Anchor) -> Self {
        let words: Vec<&str> = [
            (anchor.left, "left"),
            (anchor.top, "top"),
            (anchor.right, "right"),
            (anchor.bottom, "bottom"),
        ]
        .into_iter()
        .filter_map(|(on, word)| on.then_some(word))
        .collect();
        if words.is_empty() { "none".into() } else { words.join(" ") }
    }
}

/// An enum whose values are written as lowercase words.
macro_rules! words {
    ($(#[$note:meta])* $name:ident { $($variant:ident = $word:literal),+ $(,)? }) => {
        $(#[$note])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
        pub(crate) enum $name {
            #[default]
            $(#[serde(rename = $word)] $variant),+
        }

        impl $name {
            pub(crate) const ALL: &'static [$name] = &[$(Self::$variant),+];

            pub(crate) fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $word),+ }
            }

            #[allow(dead_code)]
            pub(crate) fn parse(text: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|value| value.as_str() == text)
            }

            #[allow(dead_code)]
            pub(crate) fn choices() -> String {
                Self::ALL.iter().map(|value| value.as_str()).collect::<Vec<_>>().join(", ")
            }
        }
    };
}

words! {
    /// The side of its container a control fills.
    Dock { None = "none", Top = "top", Bottom = "bottom", Left = "left", Right = "right", Fill = "fill" }
}
words! {
    Align { Default = "default", Left = "left", Center = "center", Right = "right" }
}
words! {
    /// The mouse pointer over a control.
    Cursor {
        Default = "default", Hand = "hand", Text = "text", Cross = "cross", Wait = "wait",
        Move = "move", Horizontal = "horizontal", Vertical = "vertical", No = "no",
    }
}
words! {
    WindowState { Normal = "normal", Minimized = "minimized", Maximized = "maximized", FullScreen = "fullscreen" }
}

/// A table column, written "Title", "Title:width" or "Title:width:right".
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Column {
    pub title: String,
    pub width: f32,
    pub align: Align,
}

impl Column {
    pub(crate) fn parse(text: &str) -> Self {
        let mut column = Self { title: text.to_string(), width: 100.0, align: Align::Left };
        // From the end, so that titles may contain colons.
        if let Some((rest, word)) = column.title.rsplit_once(':')
            && let Some(align) = Align::parse(word.trim()).filter(|align| *align != Align::Default)
        {
            column.align = align;
            column.title = rest.to_string();
        }
        if let Some((rest, width)) = column.title.rsplit_once(':')
            && let Ok(width) = width.trim().parse::<f32>()
            && width.is_finite()
        {
            column.width = width.clamp(16.0, 4000.0);
            column.title = rest.to_string();
        }
        column
    }
}

/// A tree item's depth and text: every two spaces (or tab) in front of the
/// text put it one level deeper.
pub(crate) fn tree_item(item: &str) -> (usize, &str) {
    let text = item.trim_start_matches([' ', '\t']);
    let indent: usize = item[..item.len() - text.len()]
        .chars()
        .map(|c| if c == '\t' { 2 } else { 1 })
        .sum();
    (indent / 2, text)
}

/// Depths as a tree can have them: an item is at most one level below the
/// item before it.
pub(crate) fn tree_items(items: &[String]) -> Vec<(usize, &str)> {
    let mut previous: Option<usize> = None;
    items
        .iter()
        .map(|item| {
            let (depth, text) = tree_item(item);
            let depth = depth.min(previous.map_or(0, |depth| depth + 1));
            previous = Some(depth);
            (depth, text)
        })
        .collect()
}

/// "2026-12-25" as (year, month, day).
pub(crate) fn parse_date(text: &str) -> Option<(i32, u32, u32)> {
    let mut parts = text.trim().split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1601..=9999).contains(&year) || !(1..=12).contains(&month) {
        return None;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 => 28 + u32::from(leap),
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (1..=days).contains(&day).then_some((year, month, day))
}

/// "14:30" as (hour, minute).
pub(crate) fn parse_time(text: &str) -> Option<(u32, u32)> {
    let mut parts = text.trim().split(':');
    let hour: u32 = parts.next()?.parse().ok()?;
    let minute: u32 = parts.next()?.parse().ok()?;
    (hour < 24 && minute < 60).then_some((hour, minute))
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
            anchor: Anchor::default(),
            dock: Dock::None,
            padding: 0.0,
            page: 0,
            tooltip: String::new(),
            font: String::new(),
            font_size: 0.0,
            bold: false,
            italic: false,
            underline: false,
            color: String::new(),
            background: String::new(),
            align: Align::Default,
            cursor: Cursor::Default,
            placeholder: String::new(),
            password: false,
            read_only: false,
            max_length: 0,
            no_wrap: false,
            multi: false,
            editable: false,
            vertical: false,
            indeterminate: false,
            step: 0.0,
            decimals: 0,
            url: String::new(),
            columns: Vec::new(),
            rows: Vec::new(),
            sortable: false,
            tab_index: 0,
            context_menu: String::new(),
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
            | ControlKind::Link
            | ControlKind::GroupBox => name.clone(),
            ControlKind::ColorButton => "#2563eb".into(),
            _ => String::new(),
        };
        let texts = |texts: &[&str]| texts.iter().map(|text| text.to_string()).collect::<Vec<_>>();
        let items = match kind {
            ControlKind::Tabs => texts(&["Page 1", "Page 2"]),
            ControlKind::Tree => texts(&["Item 1", "  Item 1.1", "  Item 1.2", "Item 2"]),
            _ if kind.has_items() => texts(&["Item 1", "Item 2", "Item 3"]),
            _ => Vec::new(),
        };
        let (columns, rows) = if kind == ControlKind::Table {
            (
                texts(&["Name:160", "Value:100"]),
                vec![texts(&["Row 1", "1"]), texts(&["Row 2", "2"])],
            )
        } else {
            (Vec::new(), Vec::new())
        };
        let value = match kind {
            ControlKind::ProgressBar => 40.0,
            ControlKind::Split => 120.0,
            _ => 0.0,
        };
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
            columns,
            rows,
            selected: if kind.has_items() && kind != ControlKind::Tree { 0 } else { -1 },
            border: matches!(kind, ControlKind::Panel | ControlKind::ScrollBox),
            ..Self::default()
        }
    }

    /// Every property a form file can give a control.
    pub(crate) const FIELDS: [&'static str; 53] = [
        "name", "kind", "x", "y", "width", "height", "text", "enabled", "visible", "checked", "value", "min", "max",
        "items", "selected", "group", "parent", "image", "fit", "border", "mode", "filter", "anchor", "dock",
        "padding", "page", "tooltip", "font", "fontSize", "bold", "italic", "underline", "color", "background",
        "align", "cursor", "placeholder", "password", "readOnly", "maxLength", "noWrap", "multi", "editable",
        "vertical", "indeterminate", "step", "decimals", "url", "columns", "rows", "sortable", "tabIndex",
        "contextMenu",
    ];

    /// The first mistake in its values.
    pub(super) fn check(&self) -> Result<(), String> {
        for (what, color) in [("color", &self.color), ("background", &self.background)] {
            if !color.is_empty() && super::bitmap::parse_color(color).is_none() {
                return Err(format!("{}: {what} {color:?} is not a color like \"#2563eb\" or \"red\"", self.name));
            }
        }
        for (what, number) in [
            ("x", self.x),
            ("y", self.y),
            ("width", self.width),
            ("height", self.height),
            ("fontSize", self.font_size),
            ("padding", self.padding),
        ] {
            if !number.is_finite() {
                return Err(format!("{}: {what} must be a number", self.name));
            }
        }
        let problem = match self.kind {
            _ if self.text.is_empty() => None,
            ControlKind::DatePicker if parse_date(&self.text).is_none() => Some("a date like \"2026-12-25\""),
            ControlKind::TimePicker if parse_time(&self.text).is_none() => Some("a time like \"14:30\""),
            _ => None,
        };
        match problem {
            Some(wanted) => Err(format!("{}: text {:?} is not {wanted}", self.name, self.text)),
            None => Ok(()),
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
    /// The smallest and largest size of the contents; 0 for no limit.
    #[serde(rename = "minWidth", skip_serializing_if = "is_default")]
    pub min_width: f32,
    #[serde(rename = "minHeight", skip_serializing_if = "is_default")]
    pub min_height: f32,
    #[serde(rename = "maxWidth", skip_serializing_if = "is_default")]
    pub max_width: f32,
    #[serde(rename = "maxHeight", skip_serializing_if = "is_default")]
    pub max_height: f32,
    /// Space around docked controls.
    #[serde(skip_serializing_if = "is_default")]
    pub padding: f32,
    /// A picture for the title bar and taskbar; the project's icon otherwise.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub icon: String,
    /// Always above other windows.
    #[serde(skip_serializing_if = "is_default")]
    pub topmost: bool,
    /// Open where the user left it.
    #[serde(skip_serializing_if = "is_default")]
    pub remember: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub state: WindowState,
    /// The buttons that Enter and Escape press.
    #[serde(rename = "acceptButton", skip_serializing_if = "String::is_empty")]
    pub accept_button: String,
    #[serde(rename = "cancelButton", skip_serializing_if = "String::is_empty")]
    pub cancel_button: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub menu: Vec<MenuItem>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub toolbar: Vec<MenuItem>,
    /// Menus for right clicks, by `name`, their entries in `items`.
    #[serde(rename = "contextMenus", skip_serializing_if = "Vec::is_empty")]
    pub context_menus: Vec<MenuItem>,
    /// The form's own context menu, by name.
    #[serde(rename = "contextMenu", skip_serializing_if = "String::is_empty")]
    pub context_menu: String,
    #[serde(rename = "statusBar", skip_serializing_if = "is_default")]
    pub status_bar: bool,
    /// Text of the status bar; `|` puts the rest at the right.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub status: String,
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
            min_width: 0.0,
            min_height: 0.0,
            max_width: 0.0,
            max_height: 0.0,
            padding: 0.0,
            icon: String::new(),
            topmost: false,
            remember: false,
            state: WindowState::Normal,
            accept_button: String::new(),
            cancel_button: String::new(),
            menu: Vec::new(),
            toolbar: Vec::new(),
            context_menus: Vec::new(),
            context_menu: String::new(),
            status_bar: false,
            status: String::new(),
            controls: Vec::new(),
        }
    }
}

impl Form {
    /// Every property of a form file except its controls.
    pub(crate) const FIELDS: [&'static str; 24] = [
        "title", "width", "height", "resizable", "modal", "unify", "minWidth", "minHeight", "maxWidth", "maxHeight",
        "padding", "icon", "topmost", "remember", "state", "acceptButton", "cancelButton", "menu", "toolbar",
        "contextMenus", "contextMenu", "statusBar", "status", "controls",
    ];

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
            control.check()?;
        }
        super::menu::check(self)?;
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
                    "{} is inside {}, which is a {}; only panels, group boxes, scroll boxes, tabs and split panes hold controls",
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

    /// A menu, toolbar or context menu has an entry with this name.
    pub(crate) fn has_command(&self, name: &str) -> bool {
        let mut found = false;
        let mut look = |item: &MenuItem| found |= item.name == name;
        super::menu::visit(&self.menu, &mut look);
        super::menu::visit(&self.toolbar, &mut look);
        for menu in &self.context_menus {
            super::menu::visit(&menu.items, &mut look);
        }
        found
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
    fn plain_controls_save_only_what_they_did_before() {
        let text = serde_json::to_string(&Form::starter("Demo")).unwrap();
        for field in Control::FIELDS.iter().skip(16).chain(&Form::FIELDS[6..23]) {
            assert!(!text.contains(&format!("\"{field}\"")), "{field}");
        }
    }

    #[test]
    fn every_listed_field_is_read_and_written() {
        let form: Form = serde_json::from_str(
            r##"{"title":"x","width":1,"height":2,"resizable":false,"modal":true,"unify":{"enabled":true},
            "minWidth":1,"minHeight":1,"maxWidth":9,"maxHeight":9,"padding":3,"icon":"i.png","topmost":true,
            "remember":true,"state":"maximized","acceptButton":"a","cancelButton":"a","contextMenu":"m",
            "menu":[{"text":"File","items":[{"name":"open","text":"Open","shortcut":"Ctrl+O"}]}],
            "toolbar":[{"name":"open","text":"Open"}],"contextMenus":[{"name":"m","items":[{"text":"-"}]}],
            "statusBar":true,"status":"Ready","controls":[{"name":"p","kind":"panel"},
            {"name":"a","kind":"button","parent":"p","image":"x.png","fit":"cover","border":true,"mode":"save",
            "filter":"*","anchor":"left,right","dock":"top","padding":2,"page":1,"tooltip":"t","font":"Arial",
            "fontSize":20,"bold":true,"italic":true,"underline":true,"color":"red","background":"#fff",
            "align":"center","cursor":"hand","placeholder":"p","password":true,"readOnly":true,"maxLength":4,
            "noWrap":true,"multi":true,"editable":true,"vertical":true,"indeterminate":true,"step":0.5,
            "decimals":2,"url":"u","columns":["A:20"],"rows":[["1"]],"sortable":true,"tabIndex":3,
            "contextMenu":"m"}]}"##,
        )
        .unwrap();
        form.validate().unwrap();
        let saved = serde_json::to_value(&form).unwrap();
        for field in Form::FIELDS {
            assert!(saved.get(field).is_some(), "{field}");
        }
        for field in Control::FIELDS {
            assert!(saved["controls"][1].get(field).is_some(), "{field}");
        }
        assert_eq!(saved["controls"][1]["anchor"], "left right");
        assert_eq!(serde_json::from_value::<Form>(saved).unwrap(), form);
        assert!(serde_json::from_str::<Control>(r#"{"anchor":"middle"}"#).unwrap_err().to_string().contains("anchor"));
    }

    #[test]
    fn columns_trees_dates_and_times_parse() {
        let column = Column::parse("Size: KB:80:right");
        assert_eq!((column.title.as_str(), column.width, column.align), ("Size: KB", 80.0, Align::Right));
        assert_eq!(Column::parse("Name").width, 100.0);
        let items: Vec<String> = ["A", "  B", "      C", "\tD", "E"].map(String::from).to_vec();
        assert_eq!(tree_items(&items), [(0, "A"), (1, "B"), (2, "C"), (1, "D"), (0, "E")]);
        assert_eq!(parse_date("2028-02-29"), Some((2028, 2, 29)));
        assert_eq!(parse_date("2026-02-29"), None);
        assert_eq!(parse_time("23:59"), Some((23, 59)));
        assert_eq!(parse_time("24:00"), None);
    }

    #[test]
    fn kinds_have_one_spelling() {
        for kind in ControlKind::ALL {
            assert_eq!(serde_json::to_value(kind).unwrap(), kind.word());
            assert_eq!(ControlKind::ALL[kind.code() as usize], kind);
        }
    }

    #[test]
    fn group_boxes_are_created_first() {
        let mut form = Form::default();
        form.controls.push(Control::new(ControlKind::Button, "b".into(), 0.0, 0.0));
        form.controls.push(Control::new(ControlKind::GroupBox, "g".into(), 0.0, 0.0));
        assert_eq!(form.creation_order(), vec![1, 0]);
    }
}

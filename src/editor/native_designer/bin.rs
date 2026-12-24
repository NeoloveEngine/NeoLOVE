//! The designer's Project bin: a file browser docked under the form.
//!
//! It shows one folder of the project at a time. Double-click opens a folder,
//! a form (in the designer) or any other file (in its default app). Pictures
//! can be dragged onto the form to make Image controls (or onto an Image to
//! change its picture), and files can be dragged onto a folder to move them.
//! Files dropped onto the designer window from the OS are copied in.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use super::{Designer, Drag};
use crate::editor::ui::{Rect, Ui, icon};
use crate::native_app::form::{self, ControlKind};

pub(super) const BIN_HEADER_H: f32 = 30.0;
const TILE_W: f32 = 92.0;
const TILE_H: f32 = 82.0;
const THUMB: u32 = 48;
/// How far the mouse moves before a press on a tile becomes a drag.
const DRAG_START: f32 = 5.0;
const RENAME_ID: &str = "bin-rename";
const IMAGE_EXTENSIONS: [&str; 8] = ["png", "jpg", "jpeg", "gif", "bmp", "webp", "ico", "tga"];

#[derive(Clone)]
pub(super) struct Entry {
    /// Project-relative path with `/` separators.
    pub(super) path: String,
    pub(super) name: String,
    pub(super) folder: bool,
}

pub(super) struct Bin {
    pub(super) open: bool,
    /// The folder shown, project-relative ("" = the project root).
    pub(super) folder: String,
    pub(super) selected: Option<String>,
    /// The bin has keyboard focus (F2 renames, Delete deletes).
    pub(super) focused: bool,
    entries: Vec<Entry>,
    listed_at: Option<Instant>,
    scroll: f32,
    /// A press on a tile that may turn into a drag: (path, mouse).
    press: Option<(String, (f32, f32))>,
    renaming: Option<Rename>,
    thumbs: HashMap<String, (Option<SystemTime>, Option<image::RgbaImage>)>,
}

struct Rename {
    path: String,
    original: String,
    /// What is typed so far (kept here: the field's buffer is shared).
    typed: String,
    /// Focus the field on the next frame.
    focus: bool,
}

impl Bin {
    pub(super) fn new() -> Self {
        Self {
            open: true,
            folder: String::new(),
            selected: None,
            focused: false,
            entries: Vec::new(),
            listed_at: None,
            scroll: 0.0,
            press: None,
            renaming: None,
            thumbs: HashMap::new(),
        }
    }

    fn refresh(&mut self) {
        self.listed_at = None;
    }
}

pub(super) fn is_image(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| IMAGE_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str()))
}

fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() { name.to_string() } else { format!("{folder}/{name}") }
}

fn parent(path: &str) -> String {
    path.rsplit_once('/').map(|(parent, _)| parent.to_string()).unwrap_or_default()
}

fn file_name(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

/// Folders first, then by name; hidden files and build output left out.
pub(super) fn list(root: &Path, folder: &str) -> Vec<Entry> {
    let Ok(read) = std::fs::read_dir(root.join(folder)) else {
        return Vec::new();
    };
    let mut entries: Vec<Entry> = read
        .flatten()
        .filter_map(|item| {
            let name = item.file_name().to_string_lossy().into_owned();
            let folder_entry = item.file_type().ok()?.is_dir();
            if name.starts_with('.') || (folder_entry && folder.is_empty() && name == "target") {
                return None;
            }
            Some(Entry { path: join(folder, &name), name, folder: folder_entry })
        })
        .collect();
    entries.sort_by(|a, b| b.folder.cmp(&a.folder).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    entries
}

/// A file or folder name the bin accepts for new and renamed items.
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
}

/// `base` + `extension`, numbered when it exists already ("file2.cpp").
fn free_name(dir: &Path, base: &str, extension: &str) -> String {
    let mut number = 1;
    loop {
        let name = if number == 1 { format!("{base}{extension}") } else { format!("{base}{number}{extension}") };
        if !dir.join(&name).exists() {
            return name;
        }
        number += 1;
    }
}

impl Designer {
    fn bin_entries(&mut self) -> Vec<Entry> {
        // Re-read the folder now and then, so outside changes show up.
        let stale = self.bin.listed_at.is_none_or(|at| at.elapsed().as_millis() > 1000);
        if stale {
            if !self.root.join(&self.bin.folder).is_dir() {
                self.bin.folder.clear();
            }
            self.bin.entries = list(&self.root, &self.bin.folder);
            self.bin.listed_at = Some(Instant::now());
        }
        self.bin.entries.clone()
    }

    fn bin_enter(&mut self, folder: String) {
        self.bin.folder = folder;
        self.bin.scroll = 0.0;
        self.bin.selected = None;
        self.bin.refresh();
    }

    /// A small picture of an image file, made once (and again when the file
    /// changes).
    fn bin_thumb(&mut self, path: &str) -> Option<&image::RgbaImage> {
        let full = self.root.join(path);
        let modified = std::fs::metadata(&full).and_then(|meta| meta.modified()).ok();
        let fresh = self.bin.thumbs.get(path).is_some_and(|(at, _)| *at == modified);
        if !fresh {
            let thumb = image::open(&full).ok().map(|picture| picture.thumbnail(THUMB, THUMB).to_rgba8());
            self.bin.thumbs.insert(path.to_string(), (modified, thumb));
        }
        self.bin.thumbs.get(path).and_then(|(_, thumb)| thumb.as_ref())
    }

    pub(super) fn draw_bin(&mut self, ui: &mut Ui, area: Rect) {
        ui.painter.fill_rect(area, ui.theme.panel);
        ui.painter.fill_rect(Rect::new(area.x, area.y, area.w, 1.0), ui.theme.border);
        let header = Rect::new(area.x, area.y + 1.0, area.w, BIN_HEADER_H - 1.0);
        ui.painter.fill_rect(header, ui.theme.header);

        let toggle = Rect::new(area.x + 4.0, area.y + 4.0, 22.0, BIN_HEADER_H - 8.0);
        let glyph = if self.bin.open { icon::EXPAND_MORE } else { icon::CHEVRON_RIGHT };
        if ui.icon_toggle(toggle, glyph, false, ui.theme.text) {
            self.bin.open = !self.bin.open;
        }
        ui.tooltip(toggle, if self.bin.open { "Hide the Project bin" } else { "Show the Project bin" });
        ui.icon(area.x + 38.0, area.y + BIN_HEADER_H * 0.5, icon::FOLDER_OPEN, 15.0, ui.theme.text);
        ui.painter.text(area.x + 52.0, area.y + 8.0, "Project", 13.0, ui.theme.text);
        let shown = format!("/{}", self.bin.folder);
        ui.painter.text_clipped(area.x + 112.0, area.y + 8.0, &shown, 13.0, ui.theme.text_dim, (area.w - 330.0).max(40.0));

        // Header buttons, right to left.
        let mut x = area.right() - 30.0;
        let mut button = |ui: &mut Ui, glyph: char, tip: &str, enabled: bool| -> bool {
            let rect = Rect::new(x, area.y + 4.0, 24.0, BIN_HEADER_H - 8.0);
            x -= 28.0;
            let color = if enabled { ui.theme.text } else { ui.theme.text_dim };
            let clicked = ui.icon_toggle(rect, glyph, false, color);
            ui.tooltip(rect, tip);
            clicked && enabled
        };
        let selected = self.bin.selected.clone();
        let open_folder = if self.bin.open {
            button(ui, icon::OPEN_IN_NEW, "Show this folder in the file manager", true)
        } else {
            false
        };
        if self.bin.open
            && let Some(rename) = self.bin.renaming.as_mut()
            && std::mem::take(&mut rename.focus)
        {
            ui.focus_text(RENAME_ID, &rename.original);
        }
        let delete = self.bin.open && button(ui, icon::DELETE, "Delete the selected file (Delete)", selected.is_some());
        let rename = self.bin.open && button(ui, icon::EDIT, "Rename the selected file (F2)", selected.is_some());
        let import = self.bin.open && button(ui, icon::PLAYLIST_ADD, "Import files into this folder (or drop them on the window)", true);
        let new_folder = self.bin.open && button(ui, icon::CREATE_NEW_FOLDER, "New folder", true);
        let new_file = self.bin.open && button(ui, icon::NOTE_ADD, self.new_file_tip(), true);
        let up = self.bin.open && button(ui, icon::ARROW_UPWARD, "Up one folder", !self.bin.folder.is_empty());

        if open_folder {
            self.open_path(&self.root.join(&self.bin.folder));
        }
        if up {
            let folder = parent(&self.bin.folder);
            self.bin_enter(folder);
        }
        if new_file {
            self.bin_new_file();
        }
        if new_folder {
            self.bin_new_folder();
        }
        if import {
            if let Some(files) = rfd::FileDialog::new().set_title("Import files").pick_files() {
                self.import_files(&files);
            }
        }
        if rename {
            self.bin_start_rename();
        }
        if delete {
            self.bin_delete();
        }
        if !self.bin.open {
            self.bin.focused = false;
            return;
        }

        let body = Rect::new(area.x, area.y + BIN_HEADER_H, area.w, area.h - BIN_HEADER_H);
        let over_body = ui.hovered(body);
        if ui.input.mouse_pressed || ui.input.right_pressed {
            self.bin.focused = over_body || ui.hovered(header);
        }
        if self.bin.focused && !ui.has_focus() {
            if ui.input.rename {
                self.bin_start_rename();
            }
            // On a Mac, Command+Delete deletes a file, as in Finder.
            let command_delete = cfg!(target_os = "macos") && ui.input.ctrl && ui.input.backspace;
            if ui.input.delete || command_delete {
                self.bin_delete();
            }
            if ui.input.backspace && !command_delete && !self.bin.folder.is_empty() {
                let folder = parent(&self.bin.folder);
                self.bin_enter(folder);
            }
        }

        let entries = self.bin_entries();
        let columns = ((body.w - 12.0) / TILE_W).floor().max(1.0) as usize;
        let rows = entries.len().div_ceil(columns);
        let content_h = rows as f32 * TILE_H + 12.0;
        if over_body && ui.input.scroll != 0.0 && !ui.input.ctrl {
            self.bin.scroll -= ui.input.scroll * 40.0;
        }
        self.bin.scroll = self.bin.scroll.clamp(0.0, (content_h - body.h).max(0.0));

        let clip = ui.painter.push_clip(body);
        ui.set_input_clip(body);
        if entries.is_empty() {
            ui.painter.text(
                body.x + 14.0,
                body.y + 14.0,
                "Empty folder. Drop files on the window or use Import to add some.",
                13.0,
                ui.theme.text_dim,
            );
        }
        let mut clicked_tile = false;
        let mouse = (ui.input.mouse_x, ui.input.mouse_y);
        let dragging_file = matches!(&self.drag, Some(Drag::File(_)));
        for (number, entry) in entries.iter().enumerate() {
            let column = number % columns;
            let row = number / columns;
            let tile = Rect::new(
                body.x + 6.0 + column as f32 * TILE_W,
                body.y + 6.0 + row as f32 * TILE_H - self.bin.scroll,
                TILE_W - 4.0,
                TILE_H - 4.0,
            );
            if tile.bottom() < body.y || tile.y > body.bottom() {
                continue;
            }
            let hovered = ui.hovered(tile);
            let selected = self.bin.selected.as_deref() == Some(entry.path.as_str());
            // A folder under a dragged file is where it will go.
            let drop_target = dragging_file && entry.folder && hovered;
            let (hover, chosen) = (ui.theme.panel_alt, ui.theme.button_active);
            let lit = ui.highlight("bin_tile", &entry.path, tile, 4.0, hover, hovered);
            ui.highlight("bin_chosen", &entry.path, tile, 4.0, chosen, selected);
            if drop_target {
                ui.painter.stroke_round_rect(tile, 4.0, ui.theme.accent);
            }

            let center = (tile.x + tile.w * 0.5, tile.y + 30.0);
            let mut drew = false;
            if !entry.folder && is_image(&entry.path) {
                if let Some(thumb) = self.bin_thumb(&entry.path) {
                    let (w, h) = (thumb.width() as f32, thumb.height() as f32);
                    let dest = Rect::new(center.0 - w * 0.5, center.1 - h * 0.5, w, h);
                    ui.painter.draw_image(thumb, dest, None, [255, 255, 255, 255]);
                    drew = true;
                }
            }
            if !drew {
                let (glyph, color) = self.entry_icon(entry, ui);
                ui.icon(center.0, center.1, glyph, 34.0 + lit * 3.0, color);
            }

            let renaming = self.bin.renaming.as_ref().is_some_and(|rename| rename.path == entry.path);
            let label = Rect::new(tile.x + 2.0, tile.y + 58.0, tile.w - 4.0, 20.0);
            if renaming {
                let response = ui.text_field(RENAME_ID, label, &entry.name);
                if ui.is_focused(RENAME_ID)
                    && let Some(rename) = self.bin.renaming.as_mut()
                {
                    rename.typed = response.text;
                }
            } else {
                let size = 12.0;
                let width = ui.painter.text_width(&entry.name, size).min(label.w);
                ui.painter.text_clipped(
                    label.x + (label.w - width) * 0.5,
                    label.y + 3.0,
                    &entry.name,
                    size,
                    ui.theme.text,
                    label.w,
                );
                ui.tooltip(tile, &entry.path);
            }

            if hovered && ui.input.mouse_pressed && renaming {
                clicked_tile = true;
            } else if hovered && ui.input.mouse_pressed {
                clicked_tile = true;
                self.bin.selected = Some(entry.path.clone());
                if ui.input.double_click {
                    self.bin.press = None;
                    self.bin_open_entry(entry);
                } else {
                    self.bin.press = Some((entry.path.clone(), mouse));
                }
            }
            // A dragged file let go over a folder moves into it.
            if drop_target && !ui.input.mouse_down
                && let Some(Drag::File(path)) = self.drag.take()
            {
                self.bin_move(&path, &entry.path);
            }
        }
        if ui.input.mouse_pressed && over_body && !clicked_tile {
            self.bin.selected = None;
        }
        ui.reset_input_clip();
        ui.painter.set_clip_raw(clip);

        // Scroll bar.
        if content_h > body.h {
            let thumb_h = (body.h * body.h / content_h).max(16.0);
            let top = self.bin.scroll / (content_h - body.h) * (body.h - thumb_h);
            ui.painter.fill_round_rect(
                Rect::new(body.right() - 7.0, body.y + top, 5.0, thumb_h),
                2.5,
                [128, 128, 128, 150],
            );
        }

        // A press that moves far enough becomes a drag.
        if let Some((path, start)) = self.bin.press.clone() {
            if !ui.input.mouse_down {
                self.bin.press = None;
            } else if (mouse.0 - start.0).hypot(mouse.1 - start.1) > DRAG_START {
                self.bin.press = None;
                self.drag = Some(Drag::File(path));
            }
        }
        self.bin_rename_keys(ui);
    }

    fn entry_icon(&self, entry: &Entry, ui: &Ui) -> (char, crate::editor::ui::Rgba) {
        if entry.folder {
            return (icon::FOLDER, [224, 177, 72, 255]);
        }
        let name = entry.name.to_ascii_lowercase();
        let extension = Path::new(&name).extension().and_then(|e| e.to_str()).unwrap_or("");
        if name.ends_with(".form.json") {
            return (icon::VIEW_QUILT, ui.theme.accent);
        }
        match extension {
            "cpp" | "cc" | "cxx" | "c" | "h" | "hpp" | "hh" | "rs" | "luau" | "lua" | "py" | "cs" | "js"
            | "ts" => (icon::CODE, [110, 180, 240, 255]),
            "wav" | "ogg" | "mp3" | "flac" => (icon::AUDIOTRACK, [190, 140, 240, 255]),
            "ttf" | "otf" => (icon::FONT_DOWNLOAD, ui.theme.text),
            "json" | "toml" | "txt" | "md" => (icon::ARTICLE, ui.theme.text_dim),
            _ => (icon::INSERT_DRIVE_FILE, ui.theme.text_dim),
        }
    }

    fn bin_open_entry(&mut self, entry: &Entry) {
        if entry.folder {
            self.bin_enter(entry.path.clone());
            return;
        }
        // A form in forms/: edit it here.
        if let Some(name) = entry.name.strip_suffix(".form.json")
            && parent(&entry.path) == "forms"
            && form::form_names(&self.root).iter().any(|form| form == name)
        {
            self.switch_form(name);
            return;
        }
        self.open_path(&self.root.join(&entry.path));
    }

    fn new_file_tip(&self) -> &'static str {
        if self.language.is_native() {
            "New source file (C++/C/Rust files go in native/src, where they are compiled)"
        } else {
            "New script file"
        }
    }

    /// Make a source file and start renaming it. Compiled languages keep
    /// their sources in native/src, so new ones go there.
    fn bin_new_file(&mut self) {
        use crate::ProjectLanguage as Language;
        let extension = match self.language {
            Language::Cpp => ".cpp",
            Language::C => ".c",
            Language::Rust => ".rs",
            Language::Python => ".py",
            Language::CSharp => ".cs",
            Language::JavaScript => ".js",
            Language::TypeScript => ".ts",
            Language::Luau => ".luau",
        };
        let folder = if self.language.is_native() { "native/src".to_string() } else { self.bin.folder.clone() };
        let dir = self.root.join(&folder);
        let name = free_name(&dir, "new_file", extension);
        let text = match self.language {
            Language::Cpp => "#include \"neolove.hpp\"\n\n",
            Language::C => "#include \"neolove.h\"\n\n",
            Language::Rust => "// Add `mod <this file's name>;` to lib.rs so it is compiled.\n",
            _ => "",
        };
        if let Err(error) = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join(&name), text)) {
            self.status = format!("Could not create {name}: {error}");
            return;
        }
        if folder != self.bin.folder {
            self.bin_enter(folder.clone());
        }
        self.bin.refresh();
        self.bin.selected = Some(join(&folder, &name));
        self.status = format!("Created {}", join(&folder, &name));
        self.bin_start_rename();
    }

    fn bin_new_folder(&mut self) {
        let dir = self.root.join(&self.bin.folder);
        let name = free_name(&dir, "New Folder", "");
        if let Err(error) = std::fs::create_dir_all(dir.join(&name)) {
            self.status = format!("Could not create a folder: {error}");
            return;
        }
        self.bin.refresh();
        self.bin.selected = Some(join(&self.bin.folder, &name));
        self.bin_start_rename();
    }

    fn bin_start_rename(&mut self) {
        let Some(path) = self.bin.selected.clone() else {
            return;
        };
        let name = file_name(&path).to_string();
        self.bin.renaming = Some(Rename { path, typed: name.clone(), original: name, focus: true });
    }

    /// Enter keeps a rename, Escape cancels it, clicking elsewhere keeps it.
    fn bin_rename_keys(&mut self, ui: &mut Ui) {
        let Some(rename) = self.bin.renaming.as_ref() else {
            return;
        };
        if rename.focus {
            return;
        }
        let focused = ui.is_focused(RENAME_ID);
        if focused && ui.input.escape {
            ui.clear_focus();
            self.bin.renaming = None;
            return;
        }
        if focused && !ui.input.enter {
            return;
        }
        let Some(Rename { path, original, typed, .. }) = self.bin.renaming.take() else {
            return;
        };
        if focused {
            ui.clear_focus();
        }
        let name = typed.trim();
        if name == original {
            return;
        }
        self.bin_rename(&path, name);
    }

    fn bin_rename(&mut self, path: &str, name: &str) {
        if !valid_name(name) {
            self.status = format!("\"{name}\" is not a valid file name");
            return;
        }
        let target = join(&parent(path), name);
        let to = self.root.join(&target);
        if to.exists() {
            self.status = format!("{target} already exists");
            return;
        }
        if let Err(error) = std::fs::rename(self.root.join(path), &to) {
            self.status = format!("Could not rename {path}: {error}");
            return;
        }
        self.after_move(path, &target);
        self.status = format!("Renamed to {target}");
    }

    /// Move a file or folder into `folder` (both project-relative).
    fn bin_move(&mut self, path: &str, folder: &str) {
        if path == folder || folder.starts_with(&format!("{path}/")) || parent(path) == folder {
            return;
        }
        let target = join(folder, file_name(path));
        let to = self.root.join(&target);
        if to.exists() {
            self.status = format!("{target} already exists");
            return;
        }
        if let Err(error) = std::fs::rename(self.root.join(path), &to) {
            self.status = format!("Could not move {path}: {error}");
            return;
        }
        self.after_move(path, &target);
        self.status = format!("Moved to {target}");
    }

    /// Keep the selection, Image controls and caches pointing at a file that
    /// moved from `from` to `to`.
    fn after_move(&mut self, from: &str, to: &str) {
        self.bin.refresh();
        self.bin.thumbs.clear();
        self.bin.selected = Some(to.to_string());
        let prefix = format!("{from}/");
        let mut changed = false;
        for control in &mut self.form.controls {
            if control.image == from {
                control.image = to.to_string();
                changed = true;
            } else if let Some(rest) = control.image.strip_prefix(&prefix) {
                control.image = format!("{to}/{rest}");
                changed = true;
            }
        }
        if changed {
            self.pictures.clear();
            self.status = format!("Moved to {to}; Image controls now use the new path (save the form)");
        }
    }

    fn bin_delete(&mut self) {
        let Some(path) = self.bin.selected.clone() else {
            return;
        };
        let full = self.root.join(&path);
        let folder = full.is_dir();
        let question = if folder {
            format!("Delete the folder \"{path}\" and everything in it?\n\nThis cannot be undone.")
        } else {
            format!("Delete \"{path}\"?\n\nThis cannot be undone.")
        };
        let yes = matches!(
            rfd::MessageDialog::new()
                .set_title("Delete")
                .set_description(question)
                .set_level(rfd::MessageLevel::Warning)
                .set_buttons(rfd::MessageButtons::YesNo)
                .show(),
            rfd::MessageDialogResult::Yes
        );
        if !yes {
            return;
        }
        let result = if folder { std::fs::remove_dir_all(&full) } else { std::fs::remove_file(&full) };
        match result {
            Ok(()) => self.status = format!("Deleted {path}"),
            Err(error) => self.status = format!("Could not delete {path}: {error}"),
        }
        self.bin.selected = None;
        self.bin.refresh();
    }

    /// Copy files (and folders) from outside into the folder the bin shows.
    pub(super) fn import_files(&mut self, files: &[PathBuf]) {
        let dir = self.root.join(&self.bin.folder);
        let mut copied = 0;
        for file in files {
            let Some(name) = file.file_name() else {
                continue;
            };
            // Already in this folder (dragged from it): nothing to do.
            if file.parent() == Some(dir.as_path()) {
                continue;
            }
            let name = name.to_string_lossy();
            let (base, extension) = match name.rsplit_once('.') {
                Some((base, extension)) if !base.is_empty() && file.is_file() => (base.to_string(), format!(".{extension}")),
                _ => (name.to_string(), String::new()),
            };
            let target = dir.join(free_name(&dir, &base, &extension));
            let result = if file.is_dir() { copy_dir(file, &target) } else { std::fs::copy(file, &target).map(|_| ()) };
            match result {
                Ok(()) => copied += 1,
                Err(error) => self.status = format!("Could not import {}: {error}", file.display()),
            }
        }
        if copied > 0 {
            self.status = format!("Imported {copied} item(s) into /{}", self.bin.folder);
        }
        self.bin.refresh();
    }

    /// A file dragged from the bin and let go on the form: a picture makes
    /// an Image control there, or becomes the picture of the Image under it.
    pub(super) fn drop_file(&mut self, path: &str, x: f32, y: f32, target: Option<usize>) {
        if !is_image(path) {
            self.status = format!("Only pictures can be dropped on a form ({} is not one)", file_name(path));
            return;
        }
        if let Some(index) = target
            && self.form.controls[index].kind == ControlKind::Image
        {
            self.checkpoint("");
            self.form.controls[index].image = path.to_string();
            self.pictures.remove(path);
            self.selected = Some(index);
            self.status = format!("{} now shows {path}", self.form.controls[index].name);
            return;
        }
        // Natural size, scaled down to fit a quarter of the form.
        let size = self.picture(path).map(|picture| (picture.width() as f32, picture.height() as f32));
        self.place(ControlKind::Image, x, y);
        let Some(index) = self.selected else {
            return;
        };
        let control = &mut self.form.controls[index];
        control.image = path.to_string();
        if let Some((width, height)) = size.filter(|(w, h)| *w > 0.0 && *h > 0.0) {
            let fit = (self.form.width * 0.5 / width).min(self.form.height * 0.5 / height).min(1.0);
            control.width = (width * fit).round().max(16.0);
            control.height = (height * fit).round().max(16.0);
        }
        self.status = format!("Added {} showing {path}", control.name);
    }
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for item in std::fs::read_dir(from)? {
        let item = item?;
        let target = to.join(item.file_name());
        if item.file_type()?.is_dir() {
            copy_dir(&item.path(), &target)?;
        } else {
            std::fs::copy(item.path(), target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_folders_first_and_skips_hidden_and_build_output() {
        let root = std::env::temp_dir().join(format!("neolove-bin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for dir in ["forms", "assets", "target", ".git", "native/src"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        for file in ["main.luau", "Zebra.txt", ".hidden", "native/src/game.cpp"] {
            std::fs::write(root.join(file), "").unwrap();
        }
        let names: Vec<String> = list(&root, "").into_iter().map(|entry| entry.name).collect();
        assert_eq!(names, ["assets", "forms", "native", "main.luau", "Zebra.txt"]);
        let inner = list(&root, "native/src");
        assert_eq!(inner[0].path, "native/src/game.cpp");
        assert_eq!(free_name(&root, "main", ".luau"), "main2.luau");
        assert!(valid_name("game2.cpp") && !valid_name("a/b") && !valid_name(".."));
        assert!(is_image("assets/Cat.PNG") && !is_image("main.luau"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn files_drop_onto_the_form_and_image_paths_follow_moves() {
        let root = std::env::temp_dir().join(format!("neolove-bin-designer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("assets")).unwrap();
        std::fs::create_dir_all(root.join("pics")).unwrap();
        image::RgbaImage::new(40, 20).save(root.join("assets/cat.png")).unwrap();
        let mut designer =
            Designer::open(root.clone(), crate::editor::app::EditorConfig::default()).unwrap();

        // A picture dropped on the form becomes an Image control showing it.
        designer.drop_file("assets/cat.png", 20.0, 20.0, None);
        let index = designer.selected.unwrap();
        let control = &designer.form.controls[index];
        assert_eq!(control.kind, ControlKind::Image);
        assert_eq!(control.image, "assets/cat.png");
        assert_eq!((control.width, control.height), (40.0, 20.0));
        // Other files are refused.
        let count = designer.form.controls.len();
        designer.drop_file("main.luau", 0.0, 0.0, None);
        assert_eq!(designer.form.controls.len(), count);

        // Moving and renaming keep the control pointing at the file.
        designer.bin_move("assets/cat.png", "pics");
        assert!(root.join("pics/cat.png").is_file());
        assert_eq!(designer.form.controls[index].image, "pics/cat.png");
        designer.bin_rename("pics/cat.png", "dog.png");
        assert_eq!(designer.form.controls[index].image, "pics/dog.png");
        designer.bin_rename("pics", "art");
        assert_eq!(designer.form.controls[index].image, "art/dog.png");
        designer.bin_rename("art/dog.png", "bad/name.png");
        assert!(root.join("art/dog.png").is_file());

        // Imports copy into the folder shown, without overwriting.
        let outside = std::env::temp_dir().join(format!("neolove-bin-import-{}.txt", std::process::id()));
        std::fs::write(&outside, "hi").unwrap();
        designer.bin_enter("art".into());
        designer.import_files(&[outside.clone(), outside.clone()]);
        let stem = outside.file_stem().unwrap().to_string_lossy().into_owned();
        assert!(root.join("art").join(format!("{stem}.txt")).is_file());
        assert!(root.join("art").join(format!("{stem}2.txt")).is_file());

        // New script files go in the folder shown (Luau project) and start renaming.
        designer.bin_new_file();
        assert!(root.join("art/new_file.luau").is_file());
        assert!(designer.bin.renaming.is_some());

        let _ = std::fs::remove_file(outside);
        let _ = std::fs::remove_dir_all(&root);
    }
}

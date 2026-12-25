//! The Packages window (what this project uses, the library on this computer,
//! and what others published), and making a package from files of the project.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};

use super::*;
use crate::plugins::packages::{self, Listing};
use crate::plugins::{self, Family, Manifest, Plugin, export, library};

const FAMILY: Family = Family::Package;
const ROW: f32 = 54.0;
/// Below this width, the details take the place of the list.
const WIDE: f32 = 640.0;
const TABS: [&str; 3] = ["In this project", "My library", "Get more"];

enum Event {
    Found { query: String, result: Result<Vec<Listing>, String> },
    Newer { name: String, version: Option<String> },
    /// Something was installed, updated, removed or made. `key` is what was busy.
    Changed { key: String, result: Result<String, String> },
}

/// A question that is asked before something can be lost.
#[derive(Clone)]
struct Question {
    name: String,
    text: String,
    answer: &'static str,
    kind: Answer,
}

#[derive(Clone, Copy, PartialEq)]
enum Answer {
    Remove,
    Update,
    Forget,
}

/// Something in a package that can be used.
#[derive(Clone, Debug)]
pub(super) struct Part {
    /// In the project.
    path: String,
    label: String,
    note: &'static str,
}

/// The parts of a package under their headings, in the order they are shown.
#[derive(Clone, Debug, Default)]
pub(super) struct Parts(Vec<(&'static str, Vec<Part>)>);

pub(super) struct PackageState {
    tx: Sender<Event>,
    rx: Receiver<Event>,
    /// Read when the window opens and when something changes.
    installed: Option<(Vec<Plugin>, Vec<String>)>,
    kept: Option<(Vec<library::Kept>, Vec<String>)>,
    /// The pictures of packages in the library.
    icons: HashMap<String, Option<Rc<image::RgbaImage>>>,
    parts: Option<(String, Parts)>,
    newer: HashMap<String, String>,
    looked_for_newer: Option<Instant>,
    query: Option<String>,
    found: Vec<Listing>,
    searching: bool,
    status: String,
    busy: HashSet<String>,
    question: Option<Question>,
}

impl Default for PackageState {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            tx,
            rx,
            installed: None,
            kept: None,
            icons: HashMap::new(),
            parts: None,
            newer: HashMap::new(),
            looked_for_newer: None,
            query: None,
            found: Vec::new(),
            searching: false,
            status: String::new(),
            busy: HashSet::new(),
            question: None,
        }
    }
}

#[cfg(test)]
impl PackageState {
    pub(super) fn is_busy(&self) -> bool {
        !self.busy.is_empty()
    }
    pub(super) fn question_text(&self) -> Option<&str> {
        self.question.as_ref().map(|question| question.text.as_str())
    }
}

/// Where the window is.
#[derive(Clone, Debug, Default)]
pub(super) struct PackageView {
    pub(super) tab: usize,
    pub(super) query: String,
    pub(super) scroll: f32,
    /// The name or the repository of what the details are about.
    pub(super) chosen: Option<String>,
    pub(super) details: f32,
}

/// The window that makes a package from files.
#[derive(Clone, Debug, Default)]
pub(super) struct PackageForm {
    chosen: Vec<String>,
    found: export::Found,
    name: String,
    title: String,
    version: String,
    description: String,
    author: String,
    /// A place in the package; empty for none.
    main: String,
    two_d: bool,
    three_d: bool,
    scroll: f32,
    problem: String,
}

/// One row of the list.
struct Item {
    key: String,
    title: String,
    details: String,
    about: String,
    icon: Option<Rc<image::RgbaImage>>,
    /// Such as a newer version.
    mark: Option<String>,
}

/// `path` as the name of a package.
fn package_name(path: &str) -> String {
    let stem = path.trim_end_matches('/').rsplit('/').next().unwrap_or(path);
    let stem = stem.split('.').next().unwrap_or(stem);
    let mut name = String::new();
    for c in stem.chars() {
        if c.is_ascii_uppercase() && name.ends_with(|last: char| last.is_ascii_lowercase()) {
            name.push('-');
        }
        if c.is_ascii_alphanumeric() {
            name.push(c.to_ascii_lowercase());
        } else if !name.is_empty() && !name.ends_with('-') {
            name.push('-');
        }
    }
    let name: String = name.trim_end_matches('-').chars().take(40).collect();
    if name.starts_with(|c: char| c.is_ascii_lowercase()) {
        name
    } else {
        "my-package".into()
    }
}

/// The files of an installed package that are of use in the editor.
fn parts_of(root: &Path, package: &Plugin) -> Parts {
    const HEADINGS: [&str; 9] = [
        "Prefabs", "Scenes", "Components", "Scripts", "Images", "Sounds", "Models", "Materials", "Other files",
    ];
    let place = package.place();
    let mut parts: BTreeMap<usize, Vec<Part>> = BTreeMap::new();
    for file in packages::files(&package.folder).unwrap_or_default().into_keys() {
        let path = format!("{place}/{file}");
        let extension = file.rsplit_once('.').map_or("", |(_, end)| end).to_ascii_lowercase();
        let (heading, note) = match extension.as_str() {
            "neoprefab" => (0, if export::is_3d(&root.join(&path)) { "3D" } else { "2D" }),
            "neoscene" => (1, ""),
            _ if export::is_script(&file) => {
                let source = std::fs::read_to_string(root.join(&path)).unwrap_or_default();
                let mentions = source.contains("ComponentPicker") || source.contains("component_picker");
                if mentions && script_registers_component_picker(&source, &path) {
                    (2, "")
                } else {
                    (3, if file == package.manifest.main { "main" } else { "" })
                }
            }
            "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "hdr" | "exr" => {
                if file == package.manifest.icon {
                    continue;
                }
                (4, "")
            }
            "wav" | "ogg" | "mp3" | "flac" => (5, ""),
            "gltf" | "glb" | "obj" | "fbx" => (6, ""),
            "neomaterial" => (7, ""),
            _ if matches!(file.as_str(), "package.json" | "README.md" | "LICENSE" | "LICENSE.txt") => continue,
            _ => (8, ""),
        };
        // Components are known by their names, everything else by its place.
        let label = if heading == 2 {
            Path::new(&file).file_stem().map_or(file.clone(), |stem| stem.to_string_lossy().into_owned())
        } else {
            file.clone()
        };
        parts.entry(heading).or_default().push(Part { path, label, note });
    }
    Parts(parts.into_iter().map(|(heading, parts)| (HEADINGS[heading], parts)).collect())
}

fn plural(count: usize, what: &str) -> String {
    format!("{count} {what}{}", if count == 1 { "" } else { "s" })
}

/// Text for the bottom of lists: three names and how many more there are.
fn some(names: &[String]) -> String {
    match names.len() {
        0..=3 => names.join(", "),
        count => format!("{} and {} more", names[..3].join(", "), count - 3),
    }
}

impl EditorApp {
    pub(super) fn open_packages(&mut self, tab: usize) {
        self.packages.installed = None;
        self.packages.kept = None;
        self.packages.icons.clear();
        self.packages.question = None;
        self.packages.status.clear();
        self.packages.query = None;
        self.popup = Some(Popup::Packages(PackageView { tab, ..Default::default() }));
    }

    fn packages_changed(&mut self) {
        self.packages.installed = None;
        self.packages.kept = None;
        self.packages.icons.clear();
        self.packages.parts = None;
        self.refresh_project_browser();
    }

    pub(super) fn create_package(&mut self, name: &str) {
        let name = name.trim();
        let made = packages::create(&self.project_root, FAMILY, name, self.language);
        self.packages_changed();
        self.open_packages(0);
        self.packages.status = match made {
            Ok(_) => {
                if let Some(Popup::Packages(view)) = &mut self.popup {
                    view.chosen = Some(name.to_owned());
                }
                format!("Created packages/{name}; put scripts, prefabs and other files in it")
            }
            Err(error) => error,
        };
        self.status.clone_from(&self.packages.status);
    }

    // ---- Background work -----------------------------------------------------

    /// Call once per frame.
    pub(super) fn poll_packages(&mut self, ui: &mut Ui) {
        while let Ok(event) = self.packages.rx.try_recv() {
            ui.wants_redraw = true;
            match event {
                Event::Found { query, result } if self.packages.query.as_ref() == Some(&query) => {
                    self.packages.searching = false;
                    (self.packages.found, self.packages.status) = match result {
                        Ok(found) if found.is_empty() => {
                            (found, "No published package matches.".into())
                        }
                        Ok(found) => {
                            let status = plural(found.len(), "package");
                            (found, status)
                        }
                        Err(error) => (Vec::new(), error),
                    };
                }
                Event::Found { .. } => {}
                Event::Newer { name, version } => {
                    if let Some(version) = version {
                        self.packages.newer.insert(name, version);
                    }
                }
                Event::Changed { key, result } => {
                    self.packages.busy.remove(&key);
                    self.packages_changed();
                    let text = result.unwrap_or_else(|error| error);
                    self.packages.status.clone_from(&text);
                    self.status = text;
                }
            }
        }
        if self.packages.searching || !self.packages.busy.is_empty() {
            ui.wants_redraw = true;
        }
    }

    fn search_packages(&mut self, query: &str) {
        self.packages.query = Some(query.to_owned());
        self.packages.searching = true;
        self.packages.status = "Searching GitHub…".into();
        let (tx, query) = (self.packages.tx.clone(), query.to_owned());
        std::thread::spawn(move || {
            let result = packages::search(FAMILY, &query);
            let _ = tx.send(Event::Found { query, result });
        });
    }

    /// Does `work` in the background, while `key` counts as busy.
    fn change_packages(
        &mut self,
        key: &str,
        work: impl FnOnce(&Path) -> Result<String, String> + Send + 'static,
    ) {
        if !self.packages.busy.insert(key.to_owned()) {
            return;
        }
        let (tx, root, key) =
            (self.packages.tx.clone(), self.project_root.clone(), key.to_owned());
        let work = move || {
            let result = work(&root);
            let _ = tx.send(Event::Changed { key, result });
        };
        // The library of a test belongs to its thread.
        if cfg!(test) {
            work();
        } else {
            std::thread::spawn(work);
        }
    }

    pub(super) fn install_package(&mut self, what: &str) {
        self.packages.status = "Installing…".into();
        let source = what.to_owned();
        self.change_packages(what, move |root| {
            let installed = packages::add(root, FAMILY, &source, false)?;
            let names: Vec<_> = installed
                .iter()
                .map(|package| format!("{} {}", package.title(), package.version))
                .collect();
            Ok(format!("Added {}", names.join(", ")))
        });
    }

    fn update_package(&mut self, package: &Plugin, force: bool) {
        let package = package.clone();
        self.change_packages(&package.manifest.name.clone(), move |root| {
            let title = package.manifest.title();
            Ok(match packages::update(root, &package, force)? {
                Some(new) => format!("Updated {title} to {}", new.version),
                None => format!("{title} is up to date"),
            })
        });
    }

    /// What would go wrong if a package was removed.
    fn ask_to_remove(&mut self, package: &Plugin) {
        let (root, name) = (&self.project_root, &package.manifest.name);
        let mut text = format!("Remove {} from this project?", package.manifest.title());
        let users: Vec<_> = packages::dependents(root, FAMILY, name)
            .iter()
            .map(|user| user.manifest.title().to_owned())
            .collect();
        if !users.is_empty() {
            text += &format!(" {} needs it.", some(&users));
        }
        let uses = packages::uses(root, FAMILY, name);
        if !uses.is_empty() {
            text += &format!(" It is used by {}.", some(&uses));
        }
        if packages::changed(package) {
            text += " Its files were changed here, and the changes will be lost.";
        }
        self.packages.question =
            Some(Question { name: name.clone(), text, answer: "Remove", kind: Answer::Remove });
    }

    fn answer_package_question(&mut self, question: &Question) {
        let name = question.name.clone();
        match question.kind {
            Answer::Remove => self.change_packages(&question.name, move |root| {
                let removed = packages::remove(root, FAMILY, &name, true)?;
                Ok(format!("Removed {}", removed.join(", ")))
            }),
            Answer::Update => {
                let installed = self.installed_packages().0;
                if let Some(package) = installed.iter().find(|package| package.manifest.name == name) {
                    self.update_package(package, true);
                }
            }
            Answer::Forget => {
                self.packages.status = match library::forget(&name) {
                    Ok(()) => format!("Removed {name} from your library"),
                    Err(error) => error,
                };
                self.packages_changed();
            }
        }
    }

    fn installed_packages(&mut self) -> (Vec<Plugin>, Vec<String>) {
        self.packages
            .installed
            .get_or_insert_with(|| plugins::find_all(&self.project_root, FAMILY))
            .clone()
    }

    fn library_icon(&mut self, name: &str) -> Option<Rc<image::RgbaImage>> {
        self.packages
            .icons
            .entry(name.to_owned())
            .or_insert_with(|| {
                let bytes = library::icon(name)?;
                let mut limits = image::io::Limits::default();
                limits.max_image_width = Some(4096);
                limits.max_image_height = Some(4096);
                let mut reader = image::io::Reader::new(std::io::Cursor::new(bytes));
                reader.limits(limits);
                let image = reader.with_guessed_format().ok()?.decode().ok()?;
                Some(Rc::new(image.thumbnail(128, 128).to_rgba8()))
            })
            .clone()
    }

    /// Puts a prefab where the scene is being looked at.
    pub(super) fn place_prefab(&mut self, path: &Path) {
        let area = self.last_viewport;
        self.place_prefab_at(path, area.x + area.w * 0.5, area.y + area.h * 0.5);
    }

    /// Puts a prefab at a place on the screen.
    pub(super) fn place_prefab_at(&mut self, path: &Path, x: f32, y: f32) {
        let area = self.last_viewport;
        if !self.uses_3d_view_tools() {
            let x = (x - area.x - self.cam_x) / self.cam_zoom;
            let y = (y - area.y - self.cam_y) / self.cam_zoom;
            self.instantiate_prefab(path, x.round(), y.round());
            return;
        }
        let hits = &self.viewport_3d_triangle_hits;
        let position = viewport_surface_hit_3d(hits, x, y, &HashSet::new(), false, 1.0)
            .map_or_else(
                || viewport_drop_position_3d(self.viewport_camera_3d, area, x, y),
                |hit| hit.position,
            );
        let known: HashSet<u64> = self.scene.entities.iter().map(|entity| entity.id).collect();
        self.instantiate_prefab(path, position.x, position.y);
        if let Some(entity) = self
            .selected
            .filter(|id| !known.contains(id))
            .and_then(|id| self.scene.entity_mut(id))
        {
            entity.position_z = position.z;
        }
    }

    // ---- The window ------------------------------------------------------------

    /// The switch between the windows for packages and plugins, which are the
    /// two kinds of things that others can make. Returns whether it was used.
    pub(super) fn draw_add_on_switch(ui: &mut Ui, panel: Rect, packages: bool, interactive: bool) -> bool {
        let x = panel.right() - 40.0 - 172.0;
        let mut used = false;
        for (index, name) in ["Packages", "Plugins"].into_iter().enumerate() {
            let current = packages == (index == 0);
            let rect = Rect::new(x + index as f32 * 84.0, panel.y + 8.0, 82.0, 24.0);
            let fill = if current { ui.theme.accent } else { ui.theme.button };
            let text = ui.theme.text;
            used |= ui.button_colored(rect, name, fill, text) && interactive && !current;
            ui.tooltip(
                rect,
                if index == 0 {
                    "Prefabs, scripts and assets to use in games"
                } else {
                    "Tools for the editor, and code that hooks into the game"
                },
            );
        }
        used
    }

    fn draw_package_icon(ui: &mut Ui, rect: Rect, title: &str, icon: Option<&image::RgbaImage>) {
        if let Some(icon) = icon {
            let scale = (rect.w / icon.width() as f32).min(rect.h / icon.height() as f32);
            let (w, h) = (icon.width() as f32 * scale, icon.height() as f32 * scale);
            let fit = Rect::new(rect.x + (rect.w - w) * 0.5, rect.y + (rect.h - h) * 0.5, w, h);
            ui.painter.draw_image(icon, fit, None, [255; 4]);
            return;
        }
        // The same color for the same name, dark enough for white letters.
        const COLORS: [[u8; 4]; 6] = [
            [62, 99, 170, 255],
            [38, 124, 110, 255],
            [140, 82, 158, 255],
            [170, 88, 48, 255],
            [94, 112, 46, 255],
            [168, 62, 92, 255],
        ];
        let sum: usize = title.bytes().map(usize::from).sum();
        ui.painter.fill_round_rect(rect, 6.0, COLORS[sum % COLORS.len()]);
        let letter: String = title.chars().next().into_iter().flat_map(char::to_uppercase).collect();
        let size = rect.h * 0.5;
        let x = rect.x + (rect.w - ui.painter.text_width(&letter, size)) * 0.5;
        ui.painter.text(x, rect.y + rect.h * 0.22, &letter, size, [255; 4]);
    }

    fn package_items(&mut self, view: &PackageView) -> Vec<Item> {
        let needle = view.query.trim().to_lowercase();
        let matches = |manifest: &Manifest| {
            needle.is_empty()
                || [&manifest.name, &manifest.title, &manifest.description]
                    .iter()
                    .any(|text| text.to_lowercase().contains(&needle))
        };
        match view.tab {
            0 => {
                let (installed, _) = self.installed_packages();
                installed
                    .into_iter()
                    .filter(|package| matches(&package.manifest))
                    .map(|package| {
                        let manifest = &package.manifest;
                        let icon = (!manifest.icon.is_empty())
                            .then(|| self.load_image(&format!("{}/{}", package.place(), manifest.icon)))
                            .flatten();
                        let newer = self.packages.newer.get(&manifest.name).filter(|new| {
                            plugins::parse_version(new) > plugins::parse_version(&manifest.version)
                        });
                        Item {
                            key: manifest.name.clone(),
                            title: manifest.title().to_owned(),
                            details: manifest.version.clone(),
                            about: manifest.description.clone(),
                            icon,
                            mark: newer.map(|version| format!("{version} is out")),
                        }
                    })
                    .collect()
            }
            1 => {
                let (kept, _) = self.packages.kept.get_or_insert_with(library::list).clone();
                kept.into_iter()
                    .filter(|kept| matches(&kept.manifest))
                    .map(|kept| Item {
                        key: kept.manifest.name.clone(),
                        title: kept.manifest.title().to_owned(),
                        details: kept.manifest.version.clone(),
                        about: kept.manifest.description.clone(),
                        icon: self.library_icon(&kept.manifest.name),
                        mark: None,
                    })
                    .collect()
            }
            _ => {
                // Something that looks like a repository can be installed directly.
                let direct = view.query.trim().trim_start_matches("https://github.com/").trim_end_matches('/');
                let known = |listing: &Listing| listing.repository.eq_ignore_ascii_case(direct);
                let direct = (packages::valid_repository(direct) && !self.packages.found.iter().any(known))
                    .then(|| Listing {
                        repository: direct.to_owned(),
                        description: "Add from this repository.".into(),
                        stars: 0,
                        updated: String::new(),
                    });
                direct
                    .into_iter()
                    .chain(self.packages.found.iter().cloned())
                    .map(|listing| {
                        let (owner, name) = listing.repository.split_once('/').unwrap_or_default();
                        Item {
                            title: packages::title_of(name.trim_start_matches("neolove-")),
                            details: format!("by {owner}"),
                            about: listing.description.clone(),
                            icon: None,
                            mark: (listing.stars > 0).then(|| plural(listing.stars as usize, "star")),
                            key: listing.repository,
                        }
                    })
                    .collect()
            }
        }
    }

    pub(super) fn draw_packages(&mut self, ui: &mut Ui, mut view: PackageView, w: f32, h: f32, interactive: bool) {
        let theme = self.config.theme.clone();
        let width = (w - 40.0).clamp(340.0, 880.0);
        let height = (h - 60.0).clamp(280.0, 600.0);
        let panel = Rect::new((w - width) * 0.5, (h - height) * 0.5, width, height);
        let (x, y) = (panel.x, panel.y);
        ui.painter.fill_rect(Rect::new(0.0, 0.0, w, h), ui::SCRIM);
        ui.painter.fill_round_rect(panel, PANEL_RADIUS, theme.panel);
        ui.painter.stroke_round_rect(panel, PANEL_RADIUS, theme.border);
        ui.icon(x + 22.0, y + 20.0, icon::WORKSPACES, 17.0, theme.accent);
        ui.painter.text(x + 36.0, y + 12.0, "Packages", 16.0, theme.text);
        let close = Rect::new(panel.right() - 32.0, y + 8.0, 24.0, 24.0);
        let mut open = !(interactive && ui.icon_toggle(close, icon::CLOSE, false, theme.text_dim));
        if Self::draw_add_on_switch(ui, panel, true, interactive) {
            self.open_plugins();
            return;
        }

        // The tabs, then what can be added.
        let tab_width = ((width - 24.0) / 3.0).min(122.0);
        for (index, name) in TABS.into_iter().enumerate() {
            let tab = Rect::new(x + 12.0 + index as f32 * tab_width, y + 42.0, tab_width - 4.0, 26.0);
            if ui.list_row(tab, name, view.tab == index, 0.0) && interactive && view.tab != index {
                view = PackageView { tab: index, ..Default::default() };
                self.packages.status.clear();
                self.packages.query = None;
                self.packages.question = None;
                ui.clear_focus();
            }
        }
        let wide = width >= WIDE;
        let tools_y = if wide { y + 42.0 } else { y + 74.0 };
        let new = Rect::new(panel.right() - 12.0 - 122.0, tools_y, 122.0, 26.0);
        let file = Rect::new(new.x - 136.0, tools_y, 130.0, 26.0);
        if ui.icon_button(new, icon::ADD, "New package") && interactive {
            self.open_prompt("Name of the package, such as space-kit", Pending::CreatePackage, "");
            return;
        }
        ui.tooltip(new, "Start an empty package. To make one from files of this project, right-click them and choose Export as package…");
        if ui.icon_button(file, icon::FOLDER_OPEN, "Install a file…")
            && interactive
            && let Some(path) = rfd::FileDialog::new()
                .set_title("Choose a package")
                .add_filter("NeoLOVE package", &[FAMILY.extension()])
                .pick_file()
        {
            self.install_package(&path.to_string_lossy());
            view = PackageView::default();
        }
        ui.tooltip(file, FAMILY.warning());

        let top = if wide { y + 80.0 } else { y + 108.0 };
        let body = Rect::new(x + 12.0, top, width - 24.0, panel.bottom() - 34.0 - top);
        let items = self.package_items(&view);
        if wide && !items.iter().any(|item| Some(&item.key) == view.chosen.as_ref()) {
            view.chosen = items.first().map(|item| item.key.clone());
            view.details = 0.0;
        }
        let list = if wide { Rect::new(body.x, body.y, 290.0, body.h) } else { body };
        if wide || view.chosen.is_none() {
            self.draw_package_list(ui, &mut view, &items, list, interactive);
        }
        let side = if wide {
            let line = Rect::new(list.right() + 9.0, body.y, 1.0, body.h);
            ui.painter.fill_rect(line, theme.border);
            Rect::new(list.right() + 20.0, body.y, body.right() - list.right() - 20.0, body.h)
        } else {
            body
        };
        if let Some(chosen) = view.chosen.clone() {
            let item = items.iter().find(|item| item.key == chosen);
            if let Some(item) = item {
                let popup = self.draw_package_details(ui, &mut view, item, side, wide, interactive);
                if popup {
                    return;
                }
            } else {
                view.chosen = None;
            }
        }

        // GitHub answers 60 questions an hour.
        let looked = self.packages.looked_for_newer;
        if !cfg!(test)
            && view.tab == 0
            && looked.is_none_or(|looked| looked.elapsed() > Duration::from_secs(1800))
        {
            self.packages.looked_for_newer = Some(Instant::now());
            let (tx, root) = (self.packages.tx.clone(), self.project_root.clone());
            let installed = self.installed_packages().0;
            std::thread::spawn(move || {
                for package in installed {
                    let version = packages::newer(&root, &package).ok().flatten();
                    let version = version.map(|newer| newer.version().to_owned());
                    let _ = tx.send(Event::Newer { name: package.manifest.name, version });
                }
            });
        }

        let problems = match view.tab {
            0 => self.installed_packages().1,
            1 => self.packages.kept.clone().unwrap_or_default().1,
            _ => Vec::new(),
        };
        let footer = if !self.packages.status.is_empty() {
            self.packages.status.clone()
        } else if let Some(problem) = problems.first() {
            problem.clone()
        } else {
            match view.tab {
                0 => "A package works in every language, and stays in your project's folder packages.".into(),
                1 => "Packages that you keep on this computer, ready for any project.".into(),
                _ => FAMILY.warning().to_owned(),
            }
        };
        let foot = Rect::new(x + 14.0, panel.bottom() - 25.0, width - 28.0, 18.0);
        ui.painter.text_clipped(foot.x, foot.y, &footer, 12.0, theme.text_dim, foot.w);
        if ui.painter.text_width(&footer, 12.0) > foot.w {
            ui.tooltip(foot, &footer);
        }

        if interactive && ui.input.mouse_pressed && !panel.contains(ui.input.mouse_x, ui.input.mouse_y) {
            open = false;
        }
        if open {
            self.popup = Some(Popup::Packages(view));
        } else {
            self.packages.question = None;
            ui.clear_focus();
        }
    }

    fn draw_package_list(&mut self, ui: &mut Ui, view: &mut PackageView, items: &[Item], area: Rect, interactive: bool) {
        let theme = self.config.theme.clone();
        let search = Rect::new(area.x, area.y, area.w, 26.0);
        // Each list has its own words to look for.
        let id = format!("package_search_{}", view.tab);
        let edit = ui.text_field(&id, search, &view.query);
        if edit.changed {
            view.query = edit.text;
            view.scroll = 0.0;
        }
        let focused = ui.is_focused(&id);
        let online = view.tab == 2;
        if view.query.is_empty() && !focused {
            let hint = if online { "Search, or paste a GitHub repository" } else { "Search" };
            ui.painter.text_clipped(search.x + 8.0, search.y + 5.0, hint, 13.0, theme.text_dim, search.w - 16.0);
        }
        if online
            && !cfg!(test)
            && (self.packages.query.is_none()
                || (focused && ui.input.enter && self.packages.query.as_deref() != Some(view.query.trim())))
        {
            view.scroll = 0.0;
            self.search_packages(&view.query.trim().to_owned());
        }

        let list = Rect::new(area.x, area.y + 34.0, area.w, area.h - 34.0);
        let content = items.len() as f32 * (ROW + 4.0);
        if interactive && list.contains(ui.input.mouse_x, ui.input.mouse_y) && ui.input.scroll != 0.0 {
            view.scroll -= ui.input.scroll * 48.0;
            ui.wants_redraw = true;
        }
        view.scroll = view.scroll.clamp(0.0, (content - list.h).max(0.0));
        let clip = ui.painter.push_clip(list);
        let over = list.contains(ui.input.mouse_x, ui.input.mouse_y);
        for (index, item) in items.iter().enumerate() {
            let row = Rect::new(list.x, list.y + index as f32 * (ROW + 4.0) - view.scroll, list.w, ROW);
            if row.bottom() < list.y || row.y > list.bottom() {
                continue;
            }
            let chosen = view.chosen.as_ref() == Some(&item.key);
            if ui.list_row(row, "", chosen, 0.0) && interactive && over {
                view.chosen = Some(item.key.clone());
                view.details = 0.0;
                self.packages.question = None;
            }
            Self::draw_package_icon(ui, Rect::new(row.x + 8.0, row.y + 9.0, 36.0, 36.0), &item.title, item.icon.as_deref());
            let (left, space) = (row.x + 54.0, row.w - 62.0);
            let mark = item.mark.as_deref().unwrap_or(&item.details);
            let mark_width = ui.painter.text_width(mark, 12.0).min(space * 0.45);
            let color = if item.mark.is_some() && view.tab == 0 { theme.text } else { theme.text_dim };
            ui.painter.text_clipped(row.right() - 10.0 - mark_width, row.y + 10.0, mark, 12.0, color, mark_width + 1.0);
            ui.painter.text_clipped(left, row.y + 8.0, &item.title, 14.0, theme.text, space - mark_width - 12.0);
            let about = if item.about.is_empty() { &item.key } else { &item.about };
            ui.painter.text_clipped(left, row.y + 29.0, about, 12.0, theme.text_dim, space - 4.0);
        }
        ui.painter.set_clip_raw(clip);
        ui.scroll_thumb(list, content, view.scroll);
        if items.is_empty() {
            let text = match view.tab {
                _ if online => self.packages.status.clone(),
                _ if !view.query.is_empty() => "Nothing matches.".into(),
                0 => "No packages yet. Add one from your library or Get more, or right-click files in the project panel and choose Export as package….".into(),
                _ => "Your library is empty. Open a package of this project and choose Keep in my library, to have it in your other projects, too.".into(),
            };
            let rect = Rect::new(list.x + 8.0, list.y + 10.0, list.w - 16.0, 100.0);
            ui.painter.text_wrapped(rect, &text, 13.0, 18.0, theme.text_dim);
        }
    }

    /// Returns whether another popup was opened.
    fn draw_package_details(&mut self, ui: &mut Ui, view: &mut PackageView, item: &Item, area: Rect, wide: bool, interactive: bool) -> bool {
        let theme = self.config.theme.clone();
        let mut y = area.y;
        if !wide {
            if ui.icon_button(Rect::new(area.x, y, 76.0, 24.0), icon::CHEVRON_LEFT, "Back") && interactive {
                view.chosen = None;
                self.packages.question = None;
                return false;
            }
            y += 32.0;
        }
        let (installed, _) = self.installed_packages();
        let package = installed.iter().find(|package| match view.tab {
            2 => package.record.as_ref().is_some_and(|record| record.source.eq_ignore_ascii_case(&item.key)),
            _ => package.manifest.name == item.key,
        });
        let kept = self.packages.kept.get_or_insert_with(library::list).0.clone();
        let kept = kept.into_iter().find(|kept| kept.manifest.name == item.key);
        let listing = self.packages.found.iter().find(|listing| listing.repository == item.key).cloned();

        Self::draw_package_icon(ui, Rect::new(area.x, y, 48.0, 48.0), &item.title, item.icon.as_deref());
        let space = area.w - 60.0;
        ui.painter.text_clipped(area.x + 60.0, y + 4.0, &item.title, 17.0, theme.text, space);
        let manifest = match view.tab {
            0 => package.map(|package| package.manifest.clone()),
            1 => kept.as_ref().map(|kept| kept.manifest.clone()),
            _ => None,
        };
        let source = match (view.tab, package.and_then(|package| package.record.as_ref())) {
            (0, None) => "written in this project".to_owned(),
            (0, Some(record)) if record.source == library::SOURCE => "from your library".into(),
            (0, Some(record)) => match record.source.strip_prefix("./") {
                Some(file) => format!("from the file {file}"),
                None => format!("from {}", record.source),
            },
            (1, _) => kept.as_ref().map_or(String::new(), |kept| plural(kept.versions.len(), "version")),
            _ => listing.as_ref().map_or(item.key.clone(), |listing| {
                format!("{} · {} · {}", listing.repository, plural(listing.stars as usize, "star"), listing.updated)
            }),
        };
        let line = match &manifest {
            Some(manifest) => format!("{} · {source}", manifest.version),
            None => source,
        };
        ui.painter.text_clipped(area.x + 60.0, y + 27.0, &line, 12.0, theme.text_dim, space);
        y += 58.0;

        // What can be done with it.
        if let Some(question) = self.packages.question.clone() {
            let lines = (ui.painter.text_width(&question.text, 13.0) / (area.w - 24.0)).ceil().clamp(1.0, 6.0);
            let text_height = (lines + 1.0) * 17.0;
            let card = Rect::new(area.x, y, area.w, text_height + 44.0);
            ui.painter.fill_round_rect(card, 6.0, theme.header);
            ui.painter.stroke_round_rect(card, 6.0, theme.danger);
            let rect = Rect::new(card.x + 12.0, card.y + 10.0, card.w - 24.0, text_height);
            ui.painter.text_wrapped(rect, &question.text, 13.0, 17.0, theme.text);
            let yes = Rect::new(card.x + 12.0, card.bottom() - 34.0, 130.0, 24.0);
            if ui.button_colored(yes, question.answer, theme.danger, theme.text) && interactive {
                self.packages.question = None;
                self.answer_package_question(&question);
                return false;
            }
            if ui.button(Rect::new(yes.right() + 6.0, yes.y, 80.0, 24.0), "Cancel") && interactive {
                self.packages.question = None;
            }
            return false;
        }
        let mut buttons: Vec<(&str, String, char)> = Vec::new();
        match (view.tab, package) {
            (0, Some(package)) => {
                if let Some(version) = item.mark.as_ref().and_then(|_| self.packages.newer.get(&item.key)) {
                    buttons.push(("update", format!("Update to {version}"), icon::ARROW_UPWARD));
                }
                let same = kept.as_ref().is_some_and(|kept| kept.versions.contains(&package.manifest.version));
                if !same || package.record.is_none() {
                    buttons.push(("keep", "Keep in my library".into(), icon::SAVE));
                }
                if package.record.is_some() {
                    buttons.push(("remove", "Remove".into(), icon::DELETE));
                }
                buttons.push(("folder", "Folder".into(), icon::FOLDER_OPEN));
            }
            (1, there) => {
                match there.map(|there| there.manifest.version == item.details) {
                    Some(true) => buttons.push(("", "In this project".into(), icon::CHECK)),
                    // It says so itself if that is not possible.
                    Some(false) => buttons.push(("add", format!("Use {} here", item.details), icon::ARROW_UPWARD)),
                    None => buttons.push(("add", "Add to this project".into(), icon::ADD)),
                }
                buttons.push(("forget", "Remove from library".into(), icon::DELETE));
            }
            (_, there) => {
                buttons.push(if there.is_some() {
                    ("", "In this project".into(), icon::CHECK)
                } else {
                    ("add", "Add to this project".into(), icon::ADD)
                });
                buttons.push(("page", "Page on GitHub".into(), icon::OPEN_IN_NEW));
            }
        }
        let busy = self.packages.busy.contains(&item.key);
        let mut left = area.x;
        for (what, text, glyph) in buttons {
            let text = if busy && what == "add" { "Adding…".to_owned() } else { text };
            let size = ui.painter.text_width(&text, 14.0) + 42.0;
            if left > area.x && left + size > area.right() {
                left = area.x;
                y += 32.0;
            }
            let rect = Rect::new(left, y, size, 26.0);
            left += size + 6.0;
            if what.is_empty() {
                ui.icon(rect.x + 9.0, rect.y + 13.0, glyph, 15.0, theme.text_dim);
                ui.painter.text(rect.x + 22.0, rect.y + 5.0, &text, 13.0, theme.text_dim);
                continue;
            }
            if !ui.icon_button(rect, glyph, &text) || !interactive || busy {
                continue;
            }
            match (what, package) {
                ("add", _) => self.install_package(&item.key),
                ("page", _) => crate::editor::docs::open_url(&format!("https://github.com/{}", item.key)),
                ("forget", _) => {
                    self.packages.question = Some(Question {
                        name: item.key.clone(),
                        text: format!("Remove {} from your library? Projects that have it keep it.", item.title),
                        answer: "Remove",
                        kind: Answer::Forget,
                    });
                }
                ("remove", Some(package)) => self.ask_to_remove(package),
                ("update", Some(package)) if packages::changed(package) => {
                    self.packages.question = Some(Question {
                        name: item.key.clone(),
                        text: format!("Files of {} were changed in this project. An update replaces them, and the changes will be lost.", item.title),
                        answer: "Update",
                        kind: Answer::Update,
                    });
                }
                ("update", Some(package)) => self.update_package(package, false),
                ("keep", Some(package)) => {
                    let kept = packages::pack(&package.folder, FAMILY).and_then(|package| library::keep(&package, false));
                    self.packages.status = match kept {
                        Ok(kept) => format!("{} {} is in your library now", kept.title(), kept.version),
                        Err(error) => error,
                    };
                    self.packages.kept = None;
                    self.packages.icons.clear();
                }
                ("folder", Some(package)) => {
                    let folder = package.folder.clone();
                    self.navigate_bin(folder);
                    ui.clear_focus();
                    return true;
                }
                _ => {}
            }
        }
        y += 38.0;

        // The rest can be longer than the window.
        let rest = Rect::new(area.x, y, area.w, area.bottom() - y);
        if interactive && rest.contains(ui.input.mouse_x, ui.input.mouse_y) && ui.input.scroll != 0.0 {
            view.details -= ui.input.scroll * 48.0;
            ui.wants_redraw = true;
        }
        let clip = ui.painter.push_clip(rest);
        let mut y = rest.y - view.details;
        let about = if item.about.is_empty() { "No description." } else { &item.about };
        let lines = (ui.painter.text_width(about, 13.0) / (area.w - 12.0) + 0.1).ceil().clamp(1.0, 5.0);
        ui.painter.text_wrapped(Rect::new(area.x, y, area.w - 12.0, lines * 18.0), about, 13.0, 18.0, theme.text);
        y += lines * 18.0 + 8.0;
        let mut acted = None;
        if let Some(manifest) = &manifest {
            let needs: Vec<_> = manifest
                .dependencies
                .iter()
                .map(|(name, want)| format!("{} {}", packages::title_of(name), want.rsplit('@').next().unwrap_or(want)))
                .collect();
            let facts = [
                ("Works in", format!("{} projects", manifest.kinds_text())),
                ("Made by", manifest.author.clone()),
                ("License", manifest.license.clone()),
                ("Needs", needs.join(", ")),
                ("Versions", kept.as_ref().filter(|_| view.tab == 1).map_or(String::new(), |kept| kept.versions.join(", "))),
            ];
            for (label, value) in facts.iter().filter(|(_, value)| !value.is_empty()) {
                ui.painter.text(area.x, y, label, 12.0, theme.text_dim);
                ui.painter.text_clipped(area.x + 70.0, y, value, 12.0, theme.text, area.w - 82.0);
                y += 18.0;
            }
            y += 8.0;
        }
        if view.tab == 0
            && let Some(package) = package
        {
            if self.packages.parts.as_ref().is_none_or(|(name, _)| *name != item.key) {
                self.packages.parts = Some((item.key.clone(), parts_of(&self.project_root, package)));
            }
            let parts = self.packages.parts.clone().unwrap_or_default().1;
            if parts.0.is_empty() {
                let text = "It has no files yet. Put scripts, prefabs and assets in its folder.";
                ui.painter.text_clipped(area.x, y, text, 13.0, theme.text_dim, area.w - 12.0);
                y += 24.0;
            }
            for (heading, parts) in &parts.0 {
                ui.painter.text(area.x, y, &format!("{heading} ({})", parts.len()), 13.0, theme.text);
                y += 22.0;
                if *heading == "Images" {
                    y = self.draw_package_images(ui, parts, area, y, rest, interactive, &mut acted);
                    continue;
                }
                for part in parts {
                    let row = Rect::new(area.x, y, area.w - 12.0, 26.0);
                    y += 28.0;
                    if row.bottom() < rest.y || row.y > rest.bottom() {
                        continue;
                    }
                    let usable = interactive && row.y >= rest.y - 8.0 && row.bottom() <= rest.bottom() + 8.0;
                    if let Some(action) = self.draw_package_part(ui, heading, part, row, usable) {
                        acted = Some(action);
                    }
                }
                y += 8.0;
            }
        }
        ui.painter.set_clip_raw(clip);
        let content = y + view.details - rest.y;
        view.details = view.details.clamp(0.0, (content - rest.h).max(0.0));
        ui.scroll_thumb(rest, content, view.details);
        match acted {
            Some(PartAction::Place(path)) => {
                ui.clear_focus();
                self.place_prefab(&self.project_root.join(path));
                true
            }
            Some(PartAction::Run(action)) => {
                ui.clear_focus();
                self.perform(action);
                true
            }
            None => false,
        }
    }

    fn draw_package_part(&self, ui: &mut Ui, heading: &str, part: &Part, row: Rect, usable: bool) -> Option<PartAction> {
        let theme = &self.config.theme;
        let path = self.project_root.join(&part.path);
        let (glyph, button) = match heading {
            "Prefabs" => (icon::VIEW_QUILT, "Place"),
            "Scenes" => (icon::ARTICLE, "Open"),
            "Components" => (icon::EXTENSION, if self.selected.is_some() { "Add" } else { "" }),
            "Scripts" => (icon::CODE, "Open"),
            "Sounds" => (icon::AUDIOTRACK, ""),
            "Models" => (icon::VIEW_IN_AR, ""),
            "Materials" => (icon::PALETTE, "Open"),
            _ => (icon::INSERT_DRIVE_FILE, ""),
        };
        ui.painter.fill_round_rect(row, 4.0, theme.header);
        ui.icon(row.x + 14.0, row.y + 13.0, glyph, 15.0, theme.text_dim);
        let mut right = row.right() - 4.0;
        let mut clicked = false;
        if !button.is_empty() {
            let rect = Rect::new(right - 58.0, row.y + 3.0, 58.0, 20.0);
            clicked = ui.button(rect, button) && usable;
            if heading == "Components" {
                ui.tooltip(rect, "Add it to the selected entity");
            }
            right = rect.x - 6.0;
        }
        if !part.note.is_empty() {
            let width = ui.painter.text_width(part.note, 12.0) + 4.0;
            ui.painter.text(right - width, row.y + 6.0, part.note, 12.0, theme.text_dim);
            right -= width + 6.0;
        }
        ui.painter.text_clipped(row.x + 28.0, row.y + 5.0, &part.label, 13.0, theme.text, right - row.x - 30.0);
        if !clicked {
            return None;
        }
        Some(match heading {
            "Prefabs" => PartAction::Place(part.path.clone()),
            "Scenes" => PartAction::Run(Action::OpenScene(path)),
            "Components" => PartAction::Run(Action::AddScriptComponent(self.selected?, part.path.clone())),
            "Materials" => PartAction::Run(Action::OpenMaterial(path)),
            _ => PartAction::Run(Action::OpenPath(path)),
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_package_images(&self, ui: &mut Ui, parts: &[Part], area: Rect, mut y: f32, rest: Rect, interactive: bool, acted: &mut Option<PartAction>) -> f32 {
        const SIZE: f32 = 58.0;
        let columns = ((area.w - 12.0) / (SIZE + 6.0)).floor().max(1.0) as usize;
        let (mx, my) = (ui.input.mouse_x, ui.input.mouse_y);
        for row in parts.chunks(columns) {
            for (index, part) in row.iter().enumerate() {
                let rect = Rect::new(area.x + index as f32 * (SIZE + 6.0), y, SIZE, SIZE);
                if rect.bottom() < rest.y || rect.y > rest.bottom() {
                    continue;
                }
                ui.painter.fill_round_rect(rect, 4.0, self.config.theme.viewport_bg);
                match self.load_image(&part.path) {
                    Some(image) => Self::draw_package_icon(ui, rect.shrink(5.0), "", Some(&image)),
                    None => ui.icon(rect.x + SIZE * 0.5, rect.y + SIZE * 0.5, icon::IMAGE, 22.0, self.config.theme.text_dim),
                }
                if rest.contains(mx, my) {
                    ui.tooltip(rect, &part.label);
                    if interactive && ui.blank_button(rect, &part.path) {
                        *acted = Some(PartAction::Run(Action::OpenPath(self.project_root.join(&part.path))));
                    }
                }
            }
            y += SIZE + 6.0;
        }
        y + 6.0
    }

    // ---- Making a package --------------------------------------------------------

    /// Shows what a package of these files of the project would have in it.
    pub(super) fn open_package_export(&mut self, paths: &[PathBuf]) {
        let chosen: Vec<String> = paths
            .iter()
            .filter_map(|path| path.strip_prefix(&self.project_root).ok())
            .map(|path| path.to_string_lossy().replace('\\', "/"))
            .filter(|path| !path.is_empty())
            .collect();
        let name = package_name(chosen.first().map_or("", String::as_str));
        let mut form = PackageForm {
            chosen,
            title: packages::title_of(&name),
            version: library::next_version(&name),
            author: self.packages_author(),
            name,
            two_d: true,
            three_d: true,
            ..Default::default()
        };
        if self.look_for_package_files(&mut form) {
            let kinds = &form.found.kinds;
            form.two_d = kinds.is_empty() || kinds.iter().any(|kind| kind == "2d");
            form.three_d = kinds.is_empty() || kinds.iter().any(|kind| kind == "3d");
            let scripts = form.found.scripts();
            // Scripts that are components are used by themselves.
            let likely = scripts.into_iter().find(|script| {
                let stem = script.rsplit('/').next().unwrap_or(script).split('.').next().unwrap_or("");
                matches!(stem, "init" | "main" | "index") || stem == form.name
            });
            form.main = likely.map(str::to_owned).unwrap_or_default();
            self.popup = Some(Popup::PackageExport(form));
        } else {
            self.popup = Some(Popup::Error { message: form.problem, copied: false });
        }
    }

    /// The author of the packages that this project has written itself.
    fn packages_author(&mut self) -> String {
        let (installed, _) = self.installed_packages();
        installed
            .into_iter()
            .filter(|package| package.record.is_none())
            .map(|package| package.manifest.author)
            .find(|author| !author.is_empty())
            .unwrap_or_default()
    }

    fn look_for_package_files(&self, form: &mut PackageForm) -> bool {
        match export::collect(&self.project_root, &form.chosen) {
            Ok(found) => {
                form.found = found;
                if !form.found.scripts().contains(&form.main.as_str()) {
                    form.main.clear();
                }
                form.problem.clear();
                true
            }
            Err(error) => {
                form.problem = error;
                false
            }
        }
    }

    /// Makes the package. `None` if no place for the file was chosen.
    pub(super) fn finish_package_export(&self, form: &PackageForm, to_library: bool) -> Result<Option<String>, String> {
        let manifest = Self::package_from(form);
        let package = export::make(&self.project_root, &form.found, &manifest)?;
        if to_library {
            library::keep(&package, false)?;
            return Ok(Some(format!("{} {} is in your library", manifest.title(), manifest.version)));
        }
        let Some(path) = rfd::FileDialog::new()
            .set_title("Save the package")
            .set_file_name(format!("{}.{}", manifest.name, FAMILY.extension()))
            .add_filter("NeoLOVE package", &[FAMILY.extension()])
            .save_file()
        else {
            return Ok(None);
        };
        std::fs::write(&path, package).map_err(|error| format!("{}: {error}", path.display()))?;
        Ok(Some(format!("Saved {} {}", manifest.title(), manifest.version)))
    }

    #[cfg(test)]
    pub(super) fn ask_to_remove_package(&mut self, name: &str) {
        let (installed, _) = self.installed_packages();
        if let Some(package) = installed.iter().find(|package| package.manifest.name == name) {
            self.ask_to_remove(package);
        }
        if let Some(Popup::Packages(view)) = &mut self.popup {
            view.chosen = Some(name.to_owned());
        }
    }

    #[cfg(test)]
    pub(super) fn answer_package_question_with_yes(&mut self) {
        if let Some(question) = self.packages.question.take() {
            self.answer_package_question(&question);
        }
    }

    fn package_from(form: &PackageForm) -> Manifest {
        let kinds = match (form.two_d, form.three_d) {
            (true, true) | (false, false) => Vec::new(),
            (true, false) => vec!["2d".to_owned()],
            (false, true) => vec!["3d".to_owned()],
        };
        Manifest {
            name: form.name.trim().to_owned(),
            version: form.version.trim().to_owned(),
            title: form.title.trim().to_owned(),
            description: form.description.trim().to_owned(),
            author: form.author.trim().to_owned(),
            main: form.main.clone(),
            kinds,
            ..Default::default()
        }
    }

    pub(super) fn draw_package_export(&mut self, ui: &mut Ui, mut form: PackageForm, w: f32, h: f32, interactive: bool) {
        let theme = self.config.theme.clone();
        let width = (w - 40.0).clamp(340.0, 760.0);
        let wide = width >= WIDE;
        let height = (h - 40.0).clamp(300.0, if wide { 470.0 } else { 620.0 });
        let panel = Rect::new((w - width) * 0.5, (h - height) * 0.5, width, height);
        ui.painter.fill_rect(Rect::new(0.0, 0.0, w, h), ui::SCRIM);
        ui.painter.fill_round_rect(panel, PANEL_RADIUS, theme.panel);
        ui.painter.stroke_round_rect(panel, PANEL_RADIUS, theme.border);
        ui.icon(panel.x + 22.0, panel.y + 20.0, icon::WORKSPACES, 17.0, theme.accent);
        ui.painter.text(panel.x + 36.0, panel.y + 12.0, "Export as package", 16.0, theme.text);
        let close = Rect::new(panel.right() - 32.0, panel.y + 8.0, 24.0, 24.0);
        let mut open = !(interactive && ui.icon_toggle(close, icon::CLOSE, false, theme.text_dim));

        // What it is.
        let left = Rect::new(panel.x + 16.0, panel.y + 44.0, if wide { 320.0 } else { width - 32.0 }, 0.0);
        let mut y = left.y;
        let label_width = 84.0;
        for (label, hint, value) in [
            ("Name", "space-kit", &mut form.name),
            ("Title", "Space Kit", &mut form.title),
            ("Version", "1.0.0", &mut form.version),
            ("Description", "What it is for", &mut form.description),
            ("Author", "Optional", &mut form.author),
        ] {
            ui.painter.text(left.x, y + 5.0, label, 13.0, theme.text_dim);
            let rect = Rect::new(left.x + label_width, y, left.w - label_width, 26.0);
            let id = format!("package_{label}");
            let edit = ui.text_field(&id, rect, value);
            if edit.changed && interactive {
                *value = edit.text;
                form.problem.clear();
            }
            if value.is_empty() && !ui.is_focused(&id) {
                ui.painter.text_clipped(rect.x + 8.0, rect.y + 5.0, hint, 13.0, theme.text_dim, rect.w - 16.0);
            }
            y += 32.0;
        }
        ui.painter.text(left.x, y + 5.0, "Main script", 13.0, theme.text_dim);
        let scripts: Vec<String> = std::iter::once(String::new())
            .chain(form.found.scripts().into_iter().map(str::to_owned))
            .collect();
        let choose = Rect::new(left.x + label_width, y, left.w - label_width, 26.0);
        let current = if form.main.is_empty() { "None" } else { &form.main };
        if ui.dropdown_button(choose, current) && interactive {
            let at = scripts.iter().position(|script| *script == form.main).unwrap_or(0);
            form.main = scripts[(at + 1) % scripts.len()].clone();
        }
        ui.tooltip(choose, "What packages.require gives to other scripts. Click for the next one.");
        y += 32.0;
        ui.painter.text(left.x, y + 5.0, "Works in", 13.0, theme.text_dim);
        for (index, (name, on)) in [("2D", &mut form.two_d), ("3D", &mut form.three_d)].into_iter().enumerate() {
            let mark = Rect::new(left.x + label_width + index as f32 * 64.0, y + 4.0, 18.0, 18.0);
            if let Some(new) = ui.checkbox(mark, *on).filter(|_| interactive) {
                *on = new;
            }
            ui.painter.text(mark.right() + 7.0, y + 5.0, name, 13.0, theme.text);
        }
        y += 34.0;

        // What is in it.
        let bottom = panel.bottom() - 52.0;
        let files = if wide {
            Rect::new(left.right() + 20.0, left.y, panel.right() - left.right() - 36.0, bottom - left.y)
        } else {
            Rect::new(left.x, y, left.w, (bottom - y).max(60.0))
        };
        ui.painter.text(files.x, files.y + 4.0, &plural(form.found.files.len(), "file"), 13.0, theme.text);
        let add = Rect::new(files.right() - 104.0, files.y, 104.0, 24.0);
        if ui.icon_button(add, icon::ADD, "Add files…")
            && interactive
            && let Some(picked) = rfd::FileDialog::new()
                .set_title("Files of this project")
                .set_directory(&self.project_root)
                .pick_files()
        {
            let before = form.chosen.clone();
            for path in picked {
                match path.strip_prefix(&self.project_root) {
                    Ok(path) => form.chosen.push(path.to_string_lossy().replace('\\', "/")),
                    Err(_) => form.problem = "Choose files that are in this project.".into(),
                }
            }
            if form.problem.is_empty() && !self.look_for_package_files(&mut form) {
                form.chosen = before;
            }
        }
        let warnings = form.found.warnings.join(" ");
        let warning_height = if warnings.is_empty() { 0.0 } else { 54.0 };
        let list = Rect::new(files.x, files.y + 32.0, files.w, files.h - 32.0 - warning_height);
        ui.painter.fill_round_rect(list, 4.0, theme.field);
        let packages: Vec<_> = form
            .found
            .dependencies
            .iter()
            .map(|(name, version)| (format!("{} {version}", packages::title_of(name)), "Needs the package".to_owned(), None))
            .collect();
        let rows: Vec<(String, String, Option<usize>)> = packages
            .into_iter()
            .chain(form.found.files.iter().map(|(path, reason)| {
                let chosen = form.chosen.iter().position(|chosen| chosen == path);
                let why = match reason {
                    Some(reason) => format!("used by {}", reason.rsplit('/').next().unwrap_or(reason)),
                    None => String::new(),
                };
                (form.found.place(path).to_owned(), why, chosen.filter(|_| form.chosen.len() > 1))
            }))
            .collect();
        let content = rows.len() as f32 * 22.0 + 8.0;
        if interactive && list.contains(ui.input.mouse_x, ui.input.mouse_y) && ui.input.scroll != 0.0 {
            form.scroll -= ui.input.scroll * 44.0;
            ui.wants_redraw = true;
        }
        form.scroll = form.scroll.clamp(0.0, (content - list.h).max(0.0));
        let clip = ui.painter.push_clip(list);
        let mut leave_out = None;
        for (index, (path, why, chosen)) in rows.iter().enumerate() {
            let row = Rect::new(list.x + 8.0, list.y + 4.0 + index as f32 * 22.0 - form.scroll, list.w - 20.0, 22.0);
            if row.bottom() < list.y || row.y > list.bottom() {
                continue;
            }
            let mut right = row.right();
            if let Some(chosen) = chosen {
                let rect = Rect::new(right - 18.0, row.y + 2.0, 18.0, 18.0);
                if ui.icon_toggle(rect, icon::CLOSE, false, theme.text_dim)
                    && interactive
                    && list.contains(ui.input.mouse_x, ui.input.mouse_y)
                {
                    leave_out = Some(*chosen);
                }
                ui.tooltip(rect, "Leave out");
                right = rect.x - 4.0;
            }
            let why_width = ui.painter.text_width(why, 11.0).min(row.w * 0.45);
            ui.painter.text_clipped(right - why_width, row.y + 5.0, why, 11.0, theme.text_dim, why_width + 1.0);
            ui.painter.text_clipped(row.x, row.y + 3.0, path, 13.0, theme.text, right - why_width - 8.0 - row.x);
        }
        ui.painter.set_clip_raw(clip);
        ui.scroll_thumb(list, content, form.scroll);
        if let Some(index) = leave_out {
            form.chosen.remove(index);
            self.look_for_package_files(&mut form);
        }
        if !warnings.is_empty() {
            let rect = Rect::new(files.x, list.bottom() + 6.0, files.w, 48.0);
            ui.painter.text_wrapped(rect, &warnings, 12.0, 15.0, theme.text);
            ui.tooltip(rect, &warnings);
        }

        // What to do with it.
        let line = Rect::new(panel.x + 16.0, panel.bottom() - 38.0, width - 32.0, 26.0);
        let save = Rect::new(line.right() - 112.0, line.y, 112.0, 26.0);
        let keep = Rect::new(save.x - 148.0, line.y, 142.0, 26.0);
        if !form.problem.is_empty() {
            let space = Rect::new(line.x, line.y - 4.0, keep.x - line.x - 10.0, 34.0);
            ui.painter.text_wrapped(space, &form.problem, 12.0, 15.0, theme.text);
            ui.tooltip(space, &form.problem);
        }
        let to_library = ui.button_colored(keep, "Add to my library", theme.accent, theme.text) && interactive;
        let to_file = ui.icon_button(save, icon::SAVE, "Save a file…") && interactive;
        if to_library || to_file {
            let manifest = Self::package_from(&form);
            let done = self.finish_package_export(&form, to_library);
            match done {
                Ok(Some(text)) => {
                    ui.clear_focus();
                    self.open_packages(usize::from(to_library));
                    if to_library && let Some(Popup::Packages(view)) = &mut self.popup {
                        view.chosen = Some(manifest.name.clone());
                    }
                    self.packages.status.clone_from(&text);
                    self.status = text;
                    return;
                }
                Ok(None) => {}
                Err(error) => form.problem = error,
            }
        }
        if interactive && ui.input.escape {
            open = false;
        }
        if open {
            self.popup = Some(Popup::PackageExport(form));
        } else {
            ui.clear_focus();
        }
    }
}

enum PartAction {
    /// A prefab, by its path in the project.
    Place(String),
    Run(Action),
}

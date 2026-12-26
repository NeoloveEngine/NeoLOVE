//! The Plugins window (installed plugins, and those others published), and
//! running the commands that plugins add to the Tools menu.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use serde_json::Value as Json;

use super::*;
use crate::plugins::commands::{self, Job, Outcome, Task};
use crate::plugins::packages::{self, Listing};
use crate::plugins::{self, Family, Plugin};
use crate::scene::Scene;

const ROW: f32 = 66.0;

/// What background work sends back.
enum Event {
    Found { query: String, result: Result<Vec<Listing>, String> },
    Newer { name: String, version: Option<String> },
    /// Something was installed, updated or removed. `key` is what was busy.
    Changed { key: String, result: Result<String, String> },
    Ran { title: String, result: Result<(Outcome, Option<Scene>), String> },
}

pub(super) struct PluginState {
    tx: Sender<Event>,
    rx: Receiver<Event>,
    /// Read when the window opens and when something changes.
    installed: Option<(Vec<Plugin>, Vec<String>)>,
    /// Newer versions, by the plugin's name.
    newer: HashMap<String, String>,
    looked_for_newer: Option<Instant>,
    query: Option<String>,
    found: Vec<Listing>,
    searching: bool,
    status: String,
    busy: HashSet<String>,
    /// Remove was clicked once for this plugin.
    removing: Option<String>,
    cancel: Arc<AtomicBool>,
    /// The scene a running command was given.
    before: Option<Vec<u8>>,
}

impl Default for PluginState {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            tx,
            rx,
            installed: None,
            newer: HashMap::new(),
            looked_for_newer: None,
            query: None,
            found: Vec::new(),
            searching: false,
            status: String::new(),
            busy: HashSet::new(),
            removing: None,
            cancel: Arc::default(),
            before: None,
        }
    }
}

/// An option of a command, while it is being edited.
#[derive(Clone, Debug)]
pub(super) struct OptionField {
    name: String,
    value: Json,
    text: String,
}

/// `spawn_count` or `spawnCount` as a label.
fn label(name: &str) -> String {
    humanize_identifier(name)
}

impl EditorApp {
    pub(super) fn open_plugins(&mut self) {
        self.plugins.installed = None;
        self.plugins.removing = None;
        self.popup = Some(Popup::Plugins { browse: false, query: String::new(), scroll: 0.0 });
    }

    /// The commands of all plugins, for the Tools menu.
    pub(super) fn plugin_menu_items(&self) -> Vec<MenuItem> {
        let (found, _) = plugins::find(&self.project_root);
        found
            .iter()
            .filter(|plugin| plugin.enabled())
            .flat_map(|plugin| {
                plugin.manifest.commands.iter().enumerate().map(|(index, command)| MenuItem {
                    action: Action::RunPluginCommand(plugin.manifest.name.clone(), index),
                    glyph: icon::BOLT,
                    label: command.title.clone(),
                    danger: false,
                })
            })
            .collect()
    }

    // ---- Commands ----------------------------------------------------------

    /// Asks for the command's options first, if it has any.
    pub(super) fn start_plugin_command(&mut self, name: &str, index: usize) {
        let (found, _) = plugins::find(&self.project_root);
        let Some(command) = found
            .into_iter()
            .find(|plugin| plugin.manifest.name == name)
            .and_then(|plugin| plugin.manifest.commands.into_iter().nth(index))
        else {
            self.status = format!("The plugin {name} no longer has this command");
            return;
        };
        if command.options.is_empty() {
            self.run_plugin_command(name, index, command.title, serde_json::Map::new());
            return;
        }
        let fields = command
            .options
            .into_iter()
            .map(|(name, value)| OptionField {
                name,
                text: value.as_str().map_or_else(|| value.to_string(), str::to_owned),
                value,
            })
            .collect();
        self.popup = Some(Popup::PluginOptions {
            plugin: name.to_owned(),
            command: index,
            title: command.title,
            description: command.description,
            fields,
            problem: String::new(),
        });
    }

    fn run_plugin_command(
        &mut self,
        plugin: &str,
        command: usize,
        title: String,
        options: serde_json::Map<String, Json>,
    ) {
        let before = match self.scene.to_bytes() {
            Ok(before) => before,
            Err(error) => {
                self.status = error;
                return;
            }
        };
        let job = Job {
            root: self.project_root.clone(),
            plugin: plugin.to_owned(),
            task: Task::Command { command, options, selection: self.selection_ids_ordered() },
        };
        self.plugins.before = Some(before);
        self.plugins.cancel = Arc::default();
        let (tx, scene, cancel) =
            (self.plugins.tx.clone(), self.scene.clone(), self.plugins.cancel.clone());
        // Nothing else can be edited meanwhile.
        self.popup = Some(Popup::PluginRunning { title: title.clone() });
        std::thread::spawn(move || {
            let result = commands::run(&job, &scene, &cancel);
            let _ = tx.send(Event::Ran { title, result });
        });
    }

    #[cfg(test)]
    pub(super) fn plugins_began(&mut self, before: Vec<u8>) {
        self.plugins.before = Some(before);
    }

    pub(super) fn plugin_command_ended(
        &mut self,
        title: &str,
        result: Result<(Outcome, Option<Scene>), String>,
    ) {
        if matches!(self.popup, Some(Popup::PluginRunning { .. })) {
            self.popup = None;
        }
        let before = self.plugins.before.take();
        let (outcome, scene) = match result {
            Ok(result) => result,
            Err(_) if self.plugins.cancel.load(Ordering::Relaxed) => {
                self.status = format!("Stopped \"{title}\"; the scene is as it was");
                return;
            }
            Err(error) => {
                self.popup = Some(Popup::Error { message: format!("{title}: {error}"), copied: false });
                return;
            }
        };
        if let Some(error) = outcome.error {
            let message = format!("{title}: {error}\n{}", outcome.output);
            self.popup = Some(Popup::Error { message, copied: false });
            return;
        }
        if let Some(scene) = scene {
            // Another program can save the scene while the command runs.
            if self.scene.to_bytes().ok() != before {
                self.status = format!("\"{title}\" changed nothing, because the scene changed while it ran");
                return;
            }
            self.scene = scene;
            self.selected_ids.retain(|id| self.scene.entity(*id).is_some());
            self.selected = self.selected.filter(|id| self.scene.entity(*id).is_some());
            self.mark_dirty();
        }
        if let Some(ids) = outcome.selection {
            self.clear_selection();
            for id in ids.into_iter().filter(|id| self.scene.entity(*id).is_some()).collect::<Vec<_>>() {
                self.add_to_selection(id);
            }
        }
        self.status = outcome
            .message
            .or_else(|| outcome.output.lines().rfind(|line| !line.trim().is_empty()).map(str::to_owned))
            .unwrap_or_else(|| format!("Done: {title}"));
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_plugin_options(
        &mut self,
        ui: &mut Ui,
        plugin: String,
        command: usize,
        title: String,
        description: String,
        mut fields: Vec<OptionField>,
        mut problem: String,
        w: f32,
        h: f32,
        interactive: bool,
    ) {
        let theme = self.config.theme.clone();
        let width = 380.0;
        let about = if description.is_empty() { 0.0 } else { 40.0 };
        let height = (fields.len() as f32 * 34.0 + 118.0 + about).min(h - 20.0);
        let panel = Rect::new((w - width) * 0.5, (h - height) * 0.5, width, height);
        ui.painter.fill_rect(Rect::new(0.0, 0.0, w, h), ui::SCRIM);
        ui.painter.fill_round_rect(panel, PANEL_RADIUS, theme.panel);
        ui.painter.stroke_round_rect(panel, PANEL_RADIUS, theme.accent);
        let x = panel.x + 16.0;
        ui.painter.text_clipped(x, panel.y + 14.0, &title, 16.0, theme.text, width - 32.0);
        let mut y = panel.y + 42.0;
        if !description.is_empty() {
            let rect = Rect::new(x, y, width - 32.0, 34.0);
            ui.painter.text_wrapped(rect, &description, 13.0, 16.0, theme.text_dim);
            y += about;
        }
        for field in &mut fields {
            ui.painter.text_clipped(x, y + 5.0, &label(&field.name), 14.0, theme.text, 130.0);
            let rect = Rect::new(x + 140.0, y, width - 172.0, 26.0);
            if let Json::Bool(value) = &mut field.value {
                let mark = Rect::new(rect.x, rect.y + 4.0, 18.0, 18.0);
                if let Some(new) = ui.checkbox(mark, *value).filter(|_| interactive) {
                    *value = new;
                    field.text = new.to_string();
                }
            } else {
                let edit = ui.text_field(&format!("plugin_option_{}", field.name), rect, &field.text);
                if edit.changed {
                    field.text = edit.text;
                    problem.clear();
                }
            }
            y += 34.0;
        }
        if !problem.is_empty() {
            ui.painter.text_clipped(x, y + 2.0, &problem, 12.0, theme.text, width - 32.0);
        }
        let run = Rect::new(panel.right() - 200.0, panel.bottom() - 36.0, 90.0, 24.0);
        let cancel = Rect::new(panel.right() - 104.0, panel.bottom() - 36.0, 90.0, 24.0);
        let start = interactive && (ui.button_colored(run, "Run", theme.button, theme.text) || ui.input.enter);
        if interactive && ui.button(cancel, "Cancel") {
            ui.clear_focus();
            return;
        }
        if start {
            let values = fields
                .iter()
                .map(|field| {
                    packages::option_value(&field.value, &field.text)
                        .map(|value| (field.name.clone(), value))
                        .map_err(|error| format!("{}: {error}", label(&field.name)))
                })
                .collect::<Result<serde_json::Map<_, _>, _>>();
            match values {
                Ok(options) => {
                    ui.clear_focus();
                    self.run_plugin_command(&plugin, command, title, options);
                    return;
                }
                Err(error) => problem = error,
            }
        }
        self.popup =
            Some(Popup::PluginOptions { plugin, command, title, description, fields, problem });
    }

    pub(super) fn draw_plugin_running(&mut self, ui: &mut Ui, title: String, w: f32, h: f32, interactive: bool) {
        let theme = self.config.theme.clone();
        let panel = Rect::new((w - 340.0) * 0.5, (h - 96.0) * 0.5, 340.0, 96.0);
        ui.painter.fill_rect(Rect::new(0.0, 0.0, w, h), ui::SCRIM);
        ui.painter.fill_round_rect(panel, PANEL_RADIUS, theme.panel);
        ui.painter.stroke_round_rect(panel, PANEL_RADIUS, theme.border);
        ui.painter.text_clipped(panel.x + 16.0, panel.y + 18.0, &format!("{title}…"), 15.0, theme.text, 308.0);
        let stop = Rect::new(panel.right() - 104.0, panel.bottom() - 36.0, 90.0, 24.0);
        if interactive && ui.button(stop, "Stop") {
            self.plugins.cancel.store(true, Ordering::Relaxed);
        }
        ui.wants_redraw = true;
        self.popup = Some(Popup::PluginRunning { title });
    }

    // ---- Background work -----------------------------------------------------

    /// Call once per frame.
    pub(super) fn poll_plugins(&mut self, ui: &mut Ui) {
        while let Ok(event) = self.plugins.rx.try_recv() {
            ui.wants_redraw = true;
            match event {
                Event::Found { query, result } if self.plugins.query.as_ref() == Some(&query) => {
                    self.plugins.searching = false;
                    match result {
                        Ok(found) => {
                            self.plugins.status = match found.len() {
                                0 => "No published plugin matches".into(),
                                1 => "1 plugin".into(),
                                count => format!("{count} plugins"),
                            };
                            self.plugins.found = found;
                        }
                        Err(error) => {
                            self.plugins.found.clear();
                            self.plugins.status = error;
                        }
                    }
                }
                Event::Found { .. } => {}
                Event::Newer { name, version } => {
                    if let Some(version) = version {
                        self.plugins.newer.insert(name, version);
                    }
                }
                Event::Changed { key, result } => {
                    self.forget_plugin_windows();
                    self.plugins.busy.remove(&key);
                    self.plugins.installed = None;
                    self.refresh_project_browser();
                    let text = result.unwrap_or_else(|error| error);
                    self.plugins.status.clone_from(&text);
                    self.status = text;
                }
                Event::Ran { title, result } => self.plugin_command_ended(&title, result),
            }
        }
        if self.plugins.searching || !self.plugins.busy.is_empty() {
            ui.wants_redraw = true;
        }
    }

    fn search_plugins(&mut self, query: &str) {
        self.plugins.query = Some(query.to_owned());
        self.plugins.searching = true;
        self.plugins.status = "Searching GitHub…".into();
        let (tx, query) = (self.plugins.tx.clone(), query.to_owned());
        std::thread::spawn(move || {
            let result = packages::search(Family::Plugin, &query);
            let _ = tx.send(Event::Found { query, result });
        });
    }

    fn look_for_newer_plugins(&mut self, installed: &[Plugin]) {
        self.plugins.looked_for_newer = Some(Instant::now());
        let (tx, installed, root) = (self.plugins.tx.clone(), installed.to_vec(), self.project_root.clone());
        std::thread::spawn(move || {
            for plugin in installed {
                let version = packages::newer(&root, &plugin).ok().flatten().map(|newer| newer.version().to_owned());
                let _ = tx.send(Event::Newer { name: plugin.manifest.name, version });
            }
        });
    }

    /// Does `work` in the background, while `key` counts as busy.
    fn change_plugins(
        &mut self,
        key: &str,
        work: impl FnOnce(&Path) -> Result<String, String> + Send + 'static,
    ) {
        if !self.plugins.busy.insert(key.to_owned()) {
            return;
        }
        let (tx, root, key) = (self.plugins.tx.clone(), self.project_root.clone(), key.to_owned());
        std::thread::spawn(move || {
            let result = work(&root);
            let _ = tx.send(Event::Changed { key, result });
        });
    }

    fn install_plugin(&mut self, repository: &str) {
        let what = repository.to_owned();
        self.change_plugins(repository, move |root| {
            let installed = packages::add(root, Family::Plugin, &what, false)?;
            let names: Vec<_> = installed
                .iter()
                .map(|plugin| format!("{} {}", plugin.title(), plugin.version))
                .collect();
            Ok(format!("Installed {}", names.join(", ")))
        });
    }

    pub(super) fn create_plugin(&mut self, name: &str) {
        self.status = match plugins::packages::create(&self.project_root, Family::Plugin, name.trim(), self.language) {
            Ok(_) => {
                self.refresh_project_browser();
                format!("Created plugins/{0}; describe it in plugins/{0}/plugin.json", name.trim())
            }
            Err(error) => error,
        };
        self.open_plugins();
    }

    // ---- The window ------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_plugins(
        &mut self,
        ui: &mut Ui,
        mut browse: bool,
        mut query: String,
        mut scroll: f32,
        w: f32,
        h: f32,
        interactive: bool,
    ) {
        let theme = self.config.theme.clone();
        let width = (w - 40.0).clamp(360.0, 720.0);
        let height = (h - 60.0).clamp(280.0, 540.0);
        let panel = Rect::new((w - width) * 0.5, (h - height) * 0.5, width, height);
        let (x, y) = (panel.x, panel.y);
        ui.painter.fill_rect(Rect::new(0.0, 0.0, w, h), ui::SCRIM);
        ui.painter.fill_round_rect(panel, PANEL_RADIUS, theme.panel);
        ui.painter.stroke_round_rect(panel, PANEL_RADIUS, theme.border);
        ui.icon(x + 20.0, y + 20.0, icon::EXTENSION, 17.0, theme.accent);
        ui.painter.text(x + 34.0, y + 12.0, "Plugins", 16.0, theme.text);
        let close = Rect::new(panel.right() - 32.0, y + 7.0, 24.0, 24.0);
        let mut open = !(interactive && ui.icon_toggle(close, icon::CLOSE, false, theme.text_dim));

        if Self::draw_add_on_switch(ui, panel, false, interactive) {
            self.open_packages(0);
            return;
        }

        for (index, name) in ["In this project", "Get more"].into_iter().enumerate() {
            let tab = Rect::new(x + 12.0 + index as f32 * 126.0, y + 40.0, 122.0, 26.0);
            if interactive && ui.list_row(tab, name, browse == (index == 1), 0.0) && browse != (index == 1) {
                browse = index == 1;
                scroll = 0.0;
                self.plugins.status.clear();
                self.plugins.query = None;
            }
        }
        let side = Rect::new(x + 270.0, y + 40.0, width - 282.0, 26.0);
        if browse {
            let edit = ui.text_field("plugin_search", side, &query);
            if edit.changed {
                query = edit.text;
            }
            let focused = ui.is_focused("plugin_search");
            if query.is_empty() && !focused {
                let hint = "Search, or paste a GitHub repository";
                ui.painter.text_clipped(side.x + 8.0, side.y + 5.0, hint, 13.0, theme.text_dim, side.w - 16.0);
            }
            if self.plugins.query.is_none()
                || (focused && ui.input.enter && self.plugins.query.as_deref() != Some(query.trim()))
            {
                scroll = 0.0;
                self.search_plugins(query.trim());
            }
        } else {
            let file = Rect::new(side.right() - 268.0, side.y, 136.0, 26.0);
            if interactive
                && ui.icon_button(file, icon::FOLDER_OPEN, "Install a file…")
                && let Some(path) = rfd::FileDialog::new()
                    .set_title("Choose a plugin package")
                    .add_filter("NeoLOVE plugin", &[Family::Plugin.extension()])
                    .pick_file()
            {
                self.install_plugin(&path.to_string_lossy());
            }
            ui.tooltip(file, Family::Plugin.warning());
            let new = Rect::new(side.right() - 126.0, side.y, 126.0, 26.0);
            if interactive && ui.icon_button(new, icon::ADD, "New plugin") {
                self.open_prompt("Name of the plugin, such as screen-shake", Pending::CreatePlugin, "");
                return;
            }
        }

        if self.plugins.installed.is_none() {
            self.plugins.installed = Some(plugins::find(&self.project_root));
        }
        let (installed, problems) = self.plugins.installed.clone().unwrap_or_default();
        let looked = self.plugins.looked_for_newer;
        // GitHub answers 60 questions an hour.
        if !cfg!(test)
            && !browse
            && looked.is_none_or(|looked| looked.elapsed() > Duration::from_secs(1800)) {
            self.look_for_newer_plugins(&installed);
        }

        let list = Rect::new(x + 12.0, y + 76.0, width - 24.0, height - 112.0);
        // Something that looks like a repository can be installed directly.
        let direct = query.trim().trim_start_matches("https://github.com/").trim_end_matches('/').to_owned();
        let mut found = Vec::new();
        if browse {
            if packages::valid_repository(&direct)
                && !self.plugins.found.iter().any(|listing| listing.repository.eq_ignore_ascii_case(&direct))
            {
                found.push(Listing {
                    repository: direct,
                    description: "Install from this repository.".into(),
                    stars: 0,
                    updated: String::new(),
                });
            }
            found.extend(self.plugins.found.iter().cloned());
        }
        let count = if browse { found.len() } else { installed.len() };
        let content = count as f32 * (ROW + 6.0);
        let most = (content - list.h).max(0.0);
        if interactive && list.contains(ui.input.mouse_x, ui.input.mouse_y) && ui.input.scroll != 0.0 {
            scroll -= ui.input.scroll * 48.0;
            ui.wants_redraw = true;
        }
        scroll = scroll.clamp(0.0, most);

        let clip = ui.painter.push_clip(list);
        for index in 0..count {
            let row = Rect::new(list.x, list.y + index as f32 * (ROW + 6.0) - scroll, list.w, ROW);
            if row.bottom() < list.y || row.y > list.bottom() {
                continue;
            }
            // A button that is cut off at the edge of the list can't be clicked.
            let usable = interactive && row.y >= list.y - 14.0 && row.bottom() <= list.bottom() + 14.0;
            ui.painter.fill_round_rect(row, 6.0, theme.header);
            if browse {
                self.draw_published_plugin(ui, row, &found[index], &installed, usable);
            } else {
                self.draw_installed_plugin(ui, row, &installed[index], usable);
            }
        }
        ui.painter.set_clip_raw(clip);
        ui.scroll_thumb(list, content, scroll);

        if count == 0 {
            let text = if browse {
                self.plugins.status.clone()
            } else {
                "No plugins yet. Look for some under Get more, or write your own.".into()
            };
            let rect = Rect::new(list.x + 8.0, list.y + 10.0, list.w - 16.0, 60.0);
            ui.painter.text_wrapped(rect, &text, 14.0, 18.0, theme.text_dim);
        }
        let footer = if browse {
            Family::Plugin.warning().to_owned()
        } else if let Some(problem) = problems.first() {
            problem.clone()
        } else if !self.plugins.status.is_empty() {
            self.plugins.status.clone()
        } else {
            "Commands of plugins are in the Tools menu, and their components under Add Component.".into()
        };
        ui.painter.text_clipped(x + 14.0, panel.bottom() - 26.0, &footer, 12.0, theme.text_dim, width - 28.0);

        if interactive && ui.input.mouse_pressed && !panel.contains(ui.input.mouse_x, ui.input.mouse_y) {
            open = false;
        }
        if open {
            self.popup = Some(Popup::Plugins { browse, query, scroll });
        } else {
            ui.clear_focus();
        }
    }

    fn draw_plugin_text(&self, ui: &mut Ui, row: Rect, title: &str, details: &str, about: &str, right: f32) {
        let theme = &self.config.theme;
        let width = (right - row.x - 24.0).max(40.0);
        let title_width = ui.painter.text_width(title, 15.0).min(width);
        ui.painter.text_clipped(row.x + 12.0, row.y + 8.0, title, 15.0, theme.text, width);
        ui.painter.text_clipped(
            row.x + 22.0 + title_width,
            row.y + 10.0,
            details,
            12.0,
            theme.text_dim,
            (width - title_width - 10.0).max(0.0),
        );
        let rect = Rect::new(row.x + 12.0, row.y + 29.0, width, 32.0);
        ui.painter.text_wrapped(rect, about, 13.0, 15.0, theme.text_dim);
    }

    fn draw_installed_plugin(&mut self, ui: &mut Ui, row: Rect, plugin: &Plugin, usable: bool) {
        let manifest = &plugin.manifest;
        let name = &manifest.name;
        let button_y = row.y + (ROW - 26.0) * 0.5;
        let mut right = row.right() - 12.0;
        if let Some(record) = &plugin.record {
            let busy = self.plugins.busy.contains(name);
            let sure = self.plugins.removing.as_ref() == Some(name);
            right -= 82.0;
            let remove = Rect::new(right, button_y, 82.0, 26.0);
            if ui.button(remove, if sure { "Sure?" } else { "Remove" }) && usable && !busy {
                if sure {
                    self.plugins.removing = None;
                    let name = name.clone();
                    self.change_plugins(&name.clone(), move |root| {
                        packages::remove(root, Family::Plugin, &name, false).map(|_| format!("Removed {name}"))
                    });
                } else {
                    self.plugins.removing = Some(name.clone());
                }
            }
            if let Some(version) = self.plugins.newer.get(name).filter(|new| {
                plugins::parse_version(new) > plugins::parse_version(&manifest.version)
            }) {
                right -= 124.0;
                let text = if busy { "Updating…".into() } else { format!("Update to {version}") };
                if ui.button(Rect::new(right, button_y, 118.0, 26.0), &text) && usable && !busy {
                    let plugin = plugin.clone();
                    self.change_plugins(name, move |root| {
                        let title = plugin.manifest.title();
                        Ok(match packages::update(root, &plugin, false)? {
                            Some(new) => format!("Updated {title} to {}", new.version),
                            None => format!("{title} is up to date"),
                        })
                    });
                }
            }
            right -= 28.0;
            let mark = Rect::new(right, button_y + 4.0, 18.0, 18.0);
            if let Some(on) = ui.checkbox(mark, !record.disabled).filter(|_| usable) {
                if let Err(error) = packages::set_enabled(&self.project_root, name, on) {
                    self.plugins.status = error;
                }
                self.plugins.installed = None;
                self.refresh_project_browser();
            }
            ui.tooltip(mark, if record.disabled { "Switched off" } else { "Switched on" });
        }
        let source = plugin.record.as_ref().map_or("written in this project", |record| &record.source);
        let details = format!("{} · {source}", manifest.version);
        self.draw_plugin_text(ui, row, manifest.title(), &details, &manifest.description, right);
    }

    fn draw_published_plugin(
        &mut self,
        ui: &mut Ui,
        row: Rect,
        listing: &Listing,
        installed: &[Plugin],
        usable: bool,
    ) {
        let button_y = row.y + (ROW - 26.0) * 0.5;
        let install = Rect::new(row.right() - 104.0, button_y, 92.0, 26.0);
        let has = installed.iter().any(|plugin| {
            plugin
                .record
                .as_ref()
                .is_some_and(|record| record.source.eq_ignore_ascii_case(&listing.repository))
        });
        let text = if self.plugins.busy.contains(&listing.repository) {
            "Installing…"
        } else if has {
            "Installed"
        } else {
            "Install"
        };
        if ui.button(install, text) && usable && text == "Install" {
            self.install_plugin(&listing.repository);
        }
        let page = Rect::new(install.x - 32.0, button_y, 26.0, 26.0);
        if ui.icon_toggle(page, icon::OPEN_IN_NEW, false, self.config.theme.text_dim) && usable {
            crate::editor::docs::open_url(&format!("https://github.com/{}", listing.repository));
        }
        ui.tooltip(page, "Open its page on GitHub");
        let (owner, name) = listing.repository.split_once('/').unwrap_or_default();
        let details = if listing.updated.is_empty() {
            format!("by {owner}")
        } else {
            format!("by {owner} · {} stars · {}", listing.stars, listing.updated)
        };
        self.draw_plugin_text(ui, row, name, &details, &listing.description, page.x);
    }
}

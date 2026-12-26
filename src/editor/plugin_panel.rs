//! The windows of plugins: opening them, their processes, and showing what their
//! scripts draw. See [`crate::plugins::windows`] for how a script says that.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, OnceLock};

use serde_json::Value as Json;

use super::*;
use crate::plugins::windows::{
    self as remote, Connection, FieldOptions, GridOptions, GroupOptions, Item, Look, Node, TextSize, ToEditor,
    ToPlugin,
};
use crate::plugins;
use crate::scene::Scene;

#[path = "plugin_panel_draw.rs"]
mod draw;

/// Pictures that load at the same time. They come from other people's servers.
const PICTURES_AT_ONCE: usize = 4;
const PICTURE_SIZE: u32 = 256;
const PICTURES_KEPT: usize = 600;
/// A script that takes longer than this for one drawing is said to be slow.
const SLOW: Duration = Duration::from_secs(8);

/// Lets the editor's window know that a process said something.
static WAKE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

pub(crate) fn set_wake(wake: impl Fn() + Send + Sync + 'static) {
    let _ = WAKE.set(Box::new(wake));
}

fn wake() {
    if let Some(wake) = WAKE.get() {
        wake();
    }
}

enum Event {
    Picture { url: String, image: Option<image::RgbaImage> },
    SoundEnded { url: String, error: Option<String> },
}

/// A sound that plays, or is still being downloaded.
struct Playing {
    url: String,
    stop: Arc<AtomicBool>,
}

/// A window of a plugin that is switched on.
#[derive(Clone)]
pub(super) struct Known {
    pub(super) plugin: String,
    pub(super) index: usize,
    pub(super) window: plugins::Window,
}

impl Known {
    pub(super) fn glyph(&self) -> char {
        draw::glyph(&self.window.icon).unwrap_or(icon::EXTENSION)
    }
}

pub(super) struct PluginPanels {
    tx: Sender<Event>,
    rx: Receiver<Event>,
    known: Option<(Instant, Vec<Known>)>,
    last: u32,
    panels: Vec<Panel>,
    /// Counts changes of the scene.
    pub(super) scene_changes: u64,
    /// By their address; `None` while one loads, or if it can't be shown.
    pictures: HashMap<String, Option<Rc<image::RgbaImage>>>,
    /// Addresses to load, the most wanted ones last.
    wanted: Vec<String>,
    loading: usize,
    playing: Option<Playing>,
}

impl Default for PluginPanels {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            tx,
            rx,
            known: None,
            last: 0,
            panels: Vec::new(),
            scene_changes: 0,
            pictures: HashMap::new(),
            wanted: Vec::new(),
            loading: 0,
            playing: None,
        }
    }
}

impl Drop for PluginPanels {
    fn drop(&mut self) {
        self.stop_sound();
    }
}

/// One window, also while it is closed and its process still finishes something.
struct Panel {
    id: u32,
    plugin: String,
    index: usize,
    title: String,
    size: (f32, f32),
    open: bool,
    /// It was asked for again, and comes to the front.
    raise: bool,
    /// Its process may have been about to end.
    reopened: bool,
    connection: Option<Connection>,
    problem: Option<String>,
    nodes: Rc<Vec<Node>>,
    /// A first drawing came.
    shown: bool,
    place: String,
    /// The scene that the process was given.
    given: Option<Vec<u8>>,
    uses_scene: bool,
    /// The last look that was sent, its number, and since when an answer is due.
    look: Option<Look>,
    number: u64,
    seen: u64,
    asked: Option<Instant>,
    events: Vec<(String, Json)>,
    view: draw::View,
}

impl PluginPanels {
    fn stop_sound(&mut self) {
        if let Some(playing) = self.playing.take() {
            playing.stop.store(true, Ordering::Relaxed);
        }
    }

    /// Plays a sound, or stops it if it plays already.
    fn toggle_sound(&mut self, place: &str) {
        let same = self.playing.as_ref().is_some_and(|playing| playing.url == place);
        self.stop_sound();
        if same {
            return;
        }
        let stop = Arc::<AtomicBool>::default();
        self.playing = Some(Playing { url: place.to_owned(), stop: stop.clone() });
        let (tx, url) = (self.tx.clone(), place.to_owned());
        std::thread::spawn(move || {
            let error = play_sound(&url, &stop).err();
            let _ = tx.send(Event::SoundEnded { url, error });
        });
    }

    fn picture(&mut self, url: &str) -> Option<Rc<image::RgbaImage>> {
        if let Some(picture) = self.pictures.get(url) {
            return picture.clone();
        }
        if let Some(place) = self.wanted.iter().position(|wanted| wanted == url) {
            let url = self.wanted.remove(place);
            self.wanted.push(url);
        } else {
            self.wanted.push(url.to_owned());
        }
        None
    }

    fn load_pictures(&mut self) {
        if self.pictures.len() > PICTURES_KEPT {
            self.pictures.clear();
        }
        while self.loading < PICTURES_AT_ONCE
            && let Some(url) = self.wanted.pop()
        {
            self.pictures.insert(url.clone(), None);
            if cfg!(test) {
                continue;
            }
            self.loading += 1;
            let tx = self.tx.clone();
            std::thread::spawn(move || {
                let image = fetch_picture(&url);
                let _ = tx.send(Event::Picture { url, image });
                wake();
            });
        }
        // Those that scrolled away meanwhile are asked for again when they return.
        self.wanted.clear();
    }

    fn get(&mut self, id: u32) -> Option<&mut Panel> {
        self.panels.iter_mut().find(|panel| panel.id == id)
    }
}

/// Where the picture at `url` is kept, for all projects.
fn picture_cache_file(url: &str) -> PathBuf {
    let name = crate::plugins::packages::sha256(url.as_bytes());
    std::env::temp_dir().join("neolove-plugin-pictures").join(format!("{name}.png"))
}

fn fetch_picture(url: &str) -> Option<image::RgbaImage> {
    let cached = picture_cache_file(url);
    if let Ok(image) = image::open(&cached) {
        return Some(image.to_rgba8());
    }
    let (status, body) = crate::http::fetch(url, &[], &mut |size, _| size < 20 << 20).ok()?;
    let mut image = (status == 200).then(|| image::load_from_memory(&body).ok()).flatten()?;
    if image.width().max(image.height()) > PICTURE_SIZE {
        image = image.thumbnail(PICTURE_SIZE, PICTURE_SIZE);
    }
    let image = image.to_rgba8();
    if let Some(folder) = cached.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let _ = image.save(&cached);
    Some(image)
}

/// Plays an address or a file until it ends, or `stop` becomes true.
fn play_sound(place: &str, stop: &AtomicBool) -> Result<(), String> {
    let bytes = if place.starts_with("http://") || place.starts_with("https://") {
        let going = &mut |size, _: Option<u64>| size < 100 << 20 && !stop.load(Ordering::Relaxed);
        match crate::http::fetch(place, &[], going) {
            _ if stop.load(Ordering::Relaxed) => return Ok(()),
            Ok((200, bytes)) => bytes,
            Ok((status, _)) => return Err(format!("the site answered HTTP {status}")),
            Err(error) => return Err(error),
        }
    } else {
        std::fs::read(place).map_err(|error| error.to_string())?
    };
    let sound = rodio::Decoder::new(std::io::Cursor::new(bytes)).map_err(|error| error.to_string())?;
    if crate::audio_system::muted() {
        return Ok(());
    }
    let (_stream, output) = rodio::OutputStream::try_default().map_err(|error| error.to_string())?;
    let sink = rodio::Sink::try_new(&output).map_err(|error| error.to_string())?;
    sink.append(sound);
    while !sink.empty() && !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(30));
    }
    Ok(())
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}


impl EditorApp {
    // ---- Opening and closing ------------------------------------------------------

    /// The windows of all plugins that are switched on.
    pub(super) fn plugin_windows(&mut self) -> Vec<Known> {
        let fresh = |time: &Instant| time.elapsed() < Duration::from_secs(2);
        if !self.panels.known.as_ref().is_some_and(|(time, _)| fresh(time)) {
            let (found, _) = plugins::find(&self.project_root);
            let known = found
                .iter()
                .filter(|plugin| plugin.enabled())
                .flat_map(|plugin| {
                    plugin.manifest.windows.iter().enumerate().map(|(index, window)| Known {
                        plugin: plugin.manifest.name.clone(),
                        index,
                        window: window.clone(),
                    })
                })
                .collect();
            self.panels.known = Some((Instant::now(), known));
        }
        self.panels.known.as_ref().map(|(_, known)| known.clone()).unwrap_or_default()
    }

    pub(super) fn forget_plugin_windows(&mut self) {
        self.panels.known = None;
    }

    /// The windows that have a button at `place`.
    pub(super) fn plugin_windows_at(&mut self, place: &str) -> Vec<Known> {
        let mut windows = self.plugin_windows();
        windows.retain(|known| known.window.places.iter().any(|other| other == place));
        windows
    }

    pub(super) fn plugin_window_items(&mut self, windows: &[Known], place: &'static str) -> Vec<MenuItem> {
        windows
            .iter()
            .map(|known| MenuItem {
                action: Action::OpenPluginWindow(known.plugin.clone(), known.index, place),
                glyph: known.glyph(),
                label: known.window.title.clone(),
                danger: false,
            })
            .collect()
    }

    /// Opens a window, or brings it to the front.
    pub(super) fn open_plugin_window(&mut self, plugin: &str, index: usize, place: &str) {
        self.forget_plugin_windows();
        let known = self.plugin_windows();
        let Some(known) = known.into_iter().find(|known| known.plugin == plugin && known.index == index) else {
            self.status = format!("The plugin {plugin} no longer has this window");
            return;
        };
        let place = place.to_owned();
        if let Some(panel) =
            self.panels.panels.iter_mut().find(|panel| panel.plugin == plugin && panel.index == index)
        {
            panel.place = place;
            panel.raise = true;
            // It may have been closed while it still worked on something.
            if !panel.open {
                panel.open = true;
                panel.reopened = true;
                panel.look = None;
                if panel.problem.is_some() {
                    self.restart_panel(self.panel_id(plugin, index));
                }
            }
            return;
        }
        let window = known.window;
        self.panels.last += 1;
        let id = self.panels.last;
        self.panels.panels.push(Panel {
            id,
            plugin: plugin.to_owned(),
            index,
            title: window.title,
            size: (
                window.width.unwrap_or(460.0).clamp(200.0, 2400.0),
                window.height.unwrap_or(560.0).clamp(200.0, 1600.0),
            ),
            open: true,
            raise: false,
            reopened: false,
            connection: None,
            problem: None,
            nodes: Rc::default(),
            shown: false,
            place,
            given: None,
            uses_scene: false,
            look: None,
            number: 0,
            seen: 0,
            asked: None,
            events: Vec::new(),
            view: draw::View::default(),
        });
        self.restart_panel(id);
    }

    fn panel_id(&self, plugin: &str, index: usize) -> u32 {
        let found = self.panels.panels.iter().find(|panel| panel.plugin == plugin && panel.index == index);
        found.map_or(0, |panel| panel.id)
    }

    /// Starts the process of a window, also after one that failed.
    fn restart_panel(&mut self, id: u32) {
        let root = self.project_root.clone();
        let Some(panel) = self.panels.get(id) else {
            return;
        };
        if let Some(mut old) = panel.connection.take() {
            old.kill();
        }
        panel.problem = None;
        panel.reopened = false;
        panel.look = None;
        panel.asked = None;
        panel.given = None;
        panel.uses_scene = false;
        panel.events.clear();
        // Tests say what the script would.
        if cfg!(test) {
            return;
        }
        match Connection::start(&root, &panel.plugin, panel.index, wake) {
            Ok(connection) => panel.connection = Some(connection),
            Err(error) => panel.problem = Some(error),
        }
    }

    /// The windows that are open.
    pub(crate) fn open_plugin_panels(&self) -> Vec<u32> {
        self.panels.panels.iter().filter(|panel| panel.open).map(|panel| panel.id).collect()
    }

    pub(crate) fn plugin_panel_title(&self, id: u32) -> Option<&str> {
        self.panels.panels.iter().find(|panel| panel.id == id).map(|panel| panel.title.as_str())
    }

    pub(super) fn plugin_panel_size(&self, id: u32) -> (f32, f32) {
        self.panels.panels.iter().find(|panel| panel.id == id).map_or((460.0, 560.0), |panel| panel.size)
    }

    pub(super) fn plugin_panel_resized(&mut self, id: u32, w: f32, h: f32) {
        if let Some(panel) = self.panels.get(id) {
            panel.size = (w, h);
        }
    }

    /// Whether the window should come to the front, once.
    pub(crate) fn take_plugin_panel_raise(&mut self, id: u32) -> bool {
        self.panels.get(id).is_some_and(|panel| std::mem::take(&mut panel.raise))
    }

    pub(super) fn close_plugin_panel(&mut self, id: u32) {
        if let Some(panel) = self.panels.get(id) {
            panel.open = false;
            panel.view.forget_input();
            // Its jobs, such as downloads, end in peace.
            if let Some(connection) = &panel.connection {
                connection.send(ToPlugin::Closed);
            }
        }
        self.panels.stop_sound();
    }

    // ---- Their processes ------------------------------------------------------------

    /// What `editor.use` would do with each kind of file now.
    fn uses(&self) -> HashMap<String, String> {
        ["x.neomaterial", "x.hdr", "x.glb", "x.png", "x.ogg", "x.ttf"]
            .into_iter()
            .filter_map(|example| {
                Some((remote::use_kind(example)?.to_owned(), self.asset_use(example)?.to_owned()))
            })
            .collect()
    }

    /// Call once per frame.
    pub(super) fn poll_panels(&mut self, ui: &mut Ui) {
        while let Ok(event) = self.panels.rx.try_recv() {
            ui.wants_redraw = true;
            match event {
                Event::Picture { url, image } => {
                    self.panels.loading = self.panels.loading.saturating_sub(1);
                    self.panels.pictures.insert(url, image.map(Rc::new));
                }
                Event::SoundEnded { url, error } => {
                    if self.panels.playing.as_ref().is_some_and(|playing| playing.url == url) {
                        self.panels.playing = None;
                    }
                    if let Some(error) = error {
                        self.status = format!("This sound can't be played: {error}");
                    }
                }
            }
        }
        self.panels.load_pictures();
        if self.panels.panels.is_empty() {
            return;
        }

        let ids: Vec<u32> = self.panels.panels.iter().map(|panel| panel.id).collect();
        for id in ids {
            let Some(connection) = self.panels.get(id).and_then(|panel| panel.connection.as_mut()) else {
                continue;
            };
            let (messages, alive) = connection.receive();
            if !messages.is_empty() {
                ui.wants_redraw = true;
                // Its last line is for the status bar.
                let printed = connection.printed();
                if let Some(line) = printed.lines().rfind(|line| !line.trim().is_empty()) {
                    self.status = line.to_owned();
                }
            }
            // Its files changed: a new process has taken the place of the one that ended.
            let new = messages.iter().any(|message| matches!(message, ToEditor::Reload));
            for message in messages {
                self.panel_message(id, message);
            }
            if !alive && !new {
                self.panel_ended(id);
            }
        }
        // One that was closed, and has done everything.
        self.panels.panels.retain(|panel| panel.open || panel.connection.is_some());

        let mut look = Look {
            selection: self.selection_ids_ordered(),
            three_d: self.scene.kind == SceneKind::ThreeD,
            uses: self.uses(),
            ..Look::default()
        };
        let changes = self.panels.scene_changes + self.undo_stack.len() as u64 + self.active_document as u64;
        for panel in self.panels.panels.iter_mut().filter(|panel| panel.open) {
            // Let sizes settle, so that a script isn't asked for every pixel.
            look.width = panel.size.0.round();
            look.height = panel.size.1.round();
            look.place.clone_from(&panel.place);
            look.scene = if panel.uses_scene { changes } else { 0 };
            let news = !panel.events.is_empty() || panel.look.as_ref() != Some(&look);
            ui.wants_redraw |= panel.asked.is_some();
            if !news || panel.asked.is_some() || panel.problem.is_some() {
                continue;
            }
            panel.number += 1;
            panel.look = Some(look.clone());
            panel.asked = Some(Instant::now());
            let events = std::mem::take(&mut panel.events);
            if let Some(connection) = &panel.connection {
                connection.send(ToPlugin::Draw { number: panel.number, look: look.clone(), events });
            }
        }
    }

    /// The process is gone.
    fn panel_ended(&mut self, id: u32) {
        let Some(panel) = self.panels.get(id) else {
            return;
        };
        let printed = panel.connection.as_mut().map(Connection::printed).unwrap_or_default();
        panel.connection = None;
        if panel.open && panel.problem.is_none() {
            // Closed and opened again, while the old process was ending.
            if panel.reopened {
                self.restart_panel(id);
                return;
            }
            let printed = printed.trim();
            panel.problem = Some(if printed.is_empty() {
                "The window's script stopped.".into()
            } else {
                printed.to_owned()
            });
        }
    }

    pub(super) fn panel_message(&mut self, id: u32, message: ToEditor) {
        let Some(panel) = self.panels.get(id) else {
            return;
        };
        match message {
            ToEditor::Hello(_) => {}
            ToEditor::View { number, nodes, title } => {
                panel.seen = number;
                if number == panel.number {
                    panel.asked = None;
                }
                panel.shown = true;
                panel.reopened = false;
                if let Some(title) = title {
                    panel.title = title;
                }
                panel.nodes = Rc::new(nodes);
                panel.view.answered(number);
                let playing = self.panels.playing.as_ref().map(|playing| playing.url.clone());
                if let Some(url) = playing
                    && !self.panels.panels.iter().any(|panel| panel.open && draw::plays(&panel.nodes, &url))
                {
                    self.panels.stop_sound();
                }
            }
            ToEditor::Failed(error) => {
                panel.problem = Some(error);
                panel.asked = None;
            }
            ToEditor::Reload => self.restart_panel(id),
            ToEditor::WantsScene => {
                panel.uses_scene = true;
                let scene = self.scene.to_bytes().unwrap_or_else(|error| {
                    self.status = error;
                    Vec::new()
                });
                if let Some(panel) = self.panels.get(id) {
                    if let Some(connection) = &panel.connection {
                        connection.send(ToPlugin::Scene(scene.clone()));
                    }
                    panel.given = Some(scene);
                }
            }
            ToEditor::Changed(scene) => {
                let (given, title) = (panel.given.take(), panel.title.clone());
                self.take_over_scene(&title, given, &scene);
            }
            ToEditor::Select(ids) => {
                self.clear_selection();
                for id in ids {
                    if self.scene.entity(id).is_some() {
                        self.add_to_selection(id);
                    }
                }
            }
            ToEditor::Files => {
                self.refresh_project_browser();
                self.studio.material_swatches.clear();
            }
            ToEditor::Do(action) => self.panel_action(id, action),
        }
    }

    /// The scene as a script changed it, as one step to undo.
    fn take_over_scene(&mut self, title: &str, given: Option<Vec<u8>>, scene: &[u8]) {
        let now = self.scene.to_bytes().ok();
        if now != given {
            self.status = format!("{title} changed nothing, because the scene changed meanwhile. Try again");
            return;
        }
        match Scene::from_bytes(scene) {
            Ok(scene) => {
                self.scene = scene;
                self.selected_ids.retain(|id| self.scene.entity(*id).is_some());
                self.selected = self.selected.filter(|id| self.scene.entity(*id).is_some());
                self.preview_runtime = None;
                self.mark_dirty();
            }
            Err(error) => self.status = format!("{title}: {error}"),
        }
    }

    fn panel_action(&mut self, id: u32, action: remote::Action) {
        match action {
            remote::Action::Use(path, entities) => self.use_file(&path, entities.as_deref()),
            remote::Action::Show(path) => {
                let full = self.project_root.join(&path);
                let folder = if full.is_dir() { full } else { full.parent().map(Path::to_path_buf).unwrap_or(full) };
                self.config.layout.set_shown(docking::Panel::Project, true);
                self.bin_search.clear();
                self.bin_search_open = false;
                self.navigate_bin(folder);
                self.status = format!("Showing {path}");
            }
            remote::Action::Open(address) => {
                crate::editor::docs::open_url(&address);
            }
            remote::Action::Message(message) => self.status = message,
            remote::Action::Plugins(query) => {
                self.open_plugins();
                self.popup = Some(Popup::Plugins { browse: true, query, scroll: 0.0 });
            }
            remote::Action::Close => self.close_plugin_panel(id),
        }
    }

    /// Puts a file to use, on these entities instead of the selection if the script
    /// says so.
    fn use_file(&mut self, path: &str, entities: Option<&[u64]>) {
        let Some(entities) = entities else {
            if self.asset_use(path).is_some() {
                self.use_asset(path);
            } else {
                self.status = format!("Nothing here can use {}", file_name(path));
            }
            return;
        };
        let (selected, ids) = (self.selected, self.selection_ids_ordered());
        self.clear_selection();
        for id in entities {
            if self.scene.entity(*id).is_some() {
                self.add_to_selection(*id);
            }
        }
        if self.asset_use(path).is_some() {
            self.use_asset(path);
        }
        self.clear_selection();
        for id in ids {
            self.add_to_selection(id);
        }
        self.selected = selected;
    }

    // ---- Using files -------------------------------------------------------------------

    /// What the button for a file says, if this scene has a use for it.
    pub(super) fn asset_use(&self, path: &str) -> Option<&'static str> {
        let file = Path::new(path);
        let three_d = self.scene.kind == SceneKind::ThreeD;
        if AssetKind::Material.accepts(file) {
            (three_d && !self.selected_renderers().is_empty()).then_some("Apply to selection")
        } else if path.to_ascii_lowercase().ends_with(".hdr") {
            three_d.then_some("Use as sky")
        } else if AssetKind::Mesh.accepts(file) {
            three_d.then_some("Add to scene")
        } else if AssetKind::Image.accepts(file) {
            if three_d {
                (!self.selected_renderers().is_empty()).then_some("Use as texture")
            } else {
                Some("Add to scene")
            }
        } else if AssetKind::Sound.accepts(file) {
            Some("Add to scene")
        } else if AssetKind::Font.accepts(file) {
            (!self.selected_texts().is_empty()).then_some("Use for selection")
        } else {
            None
        }
    }

    pub(super) fn use_asset(&mut self, path: &str) {
        let file = Path::new(path);
        let three_d = self.scene.kind == SceneKind::ThreeD;
        if AssetKind::Material.accepts(file) {
            let count = self.apply_material_to(&self.selected_renderers(), path);
            self.status = format!("Applied {} to {count} part(s)", file_name(path));
        } else if path.to_ascii_lowercase().ends_with(".hdr") {
            self.use_as_sky(&self.project_root.join(path));
        } else if AssetKind::Mesh.accepts(file) {
            let area = self.last_viewport;
            let position = viewport_drop_position_3d(
                self.viewport_camera_3d,
                area,
                area.x + area.w * 0.5,
                area.y + area.h * 0.5,
            );
            let path = self.project_root.join(path);
            self.add_mesh_entity_at(&path, position);
        } else if AssetKind::Image.accepts(file) && three_d {
            let mut count = 0;
            for id in self.selected_renderers() {
                for component in self.scene.entity_mut(id).into_iter().flat_map(|entity| &mut entity.components) {
                    if component.label() == "MeshRenderer3D" && component.set_core_text("texture", path) {
                        count += 1;
                    }
                }
            }
            self.preview_runtime = None;
            self.mark_dirty();
            self.status = format!("Put {} on {count} part(s)", file_name(path));
        } else if AssetKind::Image.accepts(file) {
            self.add_asset_entity(path, "Sprite2D", "image");
        } else if AssetKind::Sound.accepts(file) {
            self.add_asset_entity(path, if three_d { "AudioSource3D" } else { "SpatialSound2D" }, "sound");
        } else if AssetKind::Font.accepts(file) {
            let texts = self.selected_texts();
            for id in &texts {
                for component in self.scene.entity_mut(*id).into_iter().flat_map(|entity| &mut entity.components) {
                    component.set_core_text("font", path);
                }
            }
            self.preview_runtime = None;
            self.mark_dirty();
            self.status = format!("{} text(s) use {}", texts.len(), file_name(path));
        }
    }

    /// Entities in the selection that show text.
    fn selected_texts(&self) -> Vec<u64> {
        self.selection_ids_ordered()
            .into_iter()
            .filter(|id| {
                self.scene.entity(*id).is_some_and(|entity| {
                    entity.components.iter().any(|component| match component {
                        Component::Core { props, .. } => {
                            props.iter().any(|prop| matches!(prop.value, PropValue::Font(_)))
                        }
                        Component::Script { .. } => false,
                    })
                })
            })
            .collect()
    }

    /// An entity in the middle of the view with one component for the file.
    fn add_asset_entity(&mut self, path: &str, component: &str, property: &str) {
        let name = Path::new(path).file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let area = self.last_viewport;
        let (middle_x, middle_y) = (area.x + area.w * 0.5, area.y + area.h * 0.5);
        let id = if self.scene.kind == SceneKind::ThreeD {
            let position =
                viewport_drop_position_3d(self.viewport_camera_3d, area, middle_x, middle_y);
            let entity = self.scene.add_entity(name.clone(), position.x, position.y);
            let id = entity.id;
            if let Some(entity) = self.scene.entity_mut(id) {
                entity.position_z = position.z;
            }
            id
        } else {
            let zoom = self.cam_zoom.max(0.01);
            // A picture is as large as its pixels, if the view has room.
            let size = image::image_dimensions(self.project_root.join(path))
                .map_or((64.0, 64.0), |(w, h)| (w.max(1) as f32, h.max(1) as f32));
            let scale = (512.0 / size.0.max(size.1)).min(1.0);
            let (w, h) = ((size.0 * scale).round(), (size.1 * scale).round());
            let x = ((area.w * 0.5 - self.cam_x) / zoom - w * 0.5).round();
            let y = ((area.h * 0.5 - self.cam_y) / zoom - h * 0.5).round();
            let mut entity = self.scene.add_entity(name.clone(), x, y);
            entity.size_x = w;
            entity.size_y = h;
            let id = entity.id;
            self.scene.replace_entity(id, entity);
            id
        };
        let mut component = Component::core(component);
        component.set_core_text(property, path);
        if let Some(entity) = self.scene.entity_mut(id) {
            entity.components.push(component);
        }
        self.preview_runtime = None;
        self.select_only(id);
        self.mark_dirty();
        self.status = format!("Added {name} to the scene");
    }

    // ---- Showing them ------------------------------------------------------------------

    pub(crate) fn frame_plugin_panel(&mut self, ui: &mut Ui, id: u32) {
        // The editor's own window may be hidden.
        self.poll_panels(ui);
        ui.painter.clear(self.config.theme.panel);
        let Some(place) = self.panels.panels.iter().position(|panel| panel.id == id) else {
            return;
        };
        // While the window is drawn, the rest of the editor is there for it.
        let mut panel = self.panels.panels.swap_remove(place);
        let mut restart = false;
        if let Some(problem) = &panel.problem {
            restart = draw_problem(ui, "This window has a problem", problem, "Start again");
        } else if !panel.shown {
            draw::waiting(ui, "Starting…");
        } else {
            let nodes = panel.nodes.clone();
            panel.view.frame(self, ui, &nodes, panel.number, panel.seen);
            for (id, value) in std::mem::take(&mut panel.view.events) {
                // Of a text that is typed while the script is busy, the last one counts.
                panel.events.retain(|(other, old)| *other != id || old.is_boolean());
                panel.events.push((id, value));
            }
        }
        if panel.problem.is_none() && panel.asked.is_some_and(|asked| asked.elapsed() > SLOW) {
            restart |= draw_slow(ui);
        }
        self.panels.panels.push(panel);
        if restart {
            self.restart_panel(id);
        }
        if self.config.settings.show_tooltips {
            ui.draw_tooltip();
        }
    }
}

/// Says what went wrong. Returns whether the person clicked the button.
fn draw_problem(ui: &mut Ui, title: &str, problem: &str, button: &str) -> bool {
    let (w, h) = (ui.painter.width(), ui.painter.height());
    let theme = ui.theme.clone();
    ui.icon(26.0, 27.0, icon::ERROR, 20.0, theme.danger);
    ui.painter.text_clipped(44.0, 18.0, title, 16.0, theme.text, w - 60.0);
    let place = Rect::new(16.0, 48.0, w - 32.0, (h - 104.0).max(20.0));
    ui.painter.text_wrapped(place, problem, 13.0, 18.0, theme.text_dim);
    let width = (ui.painter.text_width(button, 14.0) + 48.0).max(110.0);
    let clicked = ui.icon_button(Rect::new(16.0, h - 42.0, width, 28.0), icon::REPLAY, button);
    let copy = Rect::new(24.0 + width, h - 42.0, 80.0, 28.0);
    if ui.quiet_icon_button(copy, icon::CONTENT_COPY, "Copy") {
        crate::editor::ui::write_clipboard(problem);
    }
    clicked
}

/// Over a window whose script does not answer.
fn draw_slow(ui: &mut Ui) -> bool {
    let (w, h) = (ui.painter.width(), ui.painter.height());
    let theme = ui.theme.clone();
    let bar = Rect::new(8.0, h - 44.0, w - 16.0, 36.0);
    ui.painter.fill_round_rect(bar, 6.0, theme.panel_alt);
    ui.painter.stroke_round_rect(bar, 6.0, theme.border);
    ui.painter.text_clipped(bar.x + 12.0, bar.y + 10.0, "The plugin is not answering", 14.0, theme.text, w - 140.0);
    ui.icon_button(Rect::new(bar.right() - 100.0, bar.y + 5.0, 94.0, 26.0), icon::REPLAY, "Restart")
}

#[cfg(test)]
#[path = "plugin_panel_tests.rs"]
mod tests;

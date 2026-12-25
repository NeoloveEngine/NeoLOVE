//! The window that gets assets from the online libraries of plugins: choose what
//! to look for and where, search, look at one, download it and use it.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use super::*;
use crate::plugins::commands::Progress;
use crate::plugins::libraries::{self, Asset, AssetType, Library, LicenseFilter, Terms};

/// Pictures that load at the same time. They come from other people's servers.
const PREVIEWS_AT_ONCE: usize = 3;
const PREVIEW_SIZE: u32 = 256;
const PREVIEWS_KEPT: usize = 400;
const TILE_W: f32 = 116.0;
const TILE_H: f32 = 124.0;
const GAP: f32 = 8.0;

enum Event {
    Found { search: Search, offset: usize, result: Result<Vec<Asset>, String> },
    Details { id: String, result: Result<Asset, String> },
    Preview { url: String, image: Option<image::RgbaImage> },
    Installed { opened: Opened, folder: String, result: Result<String, String>, targets: Vec<u64> },
    SoundEnded { url: String, error: Option<String> },
}

#[derive(Clone, Debug, PartialEq)]
struct Search {
    library: Library,
    kind: AssetType,
    license: LicenseFilter,
    query: String,
}

/// The asset that is shown in detail.
#[derive(Clone, Debug)]
struct Opened {
    library: Library,
    kind: AssetType,
    asset: Asset,
    choice: String,
    /// Its library is being asked for more.
    loading: bool,
    problem: Option<String>,
}

impl Opened {
    fn folder(&self) -> String {
        libraries::asset_folder(self.kind, &self.library.title, &self.asset.id)
    }
}

struct Download {
    name: String,
    progress: Arc<Mutex<Progress>>,
    cancel: Arc<AtomicBool>,
}

/// A sound that plays, or is still being downloaded.
struct Playing {
    url: String,
    stop: Arc<AtomicBool>,
}

pub(super) struct AssetBrowser {
    tx: Sender<Event>,
    rx: Receiver<Event>,
    /// Read when the window opens.
    libraries: Vec<Library>,
    kind: AssetType,
    /// The title of the library that was chosen last.
    site: String,
    license: LicenseFilter,
    choosing_license: bool,
    search: Option<Search>,
    assets: Vec<Asset>,
    /// How many the library gave, also those that the filter hides.
    given: usize,
    searching: bool,
    exhausted: bool,
    status: String,
    opened: Option<Opened>,
    pane_scroll: f32,
    pane_height: Cell<f32>,
    /// By their address; `None` while one loads, or if it can't be shown.
    previews: HashMap<String, Option<Rc<image::RgbaImage>>>,
    /// Addresses to load, the most wanted ones last.
    wanted: Vec<String>,
    loading: usize,
    /// By the folder that the asset gets.
    downloads: HashMap<String, Download>,
    playing: Option<Playing>,
    /// The files in the folder of the asset that is shown.
    files: Option<(String, Rc<Vec<String>>)>,
}

impl Default for AssetBrowser {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            tx,
            rx,
            libraries: Vec::new(),
            kind: AssetType::Sprite,
            site: String::new(),
            license: LicenseFilter::Any,
            choosing_license: false,
            search: None,
            assets: Vec::new(),
            given: 0,
            searching: false,
            exhausted: false,
            status: String::new(),
            opened: None,
            pane_scroll: 0.0,
            pane_height: Cell::new(0.0),
            previews: HashMap::new(),
            wanted: Vec::new(),
            loading: 0,
            downloads: HashMap::new(),
            playing: None,
            files: None,
        }
    }
}

impl Drop for AssetBrowser {
    fn drop(&mut self) {
        self.stop_sound();
        for download in self.downloads.values() {
            download.cancel.store(true, Ordering::Relaxed);
        }
    }
}

impl AssetBrowser {
    fn stop_sound(&mut self) {
        if let Some(playing) = self.playing.take() {
            playing.stop.store(true, Ordering::Relaxed);
        }
    }

    /// The kinds that some library has.
    fn kinds(&self) -> Vec<AssetType> {
        AssetType::ALL
            .into_iter()
            .filter(|kind| self.libraries.iter().any(|library| library.types.contains(kind)))
            .collect()
    }

    fn sites(&self) -> Vec<Library> {
        self.libraries.iter().filter(|library| library.types.contains(&self.kind)).cloned().collect()
    }

    fn preview(&mut self, url: &str) -> Option<Rc<image::RgbaImage>> {
        if url.is_empty() {
            return None;
        }
        if let Some(preview) = self.previews.get(url) {
            return preview.clone();
        }
        if let Some(place) = self.wanted.iter().position(|wanted| wanted == url) {
            let url = self.wanted.remove(place);
            self.wanted.push(url);
        } else {
            self.wanted.push(url.to_owned());
        }
        None
    }

    fn load_previews(&mut self) {
        while self.loading < PREVIEWS_AT_ONCE
            && let Some(url) = self.wanted.pop()
        {
            self.previews.insert(url.clone(), None);
            if cfg!(test) {
                continue;
            }
            self.loading += 1;
            let tx = self.tx.clone();
            std::thread::spawn(move || {
                let image = fetch_preview(&url);
                let _ = tx.send(Event::Preview { url, image });
            });
        }
    }
}

/// Where the picture at `url` is kept, for all projects.
fn preview_cache_file(url: &str) -> PathBuf {
    let name = crate::plugins::packages::sha256(url.as_bytes());
    std::env::temp_dir().join("neolove-asset-previews").join(format!("{name}.png"))
}

fn fetch_preview(url: &str) -> Option<image::RgbaImage> {
    let cached = preview_cache_file(url);
    if let Ok(image) = image::open(&cached) {
        return Some(image.to_rgba8());
    }
    let (status, body) = crate::http::fetch(url, &[], &mut |size, _| size < 20 << 20).ok()?;
    let mut image = (status == 200).then(|| image::load_from_memory(&body).ok()).flatten()?;
    if image.width().max(image.height()) > PREVIEW_SIZE {
        image = image.thumbnail(PREVIEW_SIZE, PREVIEW_SIZE);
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

fn glyph(kind: AssetType) -> char {
    match kind {
        AssetType::Material => icon::TEXTURE,
        AssetType::Texture => icon::GRID_ON,
        AssetType::Sprite => icon::IMAGE,
        AssetType::Model => icon::VIEW_IN_AR,
        AssetType::Hdri => icon::WB_SUNNY,
        AssetType::Sound => icon::VOLUME_UP,
        AssetType::Music => icon::AUDIOTRACK,
        AssetType::Font => icon::FONT_DOWNLOAD,
    }
}

/// Told apart by more than the color: the license is always written next to it.
fn terms_color(terms: Terms) -> Rgba {
    match terms {
        Terms::Free => [92, 200, 120, 255],
        Terms::Credit => [104, 172, 245, 255],
        Terms::ShareAlike => [240, 184, 72, 255],
        Terms::Restricted => [240, 98, 90, 255],
        Terms::Unknown => [165, 165, 172, 255],
    }
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_048_576.0)
}

/// `image` in the middle of `place`, as large as it can be.
fn fit(place: Rect, image: &image::RgbaImage) -> Rect {
    let (w, h) = (image.width().max(1) as f32, image.height().max(1) as f32);
    // Pixel art should not become a blur.
    let scale = (place.w / w).min(place.h / h).min(4.0);
    let (w, h) = (w * scale, h * scale);
    Rect::new(place.x + (place.w - w) * 0.5, place.y + (place.h - h) * 0.5, w, h)
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

impl EditorApp {
    /// Opens the window, on this type of asset or the one of last time.
    pub(super) fn open_assets(&mut self, kind: Option<AssetType>) {
        let browser = &mut self.assets;
        browser.libraries = libraries::libraries(&self.project_root);
        if let Some(kind) = kind
            && kind != browser.kind
        {
            browser.kind = kind;
            browser.opened = None;
        }
        browser.choosing_license = false;
        browser.files = None;
        let query = browser.search.as_ref().map_or_else(String::new, |search| search.query.clone());
        self.popup = Some(Popup::Assets { query, scroll: 0.0 });
    }

    /// Call once per frame.
    pub(super) fn poll_assets(&mut self, ui: &mut Ui) {
        while let Ok(event) = self.assets.rx.try_recv() {
            ui.wants_redraw = true;
            self.asset_event(event);
        }
        if !matches!(self.popup, Some(Popup::Assets { .. })) {
            self.assets.stop_sound();
        }
        let browser = &mut self.assets;
        browser.load_previews();
        if browser.searching
            || browser.loading > 0
            || !browser.downloads.is_empty()
            || browser.playing.is_some()
            || browser.opened.as_ref().is_some_and(|opened| opened.loading)
        {
            ui.wants_redraw = true;
        }
    }

    fn asset_event(&mut self, event: Event) {
        let browser = &mut self.assets;
        match event {
            Event::Found { search, offset, result } => {
                // Something else was looked for meanwhile.
                if browser.search.as_ref() != Some(&search) || browser.given != offset {
                    return;
                }
                browser.searching = false;
                let title = &search.library.title;
                match result {
                    Ok(found) => {
                        browser.exhausted = found.is_empty();
                        browser.given += found.len();
                        browser.assets.extend(
                            found.into_iter().filter(|asset| search.license.allows(&asset.license)),
                        );
                        browser.status = match browser.assets.len() {
                            0 if search.query.is_empty() => format!("{title} has nothing like this"),
                            0 => format!("Nothing in {title} matches \"{}\"", search.query),
                            1 => format!("1 from {title}"),
                            count => format!("{count} from {title}{}", if browser.exhausted { "" } else { ", scroll for more" }),
                        };
                    }
                    Err(error) => {
                        // Scrolling must not ask again and again.
                        browser.exhausted = true;
                        browser.status = format!("{title}: {error}");
                    }
                }
            }
            Event::Details { id, result } => {
                if let Some(opened) = browser.opened.as_mut().filter(|opened| opened.asset.id == id) {
                    opened.loading = false;
                    match result {
                        Ok(asset) => {
                            opened.choice = first_choice(&asset);
                            if let Some(known) = browser.assets.iter_mut().find(|known| known.id == id) {
                                *known = asset.clone();
                            }
                            opened.asset = asset;
                        }
                        Err(error) => opened.problem = Some(error),
                    }
                }
            }
            Event::Preview { url, image } => {
                browser.loading = browser.loading.saturating_sub(1);
                browser.previews.insert(url, image.map(Rc::new));
            }
            Event::SoundEnded { url, error } => {
                if browser.playing.as_ref().is_some_and(|playing| playing.url == url) {
                    browser.playing = None;
                }
                if let Some(error) = error {
                    browser.status = format!("This sound can't be played: {error}");
                }
            }
            Event::Installed { opened, folder, result, targets } => {
                let stopped = browser
                    .downloads
                    .remove(&folder)
                    .is_some_and(|download| download.cancel.load(Ordering::Relaxed));
                browser.files = None;
                let name = &opened.asset.name;
                let status = match result {
                    Ok(path) => {
                        self.refresh_project_browser();
                        self.studio.material_swatches.remove(&path);
                        match self.apply_material_to(&targets, &path) {
                            0 => format!("Added {name} to {folder}"),
                            1 => format!("Added {name} and applied it to 1 part"),
                            count => format!("Added {name} and applied it to {count} parts"),
                        }
                    }
                    Err(_) if stopped => format!("Stopped the download of {name}"),
                    Err(error) => {
                        if let Some(shown) = &mut self.assets.opened
                            && shown.folder() == folder
                        {
                            shown.problem = Some(error.clone());
                        }
                        format!("{name}: {error}")
                    }
                };
                self.assets.status.clone_from(&status);
                self.status = status;
            }
        }
    }

    fn search_assets(&mut self, search: Search, offset: usize) {
        let browser = &mut self.assets;
        if offset == 0 {
            browser.assets.clear();
            browser.given = 0;
            browser.exhausted = false;
            browser.wanted.clear();
            if browser.previews.len() > PREVIEWS_KEPT {
                browser.previews.clear();
            }
        }
        browser.searching = true;
        browser.status = format!("Searching {}…", search.library.title);
        browser.search = Some(search.clone());
        if cfg!(test) {
            return;
        }
        let (tx, root) = (browser.tx.clone(), self.project_root.clone());
        std::thread::spawn(move || {
            let Search { library, kind, license, query } = &search;
            let result = libraries::search(&root, library, *kind, *license, query, offset);
            let _ = tx.send(Event::Found { search, offset, result });
        });
    }

    fn open_asset(&mut self, index: usize) {
        let browser = &mut self.assets;
        browser.stop_sound();
        let (Some(search), Some(asset)) = (&browser.search, browser.assets.get(index)) else {
            return;
        };
        let opened = Opened {
            library: search.library.clone(),
            kind: search.kind,
            choice: first_choice(asset),
            loading: asset.more,
            problem: None,
            asset: asset.clone(),
        };
        browser.pane_scroll = 0.0;
        browser.opened = Some(opened);
        self.ask_for_details();
    }

    fn ask_for_details(&mut self) {
        let Some(opened) = self.assets.opened.as_mut().filter(|opened| opened.asset.more) else {
            return;
        };
        opened.loading = true;
        opened.problem = None;
        if cfg!(test) {
            return;
        }
        let (library, asset) = (opened.library.clone(), opened.asset.clone());
        let (tx, root) = (self.assets.tx.clone(), self.project_root.clone());
        std::thread::spawn(move || {
            let result = libraries::details(&root, &library, &asset);
            let _ = tx.send(Event::Details { id: asset.id, result });
        });
    }

    fn download_asset(&mut self, opened: &Opened) {
        let folder = opened.folder();
        if self.assets.downloads.contains_key(&folder) {
            return;
        }
        if let Some(shown) = &mut self.assets.opened {
            shown.problem = None;
        }
        let targets = match opened.kind {
            AssetType::Material => self.selected_renderers(),
            _ => Vec::new(),
        };
        let (progress, cancel) = (Arc::<Mutex<Progress>>::default(), Arc::<AtomicBool>::default());
        self.assets.downloads.insert(
            folder.clone(),
            Download {
                name: opened.asset.name.clone(),
                progress: progress.clone(),
                cancel: cancel.clone(),
            },
        );
        self.assets.status = format!("Downloading {}…", opened.asset.name);
        if cfg!(test) {
            return;
        }
        let (tx, root, opened) = (self.assets.tx.clone(), self.project_root.clone(), opened.clone());
        std::thread::spawn(move || {
            let watch = |now| {
                if let Ok(mut progress) = progress.lock() {
                    *progress = now;
                }
            };
            let Opened { library, kind, asset, choice, .. } = &opened;
            let result = libraries::install(&root, library, *kind, asset, choice, &cancel, &watch);
            let _ = tx.send(Event::Installed { opened, folder, result, targets });
        });
    }

    /// Plays a sound, or stops it if it plays already.
    fn toggle_sound(&mut self, place: &str) {
        let same = self.assets.playing.as_ref().is_some_and(|playing| playing.url == place);
        self.assets.stop_sound();
        if same {
            return;
        }
        let stop = Arc::<AtomicBool>::default();
        self.assets.playing = Some(Playing { url: place.to_owned(), stop: stop.clone() });
        let (tx, url) = (self.assets.tx.clone(), place.to_owned());
        std::thread::spawn(move || {
            let error = play_sound(&url, &stop).err();
            let _ = tx.send(Event::SoundEnded { url, error });
        });
    }

    // ---- Using what was downloaded ---------------------------------------------

    /// What the button for a file says, if this scene has a use for it.
    fn asset_use(&self, path: &str) -> Option<&'static str> {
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

    fn use_asset(&mut self, path: &str) {
        let file = Path::new(path);
        let three_d = self.scene.kind == SceneKind::ThreeD;
        if AssetKind::Material.accepts(file) {
            let count = self.apply_material_to(&self.selected_renderers(), path);
            self.status = format!("Applied {} to {count} part(s)", file_name(path));
        } else if path.to_ascii_lowercase().ends_with(".hdr") {
            self.use_as_sky(path);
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
        self.assets.status.clone_from(&self.status);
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

    /// Shows a `.hdr` all around the scene, with the environment that is there.
    pub(super) fn use_as_sky(&mut self, path: &str) {
        let is_environment = |component: &Component| {
            matches!(component, Component::Core { name, .. } if matches!(name.as_str(), "Environment3D" | "Skybox3D"))
        };
        let found = self
            .scene
            .entities
            .iter()
            .find(|entity| entity.components.iter().any(is_environment))
            .map(|entity| entity.id);
        let id = found.unwrap_or_else(|| {
            self.add_environment_3d();
            self.selected.unwrap_or_default()
        });
        for component in self.scene.entity_mut(id).into_iter().flat_map(|entity| &mut entity.components) {
            if is_environment(component) {
                component.set_core_text("mode", "equirectangular");
                component.set_core_text("texture", path);
                break;
            }
        }
        self.preview_runtime = None;
        self.select_only(id);
        self.mark_dirty();
        self.status = format!("{} is the sky now", file_name(path));
    }

    fn show_asset_folder(&mut self, folder: &str) {
        self.bin_search.clear();
        self.bin_search_open = false;
        self.navigate_bin(self.project_root.join(folder));
        self.status = format!("Showing {folder}");
    }

    // ---- The window ------------------------------------------------------------

    pub(super) fn draw_assets(
        &mut self,
        ui: &mut Ui,
        mut query: String,
        mut scroll: f32,
        w: f32,
        h: f32,
        interactive: bool,
    ) {
        let theme = self.config.theme.clone();
        let width = (w - 24.0).clamp(300.0, 1040.0);
        let height = (h - 32.0).clamp(240.0, 680.0);
        let panel = Rect::new(((w - width) * 0.5).round(), ((h - height) * 0.5).round(), width, height);
        ui.painter.fill_rect(Rect::new(0.0, 0.0, w, h), ui::SCRIM);
        ui.painter.fill_round_rect(panel, PANEL_RADIUS, theme.panel);
        ui.painter.stroke_round_rect(panel, PANEL_RADIUS, theme.border);
        ui.icon(panel.x + 20.0, panel.y + 20.0, icon::CLOUD_DOWNLOAD, 17.0, theme.accent);
        ui.painter.text(panel.x + 34.0, panel.y + 12.0, "Get assets", 16.0, theme.text);
        let close = Rect::new(panel.right() - 32.0, panel.y + 7.0, 24.0, 24.0);
        let mut open = !(interactive && ui.icon_toggle(close, icon::CLOSE, false, theme.text_dim));
        if interactive && ui.input.mouse_pressed && !panel.contains(ui.input.mouse_x, ui.input.mouse_y) {
            open = false;
        }

        if self.assets.libraries.is_empty() {
            open &= self.draw_no_libraries(ui, panel, interactive);
            if matches!(self.popup, Some(Popup::Plugins { .. })) {
                return;
            }
        } else {
            // A menu that is open covers the rest.
            let input = (self.assets.choosing_license && interactive).then(|| {
                let covered = ui.input.clone();
                ui.input.mouse_x = -1.0e6;
                ui.input.mouse_y = -1.0e6;
                ui.input.mouse_pressed = false;
                ui.input.scroll = 0.0;
                covered
            });
            let licenses = self.draw_asset_search(ui, panel, &mut query, &mut scroll, interactive);
            if let Some(input) = input {
                ui.input = input;
                self.draw_license_menu(ui, licenses);
            }
        }
        if open {
            self.popup = Some(Popup::Assets { query, scroll });
        } else {
            self.assets.stop_sound();
            self.assets.choosing_license = false;
            ui.clear_focus();
        }
    }

    /// Without a plugin there is nothing to search. Returns whether the window
    /// stays open.
    fn draw_no_libraries(&mut self, ui: &mut Ui, panel: Rect, interactive: bool) -> bool {
        let theme = self.config.theme.clone();
        let middle = panel.x + panel.w * 0.5;
        let y = panel.y + (panel.h * 0.5 - 90.0).max(50.0);
        ui.icon(middle, y, icon::EXTENSION, 38.0, theme.text_dim);
        let title = "No libraries yet";
        let title_w = ui.painter.text_width(title, 17.0);
        ui.painter.text(middle - title_w * 0.5, y + 30.0, title, 17.0, theme.text);
        let width = (panel.w - 40.0).min(420.0);
        let about = "Plugins add online libraries of art, sounds, models and more. Install one, such as Free Assets, and come back.";
        ui.painter.text_wrapped(
            Rect::new(middle - width * 0.5, y + 58.0, width, 54.0),
            about,
            14.0,
            18.0,
            theme.text_dim,
        );
        let look = Rect::new(middle - 176.0, y + 120.0, 168.0, 28.0);
        let file = Rect::new(middle + 8.0, y + 120.0, 168.0, 28.0);
        let looked = interactive && ui.icon_button(look, icon::SEARCH, "Look for plugins");
        let from_file = interactive && ui.icon_button(file, icon::FOLDER_OPEN, "Install a file…");
        if looked || from_file {
            self.open_plugins();
            if looked {
                self.popup =
                    Some(Popup::Plugins { browse: true, query: "assets".into(), scroll: 0.0 });
            }
        }
        true
    }

    /// Everything below the title. Returns where the menu of licenses opens.
    fn draw_asset_search(
        &mut self,
        ui: &mut Ui,
        panel: Rect,
        query: &mut String,
        scroll: &mut f32,
        interactive: bool,
    ) -> Rect {
        let theme = self.config.theme.clone();
        let kinds = self.assets.kinds();
        if !kinds.contains(&self.assets.kind)
            && let Some(first) = kinds.first()
        {
            self.assets.kind = *first;
        }

        // What to look for: a list at the side, or a row of icons.
        let wide = panel.w >= 720.0;
        let mut top = panel.y + 42.0;
        let mut left = panel.x + 12.0;
        for (index, kind) in kinds.iter().copied().enumerate() {
            let chosen = self.assets.kind == kind;
            let clicked = if wide {
                let row = Rect::new(panel.x + 8.0, top + index as f32 * 30.0, 126.0, 28.0);
                let clicked = ui.list_row(row, kind.title(), chosen, 22.0);
                let color = if chosen { theme.text } else { theme.text_dim };
                ui.icon(row.x + 16.0, row.y + 14.0, glyph(kind), 16.0, color);
                clicked
            } else {
                let step = ((panel.w - 24.0 + 4.0) / kinds.len() as f32).min(36.0);
                let button = Rect::new(left + index as f32 * step, top, step - 4.0, 26.0);
                let clicked = ui.icon_toggle(button, glyph(kind), chosen, theme.text_dim);
                ui.tooltip(button, kind.title());
                clicked
            };
            if clicked && interactive && !chosen {
                self.assets.kind = kind;
                self.assets.opened = None;
            }
        }
        if wide {
            left = panel.x + 146.0;
            ui.painter.fill_rect(Rect::new(left - 8.0, top, 1.0, panel.h - 78.0), theme.border);
        } else {
            top += 34.0;
        }
        let right = panel.right() - 12.0;

        // Where to look.
        let sites = self.assets.sites();
        let site = sites
            .iter()
            .find(|site| site.title == self.assets.site)
            .or(sites.first())
            .cloned();
        let step = ((right - left + 4.0) / sites.len().max(1) as f32).min(134.0);
        for (index, other) in sites.iter().enumerate() {
            let tab = Rect::new(left + index as f32 * step, top, step - 4.0, 26.0);
            let chosen = Some(other) == site.as_ref();
            if ui.list_row(tab, &other.title, chosen, 0.0) && interactive && !chosen {
                self.assets.site.clone_from(&other.title);
                self.assets.opened = None;
            }
            if !other.website.is_empty() {
                ui.tooltip(tab, &other.website);
            }
        }
        top += 32.0;

        // What it is called, and what its license may ask.
        let licenses_w = (right - left - 100.0).min(170.0);
        let licenses = Rect::new(right - licenses_w, top, licenses_w, 26.0);
        if ui.dropdown_button(licenses, self.assets.license.title()) && interactive {
            self.assets.choosing_license = true;
        }
        let mut field = Rect::new(left, top, licenses.x - left - 8.0, 26.0);
        let clear = Rect::new(field.right() - 23.0, field.y + 3.0, 20.0, 20.0);
        if !query.is_empty() && interactive && ui.icon_toggle(clear, icon::CLOSE, false, theme.text) {
            query.clear();
            ui.clear_focus();
        }
        if !query.is_empty() {
            field.w -= 27.0;
        }
        let edit = ui.text_field("asset_search", field, query);
        if edit.changed {
            *query = edit.text;
        }
        let focused = ui.is_focused("asset_search");
        if query.is_empty() && !focused {
            ui.icon(field.x + 14.0, field.y + 13.0, icon::SEARCH, 15.0, theme.text_dim);
            let hint = Rect::new(field.x + 26.0, field.y + 5.0, field.w - 32.0, 16.0);
            ui.painter.text_clipped(hint.x, hint.y, "Search, then press Enter", 13.0, theme.text_dim, hint.w);
        }
        top += 34.0;

        if let Some(library) = site {
            let previous = self.assets.search.as_ref();
            let submitted = interactive && focused && ui.input.enter;
            let search = Search {
                library,
                kind: self.assets.kind,
                license: self.assets.license,
                query: match previous {
                    // What is being typed counts once Enter is pressed.
                    Some(search) if focused && !submitted => search.query.clone(),
                    _ => query.trim().to_owned(),
                },
            };
            // Enter also tries again what failed.
            let failed = submitted && self.assets.exhausted && self.assets.assets.is_empty();
            if previous != Some(&search) || failed {
                *scroll = 0.0;
                self.search_assets(search, 0);
            }
        }

        let body = Rect::new(left, top, right - left, panel.bottom() - 32.0 - top);
        if self.assets.opened.is_some() && body.w >= 520.0 {
            let pane_w = (body.w * 0.4).clamp(240.0, 300.0);
            let grid = Rect::new(body.x, body.y, body.w - pane_w - 10.0, body.h);
            self.draw_asset_grid(ui, grid, scroll, interactive);
            let pane = Rect::new(grid.right() + 10.0, body.y, pane_w, body.h);
            self.draw_opened_asset(ui, pane, false, interactive);
        } else if self.assets.opened.is_some() {
            self.draw_opened_asset(ui, body, true, interactive);
        } else {
            self.draw_asset_grid(ui, body, scroll, interactive);
        }

        ui.painter.text_clipped(
            left,
            panel.bottom() - 25.0,
            &self.assets.status,
            12.0,
            theme.text_dim,
            right - left,
        );
        licenses
    }

    fn draw_license_menu(&mut self, ui: &mut Ui, button: Rect) {
        let theme = self.config.theme.clone();
        let list = Rect::new(button.right() - 178.0, button.bottom() + 3.0, 178.0, 92.0);
        ui.painter.fill_round_rect(list, 5.0, theme.panel_alt);
        ui.painter.stroke_round_rect(list, 5.0, theme.border);
        for (index, license) in LicenseFilter::ALL.into_iter().enumerate() {
            let row = Rect::new(list.x + 4.0, list.y + 4.0 + index as f32 * 28.0, list.w - 8.0, 28.0);
            if ui.list_row(row, license.title(), self.assets.license == license, 0.0) {
                self.assets.license = license;
            }
        }
        if ui.input.mouse_pressed {
            self.assets.choosing_license = false;
        }
    }

    fn draw_asset_grid(&mut self, ui: &mut Ui, grid: Rect, scroll: &mut f32, interactive: bool) {
        let theme = self.config.theme.clone();
        let columns = ((grid.w + GAP) / (TILE_W + GAP)).floor().max(1.0);
        // The tiles share what is left of the width.
        let tile_w = ((grid.w - 8.0 + GAP) / columns - GAP).min(160.0);
        let tile_h = TILE_H + (tile_w - TILE_W) * 0.6;
        let columns = columns as usize;
        let count = self.assets.assets.len();
        let content = count.div_ceil(columns) as f32 * (tile_h + GAP);
        let most = (content - grid.h).max(0.0);
        let over = interactive && grid.contains(ui.input.mouse_x, ui.input.mouse_y);
        if over && ui.input.scroll != 0.0 {
            *scroll -= ui.input.scroll * 48.0;
            ui.wants_redraw = true;
        }
        *scroll = scroll.clamp(0.0, most);
        // Get more near the end.
        if !self.assets.searching
            && !self.assets.exhausted
            && *scroll >= most - tile_h
            && let Some(search) = self.assets.search.clone()
        {
            self.search_assets(search, self.assets.given);
        }

        let clip = ui.painter.push_clip(grid);
        let mut clicked = None;
        // Backwards, because the preview that was wanted last loads first.
        for index in (0..count).rev() {
            let tile = Rect::new(
                grid.x + (index % columns) as f32 * (tile_w + GAP),
                grid.y + (index / columns) as f32 * (tile_h + GAP) - *scroll,
                tile_w,
                tile_h,
            );
            if tile.bottom() < grid.y || tile.y > grid.bottom() {
                continue;
            }
            let hovered = over && tile.contains(ui.input.mouse_x, ui.input.mouse_y);
            self.draw_asset_tile(ui, tile, index, hovered);
            if hovered && ui.input.mouse_pressed {
                clicked = Some(index);
            }
        }
        ui.painter.set_clip_raw(clip);
        ui.scroll_thumb(grid, content, *scroll);
        if let Some(index) = clicked {
            self.open_asset(index);
        }

        if count == 0 {
            let middle = grid.x + grid.w * 0.5;
            let failed = !self.assets.searching;
            let sign = if failed { icon::SEARCH } else { icon::CLOUD_DOWNLOAD };
            ui.icon(middle, grid.y + grid.h * 0.36, sign, 34.0, theme.text_dim);
            let width = (grid.w - 30.0).min(420.0);
            let mut lines = ui.painter.wrapped_lines(&self.assets.status, 14.0, width);
            lines.truncate(6);
            for (line, text) in lines.iter().enumerate() {
                let x = middle - ui.painter.text_width(text, 14.0) * 0.5;
                let y = grid.y + grid.h * 0.36 + 30.0 + line as f32 * 19.0;
                ui.painter.text(x, y, text, 14.0, theme.text_dim);
            }
        }
    }

    fn draw_asset_tile(&mut self, ui: &mut Ui, tile: Rect, index: usize, hovered: bool) {
        let theme = self.config.theme.clone();
        let asset = self.assets.assets[index].clone();
        let Some(search) = &self.assets.search else {
            return;
        };
        let (kind, title) = (search.kind, search.library.title.clone());
        let chosen = self.assets.opened.as_ref().is_some_and(|opened| opened.asset.id == asset.id);
        let lit = ui.animate(
            ui::motion::key("asset_tile", &asset.id, 0.0, 0.0),
            if hovered || chosen { 1.0 } else { 0.0 },
            0.0,
        );
        ui.painter.fill_round_rect(tile, 6.0, ui::mix_rgba(theme.header, theme.panel_alt, lit));
        if chosen {
            ui.painter.stroke_round_rect(tile, 6.0, theme.accent);
        }
        let thumb = Rect::new(tile.x + 5.0, tile.y + 5.0, tile.w - 10.0, tile.h - 29.0);
        self.draw_asset_picture(ui, thumb, &asset, kind);
        if !asset.license.is_empty() {
            draw_license(ui, Rect::new(thumb.x + 4.0, thumb.bottom() - 20.0, thumb.w - 8.0, 16.0), &asset.license);
        }
        let folder = libraries::asset_folder(kind, &title, &asset.id);
        if let Some(download) = self.assets.downloads.get(&folder) {
            let bar = Rect::new(thumb.x + 4.0, thumb.y + 4.0, thumb.w - 8.0, 5.0);
            draw_progress(ui, bar, download, theme.accent);
        } else if libraries::installed(&self.project_root, &folder) {
            let (x, y) = (thumb.right() - 12.0, thumb.y + 12.0);
            ui.painter.fill_circle(x, y, 9.0, [40, 140, 75, 255]);
            ui.icon(x, y, icon::CHECK, 13.0, [255, 255, 255, 255]);
        }
        ui.painter.text_clipped(tile.x + 7.0, thumb.bottom() + 4.0, &asset.name, 12.5, theme.text, tile.w - 14.0);
        if hovered {
            ui.tooltip(tile, &asset.name);
        }
    }

    fn draw_asset_picture(&mut self, ui: &mut Ui, place: Rect, asset: &Asset, kind: AssetType) {
        ui.painter.fill_round_rect(place, 4.0, [38, 39, 44, 255]);
        let image = self.assets.preview(&asset.preview);
        // Previews fade in as they arrive.
        let slot = ui::motion::key("asset_preview", &asset.id, place.w, 0.0);
        let shown = ui.since_change(slot, u64::from(image.is_some()), 0.25);
        match image {
            Some(image) => {
                let tint = ui::with_alpha_scaled([255, 255, 255, 255], shown);
                let place = fit(place.shrink(2.0), &image);
                ui.painter.draw_image(image.as_ref(), place, None, tint);
            }
            None => {
                let (x, y) = (place.x + place.w * 0.5, place.y + place.h * 0.45);
                ui.icon(x, y, glyph(kind), 28.0, [120, 122, 132, 255]);
            }
        }
    }

    /// `alone` is without the list next to it.
    fn draw_opened_asset(&mut self, ui: &mut Ui, pane: Rect, alone: bool, interactive: bool) {
        let Some(opened) = self.assets.opened.clone() else {
            return;
        };
        let theme = self.config.theme.clone();
        let asset = &opened.asset;
        ui.painter.fill_round_rect(pane, 6.0, theme.header);
        let inner = Rect::new(pane.x + 10.0, pane.y + 8.0, pane.w - 20.0, pane.h - 16.0);

        // Closing it, and its page.
        let mut close = false;
        let back = Rect::new(inner.x, inner.y, if alone { 76.0 } else { 26.0 }, 24.0);
        if alone {
            close = ui.icon_button(back, icon::CHEVRON_LEFT, "Back");
        } else if ui.icon_toggle(back, icon::CLOSE, false, theme.text_dim) {
            close = true;
        }
        if asset.page.starts_with("https://") || asset.page.starts_with("http://") {
            let page = Rect::new(inner.right() - 104.0, inner.y, 104.0, 24.0);
            if ui.icon_button(page, icon::OPEN_IN_NEW, "Open page") && interactive {
                crate::editor::docs::open_url(&asset.page);
            }
            ui.tooltip(page, &asset.page);
        }

        let folder = opened.folder();
        let installed = libraries::installed(&self.project_root, &folder);
        let files = if installed { self.asset_files(&folder) } else { Rc::default() };
        let button_top = inner.bottom() - 28.0;
        let view = Rect::new(inner.x, inner.y + 32.0, inner.w, button_top - 8.0 - inner.y - 32.0);
        let most = (self.assets.pane_height.get() - view.h).max(0.0);
        if interactive && view.contains(ui.input.mouse_x, ui.input.mouse_y) && ui.input.scroll != 0.0 {
            self.assets.pane_scroll -= ui.input.scroll * 48.0;
            ui.wants_redraw = true;
        }
        self.assets.pane_scroll = self.assets.pane_scroll.clamp(0.0, most);
        let clip = ui.painter.push_clip(view);
        ui.set_input_clip(view);
        let start = view.y - self.assets.pane_scroll;
        let end = self.draw_asset_details(ui, view, start, &opened, &files, interactive);
        ui.reset_input_clip();
        ui.painter.set_clip_raw(clip);
        self.assets.pane_height.set(end - start);
        ui.scroll_thumb(Rect::new(view.x, view.y, view.w + 8.0, view.h), end - start, self.assets.pane_scroll);

        // The one thing to do next.
        let button = Rect::new(inner.x, button_top, inner.w, 28.0);
        if let Some(download) = self.assets.downloads.get(&folder) {
            let progress = download.progress.lock().map(|progress| *progress).unwrap_or_default();
            let bar = Rect::new(button.x, button.y + 19.0, button.w - 72.0, 6.0);
            let text = match progress.size {
                Some(size) => format!("{} of {}", megabytes(progress.current), megabytes(size)),
                None if progress.received > 0 => megabytes(progress.received),
                None => "Downloading…".into(),
            };
            ui.painter.text_clipped(button.x, button.y, &text, 12.0, theme.text_dim, bar.w);
            draw_progress(ui, bar, download, theme.accent);
            let stop = Rect::new(button.right() - 64.0, button.y + 1.0, 64.0, 26.0);
            if ui.button(stop, "Stop") && interactive {
                download.cancel.store(true, Ordering::Relaxed);
            }
        } else if opened.loading {
            ui.painter.text_clipped(button.x, button.y + 6.0, "Asking the site…", 13.0, theme.text_dim, button.w);
        } else if installed {
            let main = libraries::main_file(opened.kind, &files).cloned();
            let again = Rect::new(button.right() - 30.0, button.y, 30.0, 28.0);
            let first = Rect::new(button.x, button.y, button.w - 36.0, 28.0);
            match main.as_deref().and_then(|main| Some((main, self.asset_use(main)?))) {
                Some((main, label)) => {
                    if ui.button_colored(first, label, theme.accent, [255, 255, 255, 255]) && interactive {
                        self.use_asset(main);
                    }
                }
                None => {
                    if ui.icon_button(first, icon::FOLDER_OPEN, "Show in project") && interactive {
                        self.show_asset_folder(&folder);
                        self.popup = None;
                        close = false;
                        self.assets.opened = None;
                    }
                }
            }
            if ui.icon_toggle(again, icon::DOWNLOAD, false, theme.text_dim) && interactive {
                self.download_asset(&opened);
            }
            ui.tooltip(again, "Download again. This replaces its files, also those that you changed");
        } else if asset.more && opened.problem.is_some() {
            if ui.button(button, "Try again") && interactive {
                self.ask_for_details();
            }
        } else {
            let parts = if opened.kind == AssetType::Material { self.selected_renderers().len() } else { 0 };
            let label = if parts > 0 { "Download and apply" } else { "Download" };
            if ui.button_colored(button, label, theme.accent, [255, 255, 255, 255]) && interactive {
                self.download_asset(&opened);
            }
        }
        if close && interactive {
            self.assets.stop_sound();
            self.assets.opened = None;
        }
    }

    fn asset_files(&mut self, folder: &str) -> Rc<Vec<String>> {
        if let Some((known, files)) = &self.assets.files
            && known == folder
        {
            return files.clone();
        }
        let files = Rc::new(libraries::files(&self.project_root, folder));
        self.assets.files = Some((folder.to_owned(), files.clone()));
        files
    }

    /// Draws from `y` on, and returns where it ends.
    fn draw_asset_details(
        &mut self,
        ui: &mut Ui,
        view: Rect,
        mut y: f32,
        opened: &Opened,
        files: &[String],
        interactive: bool,
    ) -> f32 {
        let theme = self.config.theme.clone();
        let asset = &opened.asset;
        let (x, width) = (view.x, view.w);
        let paragraph = |ui: &mut Ui, y: &mut f32, text: &str, size: f32, most: usize, color: Rgba| {
            let lines = ui.painter.wrapped_lines(text, size, width).len().min(most);
            let line = (size * 1.32).ceil();
            let rect = Rect::new(x, *y, width, lines as f32 * line + 1.0);
            ui.painter.text_wrapped(rect, text, size, line, color);
            *y += lines as f32 * line;
        };

        if !asset.preview.is_empty() {
            let picture = Rect::new(x, y, width, (width * 0.62).min(180.0).min((view.h * 0.42).max(44.0)));
            self.draw_asset_picture(ui, picture, asset, opened.kind);
            y += picture.h + 8.0;
        }
        paragraph(ui, &mut y, &asset.name, 16.0, 3, theme.text);
        y += 4.0;
        // The license comes before what may need scrolling.
        let license = match asset.license.as_str() {
            "" if opened.loading => "Looking up the license…",
            "" => "Unknown license",
            license => license,
        };
        draw_license(ui, Rect::new(x, y, width, 20.0), license);
        y += 25.0;
        if !asset.author.is_empty() {
            paragraph(ui, &mut y, &format!("by {}", asset.author), 13.0, 2, theme.text_dim);
        }
        if !asset.details.is_empty() {
            paragraph(ui, &mut y, &asset.details, 12.0, 2, theme.text_dim);
        }
        if !(asset.license.is_empty() && opened.loading) {
            paragraph(ui, &mut y, asset.terms().meaning(), 12.0, 4, theme.text_dim);
        }
        y += 8.0;

        if let Some(problem) = &opened.problem {
            ui.icon(x + 8.0, y + 8.0, icon::ERROR, 15.0, terms_color(Terms::Restricted));
            let text = Rect::new(x + 20.0, y, width - 20.0, 96.0);
            let lines = ui.painter.wrapped_lines(problem, 12.0, text.w).len().min(6);
            ui.painter.text_wrapped(text, problem, 12.0, 16.0, theme.text);
            y += lines as f32 * 16.0 + 8.0;
        }
        if !asset.sound.is_empty() {
            let plays = self.assets.playing.as_ref().is_some_and(|playing| playing.url == asset.sound);
            let (sign, label) = if plays { (icon::STOP, "Stop") } else { (icon::PLAY, "Listen") };
            if ui.icon_button(Rect::new(x, y, width.min(120.0), 26.0), sign, label) && interactive {
                self.toggle_sound(&asset.sound);
            }
            y += 34.0;
        }

        if !files.is_empty() {
            let folder = opened.folder();
            ui.painter.text(x, y, "In your project", 13.0, theme.text);
            y += 20.0;
            let place = Rect::new(x, y, width, 24.0);
            if ui.list_row(place, &folder, false, 18.0) && interactive {
                self.show_asset_folder(&folder);
            }
            ui.icon(x + 12.0, y + 12.0, icon::FOLDER_OPEN, 14.0, theme.accent);
            ui.tooltip(place, "Show this folder in the project panel");
            y += 27.0;
            for (index, file) in files.iter().enumerate() {
                let row = Rect::new(x, y + index as f32 * 27.0, width, 25.0);
                if row.bottom() >= view.y && row.y <= view.bottom() {
                    self.draw_asset_file(ui, row, &folder, file, interactive);
                }
            }
            y += files.len() as f32 * 27.0 + 8.0;
        }
        if asset.choices.len() > 1 {
            let heading = if files.is_empty() { "Download" } else { "Download again" };
            ui.painter.text(x, y, heading, 13.0, theme.text);
            y += 20.0;
            for choice in &asset.choices {
                let row = Rect::new(x, y, width, 24.0);
                if ui.list_row(row, &choice.name, opened.choice == choice.id, 0.0)
                    && interactive
                    && let Some(opened) = &mut self.assets.opened
                {
                    opened.choice.clone_from(&choice.id);
                }
                y += 26.0;
            }
            y += 8.0;
        }
        if !asset.description.is_empty() {
            paragraph(ui, &mut y, &asset.description, 12.0, 14, theme.text_dim);
        }
        y + 4.0
    }

    fn draw_asset_file(&mut self, ui: &mut Ui, row: Rect, folder: &str, file: &str, interactive: bool) {
        let theme = self.config.theme.clone();
        let path = Path::new(file);
        ui.painter.fill_round_rect(row, 4.0, theme.panel);
        let sign = Rect::new(row.x + 3.0, row.y + 2.0, 21.0, 21.0);
        let picture = (AssetKind::Image.accepts(path) && !file.ends_with(".hdr"))
            .then(|| self.load_image(file))
            .flatten();
        let is_sound = AssetKind::Sound.accepts(path);
        if let Some(picture) = picture {
            ui.painter.draw_image(picture.as_ref(), fit(sign, &picture), None, [255, 255, 255, 255]);
        } else if !is_sound {
            let glyph = if AssetKind::Mesh.accepts(path) { icon::VIEW_IN_AR } else { icon::INSERT_DRIVE_FILE };
            ui.icon(sign.x + 10.0, sign.y + 10.0, glyph, 14.0, theme.text_dim);
        } else {
            let place = self.project_root.join(file).to_string_lossy().into_owned();
            let plays = self.assets.playing.as_ref().is_some_and(|playing| playing.url == place);
            if ui.icon_toggle(sign, if plays { icon::STOP } else { icon::PLAY }, plays, theme.text) && interactive {
                self.toggle_sound(&place);
            }
        }
        let mut end = row.right() - 4.0;
        if let Some(label) = self.asset_use(file) {
            let button = Rect::new(end - 26.0, row.y + 2.0, 26.0, 21.0);
            if ui.icon_toggle(button, icon::ADD, false, theme.text) && interactive {
                self.use_asset(file);
            }
            ui.tooltip(button, label);
            end = button.x - 4.0;
        }
        let name = file.strip_prefix(folder).unwrap_or(file).trim_start_matches('/');
        ui.painter.text_clipped(row.x + 29.0, row.y + 5.0, name, 12.0, theme.text, end - row.x - 29.0);
    }
}

fn first_choice(asset: &Asset) -> String {
    if asset.choices.iter().any(|choice| choice.id == asset.choice) || asset.choices.is_empty() {
        asset.choice.clone()
    } else {
        asset.choices[0].id.clone()
    }
}

/// A badge with a dot that says how much the license asks.
fn draw_license(ui: &mut Ui, place: Rect, license: &str) {
    let size = if place.h > 18.0 { 13.0 } else { 11.0 };
    let width = (ui.painter.text_width(license, size) + 24.0).min(place.w);
    let badge = Rect::new(place.x, place.y, width, place.h);
    ui.painter.fill_round_rect(badge, place.h * 0.5, [16, 17, 20, 215]);
    let color = terms_color(Terms::of(license));
    ui.painter.fill_circle(badge.x + 9.0, badge.y + badge.h * 0.5, 3.5, color);
    ui.painter.text_clipped(
        badge.x + 16.0,
        badge.y + (badge.h - size) * 0.5 - 1.0,
        license,
        size,
        [238, 239, 243, 255],
        badge.w - 21.0,
    );
}

fn draw_progress(ui: &mut Ui, bar: Rect, download: &Download, color: Rgba) {
    let progress = download.progress.lock().map(|progress| *progress).unwrap_or_default();
    ui.painter.fill_round_rect(bar, bar.h * 0.5, [16, 17, 20, 200]);
    let part = match progress.size {
        Some(size) if size > 0 => (progress.current as f32 / size as f32).clamp(0.0, 1.0),
        _ => 0.0,
    };
    let part = ui.animate(ui::motion::key("download", &download.name, bar.w, 0.0), part, 0.0);
    if part > 0.0 {
        let done = Rect::new(bar.x, bar.y, (bar.w * part).max(bar.h), bar.h);
        ui.painter.fill_round_rect(done, bar.h * 0.5, color);
    }
}

#[cfg(test)]
#[path = "asset_browser_tests.rs"]
mod tests;

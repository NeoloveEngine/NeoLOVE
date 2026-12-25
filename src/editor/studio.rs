//! The 3D building workflow: a slim tool strip, a material picker that also
//! shows the libraries of plugins, a colour palette for parts, a status line, and an
//! on-screen hotkey card while dragging. The drag-and-turn controls follow
//! Roblox Studio so its users feel at home.

use std::sync::mpsc::{Receiver, Sender, channel};

use super::*;
use crate::editor::ui::{motion, readable_text_color};
use crate::plugins::commands::{self as plugin_commands, Material};

/// Height of the 3D tool strip under the main toolbar.
pub(super) const RIBBON_H: f32 = 40.0;

/// What libraries of materials send back to the editor.
pub(super) enum StudioEvent {
    Search {
        library: Library,
        query: String,
        offset: usize,
        result: Result<Vec<Material>, String>,
    },
    Preview {
        library: Library,
        id: String,
        image: Option<image::RgbaImage>,
    },
    Installed {
        library: Library,
        material: Material,
        result: Result<String, String>,
        targets: Vec<u64>,
    },
}

/// An online library of materials that a plugin adds to the picker.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Library {
    plugin: String,
    /// Its place in the plugin's list.
    index: usize,
    title: String,
}

/// What the library that is open found.
#[derive(Default)]
pub(super) struct Found {
    library: Option<Library>,
    query: Option<String>,
    materials: Vec<Material>,
    searching: bool,
    exhausted: bool,
    status: String,
    previews: HashMap<String, Option<Rc<image::RgbaImage>>>,
}

pub(super) struct StudioState {
    tx: Sender<StudioEvent>,
    rx: Receiver<StudioEvent>,
    /// Read when the picker opens.
    libraries: Vec<Library>,
    found: Found,
    /// Materials that are being downloaded, by their plugin and id.
    downloading: HashSet<(String, String)>,
    /// The current 3D drag grabbed a part's body (not a gizmo handle).
    pub(super) body_drag: bool,
    /// Polygon editing of one part, when the Mesh tool is on.
    pub(super) mesh_edit: Option<super::mesh_edit::MeshEditState>,
    /// Thumbnails for project materials, by material path.
    pub(super) material_swatches: HashMap<String, MaterialSwatch>,
}

#[derive(Clone)]
pub(super) struct MaterialSwatch {
    pub image: Option<Rc<image::RgbaImage>>,
    pub tint: [u8; 4],
    pub name: String,
}

impl Default for StudioState {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            tx,
            rx,
            libraries: Vec::new(),
            found: Found::default(),
            downloading: HashSet::new(),
            body_drag: false,
            mesh_edit: None,
            material_swatches: HashMap::new(),
        }
    }
}

#[cfg(test)]
impl StudioState {
    pub(super) fn library_titles(&self) -> Vec<&str> {
        self.libraries.iter().map(|library| library.title.as_str()).collect()
    }

    /// As if a library had found materials with these names.
    pub(super) fn pretend_found(&mut self, library: usize, names: &[&str]) {
        self.found = Found {
            library: Some(self.libraries[library].clone()),
            query: Some(String::new()),
            exhausted: true,
            materials: names
                .iter()
                .map(|name| Material {
                    id: name.to_string(),
                    name: name.to_string(),
                    path: Some(format!("{}.neomaterial", name.to_lowercase())),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
    }
}

/// Where the picture at `url` is kept, for all projects.
fn preview_cache_file(url: &str) -> PathBuf {
    let name = crate::plugins::packages::sha256(url.as_bytes());
    std::env::temp_dir().join("neolove-material-previews").join(format!("{name}.png"))
}

fn fetch_preview(url: &str) -> Option<image::RgbaImage> {
    let cached = preview_cache_file(url);
    if let Ok(image) = image::open(&cached) {
        return Some(image.to_rgba8());
    }
    let (status, body) = crate::http::fetch_bytes_following_redirects(url).ok()?;
    let image = (status == 200).then(|| image::load_from_memory(&body).ok()).flatten()?.to_rgba8();
    if let Some(folder) = cached.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let _ = image.save(&cached);
    Some(image)
}

/// An evenly spread colour palette: 12 hues in 5 shades plus greys.
pub(super) fn part_palette() -> Vec<[u8; 4]> {
    let mut colors = Vec::new();
    for shade in 0..5 {
        for hue in 0..12 {
            let (s, v) = [
                (0.35, 1.0),
                (0.6, 0.95),
                (0.8, 0.85),
                (0.85, 0.65),
                (0.8, 0.42),
            ][shade];
            let rgb = hsv_to_rgb_u8(hue as f32 / 12.0, s, v);
            colors.push([rgb[0], rgb[1], rgb[2], 255]);
        }
    }
    for step in 0..12 {
        let value = (255.0 * (1.0 - step as f32 / 11.0)).round() as u8;
        colors.push([value, value, value, 255]);
    }
    colors
}

fn hsv_to_rgb_u8(h: f32, s: f32, v: f32) -> [u8; 3] {
    let h = (h.fract() + 1.0).fract() * 6.0;
    let c = v * s;
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let (r, g, b) = match h as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    [r, g, b].map(|channel| ((channel + m) * 255.0).round().clamp(0.0, 255.0) as u8)
}

impl EditorApp {
    /// Whether the 3D tool strip is shown.
    pub(super) fn ribbon_visible(&self) -> bool {
        self.scene.kind == SceneKind::ThreeD && self.config.settings.studio_ribbon && !self.editing_hud_layout()
    }

    /// Height of the toolbar plus the ribbon when it is shown.
    pub(super) fn top_bar_h(&self) -> f32 {
        TOOLBAR_H + if self.ribbon_visible() { RIBBON_H } else { 0.0 }
    }

    /// Entities in the selection, in selection order.
    pub(super) fn studio_selection(&self) -> Vec<u64> {
        self.selection_ids_ordered()
    }

    fn selected_renderers(&self) -> Vec<u64> {
        self.studio_selection()
            .into_iter()
            .filter(|id| {
                self.scene.entity(*id).is_some_and(|entity| {
                    entity
                        .components
                        .iter()
                        .any(|component| component.label() == "MeshRenderer3D")
                })
            })
            .collect()
    }

    /// Set the material of every selected part; returns how many changed.
    pub(super) fn apply_material_to(&mut self, ids: &[u64], path: &str) -> usize {
        let mut changed = 0;
        for id in ids {
            if let Some(entity) = self.scene.entity_mut(*id) {
                for component in &mut entity.components {
                    if component.label() == "MeshRenderer3D"
                        && component.set_core_text("material", path)
                    {
                        changed += 1;
                    }
                }
            }
        }
        if changed > 0 {
            self.preview_runtime = None;
            self.mark_dirty();
        }
        changed
    }

    pub(super) fn apply_color_to_selection(&mut self, color: [u8; 4]) {
        let ids = self.selected_renderers();
        let mut changed = 0;
        for id in &ids {
            if let Some(entity) = self.scene.entity_mut(*id) {
                for component in &mut entity.components {
                    if component.label() == "MeshRenderer3D"
                        && component.set_core_color("color", color)
                    {
                        changed += 1;
                    }
                }
            }
        }
        if changed > 0 {
            self.preview_runtime = None;
            self.mark_dirty();
            self.status = format!(
                "Coloured {changed} part{} #{:02X}{:02X}{:02X}",
                if changed == 1 { "" } else { "s" },
                color[0],
                color[1],
                color[2]
            );
        } else {
            self.status = "Select parts to colour them".to_string();
        }
    }

    /// `Some(true)` when every selected part is anchored (has no
    /// Rigidbody3D), `Some(false)` when every one is free, `None` otherwise.
    pub(super) fn selection_anchored(&self) -> Option<bool> {
        let mut state = None;
        for id in self.studio_selection() {
            let Some(entity) = self.scene.entity(id) else {
                continue;
            };
            let anchored = !entity
                .components
                .iter()
                .any(|component| component.label() == "Rigidbody3D");
            match state {
                None => state = Some(anchored),
                Some(previous) if previous != anchored => return None,
                _ => {}
            }
        }
        state
    }

    /// Anchor (remove the Rigidbody3D) or unanchor (add one) the selection.
    pub(super) fn toggle_anchor_selection(&mut self) {
        let ids = self.studio_selection();
        if ids.is_empty() {
            self.status = "Select parts to anchor them".to_string();
            return;
        }
        let anchor = self.selection_anchored() != Some(true);
        for id in &ids {
            if let Some(entity) = self.scene.entity_mut(*id) {
                if anchor {
                    entity
                        .components
                        .retain(|component| component.label() != "Rigidbody3D");
                } else if !entity
                    .components
                    .iter()
                    .any(|component| component.label() == "Rigidbody3D")
                {
                    entity.components.push(Component::core("Rigidbody3D"));
                }
            }
        }
        self.preview_runtime = None;
        self.mark_dirty();
        self.status = if anchor {
            format!(
                "Anchored {} part(s): they stay put when the game runs",
                ids.len()
            )
        } else {
            format!(
                "Unanchored {} part(s): physics moves them when the game runs",
                ids.len()
            )
        };
    }

    /// Takes what libraries of materials sent. Call once per frame.
    pub(super) fn poll_studio_events(&mut self, ui: &mut Ui) {
        while let Ok(event) = self.studio.rx.try_recv() {
            ui.wants_redraw = true;
            self.studio_event(event);
        }
        if !self.studio.downloading.is_empty() || self.studio.found.searching {
            ui.wants_redraw = true;
        }
    }

    fn studio_event(&mut self, event: StudioEvent) {
        let found = &mut self.studio.found;
        match event {
            StudioEvent::Search { library, query, offset, result } => {
                // Something else was looked for meanwhile.
                if found.library.as_ref() != Some(&library) || found.query.as_ref() != Some(&query) {
                    return;
                }
                found.searching = false;
                match result {
                    Ok(materials) => {
                        if offset == 0 {
                            found.materials.clear();
                        }
                        found.exhausted = materials.is_empty();
                        found.materials.extend(materials);
                        found.status = match found.materials.len() {
                            0 => format!("No material of {} matches \"{query}\"", library.title),
                            count => format!("{count} materials from {}", library.title),
                        };
                    }
                    Err(error) => {
                        // Scrolling must not ask again and again.
                        found.exhausted = true;
                        found.status = format!("{}: {error}", library.title);
                    }
                }
            }
            StudioEvent::Preview { library, id, image } => {
                if found.library.as_ref() == Some(&library) {
                    found.previews.insert(id, image.map(Rc::new));
                }
            }
            StudioEvent::Installed { library, material, result, targets } => {
                self.studio.downloading.remove(&(library.plugin, material.id));
                let (name, title) = (material.name, library.title);
                self.status = match result {
                    Ok(path) => {
                        self.refresh_project_browser();
                        self.studio.material_swatches.remove(&path);
                        match self.apply_material_to(&targets, &path) {
                            0 => format!("Imported {name} from {title} to {path}"),
                            changed => format!("Imported {name} from {title} and applied it to {changed} part(s)"),
                        }
                    }
                    Err(error) => format!("{title}: importing {name} failed: {error}"),
                };
            }
        }
    }

    pub(super) fn open_materials(&mut self) {
        let (plugins, _) = crate::plugins::find(&self.project_root);
        self.studio.libraries = plugins
            .iter()
            .filter(|plugin| plugin.enabled())
            .flat_map(|plugin| {
                plugin.manifest.materials.iter().enumerate().map(|(index, materials)| Library {
                    plugin: plugin.manifest.name.clone(),
                    index,
                    title: materials.title.clone(),
                })
            })
            .collect();
        self.popup = Some(Popup::MaterialBrowser { tab: 0, query: String::new(), scroll: 0.0 });
    }

    fn search_materials(&mut self, library: &Library, query: &str, offset: usize) {
        let found = &mut self.studio.found;
        if found.library.as_ref() != Some(library) {
            *found = Found { library: Some(library.clone()), ..Default::default() };
        }
        if found.searching && found.query.as_deref() == Some(query) {
            return;
        }
        found.query = Some(query.to_owned());
        found.searching = true;
        found.status = format!("Searching {}…", library.title);
        if offset == 0 {
            found.exhausted = false;
            found.materials.clear();
        }
        let (tx, root) = (self.studio.tx.clone(), self.project_root.clone());
        let (library, query) = (library.clone(), query.to_owned());
        std::thread::spawn(move || {
            let result = plugin_commands::search_materials(&root, &library.plugin, library.index, &query, offset);
            let _ = tx.send(StudioEvent::Search { library, query, offset, result });
        });
    }

    fn request_material_preview(&mut self, library: &Library, material: &Material) {
        if self.studio.found.previews.contains_key(&material.id) {
            return;
        }
        // Each is downloaded once.
        self.studio.found.previews.insert(material.id.clone(), None);
        let Some(url) = material.preview.clone() else {
            return;
        };
        let (tx, library, id) = (self.studio.tx.clone(), library.clone(), material.id.clone());
        std::thread::spawn(move || {
            let image = fetch_preview(&url);
            let _ = tx.send(StudioEvent::Preview { library, id, image });
        });
    }

    /// The path of a library's material that is already in the project.
    fn material_in_project(&self, material: &Material) -> Option<String> {
        material.path.clone().filter(|path| self.project_root.join(path).is_file())
    }

    fn install_material(&mut self, library: &Library, material: &Material, targets: Vec<u64>) {
        if let Some(path) = self.material_in_project(material) {
            let changed = self.apply_material_to(&targets, &path);
            self.status = format!("Applied {} to {changed} part(s)", material.name);
            return;
        }
        if !self.studio.downloading.insert((library.plugin.clone(), material.id.clone())) {
            return;
        }
        self.status = format!("Downloading {} from {}…", material.name, library.title);
        let (tx, root) = (self.studio.tx.clone(), self.project_root.clone());
        let (library, material) = (library.clone(), material.clone());
        std::thread::spawn(move || {
            let result = plugin_commands::install_material(&root, &library.plugin, library.index, &material);
            let _ = tx.send(StudioEvent::Installed { library, material, result, targets });
        });
    }

    /// Thumbnail data for a project material path (cached).
    fn material_swatch(&mut self, path: &str) -> MaterialSwatch {
        if let Some(swatch) = self.studio.material_swatches.get(path) {
            return swatch.clone();
        }
        let mut swatch = MaterialSwatch {
            image: None,
            tint: [200, 200, 205, 255],
            name: Path::new(path)
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string()),
        };
        if path.eq_ignore_ascii_case(crate::mesh::MeshMaterial::BUILTIN_GRID_PATH) {
            swatch.name = "Grid".to_string();
            swatch.tint = [196, 198, 204, 255];
        } else if let Ok(bytes) = std::fs::read(self.project_root.join(path))
            && let Ok(file) = serde_json::from_slice::<crate::assets::Material3DFile>(&bytes)
        {
            if !file.name.trim().is_empty() {
                swatch.name = file.name.clone();
            }
            swatch.tint = file
                .base_color
                .map(|channel| (channel.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() as u8);
            if let Some(texture) = file.base_color_texture {
                let relative = Path::new(path)
                    .parent()
                    .unwrap_or_else(|| Path::new(""))
                    .join(&texture.source);
                swatch.image = self.load_image(&relative.to_string_lossy());
            }
        }
        self.studio
            .material_swatches
            .insert(path.to_string(), swatch.clone());
        swatch
    }

    // ---- Ribbon ----------------------------------------------------------

    /// Material path and colour of the first selected part, for the
    /// toolbar swatches.
    fn selection_paint(&self) -> (Option<String>, Option<[u8; 4]>) {
        for id in self.selected_renderers() {
            let Some(entity) = self.scene.entity(id) else {
                continue;
            };
            for component in &entity.components {
                if let Component::Core { props, .. } = component
                    && component.label() == "MeshRenderer3D"
                {
                    return (
                        prop_string_like(props, &["material"]).filter(|path| !path.is_empty()),
                        prop_color(props, "color"),
                    );
                }
            }
        }
        (None, None)
    }

    /// The 3D tool strip: one slim row under the menu bar. Tools are a
    /// segmented switch that names only the active tool; the rest is icons
    /// with tooltips, live swatches of the selection, and Play at the end.
    pub(super) fn studio_ribbon(&mut self, ui: &mut Ui, w: f32) {
        let theme = self.config.theme.clone();
        let bar = Rect::new(0.0, TOOLBAR_H, w, RIBBON_H);
        ui.painter.fill_rect(bar, theme.toolbar);
        ui.painter
            .fill_rect(Rect::new(0.0, bar.bottom() - 1.0, w, 1.0), theme.border);
        // Same button size and spacing as the toolbar above.
        let h = TOOLBAR_H - 12.0;
        let gap = 5.0;
        let top = bar.y + (RIBBON_H - h) * 0.5;
        let mut x = 10.0;
        let divider = |ui: &mut Ui, x: &mut f32| {
            *x += 5.0;
            ui.painter
                .fill_rect(Rect::new(*x, top + 4.0, 1.0, h - 8.0), theme.border);
            *x += 10.0;
        };

        // Tools: the active one widens to show its name.
        let tools = [
            (ViewTool::Select, icon::NEAR_ME, "Select", "1 or Ctrl+1"),
            (ViewTool::Move, icon::OPEN_WITH, "Move", "2 or Ctrl+2"),
            (ViewTool::Scale, icon::ASPECT_RATIO, "Scale", "3 or Ctrl+3"),
            (ViewTool::Rotate, icon::ROTATE_RIGHT, "Rotate", "4 or Ctrl+4"),
            (ViewTool::Transform, icon::TRANSFORM, "Transform", "5"),
        ];
        let widths: Vec<f32> = tools
            .iter()
            .map(|(tool, _, caption, _)| {
                let target = if self.config.layout.view_tool == *tool {
                    // Room for the label plus a little slack: the width eases
                    // towards this and must not leave the label a pixel short.
                    h + ui.painter.text_width(caption, 14.0) + 10.0
                } else {
                    h
                };
                ui.animate(motion::key("tool_strip", caption, 0.0, 0.0), target, target)
            })
            .collect();
        let total = widths.iter().sum::<f32>() + gap * (tools.len() as f32 - 1.0);
        let mut tx = x;
        for ((tool, glyph, caption, keys), width) in tools.into_iter().zip(widths) {
            let rect = Rect::new(tx, top, width, h);
            if ui.strip_pill(rect, glyph, caption, self.config.layout.view_tool == tool) {
                self.config.layout.view_tool = tool;
                self.dirty = true;
            }
            ui.tooltip(rect, &format!("{caption} ({keys})"));
            tx += width + gap;
        }
        x += total;
        divider(ui, &mut x);

        // Snapping: the toggle, then the move and turn steps.
        let snap_on = self.config.layout.snap;
        let magnet = Rect::new(x, top, h, h);
        if ui.strip_pill(magnet, icon::GRID_ON, "", snap_on) {
            self.config.layout.snap = !snap_on;
            self.dirty = true;
        }
        ui.tooltip(
            magnet,
            if snap_on {
                "Snapping on: click to move freely (hold Shift while dragging to skip it once)"
            } else {
                "Snapping off: click to snap moves and turns to the steps"
            },
        );
        let field_h = h;
        let field_y = top + (h - field_h) * 0.5;
        let dim = if snap_on { theme.text } else { theme.text_dim };
        let move_field = Rect::new(magnet.right() + gap, field_y, 52.0, field_h);
        let response = ui.text_field(
            "ribbon_move_snap",
            move_field,
            &format_num(self.config.layout.grid_3d),
        );
        if response.changed
            && let Ok(value) = response.text.trim().parse::<f32>()
        {
            self.config.layout.grid_3d = value.abs().clamp(0.0001, 100_000.0);
            self.dirty = true;
        }
        ui.painter
            .text(move_field.right() + 4.0, field_y + 7.0, "u", 13.0, dim);
        ui.tooltip(move_field, "Move step in world units");
        let turn_icon_x = move_field.right() + 26.0;
        ui.icon(turn_icon_x, top + h * 0.5, icon::ROTATE_RIGHT, 16.0, dim);
        let turn_field = Rect::new(turn_icon_x + 13.0, field_y, 44.0, field_h);
        let response = ui.text_field(
            "ribbon_rotate_snap",
            turn_field,
            &format_num(self.config.layout.rotation_snap_3d),
        );
        if response.changed
            && let Ok(value) = response.text.trim().parse::<f32>()
        {
            self.config.layout.rotation_snap_3d = value.abs().clamp(0.01, 360.0);
            self.dirty = true;
        }
        ui.painter
            .text(turn_field.right() + 3.0, field_y + 5.0, "°", 14.0, dim);
        ui.tooltip(turn_field, "Turn step in degrees");
        x = turn_field.right() + 16.0;

        let local = self.config.layout.transform_orientation_3d == TransformOrientation3D::Local;
        let space = Rect::new(x, top, h + ui.painter.text_width("World", 14.0) + 8.0, h);
        if ui.strip_pill(
            space,
            if local { icon::VIEW_IN_AR } else { icon::GRID_ON },
            if local { "Local" } else { "World" },
            false,
        ) {
            self.config.layout.transform_orientation_3d = if local {
                TransformOrientation3D::World
            } else {
                TransformOrientation3D::Local
            };
            self.dirty = true;
        }
        ui.tooltip(
            space,
            "Handles follow the part's own axes (Local) or the world's (World). Ctrl+L",
        );
        x = space.right() + gap;
        let surface = Rect::new(x, top, h, h);
        if ui.strip_pill(
            surface,
            icon::CENTER_FOCUS,
            "",
            self.config.layout.surface_snap_3d,
        ) {
            self.config.layout.surface_snap_3d = !self.config.layout.surface_snap_3d;
            self.dirty = true;
        }
        ui.tooltip(
            surface,
            "Surface snap: move handles drop the pivot onto what's under the cursor",
        );
        x = surface.right();
        divider(ui, &mut x);

        // Add. Parts are inserted from the Scene View's right-click menu.
        for (glyph, tip, action) in [
            (icon::LIGHTBULB, "Add a sun (directional light)", 0),
            (icon::CODE, "New script", 1),
        ] {
            let rect = Rect::new(x, top, h, h);
            if ui.strip_pill(rect, glyph, "", false) {
                if action == 0 {
                    self.add_directional_light_3d();
                } else {
                    self.perform(Action::NewScript);
                }
            }
            ui.tooltip(rect, tip);
            x += h + gap;
        }
        x -= gap;
        divider(ui, &mut x);

        // Paint: swatches show what the selection currently has.
        let (material_path, part_color) = self.selection_paint();
        let radius = theme.corner_radius;
        let material = Rect::new(x, top, h, h);
        let clicked_material = ui.blank_button(material, "strip_material");
        let face = material.shrink(5.0);
        match material_path.as_deref().map(|path| self.material_swatch(path)) {
            Some(swatch) => {
                ui.painter.fill_round_rect(face, radius * 0.6, swatch.tint);
                if let Some(image) = &swatch.image {
                    ui.painter.draw_image(image.as_ref(), face, None, swatch.tint);
                }
                ui.painter
                    .stroke_round_rect(face, radius * 0.6, [0, 0, 0, 90]);
            }
            None => ui.icon(
                material.x + h * 0.5,
                top + h * 0.5,
                icon::TEXTURE,
                17.0,
                readable_text_color(theme.button, theme.text),
            ),
        }
        if clicked_material {
            self.open_materials();
        }
        let material_tip = match &material_path {
            Some(path) => format!("Material: {path}. Click to pick another"),
            None => "Material: pick one for the selected parts".into(),
        };
        ui.tooltip(material, &material_tip);
        x += h + gap;
        let color = Rect::new(x, top, h, h);
        let clicked_color = ui.blank_button(color, "strip_color");
        match part_color {
            Some(c) => {
                let dot = color.shrink(6.0);
                ui.painter.fill_round_rect(dot, dot.h * 0.5, c);
                ui.painter
                    .stroke_round_rect(dot, dot.h * 0.5, [0, 0, 0, 90]);
            }
            None => ui.icon(
                color.x + h * 0.5,
                top + h * 0.5,
                icon::PALETTE,
                17.0,
                readable_text_color(theme.button, theme.text),
            ),
        }
        if clicked_color {
            self.popup = Some(Popup::PartColor {
                x: color.x,
                y: bar.bottom() + 2.0,
                hue: 0.0,
            });
        }
        let color_tip = match part_color {
            Some(c) => format!("Colour #{:02X}{:02X}{:02X}. Click to change it", c[0], c[1], c[2]),
            None => "Colour the selected parts".into(),
        };
        ui.tooltip(color, &color_tip);
        x += h + gap;

        let locked = self
            .selected
            .is_some_and(|id| self.locked_ids.contains(&id));
        let anchored = self.selection_anchored() == Some(true) && self.selected.is_some();
        let group = Rect::new(x, top, h, h);
        if ui.strip_pill(group, icon::WORKSPACES, "", false) {
            self.group_selected();
        }
        ui.tooltip(group, "Group the selection under a new parent (Ctrl+G)");
        x += h + gap;
        let lock = Rect::new(x, top, h, h);
        if ui.strip_pill(lock, if locked { icon::LOCK } else { icon::LOCK_OPEN }, "", locked) {
            if locked {
                for id in self.studio_selection() {
                    self.locked_ids.remove(&id);
                }
                self.status = "Unlocked selection".to_string();
            } else {
                self.lock_selected();
            }
        }
        ui.tooltip(
            lock,
            if locked {
                "Locked: can't be clicked or dragged in the Scene view. Click to unlock (L)"
            } else {
                "Lock the selection so clicks pass through it (L)"
            },
        );
        x += h + gap;
        let anchor = Rect::new(x, top, h, h);
        if ui.strip_pill(anchor, icon::ANCHOR, "", anchored) {
            self.toggle_anchor_selection();
        }
        ui.tooltip(
            anchor,
            if anchored {
                "Anchored: ignores physics. Click to unanchor (adds a Rigidbody3D so it falls)"
            } else {
                "Anchor the selection so physics leaves it in place"
            },
        );
        x += h;
        divider(ui, &mut x);

        // Mesh editing gets a name: it changes what clicks do.
        let editing_mesh = self.mesh_edit_active();
        let mesh = Rect::new(x, top, h + ui.painter.text_width("Edit mesh", 14.0) + 8.0, h);
        if ui.strip_pill(mesh, icon::POLYLINE, "Edit mesh", editing_mesh) {
            self.toggle_mesh_edit();
        }
        ui.tooltip(
            mesh,
            "Edit the selected part's faces and vertices: push, pull and extrude (Ctrl+E)",
        );
        x = mesh.right();

        // Play and settings sit at the right edge.
        let running = self.run_pending();
        let settings = Rect::new(w - 10.0 - h, top, h, h);
        let play_w = h + ui.painter.text_width("Play", 14.0) + 10.0;
        let play = Rect::new((settings.x - gap - play_w).max(x + 12.0), top, play_w, h);
        if ui.strip_pill(
            play,
            if running { icon::STOP } else { icon::PLAY },
            if running { "Stop" } else { "Play" },
            true,
        ) {
            if running {
                self.perform(Action::StopRun);
            } else {
                self.run_scene();
            }
        }
        ui.tooltip(play, if running { "Stop the game (Shift+F5)" } else { "Play the scene (F5)" });
        if ui.strip_pill(settings, icon::SETTINGS, "", false) {
            self.open_editor_settings();
        }
        ui.tooltip(settings, "Editor settings");
    }

    // ---- Material browser ------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_material_browser(
        &mut self,
        ui: &mut Ui,
        mut tab: usize,
        mut query: String,
        mut scroll: f32,
        w: f32,
        h: f32,
        interactive: bool,
    ) {
        let width = (w - 40.0).clamp(360.0, 780.0);
        let height = (h - 60.0).clamp(300.0, 560.0);
        let x = (w - width) * 0.5;
        let y = (h - height) * 0.5;
        let panel = Rect::new(x, y, width, height);
        ui.painter.fill_rect(Rect::new(0.0, 0.0, w, h), ui::SCRIM);
        ui.painter
            .fill_round_rect(panel, PANEL_RADIUS, self.config.theme.panel);
        ui.painter
            .stroke_round_rect(panel, PANEL_RADIUS, self.config.theme.border);
        ui.icon(
            x + 20.0,
            y + 20.0,
            icon::TEXTURE,
            17.0,
            self.config.theme.accent,
        );
        ui.painter.text(
            x + 34.0,
            y + 12.0,
            "Materials",
            16.0,
            self.config.theme.text,
        );
        let targets = self.selected_renderers();
        let target_label = match targets.len() {
            0 => "Select parts to apply a material".to_string(),
            1 => "Applies to the selected part".to_string(),
            count => format!("Applies to {count} selected parts"),
        };
        ui.painter.text_clipped(
            x + 130.0,
            y + 15.0,
            &target_label,
            12.0,
            self.config.theme.text_dim,
            (width - 200.0).max(0.0),
        );
        let close = Rect::new(panel.right() - 32.0, y + 7.0, 24.0, 24.0);
        let close_clicked =
            interactive && ui.icon_toggle(close, icon::CLOSE, false, self.config.theme.text_dim);

        // Tabs.
        let tab_y = y + 40.0;
        let libraries = self.studio.libraries.clone();
        tab = tab.min(libraries.len());
        let mut titles = vec!["In this project"];
        titles.extend(libraries.iter().map(|library| library.title.as_str()));
        let most = ((width - 24.0 - 150.0) / titles.len() as f32 - 4.0).max(40.0);
        let mut tab_x = x + 12.0;
        for (index, title) in titles.into_iter().enumerate() {
            let tab_w = (ui.painter.text_width(title, 14.0) + 24.0).min(most);
            let rect = Rect::new(tab_x, tab_y, tab_w, 26.0);
            tab_x += tab_w + 4.0;
            if interactive && ui.list_row(rect, title, tab == index, 0.0) && tab != index {
                tab = index;
                scroll = 0.0;
            }
        }
        if libraries.is_empty() {
            let more = Rect::new(tab_x, tab_y, 110.0, 26.0);
            if interactive && ui.icon_button(more, icon::EXTENSION, "Get more…") {
                self.open_plugins();
                self.popup = Some(Popup::Plugins { browse: true, query: "materials".into(), scroll: 0.0 });
                return;
            }
            ui.tooltip(more, "Look for plugins with libraries of materials");
            tab_x += 114.0;
        }
        let library = tab.checked_sub(1).map(|index| libraries[index].clone());
        let online = library.is_some();
        let search_x = tab_x + 6.0;
        let search_rect = Rect::new(search_x, tab_y, (panel.right() - 12.0 - search_x).max(60.0), 26.0);
        let search = ui.text_field("material_browser_search", search_rect, &query);
        if search.changed {
            query = search.text;
            scroll = 0.0;
        }
        if query.is_empty() && !ui.is_focused("material_browser_search") {
            ui.painter.text_clipped(
                search_rect.x + 8.0,
                search_rect.y + 5.0,
                if online { "Search, then press Enter" } else { "Filter materials" },
                12.0,
                self.config.theme.text_dim,
                search_rect.w - 16.0,
            );
        }
        let submitted = ui.input.enter && ui.is_focused("material_browser_search");

        let grid = Rect::new(x + 12.0, y + 76.0, width - 24.0, height - 112.0);
        let tile_w = 96.0;
        let tile_h = 118.0;
        let columns = ((grid.w + 6.0) / (tile_w + 6.0)).floor().max(1.0) as usize;
        let mut clicked: Option<usize> = None;
        let mut hovered_label: Option<String> = None;

        let count = if let Some(library) = &library {
            // Enter also tries again what failed.
            let found = &self.studio.found;
            let failed = found.exhausted && found.materials.is_empty();
            if found.library.as_ref() != Some(library)
                || (submitted && (failed || found.query.as_deref() != Some(query.trim())))
            {
                self.search_materials(library, query.trim(), 0);
            }
            self.studio.found.materials.len()
        } else {
            0
        };
        let project_paths: Vec<String> = if online {
            Vec::new()
        } else {
            let filter = query.trim().to_lowercase();
            self.asset_paths(AssetKind::Material)
                .into_iter()
                .filter(|path| filter.is_empty() || path.to_lowercase().contains(&filter))
                .collect()
        };
        let items = if online { count } else { project_paths.len() };
        let rows = items.div_ceil(columns);
        let content_h = rows as f32 * (tile_h + 6.0);
        let max_scroll = (content_h - grid.h).max(0.0);
        if interactive
            && grid.contains(ui.input.mouse_x, ui.input.mouse_y)
            && ui.input.scroll != 0.0
        {
            scroll = (scroll - ui.input.scroll * 48.0).clamp(0.0, max_scroll);
            ui.wants_redraw = true;
        } else {
            scroll = scroll.clamp(0.0, max_scroll);
        }
        // Get more materials near the end.
        if let Some(library) = &library
            && !self.studio.found.searching
            && !self.studio.found.exhausted
            && count > 0
            && scroll >= max_scroll - tile_h
        {
            let query = self.studio.found.query.clone().unwrap_or_default();
            self.search_materials(library, &query, count);
        }

        let previous_clip = ui.painter.push_clip(grid);
        #[allow(clippy::needless_range_loop)] // index picks from either list
        for index in 0..items {
            let column = index % columns;
            let row = index / columns;
            let tile = Rect::new(
                grid.x + column as f32 * (tile_w + 6.0),
                grid.y + row as f32 * (tile_h + 6.0) - scroll,
                tile_w,
                tile_h,
            );
            if tile.bottom() < grid.y || tile.y > grid.bottom() {
                continue;
            }
            let hovered = interactive
                && grid.contains(ui.input.mouse_x, ui.input.mouse_y)
                && tile.contains(ui.input.mouse_x, ui.input.mouse_y);
            let key = ui::motion::key("material_tile", "", index as f32, f32::from(online as u8));
            let lit = ui.animate(key, if hovered { 1.0 } else { 0.0 }, 0.0);
            ui.painter.fill_round_rect(
                tile.shrink(-lit * 1.5),
                6.0,
                ui::mix_rgba(self.config.theme.header, self.config.theme.panel_alt, lit),
            );
            let thumb = Rect::new(tile.x + 6.0, tile.y + 6.0, tile.w - 12.0, tile.w - 12.0)
                .shrink(-lit * 2.0);
            let (name, image, tint, badge) = if let Some(library) = &library {
                let material = self.studio.found.materials[index].clone();
                self.request_material_preview(library, &material);
                let image = self.studio.found.previews.get(&material.id).cloned().flatten();
                let badge = if self
                    .studio
                    .downloading
                    .contains(&(library.plugin.clone(), material.id.clone()))
                {
                    Some("Downloading…")
                } else if self.material_in_project(&material).is_some() {
                    Some("In project")
                } else {
                    None
                };
                (material.name, image, [255, 255, 255, 255], badge)
            } else {
                let swatch = self.material_swatch(&project_paths[index]);
                (swatch.name, swatch.image, swatch.tint, None)
            };
            // Previews fade in as they arrive.
            let slot = ui::motion::key("material_preview", &name, 0.0, 0.0);
            let shown = ui.since_change(slot, u64::from(image.is_some()), 0.25);
            let tint = if image.is_some() { ui::with_alpha_scaled(tint, shown) } else { tint };
            match &image {
                Some(image) => ui.painter.draw_image(image.as_ref(), thumb, None, tint),
                None => {
                    ui.painter.fill_round_rect(thumb, 4.0, tint);
                    if online {
                        ui.icon(
                            thumb.x + thumb.w * 0.5,
                            thumb.y + thumb.h * 0.5,
                            icon::CLOUD_DOWNLOAD,
                            22.0,
                            [90, 90, 96, 200],
                        );
                    }
                }
            }
            if let Some(badge) = badge {
                let badge_rect =
                    Rect::new(thumb.x + 3.0, thumb.bottom() - 19.0, thumb.w - 6.0, 16.0);
                ui.painter.fill_round_rect(badge_rect, 3.0, [0, 0, 0, 170]);
                ui.painter.text_clipped(
                    badge_rect.x + 4.0,
                    badge_rect.y + 1.0,
                    badge,
                    11.0,
                    [235, 235, 240, 255],
                    badge_rect.w - 8.0,
                );
            }
            ui.painter.text_clipped(
                tile.x + 6.0,
                thumb.bottom() + 5.0,
                &name,
                12.0,
                self.config.theme.text,
                tile.w - 12.0,
            );
            if hovered {
                hovered_label = Some(if online {
                    let material = &self.studio.found.materials[index];
                    if material.details.is_empty() {
                        material.name.clone()
                    } else {
                        format!("{} · {}", material.name, material.details)
                    }
                } else {
                    project_paths[index].clone()
                });
                if ui.input.mouse_pressed {
                    clicked = Some(index);
                }
            }
        }
        ui.painter.set_clip_raw(previous_clip);
        ui.scroll_thumb(grid, content_h, scroll);

        if items == 0 {
            let message = if online {
                self.studio.found.status.clone()
            } else if query.trim().is_empty() {
                "No materials yet. Create one in the project browser, or get a plugin that has some.".to_string()
            } else {
                "No material of this project matches".to_string()
            };
            ui.painter.text(
                grid.x + 8.0,
                grid.y + 10.0,
                &message,
                13.0,
                self.config.theme.text_dim,
            );
        }

        // Footer: status or the hovered item.
        let footer = hovered_label.unwrap_or_else(|| {
            if online {
                self.studio.found.status.clone()
            } else {
                "Click a material to apply it. Textures tile at real-world scale on any part size."
                    .to_string()
            }
        });
        ui.painter.text_clipped(
            x + 14.0,
            panel.bottom() - 26.0,
            &footer,
            12.0,
            self.config.theme.text_dim,
            width - 28.0,
        );

        let mut keep_open = !close_clicked;
        if let Some(index) = clicked {
            if let Some(library) = &library {
                let material = self.studio.found.materials[index].clone();
                self.install_material(library, &material, targets);
            } else {
                let path = project_paths[index].clone();
                let changed = self.apply_material_to(&targets, &path);
                self.status = if changed > 0 {
                    keep_open = false;
                    format!("Applied {path} to {changed} part(s)")
                } else {
                    "Select parts first, then pick a material".to_string()
                };
            }
        }
        if interactive
            && ui.input.mouse_pressed
            && !panel.contains(ui.input.mouse_x, ui.input.mouse_y)
        {
            keep_open = false;
        }
        if keep_open {
            self.popup = Some(Popup::MaterialBrowser {
                tab,
                query,
                scroll,
            });
        }
    }

    // ---- Colour palette --------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_part_color(
        &mut self,
        ui: &mut Ui,
        x: f32,
        y: f32,
        hue: f32,
        w: f32,
        h: f32,
        interactive: bool,
    ) {
        let palette = part_palette();
        let swatch = 20.0;
        let gap = 3.0;
        let columns = 12usize;
        let rows = palette.len().div_ceil(columns);
        let width = columns as f32 * (swatch + gap) + 20.0;
        let height = rows as f32 * (swatch + gap) + 46.0;
        let panel = Rect::new(
            x.min(w - width - 6.0).max(6.0),
            y.min(h - height - 6.0).max(6.0),
            width,
            height,
        );
        ui.painter
            .fill_round_rect(panel, PANEL_RADIUS, self.config.theme.panel);
        ui.painter
            .stroke_round_rect(panel, PANEL_RADIUS, self.config.theme.border);
        ui.painter.text(
            panel.x + 10.0,
            panel.y + 8.0,
            "Part colour",
            12.0,
            self.config.theme.text_dim,
        );
        let mut chosen = None;
        for (index, color) in palette.iter().enumerate() {
            let rect = Rect::new(
                panel.x + 10.0 + (index % columns) as f32 * (swatch + gap),
                panel.y + 30.0 + (index / columns) as f32 * (swatch + gap),
                swatch,
                swatch,
            );
            let hovered = interactive && rect.contains(ui.input.mouse_x, ui.input.mouse_y);
            let key = ui::motion::key("palette", "", index as f32, 0.0);
            let lit = ui.animate(key, if hovered { 1.0 } else { 0.0 }, 0.0);
            ui.painter.fill_round_rect(rect.shrink(-lit), 4.0, *color);
            if lit > 0.01 {
                let ring = ui::with_alpha_scaled(self.config.theme.text, lit);
                ui.painter.stroke_round_rect(rect.shrink(-1.0 - lit), 5.0, ring);
            }
            if hovered {
                if ui.input.mouse_pressed {
                    chosen = Some(*color);
                }
            }
        }
        let _ = hue;
        let mut keep_open = true;
        if let Some(color) = chosen {
            self.apply_color_to_selection(color);
            keep_open = false;
        } else if interactive
            && ui.input.mouse_pressed
            && !panel.contains(ui.input.mouse_x, ui.input.mouse_y)
        {
            keep_open = false;
        }
        if keep_open {
            self.popup = Some(Popup::PartColor { x, y, hue });
        }
    }

    // ---- Ctrl+letter commands ---------------------------------------------

    /// Ctrl+R turns the selection 90° about world up, Ctrl+T tilts it 90°
    /// about the horizontal axis facing the camera, Ctrl+L flips between
    /// local and world handles.
    pub(super) fn handle_studio_command_keys(&mut self, ui: &mut Ui) {
        match ui.input.command_key {
            // Ctrl+E opens mesh editing; inside it, Ctrl+E extrudes.
            'e' if !self.mesh_edit_active() && self.selected.is_some() => {
                self.toggle_mesh_edit();
            }
            'l' => {
                self.config.layout.transform_orientation_3d =
                    match self.config.layout.transform_orientation_3d {
                        TransformOrientation3D::Local => TransformOrientation3D::World,
                        TransformOrientation3D::World => TransformOrientation3D::Local,
                    };
                self.status = match self.config.layout.transform_orientation_3d {
                    TransformOrientation3D::Local => "Local handles".to_string(),
                    TransformOrientation3D::World => "World handles".to_string(),
                };
                self.dirty = true;
            }
            key @ ('r' | 't') => {
                let world_axis = self.turn_axis(key == 't');
                let ids: Vec<u64> = self
                    .studio_selection()
                    .into_iter()
                    .filter(|id| !self.locked_ids.contains(id))
                    .collect();
                let turned = self.turn_parts_90(&ids, world_axis);
                if turned > 0 {
                    self.mark_dirty();
                    self.status = format!(
                        "{} {turned} part{} 90°",
                        if key == 'r' { "Rotated" } else { "Tilted" },
                        if turned == 1 { "" } else { "s" }
                    );
                }
            }
            _ => {}
        }
    }

    /// World up for turns, or for tilts the world horizontal axis closest
    /// to the camera's right, so T always tips parts towards the viewer.
    fn turn_axis(&self, tilt: bool) -> Vec3 {
        if !tilt {
            return Vec3::new(0.0, 1.0, 0.0);
        }
        let right = camera_right(self.viewport_camera_3d.euler);
        if right.x.abs() >= right.z.abs() {
            Vec3::new(right.x.signum(), 0.0, 0.0)
        } else {
            Vec3::new(0.0, 0.0, right.z.signum())
        }
    }

    /// Turn each part 90° about a world axis through its own pivot.
    /// Returns how many parts turned.
    fn turn_parts_90(&mut self, ids: &[u64], world_axis: Vec3) -> usize {
        let mut turned = 0;
        for &id in ids {
            let parent_rotation = self
                .scene
                .entity(id)
                .and_then(|entity| entity.parent)
                .and_then(|parent| self.entity_world_rotation_3d(parent))
                .unwrap_or_else(Mat4::identity);
            let Some(entity) = self.scene.entity_mut(id) else {
                continue;
            };
            let axis = inverse_rotation_direction_3d(parent_rotation, world_axis);
            let current = Vec3::new(entity.rotation_x, entity.rotation_y, entity.rotation_z);
            let rotated = axis_angle_3d(axis, 90.0).mul(Mat4::rotation_euler_degrees(current));
            if let Some(euler) = rotation_matrix_to_euler_xyz_degrees_3d(rotated) {
                // The scene takes the final rotation now; the screen eases
                // there. A second press mid-turn starts from the first's end.
                self.turn_animations.insert(id, TurnAnimation {
                    axis,
                    start: current,
                    started: Instant::now(),
                });
                // Show the starting pose this very frame, not the end one.
                self.turn_display.insert(id, current);
                let tidy = |value: f32| {
                    let rounded = (value * 1000.0).round() / 1000.0;
                    if rounded == 0.0 { 0.0 } else { rounded }
                };
                entity.rotation_x = tidy(euler.x);
                entity.rotation_y = tidy(euler.y);
                entity.rotation_z = tidy(euler.z);
                turned += 1;
            }
        }
        if turned > 0 {
            self.world_model_3d_cache.borrow_mut().clear();
        }
        turned
    }

    // ---- Select-tool dragger -----------------------------------------------

    /// Studio's Select-tool drag: the grabbed parts slide over whatever
    /// surface is under the cursor and rest on it, their edges snapping to
    /// the grid. R turns and T tilts them while dragging; holding Shift
    /// turns snapping off. Falls back to the ground plane when the cursor
    /// is over the sky. Returns `None` when the ray misses everything, so the
    /// caller can use the ordinary plane drag.
    pub(super) fn studio_surface_drag(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        drag: &Viewport3DDrag,
        triangle_hits: &[Viewport3DHit],
    ) -> Option<bool> {
        let dragged: HashSet<u64> = drag
            .start
            .iter()
            .flat_map(|start| std::iter::once(start.id).chain(self.descendants_of(start.id)))
            .collect();
        let ids: Vec<u64> = drag.start.iter().map(|start| start.id).collect();
        let mut changed = false;
        if !ui.has_focus() {
            for key in ui.input.typed.to_lowercase().chars() {
                if key == 'r' || key == 't' {
                    let axis = self.turn_axis(key == 't');
                    changed |= self.turn_parts_90(&ids, axis) > 0;
                }
            }
        }

        let (hit_position, normal) = match viewport_surface_hit_3d(
            triangle_hits,
            ui.input.mouse_x,
            ui.input.mouse_y,
            &dragged,
            false,
            viewport_display_scale(ui.input.display_scale),
        ) {
            Some(hit) => (hit.position, normalized_vec3(hit.normal)),
            None => {
                let (origin, direction) = viewport_mouse_ray_3d(
                    self.viewport_camera_3d,
                    area,
                    ui.input.mouse_x,
                    ui.input.mouse_y,
                );
                if direction.y.abs() < 1.0e-4 {
                    return changed.then_some(true);
                }
                let distance = -origin.y / direction.y;
                if !(0.0..=10_000.0).contains(&distance) {
                    return changed.then_some(true);
                }
                (
                    add_vec3(origin, scale_vec3(direction, distance)),
                    Vec3::new(0.0, 1.0, 0.0),
                )
            }
        };
        if !(normal.x.is_finite() && normal.y.is_finite() && normal.z.is_finite())
            || length_vec3(normal) < 0.5
        {
            return changed.then_some(true);
        }

        let primary = drag
            .start
            .iter()
            .find(|start| Some(start.id) == self.selected)
            .or_else(|| drag.start.first())?;
        let pivot_now = self
            .entity_world_model_3d(primary.id)?
            .transform_point(Vec3::ZERO);
        // The dragged geometry this frame, measured from the primary pivot.
        let support = |axis: Vec3| -> Option<f32> {
            triangle_hits
                .iter()
                .filter(|hit| dragged.contains(&hit.id))
                .flat_map(|hit| hit.world_points)
                .map(|point| dot_vec3(sub_vec3(point, pivot_now), axis))
                .min_by(f32::total_cmp)
        };
        let lift = support(normal).map_or(0.5, |lowest| -lowest);
        let mut target = add_vec3(hit_position, scale_vec3(normal, lift));

        let snap = self.config.layout.snap && !ui.input.shift;
        if snap {
            let step = self.config.layout.grid_3d.clamp(0.0001, 100_000.0);
            for axis in [
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
                Vec3::new(0.0, 0.0, 1.0),
            ] {
                if dot_vec3(axis, normal).abs() > 0.9 {
                    continue;
                }
                // Snap the low edge, so parts of any size line up with
                // grid lines rather than centring on them.
                let low = support(axis).unwrap_or(0.0);
                let along = dot_vec3(target, axis);
                let snapped = ((along + low) / step).round() * step - low;
                target = add_vec3(target, scale_vec3(axis, snapped - along));
            }
        }

        let delta = sub_vec3(target, primary.world_position);
        if !(delta.x.is_finite() && delta.y.is_finite() && delta.z.is_finite()) {
            return changed.then_some(true);
        }
        for start in &drag.start {
            if let Some(entity) = self.scene.entity_mut(start.id) {
                changed |=
                    apply_drag_position_3d(entity, start, add_vec3(start.world_position, delta));
            }
        }
        Some(changed)
    }

    // ---- Status line -----------------------------------------------------

    /// Studio-like status line for 3D scenes: tool, selection, part count,
    /// camera position and snapping, then the latest editor message.
    pub(super) fn studio_status_text(&self) -> String {
        let tool = match self.config.layout.view_tool {
            ViewTool::Select => "Select tool",
            ViewTool::Move => "Move tool",
            ViewTool::Scale => "Scale tool",
            ViewTool::Rotate => "Rotate tool",
            ViewTool::Transform => "Transform tool",
        };
        let parts = self
            .scene
            .entities
            .iter()
            .filter(|entity| {
                entity
                    .components
                    .iter()
                    .any(|component| component.label() == "MeshRenderer3D")
            })
            .count();
        let camera = self.viewport_camera_3d.position;
        let snap = if self.config.layout.snap {
            format!(
                "Snap {} / {}°",
                format_num(self.config.layout.grid_3d),
                format_num(self.config.layout.rotation_snap_3d)
            )
        } else {
            "Snap off".to_string()
        };
        format!(
            "{tool}   |   {} selected   |   {parts} parts   |   Camera {:.1}, {:.1}, {:.1}   |   {snap}   |   {}",
            self.selection_count(),
            camera.x,
            camera.y,
            camera.z,
            self.status
        )
    }

    // ---- Drag readout and hotkey help ------------------------------------

    /// The amount the active 3D drag has changed things, as Studio shows it
    /// in the top-left corner ("Move: 4.00").
    fn drag_readout(&self) -> Option<String> {
        let drag = self.viewport_3d_drag.as_ref()?;
        let start = drag
            .start
            .iter()
            .find(|start| Some(start.id) == self.selected)
            .or_else(|| drag.start.first())?;
        let entity = self.scene.entity(start.id)?;
        let moved = Vec3::new(
            entity.x - start.position.x,
            entity.y - start.position.y,
            entity.position_z - start.position.z,
        );
        Some(match drag.mode {
            Viewport3DDragMode::MoveAxis { axis, .. } => {
                let along = dot_vec3(moved, normalized_vec3(start.move_basis[axis as usize]));
                format!("Move: {}{:.2}", if along >= 0.0 { "+" } else { "" }, along)
            }
            Viewport3DDragMode::MovePlane { .. } => {
                format!(
                    "Move: {:.2}  (x {:+.2}, y {:+.2}, z {:+.2})",
                    length_vec3(moved),
                    moved.x,
                    moved.y,
                    moved.z
                )
            }
            Viewport3DDragMode::ScaleAxis { axis, .. } => {
                let before = vec3_axis(start.scale, axis);
                let after = match axis {
                    Viewport3DAxis::X => entity.scale_x,
                    Viewport3DAxis::Y => entity.scale_y,
                    Viewport3DAxis::Z => entity.scale_z,
                };
                format!(
                    "Scale: {}{:.2}",
                    if after >= before { "+" } else { "" },
                    after - before
                )
            }
            Viewport3DDragMode::ScaleUniform { .. } => {
                format!("Scale: ×{:.2}", entity.scale_x / start.scale.x.max(1.0e-6))
            }
            Viewport3DDragMode::RotateAxis { .. } => {
                let delta = Vec3::new(
                    entity.rotation_x - start.rotation.x,
                    entity.rotation_y - start.rotation.y,
                    entity.rotation_z - start.rotation.z,
                );
                let largest = [delta.x, delta.y, delta.z]
                    .into_iter()
                    .max_by(|a, b| a.abs().total_cmp(&b.abs()))
                    .unwrap_or(0.0);
                format!("Rotate: {:+.1}°", largest)
            }
        })
    }

    /// Draw the drag readout and the hotkey card over the 3D Scene view.
    pub(super) fn draw_drag_hud_3d(&mut self, ui: &mut Ui, area: Rect) {
        if ui.input.command_key == '?' {
            self.config.settings.hotkey_help = !self.config.settings.hotkey_help;
            self.dirty = true;
        }
        let Some(drag) = self.viewport_3d_drag.as_ref() else {
            return;
        };
        if let Some(readout) = self.drag_readout() {
            let width = ui.painter.text_width(&readout, 13.0) + 16.0;
            let rect = Rect::new(area.x + 8.0, area.y + 8.0, width, 22.0);
            ui.painter.fill_round_rect(rect, 4.0, [12, 14, 18, 190]);
            ui.painter.text(
                rect.x + 8.0,
                rect.y + 3.0,
                &readout,
                13.0,
                [240, 242, 246, 255],
            );
        }
        if !self.config.settings.hotkey_help {
            return;
        }
        let lines: &[(&str, &str)] = match drag.mode {
            Viewport3DDragMode::ScaleAxis { .. } => &[
                ("Ctrl", "Resize uniformly"),
                ("Shift", "Disable snapping"),
                ("F1", "Hide this help"),
            ],
            Viewport3DDragMode::RotateAxis { .. } => {
                &[("Shift", "Disable snapping"), ("F1", "Hide this help")]
            }
            _ if self.studio.body_drag && self.config.layout.view_tool == ViewTool::Select => &[
                ("R", "Rotate around up"),
                ("T", "Tilt towards you"),
                ("Shift", "Disable snapping"),
                ("Ctrl+drag", "Drag a copy"),
                ("F1", "Hide this help"),
            ],
            _ => &[
                ("Shift", "Disable snapping"),
                ("Ctrl+drag", "Drag a copy"),
                ("F1", "Hide this help"),
            ],
        };
        let row_h = 20.0;
        let key_w = 70.0;
        let width = 260.0;
        let height = lines.len() as f32 * row_h + 12.0;
        let card = Rect::new(
            area.right() - width - 10.0,
            area.bottom() - height - 10.0,
            width,
            height,
        );
        ui.painter.fill_round_rect(card, 6.0, [12, 14, 18, 200]);
        for (index, (key, text)) in lines.iter().enumerate() {
            let row_y = card.y + 6.0 + index as f32 * row_h;
            let key_rect = Rect::new(
                card.x + 8.0,
                row_y + 1.0,
                ui.painter.text_width(key, 11.0) + 10.0,
                16.0,
            );
            ui.painter.fill_round_rect(key_rect, 3.0, [58, 62, 72, 255]);
            ui.painter.text(
                key_rect.x + 5.0,
                key_rect.y + 1.0,
                key,
                11.0,
                [236, 238, 242, 255],
            );
            ui.painter.text_clipped(
                card.x + 8.0 + key_w,
                row_y + 2.0,
                text,
                12.0,
                [214, 218, 226, 255],
                width - key_w - 14.0,
            );
        }
    }
}

//! Editor Settings: a two-pane dialog with a page sidebar, search across
//! every page, and per-page reset. The dialog edits a draft copy of the
//! settings and the snapping/view preferences, and only writes it back on
//! Save, so Cancel restores everything.

use super::*;
use crate::editor::frame_pacer::FrameLimit;
use crate::editor::theme::ThemeLibrary;
use crate::editor::theme_editor::ThemePanel;
use crate::editor::ui::{mix_rgba, readable_text_color};

fn with_alpha(color: [u8; 4], alpha: u8) -> [u8; 4] {
    [color[0], color[1], color[2], alpha]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SettingsPage {
    General,
    Appearance,
    SceneView,
    Snapping,
    Camera,
    Mobile,
    Keyboard,
}

impl SettingsPage {
    const ALL: [SettingsPage; 7] = [
        SettingsPage::General,
        SettingsPage::Appearance,
        SettingsPage::SceneView,
        SettingsPage::Snapping,
        SettingsPage::Camera,
        SettingsPage::Mobile,
        SettingsPage::Keyboard,
    ];

    fn label(self) -> &'static str {
        match self {
            SettingsPage::General => "General",
            SettingsPage::Appearance => "Appearance",
            SettingsPage::SceneView => "Scene View",
            SettingsPage::Snapping => "Snapping & Transform",
            SettingsPage::Camera => "Camera",
            SettingsPage::Mobile => "Mobile Preview",
            SettingsPage::Keyboard => "Keyboard & Mouse",
        }
    }

    fn glyph(self) -> char {
        match self {
            SettingsPage::General => icon::TUNE,
            SettingsPage::Appearance => icon::PALETTE,
            SettingsPage::SceneView => icon::VIEW_IN_AR,
            SettingsPage::Snapping => icon::GRID_4X4,
            SettingsPage::Camera => icon::VIDEOCAM,
            SettingsPage::Mobile => icon::PHONE_ANDROID,
            SettingsPage::Keyboard => icon::KEYBOARD,
        }
    }

    fn blurb(self) -> &'static str {
        match self {
            SettingsPage::General => "Hints and saving.",
            SettingsPage::Appearance => "The editor's colors and font.",
            SettingsPage::SceneView => "What the Scene view shows and which bars it has.",
            SettingsPage::Snapping => {
                "How far parts move and turn per step, and how handles behave."
            }
            SettingsPage::Camera => "Fly camera speed, look and field of view.",
            SettingsPage::Mobile => "Preview the game as it would run on a phone.",
            SettingsPage::Keyboard => "Shortcuts in the 3D Scene view. Search to find one.",
        }
    }
}

/// The values the dialog edits. Copied from the config on open and written
/// back on Save.
#[derive(Clone)]
pub(super) struct SettingsDraft {
    pub settings: EditorSettings,
    pub layout: Layout,
    pub themes: ThemePanel,
    pub original_theme: Theme,
    pub page: SettingsPage,
    pub query: String,
    pub scroll: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    FrameRate,
    ShowTooltips,
    AutosaveRun,
    AutosaveBuild,
    WindowBounds,
    Theme,
    Font,
    StudioRibbon,
    HotkeyHelp,
    SmoothDrags,
    TransformHud,
    OutlineAa,
    PreviewLighting,
    ShowGrid,
    ViewGizmo,
    SceneAxes,
    Statistics,
    Pivots,
    Snap,
    MoveStep,
    RotateStep,
    Grid2d,
    Orientation,
    Pivot,
    SurfaceSnap,
    VertexSnap,
    AlignNormal,
    Sensitivity,
    Speed,
    Fov,
    InvertX,
    InvertY,
    FlyWithoutHold,
    ShiftSlows,
    TrackpadMoves,
    Orthographic,
    MobileEnabled,
    MobileOrientation,
    MobileWifi,
    MobileCellular,
    MobileLowPower,
}

#[derive(Clone, Copy)]
enum Kind {
    Toggle,
    Slider {
        min: f32,
        max: f32,
        suffix: &'static str,
    },
    Number {
        min: f32,
        max: f32,
        suffix: &'static str,
    },
    Choice(&'static [&'static str]),
    Theme,
    Font,
    Shortcut(&'static str),
}

#[derive(Clone, Copy)]
struct Row {
    page: SettingsPage,
    key: Option<Key>,
    label: &'static str,
    help: &'static str,
    kind: Kind,
}

const fn row(
    page: SettingsPage,
    key: Key,
    label: &'static str,
    help: &'static str,
    kind: Kind,
) -> Row {
    Row {
        page,
        key: Some(key),
        label,
        help,
        kind,
    }
}

const fn shortcut(keys: &'static str, label: &'static str) -> Row {
    Row {
        page: SettingsPage::Keyboard,
        key: None,
        label,
        help: "",
        kind: Kind::Shortcut(keys),
    }
}

use SettingsPage as P;

const ROWS: &[Row] = &[
    // General.
    row(
        P::General,
        Key::FrameRate,
        "Frame rate limit",
        "Display is your monitor's rate. 60 when idle.",
        Kind::Choice(FrameLimit::CHOICES),
    ),
    row(
        P::General,
        Key::ShowTooltips,
        "Show tooltips",
        "Hover hints on buttons and fields.",
        Kind::Toggle,
    ),
    row(
        P::General,
        Key::AutosaveRun,
        "Save before Play",
        "Write the scene to disk each time you press Play.",
        Kind::Toggle,
    ),
    row(
        P::General,
        Key::AutosaveBuild,
        "Save before Build",
        "Write the scene to disk before exporting a build.",
        Kind::Toggle,
    ),
    row(
        P::General,
        Key::WindowBounds,
        "Show 2D window bounds",
        "Outline the game window in 2D scenes.",
        Kind::Toggle,
    ),
    // Appearance.
    row(
        P::Appearance,
        Key::Theme,
        "Theme",
        "Pick a light or dark theme, or make your own: the button beside a name opens its colors.",
        Kind::Theme,
    ),
    row(
        P::Appearance,
        Key::Font,
        "Editor font",
        "A .ttf or .otf file. Leave empty for the bundled font.",
        Kind::Font,
    ),
    // Scene view.
    row(
        P::SceneView,
        Key::StudioRibbon,
        "3D tool strip",
        "The slim bar with tools, snap steps, parts, material, color, anchor and Play.",
        Kind::Toggle,
    ),
    row(
        P::SceneView,
        Key::HotkeyHelp,
        "Hotkey help while dragging",
        "Show the key card in the corner while you drag. F1 toggles it.",
        Kind::Toggle,
    ),
    row(
        P::SceneView,
        Key::SmoothDrags,
        "Smooth dragging",
        "Dragged parts glide to the cursor and snap steps in a few milliseconds instead of jumping.",
        Kind::Toggle,
    ),
    row(
        P::SceneView,
        Key::OutlineAa,
        "Smooth outlines",
        "Anti-alias the selection and hover outlines. Turn off for crisp, pixel-exact edges.",
        Kind::Toggle,
    ),
    row(
        P::SceneView,
        Key::TransformHud,
        "Camera hint bar",
        "The strip along the bottom of the Scene view with camera position and controls.",
        Kind::Toggle,
    ),
    row(
        P::SceneView,
        Key::PreviewLighting,
        "Preview scene lighting",
        "Light the Scene view with the scene's lights and shadows.",
        Kind::Toggle,
    ),
    row(
        P::SceneView,
        Key::ShowGrid,
        "Show grid",
        "Draw the floor grid. G toggles it.",
        Kind::Toggle,
    ),
    row(
        P::SceneView,
        Key::ViewGizmo,
        "Show view gizmo",
        "The axis widget in the Scene view's corner. Click an axis to look along it.",
        Kind::Toggle,
    ),
    row(
        P::SceneView,
        Key::SceneAxes,
        "Show world axes",
        "Draw the X and Z axis lines through the origin.",
        Kind::Toggle,
    ),
    row(
        P::SceneView,
        Key::Pivots,
        "Show pivots",
        "Mark each object's pivot point.",
        Kind::Toggle,
    ),
    row(
        P::SceneView,
        Key::Statistics,
        "Show render statistics",
        "Triangle, draw and timing counters in the corner.",
        Kind::Toggle,
    ),
    row(
        P::SceneView,
        Key::Orthographic,
        "Orthographic view",
        "Flat projection without perspective.",
        Kind::Toggle,
    ),
    // Snapping.
    row(
        P::Snapping,
        Key::Snap,
        "Snap to grid",
        "Move, scale and rotate in fixed steps. Hold Shift while dragging to ignore it.",
        Kind::Toggle,
    ),
    row(
        P::Snapping,
        Key::MoveStep,
        "Move step",
        "Distance per step when moving and scaling, in studs (world units).",
        Kind::Number {
            min: 0.0001,
            max: 100_000.0,
            suffix: "studs",
        },
    ),
    row(
        P::Snapping,
        Key::RotateStep,
        "Rotate step",
        "Angle per step on the rotate rings.",
        Kind::Number {
            min: 0.01,
            max: 360.0,
            suffix: "°",
        },
    ),
    row(
        P::Snapping,
        Key::Grid2d,
        "2D grid size",
        "Grid spacing for 2D scenes, in pixels.",
        Kind::Number {
            min: 1.0,
            max: 512.0,
            suffix: "px",
        },
    ),
    row(
        P::Snapping,
        Key::Orientation,
        "Handle orientation",
        "Local handles follow the part's rotation; World handles use the world axes. Ctrl+L switches.",
        Kind::Choice(&["Local", "World"]),
    ),
    row(
        P::Snapping,
        Key::Pivot,
        "Multi-selection pivot",
        "Turn and scale a selection about each part's pivot or the selection's centre.",
        Kind::Choice(&["Pivot", "Center"]),
    ),
    row(
        P::Snapping,
        Key::SurfaceSnap,
        "Snap handles to surfaces",
        "Move handles drop the pivot onto the surface under the cursor.",
        Kind::Toggle,
    ),
    row(
        P::Snapping,
        Key::VertexSnap,
        "Vertex snapping",
        "Surface snapping prefers the nearest corner.",
        Kind::Toggle,
    ),
    row(
        P::Snapping,
        Key::AlignNormal,
        "Align to surface",
        "Surface snapping also turns parts to face out of the surface.",
        Kind::Toggle,
    ),
    // Camera.
    row(
        P::Camera,
        Key::Speed,
        "Fly speed",
        "How fast WASD/QE flies, in studs per second. RMB + wheel changes it on the fly.",
        Kind::Slider {
            min: 0.1,
            max: 200.0,
            suffix: " st/s",
        },
    ),
    row(
        P::Camera,
        Key::Sensitivity,
        "Look sensitivity",
        "Look, orbit and pan speed.",
        Kind::Slider {
            min: 0.05,
            max: 8.0,
            suffix: "x",
        },
    ),
    row(
        P::Camera,
        Key::Fov,
        "Field of view",
        "Vertical field of view of the Scene view camera.",
        Kind::Slider {
            min: 20.0,
            max: 140.0,
            suffix: "°",
        },
    ),
    row(
        P::Camera,
        Key::ShiftSlows,
        "Shift slows the camera",
        "Hold Shift for slow, precise flying. Off makes Shift fly faster.",
        Kind::Toggle,
    ),
    row(
        P::Camera,
        Key::FlyWithoutHold,
        "Fly without holding RMB",
        "WASD/QE fly whenever the cursor is over the Scene view.",
        Kind::Toggle,
    ),
    row(
        P::Camera,
        Key::TrackpadMoves,
        "Two-finger scroll moves the view",
        "Trackpads pan 2D scenes and orbit 3D ones. Off makes them zoom, as a mouse wheel does.",
        Kind::Toggle,
    ),
    row(
        P::Camera,
        Key::InvertX,
        "Invert horizontal look",
        "Reverse left and right mouse look.",
        Kind::Toggle,
    ),
    row(
        P::Camera,
        Key::InvertY,
        "Invert vertical look",
        "Reverse up and down mouse look.",
        Kind::Toggle,
    ),
    // Mobile.
    row(
        P::Mobile,
        Key::MobileEnabled,
        "Emulate a phone",
        "Play in a phone-sized window with touch input.",
        Kind::Toggle,
    ),
    row(
        P::Mobile,
        Key::MobileOrientation,
        "Orientation",
        "How the emulated phone is held.",
        Kind::Choice(&["Portrait", "Landscape"]),
    ),
    row(
        P::Mobile,
        Key::MobileWifi,
        "Wi-Fi",
        "Report a Wi-Fi connection to the game.",
        Kind::Toggle,
    ),
    row(
        P::Mobile,
        Key::MobileCellular,
        "Cellular data",
        "Report a mobile-data connection to the game.",
        Kind::Toggle,
    ),
    row(
        P::Mobile,
        Key::MobileLowPower,
        "Low power mode",
        "Report battery saver to the game.",
        Kind::Toggle,
    ),
    // Keyboard reference.
    shortcut("RMB + WASD", "Fly the camera"),
    shortcut("Q / E", "Fly down / up, relative to the view"),
    shortcut("RMB + wheel", "Change fly speed"),
    shortcut("Alt + LMB", "Orbit around the selection"),
    shortcut("MMB", "Pan"),
    shortcut("Two-finger scroll", "Pan in 2D, orbit in 3D"),
    shortcut("Shift + two fingers", "Pan in 3D"),
    shortcut("Pinch", "Zoom (also Ctrl + two-finger scroll)"),
    shortcut("F", "Focus the selection"),
    shortcut("Home", "Frame everything"),
    shortcut("1 / Ctrl+1", "Select tool"),
    shortcut("2 / Ctrl+2", "Move tool"),
    shortcut("3 / Ctrl+3", "Scale tool"),
    shortcut("4 / Ctrl+4", "Rotate tool"),
    shortcut("5", "Transform tool"),
    shortcut("R (dragging)", "Turn the dragged part 90°"),
    shortcut("T (dragging)", "Tilt the dragged part 90°"),
    shortcut("Shift (dragging)", "Ignore snapping"),
    shortcut("Ctrl + drag", "Drag a copy"),
    shortcut("Ctrl+R", "Turn the selection 90°"),
    shortcut("Ctrl+T", "Tilt the selection 90°"),
    shortcut("Ctrl+L", "Switch local / world handles"),
    shortcut("Ctrl+D", "Duplicate"),
    shortcut("Ctrl+G", "Group"),
    shortcut("Ctrl+Shift+G", "Ungroup"),
    shortcut("L / Shift+L", "Lock selection / unlock all"),
    shortcut("H / Shift+H", "Hide selection / show all"),
    shortcut("G", "Show or hide the grid"),
    shortcut("Shift+S", "Toggle snapping"),
    shortcut("F1", "Show or hide drag help"),
    shortcut("F2", "Rename"),
    shortcut("F5 / Shift+F5", "Play / stop"),
    shortcut("Ctrl+Z / Ctrl+Y", "Undo / redo"),
    shortcut("Ctrl+S", "Save"),
    shortcut("Delete", "Delete the selection"),
];

impl SettingsDraft {
    fn bool_mut(&mut self, key: Key) -> Option<&mut bool> {
        let s = &mut self.settings;
        let l = &mut self.layout;
        Some(match key {
            Key::ShowTooltips => &mut s.show_tooltips,
            Key::AutosaveRun => &mut s.autosave_before_run,
            Key::AutosaveBuild => &mut s.autosave_before_build,
            Key::WindowBounds => &mut s.show_window_bounds,
            Key::StudioRibbon => &mut s.studio_ribbon,
            Key::HotkeyHelp => &mut s.hotkey_help,
            Key::SmoothDrags => &mut s.smooth_transform_drags,
            Key::TransformHud => &mut s.show_transform_hud,
            Key::OutlineAa => &mut s.outline_antialiasing,
            Key::PreviewLighting => &mut s.preview_lighting,
            Key::ShowGrid => &mut l.show_grid,
            Key::ViewGizmo => &mut l.show_view_gizmo_3d,
            Key::SceneAxes => &mut l.show_scene_axes_3d,
            Key::Statistics => &mut l.show_statistics_3d,
            Key::Pivots => &mut l.show_pivots_3d,
            Key::Orthographic => &mut l.viewport_orthographic_3d,
            Key::Snap => &mut l.snap,
            Key::SurfaceSnap => &mut l.surface_snap_3d,
            Key::VertexSnap => &mut l.vertex_snap_3d,
            Key::AlignNormal => &mut l.align_surface_normal_3d,
            Key::InvertX => &mut s.viewport_invert_mouse_x,
            Key::InvertY => &mut s.viewport_invert_mouse_look,
            Key::FlyWithoutHold => &mut s.viewport_fly_without_mouse_hold,
            Key::ShiftSlows => &mut s.shift_slows_camera,
            Key::TrackpadMoves => &mut s.viewport_trackpad_moves,
            Key::MobileEnabled => &mut s.mobile_emulator,
            Key::MobileWifi => &mut s.mobile_wifi,
            Key::MobileCellular => &mut s.mobile_cellular,
            Key::MobileLowPower => &mut s.mobile_low_power,
            _ => return None,
        })
    }

    fn number_mut(&mut self, key: Key) -> Option<&mut f32> {
        let s = &mut self.settings;
        let l = &mut self.layout;
        Some(match key {
            Key::MoveStep => &mut l.grid_3d,
            Key::RotateStep => &mut l.rotation_snap_3d,
            Key::Grid2d => &mut l.grid,
            Key::Sensitivity => &mut s.viewport_camera_sensitivity,
            Key::Speed => &mut s.viewport_camera_speed,
            Key::Fov => &mut s.viewport_camera_fov,
            _ => return None,
        })
    }

    fn choice(&self, key: Key) -> usize {
        match key {
            Key::Orientation => {
                usize::from(self.layout.transform_orientation_3d == TransformOrientation3D::World)
            }
            Key::Pivot => usize::from(self.layout.center_pivot_3d),
            Key::FrameRate => {
                let limit = self.settings.frame_limit();
                FrameLimit::CHOICES
                    .iter()
                    .position(|name| FrameLimit::from_setting(&name.to_ascii_lowercase()) == limit)
                    .unwrap_or(usize::MAX)
            }
            Key::MobileOrientation => usize::from(self.settings.mobile_orientation == "landscape"),
            _ => 0,
        }
    }

    fn set_choice(&mut self, key: Key, index: usize) {
        match key {
            Key::Orientation => {
                self.layout.transform_orientation_3d = if index == 1 {
                    TransformOrientation3D::World
                } else {
                    TransformOrientation3D::Local
                }
            }
            Key::Pivot => self.layout.center_pivot_3d = index == 1,
            Key::FrameRate => {
                if let Some(name) = FrameLimit::CHOICES.get(index) {
                    self.settings.max_frame_rate = name.to_ascii_lowercase();
                }
            }
            Key::MobileOrientation => {
                self.settings.mobile_orientation =
                    if index == 1 { "landscape" } else { "portrait" }.to_string()
            }
            _ => {}
        }
    }

    /// Put every setting on `page` back to its default.
    fn reset_page(&mut self, page: SettingsPage) {
        let defaults = SettingsDraft {
            settings: EditorSettings::default(),
            layout: Layout::default(),
            themes: self.themes.clone(),
            original_theme: self.original_theme.clone(),
            page,
            query: String::new(),
            scroll: 0.0,
        };
        for row in ROWS.iter().filter(|row| row.page == page) {
            let Some(key) = row.key else { continue };
            let mut source = defaults.clone();
            if let (Some(target), Some(value)) = (self.bool_mut(key), source.bool_mut(key)) {
                *target = *value;
            }
            if let (Some(target), Some(value)) = (self.number_mut(key), source.number_mut(key)) {
                *target = *value;
            }
            if matches!(row.kind, Kind::Choice(_)) {
                self.set_choice(key, defaults.choice(key));
            }
            match key {
                Key::Theme => {
                    // The user's own themes stay.
                    self.themes.library.follow_system = false;
                    self.themes.library.choose(&defaults.settings.theme_name);
                }
                Key::Font => self.settings.font_path.clear(),
                _ => {}
            }
        }
    }
}

fn row_height(row: &Row, themes: &ThemePanel, width: f32) -> f32 {
    match row.kind {
        Kind::Theme => 48.0 + themes.gallery_height(width - 16.0),
        Kind::Font => 62.0,
        Kind::Shortcut(_) => 30.0,
        _ => 48.0,
    }
}

fn matches_query(row: &Row, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    let shortcut = match row.kind {
        Kind::Shortcut(keys) => keys,
        _ => "",
    };
    [row.label, row.help, shortcut, row.page.label()]
        .iter()
        .any(|text| text.to_lowercase().contains(&query))
}

impl EditorApp {
    pub(super) fn open_editor_settings(&mut self) {
        let mut settings = self.config.settings.clone();
        // The emulator dialog owns mobile state too; keep the draft current.
        settings.mobile_orientation = self.config.settings.mobile_orientation.clone();
        self.focus = Some("settings_search".to_string());
        self.edit_buffer = String::new();
        self.edit_cursor = 0;
        self.edit_selection_anchor = None;
        self.popup = Some(Popup::EditorSettings {
            draft: Box::new(SettingsDraft {
                settings,
                layout: self.config.layout.clone(),
                themes: ThemePanel::new(
                    ThemeLibrary::from_config(&self.config),
                    self.config.recent_colors.clone(),
                ),
                original_theme: self.config.theme.clone(),
                page: SettingsPage::General,
                query: String::new(),
                scroll: 0.0,
            }),
        });
    }

    /// Write the draft back. Returns an error message when the font fails
    /// to load, leaving the dialog open.
    fn apply_settings_draft(&mut self, draft: &SettingsDraft) -> Result<(), String> {
        let font_path = draft.settings.font_path.trim().to_string();
        if self.config.settings.font_path != font_path {
            let loaded = if font_path.is_empty() {
                super::ui::load_fonts()
            } else {
                super::ui::load_fonts_from_path(Some(Path::new(&font_path)))
            };
            loaded?;
            self.font_reload_request = Some(font_path.clone());
        }
        let mut settings = draft.settings.clone();
        settings.font_path = font_path;
        settings.viewport_camera_sensitivity =
            settings.viewport_camera_sensitivity.clamp(0.05, 8.0);
        settings.viewport_camera_speed = settings.viewport_camera_speed.clamp(0.1, 1_000.0);
        settings.viewport_camera_fov = settings.viewport_camera_fov.clamp(20.0, 140.0);
        self.config.settings = settings;

        let layout = &draft.layout;
        let target = &mut self.config.layout;
        target.show_grid = layout.show_grid;
        target.show_view_gizmo_3d = layout.show_view_gizmo_3d;
        target.show_scene_axes_3d = layout.show_scene_axes_3d;
        target.show_statistics_3d = layout.show_statistics_3d;
        target.show_pivots_3d = layout.show_pivots_3d;
        target.viewport_orthographic_3d = layout.viewport_orthographic_3d;
        target.snap = layout.snap;
        target.grid_3d = layout.grid_3d.clamp(0.0001, 100_000.0);
        target.rotation_snap_3d = layout.rotation_snap_3d.abs().clamp(0.01, 360.0);
        target.grid = layout.grid.clamp(1.0, 512.0);
        target.transform_orientation_3d = layout.transform_orientation_3d;
        target.center_pivot_3d = layout.center_pivot_3d;
        target.surface_snap_3d = layout.surface_snap_3d;
        target.vertex_snap_3d = layout.vertex_snap_3d;
        target.align_surface_normal_3d = layout.align_surface_normal_3d;

        self.config.recent_colors = draft.themes.recent.clone();
        draft.themes.library.store(&mut self.config);
        self.dirty = true;
        self.status = "Saved editor settings".to_string();
        Ok(())
    }

    pub(super) fn draw_editor_settings(
        &mut self,
        ui: &mut Ui,
        mut draft: Box<SettingsDraft>,
        w: f32,
        h: f32,
        interactive: bool,
    ) {
        if draft.themes.is_editing() {
            // Nothing dims the editor, which shows the theme as it changes.
            draft.themes.draw_editor(ui, w, h, interactive);
            self.config.theme = draft.themes.theme();
            self.popup = Some(Popup::EditorSettings { draft });
            return;
        }
        let menu = draft.themes.has_menu();
        // Escape in a field only leaves the field.
        let typing = ui.has_focus();
        let input = ui.input.clone();
        if menu {
            // The open menu takes every click.
            ui.input = ui::FrameInput { mouse_x: -1.0e6, mouse_y: -1.0e6, ..Default::default() };
        }
        let theme = self.config.theme.clone();
        ui.painter.fill_rect(Rect::new(0.0, 0.0, w, h), ui::SCRIM);
        let width = (w - 24.0).clamp(520.0, 940.0);
        let height = (h - 24.0).clamp(396.0, 680.0);
        let panel = Rect::new((w - width) * 0.5, (h - height) * 0.5, width, height);
        ui.shadow(panel);
        ui.painter.fill_round_rect(panel, PANEL_RADIUS, theme.panel);
        ui.painter
            .stroke_round_rect(panel, PANEL_RADIUS, theme.border);

        // Sidebar.
        let sidebar = Rect::new(panel.x, panel.y, 200.0, panel.h);
        ui.painter
            .fill_round_rect(sidebar, PANEL_RADIUS, theme.panel_alt);
        ui.painter.fill_rect(
            Rect::new(sidebar.right() - 1.0, panel.y, 1.0, panel.h),
            theme.border,
        );
        ui.icon(
            sidebar.x + 22.0,
            sidebar.y + 24.0,
            icon::SETTINGS,
            17.0,
            theme.accent,
        );
        ui.painter.text(
            sidebar.x + 38.0,
            sidebar.y + 15.0,
            "Settings",
            16.0,
            theme.text,
        );
        let search = Rect::new(
            sidebar.x + 12.0,
            sidebar.y + 46.0,
            sidebar.w - 24.0,
            FIELD_H + 2.0,
        );
        let response = ui.search_field("settings_search", search, &draft.query, "Search settings");
        if response.changed {
            draft.query = response.text;
            draft.scroll = 0.0;
        }
        let searching = !draft.query.trim().is_empty();
        let mut page_y = search.bottom() + 12.0;
        for page in SettingsPage::ALL {
            let rect = Rect::new(sidebar.x + 8.0, page_y, sidebar.w - 16.0, 30.0);
            let selected = !searching && draft.page == page;
            let hits = if searching {
                ROWS.iter()
                    .filter(|row| row.page == page && matches_query(row, &draft.query))
                    .count()
            } else {
                0
            };
            if interactive && ui.list_row(rect, "", selected, 0.0) {
                draft.page = page;
                draft.query.clear();
                draft.scroll = 0.0;
                ui.clear_focus();
            }
            let color = if selected {
                readable_text_color(theme.button_active, theme.text)
            } else if searching && hits > 0 {
                theme.text
            } else if searching {
                theme.text_dim
            } else {
                mix_rgba(theme.text_dim, theme.text, 0.6)
            };
            ui.icon(rect.x + 16.0, rect.y + 15.0, page.glyph(), 16.0, color);
            ui.painter.text_clipped(
                rect.x + 32.0,
                rect.y + 7.0,
                page.label(),
                13.0,
                color,
                rect.w - 58.0,
            );
            if hits > 0 {
                let count = hits.to_string();
                let chip_w = ui.painter.text_width(&count, 11.0) + 10.0;
                let chip = Rect::new(rect.right() - chip_w - 6.0, rect.y + 7.0, chip_w, 16.0);
                ui.painter
                    .fill_round_rect(chip, 8.0, with_alpha(theme.accent, 200));
                ui.painter.text(
                    chip.x + 5.0,
                    chip.y + 1.0,
                    &count,
                    11.0,
                    readable_text_color(theme.accent, [255; 4]),
                );
            }
            page_y += 32.0;
        }

        // Content header. Another page fades in.
        let slot = ui::motion::key("settings_page", "", 0.0, 0.0);
        let shown = ui.since_change(slot, if searching { u64::MAX } else { draft.page as u64 }, 0.2);
        let page_fade = ui.painter.set_fade(ui.painter.fade() * shown);
        let content = Rect::new(
            sidebar.right() + 20.0,
            panel.y + 16.0 + (1.0 - shown) * 8.0,
            panel.right() - sidebar.right() - 40.0,
            panel.h - 72.0,
        );
        let (title, blurb) = if searching {
            (
                "Search results".to_string(),
                format!("Settings matching \"{}\".", draft.query.trim()),
            )
        } else {
            (
                draft.page.label().to_string(),
                draft.page.blurb().to_string(),
            )
        };
        ui.painter
            .text(content.x, content.y, &title, 18.0, theme.text);
        ui.painter.text_clipped(
            content.x,
            content.y + 26.0,
            &blurb,
            12.0,
            theme.text_dim,
            content.w - 120.0,
        );
        if !searching && draft.page != SettingsPage::Keyboard {
            let reset = Rect::new(content.right() - 108.0, content.y + 2.0, 108.0, 26.0);
            if interactive && ui.button(reset, "Reset page") {
                let page = draft.page;
                draft.reset_page(page);
                ui.clear_focus();
            }
            ui.tooltip(reset, "Put every setting on this page back to its default");
        }

        // Rows.
        let list = Rect::new(
            content.x,
            content.y + 52.0,
            content.w,
            content.bottom() - content.y - 52.0,
        );
        let rows: Vec<Row> = ROWS
            .iter()
            .filter(|row| {
                if searching {
                    matches_query(row, &draft.query)
                } else {
                    row.page == draft.page
                }
            })
            .copied()
            .collect();
        let mut total = 0.0;
        let mut previous_page = None;
        for row in &rows {
            if searching && previous_page != Some(row.page) {
                total += 26.0;
                previous_page = Some(row.page);
            }
            total += row_height(row, &draft.themes, list.w);
        }
        if list.contains(ui.input.mouse_x, ui.input.mouse_y) && ui.input.scroll != 0.0 {
            draft.scroll -= ui.input.scroll * 40.0;
        }
        draft.scroll = draft.scroll.clamp(0.0, (total - list.h).max(0.0));

        let previous_clip = ui.painter.push_clip(list);
        ui.set_input_clip(list);
        let mut y = list.y - draft.scroll;
        let mut previous_page = None;
        if rows.is_empty() {
            ui.painter.text(
                list.x,
                list.y + 8.0,
                "No settings match. Try another word, such as snap, theme or autosave.",
                13.0,
                theme.text_dim,
            );
        }
        for row in rows {
            if searching && previous_page != Some(row.page) {
                ui.icon(list.x + 8.0, y + 13.0, row.page.glyph(), 14.0, theme.accent);
                ui.painter
                    .text(list.x + 22.0, y + 5.0, row.page.label(), 12.0, theme.accent);
                y += 26.0;
                previous_page = Some(row.page);
            }
            let row_h = row_height(&row, &draft.themes, list.w);
            if y + row_h >= list.y && y <= list.bottom() {
                self.draw_settings_row(
                    ui,
                    &mut draft,
                    row,
                    Rect::new(list.x, y, list.w, row_h),
                    list,
                    interactive && !menu,
                );
            }
            y += row_h;
        }
        ui.reset_input_clip();
        ui.painter.set_clip_raw(previous_clip);
        ui.scroll_thumb(Rect::new(list.x, list.y, list.w + 12.0, list.h), total, draft.scroll);

        ui.painter.set_fade(page_fade);

        // Footer.
        let footer_y = panel.bottom() - 44.0;
        ui.painter.fill_rect(
            Rect::new(
                sidebar.right(),
                footer_y - 8.0,
                panel.right() - sidebar.right(),
                1.0,
            ),
            theme.border,
        );
        let save = Rect::new(panel.right() - 106.0, footer_y, 92.0, 28.0);
        let cancel = Rect::new(panel.right() - 206.0, footer_y, 92.0, 28.0);
        let save_clicked = interactive && ui.primary_button(save, "Save");
        let cancel_clicked =
            interactive && (ui.button(cancel, "Cancel") || (ui.input.escape && !typing));
        self.config.theme = draft.themes.theme();
        if menu {
            ui.input = input;
        }
        draft.themes.draw_menu(ui, w, h);
        if menu {
            self.popup = Some(Popup::EditorSettings { draft });
            return;
        }
        if save_clicked {
            match self.apply_settings_draft(&draft) {
                Ok(()) => return,
                Err(error) => self.status = error,
            }
        } else if cancel_clicked {
            self.config.theme = draft.original_theme.clone();
            return;
        } else if ui.input.escape && typing {
            ui.clear_focus();
        }
        self.popup = Some(Popup::EditorSettings { draft });
    }

    fn draw_settings_row(
        &mut self,
        ui: &mut Ui,
        draft: &mut SettingsDraft,
        row: Row,
        rect: Rect,
        view: Rect,
        interactive: bool,
    ) {
        let theme = self.config.theme.clone();
        if !matches!(row.kind, Kind::Theme) {
            let over = ui.hovered(rect);
            let color = with_alpha(theme.panel_alt, 150);
            ui.highlight("settings_row", row.label, rect.shrink(1.0), 5.0, color, over);
        }
        // Choices are as wide as their names need.
        let mut control_w = 230.0_f32.min(rect.w * 0.45);
        if let Kind::Choice(options) = row.kind {
            let widths = options.iter().map(|option| ui.painter.text_width(option, 13.0) + 18.0);
            control_w = control_w.max(widths.sum());
        }
        let control_x = rect.right() - control_w - 8.0;
        if let Kind::Shortcut(keys) = row.kind {
            ui.painter.text_clipped(
                rect.x + 8.0,
                rect.y + 7.0,
                row.label,
                13.0,
                theme.text,
                control_x - rect.x - 16.0,
            );
            // Key chips, right-aligned, one per "+"-free token group.
            let mut x = rect.right() - 8.0;
            for chip_text in keys.split(" / ").collect::<Vec<_>>().into_iter().rev() {
                let chip_w = ui.painter.text_width(chip_text, 11.0) + 12.0;
                x -= chip_w;
                let chip = Rect::new(x, rect.y + 6.0, chip_w, 18.0);
                ui.painter.fill_round_rect(chip, 4.0, theme.panel_alt);
                ui.painter.stroke_round_rect(chip, 4.0, theme.border);
                ui.painter
                    .text(chip.x + 6.0, chip.y + 2.0, chip_text, 11.0, theme.text);
                x -= 6.0;
            }
            return;
        }
        let text_w = match row.kind {
            Kind::Theme | Kind::Font => rect.w - 16.0,
            _ => control_x - rect.x - 16.0,
        };
        ui.painter.text_clipped(
            rect.x + 8.0,
            rect.y + 7.0,
            row.label,
            13.0,
            theme.text,
            text_w,
        );
        ui.painter.text_clipped(
            rect.x + 8.0,
            rect.y + 25.0,
            row.help,
            11.0,
            theme.text_dim,
            text_w,
        );
        let Some(key) = row.key else { return };
        let centre_y = rect.y + rect.h * 0.5;
        match row.kind {
            Kind::Toggle => {
                let value = draft.bool_mut(key).map(|value| *value).unwrap_or(false);
                let toggle = Rect::new(rect.right() - 46.0, centre_y - 10.0, 38.0, 20.0);
                let row_clicked = interactive
                    && ui.hovered(rect)
                    && ui.input.mouse_pressed
                    && !ui.hovered(toggle);
                if let Some(next) = ui.switch(toggle, value)
                    && let Some(target) = draft.bool_mut(key)
                {
                    *target = next;
                } else if row_clicked && let Some(target) = draft.bool_mut(key) {
                    *target = !value;
                }
            }
            Kind::Slider { min, max, suffix } => {
                let value = draft.number_mut(key).map(|value| *value).unwrap_or(min);
                let slider = Rect::new(control_x, centre_y - 9.0, control_w - 70.0, 18.0);
                if interactive
                    && let Some(next) = ui.slider(slider, value, min, max)
                    && let Some(target) = draft.number_mut(key)
                {
                    *target = next;
                }
                ui.painter.text_clipped(
                    slider.right() + 10.0,
                    centre_y - 8.0,
                    &format!("{}{suffix}", format_num(value)),
                    12.0,
                    theme.text_dim,
                    60.0,
                );
            }
            Kind::Number { min, max, suffix } => {
                let value = draft.number_mut(key).map(|value| *value).unwrap_or(min);
                let field = Rect::new(
                    rect.right() - 150.0,
                    centre_y - FIELD_H * 0.5,
                    90.0,
                    FIELD_H,
                );
                let response =
                    ui.text_field(&format!("settings_{key:?}"), field, &format_num(value));
                if response.changed
                    && let Ok(next) = response.text.trim().parse::<f32>()
                    && next.is_finite()
                    && let Some(target) = draft.number_mut(key)
                {
                    *target = next.abs().clamp(min, max);
                }
                ui.painter.text(
                    field.right() + 8.0,
                    centre_y - 8.0,
                    suffix,
                    12.0,
                    theme.text_dim,
                );
            }
            Kind::Choice(options) => {
                let current = draft.choice(key);
                let area = Rect::new(control_x, centre_y - 13.0, control_w, 26.0);
                if let Some(index) = ui.segmented(area, options, current).filter(|_| interactive) {
                    draft.set_choice(key, index);
                }
            }
            Kind::Theme => {
                let area = Rect::new(rect.x + 8.0, rect.y + 44.0, rect.w - 16.0, rect.h - 48.0);
                draft.themes.draw_gallery(ui, area, view, interactive);
            }
            Kind::Font => {
                let y = rect.y + 40.0;
                let field = Rect::new(
                    rect.x + 8.0,
                    y,
                    rect.w - 16.0 - 84.0 - FIELD_H - 8.0,
                    FIELD_H,
                );
                let response = ui.text_field("editor_font_path", field, &draft.settings.font_path);
                if response.changed {
                    draft.settings.font_path = response.text;
                }
                let browse = Rect::new(field.right() + 4.0, y, 84.0, FIELD_H);
                if interactive
                    && ui.button(browse, "Browse…")
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("Font files", &["ttf", "otf"])
                        .pick_file()
                {
                    draft.settings.font_path = path.to_string_lossy().into_owned();
                    ui.clear_focus();
                }
                let reset = Rect::new(browse.right() + 4.0, y, FIELD_H, FIELD_H);
                if interactive && ui.icon_toggle(reset, icon::RESTART_ALT, false, theme.text_dim) {
                    draft.settings.font_path.clear();
                    ui.clear_focus();
                }
                ui.tooltip(reset, "Use the bundled editor font");
            }
            Kind::Shortcut(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_row_reads_and_writes_its_value() {
        let mut draft = SettingsDraft {
            settings: EditorSettings::default(),
            layout: Layout::default(),
            themes: ThemePanel::new(ThemeLibrary::from_config(&EditorConfig::default()), Vec::new()),
            original_theme: Theme::default(),
            page: SettingsPage::General,
            query: String::new(),
            scroll: 0.0,
        };
        for row in ROWS {
            let Some(key) = row.key else { continue };
            match row.kind {
                Kind::Toggle => assert!(draft.bool_mut(key).is_some(), "{key:?} has no bool"),
                Kind::Slider { .. } | Kind::Number { .. } => {
                    assert!(draft.number_mut(key).is_some(), "{key:?} has no number")
                }
                Kind::Choice(options) => {
                    draft.set_choice(key, options.len() - 1);
                    assert_eq!(draft.choice(key), options.len() - 1, "{key:?}");
                }
                _ => {}
            }
        }
        // Reset puts a page back to defaults.
        draft.settings.shift_slows_camera = false;
        draft.settings.viewport_camera_speed = 99.0;
        draft.reset_page(SettingsPage::Camera);
        assert!(draft.settings.shift_slows_camera);
        assert_eq!(
            draft.settings.viewport_camera_speed,
            EditorSettings::default().viewport_camera_speed
        );
        // The Appearance page goes back to the first theme and keeps the rest.
        let named = theme::NamedTheme { name: "Mine".into(), theme: Theme::default() };
        draft.themes.library.add(named);
        draft.themes.library.choose("custom:Mine");
        draft.reset_page(SettingsPage::Appearance);
        assert_eq!(draft.themes.library.active, "dark_plus");
        assert_eq!(draft.themes.library.customs.len(), 1);
        // Search finds shortcuts by key and by description.
        let hits: Vec<_> = ROWS
            .iter()
            .filter(|row| matches_query(row, "ctrl+r"))
            .collect();
        assert!(hits.iter().any(|row| row.label == "Turn the selection 90°"));
        assert!(ROWS.iter().any(|row| matches_query(row, "fly speed")));
    }
}

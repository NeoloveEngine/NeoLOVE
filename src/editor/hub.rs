use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use winit::dpi::LogicalSize;
use winit::event::{
    ElementState, Event, KeyboardInput, MouseButton, VirtualKeyCode, WindowEvent,
};
use winit::event_loop::{ControlFlow, EventLoop};
use winit::window::Window;

use super::app::{self, EditorConfig};
use super::language_icon::LanguageIcons;
use crate::language_tools::{LanguageTools, State};
use super::ui::{
    self, Fonts, INSET_RADIUS, PANEL_RADIUS, Rect, Rgba, SCRIM, Theme, Ui, icon,
};
use super::{
    EditorFrameBuffer, EditorSurface, PendingInput, RecentProject, FramePacer,
    editor_surface_dimensions, load_recent_projects, present_editor_frame, record_recent_project,
};

const HUB_W: f64 = 940.0;
const HUB_H: f64 = 620.0;
const HUB_MIN_W: f64 = 560.0;
const HUB_MIN_H: f64 = 620.0;

/// Onboarding card layout: distance from the card top to the language list, and
/// the vertical step between language rows.
const ONBOARDING_LANGUAGES_TOP: f32 = 192.0;
const ONBOARDING_ROW_STEP: f32 = 34.0;

fn load_hub_fonts(config: &EditorConfig) -> Result<Fonts, String> {
    let configured_font = config.settings.font_path.trim();
    if configured_font.is_empty() {
        return ui::load_fonts();
    }
    let path = PathBuf::from(configured_font);
    ui::load_fonts_from_path(Some(&path)).or_else(|error| {
        eprintln!("warning: {error}; falling back to bundled editor font");
        ui::load_fonts()
    })
}

pub fn run_hub() -> Result<(), String> {
    let config_path = app::global_config_path();
    let config = app::load_config(&config_path);
    let mut fonts = load_hub_fonts(&config)?;
    let mut hub = HubApp::new(config, config_path);

    let event_loop = EventLoop::new();
    let window_builder = super::editor_window_builder()
        .with_title("NeoLOVE Hub")
        .with_inner_size(LogicalSize::new(HUB_W, HUB_H))
        .with_min_inner_size(LogicalSize::new(HUB_MIN_W, HUB_MIN_H));
    let window = window_builder
        .build(&event_loop)
        .map_err(|error| format!("failed to create Hub window: {error}"))?;
    #[cfg(target_os = "macos")]
    super::prepare_mac_app(&window);

    let window=std::sync::Arc::new(window);
    let mut surface=EditorSurface::new(&event_loop,window.clone());

    let mut input = PendingInput::default();
    let mut frame_buffer = EditorFrameBuffer::default();
    let mut redraw_pending = false;
    let mut pacer = FramePacer::new(Instant::now());
    window.request_redraw();

    event_loop.run(move |event, _target, control_flow| {
        *control_flow = ControlFlow::Wait;
        #[cfg(target_os = "macos")]
        if matches!(event, Event::NewEvents(winit::event::StartCause::Init)) {
            crate::macos::set_dock_icon(crate::desktop_icon::LOGO_PNG);
        }

        match event {
            Event::WindowEvent { event, .. } => {
                pacer.wake(Instant::now());
                handle_hub_event(
                    event,
                    &window,
                    &mut input,
                    &mut redraw_pending,
                    control_flow,
                );
            }
            Event::MainEventsCleared => {
                if redraw_pending && pacer.due(Instant::now()) {
                    redraw_pending = false;
                    window.request_redraw();
                }
            }
            Event::RedrawRequested(_) => {
                let started = Instant::now();
                match redraw_hub(
                    &window,
                    &mut surface,
                    &mut frame_buffer,
                    &mut hub,
                    &mut input,
                    &fonts,
                ) {
                    Ok(wants_redraw) => redraw_pending |= wants_redraw,
                    Err(error) => {
                        eprintln!("Hub render error: {error}");
                        *control_flow = ControlFlow::Exit;
                        return;
                    }
                }

                if hub.take_font_reload_request() {
                    match load_hub_fonts(&hub.config) {
                        Ok(next_fonts) => {
                            fonts = next_fonts;
                            redraw_pending = true;
                        }
                        Err(error) => {
                            hub.status = error;
                            redraw_pending = true;
                        }
                    }
                }

                if let Some(project) = hub.take_launch_project() {
                    match launch_editor(&project) {
                        Ok(()) => *control_flow = ControlFlow::Exit,
                        Err(error) => {
                            hub.status = error;
                            redraw_pending = true;
                        }
                    }
                }

                if hub.should_quit {
                    *control_flow = ControlFlow::Exit;
                }
                pacer.follow_display(&window, hub.config.settings.frame_limit());
                pacer.drawn(started, Instant::now(), redraw_pending);
            }
            _ => {}
        }
        if *control_flow != ControlFlow::Exit && redraw_pending {
            *control_flow = ControlFlow::WaitUntil(pacer.next_frame());
        }
    });
}

pub(super) struct HubApp {
    onboarding: bool,
    config: EditorConfig,
    config_path: PathBuf,
    project_name: String,
    project_kind: crate::ProjectKind,
    language: crate::ProjectLanguage,
    /// Set by the dropdown's **Random** row: the language stays a surprise
    /// until Create Project rolls it, so `language` is ignored until then.
    language_random: bool,
    /// The anchor rect of the language field while its dropdown is open.
    language_menu: Option<Rect>,
    icons: LanguageIcons,
    tools: LanguageTools,
    /// A language picked before it was known whether it needs a download.
    wanted: Option<crate::ProjectLanguage>,
    git: bool,
    parent_dir: String,
    status: String,
    recents: Vec<RecentProject>,
    settings: Option<SettingsDraft>,
    focus: Option<String>,
    edit_buffer: String,
    edit_cursor: usize,
    edit_selection_anchor: Option<usize>,
    pointer_capture: Option<String>,
    reload_fonts: bool,
    launch_project: Option<PathBuf>,
    should_quit: bool,
}

#[derive(Clone)]
struct SettingsDraft {
    theme_name: String,
    font_path: String,
    show_tooltips: bool,
    show_window_bounds: bool,
    show_transform_hud: bool,
    autosave_before_run: bool,
    autosave_before_build: bool,
}

impl SettingsDraft {
    fn from_config(config: &EditorConfig) -> Self {
        Self {
            theme_name: config.settings.theme_name.clone(),
            font_path: config.settings.font_path.clone(),
            show_tooltips: config.settings.show_tooltips,
            show_window_bounds: config.settings.show_window_bounds,
            show_transform_hud: config.settings.show_transform_hud,
            autosave_before_run: config.settings.autosave_before_run,
            autosave_before_build: config.settings.autosave_before_build,
        }
    }
}

impl HubApp {
    pub(super) fn new(config: EditorConfig, config_path: PathBuf) -> Self {
        let language =
            crate::ProjectLanguage::parse(&config.onboarding.default_language).unwrap_or_default();
        let parent_dir = if config.onboarding.projects_dir.trim().is_empty() {
            default_projects_dir().to_string_lossy().to_string()
        } else {
            config.onboarding.projects_dir.clone()
        };
        Self {
            onboarding: !config.onboarding.completed,
            config,
            config_path,
            project_name: "my-game".to_string(),
            project_kind: crate::ProjectKind::TwoD,
            language,
            language_random: false,
            language_menu: None,
            icons: LanguageIcons::default(),
            tools: LanguageTools::new(&crate::ProjectLanguage::ALL),
            wanted: None,
            git: false,
            parent_dir,
            status: String::new(),
            recents: load_recent_projects(),
            settings: None,
            focus: None,
            edit_buffer: String::new(),
            edit_cursor: 0,
            edit_selection_anchor: None,
            pointer_capture: None,
            reload_fonts: false,
            launch_project: None,
            should_quit: false,
        }
    }

    pub(super) fn frame(&mut self, ui: &mut Ui) {
        let w = ui.painter.width();
        let h = ui.painter.height();
        let screen = ui::motion::key("hub_screen", "", 0.0, 0.0);
        let shown = ui.since_change(screen, u64::from(self.onboarding), 0.2);
        // Under the fading screen, not whatever the last frame left there.
        ui.painter.clear(ui.theme.viewport_bg);
        let fade = ui.painter.set_fade(shown);
        ui.wants_redraw |= self.tools.poll();
        self.get_wanted_language();
        self.screen(ui, w, h);
        ui.painter.set_fade(fade);
        if self.config.settings.show_tooltips {
            ui.draw_tooltip();
        }
    }

    /// Picks a language, and downloads what it needs if the computer lacks it.
    fn pick_language(&mut self, language: crate::ProjectLanguage) {
        self.language = language;
        self.wanted = Some(language);
        self.get_wanted_language();
    }

    fn get_wanted_language(&mut self) {
        let Some(language) = self.wanted else {
            return;
        };
        if self.tools.state(language) == State::Checking {
            return;
        }
        self.wanted = None;
        if let Err(error) = self.tools.get(language) {
            self.status = error;
        }
    }

    /// What is being downloaded, along the bottom, with a button to stop it.
    fn draw_download_bar(&mut self, ui: &mut Ui, w: f32, h: f32) {
        let language = std::iter::once(self.language)
            .chain(crate::ProjectLanguage::ALL)
            .find(|language| matches!(self.tools.state(*language), State::Downloading(..)));
        let shown = ui.animate(
            ui::motion::key("hub_download_shown", "", 0.0, 0.0),
            if language.is_some() { 1.0 } else { 0.0 },
            0.0,
        );
        let Some(language) = language else {
            return;
        };
        let state = self.tools.state(language);
        let up = if self.status.is_empty() { 40.0 } else { 74.0 };
        let bar = Rect::new(18.0, h - up * shown, w - 36.0, 28.0);
        let fade = ui.painter.set_fade(shown);
        ui.painter.fill_round_rect(bar, INSET_RADIUS, ui.theme.panel_alt);
        let key = ui::motion::key("hub_download", language.label(), 0.0, 0.0);
        let done = ui.animate(key, state.fraction(), 0.0);
        let track = Rect::new(bar.x + 1.0, bar.bottom() - 4.0, bar.w - 2.0, 3.0);
        ui.painter.fill_round_rect(track, 1.5, ui.theme.border);
        let filled = Rect::new(track.x, track.y, track.w * done, track.h);
        ui.painter.fill_round_rect(filled, 1.5, ui.theme.accent);
        ui.painter.stroke_round_rect(bar, INSET_RADIUS, ui.theme.border);
        ui.painter.text_clipped(
            bar.x + 10.0,
            bar.y + 5.0,
            &state.progress_text(language).unwrap_or_default(),
            13.0,
            ui.theme.text,
            bar.w - 50.0,
        );
        let stop = Rect::new(bar.right() - 26.0, bar.y + 1.0, 24.0, 23.0);
        ui.tooltip(stop, "Cancel the download");
        if ui.icon_toggle(stop, icon::CLOSE, false, ui.theme.text_dim) {
            self.tools.cancel(language);
        }
        ui.painter.set_fade(fade);
    }

    fn screen(&mut self, ui: &mut Ui, w: f32, h: f32) {
        if self.onboarding {
            self.draw_onboarding(ui, w, h);
            return;
        }
        let compact = w < 760.0;
        let modal_open = self.settings.is_some();
        // Sampled before the panels run: a dropdown opened by this frame's
        // click must not read that same click as a dismissal.
        let menu_open = self.language_menu.is_some();
        // Both the settings modal and the language dropdown swallow input
        // meant for the widgets they cover.
        let blocked = modal_open || menu_open;
        let panel = ui.theme.panel;
        let panel_alt = ui.theme.panel_alt;
        let line = ui.theme.border;
        let accent = ui.theme.accent;


        if blocked {
            ui.set_input_clip(Rect::new(-1.0, -1.0, 0.0, 0.0));
        }

        ui.painter
            .text(24.0, 22.0, "NeoLOVE Hub", 22.0, ui.theme.text);
        ui.painter
            .text(26.0, 50.0, "Projects", 13.0, ui.theme.text_dim);
        if ui.button(
            Rect::new((w - 350.0).max(210.0), 24.0, 144.0, 32.0),
            "Project defaults",
        ) && !blocked
        {
            self.onboarding = true;
            self.status.clear();
            self.language_random = false;
        }
        let settings = Rect::new((w - 196.0).max(24.0), 24.0, 172.0, 32.0);
        let settings_clicked = ui.icon_button(settings, icon::TUNE, "Editor Settings");
        if !blocked && settings_clicked {
            self.open_settings();
        }
        ui.painter
            .fill_rect(Rect::new(24.0, 70.0, w - 48.0, 1.0), line);

        if compact {
            let top = Rect::new(18.0, 90.0, w - 36.0, 340.0);
            self.draw_new_project(ui, top, panel, panel_alt, accent, !blocked);
            let lower = Rect::new(18.0, top.bottom() + 18.0, w - 36.0, h - top.bottom() - 36.0);
            self.draw_open_and_recent(ui, lower, panel, panel_alt, !blocked);
        } else {
            let left = Rect::new(24.0, 94.0, 330.0, h - 118.0);
            let right = Rect::new(
                left.right() + 24.0,
                94.0,
                w - left.right() - 48.0,
                h - 118.0,
            );
            self.draw_new_project(ui, left, panel, panel_alt, accent, !blocked);
            self.draw_open_and_recent(ui, right, panel, panel_alt, !blocked);
        }

        self.draw_download_bar(ui, w, h);
        if blocked {
            ui.reset_input_clip();
        }

        if !self.status.is_empty() {
            let status_h = 28.0;
            let status = Rect::new(18.0, h - status_h - 12.0, w - 36.0, status_h);
            let key = ui::motion::key("hub_status", &self.status, 0.0, 0.0);
            let appear = ui.begin_appear(key, w * 0.5, h);
            ui.painter
                .fill_round_rect(status, INSET_RADIUS, [0, 0, 0, 185]);
            ui.painter.text_clipped(
                status.x + 10.0,
                status.y + 6.0,
                &self.status,
                13.0,
                ui.theme.text,
                status.w - 20.0,
            );
            ui.end_appear(appear);
        }

        if let Some(anchor) = self.language_menu {
            self.draw_language_menu(ui, anchor, w, h, menu_open);
        }

        if modal_open {
            let key = ui::motion::key("hub_settings", "", 0.0, 0.0);
            let appear = ui.begin_appear(key, w * 0.5, h * 0.5);
            self.draw_settings(ui, w, h);
            ui.end_appear(appear);
        }
    }

    fn onboarding_card(w: f32, h: f32) -> Rect {
        let languages = crate::ProjectLanguage::ALL.len() as f32;
        let card_w = (w - 48.0).clamp(320.0, 560.0);
        let card_h = (ONBOARDING_LANGUAGES_TOP + languages * ONBOARDING_ROW_STEP + 108.0)
            .min((h - 32.0).max(200.0));
        Rect::new(
            ((w - card_w) * 0.5).max(16.0),
            ((h - card_h) * 0.5).max(16.0),
            card_w,
            card_h,
        )
    }

    /// First-run setup, and the same screen the Hub's **Project defaults**
    /// button reopens. Built from the Hub's own panel, field and language-row
    /// widgets so the first screen a new user sees matches the rest of the app.
    fn draw_onboarding(&mut self, ui: &mut Ui, w: f32, h: f32) {
        let revisiting = self.config.onboarding.completed;
        let card = Self::onboarding_card(w, h);
        ui.painter
            .fill_round_rect(card, PANEL_RADIUS, ui.theme.panel);
        ui.painter
            .stroke_round_rect(card, PANEL_RADIUS, ui.theme.border);

        let pad = 20.0;
        let x = card.x + pad;
        let inner_w = card.w - pad * 2.0;
        ui.painter.icon_centered(
            x + 11.0,
            card.y + 30.0,
            if revisiting {
                icon::TUNE
            } else {
                icon::ADD_CIRCLE
            },
            20.0,
            ui.theme.accent,
        );
        ui.painter.text(
            x + 32.0,
            card.y + 19.0,
            if revisiting {
                "Project defaults"
            } else {
                "Welcome to NeoLOVE"
            },
            19.0,
            ui.theme.text,
        );
        ui.painter.text_clipped(
            x + 32.0,
            card.y + 42.0,
            "Where your projects live, and the language they start in.",
            12.0,
            ui.theme.text_dim,
            inner_w - 32.0,
        );
        ui.painter
            .fill_rect(Rect::new(x, card.y + 66.0, inner_w, 1.0), ui.theme.border);

        // Folder row, laid out like the New Project panel's Location field so
        // the two screens read as the same control.
        let mut y = card.y + 92.0;
        ui.painter
            .text(x, y - 18.0, "Projects folder", 12.0, ui.theme.text_dim);
        let browse_w = 42.0;
        let field_w = (inner_w - browse_w - 8.0).max(80.0);
        let folder = ui.text_field(
            "onboarding_folder",
            Rect::new(x, y, field_w, 30.0),
            &self.parent_dir,
        );
        if folder.changed {
            self.parent_dir = folder.text;
        }
        if ui.icon_button(
            Rect::new(x + field_w + 8.0, y, browse_w, 30.0),
            icon::FOLDER_OPEN,
            "",
        ) && let Some(path) = rfd::FileDialog::new()
            .set_title("Choose your projects folder")
            .pick_folder()
        {
            self.parent_dir = path.to_string_lossy().to_string();
        }

        y += 38.0;
        let preview = Rect::new(x, y, inner_w, 24.0);
        ui.painter.fill_round_rect(preview, 3.0, ui.theme.panel_alt);
        ui.painter.text_clipped(
            preview.x + 8.0,
            preview.y + 5.0,
            &PathBuf::from(self.parent_dir.trim())
                .join("my-game")
                .to_string_lossy(),
            12.0,
            ui.theme.text_dim,
            inner_w - 16.0,
        );

        y = card.y + ONBOARDING_LANGUAGES_TOP;
        ui.painter
            .text(x, y - 18.0, "Default language", 12.0, ui.theme.text_dim);
        for (index, language) in crate::ProjectLanguage::ALL.into_iter().enumerate() {
            let row = Rect::new(x, y + index as f32 * ONBOARDING_ROW_STEP, inner_w, 30.0);
            let selected = self.language == language;
            let hovered = row.contains(ui.input.mouse_x, ui.input.mouse_y);
            let (radius, hover, chosen) =
                (ui.theme.corner_radius, ui.theme.panel_alt, ui.theme.button_active);
            ui.highlight("onboarding_hover", language.label(), row, radius, hover, hovered);
            let chosen = ui.highlight("onboarding_language", language.label(), row, radius, chosen, selected);
            if chosen > 0.01 {
                let bar = (row.h - 8.0) * chosen;
                ui.painter.fill_rect(
                    Rect::new(row.x, row.y + (row.h - bar) * 0.5, 2.0, bar),
                    ui.theme.accent,
                );
            }
            // The Hub's dropdown rows: official logo, name, and the speed rating
            // that explains why Luau is the default.
            let state = self.tools.state(language);
            draw_language_row_contents(&mut self.icons, ui, row, Some((language, state)));
            if chosen > 0.05 {
                ui.painter.icon_centered(
                    row.right() - 14.0,
                    row.y + row.h * 0.5,
                    icon::CHECK,
                    15.0 * (0.5 + 0.5 * chosen),
                    ui::with_alpha_scaled(ui.theme.accent, chosen),
                );
            }
            if hovered && ui.input.mouse_pressed {
                self.pick_language(language);
                ui.wants_redraw = true;
            }
        }

        let mut footer = card.bottom() - 52.0;
        if !self.status.is_empty() {
            ui.painter.text_clipped(
                x,
                footer - 20.0,
                &self.status,
                12.0,
                ui.theme.danger,
                inner_w,
            );
        } else {
            ui.painter.text_clipped(
                x,
                footer - 20.0,
                &match self.tools.state(self.language).progress_text(self.language) {
                    Some(progress) => format!("{progress}. You can carry on meanwhile."),
                    None if revisiting => {
                        "New projects start here. Existing projects stay where they are.".into()
                    }
                    None => "You can change these later from the Hub.".to_owned(),
                },
                12.0,
                ui.theme.text_dim,
                inner_w,
            );
        }

        // Revisiting is a settings edit, so it gets the Save/Cancel pair the
        // editor settings modal uses. First run has nowhere to cancel back to.
        footer += 4.0;
        if revisiting {
            let cancel_w = 88.0;
            let save_w = (inner_w - cancel_w - 8.0).max(120.0);
            if ui.icon_button(
                Rect::new(x, footer, save_w, 32.0),
                icon::CHECK,
                "Save defaults",
            ) {
                self.complete_onboarding();
                ui.wants_redraw = true;
            }
            if ui.button(
                Rect::new(x + save_w + 8.0, footer, cancel_w, 32.0),
                "Cancel",
            ) || ui.input.escape
            {
                self.cancel_onboarding();
                ui.wants_redraw = true;
            }
        } else if ui.icon_button(
            Rect::new(x, footer, inner_w, 32.0),
            icon::CHECK,
            "Save and continue",
        ) {
            self.complete_onboarding();
            ui.wants_redraw = true;
        }
    }

    /// Leave the defaults screen without saving, restoring the stored values.
    fn cancel_onboarding(&mut self) {
        self.language = crate::ProjectLanguage::parse(&self.config.onboarding.default_language)
            .unwrap_or_default();
        self.parent_dir = if self.config.onboarding.projects_dir.trim().is_empty() {
            default_projects_dir().to_string_lossy().to_string()
        } else {
            self.config.onboarding.projects_dir.clone()
        };
        self.onboarding = false;
        self.status.clear();
        self.focus = None;
    }

    fn complete_onboarding(&mut self) {
        let raw = self.parent_dir.trim();
        let folder = if raw == "~" || raw.starts_with("~/") || raw.starts_with("~\\") {
            let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
            home.map(|home| PathBuf::from(home).join(raw.get(2..).unwrap_or("")))
                .unwrap_or_else(|| PathBuf::from(raw))
        } else {
            PathBuf::from(raw)
        };
        if raw.is_empty() || !folder.is_absolute() {
            self.status = "Choose an absolute folder path, or use Browse.".into();
            return;
        }
        let result = (|| -> Result<(), String> {
            std::fs::create_dir_all(&folder)
                .map_err(|e| format!("Cannot create projects folder: {e}"))?;
            // Check actual write access without changing existing project files.
            let probe = folder.join(format!(".neolove-write-check-{}", uuid::Uuid::new_v4()));
            let file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&probe)
                .map_err(|e| format!("Projects folder is not writable: {e}"))?;
            drop(file);
            std::fs::remove_file(probe)
                .map_err(|e| format!("Cannot clean up folder check: {e}"))?;
            let mut config = self.config.clone();
            config.onboarding.completed = true;
            config.onboarding.projects_dir = folder.to_string_lossy().into_owned();
            config.onboarding.default_language = self.language.as_str().into();
            app::save_config(&self.config_path, &config)?;
            self.parent_dir = config.onboarding.projects_dir.clone();
            self.config = config;
            Ok(())
        })();
        match result {
            Ok(()) => {
                self.onboarding = false;
                self.language_random = false;
                self.status.clear();
                self.focus = None;
            }
            Err(error) => self.status = error,
        }
    }

    fn draw_new_project(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        panel: Rgba,
        panel_alt: Rgba,
        warm: Rgba,
        interactive: bool,
    ) {
        ui.painter.fill_round_rect(area, PANEL_RADIUS, panel);
        ui.painter
            .stroke_round_rect(area, PANEL_RADIUS, ui.theme.border);
        ui.painter
            .icon_centered(area.x + 25.0, area.y + 29.0, icon::ADD_CIRCLE, 20.0, warm);
        ui.painter.text(
            area.x + 44.0,
            area.y + 18.0,
            "New Project",
            17.0,
            ui.theme.text,
        );

        let kind_gap = 4.0;
        let kind_w = 44.0;
        let native_w = 62.0;
        let kind_x = area.right() - 14.0 - kind_w * 2.0 - native_w - kind_gap * 2.0;
        let kind_y = area.y + 13.0;
        let [two_d_color, three_d_color, native_color] =
            [crate::ProjectKind::TwoD, crate::ProjectKind::ThreeD, crate::ProjectKind::Native]
                .map(|kind| kind_color(ui, self.project_kind, kind));
        let two_d = ui.button_colored(
            Rect::new(kind_x, kind_y, kind_w, 30.0),
            "2D",
            two_d_color,
            ui.theme.text,
        );
        let three_d = ui.button_colored(
            Rect::new(kind_x + kind_w + kind_gap, kind_y, kind_w, 30.0),
            "3D",
            three_d_color,
            ui.theme.text,
        );
        let native_rect = Rect::new(
            kind_x + (kind_w + kind_gap) * 2.0,
            kind_y,
            native_w,
            30.0,
        );
        let native = ui.button_colored(
            native_rect,
            "Native",
            native_color,
            ui.theme.text,
        );
        ui.tooltip(
            native_rect,
            "Native app: a desktop application with OS-native controls (Qt, Win32, AppKit), designed like WinForms. Builds for desktop only.",
        );
        if interactive && two_d {
            self.project_kind = crate::ProjectKind::TwoD;
        }
        if interactive && three_d {
            self.project_kind = crate::ProjectKind::ThreeD;
        }
        if interactive && native {
            self.project_kind = crate::ProjectKind::Native;
        }

        let field_w = (area.w - 28.0).max(80.0);
        let mut y = area.y + 58.0;
        ui.painter
            .text(area.x + 14.0, y - 18.0, "Name", 12.0, ui.theme.text_dim);
        let name = ui.text_field(
            "hub_project_name",
            Rect::new(area.x + 14.0, y, field_w, 30.0),
            &self.project_name,
        );
        if name.changed {
            self.project_name = name.text;
        }

        y += 58.0;
        ui.painter
            .text(area.x + 14.0, y - 18.0, "Location", 12.0, ui.theme.text_dim);
        let choose_w = 42.0;
        let location_w = (field_w - choose_w - 8.0).max(80.0);
        let location = ui.text_field(
            "hub_parent_dir",
            Rect::new(area.x + 14.0, y, location_w, 30.0),
            &self.parent_dir,
        );
        if location.changed {
            self.parent_dir = location.text;
        }
        let choose = Rect::new(area.x + 14.0 + location_w + 8.0, y, choose_w, 30.0);
        let choose_clicked = ui.icon_button(choose, icon::FOLDER_OPEN, "");
        if interactive && choose_clicked {
            if let Some(path) = rfd::FileDialog::new()
                .set_title("Choose Project Location")
                .pick_folder()
            {
                self.parent_dir = path.to_string_lossy().to_string();
            }
        }

        y += 52.0;
        let preview_path = PathBuf::from(self.parent_dir.trim()).join(self.project_name.trim());
        ui.painter.fill_round_rect(
            Rect::new(area.x + 14.0, y, field_w, 24.0),
            INSET_RADIUS,
            panel_alt,
        );
        ui.painter.text_clipped(
            area.x + 22.0,
            y + 5.0,
            &preview_path.to_string_lossy(),
            12.0,
            ui.theme.text_dim,
            field_w - 16.0,
        );

        y += 36.0;
        ui.painter
            .text(area.x + 14.0, y + 8.0, "Language", 12.0, ui.theme.text_dim);
        let field = Rect::new(
            area.x + 90.0,
            y,
            (area.right() - 14.0 - (area.x + 90.0)).clamp(120.0, 202.0),
            28.0,
        );
        if self.draw_language_field(ui, field) && interactive {
            self.language_menu = Some(field);
            ui.wants_redraw = true;
        }
        y += 38.0;
        if let Some(value) = ui.checkbox(Rect::new(area.x + 14.0, y, 22.0, 22.0), self.git) {
            if interactive {
                self.git = value;
                ui.wants_redraw = true;
            }
        }
        ui.painter.text(
            area.x + 44.0,
            y + 4.0,
            "Initialize Git repository",
            12.0,
            ui.theme.text,
        );
        let create = Rect::new(area.x + 14.0, area.bottom() - 44.0, field_w, 32.0);
        let create_clicked = ui.icon_button(create, icon::ADD, "Create Project");
        if interactive && (create_clicked || ui.input.enter) {
            self.create_project();
        }
    }

    /// The closed language dropdown: the selected language's official logo,
    /// its name, and a chevron. Returns true when clicked.
    fn draw_language_field(&mut self, ui: &mut Ui, rect: Rect) -> bool {
        let hovered = rect.contains(ui.input.mouse_x, ui.input.mouse_y);
        let (hover, open) = (ui.theme.button_hover, ui.theme.button_active);
        ui.painter.fill_round_rect(rect, ui.theme.corner_radius, ui.theme.button);
        let radius = ui.theme.corner_radius;
        ui.highlight("hub_language", "", rect, radius, hover, hovered);
        let open = ui.highlight("hub_language_open", "", rect, radius, open, self.language_menu.is_some());
        ui.painter
            .stroke_round_rect(rect, ui.theme.corner_radius, ui.theme.border);
        let entry = self.selected_entry().map(|language| (language, self.tools.state(language)));
        draw_language_row_contents(&mut self.icons, ui, rect, entry);
        ui.painter.icon_centered(
            rect.right() - 13.0,
            rect.y + rect.h * 0.5 + open * 2.0,
            icon::EXPAND_MORE,
            16.0,
            ui.theme.text_dim,
        );
        hovered && ui.input.mouse_pressed
    }

    /// The open language list, drawn over the rest of the Hub. `interactive`
    /// is false on the frame the list opens so its own opening click cannot
    /// immediately dismiss it.
    fn draw_language_menu(&mut self, ui: &mut Ui, anchor: Rect, w: f32, h: f32, interactive: bool) {
        let row_h = 30.0;
        let separator_h = 9.0;
        let width = anchor.w.max(150.0);
        let list_h = crate::ProjectLanguage::ALL.len() as f32 * row_h;
        let height = list_h + separator_h + row_h + 8.0;
        let x = anchor.x.min(w - width - 4.0).max(2.0);
        let y = (anchor.bottom() + 4.0).min(h - height - 4.0).max(2.0);
        let rect = Rect::new(x, y, width, height);
        let appear = ui.begin_appear(ui::motion::key("hub_languages", "", 0.0, 0.0), x + width * 0.5, y);
        let active = ui.theme.button_active;
        ui.painter
            .fill_round_rect(rect, PANEL_RADIUS, ui.theme.panel);
        ui.painter
            .stroke_round_rect(rect, PANEL_RADIUS, ui.theme.border);

        let selected = self.selected_entry();
        let mut chosen: Option<Option<crate::ProjectLanguage>> = None;
        for (index, language) in crate::ProjectLanguage::ALL.into_iter().enumerate() {
            let row = Rect::new(x + 2.0, y + 4.0 + index as f32 * row_h, width - 4.0, row_h);
            let hovered = row.contains(ui.input.mouse_x, ui.input.mouse_y);
            ui.highlight("hub_language_row", language.label(), row, INSET_RADIUS, active, hovered);
            let state = self.tools.state(language);
            draw_language_row_contents(&mut self.icons, ui, row, Some((language, state)));
            if selected == Some(language) {
                ui.painter.icon_centered(
                    row.right() - 14.0,
                    row.y + row.h * 0.5,
                    icon::CHECK,
                    15.0,
                    ui.theme.accent,
                );
            }
            if hovered && ui.input.mouse_pressed {
                chosen = Some(Some(language));
            }
        }

        ui.painter.fill_rect(
            Rect::new(
                x + 10.0,
                y + 4.0 + list_h + separator_h * 0.5,
                width - 20.0,
                1.0,
            ),
            ui.theme.border,
        );
        let random = Rect::new(x + 2.0, y + 4.0 + list_h + separator_h, width - 4.0, row_h);
        let random_hovered = random.contains(ui.input.mouse_x, ui.input.mouse_y);
        ui.highlight("hub_language_row", "Random", random, INSET_RADIUS, active, random_hovered);
        draw_language_row_contents(&mut self.icons, ui, random, None);
        if self.language_random {
            ui.painter.icon_centered(
                random.right() - 14.0,
                random.y + random.h * 0.5,
                icon::CHECK,
                15.0,
                ui.theme.accent,
            );
        }
        if random_hovered && ui.input.mouse_pressed {
            chosen = Some(None);
        }

        ui.end_appear(appear);
        if !interactive {
            return;
        }
        if let Some(entry) = chosen {
            match entry {
                Some(language) => {
                    self.pick_language(language);
                    self.language_random = false;
                }
                // No roll here: Create Project draws the language, so the field
                // reads "Random" right up until the project exists.
                None => self.language_random = true,
            }
            self.language_menu = None;
            ui.wants_redraw = true;
        } else if ui.input.escape
            || (ui.input.mouse_pressed && !rect.contains(ui.input.mouse_x, ui.input.mouse_y))
        {
            self.language_menu = None;
            ui.wants_redraw = true;
        }
    }

    /// The language the field shows, or `None` while **Random** is armed.
    fn selected_entry(&self) -> Option<crate::ProjectLanguage> {
        (!self.language_random).then_some(self.language)
    }

    fn draw_open_and_recent(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        panel: Rgba,
        panel_alt: Rgba,
        interactive: bool,
    ) {
        ui.painter.fill_round_rect(area, PANEL_RADIUS, panel);
        ui.painter
            .stroke_round_rect(area, PANEL_RADIUS, ui.theme.border);

        let load = Rect::new(
            area.x + 14.0,
            area.y + 14.0,
            178.0_f32.min(area.w - 28.0),
            34.0,
        );
        let load_clicked = ui.icon_button(load, icon::FOLDER_OPEN, "Load Folder");
        if interactive && load_clicked {
            if let Some(path) = rfd::FileDialog::new()
                .set_title("Open NeoLOVE Project")
                .pick_folder()
            {
                self.open_project(path);
            }
        }

        ui.painter.icon_centered(
            area.x + 24.0,
            area.y + 78.0,
            icon::HISTORY,
            18.0,
            ui.theme.text_dim,
        );
        ui.painter
            .text(area.x + 42.0, area.y + 67.0, "Recents", 17.0, ui.theme.text);

        let list_top = area.y + 100.0;
        let row_h = 54.0;
        let max_rows = ((area.bottom() - list_top - 14.0) / row_h).floor().max(0.0) as usize;
        if self.recents.is_empty() {
            let empty = Rect::new(area.x + 14.0, list_top, area.w - 28.0, 62.0);
            ui.painter.fill_round_rect(empty, INSET_RADIUS, panel_alt);
            ui.painter.text_clipped(
                empty.x + 12.0,
                empty.y + 21.0,
                "No recent projects yet.",
                14.0,
                ui.theme.text_dim,
                (empty.w - 24.0).max(0.0),
            );
            return;
        }

        let visible_count = self.recents.len().min(max_rows);
        for idx in 0..visible_count {
            let row = Rect::new(
                area.x + 14.0,
                list_top + idx as f32 * row_h,
                area.w - 28.0,
                row_h - 8.0,
            );
            let project = self.recents[idx].clone();
            // Rows arrive one after another when the Hub opens.
            let key = ui::motion::key("recent_row", &project.path.to_string_lossy(), 0.0, 0.0);
            let shown = ui::motion::since_change(key, 0, 0.2 + idx.min(12) as f32 * 0.05, true);
            ui.wants_redraw |= shown < 1.0;
            let fade = ui.painter.set_fade(ui.painter.fade() * shown);
            let row = Rect::new(row.x, row.y + (1.0 - shown) * 10.0, row.w, row.h);
            let clicked = draw_recent_row(ui, row, &project, panel_alt);
            ui.painter.set_fade(fade);
            if clicked && interactive {
                self.open_project(project.path);
            }
        }
    }

    fn create_project(&mut self) {
        let name = self.project_name.trim();
        if name.is_empty() {
            self.status = "Project name is required.".to_string();
            return;
        }
        if name == "." || name == ".." || name.contains('/') || name.contains('\\') {
            self.status = "Project name cannot contain path separators.".to_string();
            return;
        }
        let parent = self.parent_dir.trim();
        if parent.is_empty() {
            self.status = "Project location is required.".to_string();
            return;
        }

        // Everything else has passed, so this is the last moment the Random
        // pick can stay hidden: roll it and let the field reveal what it got.
        if self.language_random {
            self.language = roll_language();
            self.language_random = false;
        }

        let project_path = PathBuf::from(parent).join(name);
        match crate::create_project_at(
            &project_path,
            name,
            self.project_kind,
            self.language,
            self.git,
        ) {
            Ok(path) => {
                // The download goes on after the editor takes over from the Hub.
                self.pick_language(self.language);
                self.open_project(path);
            }
            Err(error) => self.status = error,
        }
    }

    fn open_project(&mut self, path: PathBuf) {
        match crate::validate_project_root(&path) {
            Ok(()) => {
                self.status.clear();
                self.launch_project = Some(path);
            }
            Err(error) => {
                self.status = error;
                self.recents = load_recent_projects();
            }
        }
    }

    fn take_launch_project(&mut self) -> Option<PathBuf> {
        self.launch_project.take()
    }

    fn take_font_reload_request(&mut self) -> bool {
        std::mem::take(&mut self.reload_fonts)
    }

    fn open_settings(&mut self) {
        let draft = SettingsDraft::from_config(&self.config);
        self.focus = Some("hub_editor_font_path".to_string());
        self.edit_buffer = draft.font_path.clone();
        self.edit_cursor = self.edit_buffer.chars().count();
        self.edit_selection_anchor = None;
        self.settings = Some(draft);
    }

    fn draw_settings(&mut self, ui: &mut Ui, w: f32, h: f32) {
        let Some(mut draft) = self.settings.take() else {
            return;
        };

        ui.painter.fill_rect(Rect::new(0.0, 0.0, w, h), SCRIM);
        let width = (w - 32.0).min(560.0).max(360.0);
        let height = (h - 24.0).min(460.0).max(340.0);
        let compact = height < 430.0;
        let theme_row_h = if compact { 18.0 } else { 20.0 };
        let theme_area_h = theme_row_h * app::theme_presets().len() as f32 + 8.0;
        let toggle_step = if compact { 23.0 } else { 25.0 };
        let px = (w - width) * 0.5;
        let py = (h - height) * 0.5;
        let panel = Rect::new(px, py, width, height);
        ui.painter
            .fill_round_rect(panel, PANEL_RADIUS, ui.theme.panel);
        ui.painter
            .stroke_round_rect(panel, PANEL_RADIUS, ui.theme.accent);
        ui.painter
            .text(px + 16.0, py + 14.0, "Editor Settings", 17.0, ui.theme.text);

        let mut y = py + if compact { 40.0 } else { 46.0 };
        ui.painter
            .text(px + 16.0, y, "Theme", 14.0, ui.theme.text_dim);
        y += if compact { 16.0 } else { 18.0 };
        let theme_area = Rect::new(px + 16.0, y, width - 32.0, theme_area_h);
        ui.painter.fill_rect(theme_area, ui.theme.field);
        ui.painter.stroke_rect(theme_area, ui.theme.border);
        let mut row_y = theme_area.y + 4.0;
        for (name, label) in app::theme_presets() {
            let row = Rect::new(theme_area.x + 4.0, row_y, theme_area.w - 8.0, theme_row_h);
            if ui.list_row(row, label, draft.theme_name == *name, 0.0) {
                draft.theme_name = (*name).to_string();
            }
            row_y += theme_row_h;
        }

        y = theme_area.bottom() + if compact { 10.0 } else { 12.0 };
        ui.painter
            .text(px + 16.0, y + 4.0, "Font Path", 13.0, ui.theme.text_dim);
        let font_result = ui.text_field(
            "hub_editor_font_path",
            Rect::new(px + 106.0, y, width - 122.0, 22.0),
            &draft.font_path,
        );
        if font_result.changed {
            draft.font_path = font_result.text;
        }
        y += if compact { 28.0 } else { 32.0 };

        for (label, value) in [
            ("Show tooltips", &mut draft.show_tooltips),
            ("Show default window bounds", &mut draft.show_window_bounds),
            ("Show Scene transform HUD", &mut draft.show_transform_hud),
            ("Autosave before Run", &mut draft.autosave_before_run),
            ("Autosave before Build", &mut draft.autosave_before_build),
        ] {
            ui.painter.text_clipped(
                px + 16.0,
                y + 4.0,
                label,
                13.0,
                ui.theme.text_dim,
                214.0_f32.min(width - 48.0).max(0.0),
            );
            if let Some(next) = ui.checkbox(Rect::new(px + 240.0, y, 22.0, 22.0), *value) {
                *value = next;
            }
            y += toggle_step;
        }

        let save = Rect::new(panel.right() - 204.0, panel.bottom() - 36.0, 92.0, 26.0);
        let cancel = Rect::new(panel.right() - 104.0, panel.bottom() - 36.0, 90.0, 26.0);
        if ui.button_colored(save, "Save", ui.theme.button, ui.theme.text) {
            self.save_settings(draft);
            return;
        }
        if ui.button(cancel, "Cancel") || ui.input.escape {
            self.focus = None;
            self.edit_buffer.clear();
            self.edit_cursor = 0;
            self.edit_selection_anchor = None;
            return;
        }

        self.settings = Some(draft);
    }

    fn save_settings(&mut self, draft: SettingsDraft) {
        self.config.settings.theme_name = draft.theme_name.clone();
        self.config.settings.font_path = draft.font_path.trim().to_string();
        self.config.settings.show_tooltips = draft.show_tooltips;
        self.config.settings.show_window_bounds = draft.show_window_bounds;
        self.config.settings.show_transform_hud = draft.show_transform_hud;
        self.config.settings.autosave_before_run = draft.autosave_before_run;
        self.config.settings.autosave_before_build = draft.autosave_before_build;
        if let Some(theme) = app::theme_preset(&draft.theme_name) {
            self.config.theme = theme;
        }

        match app::save_config(&self.config_path, &self.config) {
            Ok(()) => {
                self.status = format!(
                    "Saved editor settings ({})",
                    app::theme_label(&draft.theme_name)
                );
                self.settings = None;
                self.focus = None;
                self.edit_buffer.clear();
                self.edit_cursor = 0;
                self.edit_selection_anchor = None;
                self.reload_fonts = true;
            }
            Err(error) => {
                self.status = error;
                self.settings = Some(draft);
            }
        }
    }
}

/// Width of the trailing column a row keeps for its chevron or check mark.
const LANGUAGE_ROW_TRAILING: f32 = 26.0;
const SPEED_BOLT_STEP: f32 = 9.0;

/// Paint one dropdown entry into `rect` - a language with its logo and speed
/// rating, or the dice row when `entry` is `None`. Used for both the closed
/// field and the list.
fn draw_language_row_contents(
    icons: &mut LanguageIcons,
    ui: &mut Ui,
    rect: Rect,
    entry: Option<(crate::ProjectLanguage, State)>,
) {
    let size = 18.0_f32.min(rect.h - 4.0);
    let glyph = Rect::new(rect.x + 8.0, rect.y + (rect.h - size) * 0.5, size, size);
    let cy = rect.y + rect.h * 0.5;
    let max_speed = crate::ProjectLanguage::MAX_SPEED;
    let bolts_left = rect.right() - LANGUAGE_ROW_TRAILING - SPEED_BOLT_STEP * f32::from(max_speed);

    let mut label_right = bolts_left - 6.0;
    match &entry {
        Some((language, state)) => {
            let language = *language;
            let mark = Rect::new(bolts_left - 20.0, rect.y, 18.0, rect.h);
            if draw_download_mark(ui, mark, language, state) {
                label_right = mark.x;
            }
            icons.draw(&mut ui.painter, glyph, language, ui.theme.text);
            // The full bolt scale is always drawn so a one-bolt language
            // reads as "1 of 5" rather than as a lone stray icon.
            let mut unlit = ui.theme.text_dim;
            unlit[3] = 70;
            for index in 0..max_speed {
                let color = if index < language.speed() {
                    ui.theme.selection
                } else {
                    unlit
                };
                ui.painter.icon_centered(
                    bolts_left + SPEED_BOLT_STEP * (index as f32 + 0.5),
                    cy,
                    icon::BOLT,
                    13.0,
                    color,
                );
            }
        }
        // No bolts for a roll that has not happened yet - they would give away
        // how fast the hidden language is.
        None => {
            ui.painter
                .icon_centered(glyph.x + size * 0.5, cy, icon::CASINO, size, ui.theme.text)
        }
    }

    let label_x = glyph.right() + 8.0;
    ui.painter.text_clipped(
        label_x,
        rect.y + (rect.h - 14.0) * 0.5,
        entry.map_or("Random", |(language, _)| language.label()),
        14.0,
        ui.theme.text,
        (label_right - label_x).max(0.0),
    );
}

/// A download arrow beside a language that is not on this computer yet. It
/// fills up while the download runs. Returns whether anything is drawn.
fn draw_download_mark(
    ui: &mut Ui,
    rect: Rect,
    language: crate::ProjectLanguage,
    state: &State,
) -> bool {
    let (glyph, color, tip) = match state {
        State::Missing(size) => (
            icon::DOWNLOAD,
            ui.theme.text_dim,
            format!("Not installed. Pick it to download it ({size} MB)."),
        ),
        State::Downloading(..) => (
            icon::DOWNLOAD,
            ui.theme.text_dim,
            state.progress_text(language).unwrap_or_default(),
        ),
        State::Failed(error) => (
            icon::ERROR,
            ui.theme.danger,
            format!("The download failed: {error}. Pick it to try again."),
        ),
        State::Checking | State::Ready | State::Unavailable => return false,
    };
    ui.tooltip(rect, &tip);
    let (cx, cy, size) = (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5, 15.0);
    ui.painter.icon_centered(cx, cy, glyph, size, color);
    if matches!(state, State::Downloading(..)) {
        let key = ui::motion::key("language_download", language.label(), 0.0, 0.0);
        // Never quite empty, so a download that just started shows, too.
        let filled = ui.animate(key, state.fraction().max(0.12), 0.0) * size;
        let top = cy - size * 0.5;
        let clip = ui.painter.push_clip(Rect::new(rect.x, top, rect.w, filled));
        ui.painter.icon_centered(cx, cy, glyph, size, ui.theme.accent);
        ui.painter.set_clip_raw(clip);
    }
    true
}

/// Draw a language for the dropdown's **Random** row, uniformly across every
/// language. Rolled by Create Project, never by the click that arms it.
fn roll_language() -> crate::ProjectLanguage {
    let mut rng = crate::rng::Rng::from_entropy();
    let all = crate::ProjectLanguage::ALL;
    all[rng.next_u64() as usize % all.len()]
}

/// The accent moves between the project kinds.
fn kind_color(ui: &mut Ui, selected: crate::ProjectKind, kind: crate::ProjectKind) -> Rgba {
    let on = if selected == kind { 1.0 } else { 0.0 };
    let on = ui.animate(ui::motion::key("project_kind", kind.as_str(), 0.0, 0.0), on, on);
    ui::mix_rgba(ui.theme.button, ui.theme.accent, on)
}

fn draw_recent_row(ui: &mut Ui, row: Rect, project: &RecentProject, bg: Rgba) -> bool {
    let hovered = row.contains(ui.input.mouse_x, ui.input.mouse_y);
    ui.painter.fill_round_rect(row, INSET_RADIUS, bg);
    let active = ui.theme.button_active;
    let path = project.path.to_string_lossy();
    let lit = ui.highlight("recent", &path, row, INSET_RADIUS, active, hovered);
    if lit > 0.01 {
        let accent = ui::with_alpha_scaled(ui.theme.accent, lit);
        ui.painter.stroke_round_rect(row, INSET_RADIUS, accent);
    }
    ui.painter.icon_centered(
        row.x + 20.0,
        row.y + row.h * 0.5,
        icon::FOLDER,
        18.0 + lit * 2.0,
        ui::mix_rgba(ui.theme.text_dim, ui.theme.accent, lit),
    );
    ui.painter.text_clipped(
        row.x + 40.0 + lit * 3.0,
        row.y + 8.0,
        &project.name,
        14.0,
        ui.theme.text,
        row.w - 52.0,
    );
    ui.painter.text_clipped(
        row.x + 40.0 + lit * 3.0,
        row.y + 27.0,
        &path,
        11.0,
        ui.theme.text_dim,
        row.w - 52.0,
    );
    hovered && ui.input.mouse_pressed
}

fn default_projects_dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    if let Some(home) = home {
        let documents = home.join("Documents");
        if documents.is_dir() {
            return documents.join("NeoLOVE Projects");
        }
        return home.join("NeoLOVE Projects");
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn handle_hub_event(
    event: WindowEvent,
    window: &Window,
    input: &mut PendingInput,
    redraw_pending: &mut bool,
    control_flow: &mut ControlFlow,
) {
    match event {
        WindowEvent::CloseRequested => *control_flow = ControlFlow::Exit,
        WindowEvent::ModifiersChanged(state) => {
            input.ctrl = state.ctrl() || state.logo();
            input.shift = state.shift();
        }
        WindowEvent::CursorMoved { position, .. } => {
            let scale = window.scale_factor().max(1.0);
            input.mouse_x = (position.x / scale) as f32;
            input.mouse_y = (position.y / scale) as f32;
            *redraw_pending = true;
        }
        WindowEvent::MouseInput { state, button, .. } => {
            let pressed = state == ElementState::Pressed;
            if button == MouseButton::Left {
                input.mouse_down = pressed;
                if pressed {
                    input.mouse_pressed = true;
                }
                *redraw_pending = true;
            }
        }
        WindowEvent::MouseWheel { delta, .. } => {
            input.turn_wheel(delta, window);
            *redraw_pending = true;
        }
        WindowEvent::ReceivedCharacter(ch) => {
            if !ch.is_control() {
                input.typed.push(ch);
                *redraw_pending = true;
            }
        }
        WindowEvent::KeyboardInput {
            input:
                KeyboardInput {
                    virtual_keycode: Some(key),
                    state: ElementState::Pressed,
                    ..
                },
            ..
        } => {
            match key {
                VirtualKeyCode::Back => input.backspace = true,
                VirtualKeyCode::Delete => input.delete = true,
                VirtualKeyCode::Return | VirtualKeyCode::NumpadEnter => input.enter = true,
                VirtualKeyCode::Escape => input.escape = true,
                VirtualKeyCode::C if input.ctrl => input.copy = true,
                VirtualKeyCode::V if input.ctrl => input.paste = true,
                VirtualKeyCode::X if input.ctrl => input.cut = true,
                VirtualKeyCode::A if input.ctrl => input.select_all = true,
                VirtualKeyCode::Left => input.left = true,
                VirtualKeyCode::Right => input.right = true,
                VirtualKeyCode::Home => input.home = true,
                VirtualKeyCode::End => input.end = true,
                _ => {}
            }
            *redraw_pending = true;
        }
        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => *redraw_pending = true,
        _ => {}
    }
}

fn redraw_hub(
    window: &Window,
    surface: &mut EditorSurface,
    frame_buffer: &mut EditorFrameBuffer,
    hub: &mut HubApp,
    input: &mut PendingInput,
    fonts: &Fonts,
) -> Result<bool, String> {
    let size=window.inner_size();
    if size.width==0 || size.height==0 { return Ok(false); }
    let (physical_width, physical_height, width, height) = editor_surface_dimensions(window);
    let painter=surface.painter(frame_buffer,width,height,fonts.clone())?;
    let frame_input = input.take_frame();
    let theme = hub_theme(&hub.config.theme);
    let mut ctx = Ui::new(
        painter,
        frame_input,
        theme,
        hub.focus.take(),
        std::mem::take(&mut hub.edit_buffer),
        std::mem::take(&mut hub.edit_cursor),
        hub.edit_selection_anchor.take(),
        hub.pointer_capture.take(),
    );
    hub.frame(&mut ctx);
    let wants_redraw = ctx.wants_redraw;
    let (focus, edit_buffer, edit_cursor, edit_selection_anchor, pointer_capture) =
        ctx.into_focus_state();
    hub.focus = focus;
    hub.edit_buffer = edit_buffer;
    hub.edit_cursor = edit_cursor;
    hub.edit_selection_anchor = edit_selection_anchor;
    hub.pointer_capture = pointer_capture;

    present_editor_frame(
        surface,
        frame_buffer,
        width,
        height,
        physical_width,
        physical_height,
        None,
    )?;
    Ok(wants_redraw)
}

fn hub_theme(editor_theme: &Theme) -> Theme {
    editor_theme.clone()
}

fn launch_editor(path: &Path) -> Result<(), String> {
    if let Err(error) = record_recent_project(path) {
        eprintln!("warning: failed to update recent projects: {error}");
    }

    let exe = super::own_executable()
        .map_err(|error| format!("failed to resolve NeoLOVE executable: {error}"))?;
    let mut command = Command::new(exe);
    command.arg("editor").arg(path);

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    command
        .spawn()
        .map_err(|error| format!("failed to launch editor: {error}"))?;
    Ok(())
}

#[cfg(test)]
mod language_ui_tests {
    use super::*;
    use super::ui::Painter;

    #[test]
    fn onboarding_persists_defaults_and_returns_after_failed_save() {
        let root =
            std::env::temp_dir().join(format!("neolove-onboarding-{}", uuid::Uuid::new_v4()));
        let config_path = root.join("config.json");
        let legacy: EditorConfig = serde_json::from_str("{}").unwrap();
        let mut hub = HubApp::new(legacy, config_path.clone());
        assert!(hub.onboarding);
        hub.parent_dir = "".into();
        hub.complete_onboarding();
        assert!(hub.onboarding);
        assert!(!config_path.exists());
        hub.parent_dir = root.join("projects").to_string_lossy().into_owned();
        hub.language = crate::ProjectLanguage::TypeScript;
        hub.complete_onboarding();
        assert!(!hub.onboarding, "{}", hub.status);
        let reopened = HubApp::new(app::load_config(&config_path), config_path);
        assert!(!reopened.onboarding);
        assert_eq!(reopened.language, crate::ProjectLanguage::TypeScript);
        assert_eq!(reopened.parent_dir, hub.parent_dir);
        // A directory cannot be overwritten as a config file.
        let mut failed = HubApp::new(EditorConfig::default(), root.clone());
        failed.parent_dir = hub.parent_dir;
        failed.complete_onboarding();
        assert!(failed.onboarding);
        assert!(!failed.config.onboarding.completed);
        assert!(!failed.status.is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn onboarding_blocks_project_controls_at_both_layout_widths() {
        let fonts = ui::load_fonts().unwrap();
        for width in [560usize, 940] {
            let mut hub = HubApp::new(EditorConfig::default(), PathBuf::from("unused.json"));
            let mut pixels = vec![0u32; width * 620];
            let painter = Painter::new(&mut pixels, width, 620, fonts.clone());
            let mut ctx = Ui::new(
                painter,
                ui::FrameInput {
                    enter: true,
                    ..Default::default()
                },
                hub_theme(&hub.config.theme),
                None,
                String::new(),
                0,
                None,
                None,
            );
            hub.frame(&mut ctx);
            assert!(hub.onboarding);
            assert!(hub.launch_project.is_none());
        }
    }

    #[test]
    fn picking_a_missing_language_downloads_it() {
        use crate::ProjectLanguage;
        use crate::language_tools::Tool;
        let fonts = ui::load_fonts().unwrap();
        let folder = std::env::temp_dir().join(format!("neolove-hub-tools-{}", std::process::id()));
        let (width, height) = (940, 620);
        for onboarding in [false, true] {
            let mut hub = HubApp::new(EditorConfig::default(), folder.join("config.json"));
            hub.onboarding = onboarding;
            hub.tools = LanguageTools::for_test(&folder, &[Tool::C]);
            let mut pixels = vec![0u32; width * height];
            let frame = |hub: &mut HubApp, pixels: &mut Vec<u32>, click: Option<(f32, f32)>| {
                let (mouse_x, mouse_y) = click.unwrap_or_default();
                let input = ui::FrameInput {
                    mouse_x,
                    mouse_y,
                    mouse_pressed: click.is_some(),
                    ..Default::default()
                };
                let painter = Painter::new(pixels, width, height, fonts.clone());
                let theme = hub_theme(&hub.config.theme);
                let mut ctx = Ui::new(painter, input, theme, None, String::new(), 0, None, None);
                hub.frame(&mut ctx);
            };
            let capture = |pixels: &[u32], name: &str| {
                let Some(path) = std::env::var_os("NEOLOVE_LANGUAGE_CAPTURES") else { return };
                image::RgbImage::from_fn(width as u32, height as u32, |x, y| {
                    let [_, r, g, b] = pixels[y as usize * width + x as usize].to_be_bytes();
                    image::Rgb([r, g, b])
                })
                .save(PathBuf::from(path).join(format!("{name}-{onboarding}.png")))
                .unwrap();
            };
            frame(&mut hub, &mut pixels, None);
            assert!(matches!(hub.tools.state(ProjectLanguage::Python), State::Missing(_)));
            assert_eq!(hub.tools.state(ProjectLanguage::C), State::Ready);
            let row = if onboarding {
                capture(&pixels, "missing");
                let row = ONBOARDING_LANGUAGES_TOP + ONBOARDING_ROW_STEP + 15.0;
                (470.0, HubApp::onboarding_card(width as f32, height as f32).y + row)
            } else {
                hub.language_menu = Some(Rect::new(114.0, 298.0, 202.0, 28.0));
                frame(&mut hub, &mut pixels, None);
                capture(&pixels, "missing");
                let list = ProjectLanguage::ALL.len() as f32 * 30.0 + 47.0;
                (200.0, (330.0_f32).min(height as f32 - list - 4.0) + 4.0 + 45.0)
            };
            frame(&mut hub, &mut pixels, Some(row));
            assert_eq!(hub.language, ProjectLanguage::Python);
            assert!(matches!(hub.tools.state(ProjectLanguage::Python), State::Downloading(..)));
            hub.tools.show_for_test(Tool::Python, State::Downloading(19, 33));
            hub.tools.show_for_test(Tool::Node, State::Failed("the connection was cut off".into()));
            if !onboarding {
                hub.language_menu = Some(Rect::new(114.0, 298.0, 202.0, 28.0));
            }
            frame(&mut hub, &mut pixels, None);
            capture(&pixels, "downloading");
        }
    }

    #[test]
    fn hub_language_and_git_controls_work_at_both_layout_widths() {
        let fonts = ui::load_fonts().unwrap();
        for width in [560usize, 940] {
            let mut hub = HubApp::new(
                EditorConfig::default(),
                PathBuf::from("/tmp/neolove-hub-test-config.json"),
            );
            hub.onboarding = false;
            let (x, y) = if width < 760 {
                (18.0, 90.0)
            } else {
                (24.0, 94.0)
            };
            let mut pixels = vec![0u32; width * 620];
            let frame = |hub: &mut HubApp, pixels: &mut Vec<u32>, click: Option<(f32, f32)>| {
                let input = match click {
                    Some((mouse_x, mouse_y)) => ui::FrameInput {
                        mouse_x,
                        mouse_y,
                        mouse_pressed: true,
                        mouse_down: true,
                        ..Default::default()
                    },
                    None => ui::FrameInput::default(),
                };
                let painter = Painter::new(pixels, width, 620, fonts.clone());
                let mut ctx = Ui::new(
                    painter,
                    input,
                    hub_theme(&hub.config.theme),
                    None,
                    String::new(),
                    0,
                    None,
                    None,
                );
                hub.frame(&mut ctx);
            };

            // The language field opens its dropdown, which then covers the Git
            // checkbox: a click there must dismiss the list, not toggle Git.
            frame(&mut hub, &mut pixels, Some((x + 140.0, y + 218.0)));
            assert!(
                hub.language_menu.is_some(),
                "language dropdown did not open"
            );
            frame(&mut hub, &mut pixels, Some((x + 25.0, y + 253.0)));
            assert!(
                hub.language_menu.is_none(),
                "clicking away left the list open"
            );
            assert!(!hub.git, "a click on the covered checkbox reached it");

            // Reopen it and pick C# from the list.
            frame(&mut hub, &mut pixels, Some((x + 140.0, y + 218.0)));
            frame(&mut hub, &mut pixels, Some((x + 140.0, y + 315.0)));
            assert!(
                hub.language_menu.is_none(),
                "choosing a language left the list open"
            );
            assert_eq!(hub.language, crate::ProjectLanguage::CSharp);
            frame(&mut hub, &mut pixels, Some((x + 25.0, y + 253.0)));

            // The Random row only arms the roll: the pick stays hidden, so
            // nothing about the language may change before Create Project.
            frame(&mut hub, &mut pixels, Some((x + 140.0, y + 218.0)));
            frame(
                &mut hub,
                &mut pixels,
                Some((
                    x + 140.0,
                    y + 354.0 + (crate::ProjectLanguage::ALL.len() as f32 - 3.0) * 30.0,
                )),
            );
            assert!(hub.language_random, "the dice row did not arm a roll");
            assert_eq!(
                hub.language,
                crate::ProjectLanguage::CSharp,
                "arming Random rolled the language early"
            );
            assert!(hub.status.is_empty(), "arming Random gave the pick away");
            assert_eq!(
                hub.selected_entry(),
                None,
                "the field stopped reading Random"
            );
            frame(&mut hub, &mut pixels, None);
            assert!(hub.language_random, "an idle frame spent the roll");

            assert!(hub.git);
            assert!(
                hub.launch_project.is_none(),
                "changing options must not create a project"
            );
            assert!(
                hub.language_random,
                "the roll must survive until a project is created"
            );
            if let Some(dir) = std::env::var_os("NEOLOVE_HUB_CAPTURE_DIR") {
                let rgb: Vec<u8> = pixels
                    .iter()
                    .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
                    .collect();
                image::save_buffer(
                    PathBuf::from(dir).join(format!("hub-{width}.png")),
                    &rgb,
                    width as u32,
                    620,
                    image::ColorType::Rgb8,
                )
                .unwrap();
            }
        }
    }

    #[test]
    fn create_project_rolls_an_armed_random_language_and_reveals_it() {
        let root =
            std::env::temp_dir().join(format!("neolove_hub_random_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let mut hub = HubApp::new(
            EditorConfig::default(),
            root.join("neolove-hub-test-config.json"),
        );
        hub.parent_dir = root.to_string_lossy().to_string();
        hub.project_name = "rolled-game".to_string();
        hub.language_random = true;

        hub.create_project();

        let project = root.join("rolled-game");
        assert!(
            hub.launch_project.as_deref() == Some(project.as_path()),
            "the project was not created: {}",
            hub.status
        );
        assert!(!hub.language_random, "Create Project left the roll armed");
        assert_eq!(
            crate::ProjectLanguage::read(&project).unwrap(),
            hub.language,
            "the created project does not use the language the field now shows"
        );
        assert!(project.join(hub.language.entry()).is_file());
        std::fs::remove_dir_all(&root).unwrap();
    }
}

//! The Hub's settings: the themes and the few options that matter before a
//! project is open. The editor's own settings dialog has the rest.

use super::*;
use crate::editor::dialog::{Dialog, Role, Tone, buttons};
use crate::editor::theme::ThemeLibrary;
use crate::editor::theme_editor::ThemePanel;

const ROW_H: f32 = 42.0;
const FONT_H: f32 = 64.0;

#[derive(Clone)]
pub(super) struct HubSettings {
    pub(super) themes: ThemePanel,
    original_theme: Theme,
    settings: app::EditorSettings,
    scroll: f32,
    problem: String,
}

impl HubSettings {
    fn new(config: &EditorConfig) -> Self {
        Self {
            themes: ThemePanel::new(
                ThemeLibrary::from_config(config),
                config.recent_colors.clone(),
            ),
            original_theme: config.theme.clone(),
            settings: config.settings.clone(),
            scroll: 0.0,
            problem: String::new(),
        }
    }
}

impl HubApp {
    pub(super) fn open_settings(&mut self) {
        self.drop_focus();
        self.settings = Some(HubSettings::new(&self.config));
    }

    pub(super) fn drop_focus(&mut self) {
        self.focus = None;
        self.edit_buffer.clear();
        self.edit_cursor = 0;
        self.edit_selection_anchor = None;
    }

    pub(super) fn draw_settings(&mut self, ui: &mut Ui, w: f32, h: f32) {
        let Some(mut draft) = self.settings.take() else {
            return;
        };
        if draft.themes.is_editing() {
            draft.themes.draw_editor(ui, w, h, true);
            self.config.theme = draft.themes.theme();
            self.settings = Some(draft);
            return;
        }

        // An open menu takes every click.
        let menu = draft.themes.has_menu();
        // Escape in a field only leaves the field.
        let typing = ui.has_focus();
        let input = ui.input.clone();
        if menu {
            ui.input = ui::FrameInput {
                mouse_x: -1.0e6,
                mouse_y: -1.0e6,
                ..Default::default()
            };
        }
        let area = Dialog {
            glyph: icon::TUNE,
            title: "Settings",
            subtitle: "How the Hub and the editor look. The editor has more settings.",
            tone: Tone::Normal,
            body: (680.0, 560.0),
            footer: true,
        }
        .begin(ui, w, h, !menu);

        let list = area.body;
        let inner_w = list.w - 12.0;
        let toggles = [
            (
                "Show tooltips",
                "Explain buttons when the pointer rests on them.",
                0,
            ),
            (
                "Save before Run",
                "Write the scene to disk before the game starts.",
                1,
            ),
            (
                "Save before Build",
                "Write the scene to disk before exporting a build.",
                2,
            ),
        ];
        let gallery_h = draft.themes.gallery_height(inner_w);
        let content = gallery_h + 8.0 + FONT_H + toggles.len() as f32 * ROW_H;
        if ui.hovered(list) && ui.input.scroll != 0.0 {
            draft.scroll -= ui.input.scroll * 40.0;
        }
        draft.scroll = draft.scroll.clamp(0.0, (content - list.h).max(0.0));
        let clip = ui
            .painter
            .push_clip(Rect::new(list.x - 4.0, list.y, list.w + 8.0, list.h));
        ui.set_input_clip(list);
        let mut y = list.y - draft.scroll;
        let gallery = Rect::new(list.x, y, inner_w, gallery_h);
        draft.themes.draw_gallery(ui, gallery, list, !menu);
        y += gallery_h + 8.0;

        ui.painter
            .fill_rect(Rect::new(list.x, y - 4.0, inner_w, 1.0), ui.theme.border);
        ui.painter
            .text(list.x, y + 6.0, "Editor font", 13.0, ui.theme.text);
        let browse = Rect::new(list.x + inner_w - 84.0, y + 28.0, 84.0, 24.0);
        let field = Rect::new(list.x, y + 28.0, inner_w - 92.0, 24.0);
        let hint = "The bundled font";
        let response = ui.text_field_with(
            "hub_editor_font_path",
            field,
            &draft.settings.font_path,
            hint,
            0.0,
        );
        if response.changed {
            draft.settings.font_path = response.text;
        }
        ui.tooltip(
            field,
            "A .ttf or .otf file. Leave empty for the bundled font",
        );
        if ui.button(browse, "Browse…")
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("Font files", &["ttf", "otf"])
                .pick_file()
        {
            draft.settings.font_path = path.to_string_lossy().into_owned();
            ui.clear_focus();
        }
        y += FONT_H;
        for (label, help, index) in toggles {
            let value = match index {
                0 => &mut draft.settings.show_tooltips,
                1 => &mut draft.settings.autosave_before_run,
                _ => &mut draft.settings.autosave_before_build,
            };
            ui.painter.text(list.x, y + 4.0, label, 13.0, ui.theme.text);
            ui.painter.text_clipped(
                list.x,
                y + 21.0,
                help,
                11.0,
                ui.theme.text_dim,
                inner_w - 56.0,
            );
            let switch = Rect::new(list.x + inner_w - 40.0, y + 10.0, 38.0, 20.0);
            if let Some(next) = ui.switch(switch, *value) {
                *value = next;
            }
            y += ROW_H;
        }
        ui.reset_input_clip();
        ui.painter.set_clip_raw(clip);
        ui.scroll_thumb(
            Rect::new(list.x, list.y, list.w + 6.0, list.h),
            content,
            draft.scroll,
        );

        if !draft.problem.is_empty() {
            let room = area.footer.w - 200.0;
            let y = area.footer.y + 7.0;
            ui.painter.text_clipped(
                area.footer.x,
                y,
                &draft.problem,
                12.0,
                ui.theme.danger,
                room,
            );
            ui.tooltip(Rect::new(area.footer.x, y, room, 18.0), &draft.problem);
        }
        // Enter in the font field leaves the field.
        let pressed = buttons(
            ui,
            area.footer,
            !menu,
            &[("Cancel", Role::Other), ("Save", Role::Primary)],
        );
        self.config.theme = draft.themes.theme();
        if menu {
            ui.input = input;
        }
        draft.themes.draw_menu(ui, w, h);
        match pressed {
            Some(1) => self.save_settings(draft),
            Some(_) => self.close_settings(ui, &draft),
            None if area.dismissed && typing && ui.input.escape => {
                ui.clear_focus();
                self.settings = Some(draft);
            }
            None if area.dismissed => self.close_settings(ui, &draft),
            None => self.settings = Some(draft),
        }
    }

    fn close_settings(&mut self, ui: &mut Ui, draft: &HubSettings) {
        self.config.theme = draft.original_theme.clone();
        ui.clear_focus();
    }

    pub(super) fn save_settings(&mut self, mut draft: HubSettings) {
        let font = draft.settings.font_path.trim().to_string();
        if !font.is_empty()
            && let Err(error) = ui::load_fonts_from_path(Some(Path::new(&font)))
        {
            draft.problem = error;
            self.settings = Some(draft);
            return;
        }
        let mut config = self.config.clone();
        config.settings = draft.settings.clone();
        config.settings.font_path = font;
        config.recent_colors = draft.themes.recent.clone();
        draft.themes.library.store(&mut config);
        match app::save_config(&self.config_path, &config) {
            Ok(()) => {
                let library = &draft.themes.library;
                self.status = format!(
                    "Saved the settings ({})",
                    library.label(library.current_ref())
                );
                self.config = config;
                self.settings = None;
                self.drop_focus();
                self.reload_fonts = true;
            }
            Err(error) => {
                draft.problem = error;
                self.settings = Some(draft);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(hub: &mut HubApp, fonts: &Fonts, input: ui::FrameInput) {
        let (w, h) = (940, 620);
        let mut pixels = vec![0u32; w * h];
        let painter = ui::Painter::new(&mut pixels, w, h, fonts.clone());
        let mut ui = Ui::new(
            painter,
            input,
            hub.config.theme.clone(),
            hub.focus.take(),
            std::mem::take(&mut hub.edit_buffer),
            std::mem::take(&mut hub.edit_cursor),
            hub.edit_selection_anchor.take(),
            hub.pointer_capture.take(),
        );
        hub.frame(&mut ui);
        let (focus, buffer, cursor, anchor, capture) = ui.into_focus_state();
        (hub.focus, hub.edit_buffer, hub.edit_cursor) = (focus, buffer, cursor);
        (hub.edit_selection_anchor, hub.pointer_capture) = (anchor, capture);
    }

    #[test]
    fn cancel_restores_the_theme_and_save_keeps_it() {
        let root = std::env::temp_dir().join(format!("neolove-hub-theme-{}", uuid::Uuid::new_v4()));
        let path = root.join("config.json");
        let fonts = ui::load_fonts().unwrap();
        let mut config = EditorConfig::default();
        config.onboarding.completed = true;
        let mut hub = HubApp::new(config, path.clone());
        let escape = || ui::FrameInput {
            escape: true,
            ..Default::default()
        };

        hub.open_settings();
        hub.settings
            .as_mut()
            .unwrap()
            .themes
            .library
            .choose("dracula");
        frame(&mut hub, &fonts, ui::FrameInput::default());
        assert_ne!(hub.config.theme, Theme::default());
        frame(&mut hub, &fonts, escape());
        assert!(hub.settings.is_none());
        assert_eq!(hub.config.theme, Theme::default());
        assert!(!path.exists());

        hub.open_settings();
        hub.settings
            .as_mut()
            .unwrap()
            .themes
            .library
            .choose("dracula");
        frame(
            &mut hub,
            &fonts,
            ui::FrameInput {
                enter: true,
                ..Default::default()
            },
        );
        assert!(hub.settings.is_none(), "{}", hub.status);
        let saved = app::load_config(&path);
        assert_eq!(saved.settings.theme_name, "dracula");
        assert_eq!(saved.theme, hub.config.theme);

        // A font that can't be used is explained, and nothing is lost.
        hub.open_settings();
        hub.settings.as_mut().unwrap().settings.font_path = "/no/such/font.ttf".into();
        frame(
            &mut hub,
            &fonts,
            ui::FrameInput {
                enter: true,
                ..Default::default()
            },
        );
        assert!(!hub.settings.as_ref().unwrap().problem.is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }
}

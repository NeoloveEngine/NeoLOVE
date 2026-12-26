//! The editor's dialogs for questions, errors, builds and project settings.

use super::*;
use crate::editor::color_picker;
use crate::editor::dialog::{Dialog, DialogArea, Role, Tone, buttons};
use crate::editor::ui::{mix_rgba, readable_text_color};

/// Height of a setting in a dialog.
const SETTING_H: f32 = 40.0;

/// Common window sizes to pick from.
const WINDOW_SIZES: [(&str, &str); 5] = [
    ("640", "360"),
    ("1280", "720"),
    ("1600", "900"),
    ("1920", "1080"),
    ("720", "1280"),
];

/// A label with an explanation, and room for a control at the right.
fn setting(ui: &mut Ui, area: Rect, y: f32, label: &str, help: &str, control_w: f32) -> Rect {
    let room = area.w - control_w - 12.0;
    ui.painter
        .text_clipped(area.x, y + 3.0, label, 13.0, ui.theme.text, room);
    ui.painter
        .text_clipped(area.x, y + 20.0, help, 11.0, ui.theme.text_dim, room);
    ui.tooltip(Rect::new(area.x, y, room, SETTING_H - 4.0), help);
    Rect::new(area.right() - control_w, y + 6.0, control_w, 24.0)
}

fn switch_setting(ui: &mut Ui, area: Rect, y: f32, label: &str, help: &str, value: &mut bool) {
    let control = setting(ui, area, y, label, help, 38.0);
    let row = Rect::new(area.x, y, area.w, SETTING_H - 4.0);
    let switch = Rect::new(control.x, control.y + 2.0, 38.0, 20.0);
    if ui.switch(switch, *value).is_some()
        || ui.hovered(row) && ui.input.mouse_pressed && !ui.hovered(switch)
    {
        *value = !*value;
    }
}

struct Question {
    glyph: char,
    title: &'static str,
    tone: Tone,
    yes: &'static str,
    no: &'static str,
}

fn question(action: &Pending) -> Question {
    let (glyph, title, tone, yes, no) = match action {
        Pending::LoadScene => (
            icon::WARNING,
            "Discard your changes?",
            Tone::Danger,
            "Discard",
            "Cancel",
        ),
        Pending::Quit => (
            icon::WARNING,
            "Quit without saving?",
            Tone::Danger,
            "Quit",
            "Cancel",
        ),
        Pending::CloseDocument(_) => (
            icon::WARNING,
            "Close without saving?",
            Tone::Danger,
            "Close",
            "Cancel",
        ),
        Pending::RecoverDocument(_) => (
            icon::HISTORY,
            "Recover unsaved work?",
            Tone::Normal,
            "Recover",
            "Discard",
        ),
        Pending::UpdateEngine => (
            icon::DOWNLOAD,
            "Update NeoLOVE?",
            Tone::Normal,
            "Update",
            "Later",
        ),
        Pending::DownloadLanguage => (
            icon::DOWNLOAD,
            "Download needed",
            Tone::Normal,
            "Download",
            "Not now",
        ),
        _ => (icon::HELP, "Are you sure?", Tone::Normal, "Yes", "Cancel"),
    };
    Question {
        glyph,
        title,
        tone,
        yes,
        no,
    }
}

impl EditorApp {
    pub(super) fn draw_confirm(
        &mut self,
        ui: &mut Ui,
        message: String,
        action: Pending,
        w: f32,
        h: f32,
        interactive: bool,
    ) {
        let Question {
            glyph,
            title,
            tone,
            yes,
            no,
        } = question(&action);
        let width = 420.0_f32.min(w - 52.0);
        let lines = wrap_line(&ui.painter, &message, 14.0, width);
        let area = Dialog {
            glyph,
            title,
            subtitle: "",
            tone,
            body: (width, lines.len() as f32 * 20.0 + 14.0),
            footer: true,
        }
        .begin(ui, w, h, interactive);
        let clip = ui.painter.push_clip(area.body);
        for (index, line) in lines.iter().enumerate() {
            let y = area.body.y + 4.0 + index as f32 * 20.0;
            ui.painter.text(area.body.x, y, line, 14.0, ui.theme.text);
        }
        ui.painter.set_clip_raw(clip);

        let role = if tone == Tone::Danger {
            Role::Danger
        } else {
            Role::Primary
        };
        // Leaving with unsaved work can also save it.
        let can_save = matches!(action, Pending::Quit);
        let pressed = if can_save {
            let options = [
                (no, Role::Other),
                (yes, Role::Danger),
                ("Save and quit", Role::Primary),
            ];
            buttons(ui, area.footer, interactive, &options)
        } else {
            buttons(
                ui,
                area.footer,
                interactive,
                &[(no, Role::Other), (yes, role)],
            )
        };
        match pressed {
            Some(0) => self.cancel_pending(action),
            Some(1) => self.perform_pending(action),
            Some(_) => {
                if self.save_all_open_documents() {
                    self.perform_pending(action);
                } else {
                    let message = format!("Not everything could be saved. {}", self.status);
                    self.popup = Some(Popup::Error {
                        message,
                        copied: false,
                    });
                }
            }
            None if area.dismissed => {}
            None => self.popup = Some(Popup::Confirm { message, action }),
        }
    }

    pub(super) fn draw_prompt(
        &mut self,
        ui: &mut Ui,
        title: String,
        action: Pending,
        w: f32,
        h: f32,
        interactive: bool,
    ) {
        let (glyph, yes, help) = match &action {
            Pending::RenameScene | Pending::RenameEntity(_) => (icon::EDIT, "Rename", ""),
            Pending::CreateFolder => (
                icon::CREATE_NEW_FOLDER,
                "Create",
                "In the folder open in the Project panel.",
            ),
            Pending::CreateScript => (
                icon::CODE,
                "Create",
                "A folder can come first, such as enemies/slime.",
            ),
            Pending::CreatePlugin => (icon::EXTENSION, "Create", ""),
            Pending::CreateShader => (icon::PALETTE, "Create", ""),
            _ => (icon::NOTE_ADD, "Create", ""),
        };
        let help_h = if help.is_empty() { 0.0 } else { 20.0 };
        let area = Dialog {
            glyph,
            title: &title,
            subtitle: "",
            tone: Tone::Normal,
            body: (360.0, 40.0 + help_h),
            footer: true,
        }
        .begin(ui, w, h, interactive);
        let enter = ui.input.enter;
        ui.input.enter = false;
        let value = ui.last_edit().to_string();
        let field = Rect::new(area.body.x, area.body.y + 4.0, area.body.w, 28.0);
        let value = if ui.is_focused("prompt_field") {
            ui.text_field("prompt_field", field, "").text
        } else {
            // A click elsewhere doesn't lose what was typed.
            ui.focus_text("prompt_field", &value);
            value
        };
        ui.input.enter = enter;
        if !help.is_empty() {
            ui.painter.text_clipped(
                area.body.x,
                area.body.y + 40.0,
                help,
                11.0,
                ui.theme.text_dim,
                area.body.w,
            );
        }
        let ready = !value.trim().is_empty();
        let pressed = if ready {
            buttons(
                ui,
                area.footer,
                interactive,
                &[("Cancel", Role::Other), (yes, Role::Primary)],
            )
        } else {
            let rect = Rect::new(
                area.footer.right() - 88.0,
                area.footer.y,
                88.0,
                area.footer.h,
            );
            ui.disabled_button(rect, yes, "Type a name first");
            let rest = Rect {
                w: area.footer.w - 96.0,
                ..area.footer
            };
            buttons(ui, rest, interactive, &[("Cancel", Role::Other)])
        };
        match pressed {
            Some(1) => {
                ui.clear_focus();
                self.drop_edit();
                self.perform_pending_with(action, value);
            }
            None if !area.dismissed => self.popup = Some(Popup::Prompt { title, action }),
            _ => {
                ui.clear_focus();
                self.drop_edit();
            }
        }
    }

    fn drop_edit(&mut self) {
        self.focus = None;
        self.edit_buffer.clear();
        self.edit_cursor = 0;
        self.edit_selection_anchor = None;
    }

    pub(super) fn draw_error(
        &mut self,
        ui: &mut Ui,
        message: String,
        mut copied: bool,
        w: f32,
        h: f32,
        interactive: bool,
    ) {
        const LINE_H: f32 = 17.0;
        if !interactive {
            self.popup_scroll = 0.0;
        }
        let width = (w * 0.62).clamp(420.0, 760.0).min(w - 52.0);
        let lines = self.error_lines(ui, &message, width - 24.0);
        let content = lines.len() as f32 * LINE_H + 16.0;
        let building = self.status.starts_with("Build failed");
        let area = Dialog {
            glyph: icon::WARNING,
            title: if building {
                "The build failed"
            } else {
                "Something went wrong"
            },
            subtitle: if building {
                "The first lines usually say why."
            } else {
                ""
            },
            tone: Tone::Danger,
            body: (width, content.clamp(48.0, (h * 0.6).max(140.0)) + 8.0),
            footer: true,
        }
        .begin(ui, w, h, interactive);

        let view = Rect {
            h: area.body.h - 8.0,
            ..area.body
        };
        ui.painter
            .fill_round_rect(view, INSET_RADIUS, ui.theme.field);
        ui.painter
            .stroke_round_rect(view, INSET_RADIUS, ui.theme.border);
        self.popup_scroll -= (ui.input.scroll * 2.0 - ui.input.nudge_y) * LINE_H;
        self.popup_scroll = self.popup_scroll.clamp(0.0, (content - view.h).max(0.0));
        let clip = ui.painter.push_clip(view.shrink(1.0));
        let first = (self.popup_scroll / LINE_H) as usize;
        let count = (view.h / LINE_H) as usize + 2;
        for (index, line) in lines.iter().enumerate().skip(first).take(count) {
            let y = view.y + 8.0 + index as f32 * LINE_H - self.popup_scroll;
            ui.painter.text(view.x + 10.0, y, line, 13.0, ui.theme.text);
        }
        ui.painter.set_clip_raw(clip);
        ui.scroll_thumb(view, content, self.popup_scroll);

        let copy_label = if copied { "Copied" } else { "Copy" };
        let copy = Rect::new(area.footer.x, area.footer.y, 96.0, area.footer.h);
        let do_copy = ui.quiet_icon_button(copy, icon::CONTENT_COPY, copy_label) || ui.input.copy;
        if do_copy && interactive {
            copied = copy_to_clipboard(&message);
            if copied {
                self.status = "Copied error to clipboard".to_string();
            } else {
                // Fall back to a file the user can open.
                let path = self.project_root.join("last_error.txt");
                let _ = std::fs::write(&path, &message);
                self.status = format!("Clipboard unavailable; wrote {}", path.display());
            }
        }
        let closed = buttons(ui, area.footer, interactive, &[("Close", Role::Primary)]).is_some();
        if !closed && !area.dismissed {
            self.popup = Some(Popup::Error { message, copied });
        }
    }

    /// The message in lines that fit, worked out once.
    fn error_lines(&mut self, ui: &Ui, message: &str, width: f32) -> Rc<Vec<String>> {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (message, width.to_bits()).hash(&mut hasher);
        let key = hasher.finish();
        if let Some((known, lines)) = &self.popup_lines
            && *known == key
        {
            return lines.clone();
        }
        let lines: Vec<String> = message
            .lines()
            .flat_map(|line| wrap_line(&ui.painter, line, 13.0, width))
            .collect();
        let lines = Rc::new(lines);
        self.popup_lines = Some((key, lines.clone()));
        lines
    }

    // ---- Building ----------------------------------------------------------

    /// What can be built, and why not for what can't.
    fn build_targets(&self) -> Vec<(BuildTarget, char, &'static str, Option<&'static str>)> {
        let this = if cfg!(windows) {
            "A Windows program (.exe)"
        } else if cfg!(target_os = "macos") {
            "A Mac app"
        } else {
            "A Linux program"
        };
        let language = self.language;
        let luau = language == crate::ProjectLanguage::Luau;
        let web =
            (!luau && !language.is_native()).then_some("Needs a Luau, Rust, C or C++ project");
        let mobile = (!luau).then_some("Needs a Luau project");
        let ios = mobile.or((!cfg!(target_os = "macos")).then_some("Needs a Mac with Xcode"));
        let mut targets = vec![(BuildTarget::Desktop, icon::DESKTOP, this, None)];
        if !cfg!(windows) {
            targets.push((
                BuildTarget::WindowsDesktop,
                icon::WINDOW,
                "A program for 64-bit Windows (.exe)",
                None,
            ));
        }
        if !cfg!(target_os = "linux") {
            targets.push((
                BuildTarget::LinuxDesktop,
                icon::TERMINAL,
                "A program for 64-bit Linux",
                None,
            ));
        }
        targets.push((
            BuildTarget::Webasm,
            icon::GLOBE,
            "A folder and a .zip to put on a website or itch.io",
            web,
        ));
        targets.push((
            BuildTarget::Android,
            icon::ANDROID,
            "An .apk to install on phones and tablets",
            mobile,
        ));
        targets.push((
            BuildTarget::Ios,
            icon::PHONE_IPHONE,
            "An app for the simulator that comes with Xcode",
            ios,
        ));
        targets
    }

    pub(super) fn draw_build_target_picker(
        &mut self,
        ui: &mut Ui,
        w: f32,
        h: f32,
        interactive: bool,
    ) {
        const CARD_H: f32 = 48.0;
        let targets = self.build_targets();
        if !interactive {
            self.reset_popup_row();
        }
        let area = Dialog {
            glyph: icon::BUILD,
            title: "Build the game",
            subtitle: "Choose where it will run. The result goes to the project's dist folder.",
            tone: Tone::Normal,
            body: (460.0, targets.len() as f32 * (CARD_H + 6.0) + 2.0),
            footer: true,
        }
        .begin(ui, w, h, interactive);
        if interactive && ui.input.nudge_y != 0.0 {
            // Skip what can't be built.
            let count = targets.len() as isize;
            let by = if ui.input.nudge_y > 0.0 { 1 } else { -1 };
            let mut row = self.popup_row.map_or(0, |row| row as isize);
            for _ in 0..count {
                row = (row + by).rem_euclid(count);
                if targets[row as usize].3.is_none() {
                    break;
                }
            }
            self.popup_row = Some(row as usize);
        }
        let marked = self.popup_row.unwrap_or(0);
        let mut chosen = None;
        let card_h = CARD_H.min(area.body.h / targets.len() as f32 - 4.0);
        for (index, (target, glyph, about, missing)) in targets.into_iter().enumerate() {
            let y = area.body.y + index as f32 * (card_h + 6.0).min(area.body.h / 5.0);
            let card = Rect::new(area.body.x, y, area.body.w, card_h);
            let usable = missing.is_none();
            let hovered = usable && ui.hovered(card);
            if hovered && ui.input.mouse_pressed {
                chosen = Some(target);
            }
            if hovered {
                self.popup_row = Some(index);
            }
            let key = ui::motion::key("build_target", target.label(), 0.0, 0.0);
            let lit = ui.animate(key, if usable && marked == index { 1.0 } else { 0.0 }, 0.0);
            let face = mix_rgba(ui.theme.panel_alt, ui.theme.accent, lit * 0.16);
            ui.painter.fill_round_rect(card, INSET_RADIUS, face);
            ui.painter.stroke_round_rect(
                card,
                INSET_RADIUS,
                mix_rgba(ui.theme.border, ui.theme.accent, lit),
            );
            let fade = if usable { 1.0 } else { 0.5 };
            let fade = ui.painter.set_fade(ui.painter.fade() * fade);
            let middle = card.y + card.h * 0.5;
            ui.icon(
                card.x + 24.0,
                middle,
                glyph,
                21.0,
                mix_rgba(ui.theme.text_dim, ui.theme.accent, lit),
            );
            ui.painter.text(
                card.x + 48.0,
                middle - 18.0,
                target.label(),
                14.0,
                ui.theme.text,
            );
            let about = missing.unwrap_or(about);
            ui.painter.text_clipped(
                card.x + 48.0,
                middle + 1.0,
                about,
                12.0,
                ui.theme.text_dim,
                card.w - 80.0,
            );
            if usable {
                ui.icon(
                    card.right() - 18.0,
                    middle,
                    icon::CHEVRON_RIGHT,
                    18.0,
                    ui.theme.text_dim,
                );
            }
            ui.painter.set_fade(fade);
            if ui.input.enter && marked == index && usable {
                chosen = Some(target);
            }
        }
        let cancelled = buttons(ui, area.footer, interactive, &[("Cancel", Role::Other)]).is_some();
        if let Some(target) = chosen.filter(|_| interactive) {
            self.reset_popup_row();
            self.build_project(target);
        } else if !cancelled && !area.dismissed {
            self.popup = Some(Popup::BuildTarget);
        }
    }

    pub(super) fn draw_build_progress(
        &mut self,
        ui: &mut Ui,
        w: f32,
        h: f32,
        target: BuildTarget,
        fraction: f32,
        message: String,
    ) {
        ui.painter.fill_rect(Rect::new(0.0, 0.0, w, h), ui::SCRIM);
        let width = (w - 32.0).clamp(48.0, 440.0);
        let panel = Rect::new((w - width) * 0.5, (h - 116.0) * 0.5, width, 116.0);
        color_picker::panel(ui, panel);
        let theme = ui.theme.clone();
        // The bar glides between steps, and a sheen runs along it so that a long
        // step doesn't look stuck.
        let key = ui::motion::key("build_progress", target.label(), 0.0, 0.0);
        let shown = ui.animate(key, fraction, 0.0);
        let percent = format!("{}%", (shown * 100.0).round() as i32);
        let percent_w = ui.painter.text_width(&percent, 14.0);
        ui.icon(
            panel.x + 28.0,
            panel.y + 28.0,
            icon::BUILD,
            18.0,
            theme.accent,
        );
        let label = format!("Building for {}", target.label());
        ui.painter.text_clipped(
            panel.x + 46.0,
            panel.y + 18.0,
            &label,
            16.0,
            theme.text,
            width - 110.0,
        );
        ui.painter.text(
            panel.right() - 18.0 - percent_w,
            panel.y + 19.0,
            &percent,
            14.0,
            theme.text_dim,
        );
        ui.painter.text_clipped(
            panel.x + 18.0,
            panel.y + 50.0,
            &message,
            13.0,
            theme.text_dim,
            width - 36.0,
        );
        let track = Rect::new(panel.x + 18.0, panel.y + 82.0, width - 36.0, 10.0);
        ui.painter.fill_round_rect(track, 5.0, theme.field);
        ui.painter.stroke_round_rect(track, 5.0, theme.border);
        let done = Rect {
            w: track.w * shown,
            ..track
        };
        ui.painter.fill_round_rect(done, 5.0, theme.accent);
        if !ui::motion::reduced() && done.w > 1.0 {
            let clip = ui.painter.push_clip(done);
            let phase = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0.0, |now| (now.as_millis() % 1_400) as f32 / 1_400.0);
            let sheen = 60.0;
            ui.painter.fill_round_rect(
                Rect::new(
                    track.x + phase * (track.w + sheen) - sheen,
                    track.y,
                    sheen,
                    track.h,
                ),
                5.0,
                [255, 255, 255, 46],
            );
            ui.painter.set_clip_raw(clip);
            ui.wants_redraw = true;
        }
        self.popup = Some(Popup::BuildProgress {
            target,
            fraction,
            message,
        });
    }

    // ---- Settings ----------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_mobile_emulator(
        &mut self,
        ui: &mut Ui,
        mut enabled: bool,
        mut orientation: String,
        mut wifi: bool,
        mut cellular: bool,
        mut low_power: bool,
        w: f32,
        h: f32,
        interactive: bool,
    ) {
        let DialogArea {
            body,
            footer,
            dismissed,
            ..
        } = Dialog {
            glyph: icon::PHONE_ANDROID,
            title: "Mobile preview",
            subtitle: "Run the game in a window the size of a phone.",
            tone: Tone::Normal,
            body: (430.0, SETTING_H * 5.0 + 6.0),
            footer: true,
        }
        .begin(ui, w, h, interactive);
        let mut y = body.y + 2.0;
        switch_setting(
            ui,
            body,
            y,
            "Run as a phone",
            "Lock the window to the size of a phone's screen.",
            &mut enabled,
        );
        y += SETTING_H;

        let landscape = orientation == "landscape";
        let (short, long) = (
            crate::mobile_emulation::DEFAULT_WIDTH,
            crate::mobile_emulation::DEFAULT_HEIGHT,
        );
        let (size_w, size_h) = if landscape {
            (long, short)
        } else {
            (short, long)
        };
        let help = format!("The game gets {size_w} x {size_h}.");
        let control = setting(ui, body, y, "Orientation", &help, 180.0);
        if let Some(index) =
            ui.segmented(control, &["Portrait", "Landscape"], usize::from(landscape))
        {
            orientation = if index == 1 { "landscape" } else { "portrait" }.to_string();
        }
        y += SETTING_H;
        for (label, help, value) in [
            ("Wi-Fi", "The phone is on Wi-Fi.", &mut wifi),
            (
                "Mobile data",
                "The phone is on a cellular network.",
                &mut cellular,
            ),
            (
                "Low power mode",
                "The phone is saving its battery.",
                &mut low_power,
            ),
        ] {
            switch_setting(ui, body, y, label, help, value);
            y += SETTING_H;
        }

        match buttons(
            ui,
            footer,
            interactive,
            &[("Cancel", Role::Other), ("Save", Role::Primary)],
        ) {
            Some(1) => {
                let settings = &mut self.config.settings;
                settings.mobile_emulator = enabled;
                settings.mobile_orientation = if orientation == "landscape" {
                    "landscape"
                } else {
                    "portrait"
                }
                .to_string();
                settings.mobile_wifi = wifi;
                settings.mobile_cellular = cellular;
                settings.mobile_low_power = low_power;
                self.dirty = true;
                self.status = if enabled {
                    format!("Mobile emulator enabled ({size_w} x {size_h})")
                } else {
                    "Mobile emulator disabled".to_string()
                };
            }
            None if !dismissed => {
                self.popup = Some(Popup::MobileEmulator {
                    enabled,
                    orientation,
                    wifi,
                    cellular,
                    low_power,
                });
            }
            _ => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_project_window_settings(
        &mut self,
        ui: &mut Ui,
        mut start_scene: String,
        mut width: String,
        mut height: String,
        mut fullscreen: bool,
        mut resizable: bool,
        mut transparent: bool,
        mut decorations: bool,
        mut allow_movement: bool,
        w: f32,
        h: f32,
        interactive: bool,
    ) {
        let content = SETTING_H * 7.0 + 40.0;
        let DialogArea {
            body,
            footer,
            dismissed,
            ..
        } = Dialog {
            glyph: icon::TUNE,
            title: "Project settings",
            subtitle: "Where the game starts, and the window it opens.",
            tone: Tone::Normal,
            body: (500.0, content),
            footer: true,
        }
        .begin(ui, w, h, interactive);
        if !interactive {
            self.popup_scroll = 0.0;
        }
        if ui.hovered(body) {
            self.popup_scroll -= ui.input.scroll * 40.0;
        }
        self.popup_scroll = self.popup_scroll.clamp(0.0, (content - body.h).max(0.0));
        let clip = ui
            .painter
            .push_clip(Rect::new(body.x - 4.0, body.y, body.w + 8.0, body.h));
        ui.set_input_clip(body);
        let area = if content > body.h {
            Rect {
                w: body.w - 10.0,
                ..body
            }
        } else {
            body
        };
        let mut y = area.y + 2.0 - self.popup_scroll;

        let control = setting(
            ui,
            area,
            y,
            "Start scene",
            "Opens when the game starts.",
            310.0,
        );
        let current = Rect::new(control.right() - 84.0, control.y, 84.0, control.h);
        let field = Rect::new(control.x, control.y, control.w - 90.0, control.h);
        let response = ui.text_field_with(
            "project_start_scene",
            field,
            &start_scene,
            "scene.neoscene",
            0.0,
        );
        if response.changed {
            start_scene = response.text;
        }
        if ui.button(current, "Current") && interactive {
            start_scene = project_relative_path(&self.project_root, &self.scene_path);
            ui.clear_focus();
        }
        ui.tooltip(current, "Use the scene that is open");
        y += SETTING_H;

        let control = setting(
            ui,
            area,
            y,
            "Window size",
            "In pixels, before it is resized.",
            200.0,
        );
        let cell = (control.w - 20.0) * 0.5;
        let fields = [
            ("project_window_width", 0.0, &mut width),
            ("project_window_height", cell + 20.0, &mut height),
        ];
        for (id, x, value) in fields {
            let field = Rect::new(control.x + x, control.y, cell, control.h);
            let response = ui.text_field(id, field, value);
            if response.changed {
                *value = response.text;
            }
        }
        ui.painter.text(
            control.x + cell + 6.0,
            control.y + 5.0,
            "x",
            13.0,
            ui.theme.text_dim,
        );
        y += SETTING_H;
        // Common sizes, of which the last is for phones.
        let chip_w = (area.w - 6.0 * (WINDOW_SIZES.len() - 1) as f32) / WINDOW_SIZES.len() as f32;
        for (index, (preset_w, preset_h)) in WINDOW_SIZES.iter().enumerate() {
            let chip = Rect::new(area.x + index as f32 * (chip_w + 6.0), y, chip_w, 24.0);
            let label = format!("{preset_w} x {preset_h}");
            let used = width.trim() == *preset_w && height.trim() == *preset_h;
            let clicked = if used {
                ui.button_colored(
                    chip,
                    &label,
                    ui.theme.accent,
                    readable_text_color(ui.theme.accent, [255; 4]),
                )
            } else {
                ui.button(chip, &label)
            };
            if clicked {
                (width, height) = (preset_w.to_string(), preset_h.to_string());
                ui.clear_focus();
            }
        }
        y += 34.0;
        for (label, help, value) in [
            ("Fullscreen", "Cover the whole screen.", &mut fullscreen),
            (
                "Resizable",
                "Players can change the window's size.",
                &mut resizable,
            ),
            (
                "Transparent",
                "Show the desktop where nothing is drawn.",
                &mut transparent,
            ),
            (
                "Title bar and border",
                "Without them the window is only the game.",
                &mut decorations,
            ),
            (
                "Movable by script",
                "The game may move its own window.",
                &mut allow_movement,
            ),
        ] {
            switch_setting(ui, area, y, label, help, value);
            y += SETTING_H;
        }
        ui.reset_input_clip();
        ui.painter.set_clip_raw(clip);
        ui.scroll_thumb(
            Rect::new(body.x, body.y, body.w + 6.0, body.h),
            content,
            self.popup_scroll,
        );

        // Say what is wrong before Save is pressed.
        let size = |text: &str| {
            text.trim()
                .parse::<f32>()
                .ok()
                .filter(|value| value.is_finite() && *value >= 1.0)
        };
        let scene = normalize_start_scene_setting(&self.project_root, &start_scene);
        let problem = match (&scene, size(&width), size(&height)) {
            (Err(error), _, _) => Some(error.clone()),
            (_, Some(_), Some(_)) => None,
            _ => Some("The window's width and height must be numbers from 1.".to_string()),
        };
        if let Some(problem) = &problem {
            let room = footer.w - 200.0;
            ui.painter.text_clipped(
                footer.x,
                footer.y + 7.0,
                problem,
                12.0,
                ui.theme.danger,
                room,
            );
            ui.tooltip(Rect::new(footer.x, footer.y, room, footer.h), problem);
        }

        let pressed = if let Some(problem) = &problem {
            let save = Rect::new(footer.right() - 88.0, footer.y, 88.0, footer.h);
            ui.disabled_button(save, "Save", problem);
            let rest = Rect {
                w: footer.w - 96.0,
                ..footer
            };
            buttons(ui, rest, interactive, &[("Cancel", Role::Other)])
        } else {
            buttons(
                ui,
                footer,
                interactive,
                &[("Cancel", Role::Other), ("Save", Role::Primary)],
            )
        };
        if pressed == Some(1)
            && let (Ok(scene), Some(width), Some(height)) = (scene, size(&width), size(&height))
        {
            let window = &mut self.project_window;
            window.start_scene = scene;
            window.width = width.clamp(1.0, 16384.0);
            window.height = height.clamp(1.0, 16384.0);
            window.fullscreen = fullscreen;
            window.resizable = resizable;
            window.transparent = transparent;
            window.decorations = decorations;
            window.allow_movement = allow_movement;
            match save_project_window_settings(&self.project_root, &self.project_window) {
                Ok(()) => {
                    self.status = "Saved project settings".to_string();
                    self.dirty = true;
                }
                Err(error) => {
                    let message = format!("The project settings can't be saved: {error}");
                    self.popup = Some(Popup::Error {
                        message,
                        copied: false,
                    });
                }
            }
        } else if pressed.is_none() && !dismissed {
            self.popup = Some(Popup::ProjectWindow {
                start_scene,
                width,
                height,
                fullscreen,
                resizable,
                transparent,
                decorations,
                allow_movement,
            });
        }
    }

    // ---- Colors ------------------------------------------------------------

    /// Offer a picked color again later. Called when the picker has closed.
    pub(super) fn finish_picking(&mut self) {
        if let Some((before, color)) = self.picking.take()
            && before != color
        {
            color_picker::remember(&mut self.config.recent_colors, color);
            self.dirty = true;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_color_picker_panel(
        &mut self,
        ui: &mut Ui,
        x: f32,
        y: f32,
        mut rgba: [u8; 4],
        mut hue: f32,
        w: f32,
        h: f32,
        interactive: bool,
    ) -> ColorPickerPanelResponse {
        let (before, _) = *self.picking.get_or_insert((rgba, rgba));
        let hsv = self.config.layout.hsv_picker;
        let (width, height) = (280.0, if hsv { 284.0 } else { 256.0 });
        let px = x.min(w - width - 4.0).max(2.0);
        let py = y.min(h - height - 4.0).max(2.0);
        let rect = Rect::new(px, py, width, height);
        self.popup_block = Some(rect);
        color_picker::panel(ui, rect);
        ui.painter
            .text(px + 10.0, py + 9.0, "Color", 13.0, ui.theme.text);
        let modes = Rect::new(px + width - 114.0, py + 6.0, 104.0, 22.0);
        if let Some(mode) = ui.segmented(modes, &["Square", "Sliders"], usize::from(!hsv))
            && interactive
        {
            self.config.layout.hsv_picker = mode == 0;
            self.dirty = true;
        }

        let old = rgba;
        let mut picked = false;
        let top = py + 36.0;
        if hsv {
            let square = Rect::new(px + 10.0, top, 172.0, 128.0);
            let hues = Rect::new(px + 192.0, top, 16.0, 128.0);
            let alphas = Rect::new(px + 218.0, top, 16.0, 128.0);
            picked |= color_picker::square(ui, "color-picker-sv", square, &mut rgba, hue);
            picked |= color_picker::hue_strip(ui, "color-picker-hue", hues, &mut rgba, &mut hue);
            picked |= color_picker::alpha_strip(ui, "color-picker-alpha", alphas, &mut rgba);
        } else {
            for (index, letter) in ["R", "G", "B", "A"].iter().enumerate() {
                let y = top + index as f32 * 32.0;
                ui.painter
                    .text(px + 12.0, y + 4.0, letter, 13.0, ui.theme.text_dim);
                let slider = Rect::new(px + 30.0, y + 2.0, 140.0, 20.0);
                if let Some(value) = ui.slider(slider, rgba[index] as f32, 0.0, 255.0) {
                    rgba[index] = value.round() as u8;
                }
                let field = Rect::new(px + 182.0, y + 1.0, 52.0, 22.0);
                let response =
                    ui.text_field(&format!("cp_{index}"), field, &rgba[index].to_string());
                if response.changed
                    && let Ok(value) = response.text.trim().parse::<i64>()
                {
                    rgba[index] = value.clamp(0, 255) as u8;
                }
            }
        }
        color_picker::before_after(
            ui,
            Rect::new(px + 244.0, top, 26.0, 128.0),
            before,
            &mut rgba,
        );

        let mut y = top + 136.0;
        ui.painter
            .text(px + 12.0, y + 4.0, "#", 13.0, ui.theme.text_dim);
        color_picker::hex_field(
            ui,
            "cp_hex",
            Rect::new(px + 24.0, y, 92.0, 22.0),
            &mut rgba,
            true,
        );
        let copy = Rect::new(px + 120.0, y, 24.0, 22.0);
        if ui.icon_toggle(copy, icon::CONTENT_COPY, false, ui.theme.text_dim) && interactive {
            let text = crate::editor::theme::hex_text(rgba);
            if ui::write_clipboard(&text) {
                self.status = format!("Copied {text}");
            }
        }
        ui.tooltip(copy, "Copy the hex color");
        let opacity = format!("{}% solid", (rgba[3] as f32 / 2.55).round());
        let opacity_w = ui.painter.text_width(&opacity, 12.0);
        ui.painter.text(
            rect.right() - 10.0 - opacity_w,
            y + 4.0,
            &opacity,
            12.0,
            ui.theme.text_dim,
        );
        y += 30.0;
        if hsv {
            let fields = Rect::new(px + 12.0, y, width - 22.0, 22.0);
            color_picker::channel_fields(ui, "cp", fields, &mut rgba, true);
            y += 30.0;
        }
        let offered = color_picker::offered(&self.config.recent_colors, 24);
        let (clicked, _) = color_picker::swatches(ui, px + 11.0, y, width - 22.0, &offered, rgba);
        if let Some(color) = clicked {
            rgba = color;
        }

        // While dragging, the hue stays where it is even as the color turns grey.
        if !interactive {
            rgba = old;
        } else if rgba != old && !picked {
            hue = color_picker::hue_of(rgba, hue);
        }
        if picked {
            ui.wants_redraw = true;
        }
        self.picking = Some((before, rgba));
        let clicked_outside = interactive
            && ui.input.mouse_pressed
            && !rect.contains(ui.input.mouse_x, ui.input.mouse_y);
        if clicked_outside {
            self.finish_picking();
        }
        ColorPickerPanelResponse {
            rgba,
            hue,
            changed: rgba != old,
            open: !clicked_outside,
        }
    }
}

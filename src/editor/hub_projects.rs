//! The two panels of the Hub: a new project, and the projects opened before.

use super::*;
use crate::ProjectKind;

const KINDS: [(ProjectKind, &str, &str); 3] = [
    (
        ProjectKind::TwoD,
        "2D game",
        "Sprites, tilemaps and 2D physics.",
    ),
    (
        ProjectKind::ThreeD,
        "3D game",
        "Meshes, lights and 3D physics.",
    ),
    (
        ProjectKind::Native,
        "Native app",
        "A desktop application with the system's own controls. For desktop only.",
    ),
];

const ROW_H: f32 = 54.0;
/// With more projects than this, there is a search field.
const SEARCH_FROM: usize = 6;

/// How long ago a time in seconds since 1970 was.
fn opened(now: u64, then: u64) -> String {
    let count =
        |count: u64, unit: &str| format!("{count} {unit}{} ago", if count == 1 { "" } else { "s" });
    match now.saturating_sub(then) / 60 {
        _ if then == 0 => String::new(),
        0..=1 => "Just now".to_string(),
        minutes @ 2..=59 => count(minutes, "minute"),
        minutes @ 60..=1_439 => count(minutes / 60, "hour"),
        minutes @ 1_440..=43_199 => count(minutes / 1_440, "day"),
        minutes @ 43_200..=525_599 => count(minutes / 43_200, "month"),
        minutes => count(minutes / 525_600, "year"),
    }
}

/// Which recent projects a search finds, by name or folder.
fn find(recents: &[RecentProject], query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    (0..recents.len())
        .filter(|index| {
            let project = &recents[*index];
            query.is_empty()
                || project.name.to_lowercase().contains(&query)
                || project
                    .path
                    .to_string_lossy()
                    .to_lowercase()
                    .contains(&query)
        })
        .collect()
}

/// Text on one line with its middle left out if it is too long, so that both
/// ends of a path can be read.
fn shorten(ui: &Ui, text: &str, size: f32, width: f32) -> String {
    if ui.painter.text_width(text, size) <= width {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let cut = |keep: usize| -> String {
        let tail = keep - keep / 3;
        let start = chars[..keep / 3].iter();
        start
            .chain(&['…'])
            .chain(&chars[chars.len() - tail..])
            .collect()
    };
    // The most characters that still fit.
    let (mut fits, mut too_long) = (0, chars.len());
    while too_long - fits > 1 {
        let middle = (fits + too_long) / 2;
        if ui.painter.text_width(&cut(middle), size) <= width {
            fits = middle;
        } else {
            too_long = middle;
        }
    }
    cut(fits)
}

impl HubApp {
    /// Why the new project can't be created, if it can't.
    fn new_project_problem(&self) -> Option<&'static str> {
        let (name, parent) = (self.project_name.trim(), self.parent_dir.trim());
        if name.is_empty() {
            Some("Give the project a name.")
        } else if name == "." || name == ".." || name.contains(['/', '\\']) {
            Some("The name can't have slashes in it.")
        } else if parent.is_empty() {
            Some("Choose a folder to put it in.")
        } else if PathBuf::from(parent).join(name).exists() {
            Some("There is already something with this name there.")
        } else {
            None
        }
    }

    pub(super) fn draw_new_project(&mut self, ui: &mut Ui, area: Rect, interactive: bool) {
        let theme = ui.theme.clone();
        ui.painter.fill_round_rect(area, PANEL_RADIUS, theme.panel);
        ui.painter
            .stroke_round_rect(area, PANEL_RADIUS, theme.border);
        let (x, width) = (area.x + 14.0, area.w - 28.0);
        ui.painter.icon_centered(
            x + 10.0,
            area.y + 25.0,
            icon::ADD_CIRCLE,
            20.0,
            theme.accent,
        );
        ui.painter
            .text(x + 28.0, area.y + 14.0, "New project", 17.0, theme.text);

        let kinds = Rect::new(x, area.y + 44.0, width, 28.0);
        let current = KINDS
            .iter()
            .position(|(kind, ..)| *kind == self.project_kind)
            .unwrap_or(0);
        let labels = KINDS.map(|(_, label, _)| label);
        if let Some(index) = ui.segmented(kinds, &labels, current)
            && interactive
        {
            self.project_kind = KINDS[index].0;
        }
        for (index, (_, _, about)) in KINDS.iter().enumerate() {
            let part = kinds.w / KINDS.len() as f32;
            ui.tooltip(
                Rect::new(kinds.x + part * index as f32, kinds.y, part, kinds.h),
                about,
            );
        }

        ui.painter
            .text(x, area.y + 80.0, "Name", 12.0, theme.text_dim);
        let field = Rect::new(x, area.y + 97.0, width, 28.0);
        let name = ui.text_field_with(
            "hub_project_name",
            field,
            &self.project_name,
            "my-game",
            0.0,
        );
        if name.changed {
            self.project_name = name.text;
        }

        ui.painter
            .text(x, area.y + 131.0, "Location", 12.0, theme.text_dim);
        let field = Rect::new(x, area.y + 148.0, width - 42.0, 28.0);
        let location = ui.text_field_with("hub_parent_dir", field, &self.parent_dir, "Folder", 0.0);
        if location.changed {
            self.parent_dir = location.text;
        }
        let choose = Rect::new(area.right() - 48.0, field.y, 34.0, field.h);
        let choose_clicked = ui.quiet_icon_button(choose, icon::FOLDER_OPEN, "");
        ui.tooltip(choose, "Choose a folder");
        if interactive
            && choose_clicked
            && let Some(path) = rfd::FileDialog::new()
                .set_title("Choose Project Location")
                .pick_folder()
        {
            self.parent_dir = path.to_string_lossy().to_string();
        }

        // Where it goes, or what is wrong.
        let problem = self.new_project_problem();
        let line = Rect::new(x, area.y + 181.0, width, 16.0);
        match problem {
            Some(problem) => {
                ui.painter
                    .icon_centered(x + 7.0, line.y + 8.0, icon::WARNING, 13.0, theme.danger);
                ui.painter.text_clipped(
                    x + 18.0,
                    line.y,
                    problem,
                    11.0,
                    theme.danger,
                    width - 18.0,
                );
            }
            None => {
                let path = PathBuf::from(self.parent_dir.trim()).join(self.project_name.trim());
                let path = path.to_string_lossy();
                let short = shorten(ui, &path, 11.0, width);
                ui.painter.text(x, line.y, &short, 11.0, theme.text_dim);
                ui.tooltip(line, &path);
            }
        }

        ui.painter
            .text(x, area.y + 211.0, "Language", 12.0, theme.text_dim);
        let field = Rect::new(
            area.x + 90.0,
            area.y + 204.0,
            area.right() - 104.0 - area.x,
            28.0,
        );
        if self.draw_language_field(ui, field) && interactive {
            self.language_menu = Some(field);
            ui.wants_redraw = true;
        }

        let git = Rect::new(x, area.y + 243.0, 20.0, 20.0);
        let label = "Create a Git repository";
        let label_w = ui.painter.text_width(label, 12.0);
        let mut value = ui.checkbox(git, self.git);
        ui.painter
            .text(git.right() + 8.0, git.y + 3.0, label, 12.0, theme.text);
        if ui.hovered(Rect::new(git.right(), git.y, label_w + 12.0, git.h))
            && ui.input.mouse_pressed
        {
            value = Some(!self.git);
        }
        if let Some(value) = value.filter(|_| interactive) {
            self.git = value;
            ui.wants_redraw = true;
        }

        let create = Rect::new(x, area.bottom() - 46.0, width, 32.0);
        if let Some(problem) = problem {
            ui.disabled_button(create, "Create project", problem);
        } else if ui.icon_button(create, icon::ADD, "Create project") && interactive {
            self.create_project();
        }
        // Enter says what is wrong at the bottom of the window, too.
        if interactive && ui.input.enter && self.recent_row.is_none() {
            self.create_project();
        }
    }

    pub(super) fn draw_open_and_recent(&mut self, ui: &mut Ui, area: Rect, interactive: bool) {
        let theme = ui.theme.clone();
        ui.painter.fill_round_rect(area, PANEL_RADIUS, theme.panel);
        ui.painter
            .stroke_round_rect(area, PANEL_RADIUS, theme.border);
        let (x, width) = (area.x + 14.0, area.w - 28.0);
        ui.painter
            .icon_centered(x + 10.0, area.y + 25.0, icon::HISTORY, 19.0, theme.accent);
        ui.painter
            .text(x + 28.0, area.y + 14.0, "Recent projects", 17.0, theme.text);
        let load = Rect::new(area.right() - 144.0, area.y + 10.0, 130.0, 30.0);
        let load_clicked = ui.quiet_icon_button(load, icon::FOLDER_OPEN, "Open folder");
        ui.tooltip(load, "Open a project that isn't listed here");
        if interactive
            && load_clicked
            && let Some(path) = rfd::FileDialog::new()
                .set_title("Open NeoLOVE Project")
                .pick_folder()
        {
            self.open_project(path);
        }

        let mut top = area.y + 52.0;
        if self.recents.is_empty() {
            let list = Rect::new(x, top, width, area.bottom() - top - 14.0);
            let y = list.y + ((list.h - 76.0) * 0.4).max(0.0);
            let hint = "Projects you create or open are listed here.";
            ui.empty_state(list, y, icon::FOLDER_OPEN, "No projects yet", hint);
            return;
        }

        if self.recents.len() > SEARCH_FROM {
            let field = Rect::new(x, top, width, 28.0);
            let query = self.recent_query.clone();
            let search = ui.search_field("hub_search", field, &query, "Search projects");
            if search.changed {
                self.recent_query = search.text;
                self.recent_scroll = 0.0;
                self.recent_row = None;
            }
            top += 38.0;
        }
        let shown = find(&self.recents, &self.recent_query);
        if shown.is_empty() {
            let text = format!("No project is called \"{}\"", self.recent_query.trim());
            ui.painter
                .text_clipped(x + 2.0, top + 6.0, &text, 13.0, theme.text_dim, width);
            return;
        }

        let list = Rect::new(x, top, width, (area.bottom() - top - 10.0).max(0.0));
        let content = shown.len() as f32 * ROW_H;
        let hidden = (content - list.h).max(0.0);
        if interactive && ui.hovered(list) {
            self.recent_scroll -= ui.input.scroll * ROW_H;
        }
        if interactive && ui.input.nudge_y != 0.0 {
            // The arrow keys go through the list, and Enter opens a project.
            let last = shown.len() - 1;
            let row = match self.recent_row {
                None if ui.input.nudge_y > 0.0 => 0,
                None => last,
                Some(row) if ui.input.nudge_y > 0.0 => (row + 1).min(last),
                Some(row) => row.saturating_sub(1).min(last),
            };
            self.recent_row = Some(row);
            let row = row as f32 * ROW_H;
            self.recent_scroll = self.recent_scroll.min(row).max(row + ROW_H - list.h);
            ui.wants_redraw = true;
        } else if interactive && (ui.input.mouse_pressed || !ui.input.typed.is_empty()) {
            self.recent_row = None;
        }
        self.recent_scroll = self.recent_scroll.clamp(0.0, hidden);

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |time| time.as_secs());
        let clip = ui.painter.push_clip(list);
        let outer = ui.input_clip();
        if interactive {
            ui.set_input_clip(list);
        }
        let row_w = if hidden > 0.0 { list.w - 10.0 } else { list.w };
        let mut forget = None;
        for (position, index) in shown.into_iter().enumerate() {
            let y = list.y + position as f32 * ROW_H - self.recent_scroll;
            if y > list.bottom() || y + ROW_H < list.y {
                continue;
            }
            let project = self.recents[index].clone();
            // Rows arrive one after another when the Hub opens.
            let key = ui::motion::key("recent_row", &project.path.to_string_lossy(), 0.0, 0.0);
            let arrived =
                ui::motion::since_change(key, 0, 0.2 + position.min(12) as f32 * 0.05, true);
            ui.wants_redraw |= arrived < 1.0;
            let fade = ui.painter.set_fade(ui.painter.fade() * arrived);
            let row = Rect::new(list.x, y + (1.0 - arrived) * 10.0, row_w, ROW_H - 8.0);
            let marked = self.recent_row == Some(position);
            let clicked = self.draw_recent_row(ui, row, &project, now, marked);
            ui.painter.set_fade(fade);
            match clicked {
                Some(RowClick::Open) if interactive => self.open_project(project.path),
                Some(RowClick::Forget) if interactive => forget = Some(project),
                _ if marked && interactive && ui.input.enter => self.open_project(project.path),
                _ => {}
            }
        }
        ui.restore_input_clip(outer);
        ui.painter.set_clip_raw(clip);
        ui.scroll_thumb(
            Rect::new(list.x, list.y, list.w + 6.0, list.h),
            content,
            self.recent_scroll,
        );
        if let Some(project) = forget {
            self.recents.retain(|other| other.path != project.path);
            self.status = match crate::editor::forget_recent_project(&project.path) {
                Ok(()) => {
                    format!(
                        "{} is no longer listed. Its files are still there.",
                        project.name
                    )
                }
                Err(error) => error,
            };
        }
    }

    fn draw_recent_row(
        &mut self,
        ui: &mut Ui,
        row: Rect,
        project: &RecentProject,
        now: u64,
        marked: bool,
    ) -> Option<RowClick> {
        let theme = ui.theme.clone();
        let hovered = ui.hovered(row);
        let path = project.path.to_string_lossy();
        ui.painter
            .fill_round_rect(row, INSET_RADIUS, theme.panel_alt);
        let lit = ui.highlight(
            "recent",
            &path,
            row,
            INSET_RADIUS,
            theme.button_active,
            hovered || marked,
        );
        if lit > 0.01 {
            let accent = ui::with_alpha_scaled(theme.accent, lit);
            ui.painter.stroke_round_rect(row, INSET_RADIUS, accent);
        }
        let face = ui::mix_rgba(theme.panel_alt, theme.button_active, lit);
        let text = ui::readable_text_color(face, theme.text);
        let quiet = ui::readable_text_color(face, theme.text_dim);

        // The language's logo says more than a folder would.
        let language = *self
            .recent_languages
            .entry(project.path.clone())
            .or_insert_with(|| crate::ProjectLanguage::read(&project.path).ok());
        let logo = Rect::new(row.x + 12.0, row.y + row.h * 0.5 - 11.0, 22.0, 22.0);
        match language {
            Some(language) => self.icons.draw(&mut ui.painter, logo, language, text),
            None => {
                let (cx, cy) = (logo.x + 11.0, logo.y + 11.0);
                ui.painter.icon_centered(cx, cy, icon::FOLDER, 19.0, quiet);
            }
        }

        let forget = Rect::new(row.right() - 32.0, row.y + row.h * 0.5 - 12.0, 24.0, 24.0);
        let when = opened(now, project.last_opened);
        let when_w = ui.painter.text_width(&when, 11.0);
        let right = if hovered {
            forget.x
        } else {
            row.right() - when_w - 12.0
        } - 8.0;
        let left = row.x + 46.0;
        ui.painter
            .text_clipped(left, row.y + 7.0, &project.name, 14.0, text, right - left);
        let folder = shorten(ui, &path, 11.0, right - left);
        ui.painter
            .text_clipped(left, row.y + 26.0, &folder, 11.0, quiet, right - left);
        if hovered {
            let clicked = ui.icon_toggle(forget, icon::CLOSE, false, quiet);
            ui.tooltip(forget, "Take off this list. The files stay.");
            if clicked {
                return Some(RowClick::Forget);
            }
        } else {
            ui.painter.text(
                row.right() - when_w - 12.0,
                row.y + 16.0,
                &when,
                11.0,
                quiet,
            );
        }
        (hovered && ui.input.mouse_pressed).then_some(RowClick::Open)
    }
}

enum RowClick {
    Open,
    Forget,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::ui::Painter;

    fn project(name: &str) -> RecentProject {
        RecentProject {
            name: name.to_string(),
            path: PathBuf::from("/games").join(name),
            last_opened: 0,
        }
    }

    #[test]
    fn times_and_searches_read_well() {
        let now = 1_800_000_000;
        assert_eq!(opened(now, now - 30), "Just now");
        assert_eq!(opened(now, now + 500), "Just now");
        assert_eq!(opened(now, now - 3_600), "1 hour ago");
        assert_eq!(opened(now, now - 3 * 86_400), "3 days ago");
        assert_eq!(opened(now, 0), "");
        let recents = [project("space"), project("Castle")];
        assert_eq!(find(&recents, " castle "), [1]);
        assert_eq!(find(&recents, "games"), [0, 1]);
        assert!(find(&recents, "zebra").is_empty());
    }

    #[test]
    fn arrows_and_enter_open_a_recent_project() {
        let folder =
            std::env::temp_dir().join(format!("neolove-hub-keys-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut hub = HubApp::new(EditorConfig::default(), folder.join("config.json"));
        hub.onboarding = false;
        hub.parent_dir = folder.to_string_lossy().to_string();
        let mut made = Vec::new();
        for name in ["one", "two"] {
            let (kind, language) = (ProjectKind::TwoD, crate::ProjectLanguage::Luau);
            let path = folder.join(name);
            made.push(crate::create_project_at(&path, name, kind, language, false).unwrap());
        }
        hub.recents = made
            .iter()
            .map(|path| RecentProject {
                path: path.clone(),
                ..project("made")
            })
            .collect();
        let fonts = ui::load_fonts().unwrap();
        let mut pixels = vec![0u32; 940 * 620];
        let mut frame = |hub: &mut HubApp, input: ui::FrameInput| {
            let painter = Painter::new(&mut pixels, 940, 620, fonts.clone());
            let theme = hub_theme(&hub.config.theme);
            let mut ui = Ui::new(painter, input, theme, None, String::new(), 0, None, None);
            hub.frame(&mut ui);
        };
        for _ in 0..2 {
            frame(
                &mut hub,
                ui::FrameInput {
                    nudge_y: 1.0,
                    ..Default::default()
                },
            );
        }
        assert_eq!(hub.recent_row, Some(1));
        frame(
            &mut hub,
            ui::FrameInput {
                enter: true,
                ..Default::default()
            },
        );
        assert_eq!(hub.launch_project.take(), Some(made[1].clone()));
        assert!(
            !folder.join("my-game").exists(),
            "Enter didn't create a project as well"
        );

        // A name that is taken is said so, and nothing is created.
        hub.recent_row = None;
        hub.project_name = "one".to_string();
        assert!(hub.new_project_problem().is_some());
        frame(
            &mut hub,
            ui::FrameInput {
                enter: true,
                ..Default::default()
            },
        );
        assert!(hub.launch_project.is_none() && !hub.status.is_empty());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}

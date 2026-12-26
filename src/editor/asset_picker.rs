//! The list for choosing an image, a sound or another file of the project.

use super::*;
use crate::editor::dialog::{Dialog, Role, Tone, buttons};

const ROW_H: f32 = 26.0;

impl AssetKind {
    /// What to do when the project has no such file.
    fn hint(self) -> &'static str {
        match self {
            Self::Image => "Put .png, .jpg or .webp files in the project's folder.",
            Self::Font => "Put .ttf or .otf files in the project's folder.",
            Self::Sound => "Put .wav, .ogg or .mp3 files in the project's folder.",
            Self::Mesh => "Put .glb, .gltf or .obj files in the project's folder.",
            Self::Material | Self::PhysicsMaterial | Self::Shader | Self::Animation => {
                "Create one with the + button of the Project panel."
            }
        }
    }
}

/// The files a search finds: names that start with it, then any other match.
fn find<'a>(files: &'a [String], query: &str) -> Vec<&'a String> {
    let query = query.trim().to_lowercase();
    let mut found: Vec<(bool, &String)> = files
        .iter()
        .filter_map(|path| {
            let lower = path.to_lowercase();
            let name = lower.rsplit('/').next().unwrap_or(&lower);
            lower
                .contains(&query)
                .then_some((!name.starts_with(&query), path))
        })
        .collect();
    found.sort_by_key(|(other, _)| *other);
    found.into_iter().map(|(_, path)| path).collect()
}

impl EditorApp {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_asset_picker(
        &mut self,
        ui: &mut Ui,
        target: AssetTarget,
        kind: AssetKind,
        files: Vec<String>,
        mut query: String,
        mut scroll: f32,
        w: f32,
        h: f32,
        interactive: bool,
    ) {
        if !interactive {
            self.reset_popup_row();
        }
        let has_preview = matches!(kind, AssetKind::Image | AssetKind::Sound);
        let mut paths = find(&files, &query);
        let count = format!("{} in this project", files.len());
        let area = Dialog {
            glyph: kind.glyph(),
            title: kind.title(),
            subtitle: &count,
            tone: Tone::Normal,
            body: (if has_preview { 700.0 } else { 460.0 }, 330.0),
            footer: true,
        }
        .begin(ui, w, h, interactive);
        let body = area.body;
        let preview_w = if has_preview && body.w >= 560.0 {
            230.0
        } else {
            0.0
        };
        let list_w = if preview_w > 0.0 {
            body.w - preview_w - 12.0
        } else {
            body.w
        };

        let enter = interactive && ui.input.enter;
        ui.input.enter = false;
        let field = Rect::new(body.x, body.y + 2.0, list_w, 26.0);
        let search = ui.search_field("asset_picker_search", field, &query, "Search files");
        if search.changed {
            query = search.text;
            scroll = 0.0;
            self.popup_row = None;
            paths = find(&files, &query);
        }

        // "None" comes first, except in a search.
        let none = usize::from(query.trim().is_empty());
        let rows = paths.len() + none;
        let list = Rect::new(
            body.x,
            field.bottom() + 6.0,
            list_w,
            body.bottom() - field.bottom() - 6.0,
        );
        let content = rows as f32 * ROW_H;
        if interactive && ui.hovered(list) {
            scroll -= ui.input.scroll * ROW_H * 2.0;
        }
        let first = none.min(rows.saturating_sub(1));
        if interactive && ui.input.nudge_y != 0.0 && rows > 0 {
            let down = ui.input.nudge_y > 0.0;
            let row = self.popup_row.map_or(if down { 0 } else { first }, |row| {
                if down {
                    (row + 1) % rows
                } else {
                    (row + rows - 1) % rows
                }
            });
            self.popup_row = Some(row);
            let top = row as f32 * ROW_H;
            scroll = scroll.min(top).max(top + ROW_H - list.h);
        }
        scroll = scroll.clamp(0.0, (content - list.h).max(0.0));
        let moved = self.pointer_moved(ui);

        let mut chosen: Option<String> = None;
        let clip = ui.painter.push_clip(list);
        ui.set_input_clip(list);
        let visible = (scroll / ROW_H) as usize;
        for index in (0..rows).skip(visible).take((list.h / ROW_H) as usize + 2) {
            let row = Rect::new(
                list.x,
                list.y + index as f32 * ROW_H - scroll,
                list.w - 8.0,
                ROW_H,
            );
            if moved && ui.hovered(row) {
                self.popup_row = Some(index);
            }
            let path = index.checked_sub(none).map(|index| paths[index].as_str());
            let marked = self.popup_row.unwrap_or(first) == index;
            let glyph = if path.is_some() {
                kind.glyph()
            } else {
                icon::CLOSE
            };
            let clicked = ui.menu_row(row, glyph, path.unwrap_or("None"), false, marked, false);
            if (clicked || marked && enter) && interactive {
                chosen = Some(path.unwrap_or_default().to_string());
            }
        }
        ui.reset_input_clip();
        ui.painter.set_clip_raw(clip);
        ui.scroll_thumb(list, content, scroll);
        if paths.is_empty() {
            let (title, hint) = if files.is_empty() {
                (
                    "There is nothing to choose from yet".to_string(),
                    kind.hint(),
                )
            } else {
                (
                    format!("Nothing is called \"{}\"", query.trim()),
                    "Try another part of the name.",
                )
            };
            let y = list.y + none as f32 * ROW_H + 12.0;
            ui.empty_state(list, y, kind.glyph(), &title, hint);
        }
        if preview_w > 0.0 {
            let row = self.popup_row.unwrap_or(first);
            let shown = row
                .checked_sub(none)
                .and_then(|index| paths.get(index))
                .map(|path| path.as_str());
            let preview = Rect::new(list.right() + 12.0, body.y + 2.0, preview_w, body.h - 2.0);
            self.draw_asset_preview(ui, preview, kind, shown);
        }

        let cancelled = buttons(ui, area.footer, interactive, &[("Cancel", Role::Other)]).is_some();
        if let Some(path) = chosen {
            self.reset_popup_row();
            self.assign_asset(target, kind, path);
            ui.clear_focus();
        } else if cancelled || area.dismissed {
            ui.clear_focus();
        } else {
            self.popup = Some(Popup::Asset {
                target,
                kind,
                files,
                query,
                scroll,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_start_with_the_search_come_first() {
        let files = ["art/big-tree.png", "Tree.png", "tree/bark.png"].map(String::from);
        assert_eq!(
            find(&files, "tree"),
            ["Tree.png", "art/big-tree.png", "tree/bark.png"]
        );
        assert_eq!(find(&files, "").len(), 3);
        assert!(find(&files, "rock").is_empty());
    }
}

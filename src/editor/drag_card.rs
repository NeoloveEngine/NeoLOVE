//! The card that follows the pointer while something is dragged: an entity,
//! a component, a script, a mesh, an image or a prefab.

use super::*;

/// How far the pointer moves before a press counts as a drag.
const DRAG_DISTANCE: f32 = 4.0;
const CARD_H: f32 = 24.0;
const CARD_MAX_W: f32 = 280.0;
const DROP_SECONDS: f32 = 0.13;

#[derive(Clone, Debug, PartialEq)]
struct Carried {
    glyph: char,
    name: String,
    /// More than one entity can be dragged at once.
    count: usize,
}

#[derive(Default)]
pub(super) struct DragCard {
    pressed_at: Option<(f32, f32)>,
    pub(super) moved: bool,
    carried: Option<Carried>,
    /// What dropping here would do, told by whatever is under the pointer.
    hint: Option<String>,
    position: (f32, f32),
    dropped: Option<Instant>,
}

/// Drags kept out of the way of a window the pointer isn't in.
#[derive(Default)]
pub(super) struct SetAsideDrags {
    reparent: Option<u64>,
    reference: Option<InspectorReferenceDrag>,
    prefab: Option<PathBuf>,
    script: Option<PathBuf>,
    mesh: Option<PathBuf>,
    image: Option<PathBuf>,
}

impl EditorApp {
    /// The pointer of only one window can carry things. The others must
    /// neither take a drop nor end the drag.
    pub(super) fn set_aside_drags(&mut self, window: Option<EditorWidget>) -> Option<SetAsideDrags> {
        (self.drag_window != window).then(|| SetAsideDrags {
            reparent: self.reparent_drag.take(),
            reference: self.inspector_reference_drag.take(),
            prefab: self.prefab_drag.take(),
            script: self.script_drag.take(),
            mesh: self.mesh_drag.take(),
            image: self.image_drag.take(),
        })
    }

    pub(super) fn put_back_drags(&mut self, aside: Option<SetAsideDrags>) {
        let Some(aside) = aside else {
            return;
        };
        self.reparent_drag = aside.reparent.or(self.reparent_drag.take());
        self.inspector_reference_drag = aside.reference.or(self.inspector_reference_drag.take());
        self.prefab_drag = aside.prefab.or(self.prefab_drag.take());
        self.script_drag = aside.script.or(self.script_drag.take());
        self.mesh_drag = aside.mesh.or(self.mesh_drag.take());
        self.image_drag = aside.image.or(self.image_drag.take());
    }

    /// End what is being dragged when nothing took it.
    pub(super) fn cancel_released_drags(&mut self, ui: &Ui) {
        if !ui.input.mouse_down {
            self.script_drag = None;
            self.mesh_drag = None;
            self.image_drag = None;
            self.inspector_reference_drag = None;
            self.reparent_drag = None;
        }
    }

    /// Note a press before the panels see it.
    pub(super) fn track_drag(&mut self, ui: &Ui) {
        let pointer = (ui.input.mouse_x, ui.input.mouse_y);
        let card = &mut self.drag_card;
        if ui.input.mouse_pressed {
            card.pressed_at = Some(pointer);
            card.moved = false;
        }
        if let Some(from) = card.pressed_at {
            card.moved |= (pointer.0 - from.0).hypot(pointer.1 - from.1) >= DRAG_DISTANCE;
        }
        card.hint = None;
    }

    /// Something is being dragged, rather than just clicked.
    pub(super) fn is_dragging_item(&self) -> bool {
        self.drag_card.moved && self.carried().is_some()
    }

    /// Say on the card what dropping it here does.
    pub(super) fn hint_drop(&mut self, hint: String) {
        self.drag_card.hint = Some(hint);
    }

    #[cfg(test)]
    pub(super) fn drop_hint(&self) -> Option<&str> {
        self.drag_card.hint.as_deref()
    }

    fn carried(&self) -> Option<Carried> {
        let file = |path: &Path, glyph: char| Carried {
            glyph,
            name: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            count: 1,
        };
        if let Some(path) = &self.script_drag {
            return Some(file(path, icon::CODE));
        }
        if let Some(path) = self.mesh_drag.as_ref().or(self.prefab_drag.as_ref()) {
            return Some(file(path, icon::VIEW_IN_AR));
        }
        if let Some(path) = &self.image_drag {
            return Some(file(path, icon::IMAGE));
        }
        if let Some(InspectorReferenceDrag::Component(reference)) = &self.inspector_reference_drag {
            let component = self.scene.entity(reference.entity)?.components.get(reference.component)?;
            return Some(Carried {
                glyph: component_icon(component),
                name: match component {
                    Component::Script { path, .. } if !path.is_empty() => file(Path::new(path), icon::CODE).name,
                    _ => component.label().to_string(),
                },
                count: 1,
            });
        }
        let id = match &self.inspector_reference_drag {
            Some(InspectorReferenceDrag::Entity { id, .. }) => *id,
            _ => self.reparent_drag?,
        };
        let entity = self.scene.entity(id)?;
        Some(Carried {
            glyph: entity.components.first().map_or(icon::VIEW_IN_AR, component_icon),
            name: entity.name.clone(),
            count: if self.is_selected(id) { self.selection_ids_ordered().len().max(1) } else { 1 },
        })
    }

    /// Draw the card on top of everything else in the window.
    pub(super) fn draw_drag_card(&mut self, ui: &mut Ui) {
        let (w, h) = (ui.painter.width(), ui.painter.height());
        let carried = self.carried().filter(|_| self.drag_card.moved && ui.input.mouse_down);
        if !ui.input.mouse_down {
            self.drag_card.pressed_at = None;
            self.drag_card.moved = false;
        }
        let card = &mut self.drag_card;
        if carried.is_some() {
            card.carried = carried;
            card.dropped = None;
            card.position = (ui.input.mouse_x, ui.input.mouse_y);
        } else if card.carried.is_some() && card.dropped.is_none() {
            card.dropped = Some(Instant::now());
        }
        let Some(carried) = card.carried.clone() else {
            return;
        };
        // Once dropped, the card shrinks away where it was let go.
        let left = card.dropped.map_or(1.0, |dropped| {
            if ui::motion::reduced() {
                0.0
            } else {
                (1.0 - dropped.elapsed().as_secs_f32() / DROP_SECONDS).max(0.0)
            }
        });
        if left <= 0.0 {
            card.carried = None;
            card.dropped = None;
            return;
        }
        let (mx, my) = card.position;
        let hint = card.hint.clone().filter(|_| card.dropped.is_none());
        ui.wants_redraw = true;

        let theme = self.config.theme.clone();
        // Tinted, to stand out from the panels it passes over.
        let face = ui::mix_rgba(theme.panel, theme.accent, 0.28);
        let badge = (carried.count > 1).then(|| carried.count.to_string());
        let badge_w = badge.as_ref().map_or(0.0, |text| ui.painter.text_width(text, 12.0) + 14.0);
        let name_w = ui.painter.text_width(&carried.name, 14.0);
        let hint_w = hint.as_ref().map_or(0.0, |hint| ui.painter.text_width(hint, 12.0));
        let wanted = (name_w + 36.0 + badge_w).max(hint_w + 20.0);
        let card_w = wanted.min(CARD_MAX_W).min((w - 8.0).max(60.0));
        let card_h = CARD_H + if hint.is_some() { 17.0 } else { 0.0 };
        // Under the pointer, held by its top left corner.
        let x = (mx + 5.0).min(w - card_w - 4.0).max(4.0);
        let y = (my + 7.0).min(h - card_h - 4.0).max(4.0);

        let clip = ui.painter.push_clip(Rect::new(0.0, 0.0, w, h));
        let appear = ui.begin_appear(ui::motion::key("drag_card", &carried.name, 0.0, 0.0), mx, my);
        let fade = ui.painter.set_fade(ui.painter.fade() * left);
        let transform = (left < 1.0).then(|| ui.painter.push_scale(mx, my, 0.9 + 0.1 * left));
        if carried.count > 1 {
            // The rest of the pile.
            let behind = Rect::new(x + 4.0, y + 4.0, card_w, card_h);
            ui.painter.fill_round_rect(behind, 5.0, ui::mix_rgba(theme.panel, theme.accent, 0.14));
            ui.painter.stroke_round_rect(behind, 5.0, theme.border);
        }
        let rect = Rect::new(x, y, card_w, card_h);
        ui.painter.fill_round_rect(Rect::new(x - 1.0, y + 2.0, card_w + 2.0, card_h + 2.0), 6.0, [0, 0, 0, 90]);
        ui.painter.fill_round_rect(rect, 5.0, face);
        ui.painter.stroke_round_rect(rect, 5.0, theme.accent);
        ui.icon(x + 15.0, y + CARD_H / 2.0, carried.glyph, 15.0, theme.accent);
        ui.painter.text_clipped(
            x + 28.0,
            y + (CARD_H - 14.0) / 2.0,
            &carried.name,
            14.0,
            ui::readable_text_color(face, theme.text),
            card_w - 36.0 - badge_w,
        );
        if let Some(text) = &badge {
            let badge = Rect::new(x + card_w - badge_w - 2.0, y + 4.0, badge_w - 2.0, CARD_H - 8.0);
            ui.painter.fill_round_rect(badge, 8.0, theme.accent);
            let color = ui::readable_text_color(theme.accent, [255, 255, 255, 255]);
            ui.painter.text(badge.x + 6.0, badge.y + 2.0, text, 12.0, color);
        }
        if let Some(hint) = &hint {
            ui.painter.text_clipped(x + 10.0, y + CARD_H - 1.0, hint, 12.0, ui::readable_text_color(face, ui::mix_rgba(theme.text_dim, theme.text, 0.4)), card_w - 18.0);
        }
        if let Some(previous) = transform {
            ui.painter.set_rotation_raw(previous);
        }
        ui.painter.set_fade(fade);
        ui.end_appear(appear);
        ui.painter.set_clip_raw(clip);
    }
}

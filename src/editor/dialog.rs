//! The frame and buttons that the editor's dialogs share.

use super::ui::{self, PANEL_RADIUS, Rect, Rgba, Ui, icon, with_alpha_scaled};

/// Height of a dialog's title, with a line of explanation or without.
const TITLE_H: f32 = 44.0;
const SUBTITLE_H: f32 = 60.0;
const FOOTER_H: f32 = 48.0;
const PAD: f32 = 18.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Normal,
    /// Something went wrong, or can't be undone.
    Danger,
}

impl Tone {
    pub(crate) fn color(self, ui: &Ui) -> Rgba {
        match self {
            Self::Normal => ui.theme.accent,
            Self::Danger => ui.theme.danger,
        }
    }
}

pub(crate) struct Dialog<'a> {
    pub glyph: char,
    pub title: &'a str,
    /// What the dialog is about, in one line. May be empty.
    pub subtitle: &'a str,
    pub tone: Tone,
    /// Room for what is between the title and the buttons.
    pub body: (f32, f32),
    pub footer: bool,
}

pub(crate) struct DialogArea {
    pub body: Rect,
    pub footer: Rect,
    /// The cross or Escape was pressed.
    pub dismissed: bool,
}

impl Dialog<'_> {
    /// Draw the frame over a dimmed editor. It shrinks to fit a small window.
    pub(crate) fn begin(self, ui: &mut Ui, w: f32, h: f32, interactive: bool) -> DialogArea {
        ui.painter.fill_rect(Rect::new(0.0, 0.0, w, h), ui::SCRIM);
        let title_h = if self.subtitle.is_empty() {
            TITLE_H
        } else {
            SUBTITLE_H
        };
        let footer_h = if self.footer { FOOTER_H } else { PAD };
        let width = (self.body.0 + PAD * 2.0).min(w - 16.0).max(120.0);
        let height = (self.body.1 + title_h + footer_h)
            .min(h - 16.0)
            .max(title_h + footer_h);
        let panel = Rect::new(
            ((w - width) * 0.5).round(),
            ((h - height) * 0.5).round(),
            width,
            height,
        );
        ui.shadow(panel);
        ui.painter
            .fill_round_rect(panel, PANEL_RADIUS, ui.theme.panel);
        ui.painter
            .stroke_round_rect(panel, PANEL_RADIUS, ui.theme.border);

        let tone = self.tone.color(ui);
        let (cx, cy) = (panel.x + PAD + 14.0, panel.y + title_h * 0.5 + 2.0);
        ui.painter
            .fill_circle(cx, cy, 15.0, with_alpha_scaled(tone, 0.16));
        ui.icon(cx, cy, self.glyph, 17.0, tone);
        let text_x = cx + 24.0;
        let room = panel.right() - 40.0 - text_x;
        let title_y = if self.subtitle.is_empty() {
            cy - 8.0
        } else {
            cy - 18.0
        };
        ui.painter
            .text_clipped(text_x, title_y, self.title, 16.0, ui.theme.text, room);
        if !self.subtitle.is_empty() {
            ui.painter.text_clipped(
                text_x,
                cy + 3.0,
                self.subtitle,
                12.0,
                ui.theme.text_dim,
                room,
            );
        }
        let close = Rect::new(panel.right() - 34.0, panel.y + 10.0, 24.0, 24.0);
        let closed = ui.icon_toggle(close, icon::CLOSE, false, ui.theme.text_dim);
        ui.tooltip(close, "Close (Esc)");

        let body = Rect::new(
            panel.x + PAD,
            panel.y + title_h,
            panel.w - PAD * 2.0,
            (panel.h - title_h - footer_h).max(0.0),
        );
        let footer = Rect::new(
            panel.x + PAD,
            panel.bottom() - 40.0,
            panel.w - PAD * 2.0,
            28.0,
        );
        DialogArea {
            body,
            footer,
            dismissed: interactive && (closed || ui.input.escape),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Role {
    Primary,
    Danger,
    Other,
}

/// Buttons at the right end of a dialog's footer, in reading order. Enter
/// presses the primary one. Returns the one pressed.
pub(crate) fn buttons(
    ui: &mut Ui,
    footer: Rect,
    interactive: bool,
    buttons: &[(&str, Role)],
) -> Option<usize> {
    let gap = 8.0;
    let widths: Vec<f32> = buttons
        .iter()
        .map(|(label, _)| (ui.painter.text_width(label, 14.0) + 28.0).max(88.0))
        .collect();
    let mut x =
        footer.right() - widths.iter().sum::<f32>() - gap * (buttons.len().max(1) - 1) as f32;
    let mut pressed = None;
    for (index, ((label, role), width)) in buttons.iter().zip(&widths).enumerate() {
        let rect = Rect::new(x, footer.y, *width, footer.h);
        let clicked = match role {
            Role::Primary => ui.primary_button(rect, label),
            Role::Danger => ui.button_colored(rect, label, ui.theme.danger, [255; 4]),
            Role::Other => ui.button(rect, label),
        };
        if clicked {
            pressed = Some(index);
        }
        x += width + gap;
    }
    let enter = ui
        .input
        .enter
        .then(|| buttons.iter().position(|(_, role)| *role == Role::Primary))
        .flatten();
    pressed.or(enter).filter(|_| interactive)
}

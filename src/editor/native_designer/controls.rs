//! Previews of the controls that hold data or other controls, and of a form's
//! menu bar, toolbar and status bar.

use super::{Zp, centered_text_y, dim};
use crate::editor::ui::{Rect, icon};
use crate::native_app::form::{Align, Column, Control, ControlKind, Form, Look, tree_items};
use crate::native_app::layout;
use crate::native_app::menu::{MenuItem, plain_text};

/// Text placed as the control's `align` says.
pub(super) fn aligned_text(p: &mut Zp, rect: Rect, text: &str, size: f32, color: [u8; 4], align: Align) {
    let spare = (rect.w - p.text_width(text, size)).max(0.0);
    let x = match align {
        Align::Right => rect.x + spare,
        Align::Center => rect.x + spare * 0.5,
        _ => rect.x,
    };
    p.text_clipped(x, centered_text_y(rect, size), text, size, color, rect.w);
}

pub(super) fn draw(p: &mut Zp, control: &Control, rect: Rect, look: &Look, text: [u8; 4], size: f32) {
    let radius = look.radius;
    let accent = dim(look.accent, control.enabled);
    let white = [255, 255, 255, 255];
    match control.kind {
        ControlKind::Tabs => {
            let page = Rect::new(rect.x, rect.y + layout::TAB_HEIGHT - 4.0, rect.w, rect.h - layout::TAB_HEIGHT + 4.0);
            p.fill_rect(page, look.field);
            p.stroke_rect(page, look.button_border);
            for (index, (tab, item)) in tabs(control, |text| p.text_width(text, size)).into_iter().enumerate() {
                let tab = Rect::new(rect.x + tab.x, rect.y + tab.y, tab.w, tab.h);
                if tab.x >= rect.right() {
                    break;
                }
                let current = index as i32 == control.selected.max(0);
                p.fill_rect(tab, if current { look.field } else { look.button });
                p.stroke_rect(tab, look.button_border);
                if current {
                    p.fill_rect(Rect::new(tab.x + 1.0, tab.bottom() - 1.0, tab.w - 2.0, 2.0), look.field);
                    p.fill_rect(Rect::new(tab.x, tab.y, tab.w, 2.0), accent);
                }
                aligned_text(p, tab, item, size, text, Align::Center);
            }
        }
        ControlKind::Split => {
            let bar = layout::split_bar(control);
            p.stroke_rect(rect, [look.button_border[0], look.button_border[1], look.button_border[2], 90]);
            let bar = Rect::new(rect.x + bar.x, rect.y + bar.y, bar.width, bar.height);
            p.fill_rect(bar, look.track);
            let (x, y) = (bar.x + bar.w * 0.5, bar.y + bar.h * 0.5);
            for step in [-1.0, 0.0, 1.0] {
                let (dx, dy) = if control.vertical { (step * 6.0, 0.0) } else { (0.0, step * 6.0) };
                p.fill_circle(x + dx, y + dy, 1.4, look.text_dim);
            }
        }
        ControlKind::Table => {
            p.fill_rect(rect, look.field);
            let clip = p.push_clip(rect.shrink(1.0));
            let row_h = 26.0;
            p.fill_rect(Rect::new(rect.x, rect.y, rect.w, row_h), look.button);
            let mut x = rect.x + 1.0;
            for (index, column) in control.columns.iter().enumerate() {
                let column = Column::parse(column);
                let cell = |row: f32| Rect::new(x + 6.0, rect.y + row * row_h, column.width - 12.0, row_h);
                aligned_text(p, cell(0.0), &column.title, size, text, column.align);
                for (row, cells) in control.rows.iter().enumerate() {
                    let place = cell(row as f32 + 1.0);
                    if place.y > rect.bottom() {
                        break;
                    }
                    let selected = control.selected == row as i32;
                    if selected {
                        p.fill_rect(Rect::new(x, place.y, column.width, row_h), accent);
                    }
                    let color = if selected { white } else { text };
                    aligned_text(p, place, cells.get(index).map_or("", String::as_str), size, color, column.align);
                }
                x += column.width;
                p.fill_rect(Rect::new(x - 1.0, rect.y, 1.0, rect.h), look.track);
            }
            p.fill_rect(Rect::new(rect.x, rect.y + row_h, rect.w, 1.0), look.button_border);
            p.set_clip_raw(clip);
            p.stroke_rect(rect, look.field_border);
        }
        ControlKind::Tree => {
            p.fill_rect(rect, look.field);
            p.stroke_rect(rect, look.field_border);
            let clip = p.push_clip(rect.shrink(1.0));
            let row_h = size + 9.0;
            let items = tree_items(&control.items);
            for (row, &(depth, item)) in items.iter().enumerate() {
                let line = Rect::new(rect.x + 1.0, rect.y + 2.0 + row as f32 * row_h, rect.w - 2.0, row_h);
                if line.y > rect.bottom() {
                    break;
                }
                let x = line.x + 6.0 + depth as f32 * 18.0;
                let selected = control.selected == row as i32;
                if selected {
                    p.fill_rect(line, accent);
                }
                if items.get(row + 1).is_some_and(|next| next.0 > depth) {
                    let y = line.y + row_h * 0.5;
                    p.fill_triangle((x, y - 2.0), (x + 8.0, y - 2.0), (x + 4.0, y + 3.0), look.text_dim);
                }
                let color = if selected { white } else { text };
                p.text_clipped(x + 14.0, centered_text_y(line, size), item, size, color, line.right() - x - 16.0);
            }
            p.set_clip_raw(clip);
        }
        ControlKind::DatePicker | ControlKind::TimePicker => {
            p.fill_round_rect(rect, radius, look.field);
            p.stroke_round_rect(rect, radius, look.field_border);
            let date = control.kind == ControlKind::DatePicker;
            let shown = match (control.text.as_str(), date) {
                ("", true) => "Today",
                ("", false) => "Now",
                (text, _) => text,
            };
            p.text_clipped(rect.x + 8.0, centered_text_y(rect, size), shown, size, text, rect.w - 34.0);
            let glyph = if date { icon::EXPAND_MORE } else { icon::UNFOLD_MORE };
            p.icon_centered(rect.right() - 14.0, rect.y + rect.h * 0.5, glyph, 16.0, look.text_dim);
        }
        ControlKind::Link => {
            let color = if control.color.is_empty() { accent } else { text };
            p.text_clipped(rect.x, centered_text_y(rect, size), &control.text, size, color, rect.w);
            let width = p.text_width(&control.text, size).min(rect.w);
            p.fill_rect(Rect::new(rect.x, rect.y + (rect.h + size) * 0.5 + 1.0, width, 1.0), color);
        }
        ControlKind::Separator => {
            let line = if rect.w >= rect.h {
                Rect::new(rect.x, rect.y + rect.h * 0.5, rect.w, 1.0)
            } else {
                Rect::new(rect.x + rect.w * 0.5, rect.y, 1.0, rect.h)
            };
            p.fill_rect(line, look.button_border);
        }
        ControlKind::ColorButton => {
            p.fill_round_rect(rect, radius, look.button);
            p.stroke_round_rect(rect, radius, look.button_border);
            let swatch = Rect::new(rect.x + 10.0, rect.y + 7.0, (rect.w - 20.0).max(4.0), (rect.h - 14.0).max(4.0));
            let color = crate::native_app::bitmap::parse_color(&control.text).unwrap_or(white);
            p.fill_rect(swatch, color);
            p.stroke_rect(swatch, [128, 128, 128, 255]);
        }
        ControlKind::Toggle => {
            let height = rect.h.min(26.0);
            let width = rect.w.min(height * 1.9);
            let track = Rect::new(rect.x + 1.0, rect.y + (rect.h - height) * 0.5 + 1.0, width - 2.0, height - 2.0);
            p.fill_round_rect(track, track.h * 0.5, if control.checked { accent } else { look.field_border });
            let knob = track.h * 0.5 - 2.0;
            let x = if control.checked { track.right() - track.h * 0.5 } else { track.x + track.h * 0.5 };
            p.fill_circle(x, track.y + track.h * 0.5, knob, white);
        }
        _ => {}
    }
}

/// An upright slider or progress bar: its least value is at the bottom.
pub(super) fn draw_upright(p: &mut Zp, control: &Control, rect: Rect, look: &Look) {
    let span = (control.max - control.min).max(f64::EPSILON);
    let fraction = ((control.value - control.min) / span).clamp(0.0, 1.0) as f32;
    let accent = dim(look.accent, control.enabled);
    let slider = control.kind == ControlKind::Slider;
    let thumb = if slider { 9.0 } else { 0.0 };
    let width = if slider { 4.0 } else { rect.w.min(20.0) };
    let x = rect.x + rect.w * 0.5;
    let track = Rect::new(x - width * 0.5, rect.y + thumb, width, (rect.h - thumb * 2.0).max(0.0));
    p.fill_round_rect(track, 2.0, look.track);
    let filled = track.h * fraction;
    p.fill_round_rect(Rect::new(track.x, track.bottom() - filled, width, filled), 2.0, accent);
    if slider {
        let y = track.bottom() - filled;
        p.fill_circle(x, y, thumb, look.button_border);
        p.fill_circle(x, y, thumb - 1.0, look.button);
    }
}

/// Each tab's place in its control, and its text.
pub(super) fn tabs(control: &Control, width_of: impl Fn(&str) -> f32) -> Vec<(Rect, &str)> {
    let mut x = 0.0;
    control
        .items
        .iter()
        .map(|item| {
            let tab = Rect::new(x, 0.0, width_of(item) + 24.0, layout::TAB_HEIGHT - 4.0);
            x += tab.w;
            (tab, item.as_str())
        })
        .collect()
}

pub(super) const MENU_BAR_HEIGHT: f32 = 24.0;

/// Heights of what the designer draws above and below a form's controls.
pub(super) fn bars(form: &Form) -> (f32, f32) {
    let (tools, status) = crate::native_app::state_bars(form);
    let menu = if form.menu.is_empty() { 0.0 } else { MENU_BAR_HEIGHT };
    (menu + tools, status)
}

/// The menu bar, toolbar and status bar around a form's `client` area.
pub(super) fn draw_bars(p: &mut Zp, form: &Form, client: Rect, look: &Look) {
    let size = look.font_size;
    let (above, below) = bars(form);
    let mut y = client.y - above;
    let line = |p: &mut Zp, y: f32| p.fill_rect(Rect::new(client.x, y, client.w, 1.0), look.track);
    if !form.menu.is_empty() {
        let bar = Rect::new(client.x, y, client.w, MENU_BAR_HEIGHT);
        p.fill_rect(bar, look.window);
        let mut x = bar.x + 10.0;
        for item in &form.menu {
            let text = plain_text(&item.text);
            p.text_clipped(x, centered_text_y(bar, size), &text, size, look.text, bar.right() - x);
            x += p.text_width(&text, size) + 18.0;
        }
        y += MENU_BAR_HEIGHT;
    }
    if !form.toolbar.is_empty() {
        let bar = Rect::new(client.x, y, client.w, client.y - y);
        p.fill_rect(bar, look.window);
        let clip = p.push_clip(bar);
        let mut x = bar.x + 6.0;
        for item in &form.toolbar {
            x += draw_tool(p, item, Rect::new(x, bar.y + 4.0, 0.0, bar.h - 11.0), look);
        }
        p.set_clip_raw(clip);
        line(p, bar.bottom() - 1.0);
    }
    if form.status_bar {
        let bar = Rect::new(client.x, client.bottom(), client.w, below);
        p.fill_rect(bar, look.window);
        line(p, bar.y);
        let inside = Rect::new(bar.x + 8.0, bar.y, bar.w - 16.0, bar.h);
        let (left, right) = form.status.split_once('|').unwrap_or((&form.status, ""));
        aligned_text(p, inside, left.trim(), size - 1.0, look.text, Align::Left);
        aligned_text(p, inside, right.trim(), size - 1.0, look.text, Align::Right);
    }
}

/// Draw a toolbar button; how much room it took.
fn draw_tool(p: &mut Zp, item: &MenuItem, place: Rect, look: &Look) -> f32 {
    if item.is_separator() {
        p.fill_rect(Rect::new(place.x + 3.0, place.y + 3.0, 1.0, place.h - 6.0), look.button_border);
        return 10.0;
    }
    let size = look.font_size;
    let color = dim(look.text, item.enabled);
    let width = if item.image.is_empty() { p.text_width(&item.text, size) + 18.0 } else { place.h + 4.0 };
    let button = Rect::new(place.x, place.y, width, place.h);
    if item.checked {
        p.fill_round_rect(button, look.radius, look.track);
    }
    if item.image.is_empty() {
        aligned_text(p, button, &item.text, size, color, Align::Center);
    } else {
        p.icon_centered(button.x + button.w * 0.5, button.y + button.h * 0.5, icon::IMAGE, 18.0, color);
    }
    width + 2.0
}

//! The parts of a color picker: a saturation and brightness square, strips for
//! hue and transparency, swatches and number fields.

use std::cell::RefCell;

use super::theme::{hex_text, parse_hex_color};
use super::ui::{self, Rect, Rgba, Ui, mix_rgba};

/// Convert an RGBA color to (hue 0..360, saturation 0..1, value 0..1).
pub(crate) fn rgb_to_hsv(c: Rgba) -> (f32, f32, f32) {
    let r = c[0] as f32 / 255.0;
    let g = c[1] as f32 / 255.0;
    let b = c[2] as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let mut h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * (((g - b) / d) % 6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    if h < 0.0 {
        h += 360.0;
    }
    let s = if max == 0.0 { 0.0 } else { d / max };
    (h, s, max)
}

/// Convert (hue 0..360, saturation 0..1, value 0..1) to an opaque RGB color.
pub(crate) fn hsv_to_rgb(h: f32, s: f32, v: f32) -> Rgba {
    let c = v * s;
    let hp = (h % 360.0) / 60.0;
    let xx = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as i32 {
        0 => (c, xx, 0.0),
        1 => (xx, c, 0.0),
        2 => (0.0, c, xx),
        3 => (0.0, xx, c),
        4 => (xx, 0.0, c),
        _ => (c, 0.0, xx),
    };
    let m = v - c;
    [
        ((r + m) * 255.0).round() as u8,
        ((g + m) * 255.0).round() as u8,
        ((b + m) * 255.0).round() as u8,
        255,
    ]
}

/// The hue to show for a color. Greys have none and keep `previous`.
pub(crate) fn hue_of(color: Rgba, previous: f32) -> f32 {
    let (hue, saturation, _) = rgb_to_hsv(color);
    if saturation > 0.0 { hue } else { previous }
}

/// The square for one hue, kept until another is needed.
fn square_image(hue: f32, w: u32, h: u32) -> std::rc::Rc<image::RgbaImage> {
    type Square = (u32, u32, u32, std::rc::Rc<image::RgbaImage>);
    thread_local! {
        static LAST: RefCell<Option<Square>> = const { RefCell::new(None) };
    }
    LAST.with(|last| {
        let mut last = last.borrow_mut();
        if let Some((old_hue, old_w, old_h, image)) = last.as_ref()
            && (*old_hue, *old_w, *old_h) == (hue.to_bits(), w, h)
        {
            return image.clone();
        }
        let image = std::rc::Rc::new(image::RgbaImage::from_fn(w, h, |x, y| {
            image::Rgba(hsv_to_rgb(
                hue,
                x as f32 / w as f32,
                1.0 - y as f32 / h as f32,
            ))
        }));
        *last = Some((hue.to_bits(), w, h, image.clone()));
        image
    })
}

fn checkers(ui: &mut Ui, rect: Rect) {
    ui.painter.fill_rect(rect, [255; 4]);
    let cell = 5.0;
    let previous = ui.painter.push_clip(rect);
    for row in 0..(rect.h / cell).ceil() as i32 {
        for column in 0..(rect.w / cell).ceil() as i32 {
            if (row + column) % 2 == 1 {
                let square = Rect::new(
                    rect.x + column as f32 * cell,
                    rect.y + row as f32 * cell,
                    cell,
                    cell,
                );
                ui.painter.fill_rect(square, [190, 190, 190, 255]);
            }
        }
    }
    ui.painter.set_clip_raw(previous);
}

/// The marker on a vertical strip.
fn strip_marker(ui: &mut Ui, strip: Rect, at: f32) {
    let y = strip.y + at.clamp(0.0, 1.0) * strip.h;
    ui.painter.fill_round_rect(
        Rect::new(strip.x - 3.0, y - 2.5, strip.w + 6.0, 5.0),
        2.0,
        [20, 20, 20, 255],
    );
    ui.painter.fill_round_rect(
        Rect::new(strip.x - 2.0, y - 1.5, strip.w + 4.0, 3.0),
        1.5,
        [255; 4],
    );
}

/// A square to pick saturation (across) and brightness (up) in.
pub(crate) fn square(ui: &mut Ui, id: &str, rect: Rect, color: &mut Rgba, hue: f32) -> bool {
    let image = square_image(hue, rect.w.max(1.0) as u32, rect.h.max(1.0) as u32);
    ui.painter.draw_image(&*image, rect, None, [255; 4]);
    ui.painter.stroke_rect(rect, ui.theme.border);
    let (_, mut s, mut v) = rgb_to_hsv(*color);
    let changed = ui.pointer_drag(id, rect);
    if changed {
        s = ((ui.input.mouse_x - rect.x) / rect.w).clamp(0.0, 1.0);
        v = (1.0 - (ui.input.mouse_y - rect.y) / rect.h).clamp(0.0, 1.0);
        let [r, g, b, _] = hsv_to_rgb(hue, s, v);
        *color = [r, g, b, color[3]];
    }
    let (cx, cy) = (rect.x + s * rect.w, rect.y + (1.0 - v) * rect.h);
    ui.painter.fill_circle(cx, cy, 6.5, [20, 20, 20, 255]);
    ui.painter.fill_circle(cx, cy, 5.5, [255; 4]);
    ui.painter
        .fill_circle(cx, cy, 4.0, [color[0], color[1], color[2], 255]);
    changed
}

/// A strip to pick a hue on.
pub(crate) fn hue_strip(
    ui: &mut Ui,
    id: &str,
    rect: Rect,
    color: &mut Rgba,
    hue: &mut f32,
) -> bool {
    for y in 0..rect.h as i32 {
        let row = hsv_to_rgb(y as f32 / rect.h * 360.0, 1.0, 1.0);
        ui.painter
            .fill_rect(Rect::new(rect.x, rect.y + y as f32, rect.w, 1.0), row);
    }
    ui.painter.stroke_rect(rect, ui.theme.border);
    let changed = ui.pointer_drag(id, rect);
    if changed {
        *hue = ((ui.input.mouse_y - rect.y) / rect.h * 360.0).clamp(0.0, 359.999);
        let (_, s, v) = rgb_to_hsv(*color);
        let [r, g, b, _] = hsv_to_rgb(*hue, s, v);
        *color = [r, g, b, color[3]];
    }
    strip_marker(ui, rect, *hue / 360.0);
    ui.tooltip(rect, "Hue");
    changed
}

/// A strip to pick transparency on: opaque at the top.
pub(crate) fn alpha_strip(ui: &mut Ui, id: &str, rect: Rect, color: &mut Rgba) -> bool {
    checkers(ui, rect);
    let steps = (rect.h / 2.0).max(1.0) as i32;
    for step in 0..steps {
        let alpha = 255.0 * (1.0 - step as f32 / steps as f32);
        let band = Rect::new(rect.x, rect.y + step as f32 * 2.0, rect.w, 2.0);
        ui.painter
            .fill_rect(band, [color[0], color[1], color[2], alpha as u8]);
    }
    ui.painter.stroke_rect(rect, ui.theme.border);
    let changed = ui.pointer_drag(id, rect);
    if changed {
        let at = ((ui.input.mouse_y - rect.y) / rect.h).clamp(0.0, 1.0);
        color[3] = ((1.0 - at) * 255.0).round() as u8;
    }
    strip_marker(ui, rect, 1.0 - color[3] as f32 / 255.0);
    ui.tooltip(rect, "Opacity: solid at the top, invisible at the bottom");
    changed
}

/// The color before and after picking. Clicking the old one brings it back.
pub(crate) fn before_after(ui: &mut Ui, rect: Rect, before: Rgba, color: &mut Rgba) -> bool {
    checkers(ui, rect);
    let half = (rect.h * 0.5).round();
    let old = Rect::new(rect.x, rect.y + half, rect.w, rect.h - half);
    ui.painter
        .fill_rect(Rect::new(rect.x, rect.y, rect.w, half), *color);
    ui.painter.fill_rect(old, before);
    ui.painter.stroke_rect(rect, ui.theme.border);
    ui.tooltip(old, "The color before. Click to bring it back");
    if ui.hovered(old) && ui.input.mouse_pressed && *color != before {
        *color = before;
        return true;
    }
    false
}

/// A field for `#RRGGBB`, or `#RRGGBBAA` with `alpha`.
pub(crate) fn hex_field(ui: &mut Ui, id: &str, rect: Rect, color: &mut Rgba, alpha: bool) -> bool {
    let shown = if alpha {
        *color
    } else {
        [color[0], color[1], color[2], 255]
    };
    let response = ui.text_field(id, rect, hex_text(shown).trim_start_matches('#'));
    ui.tooltip(
        rect,
        if alpha {
            "Hex color, such as 3A6EA5, or 3A6EA580 with opacity"
        } else {
            "Hex color, such as 3A6EA5"
        },
    );
    let parsed = parse_hex_color(&response.text);
    if response.changed
        && let Some(next) = parsed
    {
        let digits = response.text.trim().trim_start_matches('#').len();
        *color = [
            next[0],
            next[1],
            next[2],
            if alpha && digits == 8 {
                next[3]
            } else {
                color[3]
            },
        ];
        return true;
    }
    if ui.is_focused(id) && parsed.is_none() {
        let danger = ui.theme.danger;
        ui.painter
            .stroke_round_rect(rect, (ui.theme.corner_radius - 1.0).max(0.0), danger);
    }
    false
}

/// Number fields for the channels, each with its letter.
pub(crate) fn channel_fields(
    ui: &mut Ui,
    id: &str,
    rect: Rect,
    color: &mut Rgba,
    alpha: bool,
) -> bool {
    let count = if alpha { 4 } else { 3 };
    let gap = 5.0;
    let cell = (rect.w - gap * (count - 1) as f32) / count as f32;
    let mut changed = false;
    for index in 0..count {
        let x = rect.x + index as f32 * (cell + gap);
        let letter = ["R", "G", "B", "A"][index];
        ui.painter.text(
            x,
            rect.y + (rect.h - 12.0) * 0.5,
            letter,
            12.0,
            ui.theme.text_dim,
        );
        let field = Rect::new(x + 11.0, rect.y, cell - 11.0, rect.h);
        let response = ui.text_field(&format!("{id}_{index}"), field, &color[index].to_string());
        if response.changed
            && let Ok(value) = response.text.trim().parse::<i64>()
        {
            color[index] = value.clamp(0, 255) as u8;
            changed = true;
        }
    }
    changed
}

/// Small swatches in rows of as many as fit. Returns the one clicked and the
/// height they take.
pub(crate) fn swatches(
    ui: &mut Ui,
    x: f32,
    y: f32,
    width: f32,
    colors: &[Rgba],
    current: Rgba,
) -> (Option<Rgba>, f32) {
    let (size, step) = (18.0, 22.0);
    let columns = ((width + step - size) / step).floor().max(1.0) as usize;
    let mut clicked = None;
    for (index, color) in colors.iter().enumerate() {
        let rect = Rect::new(
            x + (index % columns) as f32 * step,
            y + (index / columns) as f32 * step,
            size,
            size,
        );
        if ui.swatch_button(rect, *color) {
            clicked = Some(*color);
        }
        if *color == current {
            let ring = mix_rgba(ui.theme.accent, ui.theme.text, 0.2);
            ui.painter.stroke_round_rect(rect.shrink(-2.0), 5.0, ring);
        }
        ui.tooltip(rect, &hex_text(*color));
    }
    (clicked, colors.len().div_ceil(columns) as f32 * step)
}

/// How many recently used colors are remembered.
const MAX_RECENT: usize = 16;

/// Put a color at the front of the recently used ones.
pub(crate) fn remember(recent: &mut Vec<Rgba>, color: Rgba) {
    recent.retain(|other| *other != color);
    recent.insert(0, color);
    recent.truncate(MAX_RECENT);
}

/// Offered along with the recently used colors.
pub(crate) const BASIC: [Rgba; 10] = [
    [255, 255, 255, 255],
    [160, 160, 160, 255],
    [64, 64, 64, 255],
    [0, 0, 0, 255],
    [229, 72, 77, 255],
    [245, 159, 0, 255],
    [250, 214, 60, 255],
    [64, 178, 92, 255],
    [47, 133, 235, 255],
    [142, 88, 216, 255],
];

/// The recently used colors, then the basic ones that aren't among them.
pub(crate) fn offered(recent: &[Rgba], count: usize) -> Vec<Rgba> {
    recent
        .iter()
        .chain(BASIC.iter().filter(|color| !recent.contains(color)))
        .take(count)
        .copied()
        .collect()
}

/// The panel all pickers are drawn on.
pub(crate) fn panel(ui: &mut Ui, rect: Rect) {
    ui.shadow(rect);
    let (face, edge) = (ui.theme.panel, ui.theme.border);
    ui.painter.fill_round_rect(rect, ui::PANEL_RADIUS, face);
    ui.painter.stroke_round_rect(rect, ui::PANEL_RADIUS, edge);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_colors_have_no_repeats_and_stay_few() {
        let mut recent = Vec::new();
        for value in 0..40u8 {
            remember(&mut recent, [value % 20, 0, 0, 255]);
        }
        assert_eq!(recent.len(), MAX_RECENT);
        assert_eq!(recent[0], [19, 0, 0, 255]);
        remember(&mut recent, [10, 0, 0, 255]);
        assert_eq!(recent[0], [10, 0, 0, 255]);
        assert_eq!(recent.iter().filter(|color| color[0] == 10).count(), 1);
        let shown = offered(&[BASIC[0]], 20);
        assert_eq!(shown.len(), BASIC.len());
    }

    #[test]
    fn greys_keep_the_hue_that_was_picked() {
        assert_eq!(hue_of([90, 90, 90, 255], 210.0), 210.0);
        assert_eq!(hue_of([0, 255, 0, 255], 210.0), 120.0);
    }
}

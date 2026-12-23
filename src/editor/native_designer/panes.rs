//! The designer's side panels and Project bin, and the lines between them,
//! which are dragged to resize them.

use winit::window::CursorIcon;

use super::*;

const MIN_CANVAS: f32 = 200.0;
const MIN_LEFT: f32 = 140.0;
const MIN_RIGHT: f32 = 220.0;
const MIN_BIN: f32 = 90.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Line {
    Toolbox,
    Properties,
    Bin,
}

#[derive(Default)]
pub(super) struct Panes {
    /// The line being dragged, and how far off it the pointer is.
    held: Option<(Line, f32)>,
    hot: Option<Line>,
    /// Sizes changed and still have to be saved.
    changed: bool,
}

/// Where everything between the toolbar and the console is.
pub(super) struct Layout {
    pub(super) toolbox: Rect,
    pub(super) properties: Rect,
    pub(super) canvas: Rect,
    pub(super) bin: Rect,
}

impl Designer {
    pub(super) fn arrange(&self, body: Rect) -> Layout {
        let sizes = &self.config.layout;
        // The canvas keeps some room whatever was saved from a larger window.
        let most = (body.w - MIN_CANVAS).max(MIN_LEFT + MIN_RIGHT);
        let right_w = sizes.designer_right_w.clamp(MIN_RIGHT, most - MIN_LEFT);
        let left_w = sizes.designer_left_w.clamp(MIN_LEFT, most - right_w);
        let bin_h = if self.bin.open {
            sizes.designer_bin_h.clamp(MIN_BIN, (body.h - 80.0).max(MIN_BIN))
        } else {
            bin::BIN_HEADER_H
        };
        let middle_w = (body.w - left_w - right_w).max(80.0);
        let canvas = Rect::new(body.x + left_w, body.y, middle_w, body.h - bin_h);
        Layout {
            toolbox: Rect::new(body.x, body.y, left_w, body.h),
            properties: Rect::new(body.right() - right_w, body.y, right_w, body.h),
            canvas,
            bin: Rect::new(canvas.x, canvas.bottom(), middle_w, bin_h),
        }
    }

    /// Let the pointer drag the lines, before anything beneath sees a press.
    pub(super) fn drag_panes(&mut self, ui: &mut Ui, body: Rect) {
        let (x, y) = (ui.input.mouse_x, ui.input.mouse_y);
        let at = self.arrange(body);
        let line = |line: Line| match line {
            Line::Toolbox => (Rect::new(at.toolbox.right() - 3.0, body.y, 9.0, body.h), x - at.toolbox.right()),
            Line::Properties => (Rect::new(at.properties.x - 6.0, body.y, 9.0, body.h), x - at.properties.x),
            Line::Bin => (Rect::new(at.bin.x, at.bin.y - 6.0, at.bin.w, 9.0), y - at.bin.y),
        };
        self.panes.hot = None;
        if self.panes.held.is_none()
            && self.drag.is_none()
            && self.panning.is_none()
            && (ui.input.mouse_pressed || !ui.input.mouse_down)
        {
            self.panes.hot = [Line::Toolbox, Line::Properties, Line::Bin]
                .into_iter()
                .find(|&which| line(which).0.contains(x, y));
        }
        if let Some(which) = self.panes.hot.filter(|_| ui.input.mouse_pressed) {
            // Keep what is on screen, not what a larger window had.
            let sizes = &mut self.config.layout;
            sizes.designer_left_w = at.toolbox.w;
            sizes.designer_right_w = at.properties.w;
            if ui.input.double_click {
                let fresh = app::Layout::default();
                match which {
                    Line::Toolbox => sizes.designer_left_w = fresh.designer_left_w,
                    Line::Properties => sizes.designer_right_w = fresh.designer_right_w,
                    Line::Bin => sizes.designer_bin_h = fresh.designer_bin_h,
                }
                self.panes.changed = true;
            } else {
                self.panes.held = Some((which, line(which).1));
            }
            ui.input.mouse_pressed = false;
            ui.input.double_click = false;
            ui.wants_redraw = true;
        }
        let Some((which, offset)) = self.panes.held else {
            return;
        };
        ui.wants_redraw = true;
        let sizes = &mut self.config.layout;
        let room = body.w - MIN_CANVAS;
        match which {
            Line::Toolbox => {
                let most = (room - at.properties.w).max(MIN_LEFT);
                sizes.designer_left_w = (x - offset - body.x).clamp(MIN_LEFT, most);
            }
            Line::Properties => {
                let most = (room - at.toolbox.w).max(MIN_RIGHT);
                sizes.designer_right_w = (body.right() - x + offset).clamp(MIN_RIGHT, most);
            }
            Line::Bin => {
                let height = body.bottom() - y + offset;
                // A closed bin opens once pulled far enough.
                self.bin.open |= height >= MIN_BIN;
                if self.bin.open {
                    sizes.designer_bin_h = height.clamp(MIN_BIN, (body.h - 80.0).max(MIN_BIN));
                }
            }
        }
        if !ui.input.mouse_down {
            self.panes.held = None;
            self.panes.changed = true;
        }
    }

    /// Light up the line under the pointer.
    pub(super) fn draw_pane_line(&self, ui: &mut Ui, body: Rect) {
        let Some(which) = self.panes.held.map(|(line, _)| line).or(self.panes.hot) else {
            return;
        };
        let at = self.arrange(body);
        let rect = match which {
            Line::Toolbox => Rect::new(at.toolbox.right() - 1.0, body.y, 2.0, body.h),
            Line::Properties => Rect::new(at.properties.x - 1.0, body.y, 2.0, body.h),
            Line::Bin => Rect::new(at.bin.x, at.bin.y - 1.0, at.bin.w, 2.0),
        };
        ui.painter.fill_rect(rect, ui.theme.splitter_hover);
    }

    pub(super) fn cursor_icon(&self) -> CursorIcon {
        match self.panes.held.map(|(line, _)| line).or(self.panes.hot) {
            Some(Line::Bin) => CursorIcon::NsResize,
            Some(_) => CursorIcon::EwResize,
            None => CursorIcon::Default,
        }
    }

    /// Save changed sizes, leaving what other editors saved meanwhile alone.
    pub(super) fn save_panes(&mut self) {
        if !std::mem::take(&mut self.panes.changed) {
            return;
        }
        let path = app::global_config_path();
        let mut config = app::load_config(&path);
        config.layout.designer_left_w = self.config.layout.designer_left_w;
        config.layout.designer_right_w = self.config.layout.designer_right_w;
        config.layout.designer_bin_h = self.config.layout.designer_bin_h;
        if let Err(error) = app::save_config(&path, &config) {
            eprintln!("warning: failed to save panel sizes: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panels_resize_by_their_lines() {
        let root = std::env::temp_dir().join(format!("neolove-designer-panes-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut designer = Designer::open(root.clone(), EditorConfig::default()).unwrap();
        let fonts = ui::load_fonts().unwrap();
        let mut pixels = vec![0u32; 1280 * 800];
        let mut frame = |designer: &mut Designer, x: f32, y: f32, pressed: bool, down: bool, twice: bool| {
            let painter = Painter::new(&mut pixels, 1280, 800, fonts.clone());
            let input = ui::FrameInput {
                mouse_x: x,
                mouse_y: y,
                mouse_pressed: pressed,
                mouse_down: down,
                double_click: twice,
                ..Default::default()
            };
            let mut ui = Ui::new(painter, input, designer.config.theme.clone(), None, String::new(), 0, None, None);
            designer.frame(&mut ui);
        };
        let mut drag = |designer: &mut Designer, from: (f32, f32), to: (f32, f32)| {
            frame(designer, from.0, from.1, true, true, false);
            frame(designer, to.0, to.1, false, true, false);
            frame(designer, to.0, to.1, false, false, false);
        };
        drag(&mut designer, (202.0, 300.0), (262.0, 300.0));
        assert_eq!(designer.config.layout.designer_left_w, 260.0);
        drag(&mut designer, (980.0, 300.0), (940.0, 300.0));
        assert_eq!(designer.config.layout.designer_right_w, 340.0);
        let bin = 800.0 - STATUS_H - 190.0;
        drag(&mut designer, (600.0, bin), (600.0, bin - 50.0));
        assert_eq!(designer.config.layout.designer_bin_h, 240.0);
        // Never over the canvas.
        drag(&mut designer, (260.0, 300.0), (1200.0, 300.0));
        assert_eq!(designer.config.layout.designer_left_w, 1280.0 - 340.0 - MIN_CANVAS);
        assert!(designer.panes.changed);
        assert!(designer.selected.is_none() && designer.drag.is_none());
        let edge = designer.config.layout.designer_left_w;
        frame(&mut designer, edge, 300.0, true, true, true);
        assert_eq!(designer.config.layout.designer_left_w, 200.0);
        std::fs::remove_dir_all(root).unwrap();
    }
}

//! Keeping controls where anchors, docking, tab pages and split panes put
//! them while the form is edited.

use super::*;
use crate::native_app::layout;

impl Designer {
    /// Lay the form out after what this frame changed. Controls without
    /// anchors or docking stay where they are.
    pub(super) fn keep_layout(&mut self) {
        if self.form != self.laid_out {
            layout::rearrange(&mut self.form, &self.laid_out);
            self.laid_out = self.form.clone();
        }
    }

    /// Show `form` as a window of its size lays it out.
    pub(super) fn show_form(&mut self, mut form: Form) {
        let before = form.clone();
        layout::rearrange(&mut form, &before);
        self.laid_out = form.clone();
        self.form = form;
    }

    /// Start a drag that changes sizes: each step of it lays the form out as
    /// it was before the drag, so nothing is lost on the way.
    pub(super) fn begin_sizing(&mut self) {
        self.sizing = Some(self.form.clone());
    }

    pub(super) fn restart_sizing(&mut self) {
        if let Some(before) = &self.sizing {
            self.form.controls.clone_from(&before.controls);
            self.laid_out = before.clone();
        }
    }

    /// The page of a Tabs control that the designer shows.
    pub(super) fn page_of(&self, tabs: usize) -> i32 {
        let control = &self.form.controls[tabs];
        let last = control.items.len().max(1) as i32 - 1;
        self.pages.get(&control.name).copied().unwrap_or(control.selected).clamp(0, last)
    }

    /// On the page in front of every Tabs control it is in.
    pub(super) fn on_page(&self, index: usize) -> bool {
        let mut at = index;
        for _ in 0..=self.form.controls.len() {
            let Some(parent) = self.form.parent_of(at) else {
                return true;
            };
            if self.form.controls[parent].kind == ControlKind::Tabs
                && self.form.controls[at].page.max(0) != self.page_of(parent)
            {
                return false;
            }
            at = parent;
        }
        true
    }

    /// Bring the pages that a control is on to the front.
    pub(super) fn reveal(&mut self, index: usize) {
        let mut at = index;
        for _ in 0..=self.form.controls.len() {
            let Some(parent) = self.form.parent_of(at) else {
                return;
            };
            if self.form.controls[parent].kind == ControlKind::Tabs {
                let name = self.form.controls[parent].name.clone();
                self.pages.insert(name, self.form.controls[at].page.max(0));
            }
            at = parent;
        }
    }

    /// The page or pane of a container at a form point.
    pub(super) fn page_at(&self, container: usize, x: f32, y: f32) -> i32 {
        let control = &self.form.controls[container];
        match control.kind {
            ControlKind::Tabs => self.page_of(container),
            ControlKind::Split => {
                let area = self.control_rect(container);
                let along = if control.vertical { y - area.y } else { x - area.x };
                (along >= layout::split_position(control) + layout::SPLIT_BAR * 0.5) as i32
            }
            _ => 0,
        }
    }

    /// Heights of what the preview has above and below the form's contents.
    pub(super) fn frame_heights(&self) -> (f32, f32) {
        let (above, below) = controls::bars(&self.form);
        (chrome_height(self.preview) + above, below)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(designer: &mut Designer, x: f32, y: f32, pressed: bool, down: bool) {
        let mut pixels = vec![0u32; 1280 * 800];
        let painter = Painter::new(&mut pixels, 1280, 800, ui::load_fonts().unwrap());
        let input = ui::FrameInput { mouse_x: x, mouse_y: y, mouse_pressed: pressed, mouse_down: down, ..Default::default() };
        let mut ui = Ui::new(painter, input, designer.config.theme.clone(), None, String::new(), 0, None, None);
        designer.frame(&mut ui);
    }

    /// Drag between two points of the form.
    fn drag(designer: &mut Designer, from: (f32, f32), to: (f32, f32)) {
        let body = Rect::new(0.0, TOOLBAR_H, 1280.0, 800.0 - TOOLBAR_H - STATUS_H);
        let (fx, fy) = designer.form_origin(designer.arrange(body).canvas);
        frame(designer, fx + from.0, fy + from.1, true, true);
        // Too small on the way: nothing may be lost.
        frame(designer, fx + from.0 - 5000.0, fy + from.1 - 5000.0, false, true);
        frame(designer, fx + to.0, fy + to.1, false, true);
        frame(designer, fx + to.0, fy + to.1, false, false);
    }

    fn control(name: &str, kind: ControlKind, parent: &str, area: [f32; 4]) -> Control {
        let mut control = Control::new(kind, name.into(), area[0], area[1]);
        (control.width, control.height) = (area[2], area[3]);
        control.parent = parent.into();
        control
    }

    #[test]
    fn anchored_and_docked_controls_follow_while_editing() {
        let root = std::env::temp_dir().join(format!("neolove-designer-arrange-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut designer = Designer::open(root.clone(), EditorConfig::default()).unwrap();
        let mut form = Form { width: 400.0, height: 300.0, ..Form::default() };
        let mut tabs = control("tabs", ControlKind::Tabs, "", [20.0, 20.0, 360.0, 200.0]);
        tabs.anchor = "all".to_string().try_into().unwrap();
        let mut list = control("list", ControlKind::ListBox, "tabs", [0.0, 0.0, 10.0, 10.0]);
        list.dock = crate::native_app::form::Dock::Fill;
        let mut second = control("second", ControlKind::Button, "tabs", [10.0, 10.0, 80.0, 28.0]);
        second.page = 1;
        form.controls = vec![tabs, list, second];
        designer.show_form(form);
        let area = |designer: &Designer, name: &str| {
            let area = designer.control_rect(designer.form.find(name).unwrap());
            (area.x, area.y, area.w, area.h)
        };
        assert_eq!(area(&designer, "list"), (20.0, 52.0, 360.0, 168.0));

        // The window grows by 40, from its corner.
        drag(&mut designer, (400.0, 300.0), (440.0, 340.0));
        assert_eq!((designer.form.width, designer.form.height), (440.0, 340.0));
        assert_eq!(area(&designer, "tabs"), (20.0, 20.0, 400.0, 240.0));
        assert_eq!(area(&designer, "list"), (20.0, 52.0, 400.0, 208.0));
        designer.undo();
        designer.keep_layout();
        assert_eq!(area(&designer, "tabs"), (20.0, 20.0, 360.0, 200.0));

        // Only the page in front can be clicked; a click on a tab shows its page.
        let find = |designer: &Designer, name: &str| designer.form.find(name).unwrap();
        assert!(!designer.on_page(find(&designer, "second")));
        drag(&mut designer, (110.0, 34.0), (110.0, 34.0));
        assert!(designer.on_page(find(&designer, "second")) && !designer.on_page(find(&designer, "list")));

        // Dropped on the page in front, a control goes on it.
        designer.place(ControlKind::Label, 200.0, 100.0);
        let label = &designer.form.controls[designer.selected.unwrap()];
        assert_eq!((label.parent.as_str(), label.page, label.x, label.y), ("tabs", 1, 180.0, 48.0));
        designer.reveal(find(&designer, "list"));
        assert_eq!(designer.page_of(0), 0);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn split_panes_take_what_is_dropped_on_them() {
        let root = std::env::temp_dir().join(format!("neolove-designer-split-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut designer = Designer::open(root.clone(), EditorConfig::default()).unwrap();
        let mut split = control("split", ControlKind::Split, "", [0.0, 0.0, 400.0, 300.0]);
        split.value = 100.0;
        designer.show_form(Form { width: 400.0, height: 300.0, controls: vec![split], ..Form::default() });
        designer.place(ControlKind::Button, 200.0, 40.0);
        let index = designer.selected.unwrap();
        assert_eq!((designer.form.controls[index].page, designer.form.controls[index].x), (1, 94.0));
        assert_eq!(designer.control_rect(index).x, 200.0);
        designer.reparent_at(index, 20.0, 50.0);
        assert_eq!(designer.form.controls[index].page, 0);
        std::fs::remove_dir_all(root).unwrap();
    }
}

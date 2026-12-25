//! Where controls go when their window or container changes size: anchors,
//! docking, padding, tab pages and split panes. The runtime and the designer
//! share it, so every toolkit lays windows out the same way.

use super::form::{Anchor, Control, ControlKind, Dock, Form};

/// Height of the row of tabs above a Tabs control's pages.
pub(crate) const TAB_HEIGHT: f32 = 32.0;
/// Width of the bar between split panes.
pub(crate) const SPLIT_BAR: f32 = 6.0;
/// The least that dragging the bar leaves of a pane.
const SPLIT_LEAST: f32 = 24.0;

/// A rectangle relative to a container's contents.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(crate) struct Area {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Area {
    pub(crate) fn of(control: &Control) -> Self {
        Self {
            x: control.x,
            y: control.y,
            width: control.width,
            height: control.height,
        }
    }

    pub(crate) fn apply(self, control: &mut Control) {
        (control.x, control.y) = (self.x, self.y);
        (control.width, control.height) = (self.width, self.height);
    }
}

/// The part of a container that `page` of its children is laid out in,
/// relative to the container.
pub(crate) fn inner(container: &Control, page: i32) -> Area {
    let (width, height) = (container.width, container.height);
    match container.kind {
        ControlKind::Tabs => Area {
            x: 0.0,
            y: TAB_HEIGHT,
            width,
            height: (height - TAB_HEIGHT).max(0.0),
        },
        ControlKind::Split => {
            let bar = split_position(container);
            let length = if container.vertical { height } else { width };
            let (start, size) = if page <= 0 {
                (0.0, bar)
            } else {
                (bar + SPLIT_BAR, (length - bar - SPLIT_BAR).max(0.0))
            };
            if container.vertical {
                Area { x: 0.0, y: start, width, height: size }
            } else {
                Area { x: start, y: 0.0, width: size, height }
            }
        }
        _ => Area { x: 0.0, y: 0.0, width, height },
    }
}

/// How far a split control's bar is from its left or top edge.
pub(crate) fn split_position(split: &Control) -> f32 {
    let length = if split.vertical { split.height } else { split.width };
    let most = (length - SPLIT_LEAST - SPLIT_BAR).max(0.0);
    (split.value as f32).clamp(SPLIT_LEAST.min(most), most)
}

/// The bar of a split control, relative to it.
pub(crate) fn split_bar(split: &Control) -> Area {
    let at = split_position(split);
    if split.vertical {
        Area { x: 0.0, y: at, width: split.width, height: SPLIT_BAR }
    } else {
        Area { x: at, y: 0.0, width: SPLIT_BAR, height: split.height }
    }
}

/// `base` was laid out in a container of size `within`; where it goes in one
/// of size `now`.
pub(crate) fn anchored(anchor: Anchor, base: Area, within: (f32, f32), now: (f32, f32)) -> Area {
    let axis = |near: bool, far: bool, start: f32, size: f32, before: f32, after: f32| {
        let grown = after - before;
        match (near, far) {
            (true, false) => (start, size),
            (false, true) => (start + grown, size),
            (true, true) => (start, (size + grown).max(1.0)),
            // Held by neither edge: it stays in the middle.
            (false, false) => (start + grown / 2.0, size),
        }
    };
    let (x, width) = axis(anchor.left, anchor.right, base.x, base.width, within.0, now.0);
    let (y, height) = axis(anchor.top, anchor.bottom, base.y, base.height, within.1, now.1);
    Area { x, y, width, height }
}

/// Take a docked control's strip off `free`. Docked controls keep their own
/// thickness and share the container in form order.
pub(crate) fn docked(dock: Dock, control: Area, free: &mut Area) -> Area {
    let (width, height) = (control.width.min(free.width).max(1.0), control.height.min(free.height).max(1.0));
    match dock {
        Dock::None => control,
        Dock::Top => {
            let area = Area { height, ..*free };
            free.y += height;
            free.height = (free.height - height).max(0.0);
            area
        }
        Dock::Bottom => {
            free.height = (free.height - height).max(0.0);
            Area { y: free.y + free.height, height, ..*free }
        }
        Dock::Left => {
            let area = Area { width, ..*free };
            free.x += width;
            free.width = (free.width - width).max(0.0);
            area
        }
        Dock::Right => {
            free.width = (free.width - width).max(0.0);
            Area { x: free.x + free.width, width, ..*free }
        }
        Dock::Fill => Area {
            width: free.width.max(1.0),
            height: free.height.max(1.0),
            ..*free
        },
    }
}

/// One control as the layout sees it.
pub(crate) struct Node<'a> {
    pub control: &'a Control,
    /// Index of the control it is in.
    pub parent: Option<usize>,
    /// Where it was put, and the size of its container then.
    pub base: Area,
    pub within: (f32, f32),
    /// Docked controls take their strip in this order.
    pub order: usize,
}

/// Lay out `nodes` (containers before their contents) in a window of `size`.
/// The results are relative to each control's container's inner area.
pub(crate) fn arrange(nodes: &[Node], size: (f32, f32), padding: f32) -> Vec<Area> {
    let mut places: Vec<Area> = nodes.iter().map(|node| node.base).collect();
    // The region left in each container's page by the controls docked so far.
    let mut free: std::collections::HashMap<(Option<usize>, i32), Area> = Default::default();
    // Fill comes last, whatever its place in the form.
    let mut waiting = Vec::new();
    let mut levels: Vec<usize> = vec![0; nodes.len()];
    let mut deepest = 0;
    for (index, node) in nodes.iter().enumerate() {
        if let Some(parent) = node.parent.filter(|&parent| parent < index) {
            levels[index] = levels[parent] + 1;
            deepest = deepest.max(levels[index]);
        }
    }
    for level in 0..=deepest {
        let mut members: Vec<usize> = (0..nodes.len()).filter(|&index| levels[index] == level).collect();
        members.sort_by_key(|&index| nodes[index].order);
        for index in members {
            let node = &nodes[index];
            let page = node.page(nodes);
            let inner_size = match node.parent {
                None => size,
                Some(parent) => {
                    let mut container = nodes[parent].control.clone();
                    places[parent].apply(&mut container);
                    let area = inner(&container, page);
                    (area.width, area.height)
                }
            };
            let space = node.parent.map_or(padding, |parent| nodes[parent].control.padding).max(0.0);
            let region = free.entry((node.parent, page)).or_insert(Area {
                x: space,
                y: space,
                width: (inner_size.0 - space * 2.0).max(0.0),
                height: (inner_size.1 - space * 2.0).max(0.0),
            });
            match node.control.dock {
                Dock::None => places[index] = anchored(node.control.anchor, node.base, node.within, inner_size),
                // Hidden controls give their strip back.
                _ if !node.control.visible => {}
                Dock::Fill => waiting.push((index, page)),
                dock => places[index] = docked(dock, node.base, region),
            }
        }
        for (index, page) in waiting.drain(..) {
            if let Some(region) = free.get_mut(&(nodes[index].parent, page)) {
                places[index] = docked(Dock::Fill, nodes[index].base, region);
            }
        }
    }
    places
}

impl Node<'_> {
    /// Which region of its container it shares with others.
    fn page(&self, nodes: &[Node]) -> i32 {
        match self.parent.map(|parent| nodes[parent].control.kind) {
            Some(ControlKind::Tabs) => self.control.page.max(0),
            Some(ControlKind::Split) => self.control.page.clamp(0, 1),
            _ => 0,
        }
    }
}

/// Lay a form out after its size, or that of controls in it, changed from
/// `before` (used by the designer).
pub(crate) fn rearrange(form: &mut Form, before: &Form) {
    let order = form.creation_order();
    let place_of: std::collections::HashMap<&str, usize> = order
        .iter()
        .enumerate()
        .map(|(place, &index)| (form.controls[index].name.as_str(), place))
        .collect();
    let nodes: Vec<Node> = order
        .iter()
        .map(|&index| {
            let control = &form.controls[index];
            let within = match before.controls.iter().find(|other| other.name == control.parent) {
                Some(parent) if !control.parent.is_empty() => {
                    let area = inner(parent, control.page);
                    (area.width, area.height)
                }
                _ => (before.width, before.height),
            };
            Node {
                control,
                parent: place_of.get(control.parent.as_str()).copied(),
                base: Area::of(control),
                within,
                order: index,
            }
        })
        .collect();
    let places = arrange(&nodes, (form.width, form.height), form.padding);
    for (&index, place) in order.iter().zip(places) {
        place.apply(&mut form.controls[index]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn control(name: &str, kind: ControlKind, x: f32, y: f32, width: f32, height: f32) -> Control {
        let mut control = Control::new(kind, name.into(), x, y);
        (control.width, control.height) = (width, height);
        control
    }

    fn anchor(text: &str) -> Anchor {
        Anchor::try_from(text.to_string()).unwrap()
    }

    #[test]
    fn anchors_hold_their_edges() {
        let base = Area { x: 10.0, y: 20.0, width: 100.0, height: 30.0 };
        let place = |text: &str| anchored(anchor(text), base, (400.0, 300.0), (500.0, 340.0));
        assert_eq!(place("left top"), base);
        assert_eq!(place("right bottom"), Area { x: 110.0, y: 60.0, ..base });
        assert_eq!(place("all"), Area { width: 200.0, height: 70.0, ..base });
        assert_eq!(place("none"), Area { x: 60.0, y: 40.0, ..base });
        // Too small a window doesn't turn controls inside out.
        assert_eq!(anchored(anchor("left right"), base, (400.0, 300.0), (100.0, 300.0)).width, 1.0);
    }

    #[test]
    fn docked_controls_share_the_window_in_order() {
        let mut form = Form { width: 400.0, height: 300.0, padding: 10.0, ..Form::default() };
        for (name, dock) in [("rest", Dock::Fill), ("top", Dock::Top), ("side", Dock::Left), ("bottom", Dock::Bottom)] {
            let mut item = control(name, ControlKind::Panel, 0.0, 0.0, 80.0, 50.0);
            item.dock = dock;
            form.controls.push(item);
        }
        let before = form.clone();
        rearrange(&mut form, &before);
        let area = |form: &Form, name: &str| Area::of(&form.controls[form.find(name).unwrap()]);
        assert_eq!(area(&form, "top"), Area { x: 10.0, y: 10.0, width: 380.0, height: 50.0 });
        assert_eq!(area(&form, "side"), Area { x: 10.0, y: 60.0, width: 80.0, height: 230.0 });
        assert_eq!(area(&form, "bottom"), Area { x: 90.0, y: 240.0, width: 300.0, height: 50.0 });
        assert_eq!(area(&form, "rest"), Area { x: 90.0, y: 60.0, width: 300.0, height: 180.0 });
        let index = form.find("side").unwrap();
        form.controls[index].visible = false;
        let before = form.clone();
        rearrange(&mut form, &before);
        assert_eq!(area(&form, "rest").x, 10.0);
    }

    #[test]
    fn contents_follow_a_container_that_grew() {
        let mut form = Form { width: 400.0, height: 300.0, ..Form::default() };
        let mut tabs = control("tabs", ControlKind::Tabs, 10.0, 10.0, 380.0, 280.0);
        tabs.anchor = anchor("all");
        let mut list = control("list", ControlKind::ListBox, 5.0, 5.0, 370.0, 100.0);
        list.parent = "tabs".into();
        list.anchor = anchor("all");
        form.controls = vec![list, tabs];
        let before = form.clone();
        (form.width, form.height) = (500.0, 400.0);
        rearrange(&mut form, &before);
        assert_eq!(Area::of(&form.controls[0]), Area { x: 5.0, y: 5.0, width: 470.0, height: 200.0 });
    }

    #[test]
    fn split_panes_divide_their_control() {
        let mut split = control("split", ControlKind::Split, 0.0, 0.0, 300.0, 200.0);
        split.value = 100.0;
        assert_eq!(inner(&split, 0), Area { x: 0.0, y: 0.0, width: 100.0, height: 200.0 });
        assert_eq!(inner(&split, 1), Area { x: 106.0, y: 0.0, width: 194.0, height: 200.0 });
        split.value = 9999.0;
        assert_eq!(split_position(&split), 270.0);
        split.vertical = true;
        split.value = 50.0;
        assert_eq!(split_bar(&split), Area { x: 0.0, y: 50.0, width: 300.0, height: 6.0 });
        // Tiny controls don't panic.
        (split.width, split.height) = (1.0, 1.0);
        assert_eq!(split_position(&split), 0.0);
    }
}

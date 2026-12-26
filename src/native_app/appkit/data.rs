//! Tabs, tables, trees, dates, links, switches and number boxes, and the
//! options every control has.

use super::super::form::{Align, tree_items};
use super::*;

/// NSTextAlignment, whose numbers differ between processors.
fn alignment(align: Align) -> isize {
    let (center, right) = if cfg!(target_arch = "aarch64") { (1, 2) } else { (2, 1) };
    match align {
        Align::Center => center,
        Align::Right => right,
        Align::Left => 0,
        Align::Default => 4,
    }
}

fn change<T>(id: usize, change: impl FnOnce(&mut Entry) -> T) -> Option<T> {
    STATE.with(|state| state.borrow_mut().controls.get_mut(&id).map(change))
}

fn read<T>(id: usize, read: impl FnOnce(&More) -> T) -> Option<T> {
    STATE.with(|state| state.borrow().controls.get(&id).map(|entry| read(&entry.more)))
}

impl AppKitBackend {
    /// Make a control of one of the newer kinds: its view, main control and
    /// extra part.
    pub(super) unsafe fn make(&self, control: &Control, frame: NSRect) -> (Id, Id, Id) {
        let local = rect(0.0, 0.0, frame.width, frame.height);
        // SAFETY: AppKit object creation and configuration with valid objects.
        unsafe {
            let new = |name: &str| -> Id {
                let view: Id = send!(class(name), "alloc"; Id);
                let view: Id = send!(view, "initWithFrame:", frame => NSRect; Id);
                send!(view, "autorelease"; Id)
            };
            match control.kind {
                ControlKind::Tabs => {
                    let tabs = new("NSTabView");
                    send!(tabs, "setDelegate:", self.target => Id; ());
                    (tabs, tabs, NIL)
                }
                ControlKind::Table | ControlKind::Tree => {
                    let scroll = new("NSScrollView");
                    send!(scroll, "setHasVerticalScroller:", 1i8 => i8; ());
                    send!(scroll, "setHasHorizontalScroller:", 1i8 => i8; ());
                    send!(scroll, "setAutohidesScrollers:", 1i8 => i8; ());
                    send!(scroll, "setBorderType:", 2usize => usize; ());
                    let tree = control.kind == ControlKind::Tree;
                    let table: Id = send!(class(if tree { "NSOutlineView" } else { "NSTableView" }), "alloc"; Id);
                    let table: Id = send!(table, "initWithFrame:", local => NSRect; Id);
                    let table: Id = send!(table, "autorelease"; Id);
                    if tree {
                        let column = new_column("items");
                        send!(column, "setWidth:", (frame.width - 24.0).max(16.0) => f64; ());
                        send!(table, "addTableColumn:", column => Id; ());
                        send!(table, "setOutlineTableColumn:", column => Id; ());
                        send!(table, "setHeaderView:", NIL => Id; ());
                    } else {
                        send!(table, "setGridStyleMask:", 3usize => usize; ());
                        send!(table, "setColumnAutoresizingStyle:", 0usize => usize; ());
                        send!(table, "setAllowsColumnReordering:", 0i8 => i8; ());
                    }
                    send!(table, "setDataSource:", self.target => Id; ());
                    send!(table, "setDelegate:", self.target => Id; ());
                    send!(scroll, "setDocumentView:", table => Id; ());
                    (scroll, table, NIL)
                }
                ControlKind::DatePicker | ControlKind::TimePicker => {
                    let picker = new("NSDatePicker");
                    // A text field with arrows.
                    send!(picker, "setDatePickerStyle:", 0usize => usize; ());
                    let parts = if control.kind == ControlKind::DatePicker { 0xE0usize } else { 0xC };
                    send!(picker, "setDatePickerElements:", parts => usize; ());
                    self.target_action(picker);
                    (picker, picker, NIL)
                }
                ControlKind::Separator => {
                    let line = new("NSBox");
                    send!(line, "setBoxType:", 2usize => usize; ());
                    (line, line, NIL)
                }
                ControlKind::Toggle if !class("NSSwitch").is_null() => {
                    let toggle = new("NSSwitch");
                    self.target_action(toggle);
                    (toggle, toggle, NIL)
                }
                ControlKind::Toggle => {
                    let toggle: Id = send!(
                        class("NSButton"),
                        "checkboxWithTitle:target:action:",
                        ns_string("") => Id, self.target => Id, sel("fire:") => Sel;
                        Id
                    );
                    (toggle, toggle, NIL)
                }
                ControlKind::ComboBox => {
                    let combo = new("NSComboBox");
                    send!(combo, "setDelegate:", self.target => Id; ());
                    (combo, combo, NIL)
                }
                // A link is a button without a border.
                _ => {
                    let link: Id = send!(
                        class("NSButton"),
                        "buttonWithTitle:target:action:",
                        ns_string(&control.text) => Id, self.target => Id, sel("fire:") => Sel;
                        Id
                    );
                    send!(link, "setBordered:", 0i8 => i8; ());
                    (link, link, NIL)
                }
            }
        }
    }

    /// Titles with a color, a line under them or an alignment have to be
    /// written as attributed text.
    pub(super) fn dress_title(&self, id: usize) {
        let Some((kind, _, control, _)) = handles_of(id) else {
            return;
        };
        let button = matches!(
            kind,
            ControlKind::Button | ControlKind::CheckBox | ControlKind::RadioButton | ControlKind::Link
        );
        if !button && kind != ControlKind::Label {
            return;
        }
        let Some((own_color, underline, align)) = read(id, |more| (more.color, more.underline, more.align)) else {
            return;
        };
        let link = kind == ControlKind::Link;
        if own_color.is_none() && !underline && !link && (align == Align::Default || kind == ControlKind::Label) {
            return;
        }
        let align = match align {
            Align::Default if kind == ControlKind::Button => Align::Center,
            Align::Default => Align::Left,
            align => align,
        };
        // SAFETY: attributed text built from valid objects on the main thread.
        unsafe {
            let pool = objc_autoreleasePoolPush();
            let text: Id = if button { send!(control, "title"; Id) } else { send!(control, "stringValue"; Id) };
            let attributes: Id = send!(class("NSMutableDictionary"), "dictionary"; Id);
            let set = |name: &str, value: Id| {
                if !value.is_null() {
                    send!(attributes, "setObject:forKey:", value => Id, ns_string(name) => Id; ());
                }
            };
            set("NSFont", send!(control, "font"; Id));
            set(
                "NSColor",
                match own_color {
                    Some(own) => color(own),
                    None if link => send!(class("NSColor"), "linkColor"; Id),
                    None if !self.text_color.is_null() => self.text_color,
                    None => send!(class("NSColor"), "controlTextColor"; Id),
                },
            );
            if underline || link {
                set("NSUnderline", send!(class("NSNumber"), "numberWithInteger:", 1isize => isize; Id));
            }
            let paragraph: Id = send!(class("NSMutableParagraphStyle"), "new"; Id);
            send!(paragraph, "setAlignment:", alignment(align) => isize; ());
            set("NSParagraphStyle", paragraph);
            send!(paragraph, "release"; ());
            let dressed: Id = send!(class("NSAttributedString"), "alloc"; Id);
            let dressed: Id = send!(dressed, "initWithString:attributes:", text => Id, attributes => Id; Id);
            if button {
                send!(control, "setAttributedTitle:", dressed => Id; ());
            } else {
                send!(control, "setAttributedStringValue:", dressed => Id; ());
            }
            send!(dressed, "release"; ());
            objc_autoreleasePoolPop(pool);
        }
    }

    fn make_font(&self, value: &str) -> (Id, bool) {
        let mut lines = value.split('\n');
        let family = lines.next().unwrap_or_default();
        let size = lines.next().and_then(|size| size.parse::<f64>().ok()).filter(|size| *size > 0.0);
        let mut on = || lines.next() == Some("1");
        let (bold, italic, underline) = (on(), on(), on());
        // SAFETY: autoreleased fonts from class methods.
        unsafe {
            let mut usual = self.font;
            if usual.is_null() {
                usual = send!(class("NSFont"), "systemFontOfSize:", 13.0f64 => f64; Id);
            }
            let size = size.unwrap_or_else(|| send!(usual, "pointSize"; f64));
            let manager: Id = send!(class("NSFontManager"), "sharedFontManager"; Id);
            let mut font = NIL;
            if !family.is_empty() {
                font = send!(class("NSFont"), "fontWithName:size:", ns_string(family) => Id, size => f64; Id);
            }
            if font.is_null() {
                font = send!(manager, "convertFont:toSize:", usual => Id, size => f64; Id);
            }
            for (wanted, mark) in [(italic, 1usize), (bold, 2)] {
                if wanted {
                    font = send!(manager, "convertFont:toHaveTrait:", font => Id, mark => usize; Id);
                }
            }
            (font, underline)
        }
    }

    pub(super) fn option_set(&self, id: usize, name: &str, value: &str) -> bool {
        let Some((kind, outer, control, extra)) = handles_of(id) else {
            return true;
        };
        let on = value == "1";
        let flag = on as i8;
        let own_color = super::super::bitmap::parse_color(value);
        let is_text = matches!(kind, ControlKind::TextBox | ControlKind::NumberBox | ControlKind::FilePicker)
            || (kind == ControlKind::ComboBox && is_combo(control));
        let is_table = matches!(kind, ControlKind::Table | ControlKind::Tree | ControlKind::ListBox);
        // SAFETY: setters documented for each class, on the main thread.
        unsafe {
            match name {
                "tooltip" => {
                    let text = if value.is_empty() { NIL } else { ns_string(value) };
                    send!(outer, "setToolTip:", text => Id; ());
                }
                "placeholder" if is_text => send!(control, "setPlaceholderString:", ns_string(value) => Id; ()),
                "font" => {
                    let (font, underline) = self.make_font(value);
                    if responds(control, "setFont:") {
                        send!(control, "setFont:", font => Id; ());
                    }
                    if is_table {
                        change(id, |entry| {
                            // One reference is ours.
                            send!(font, "retain"; Id);
                            if !entry.more.font.is_null() {
                                send!(entry.more.font, "release"; ());
                            }
                            entry.more.font = font;
                        });
                        let height = send!(font, "pointSize"; f64) + 7.0;
                        send!(control, "setRowHeight:", height => f64; ());
                        font_cells(control, font);
                    }
                    change(id, |entry| entry.more.underline = underline);
                    self.dress_title(id);
                }
                "color" => {
                    change(id, |entry| entry.more.color = own_color);
                    let shown = match own_color {
                        Some(own) => color(own),
                        None if !self.text_color.is_null() => self.text_color,
                        None => send!(class("NSColor"), "controlTextColor"; Id),
                    };
                    if responds(control, "setTextColor:") {
                        send!(control, "setTextColor:", shown => Id; ());
                    } else if own_color.is_none() && responds(control, "title") {
                        // Plain titles have the usual color.
                        let title: Id = send!(control, "title"; Id);
                        send!(control, "setTitle:", title => Id; ());
                    }
                    if is_table {
                        color_cells(control, shown);
                        send!(control, "reloadData"; ());
                    }
                    self.dress_title(id);
                }
                "background" => self.set_background(kind, outer, control, own_color),
                "align" => {
                    let align = Align::parse(value).unwrap_or(Align::Default);
                    change(id, |entry| entry.more.align = align);
                    if kind == ControlKind::TextArea || kind == ControlKind::Label || is_text {
                        send!(control, "setAlignment:", alignment(align) => isize; ());
                    }
                    self.dress_title(id);
                }
                "cursor" => {
                    let cursor: Id = match value {
                        "hand" => send!(class("NSCursor"), "pointingHandCursor"; Id),
                        "text" => send!(class("NSCursor"), "IBeamCursor"; Id),
                        "cross" => send!(class("NSCursor"), "crosshairCursor"; Id),
                        "move" => send!(class("NSCursor"), "openHandCursor"; Id),
                        "horizontal" => send!(class("NSCursor"), "resizeLeftRightCursor"; Id),
                        "vertical" => send!(class("NSCursor"), "resizeUpDownCursor"; Id),
                        "no" => send!(class("NSCursor"), "operationNotAllowedCursor"; Id),
                        // Programs cannot show the waiting pointer on a Mac.
                        _ => NIL,
                    };
                    change(id, |entry| entry.more.cursor = cursor);
                }
                "readonly" => {
                    if is_text || kind == ControlKind::TextArea {
                        send!(control, "setEditable:", 1 - flag => i8; ());
                        send!(control, "setSelectable:", 1i8 => i8; ());
                    }
                    if !extra.is_null() && responds(extra, "setEnabled:") {
                        send!(extra, "setEnabled:", 1 - flag => i8; ());
                    }
                }
                "maxlength" => {
                    change(id, |entry| entry.more.max_length = value.parse().unwrap_or(0));
                }
                "nowrap" if kind == ControlKind::TextArea => {
                    let container: Id = send!(control, "textContainer"; Id);
                    let width = if on { 1.0e7 } else { bounds(outer).width };
                    send!(container, "setWidthTracksTextView:", 1 - flag => i8; ());
                    send!(container, "setContainerSize:", NSPoint { x: width, y: 1.0e7 } => NSPoint; ());
                    send!(control, "setMaxSize:", NSPoint { x: 1.0e7, y: 1.0e7 } => NSPoint; ());
                    send!(control, "setHorizontallyResizable:", flag => i8; ());
                    send!(outer, "setHasHorizontalScroller:", flag => i8; ());
                }
                "multi" if is_table => send!(control, "setAllowsMultipleSelection:", flag => i8; ()),
                "editable" if kind == ControlKind::Table => {
                    change(id, |entry| entry.more.editable = on);
                }
                // Another class.
                "editable" => return kind != ControlKind::ComboBox,
                "password" => return kind != ControlKind::TextBox,
                "vertical" if kind == ControlKind::Slider => send!(control, "setVertical:", flag => i8; ()),
                "indeterminate" if kind == ControlKind::ProgressBar => {
                    send!(control, "setIndeterminate:", flag => i8; ());
                    if on {
                        send!(control, "startAnimation:", NIL => Id; ());
                    } else {
                        send!(control, "stopAnimation:", NIL => Id; ());
                    }
                }
                "step" if kind == ControlKind::NumberBox => {
                    send!(extra, "setIncrement:", value.parse::<f64>().unwrap_or(1.0) => f64; ());
                }
                "decimals" if kind == ControlKind::NumberBox => {
                    change(id, |entry| entry.more.decimals = value.parse().unwrap_or(0));
                    show_number(id);
                }
                "flat" => {
                    // The style of buttons in window toolbars.
                    send!(control, "setBezelStyle:", 13usize => usize; ());
                    send!(control, "setShowsBorderOnlyWhileMouseInside:", 1i8 => i8; ());
                    send!(control, "setRefusesFirstResponder:", 1i8 => i8; ());
                }
                "pressed" => {
                    send!(control, "setButtonType:", 1usize => usize; ());
                    send!(control, "setState:", on as isize => isize; ());
                }
                "sort" if kind == ControlKind::Table => {
                    let (column, direction) = value.split_once(' ').unwrap_or((value, "asc"));
                    let columns: Id = send!(control, "tableColumns"; Id);
                    let image = if direction == "desc" { "NSDescendingSortIndicator" } else { "NSAscendingSortIndicator" };
                    let image: Id = send!(class("NSImage"), "imageNamed:", ns_string(image) => Id; Id);
                    for index in 0..send!(columns, "count"; usize) {
                        let at: Id = send!(columns, "objectAtIndex:", index => usize; Id);
                        let shown = if column.parse() == Ok(index) { image } else { NIL };
                        send!(control, "setIndicatorImage:inTableColumn:", shown => Id, at => Id; ());
                    }
                }
                "selection" if is_table => {
                    let rows: Id = send!(class("NSMutableIndexSet"), "indexSet"; Id);
                    let count = send!(control, "numberOfRows"; isize).max(0) as usize;
                    for row in value.split(',').filter_map(|row| row.parse::<usize>().ok()).filter(|row| *row < count) {
                        send!(rows, "addIndex:", row => usize; ());
                    }
                    send!(control, "selectRowIndexes:byExtendingSelection:", rows => Id, 0i8 => i8; ());
                }
                _ => {}
            }
        }
        true
    }

    unsafe fn set_background(&self, kind: ControlKind, outer: Id, control: Id, own: Option<[u8; 4]>) {
        // SAFETY: setters documented for each class.
        unsafe {
            match kind {
                ControlKind::Button => {
                    let shown = own.map_or(NIL, color);
                    send!(control, "setBezelColor:", shown => Id; ());
                }
                ControlKind::Label
                | ControlKind::TextBox
                | ControlKind::NumberBox
                | ControlKind::FilePicker
                | ControlKind::TextArea
                | ControlKind::Table
                | ControlKind::Tree
                | ControlKind::ListBox => {
                    if responds(control, "setDrawsBackground:") {
                        let draws = own.is_some() || kind != ControlKind::Label;
                        send!(control, "setDrawsBackground:", draws as i8 => i8; ());
                    }
                    let shown = match own {
                        Some(own) => color(own),
                        None => send!(class("NSColor"), "textBackgroundColor"; Id),
                    };
                    send!(control, "setBackgroundColor:", shown => Id; ());
                }
                _ => {
                    send!(outer, "setWantsLayer:", 1i8 => i8; ());
                    let layer: Id = send!(outer, "layer"; Id);
                    let shown: Id = match own {
                        Some(own) => send!(color(own), "CGColor"; Id),
                        None => NIL,
                    };
                    send!(layer, "setBackgroundColor:", shown => Id; ());
                }
            }
        }
    }

    pub(super) fn show_rows(&self, id: usize, columns: &[Column], rows: &[Vec<String>]) {
        let Some((ControlKind::Table, _, control, _)) = handles_of(id) else {
            return;
        };
        let Some((new, font, own_color)) = change(id, |entry| {
            entry.more.rows = rows.to_vec();
            let new = entry.more.columns != columns;
            entry.more.columns = columns.to_vec();
            (new, entry.more.font, entry.more.color)
        }) else {
            return;
        };
        // SAFETY: documented NSTableView calls with valid objects.
        unsafe {
            let pool = objc_autoreleasePoolPush();
            // Reloading would drop what is being typed in the wrong row.
            send!(control, "abortEditing"; i8);
            if new {
                loop {
                    let left: Id = send!(control, "tableColumns"; Id);
                    if send!(left, "count"; usize) == 0 {
                        break;
                    }
                    let column: Id = send!(left, "objectAtIndex:", 0usize => usize; Id);
                    send!(control, "removeTableColumn:", column => Id; ());
                }
                for (index, column) in columns.iter().enumerate() {
                    let shown = new_column(&index.to_string());
                    send!(shown, "setWidth:", column.width as f64 => f64; ());
                    let header: Id = send!(shown, "headerCell"; Id);
                    send!(header, "setStringValue:", ns_string(&column.title) => Id; ());
                    send!(header, "setAlignment:", alignment(column.align) => isize; ());
                    let cell: Id = send!(shown, "dataCell"; Id);
                    send!(cell, "setAlignment:", alignment(column.align) => isize; ());
                    send!(control, "addTableColumn:", shown => Id; ());
                }
                if !font.is_null() {
                    font_cells(control, font);
                }
                if let Some(own) = own_color {
                    color_cells(control, color(own));
                }
            }
            send!(control, "reloadData"; ());
            objc_autoreleasePoolPop(pool);
        }
    }

    pub(super) fn show_items(&self, id: usize, items: &[String]) {
        let Some((kind, _, control, _)) = handles_of(id) else {
            return;
        };
        // SAFETY: documented calls with valid objects.
        unsafe {
            let pool = objc_autoreleasePoolPush();
            match kind {
                ControlKind::Tabs => {
                    while send!(control, "numberOfTabViewItems"; isize) > 0 {
                        let item: Id = send!(control, "tabViewItemAtIndex:", 0isize => isize; Id);
                        send!(control, "removeTabViewItem:", item => Id; ());
                    }
                    for (index, text) in items.iter().enumerate() {
                        let item: Id = send!(class("NSTabViewItem"), "alloc"; Id);
                        let item: Id = send!(item, "initWithIdentifier:", ns_string(&index.to_string()) => Id; Id);
                        send!(item, "setLabel:", ns_string(text) => Id; ());
                        send!(control, "addTabViewItem:", item => Id; ());
                        send!(item, "release"; ());
                    }
                }
                ControlKind::Tree => {
                    let mut nodes: Vec<Node> = Vec::with_capacity(items.len());
                    let mut parents: Vec<usize> = Vec::new();
                    for (index, (depth, text)) in tree_items(items).into_iter().enumerate() {
                        parents.truncate(depth);
                        let parent = parents.last().copied();
                        if let Some(parent) = parent {
                            nodes[parent].children.push(index);
                        }
                        let object: Id = send!(class("NSNumber"), "alloc"; Id);
                        let object: Id = send!(object, "initWithInteger:", index as isize => isize; Id);
                        nodes.push(Node { text: text.to_string(), parent, children: Vec::new(), object });
                        parents.push(index);
                    }
                    let old = change(id, |entry| std::mem::replace(&mut entry.more.nodes, nodes));
                    send!(control, "reloadData"; ());
                    send!(control, "expandItem:expandChildren:", NIL => Id, 1i8 => i8; ());
                    for node in old.unwrap_or_default() {
                        send!(node.object, "release"; ());
                    }
                }
                ControlKind::ComboBox if is_combo(control) => {
                    send!(control, "removeAllItems"; ());
                    for item in items {
                        send!(control, "addItemWithObjectValue:", ns_string(item) => Id; ());
                    }
                }
                _ => {}
            }
            objc_autoreleasePoolPop(pool);
        }
    }

    pub(super) fn select(&self, id: usize, index: isize) {
        let Some((kind, _, control, _)) = handles_of(id) else {
            return;
        };
        // SAFETY: documented calls with indices checked first.
        unsafe {
            match kind {
                ControlKind::Tabs => {
                    if (0..send!(control, "numberOfTabViewItems"; isize)).contains(&index) {
                        send!(control, "selectTabViewItemAtIndex:", index => isize; ());
                    }
                }
                ControlKind::ComboBox => {
                    let now: isize = send!(control, "indexOfSelectedItem"; isize);
                    if (0..send!(control, "numberOfItems"; isize)).contains(&index) {
                        send!(control, "selectItemAtIndex:", index => isize; ());
                        let text: Id = send!(control, "objectValueOfSelectedItem"; Id);
                        send!(control, "setStringValue:", text => Id; ());
                    } else if now >= 0 {
                        send!(control, "deselectItemAtIndex:", now => isize; ());
                        send!(control, "setStringValue:", ns_string("") => Id; ());
                    }
                }
                ControlKind::Tree | ControlKind::Table => {
                    let mut row = index;
                    if kind == ControlKind::Tree {
                        let path = STATE.with(|state| {
                            let state = state.borrow();
                            let nodes = &state.controls.get(&id)?.more.nodes;
                            let node = nodes.get(usize::try_from(index).ok()?)?;
                            let mut path = vec![node.object];
                            let mut at = node.parent;
                            while let Some(parent) = at {
                                path.push(nodes[parent].object);
                                at = nodes[parent].parent;
                            }
                            Some(path)
                        });
                        row = -1;
                        if let Some(path) = path {
                            for &parent in path[1..].iter().rev() {
                                send!(control, "expandItem:", parent => Id; ());
                            }
                            row = send!(control, "rowForItem:", path[0] => Id; isize);
                        }
                    }
                    if (0..send!(control, "numberOfRows"; isize)).contains(&row) {
                        let rows: Id = send!(class("NSIndexSet"), "indexSetWithIndex:", row as usize => usize; Id);
                        send!(control, "selectRowIndexes:byExtendingSelection:", rows => Id, 0i8 => i8; ());
                        send!(control, "scrollRowToVisible:", row => isize; ());
                    } else {
                        send!(control, "deselectAll:", NIL => Id; ());
                    }
                }
                _ => {}
            }
        }
    }
}

/// An editable combo box, not a pop-up button.
pub(super) fn is_combo(control: Id) -> bool {
    responds(control, "addItemWithObjectValue:")
}

pub(super) fn selected(id: usize) -> isize {
    let Some((kind, _, control, _)) = handles_of(id) else {
        return -1;
    };
    // SAFETY: documented getters.
    unsafe {
        match kind {
            ControlKind::Tabs => {
                let item: Id = send!(control, "selectedTabViewItem"; Id);
                if item.is_null() { -1 } else { send!(control, "indexOfTabViewItem:", item => Id; isize) }
            }
            ControlKind::Table => send!(control, "selectedRow"; isize),
            ControlKind::Tree => match send!(control, "selectedRow"; isize) {
                row if row < 0 => -1,
                row => item_index(send!(control, "itemAtRow:", row => isize; Id)).map_or(-1, |index| index as isize),
            },
            _ => -1,
        }
    }
}

pub(super) fn selection(id: usize) -> String {
    let Some((ControlKind::Table | ControlKind::ListBox, _, control, _)) = handles_of(id) else {
        return String::new();
    };
    let mut rows = Vec::new();
    // SAFETY: walking an NSIndexSet; NSNotFound ends it.
    unsafe {
        let set: Id = send!(control, "selectedRowIndexes"; Id);
        let mut row: usize = send!(set, "firstIndex"; usize);
        while row < isize::MAX as usize {
            rows.push(row.to_string());
            row = send!(set, "indexGreaterThanIndex:", row => usize; usize);
        }
    }
    rows.join(",")
}

/// Right clicks select the row they are on.
pub(super) fn select_under(id: usize, point: NSPoint) {
    let Some((ControlKind::Table | ControlKind::Tree | ControlKind::ListBox, _, control, _)) = handles_of(id) else {
        return;
    };
    // SAFETY: documented NSTableView calls.
    unsafe {
        let point: NSPoint = send!(control, "convertPoint:fromView:", point => NSPoint, NIL => Id; NSPoint);
        let row: isize = send!(control, "rowAtPoint:", point => NSPoint; isize);
        if row >= 0 && send!(control, "isRowSelected:", row => isize; i8) == 0 {
            let rows: Id = send!(class("NSIndexSet"), "indexSetWithIndex:", row as usize => usize; Id);
            send!(control, "selectRowIndexes:byExtendingSelection:", rows => Id, 0i8 => i8; ());
        }
    }
}

/// An autoreleased column.
fn new_column(name: &str) -> Id {
    // SAFETY: object creation with a valid identifier.
    unsafe {
        let column: Id = send!(class("NSTableColumn"), "alloc"; Id);
        let column: Id = send!(column, "initWithIdentifier:", ns_string(name) => Id; Id);
        send!(column, "autorelease"; Id)
    }
}

unsafe fn each_cell(table: Id, change: impl Fn(Id)) {
    // SAFETY: caller passes an NSTableView.
    unsafe {
        let columns: Id = send!(table, "tableColumns"; Id);
        for index in 0..send!(columns, "count"; usize) {
            let column: Id = send!(columns, "objectAtIndex:", index => usize; Id);
            change(send!(column, "dataCell"; Id));
        }
    }
}

unsafe fn font_cells(table: Id, font: Id) {
    // SAFETY: caller passes an NSTableView and an NSFont.
    unsafe { each_cell(table, |cell| send!(cell, "setFont:", font => Id; ())) };
}

unsafe fn color_cells(table: Id, shown: Id) {
    // SAFETY: caller passes an NSTableView and an NSColor.
    unsafe {
        each_cell(table, |cell| {
            if responds(cell, "setTextColor:") {
                send!(cell, "setTextColor:", shown => Id; ());
            }
        });
    }
}

pub(super) fn column_index(column: Id) -> Option<usize> {
    // SAFETY: a column of ours; the identifier is its number.
    rust_string(unsafe { send!(column, "identifier"; Id) }).parse().ok()
}

pub(super) fn cell_text(id: usize, column: Id, row: isize) -> Option<String> {
    let (row, column) = (usize::try_from(row).ok()?, column_index(column)?);
    read(id, |more| more.rows.get(row).and_then(|cells| cells.get(column).cloned()))?
}

fn item_index(item: Id) -> Option<usize> {
    // SAFETY: tree items are NSNumbers.
    (!item.is_null()).then(|| unsafe { send!(item, "integerValue"; isize) } as usize)
}

pub(super) extern "C" fn should_edit(_this: Id, _cmd: Sel, table: Id, _column: Id, _row: isize) -> i8 {
    lookup(table).and_then(|(id, ..)| read(id, |more| more.editable)).unwrap_or_default() as i8
}

pub(super) extern "C" fn cell_edited(_this: Id, _cmd: Sel, table: Id, value: Id, column: Id, row: isize) {
    guarded(|| {
        let (Some((id, ..)), Some(column), Ok(row)) = (lookup(table), column_index(column), usize::try_from(row)) else {
            return;
        };
        // SAFETY: an object a text cell edited.
        let text = rust_string(unsafe { send!(value, "description"; Id) });
        let changed = change(id, |entry| {
            let Some(cells) = entry.more.rows.get_mut(row) else {
                return false;
            };
            if cells.len() <= column {
                cells.resize(column + 1, String::new());
            }
            std::mem::replace(&mut cells[column], text.clone()) != text
        });
        if changed == Some(true) {
            post(Event::new(id, EventKind::Edit).at(row as f64, column as f64).with_text(text));
        }
    });
}

pub(super) extern "C" fn column_clicked(_this: Id, _cmd: Sel, table: Id, column: Id) {
    guarded(|| {
        if let (Some((id, ..)), Some(column)) = (lookup(table), column_index(column)) {
            post(Event::new(id, EventKind::ColumnClick).at(column as f64, 0.0));
        }
    });
}

pub(super) extern "C" fn tab_selected(_this: Id, _cmd: Sel, tabs: Id, _item: Id) {
    guarded(|| {
        if let Some((id, ..)) = lookup(tabs) {
            post(Event::new(id, EventKind::Change));
        }
    });
}

pub(super) extern "C" fn combo_selected(_this: Id, _cmd: Sel, notification: Id) {
    guarded(|| {
        // The box shows the new text only after this.
        // SAFETY: NSNotification's object is the combo box.
        let object: Id = unsafe { send!(notification, "object"; Id) };
        if QUIET.with(Cell::get) {
            return;
        }
        if let Some((id, ..)) = lookup(object) {
            // SAFETY: documented combo box calls.
            unsafe {
                let text: Id = send!(object, "objectValueOfSelectedItem"; Id);
                if !text.is_null() {
                    send!(object, "setStringValue:", text => Id; ());
                }
            }
            post(Event::new(id, EventKind::Change));
        }
    });
}

fn with_node<T>(tree: Id, item: Id, get: impl FnOnce(&[usize], &[Node], Option<&Node>) -> T) -> Option<T> {
    let (id, ..) = lookup(tree)?;
    read(id, |more| {
        let node = item_index(item).and_then(|index| more.nodes.get(index));
        match node {
            Some(node) => get(&node.children, &more.nodes, Some(node)),
            None => {
                let roots: Vec<usize> = (0..more.nodes.len()).filter(|&at| more.nodes[at].parent.is_none()).collect();
                get(&roots, &more.nodes, None)
            }
        }
    })
}

pub(super) extern "C" fn tree_count(_this: Id, _cmd: Sel, tree: Id, item: Id) -> isize {
    with_node(tree, item, |children, _, _| children.len() as isize).unwrap_or(0)
}

pub(super) extern "C" fn tree_child(_this: Id, _cmd: Sel, tree: Id, index: isize, item: Id) -> Id {
    with_node(tree, item, |children, nodes, _| {
        children.get(index as usize).map_or(NIL, |&child| nodes[child].object)
    })
    .unwrap_or(NIL)
}

pub(super) extern "C" fn tree_expandable(_this: Id, _cmd: Sel, tree: Id, item: Id) -> i8 {
    with_node(tree, item, |children, _, _| !children.is_empty()).unwrap_or_default() as i8
}

pub(super) extern "C" fn tree_value(_this: Id, _cmd: Sel, tree: Id, _column: Id, item: Id) -> Id {
    let text = with_node(tree, item, |_, _, node| node.map(|node| node.text.clone())).flatten();
    text.map_or(NIL, |text| ns_string(&text))
}

pub(super) extern "C" fn tree_should_edit(_this: Id, _cmd: Sel, _tree: Id, _column: Id, _item: Id) -> i8 {
    0
}

/// Write a number box's value the way it shows numbers.
pub(super) fn show_number(id: usize) {
    let (Some((_, _, control, stepper)), Some(decimals)) = (handles_of(id), read(id, |more| more.decimals)) else {
        return;
    };
    // SAFETY: both objects belong to this number box.
    unsafe {
        let value: f64 = send!(stepper, "doubleValue"; f64);
        send!(control, "setStringValue:", ns_string(&format!("{value:.decimals$}")) => Id; ());
    }
}

/// Take over what was typed in a number box.
pub(super) fn read_number(id: usize) {
    let Some((_, _, control, stepper)) = handles_of(id) else {
        return;
    };
    // SAFETY: both objects belong to this number box; the arrows clamp.
    unsafe {
        let typed = rust_string(send!(control, "stringValue"; Id)).trim().replace(',', ".");
        if let Ok(value) = typed.parse::<f64>() {
            send!(stepper, "setDoubleValue:", value => f64; ());
        }
    }
}

pub(super) fn tidy_number(id: usize) {
    let _quiet = Quiet::new();
    show_number(id);
}

/// Cut text that is longer than allowed.
pub(super) fn limit_text(id: usize, control: Id) {
    let Some(limit) = read(id, |more| more.max_length).filter(|limit| *limit > 0) else {
        return;
    };
    // SAFETY: a text field, or a text view with `string`.
    unsafe {
        let area = responds(control, "setString:");
        let text = rust_string(if area { send!(control, "string"; Id) } else { send!(control, "stringValue"; Id) });
        if text.chars().count() > limit {
            let _quiet = Quiet::new();
            let cut = ns_string(&text.chars().take(limit).collect::<String>());
            if area {
                send!(control, "setString:", cut => Id; ());
            } else {
                send!(control, "setStringValue:", cut => Id; ());
            }
        }
    }
}

/// Converts dates to the text scripts see, and back.
fn formatter(kind: ControlKind) -> Id {
    let format = if kind == ControlKind::DatePicker { "yyyy-MM-dd" } else { "HH:mm" };
    // SAFETY: a new autoreleased formatter with a fixed format.
    unsafe {
        let formatter: Id = send!(class("NSDateFormatter"), "new"; Id);
        let locale: Id = send!(class("NSLocale"), "alloc"; Id);
        let locale: Id = send!(locale, "initWithLocaleIdentifier:", ns_string("en_US_POSIX") => Id; Id);
        send!(formatter, "setLocale:", locale => Id; ());
        send!(locale, "release"; ());
        send!(formatter, "setDateFormat:", ns_string(format) => Id; ());
        send!(formatter, "autorelease"; Id)
    }
}

pub(super) fn when(kind: ControlKind, control: Id) -> String {
    // SAFETY: a date picker of ours.
    unsafe {
        let date: Id = send!(control, "dateValue"; Id);
        rust_string(send!(formatter(kind), "stringFromDate:", date => Id; Id))
    }
}

pub(super) fn set_when(kind: ControlKind, control: Id, text: &str) {
    // SAFETY: a date picker of ours; nil for text that is no date.
    unsafe {
        let mut date: Id = send!(formatter(kind), "dateFromString:", ns_string(text) => Id; Id);
        if date.is_null() {
            date = send!(class("NSDate"), "date"; Id);
        }
        send!(control, "setDateValue:", date => Id; ());
    }
}

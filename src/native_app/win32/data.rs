//! Tabs, tables, trees, dates and number boxes.

use super::super::form::{Align, parse_date, parse_time, tree_items};
use super::ffi::*;
use super::*;

const LVM_DELETECOLUMN: u32 = 0x101C;
const LVM_INSERTCOLUMNW: u32 = 0x1061;
const LVM_SETITEMCOUNT: u32 = 0x102F;
const LVM_GETNEXTITEM: u32 = 0x100C;
const LVM_SETITEMSTATE: u32 = 0x102B;
const LVM_ENSUREVISIBLE: u32 = 0x1013;
const LVM_GETHEADER: u32 = 0x101F;
const LVM_GETSUBITEMRECT: u32 = 0x1038;
const LVM_SETEXTENDEDLISTVIEWSTYLE: u32 = 0x1036;
const HDM_GETITEMW: u32 = 0x120B;
const HDM_SETITEMW: u32 = 0x120C;
const TVM_INSERTITEMW: u32 = 0x1132;
const TVM_DELETEITEM: u32 = 0x1101;
const TVM_EXPAND: u32 = 0x1102;
const TVM_GETNEXTITEM: u32 = 0x110A;
const TVM_SELECTITEM: u32 = 0x110B;
const TVM_HITTEST: u32 = 0x1111;
const TVI_ROOT: isize = -0x10000;
const TVI_LAST: isize = -0xFFFE;
const TCM_DELETEALLITEMS: u32 = 0x1309;
const TCM_INSERTITEMW: u32 = 0x133E;
const TCM_GETCURSEL: u32 = 0x130B;
const TCM_SETCURSEL: u32 = 0x130C;
const DTM_GETSYSTEMTIME: u32 = 0x1001;
const DTM_SETSYSTEMTIME: u32 = 0x1002;
const DTM_SETFORMATW: u32 = 0x1032;

const NM_CLICK: i32 = -2;
const NM_DBLCLK: i32 = -3;
const NM_RETURN: i32 = -4;
const NM_RCLICK: i32 = -5;
const LVN_ITEMCHANGED: i32 = -101;
const LVN_COLUMNCLICK: i32 = -108;
const LVN_ODSTATECHANGED: i32 = -115;
const LVN_GETDISPINFOW: i32 = -177;
const TVN_SELCHANGEDW: i32 = -451;
const TCN_SELCHANGE: i32 = -551;
const UDN_DELTAPOS: i32 = -722;
const DTN_DATETIMECHANGE: i32 = -759;

/// A cell being typed in.
pub(super) struct Editing {
    hwnd: HWND,
    id: usize,
    row: usize,
    column: usize,
}

impl Editing {
    pub(super) fn is_in(&self, id: usize) -> bool {
        self.id == id
    }
}

fn handle(id: usize) -> Option<(HWND, ControlKind)> {
    STATE.with(|state| state.borrow().controls.get(&id).map(|entry| (entry.hwnd, entry.kind)))
}

fn message(hwnd: HWND, message: u32, wparam: usize, lparam: isize) -> isize {
    // SAFETY: callers pass what the message is documented to take, to a
    // control of ours; pointers outlive the call.
    unsafe { SendMessageW(hwnd, message, wparam, lparam) }
}

/// WM_NOTIFY from a control. `None` leaves it to Windows.
pub(super) fn notified(lparam: LPARAM) -> Option<LRESULT> {
    // SAFETY: Windows passes a pointer to a structure starting with NMHDR.
    let header = unsafe { &*(lparam as *const NMHDR) };
    let id = STATE.with(|state| state.borrow().by_hwnd.get(&(header.from as usize)).copied())?;
    let kind = input::kind_of(id)?;
    match (kind, header.code) {
        (ControlKind::Tabs, TCN_SELCHANGE) | (ControlKind::Tree, TVN_SELCHANGEDW) => {
            post(Event::new(id, EventKind::Change));
        }
        (ControlKind::Link, NM_CLICK | NM_RETURN) => post(Event::new(id, EventKind::Click)),
        (ControlKind::Table, LVN_ITEMCHANGED) => {
            // SAFETY: this notification carries an NMLISTVIEW.
            let change = unsafe { &*(lparam as *const NMLISTVIEW) };
            // Whether a row is selected (not merely focused).
            if (change.new_state ^ change.old_state) & 0x2 != 0 {
                post(Event::new(id, EventKind::Change));
            }
        }
        (ControlKind::Table, LVN_ODSTATECHANGED) => post(Event::new(id, EventKind::Change)),
        (ControlKind::Table, LVN_COLUMNCLICK) => {
            // SAFETY: this notification carries an NMLISTVIEW.
            let column = unsafe { &*(lparam as *const NMLISTVIEW) }.sub_item;
            post(Event::new(id, EventKind::ColumnClick).at(column as f64, 0.0));
        }
        (ControlKind::Table, LVN_GETDISPINFOW) => {
            // SAFETY: this notification carries an NMLVDISPINFOW with a buffer
            // of `text_max` units when it asks for text.
            let item = unsafe { &mut (*(lparam as *mut NMLVDISPINFOW)).item };
            if item.mask & 0x1 != 0 && item.text_max > 0 && !item.text.is_null() {
                STATE.with(|state| {
                    let state = state.borrow();
                    let text = state
                        .controls
                        .get(&id)
                        .and_then(|entry| entry.extra.rows.get(item.item.max(0) as usize))
                        .and_then(|row| row.get(item.sub_item.max(0) as usize))
                        .map_or("", String::as_str);
                    let room = item.text_max as usize - 1;
                    let units: Vec<u16> = text.encode_utf16().take(room).chain(std::iter::once(0)).collect();
                    // SAFETY: at most `text_max` units.
                    unsafe { std::ptr::copy_nonoverlapping(units.as_ptr(), item.text, units.len()) };
                });
            }
        }
        (ControlKind::Table | ControlKind::Tree, NM_CLICK) => input::released(id),
        (ControlKind::Table, NM_DBLCLK) => {
            input::released(id);
            // SAFETY: this notification starts like an NMLISTVIEW.
            let at = unsafe { &*(lparam as *const NMLISTVIEW) };
            let editable = STATE.with(|state| {
                state.borrow().controls.get(&id).is_some_and(|entry| entry.extra.editable)
            });
            if editable && at.item >= 0 && at.sub_item >= 0 {
                edit_cell(id, header.from, at.item as usize, at.sub_item as usize);
            }
        }
        (ControlKind::Table, NM_RCLICK) => {
            input::right_clicked(id);
            return Some(1);
        }
        (ControlKind::Tree, NM_RCLICK) => {
            let mut hit = TVHITTESTINFO { point: POINT::default(), flags: 0, item: 0 };
            // SAFETY: plain calls.
            unsafe {
                GetCursorPos(&mut hit.point);
                ScreenToClient(header.from, &mut hit.point);
            }
            message(header.from, TVM_HITTEST, 0, &mut hit as *mut _ as isize);
            if hit.item != 0 {
                message(header.from, TVM_SELECTITEM, 9, hit.item);
            }
            input::right_clicked(id);
            return Some(1);
        }
        (ControlKind::NumberBox, UDN_DELTAPOS) => {
            // SAFETY: this notification carries an NMUPDOWN.
            let delta = unsafe { &*(lparam as *const NMUPDOWN) }.delta;
            let step = STATE.with(|state| state.borrow().controls.get(&id).map_or(1.0, |entry| entry.extra.step));
            let value = number(id) + delta as f64 * step;
            {
                let _quiet = Quiet::new();
                set_number(id, value);
            }
            send(Event::new(id, EventKind::Change));
            // The arrows keep their own position.
            return Some(1);
        }
        (ControlKind::DatePicker | ControlKind::TimePicker, DTN_DATETIMECHANGE) => {
            // Windows tells the same change twice.
            let now = when(id);
            let changed = STATE.with(|state| {
                let mut state = state.borrow_mut();
                let Some(entry) = state.controls.get_mut(&id) else {
                    return false;
                };
                std::mem::replace(&mut entry.extra.shown, now.clone()) != now
            });
            if changed {
                post(Event::new(id, EventKind::Change));
            }
        }
        _ => return None,
    }
    Some(0)
}

// Tables.

pub(super) fn start_table(hwnd: HWND, plain: bool) {
    // Whole rows, grid lines and no flicker.
    message(hwnd, LVM_SETEXTENDEDLISTVIEWSTYLE, 0, 0x1 | 0x20 | 0x1_0000);
    if plain {
        let theme = wide("Explorer");
        // SAFETY: our own window and a valid string.
        unsafe { SetWindowTheme(hwnd, theme.as_ptr(), std::ptr::null()) };
    }
}

pub(super) fn set_rows(id: usize, columns: &[Column], rows: &[Vec<String>], scale: f32) {
    let Some((hwnd, ControlKind::Table)) = handle(id) else {
        return;
    };
    end_edit(false);
    let old = STATE.with(|state| {
        let mut state = state.borrow_mut();
        let entry = state.controls.get_mut(&id)?;
        entry.extra.rows = rows.to_vec();
        if entry.extra.columns == columns {
            return None;
        }
        Some(std::mem::replace(&mut entry.extra.columns, columns.to_vec()).len())
    });
    if let Some(old) = old {
        for _ in 0..old {
            message(hwnd, LVM_DELETECOLUMN, 0, 0);
        }
        // Windows always aligns the first column left, so one is put in front
        // and taken away again.
        let blank = Column { title: String::new(), width: 0.0, align: Align::Left };
        for (index, column) in std::iter::once(&blank).chain(columns).enumerate() {
            let title = wide(&column.title);
            let item = LVCOLUMNW {
                mask: 0x1 | 0x2 | 0x4 | 0x8,
                format: match column.align {
                    Align::Right => 1,
                    Align::Center => 2,
                    _ => 0,
                },
                width: (column.width * scale).round() as i32,
                text: title.as_ptr(),
                text_max: 0,
                sub_item: index as i32,
                image: 0,
                order: 0,
                min: 0,
                default: 0,
                ideal: 0,
            };
            message(hwnd, LVM_INSERTCOLUMNW, index, &item as *const _ as isize);
        }
        message(hwnd, LVM_DELETECOLUMN, 0, 0);
    }
    message(hwnd, LVM_SETITEMCOUNT, rows.len(), 0);
    looks::repaint(hwnd);
}

pub(super) fn set_sort(hwnd: HWND, value: &str, columns: usize) {
    let (column, direction) = value.split_once(' ').unwrap_or((value, "asc"));
    let sorted = column.parse::<usize>().ok();
    let header = message(hwnd, LVM_GETHEADER, 0, 0) as HWND;
    for index in 0..columns {
        let mut item = HDITEMW {
            mask: 0x4,
            width: 0,
            text: std::ptr::null_mut(),
            bitmap: std::ptr::null_mut(),
            text_max: 0,
            format: 0,
            param: 0,
            image: 0,
            order: 0,
            filter: 0,
            filter_data: std::ptr::null_mut(),
            state: 0,
        };
        message(header, HDM_GETITEMW, index, &mut item as *mut _ as isize);
        item.format &= !0x600;
        if sorted == Some(index) {
            item.format |= if direction == "desc" { 0x200 } else { 0x400 };
        }
        message(header, HDM_SETITEMW, index, &item as *const _ as isize);
    }
}

fn set_row_state(hwnd: HWND, row: isize, state: u32, mask: u32) {
    let item = LVITEMW {
        mask: 0,
        item: 0,
        sub_item: 0,
        state,
        state_mask: mask,
        text: std::ptr::null_mut(),
        text_max: 0,
        image: 0,
        param: 0,
        indent: 0,
        group: 0,
        columns: 0,
        column_list: std::ptr::null_mut(),
        column_formats: std::ptr::null_mut(),
        group_index: 0,
    };
    message(hwnd, LVM_SETITEMSTATE, row as usize, &item as *const _ as isize);
}

/// Open a text box over a cell.
fn edit_cell(id: usize, hwnd: HWND, row: usize, column: usize) {
    end_edit(true);
    let (text, font) = {
        let found = STATE.with(|state| {
            let state = state.borrow();
            let extra = &state.controls.get(&id)?.extra;
            let text = extra.rows.get(row)?.get(column).cloned().unwrap_or_default();
            Some((text, extra.columns.len(), extra.font))
        });
        match found {
            Some((text, columns, font)) if column < columns => (text, font),
            _ => return,
        }
    };
    // The first column's rectangle is the whole row, so take its label's.
    let mut rect = RECT {
        left: if column == 0 { 2 } else { 0 },
        top: column as i32,
        right: 0,
        bottom: 0,
    };
    message(hwnd, LVM_GETSUBITEMRECT, row, &mut rect as *mut _ as isize);
    let class = wide("EDIT");
    let text = wide(&text);
    // SAFETY: valid strings; a child of our own table.
    let edit = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            text.as_ptr(),
            WS_CHILD | WS_VISIBLE | 0x0080_0000 | ES_AUTOHSCROLL,
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
            hwnd,
            std::ptr::null_mut(),
            GetModuleHandleW(std::ptr::null()),
            std::ptr::null_mut(),
        )
    };
    if edit.is_null() {
        return;
    }
    message(edit, WM_SETFONT, font, 1);
    message(edit, 0x00B1 /* EM_SETSEL */, 0, -1);
    STATE.with(|state| state.borrow_mut().editing = Some(Editing { hwnd: edit, id, row, column }));
    // SAFETY: our new window.
    unsafe { SetFocus(edit) };
}

/// Close the text box over a cell, taking what was typed if `keep`.
pub(super) fn end_edit(keep: bool) {
    let Some(editing) = STATE.with(|state| state.borrow_mut().editing.take()) else {
        return;
    };
    let text = window_text(editing.hwnd);
    // SAFETY: our own windows.
    unsafe {
        if GetFocus() == editing.hwnd {
            SetFocus(GetParent(editing.hwnd));
        }
        DestroyWindow(editing.hwnd);
    }
    let changed = keep
        && STATE.with(|state| {
            let mut state = state.borrow_mut();
            let Some(entry) = state.controls.get_mut(&editing.id) else {
                return false;
            };
            let Some(row) = entry.extra.rows.get_mut(editing.row) else {
                return false;
            };
            if row.len() <= editing.column {
                row.resize(editing.column + 1, String::new());
            }
            let before = std::mem::replace(&mut row[editing.column], text.clone());
            before != text
        });
    if changed {
        if let Some((hwnd, _)) = handle(editing.id) {
            looks::repaint(hwnd);
        }
        post(
            Event::new(editing.id, EventKind::Edit)
                .at(editing.row as f64, editing.column as f64)
                .with_text(text),
        );
    }
}

fn edit_window() -> Option<HWND> {
    STATE.with(|state| state.borrow().editing.as_ref().map(|editing| editing.hwnd))
}

/// The focus moved: a cell being typed in is done.
pub(super) fn end_edit_unless(focus: HWND) {
    if edit_window().is_some_and(|hwnd| hwnd != focus) {
        end_edit(true);
    }
}

/// Enter, Tab and Escape while a cell is typed in.
pub(super) fn editing_key(message: &MSG) -> bool {
    if edit_window() != Some(message.hwnd) || message.message != WM_KEYDOWN {
        return false;
    }
    match message.wParam {
        0x0D | 0x09 => end_edit(true),
        0x1B => end_edit(false),
        _ => return false,
    }
    true
}

// Everything with a selected row.

pub(super) fn set_items(id: usize, items: &[String]) {
    let Some((hwnd, kind)) = handle(id) else {
        return;
    };
    match kind {
        ControlKind::Tabs => {
            message(hwnd, TCM_DELETEALLITEMS, 0, 0);
            for (index, item) in items.iter().enumerate() {
                let text = wide(item);
                let item = TCITEMW {
                    mask: 0x1,
                    state: 0,
                    state_mask: 0,
                    text: text.as_ptr(),
                    text_max: 0,
                    image: -1,
                    param: 0,
                };
                message(hwnd, TCM_INSERTITEMW, index, &item as *const _ as isize);
            }
        }
        ControlKind::Tree => {
            message(hwnd, 0x000B /* WM_SETREDRAW */, 0, 0);
            message(hwnd, TVM_DELETEITEM, 0, TVI_ROOT);
            let mut handles = Vec::with_capacity(items.len());
            let mut parents: Vec<isize> = Vec::new();
            for (depth, text) in tree_items(items) {
                parents.truncate(depth);
                let text = wide(text);
                let item = TVINSERTSTRUCTW {
                    parent: parents.last().copied().unwrap_or(TVI_ROOT),
                    after: TVI_LAST,
                    mask: 0x1,
                    item: 0,
                    state: 0,
                    state_mask: 0,
                    text: text.as_ptr(),
                    text_max: 0,
                    image: 0,
                    selected_image: 0,
                    children: 0,
                    param: 0,
                    integral: 0,
                    state_ex: 0,
                    window: std::ptr::null_mut(),
                    expanded_image: 0,
                    reserved: 0,
                };
                let new = message(hwnd, TVM_INSERTITEMW, 0, &item as *const _ as isize);
                parents.push(new);
                handles.push(new);
            }
            for &item in &handles {
                message(hwnd, TVM_EXPAND, 2, item);
            }
            message(hwnd, 0x000B, 1, 0);
            looks::repaint(hwnd);
            STATE.with(|state| {
                if let Some(entry) = state.borrow_mut().controls.get_mut(&id) {
                    entry.extra.tree = handles;
                }
            });
        }
        _ => {}
    }
}

pub(super) fn select(id: usize, index: i32) {
    let Some((hwnd, kind)) = handle(id) else {
        return;
    };
    match kind {
        ControlKind::Tabs => {
            message(hwnd, TCM_SETCURSEL, index as isize as usize, 0);
        }
        ControlKind::Table => {
            set_row_state(hwnd, -1, 0, 0x3);
            if index >= 0 {
                set_row_state(hwnd, index as isize, 0x3, 0x3);
                message(hwnd, LVM_ENSUREVISIBLE, index as usize, 0);
            }
        }
        ControlKind::Tree => {
            let item = STATE.with(|state| {
                let state = state.borrow();
                let entry = state.controls.get(&id)?;
                entry.extra.tree.get(usize::try_from(index).ok()?).copied()
            });
            message(hwnd, TVM_SELECTITEM, 9, item.unwrap_or(0));
        }
        ControlKind::ListBox if several(hwnd) => {
            message(hwnd, LB_SETSEL, 0, -1);
            if index >= 0 {
                message(hwnd, LB_SETSEL, 1, index as isize);
            }
        }
        _ => {}
    }
}

pub(super) fn selected(id: usize) -> i32 {
    let Some((hwnd, kind)) = handle(id) else {
        return -1;
    };
    match kind {
        ControlKind::Tabs => message(hwnd, TCM_GETCURSEL, 0, 0) as i32,
        ControlKind::Table | ControlKind::ListBox => selection(id).first().map_or(-1, |row| *row as i32),
        ControlKind::Tree => {
            let caret = message(hwnd, TVM_GETNEXTITEM, 9, 0);
            STATE.with(|state| {
                let state = state.borrow();
                let entry = state.controls.get(&id);
                entry
                    .and_then(|entry| entry.extra.tree.iter().position(|item| *item == caret))
                    .map_or(-1, |index| index as i32)
            })
        }
        _ => -1,
    }
}

/// A list box where several rows can be selected.
pub(super) fn several(hwnd: HWND) -> bool {
    looks::style(hwnd) & LBS_EXTENDEDSEL != 0
}

pub(super) fn selection(id: usize) -> Vec<usize> {
    let Some((hwnd, kind)) = handle(id) else {
        return Vec::new();
    };
    match kind {
        ControlKind::ListBox if several(hwnd) => {
            let count = message(hwnd, 0x0190 /* LB_GETSELCOUNT */, 0, 0).max(0) as usize;
            let mut rows = vec![0i32; count];
            let got = message(hwnd, 0x0191 /* LB_GETSELITEMS */, count, rows.as_mut_ptr() as isize);
            rows.truncate(got.max(0) as usize);
            rows.into_iter().map(|row| row as usize).collect()
        }
        ControlKind::ListBox => usize::try_from(message(hwnd, LB_GETCURSEL, 0, 0)).into_iter().collect(),
        ControlKind::Table => {
            let mut rows = Vec::new();
            let mut at = -1isize;
            loop {
                at = message(hwnd, LVM_GETNEXTITEM, at as usize, 0x2);
                match usize::try_from(at) {
                    Ok(row) => rows.push(row),
                    Err(_) => return rows,
                }
            }
        }
        _ => Vec::new(),
    }
}

pub(super) fn set_selection(id: usize, rows: &str) {
    let Some((hwnd, kind)) = handle(id) else {
        return;
    };
    let rows: Vec<i32> = rows.split(',').filter_map(|row| row.parse().ok()).collect();
    if kind == ControlKind::ListBox && !several(hwnd) {
        message(hwnd, LB_SETCURSEL, rows.first().copied().unwrap_or(-1) as isize as usize, 0);
        return;
    }
    select(id, -1);
    for row in rows {
        match kind {
            ControlKind::Table => set_row_state(hwnd, row as isize, 0x2, 0x2),
            ControlKind::ListBox => {
                message(hwnd, LB_SETSEL, 1, row as isize);
            }
            _ => {}
        }
    }
}

/// Right clicks select the row they are on, as in other lists.
pub(super) fn select_under(id: usize, point: &POINT) {
    let Some((hwnd, _)) = handle(id) else {
        return;
    };
    let mut at = POINT { x: point.x, y: point.y };
    // SAFETY: plain call.
    unsafe { ScreenToClient(hwnd, &mut at) };
    let found = message(hwnd, 0x01A9 /* LB_ITEMFROMPOINT */, 0, (at.y as isize) << 16 | (at.x as isize & 0xffff));
    let row = (found & 0xffff) as usize;
    if (found >> 16) & 1 == 0 && !selection(id).contains(&row) {
        let _quiet = Quiet::new();
        if several(hwnd) {
            select(id, row as i32);
        } else {
            message(hwnd, LB_SETCURSEL, row, 0);
        }
        drop(_quiet);
        post(Event::new(id, EventKind::Change));
    }
}

// Number boxes keep their value as text, which leaves room for decimals.

pub(super) fn number(id: usize) -> f64 {
    let Some((hwnd, _)) = handle(id) else {
        return 0.0;
    };
    let typed = window_text(hwnd).trim().replace(',', ".").parse::<f64>().ok();
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        let Some(entry) = state.controls.get_mut(&id) else {
            return 0.0;
        };
        let extra = &mut entry.extra;
        if let Some(typed) = typed.filter(|typed| typed.is_finite()) {
            extra.value = typed.clamp(extra.min, extra.max.max(extra.min));
        }
        extra.value
    })
}

pub(super) fn set_number(id: usize, value: f64) {
    let shown = STATE.with(|state| {
        let mut state = state.borrow_mut();
        let entry = state.controls.get_mut(&id)?;
        let extra = &mut entry.extra;
        let power = 10f64.powi(extra.decimals as i32);
        extra.value = (value.clamp(extra.min, extra.max.max(extra.min)) * power).round() / power;
        // No "-0".
        extra.value += 0.0;
        Some((entry.hwnd, format!("{:.*}", extra.decimals, extra.value)))
    });
    if let Some((hwnd, text)) = shown
        && window_text(hwnd) != text
    {
        let text = wide(&text);
        // SAFETY: our own window and a valid string.
        unsafe { SetWindowTextW(hwnd, text.as_ptr()) };
    }
}

/// Write out what was typed the way the box shows numbers.
pub(super) fn tidy_number(id: usize) {
    let _quiet = Quiet::new();
    set_number(id, number(id));
}

/// Only digits can be typed when nothing else makes sense.
pub(super) fn update_digits(id: usize) {
    let found = STATE.with(|state| {
        let state = state.borrow();
        state
            .controls
            .get(&id)
            .map(|entry| (entry.hwnd, entry.extra.decimals == 0 && entry.extra.min >= 0.0))
    });
    if let Some((hwnd, digits)) = found {
        let style = looks::style(hwnd);
        looks::set_style(hwnd, if digits { style | ES_NUMBER } else { style & !ES_NUMBER });
    }
}

// Dates and times.

pub(super) fn start_time(hwnd: HWND) {
    let mut format = [0u16; 80];
    // The hours and minutes of the user's own format.
    // SAFETY: a buffer of the length given; null means the user's locale.
    let got = unsafe { GetLocaleInfoEx(std::ptr::null(), 0x79, format.as_mut_ptr(), format.len() as i32) };
    if got > 0 {
        message(hwnd, DTM_SETFORMATW, 0, format.as_ptr() as isize);
    }
}

pub(super) fn when(id: usize) -> String {
    let Some((hwnd, kind)) = handle(id) else {
        return String::new();
    };
    let mut time = SYSTEMTIME::default();
    message(hwnd, DTM_GETSYSTEMTIME, 0, &mut time as *mut _ as isize);
    if kind == ControlKind::DatePicker {
        format!("{:04}-{:02}-{:02}", time.year, time.month, time.day)
    } else {
        format!("{:02}:{:02}", time.hour, time.minute)
    }
}

pub(super) fn set_when(id: usize, text: &str) {
    let Some((hwnd, kind)) = handle(id) else {
        return;
    };
    let mut time = SYSTEMTIME::default();
    // SAFETY: plain call.
    unsafe { GetLocalTime(&mut time) };
    if kind == ControlKind::DatePicker {
        if let Some((year, month, day)) = parse_date(text) {
            (time.year, time.month, time.day) = (year.clamp(1601, 9999) as u16, month as u16, day as u16);
        }
    } else if let Some((hour, minute)) = parse_time(text) {
        (time.hour, time.minute, time.second) = (hour as u16, minute as u16, 0);
    }
    message(hwnd, DTM_SETSYSTEMTIME, 0, &time as *const _ as isize);
    let now = when(id);
    STATE.with(|state| {
        if let Some(entry) = state.borrow_mut().controls.get_mut(&id) {
            entry.extra.shown = now;
        }
    });
}

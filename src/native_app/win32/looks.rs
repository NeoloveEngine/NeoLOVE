//! Fonts, colors, icons, cursors and the buttons drawn by hand: those with a
//! color of their own, toolbar buttons and switches.

use super::ffi::*;
use super::*;

const BS_OWNERDRAW: u32 = 0xB;
const BS_TYPEMASK: u32 = 0xF;
const COLOR_HIGHLIGHT: i32 = 13;
const COLOR_BTNTEXT: i32 = 18;
const COLOR_GRAYTEXT: i32 = 17;
const COLOR_WINDOW: i32 = 5;
const GWL_STYLE: i32 = -16;
const DT_CENTER_ONE_LINE: u32 = 0x1 | 0x4 | 0x20;
const DT_CALCRECT: u32 = 0x400;

pub(super) fn style(hwnd: HWND) -> u32 {
    // SAFETY: plain call.
    unsafe { GetWindowLongW(hwnd, GWL_STYLE) as u32 }
}

pub(super) fn set_style(hwnd: HWND, style: u32) {
    // SAFETY: plain call on our own window.
    unsafe { SetWindowLongW(hwnd, GWL_STYLE, style as i32) };
}

pub(super) fn repaint(hwnd: HWND) {
    // SAFETY: plain call.
    unsafe { InvalidateRect(hwnd, std::ptr::null(), 1) };
}

/// "#rrggbb" as Windows writes colors.
pub(super) fn color(text: &str) -> Option<u32> {
    super::super::bitmap::parse_color(text).map(colorref)
}

fn mix(a: u32, b: u32, amount: u32) -> u32 {
    let channel = |shift: u32| {
        let (a, b) = ((a >> shift) & 0xff, (b >> shift) & 0xff);
        ((a * (100 - amount) + b * amount) / 100) << shift
    };
    channel(0) | channel(8) | channel(16)
}

/// What is behind a control: its own color, a tab page or the window.
pub(super) fn background(id: usize) -> u32 {
    let (own, on_page, window) = STATE.with(|state| {
        let state = state.borrow();
        let extra = state.controls.get(&id).map(|entry| (entry.extra.background, entry.extra.on_page));
        let (own, on_page) = extra.unwrap_or_default();
        (own, on_page, state.colors.as_ref().map(|colors| colors.window))
    });
    own.or(window).unwrap_or_else(|| {
        // SAFETY: plain call.
        unsafe { GetSysColor(if on_page { COLOR_WINDOW } else { COLOR_BTNFACE }) }
    })
}

/// The brush and text color for a control Windows is about to paint.
pub(super) fn paint_colors(control: HWND, field: bool) -> Option<(u32, u32, HANDLE)> {
    STATE.with(|state| {
        let state = state.borrow();
        let extra = state
            .by_hwnd
            .get(&(control as usize))
            .and_then(|id| state.controls.get(id))
            .map(|entry| &entry.extra);
        let own = extra.is_some_and(|extra| extra.background.is_some() || extra.color.is_some());
        let on_page = extra.is_some_and(|extra| extra.on_page) && !field;
        if state.colors.is_none() && !own && !on_page {
            return None;
        }
        // SAFETY: plain calls.
        let system = |index: i32| unsafe { (GetSysColor(index), GetSysColorBrush(index)) };
        let (usual_text, usual_back, usual_brush) = match &state.colors {
            Some(colors) if field => (colors.text, colors.field, colors.field_brush),
            Some(colors) => (colors.text, colors.window, colors.window_brush),
            None => {
                let (back, brush) = system(if field || on_page { COLOR_WINDOW } else { COLOR_BTNFACE });
                (system(8).0, back, brush)
            }
        };
        let extra = extra?;
        let (back, brush) = match extra.background {
            Some(color) => (color, extra.brush as HANDLE),
            None => (usual_back, usual_brush),
        };
        Some((extra.color.unwrap_or(usual_text), back, brush))
    })
    .or_else(|| {
        STATE.with(|state| {
            let state = state.borrow();
            let colors = state.colors.as_ref()?;
            Some(if field {
                (colors.text, colors.field, colors.field_brush)
            } else {
                (colors.text, colors.window, colors.window_brush)
            })
        })
    })
}

/// Make the font an option describes: family, size, bold, italic, underline.
pub(super) fn font(text: &str, usual: (&str, f32), scale: f32) -> HANDLE {
    let mut lines = text.split('\n');
    let family = lines.next().filter(|family| !family.is_empty()).unwrap_or(usual.0);
    let size = lines.next().and_then(|size| size.parse::<f32>().ok()).filter(|size| *size > 0.0);
    let mut on = || (lines.next() == Some("1")) as u32;
    let (bold, italic, underline) = (on(), on(), on());
    let face = wide(family);
    let pixels = (size.unwrap_or(usual.1) * scale).round() as i32;
    let weight = if bold == 1 { 700 } else { 400 };
    // SAFETY: a valid face name.
    unsafe { CreateFontW(-pixels.max(1), 0, 0, 0, weight, italic, underline, 0, 1, 0, 0, 5, 0, face.as_ptr()) }
}

pub(super) fn cursor(name: &str) -> HANDLE {
    let id: usize = match name {
        "hand" => 32649,
        "text" => 32513,
        "cross" => 32515,
        "wait" => 32514,
        "move" => 32646,
        "horizontal" => 32644,
        "vertical" => 32645,
        "no" => 32648,
        _ => return std::ptr::null_mut(),
    };
    // SAFETY: one of the system's own cursors.
    unsafe { LoadCursorW(std::ptr::null_mut(), id as *const u16) }
}

/// An icon of `width` by `height` pixels.
pub(super) fn icon(image: &Bitmap, width: u32, height: u32) -> HANDLE {
    let Some(picture) = image::RgbaImage::from_raw(image.width, image.height, image.rgba.clone()) else {
        return std::ptr::null_mut();
    };
    let (width, height) = (width.clamp(1, 256), height.clamp(1, 256));
    let mut pixels = image::imageops::resize(&picture, width, height, image::imageops::FilterType::Triangle).into_raw();
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    // Rows of a one-bit bitmap are padded to 16 bits.
    let mask = vec![0u8; (width.div_ceil(16) * 2 * height) as usize];
    // SAFETY: both buffers hold what their bitmaps need; the icon copies them.
    unsafe {
        let info = ICONINFO {
            icon: 1,
            x: 0,
            y: 0,
            mask: CreateBitmap(width as i32, height as i32, 1, 1, mask.as_ptr().cast()),
            color: CreateBitmap(width as i32, height as i32, 1, 32, pixels.as_ptr().cast()),
        };
        let icon = CreateIconIndirect(&info);
        DeleteObject(info.mask);
        DeleteObject(info.color);
        icon
    }
}

fn is_drawn(entry: &Entry) -> bool {
    let extra = &entry.extra;
    entry.kind == ControlKind::Toggle
        || (entry.kind == ControlKind::Button && (extra.flat || extra.color.is_some() || extra.background.is_some()))
}

/// Switch a button between Windows' drawing and ours, and repaint it.
pub(super) fn update_button(id: usize) {
    let Some((hwnd, drawn)) = STATE.with(|state| {
        let state = state.borrow();
        state.controls.get(&id).map(|entry| (entry.hwnd, is_drawn(entry)))
    }) else {
        return;
    };
    let kind = if drawn { BS_OWNERDRAW } else { 0 };
    let before = style(hwnd);
    if before & BS_TYPEMASK != kind {
        set_style(hwnd, before & !BS_TYPEMASK | kind);
    }
    repaint(hwnd);
}

fn text_size(dc: HANDLE, text: &[u16]) -> (i32, i32) {
    let mut rect = RECT::default();
    // SAFETY: a NUL-terminated string and a valid device context.
    unsafe { DrawTextW(dc, text.as_ptr(), -1, &mut rect, DT_CALCRECT | DT_CENTER_ONE_LINE) };
    (rect.right, rect.bottom)
}

/// The width a control's text needs, in device pixels.
pub(super) fn natural_width(hwnd: HWND, font: HANDLE) -> i32 {
    let text = wide(&window_text(hwnd));
    // SAFETY: a paired GetDC/ReleaseDC and select/restore.
    unsafe {
        let dc = GetDC(hwnd);
        let before = SelectObject(dc, font);
        let (width, _) = text_size(dc, &text);
        SelectObject(dc, before);
        ReleaseDC(hwnd, dc);
        width
    }
}

/// WM_DRAWITEM for the buttons above.
pub(super) fn draw_item(item: &DRAWITEMSTRUCT) -> bool {
    struct Shown {
        id: usize,
        toggle: bool,
        on: bool,
        flat: bool,
        color: Option<u32>,
        background: Option<u32>,
        icon: HANDLE,
        icon_size: (i32, i32),
        font: HANDLE,
        hovered: bool,
        scale: f32,
    }
    let Some(shown) = STATE.with(|state| {
        let state = state.borrow();
        let id = *state.by_hwnd.get(&(item.window as usize))?;
        let entry = state.controls.get(&id)?;
        let extra = &entry.extra;
        Some(Shown {
            id,
            toggle: entry.kind == ControlKind::Toggle,
            on: extra.on,
            flat: extra.flat,
            color: extra.color.or(state.colors.as_ref().filter(|_| extra.flat).map(|colors| colors.text)),
            background: extra.background,
            icon: extra.icon as HANDLE,
            icon_size: extra.icon_size,
            font: extra.font as HANDLE,
            hovered: state.hover == Some(id),
            scale: state.scale,
        })
    }) else {
        return false;
    };
    let enabled = item.state & 0x4 == 0;
    let down = item.state & 0x1 != 0;
    let behind = background(shown.id);
    let (width, height) = (item.rect.right - item.rect.left, item.rect.bottom - item.rect.top);
    let fill = |rect: &RECT, color: u32| {
        // SAFETY: a brush made, used and deleted here.
        unsafe {
            let brush = CreateSolidBrush(color);
            FillRect(item.dc, rect, brush);
            DeleteObject(brush);
        }
    };
    // SAFETY: plain call.
    let system = |index: i32| unsafe { GetSysColor(index) };
    if shown.toggle {
        fill(&item.rect, behind);
        let on = shown.background.filter(|_| shown.on).unwrap_or(system(COLOR_HIGHLIGHT));
        let mut track = if shown.on { on } else { 0x8a8a8a };
        if !enabled {
            track = mix(track, behind, 55);
        }
        let high = height.min((26.0 * shown.scale) as i32);
        draw_switch(item.dc, (width.min(high * 19 / 10), high), (height - high) / 2, track, behind, shown.on);
        if item.state & 0x10 != 0 && item.state & 0x200 == 0 {
            // SAFETY: a valid device context and rectangle.
            unsafe { DrawFocusRect(item.dc, &item.rect) };
        }
        return true;
    }
    let mut face = shown.background.unwrap_or(if shown.flat { behind } else { system(COLOR_BTNFACE) });
    // Toolbar buttons show a box under the pointer or while they are on.
    let boxed = !shown.flat || shown.on || (enabled && (shown.hovered || down));
    if shown.flat && boxed {
        face = mix(behind, shown.color.unwrap_or(system(COLOR_BTNTEXT)), if down { 22 } else { 12 });
    } else if down {
        face = mix(face, 0, 18);
    } else if shown.hovered && enabled {
        face = mix(face, 0xff_ffff, 14);
    }
    if !enabled && !shown.flat {
        face = mix(face, behind, 50);
    }
    fill(&item.rect, face);
    let text = wide(&window_text(item.window));
    // SAFETY: valid device context, strings and handles; restored afterwards.
    unsafe {
        if boxed {
            let brush = CreateSolidBrush(mix(face, 0, 30));
            FrameRect(item.dc, &item.rect, brush);
            DeleteObject(brush);
        }
        let before = SelectObject(item.dc, shown.font);
        SetBkMode(item.dc, 1);
        let color = if enabled {
            shown.color.unwrap_or(system(COLOR_BTNTEXT))
        } else {
            system(COLOR_GRAYTEXT)
        };
        SetTextColor(item.dc, color);
        let has_text = text.len() > 1;
        let gap = if has_text && !shown.icon.is_null() { (5.0 * shown.scale) as i32 } else { 0 };
        let icon = if shown.icon.is_null() { (0, 0) } else { shown.icon_size };
        let text_width = if has_text { text_size(item.dc, &text).0 } else { 0 };
        let x = item.rect.left + ((width - icon.0 - gap - text_width) / 2).max(2);
        if !shown.icon.is_null() {
            DrawIconEx(
                item.dc,
                x,
                item.rect.top + (height - icon.1) / 2,
                shown.icon,
                icon.0,
                icon.1,
                0,
                std::ptr::null_mut(),
                3,
            );
        }
        let mut rect = copy(&item.rect);
        rect.left = x + icon.0 + gap;
        rect.right = rect.right.max(rect.left);
        if has_text {
            // Left of what is left: the group was centered above.
            DrawTextW(item.dc, text.as_ptr(), -1, &mut rect, 0x4 | 0x20 | 0x8000);
        }
        SelectObject(item.dc, before);
        if item.state & 0x10 != 0 && item.state & 0x200 == 0 && !shown.flat {
            let inside = RECT {
                left: item.rect.left + 3,
                top: item.rect.top + 3,
                right: item.rect.right - 3,
                bottom: item.rect.bottom - 3,
            };
            DrawFocusRect(item.dc, &inside);
        }
    }
    true
}

pub(super) fn copy(rect: &RECT) -> RECT {
    RECT {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    }
}

/// A smooth on/off switch at the left of its control.
fn draw_switch(dc: HANDLE, size: (i32, i32), top: i32, track: u32, behind: u32, on: bool) {
    let (width, height) = (size.0.max(4), size.1.max(4));
    let radius = height as f32 / 2.0;
    let knob = if on { width as f32 - radius } else { radius };
    let mut bgra = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let away = |cx: f32, r: f32| ((px - cx).hypot(py - radius) - r + 0.5).clamp(0.0, 1.0);
            let near = px.clamp(radius, width as f32 - radius);
            let outside = (away(near, radius - 1.0) * 100.0) as u32;
            let off_knob = (away(knob, radius - 4.0) * 100.0) as u32;
            let color = mix(mix(0xff_ffff, track, off_knob), behind, outside);
            bgra.extend_from_slice(&[(color >> 16) as u8, (color >> 8) as u8, color as u8, 255]);
        }
    }
    let info = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width,
        biHeight: -height,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: 0,
        biSizeImage: 0,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };
    // SAFETY: the pixels match the header.
    unsafe {
        StretchDIBits(dc, 0, top, width, height, 0, 0, width, height, bgra.as_ptr().cast(), &info, 0, SRCCOPY)
    };
}

pub(super) fn dark() -> bool {
    let path = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let name = wide("AppsUseLightTheme");
    let (mut value, mut size) = (1u32, 4u32);
    // SAFETY: a four-byte buffer for a REG_DWORD of HKEY_CURRENT_USER.
    let result = unsafe {
        RegGetValueW(
            0x8000_0001_u32 as i32 as isize,
            path.as_ptr(),
            name.as_ptr(),
            0x10,
            std::ptr::null_mut(),
            (&mut value as *mut u32).cast(),
            &mut size,
        )
    };
    result == 0 && value == 0
}

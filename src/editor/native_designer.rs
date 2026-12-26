//! The Native project designer: a WinForms-style surface for laying out a
//! Native project's forms (`forms/*.form.json`) with OS-native controls.
//! `main` is the app's window; other forms are dialogs the script opens.
//!
//! The toolbox places controls on the form; selected controls move with the
//! mouse or arrow keys and resize from their handles. The toolbar previews the
//! form as it looks on Windows, macOS and Linux (Qt), and **Unify UI** gives
//! every OS the look of the current one. Double-clicking a control adds an
//! event handler to the project's script, in the project's language.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use winit::dpi::LogicalSize;
use winit::event::{
    ElementState, Event, KeyboardInput, MouseButton, VirtualKeyCode, WindowEvent,
};
use winit::event_loop::ControlFlow;
use winit::window::Window;

use super::app::{self, EditorConfig};
use super::ui::{self, Fonts, Painter, Rect, Rgba, Ui, icon};
use super::{
    EditorFrameBuffer, EditorSurface, PendingInput, FramePacer,
    editor_surface_dimensions, present_editor_frame,
};
use crate::native_app::form::{self, Control, ControlKind, Fit, Form, Look, PickMode, Platform};
use crate::native_app::{layout, templates};

mod arrange;
mod bin;
mod controls;
mod menu_editor;
mod panes;
mod properties;

const TOOLBAR_H: f32 = 48.0;
const STATUS_H: f32 = 26.0;
const CONSOLE_H: f32 = 150.0;
const GRID: f32 = 4.0;
const HANDLE: f32 = 7.0;
const MIN_SIZE: f32 = 8.0;
const MIN_ZOOM: f32 = 0.25;
const MAX_ZOOM: f32 = 6.0;

pub(super) fn run(project_root: PathBuf) -> Result<(), String> {
    let config = app::load_config(&app::global_config_path());
    let fonts = load_fonts(&config)?;
    let mut designer = Designer::open(project_root, config)?;
    let smoke = std::env::var_os("NEOLOVE_EDITOR_SMOKE").map(PathBuf::from);

    let event_loop = super::trackpad::event_loop();
    let window = super::editor_window_builder()
        .with_title(designer.title())
        .with_inner_size(LogicalSize::new(1280.0, 800.0))
        .with_min_inner_size(LogicalSize::new(820.0, 520.0))
        .build(&event_loop)
        .map_err(|error| format!("failed to create designer window: {error}"))?;
    #[cfg(target_os = "macos")]
    super::prepare_mac_app(&window);
    let window = Arc::new(window);
    let mut surface = EditorSurface::new(&event_loop, window.clone());
    let mut frame_buffer = EditorFrameBuffer::default();
    let mut input = PendingInput::default();
    let mut redraw_pending = false;
    let mut pacer = FramePacer::new(Instant::now());
    let mut last_title = designer.title();
    window.request_redraw();

    event_loop.run(move |event, _target, control_flow| {
        *control_flow = ControlFlow::Wait;
        #[cfg(target_os = "macos")]
        if matches!(event, Event::NewEvents(winit::event::StartCause::Init)) {
            crate::macos::set_dock_icon(crate::desktop_icon::LOGO_PNG);
        }
        match event {
            Event::WindowEvent { event, .. } => {
                pacer.wake(Instant::now());
                if let WindowEvent::DroppedFile(path) = &event {
                    designer.import_files(std::slice::from_ref(path));
                    redraw_pending = true;
                    return;
                }
                if matches!(event, WindowEvent::CloseRequested) {
                    if designer.confirm_close() {
                        *control_flow = ControlFlow::Exit;
                        return;
                    }
                    redraw_pending = true;
                } else {
                    handle_event(event, &window, &mut input, &mut redraw_pending);
                }
            }
            Event::MainEventsCleared => {
                if designer.poll_task() {
                    redraw_pending = true;
                }
                if redraw_pending && pacer.due(Instant::now()) {
                    redraw_pending = false;
                    window.request_redraw();
                }
            }
            Event::RedrawRequested(_) => {
                let started = Instant::now();
                match redraw(
                    &window,
                    &mut surface,
                    &mut frame_buffer,
                    &mut designer,
                    &mut input,
                    &fonts,
                ) {
                    Ok(wants_redraw) => redraw_pending |= wants_redraw,
                    Err(error) => {
                        eprintln!("Designer render error: {error}");
                        *control_flow = ControlFlow::Exit;
                        return;
                    }
                }
                if let Some(path) = &smoke {
                    if path.extension().is_some_and(|extension| extension == "png")
                        && let Err(error) = capture_png(&window, &mut designer, &fonts, path)
                    {
                        eprintln!("designer smoke capture failed: {error}");
                    }
                    *control_flow = ControlFlow::Exit;
                    return;
                }
                designer.save_panes();
                let title = designer.title();
                if title != last_title {
                    window.set_title(&title);
                    last_title = title;
                }
                pacer.follow_display(&window, designer.config.settings.frame_limit());
                pacer.drawn(started, Instant::now(), redraw_pending);
            }
            _ => {}
        }
        if designer.task.is_some() {
            // Keep the console live while an app or build runs.
            redraw_pending = true;
        }
        if *control_flow != ControlFlow::Exit && redraw_pending {
            *control_flow = ControlFlow::WaitUntil(pacer.next_frame());
        }
    });
}

fn load_fonts(config: &EditorConfig) -> Result<Fonts, String> {
    let configured = config.settings.font_path.trim();
    if configured.is_empty() {
        return ui::load_fonts();
    }
    ui::load_fonts_from_path(Some(Path::new(configured))).or_else(|error| {
        eprintln!("warning: {error}; falling back to bundled editor font");
        ui::load_fonts()
    })
}

/// Render one frame into a PNG for headless checks (`NEOLOVE_EDITOR_SMOKE=out.png`).
fn capture_png(
    window: &Window,
    designer: &mut Designer,
    fonts: &Fonts,
    path: &Path,
) -> Result<(), String> {
    let (_, _, width, height) = editor_surface_dimensions(window);
    let mut pixels = vec![0u32; width as usize * height as usize];
    {
        let painter = Painter::new(&mut pixels, width as usize, height as usize, fonts.clone());
        let mut ui = Ui::new(
            painter,
            PendingInput::default().take_frame(),
            designer.config.theme.clone(),
            None,
            String::new(),
            0,
            None,
            None,
        );
        designer.frame(&mut ui);
    }
    let mut image = image::RgbaImage::new(width, height);
    for (pixel, value) in image.pixels_mut().zip(pixels) {
        *pixel = image::Rgba([(value >> 16) as u8, (value >> 8) as u8, value as u8, 255]);
    }
    image
        .save(path)
        .map_err(|error| format!("could not write {}: {error}", path.display()))
}

fn handle_event(
    event: WindowEvent,
    window: &Window,
    input: &mut PendingInput,
    redraw_pending: &mut bool,
) {
    match event {
        WindowEvent::ModifiersChanged(state) => {
            input.ctrl = state.ctrl() || state.logo();
            input.shift = state.shift();
            input.alt = state.alt();
        }
        WindowEvent::CursorMoved { position, .. } => {
            let scale = window.scale_factor().max(1.0);
            input.mouse_x = (position.x / scale) as f32;
            input.mouse_y = (position.y / scale) as f32;
            *redraw_pending = true;
        }
        WindowEvent::MouseInput { state, button, .. } => {
            let pressed = state == ElementState::Pressed;
            if button == MouseButton::Left {
                input.mouse_down = pressed;
                if pressed {
                    input.mouse_pressed = true;
                    let now = Instant::now();
                    if now.duration_since(input.last_click) < Duration::from_millis(400)
                        && (input.mouse_x - input.last_click_x).abs() < 4.0
                        && (input.mouse_y - input.last_click_y).abs() < 4.0
                    {
                        input.double_click = true;
                    }
                    input.last_click = now;
                    input.last_click_x = input.mouse_x;
                    input.last_click_y = input.mouse_y;
                }
            } else if button == MouseButton::Right && pressed {
                input.right_pressed = true;
            } else if button == MouseButton::Middle {
                input.middle_down = pressed;
                if pressed {
                    input.middle_pressed = true;
                }
            }
            *redraw_pending = true;
        }
        WindowEvent::MouseWheel { delta, .. } => {
            input.turn_wheel(delta, window);
            *redraw_pending = true;
        }
        WindowEvent::TouchpadMagnify { delta, .. } => {
            input.trackpad.magnify(delta);
            *redraw_pending = true;
        }
        WindowEvent::ReceivedCharacter(ch) => {
            if !ch.is_control() && !input.ctrl {
                input.typed.push(ch);
                *redraw_pending = true;
            }
        }
        WindowEvent::KeyboardInput {
            input:
                KeyboardInput {
                    virtual_keycode: Some(key),
                    state: ElementState::Pressed,
                    ..
                },
            ..
        } => {
            match key {
                VirtualKeyCode::Back => input.backspace = true,
                VirtualKeyCode::Delete => input.delete = true,
                VirtualKeyCode::Return | VirtualKeyCode::NumpadEnter => input.enter = true,
                VirtualKeyCode::Escape => input.escape = true,
                VirtualKeyCode::C if input.ctrl => input.copy = true,
                VirtualKeyCode::V if input.ctrl => input.paste = true,
                VirtualKeyCode::X if input.ctrl => input.cut = true,
                VirtualKeyCode::A if input.ctrl => input.select_all = true,
                VirtualKeyCode::S if input.ctrl => input.save = true,
                VirtualKeyCode::D if input.ctrl => input.duplicate = true,
                VirtualKeyCode::Z if input.ctrl && input.shift => input.redo = true,
                VirtualKeyCode::Z if input.ctrl => input.undo = true,
                VirtualKeyCode::Y if input.ctrl => input.redo = true,
                // Ctrl + / - zoom the design surface (as Ctrl + wheel does);
                // Ctrl+0 returns to 100%.
                VirtualKeyCode::Equals | VirtualKeyCode::Plus | VirtualKeyCode::NumpadAdd
                    if input.ctrl =>
                {
                    input.scroll += 1.0
                }
                VirtualKeyCode::Minus | VirtualKeyCode::NumpadSubtract if input.ctrl => {
                    input.scroll -= 1.0
                }
                VirtualKeyCode::Key0 | VirtualKeyCode::Numpad0 if input.ctrl => {
                    input.reset_view = true
                }
                VirtualKeyCode::Left => {
                    input.left = true;
                    input.nudge_x -= 1.0;
                }
                VirtualKeyCode::Right => {
                    input.right = true;
                    input.nudge_x += 1.0;
                }
                VirtualKeyCode::Up => input.nudge_y -= 1.0,
                VirtualKeyCode::Down => input.nudge_y += 1.0,
                VirtualKeyCode::Home => input.home = true,
                VirtualKeyCode::End => input.end = true,
                _ => {}
            }
            *redraw_pending = true;
        }
        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => *redraw_pending = true,
        _ => {}
    }
}

fn redraw(
    window: &Window,
    surface: &mut EditorSurface,
    frame_buffer: &mut EditorFrameBuffer,
    designer: &mut Designer,
    input: &mut PendingInput,
    fonts: &Fonts,
) -> Result<bool, String> {
    let size = window.inner_size();
    if size.width == 0 || size.height == 0 {
        return Ok(false);
    }
    let (physical_width, physical_height, width, height) = editor_surface_dimensions(window);
    let painter = surface.painter(frame_buffer, width, height, fonts.clone())?;
    let frame_input = input.take_frame();
    let mut ctx = Ui::new(
        painter,
        frame_input,
        designer.config.theme.clone(),
        designer.focus.take(),
        std::mem::take(&mut designer.edit_buffer),
        std::mem::take(&mut designer.edit_cursor),
        designer.edit_selection_anchor.take(),
        designer.pointer_capture.take(),
    );
    designer.frame(&mut ctx);
    window.set_cursor_icon(designer.cursor_icon());
    let wants_redraw = ctx.wants_redraw || designer.drag.is_some();
    let (focus, edit_buffer, edit_cursor, edit_selection_anchor, pointer_capture) =
        ctx.into_focus_state();
    designer.focus = focus;
    designer.edit_buffer = edit_buffer;
    designer.edit_cursor = edit_cursor;
    designer.edit_selection_anchor = edit_selection_anchor;
    designer.pointer_capture = pointer_capture;
    present_editor_frame(
        surface,
        frame_buffer,
        width,
        height,
        physical_width,
        physical_height,
        None,
    )?;
    Ok(wants_redraw)
}

#[derive(Clone, Debug)]
enum Drag {
    Move {
        index: usize,
        grab_x: f32,
        grab_y: f32,
    },
    Resize {
        index: usize,
        handle: Handle,
        start: (f32, f32, f32, f32),
        mouse: (f32, f32),
    },
    FormResize {
        start: (f32, f32),
        mouse: (f32, f32),
    },
    Tool(ControlKind),
    /// A project file dragged from the Project bin (project-relative).
    File(String),
}

/// Resize handle position: which edges it moves.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Handle {
    left: bool,
    top: bool,
    right: bool,
    bottom: bool,
}

const HANDLES: [Handle; 8] = [
    Handle { left: true, top: true, right: false, bottom: false },
    Handle { left: false, top: true, right: false, bottom: false },
    Handle { left: false, top: true, right: true, bottom: false },
    Handle { left: false, top: false, right: true, bottom: false },
    Handle { left: false, top: false, right: true, bottom: true },
    Handle { left: false, top: false, right: false, bottom: true },
    Handle { left: true, top: false, right: false, bottom: true },
    Handle { left: true, top: false, right: false, bottom: false },
];

impl Handle {
    fn point(self, rect: Rect) -> (f32, f32) {
        let x = if self.left {
            rect.x
        } else if self.right {
            rect.right()
        } else {
            rect.x + rect.w * 0.5
        };
        let y = if self.top {
            rect.y
        } else if self.bottom {
            rect.bottom()
        } else {
            rect.y + rect.h * 0.5
        };
        (x, y)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BuildTarget {
    Host,
    Windows,
    Linux,
}

impl BuildTarget {
    fn label(self) -> &'static str {
        match self {
            Self::Host => "This OS",
            Self::Windows => "Windows",
            Self::Linux => "Linux",
        }
    }
    fn arg(self) -> Option<&'static str> {
        match self {
            Self::Host => None,
            Self::Windows => Some("--windows"),
            Self::Linux => Some("--linux"),
        }
    }
    fn next(self) -> Self {
        match self {
            Self::Host => Self::Windows,
            Self::Windows => Self::Linux,
            Self::Linux => Self::Host,
        }
    }
}

/// A running app or build whose output fills the console.
struct Task {
    label: &'static str,
    child: Child,
}

pub(super) struct Designer {
    root: PathBuf,
    language: crate::ProjectLanguage,
    /// The form being edited (`main` or a dialog's name).
    form_name: String,
    form: Form,
    saved: Form,
    /// Pictures of Image controls, by project-relative path.
    pictures: std::collections::HashMap<String, Option<image::RgbaImage>>,
    selected: Option<usize>,
    /// The form as it was last laid out, to see what changed since.
    laid_out: Form,
    /// The form before the drag that is changing sizes in it.
    sizing: Option<Form>,
    /// The page that each Tabs control (by name) shows in the designer.
    pages: std::collections::HashMap<String, i32>,
    /// The entry chosen in the menu editor.
    menu_at: Option<(menu_editor::Part, Vec<usize>)>,
    open_sections: std::collections::HashSet<&'static str>,
    /// How far the side panels are scrolled, and how tall their contents are.
    toolbox_scroll: Scroll,
    properties_scroll: Scroll,
    /// What the properties panel showed in the last frame.
    shown_properties: Option<usize>,
    tool: Option<ControlKind>,
    drag: Option<Drag>,
    preview: Platform,
    undo: Vec<Form>,
    redo: Vec<Form>,
    last_checkpoint: Option<String>,
    status: String,
    console: Arc<Mutex<Vec<String>>>,
    task: Option<Task>,
    build_target: BuildTarget,
    pan: (f32, f32),
    /// Design-surface zoom (1 = 100%).
    zoom: f32,
    /// How far each scroll box (by name) is scrolled in the designer.
    scrolled: std::collections::HashMap<String, (f32, f32)>,
    /// Panning with the middle button or by dragging empty space:
    /// (mouse, pan) when the drag started.
    panning: Option<((f32, f32), (f32, f32))>,
    clipboard: Option<Control>,
    config: EditorConfig,
    focus: Option<String>,
    edit_buffer: String,
    edit_cursor: usize,
    edit_selection_anchor: Option<usize>,
    pointer_capture: Option<String>,
    bin: bin::Bin,
    panes: panes::Panes,
}

impl Designer {
    fn open(root: PathBuf, config: EditorConfig) -> Result<Self, String> {
        let language = crate::ProjectLanguage::read(&root)?;
        let path = form::main_form_path(&root);
        let form = if path.exists() {
            Form::load(&path)?
        } else {
            let name = root
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "App".into());
            Form::starter(&name)
        };
        let mut designer = Self {
            root,
            language,
            form_name: form::MAIN.to_string(),
            saved: form.clone(),
            form: form.clone(),
            pictures: std::collections::HashMap::new(),
            selected: None,
            laid_out: form,
            sizing: None,
            pages: std::collections::HashMap::new(),
            menu_at: None,
            open_sections: ["Layout", "Window", "Menu bar"].into(),
            toolbox_scroll: Scroll::default(),
            properties_scroll: Scroll::default(),
            shown_properties: None,
            tool: None,
            drag: None,
            preview: Platform::host(),
            undo: Vec::new(),
            redo: Vec::new(),
            last_checkpoint: None,
            status: "Drag a control from the Toolbox onto the form. Double-click a control to add its event handler.".into(),
            console: Arc::new(Mutex::new(Vec::new())),
            task: None,
            build_target: BuildTarget::Host,
            pan: (0.0, 0.0),
            zoom: 1.0,
            scrolled: std::collections::HashMap::new(),
            panning: None,
            clipboard: None,
            config,
            focus: None,
            edit_buffer: String::new(),
            edit_cursor: 0,
            edit_selection_anchor: None,
            pointer_capture: None,
            bin: bin::Bin::new(),
            panes: panes::Panes::default(),
        };
        designer.show_form(designer.form.clone());
        designer.saved = designer.form.clone();
        Ok(designer)
    }

    fn dirty(&self) -> bool {
        self.form != self.saved
    }

    fn title(&self) -> String {
        let name = self
            .root
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        format!(
            "{}{name} ({}) - NeoLOVE Native Designer",
            if self.dirty() { "* " } else { "" },
            self.form_name
        )
    }

    fn confirm_close(&mut self) -> bool {
        if let Some(task) = &mut self.task {
            let _ = task.child.kill();
        }
        if !self.dirty() {
            return true;
        }
        let answer = rfd::MessageDialog::new()
            .set_title("Unsaved form")
            .set_description(format!("Save changes to {} before closing?", self.form_file()))
            .set_buttons(rfd::MessageButtons::YesNoCancel)
            .show();
        match answer {
            rfd::MessageDialogResult::Yes => self.save(),
            rfd::MessageDialogResult::No => true,
            _ => false,
        }
    }

    fn save(&mut self) -> bool {
        if let Err(error) = self.form.validate() {
            self.status = format!("Not saved: {error}");
            return false;
        }
        match self.form.save(&form::form_path(&self.root, &self.form_name)) {
            Ok(()) => {
                self.saved = self.form.clone();
                self.status = format!("Saved {}", self.form_file());
                true
            }
            Err(error) => {
                self.status = error;
                false
            }
        }
    }

    fn form_file(&self) -> String {
        format!("forms/{}.form.json", self.form_name)
    }

    /// Edit another form, saving this one first.
    fn switch_form(&mut self, name: &str) {
        if name == self.form_name {
            return;
        }
        if self.dirty() && !self.save() {
            return;
        }
        match Form::load(&form::form_path(&self.root, name)) {
            Ok(next) => {
                self.form_name = name.to_string();
                self.show_form(next);
                self.saved = self.form.clone();
                self.selected = None;
                self.menu_at = None;
                self.pages.clear();
                self.scrolled.clear();
                self.undo.clear();
                self.redo.clear();
                self.status = format!("Editing {}", self.form_file());
            }
            Err(error) => self.status = error,
        }
    }

    /// Add a dialog form and start editing it.
    fn new_form(&mut self) {
        let existing = form::form_names(&self.root);
        let name = (1..)
            .map(|index| format!("dialog{index}"))
            .find(|name| !existing.contains(name))
            .expect("unbounded");
        let dialog = Form {
            title: "Dialog".into(),
            width: 360.0,
            height: 220.0,
            resizable: false,
            modal: true,
            unify: self.form.unify,
            ..Form::default()
        };
        if let Err(error) = dialog.save(&form::form_path(&self.root, &name)) {
            self.status = error;
            return;
        }
        self.switch_form(&name);
        self.status = format!("Added {name}; scripts show it with forms.open(\"{name}\")");
    }

    fn rename_form(&mut self, name: &str) {
        if self.form_name == form::MAIN {
            return;
        }
        if !form::is_valid_name(name) || name == form::MAIN {
            self.status = "Form names start with a letter or _ and use letters, digits and _".into();
            return;
        }
        let target = form::form_path(&self.root, name);
        if target.exists() {
            self.status = format!("A form named {name} already exists");
            return;
        }
        if !self.save() {
            return;
        }
        match std::fs::rename(form::form_path(&self.root, &self.form_name), &target) {
            Ok(()) => {
                self.status = format!(
                    "Renamed {} to {name}; update forms.open/forms.on calls in your script",
                    self.form_name
                );
                self.form_name = name.to_string();
            }
            Err(error) => self.status = format!("Could not rename the form: {error}"),
        }
    }

    fn delete_form(&mut self) {
        if self.form_name == form::MAIN {
            return;
        }
        let answer = rfd::MessageDialog::new()
            .set_title("Delete form")
            .set_description(format!("Delete {}? This cannot be undone.", self.form_file()))
            .set_buttons(rfd::MessageButtons::YesNo)
            .show();
        if answer != rfd::MessageDialogResult::Yes {
            return;
        }
        if let Err(error) = std::fs::remove_file(form::form_path(&self.root, &self.form_name)) {
            self.status = format!("Could not delete the form: {error}");
            return;
        }
        let deleted = std::mem::replace(&mut self.form_name, String::new());
        self.saved = self.form.clone();
        self.switch_form(form::MAIN);
        self.status = format!("Deleted {deleted}");
    }

    /// A control's rectangle in form coordinates, as shown: contents of a
    /// scroll box move with its (designer) scroll position.
    fn control_rect(&self, index: usize) -> Rect {
        let (x, y) = self.view_origin(index);
        let control = &self.form.controls[index];
        Rect::new(x, y, control.width, control.height)
    }

    fn view_origin(&self, index: usize) -> (f32, f32) {
        let control = &self.form.controls[index];
        let (ox, oy) = self.origin_for(index);
        (ox + control.x, oy + control.y)
    }

    /// Where (0, 0) of what a control is in is on the form.
    fn origin_for(&self, index: usize) -> (f32, f32) {
        self.content_origin(self.form.parent_of(index), self.form.controls[index].page, 0)
    }

    /// Where a container's contents' (0, 0) is on the form, for one of its
    /// pages; the form itself for `None`.
    fn content_origin(&self, container: Option<usize>, page: i32, depth: usize) -> (f32, f32) {
        let Some(container) = container else {
            return (0.0, 0.0);
        };
        if depth > self.form.controls.len() {
            return (0.0, 0.0);
        }
        let control = &self.form.controls[container];
        let (ox, oy) = self.content_origin(self.form.parent_of(container), control.page, depth + 1);
        let (sx, sy) = self.scroll_of(container);
        let inner = layout::inner(control, page);
        (ox + control.x + inner.x - sx, oy + control.y + inner.y - sy)
    }

    fn scroll_of(&self, index: usize) -> (f32, f32) {
        let control = &self.form.controls[index];
        if control.kind != ControlKind::ScrollBox {
            return (0.0, 0.0);
        }
        self.scrolled.get(&control.name).copied().unwrap_or((0.0, 0.0))
    }

    /// The part of the form a control can show in: the intersection of the
    /// scroll boxes around it. `None` when it is not in one.
    fn visible_area(&self, index: usize) -> Option<Rect> {
        let mut area: Option<Rect> = None;
        let mut current = self.form.parent_of(index);
        let mut guard = 0;
        while let Some(at) = current {
            if self.form.controls[at].kind == ControlKind::ScrollBox {
                let rect = self.control_rect(at);
                area = Some(match area {
                    None => rect,
                    Some(inner) => {
                        let x = inner.x.max(rect.x);
                        let y = inner.y.max(rect.y);
                        Rect::new(
                            x,
                            y,
                            (inner.right().min(rect.right()) - x).max(0.0),
                            (inner.bottom().min(rect.bottom()) - y).max(0.0),
                        )
                    }
                });
            }
            current = self.form.parent_of(at);
            guard += 1;
            if guard > self.form.controls.len() {
                break;
            }
        }
        area
    }

    /// The size of a scroll box's contents (relative to it), plus a margin.
    fn scroll_extent(&self, scroll_box: usize) -> (f32, f32) {
        let (ox, oy) = self.content_origin(Some(scroll_box), 0, 0);
        let (mut width, mut height) = (0.0f32, 0.0f32);
        for member in self.form.subtree(scroll_box).into_iter().skip(1) {
            let rect = self.control_rect(member);
            width = width.max(rect.right() - ox);
            height = height.max(rect.bottom() - oy);
        }
        (width + 8.0, height + 8.0)
    }

    /// Wheel at screen point `mouse` over the form: scroll a scroll box there.
    fn wheel_scrolls_box(&mut self, canvas: Rect, mouse: (f32, f32), scroll: f32, sideways: bool) -> bool {
        let (fx, fy) = self.form_origin(canvas);
        let (x, y) = ((mouse.0 - fx) / self.zoom, (mouse.1 - fy) / self.zoom);
        self.scroll_box_wheel(x, y, scroll * 40.0, sideways)
    }

    /// Wheel over a scroll box in the designer scrolls it (Shift: sideways).
    /// False when there is nothing left to scroll that way.
    fn scroll_box_wheel(&mut self, x: f32, y: f32, delta: f32, sideways: bool) -> bool {
        let target = self
            .form
            .creation_order()
            .into_iter()
            .rev()
            .filter(|&index| {
                self.form.controls[index].kind == ControlKind::ScrollBox && self.shown(index) && self.on_page(index)
            })
            .find(|&index| {
                self.control_rect(index).contains(x, y)
                    && self.visible_area(index).is_none_or(|area| area.contains(x, y))
            });
        let Some(index) = target else {
            return false;
        };
        let (content_w, content_h) = self.scroll_extent(index);
        let control = &self.form.controls[index];
        let (max_x, max_y) = ((content_w - control.width).max(0.0), (content_h - control.height).max(0.0));
        let name = control.name.clone();
        let (sx, sy) = self.scrolled.get(&name).copied().unwrap_or((0.0, 0.0));
        let next = if sideways {
            ((sx - delta).clamp(0.0, max_x), sy)
        } else {
            (sx, (sy - delta).clamp(0.0, max_y))
        };
        if next == (sx, sy) {
            return false;
        }
        self.scrolled.insert(name, next);
        true
    }

    /// Visible unless it or a container it is in is hidden.
    fn shown(&self, index: usize) -> bool {
        let mut current = Some(index);
        let mut guard = 0;
        while let Some(at) = current {
            if !self.form.controls[at].visible {
                return false;
            }
            current = self.form.parent_of(at);
            guard += 1;
            if guard > self.form.controls.len() {
                break;
            }
        }
        true
    }

    /// The outermost hidden control among `index` and its containers.
    fn hidden_root(&self, index: usize) -> Option<usize> {
        let mut result = None;
        let mut current = Some(index);
        let mut guard = 0;
        while let Some(at) = current {
            if !self.form.controls[at].visible {
                result = Some(at);
            }
            current = self.form.parent_of(at);
            guard += 1;
            if guard > self.form.controls.len() {
                break;
            }
        }
        result
    }

    /// Controls as a tree: each container followed by what is inside it.
    fn tree_order(&self) -> Vec<usize> {
        fn visit(form: &Form, index: usize, out: &mut Vec<usize>) {
            if out.contains(&index) {
                return;
            }
            out.push(index);
            let name = &form.controls[index].name;
            for (child, control) in form.controls.iter().enumerate() {
                if &control.parent == name {
                    visit(form, child, out);
                }
            }
        }
        let mut out = Vec::new();
        for index in 0..self.form.controls.len() {
            if self.form.parent_of(index).is_none() {
                visit(&self.form, index, &mut out);
            }
        }
        out
    }

    /// The innermost panel or group box under a form point, skipping `skip`.
    fn container_at(&self, x: f32, y: f32, skip: &[usize]) -> Option<usize> {
        self.form
            .creation_order()
            .into_iter()
            .rev()
            .filter(|&index| !skip.contains(&index) && self.on_page(index))
            .find(|&index| {
                self.form.controls[index].kind.is_container()
                    && self.control_rect(index).contains(x, y)
            })
    }

    /// Put `index` into the container under form point (x, y), keeping its
    /// position on the form.
    fn reparent_at(&mut self, index: usize, x: f32, y: f32) {
        let skip = self.form.subtree(index);
        let target = self.container_at(x, y, &skip);
        let current = self.form.parent_of(index);
        let page = target.map_or(0, |target| self.page_at(target, x, y));
        if target == current && (target.is_none() || page == self.form.controls[index].page) {
            return;
        }
        let (abs_x, abs_y) = self.view_origin(index);
        let (origin_x, origin_y) = self.content_origin(target, page, 0);
        let parent = target.map(|t| self.form.controls[t].name.clone()).unwrap_or_default();
        let control = &mut self.form.controls[index];
        control.x = (abs_x - origin_x).max(0.0);
        control.y = (abs_y - origin_y).max(0.0);
        self.status = if parent.is_empty() {
            format!("{} is now directly on the form", control.name)
        } else {
            format!("{} is now inside {parent}", control.name)
        };
        control.parent = parent;
        control.page = page;
    }

    fn picture(&mut self, path: &str) -> Option<&image::RgbaImage> {
        if path.is_empty() {
            return None;
        }
        let root = self.root.clone();
        self.pictures
            .entry(path.to_string())
            .or_insert_with(|| image::open(root.join(path)).ok().map(|image| image.to_rgba8()))
            .as_ref()
    }

    /// Pick a picture for an Image control, copying it into `assets/` when
    /// it is outside the project.
    fn browse_image(&mut self, index: usize) {
        let Some(chosen) = rfd::FileDialog::new()
            .add_filter("Images", &["png", "jpg", "jpeg", "gif", "bmp", "webp", "ico", "tga"])
            .set_directory(&self.root)
            .pick_file()
        else {
            return;
        };
        let relative = match chosen.strip_prefix(&self.root) {
            Ok(relative) => relative.to_path_buf(),
            Err(_) => {
                let name = chosen.file_name().map(PathBuf::from).unwrap_or_else(|| "image.png".into());
                let target = self.root.join("assets").join(&name);
                if let Err(error) = std::fs::create_dir_all(self.root.join("assets"))
                    .and_then(|_| std::fs::copy(&chosen, &target).map(|_| ()))
                {
                    self.status = format!("Could not copy the image into assets/: {error}");
                    return;
                }
                Path::new("assets").join(name)
            }
        };
        let text = relative.to_string_lossy().replace('\\', "/");
        self.checkpoint("");
        self.pictures.remove(&text);
        self.form.controls[index].image = text.clone();
        self.status = format!("Image set to {text}");
    }

    /// Record an undo step. Edits sharing a `key` (typing in one field)
    /// collapse into one step; an empty key always records.
    fn checkpoint(&mut self, key: &str) {
        if key.is_empty() || self.last_checkpoint.as_deref() != Some(key) {
            self.undo.push(self.form.clone());
            if self.undo.len() > 200 {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
        self.last_checkpoint = Some(key.to_string());
    }

    fn undo(&mut self) {
        if let Some(previous) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.form, previous));
            self.laid_out = self.form.clone();
            self.fix_selection();
            self.status = "Undo".into();
        }
        self.last_checkpoint = None;
    }

    fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.form, next));
            self.laid_out = self.form.clone();
            self.fix_selection();
            self.status = "Redo".into();
        }
        self.last_checkpoint = None;
    }

    fn fix_selection(&mut self) {
        if self.selected.is_some_and(|index| index >= self.form.controls.len()) {
            self.selected = None;
        }
    }

    fn place(&mut self, kind: ControlKind, x: f32, y: f32) {
        self.checkpoint("");
        let name = self.form.next_name(kind);
        let (width, height) = kind.default_size();
        let x = snap(x.clamp(0.0, (self.form.width - width).max(0.0)));
        let y = snap(y.clamp(0.0, (self.form.height - height).max(0.0)));
        self.form.controls.push(Control::new(kind, name.clone(), x, y));
        let index = self.form.controls.len() - 1;
        // Dropped on a panel or group box: it goes inside.
        self.reparent_at(index, x + 1.0, y + 1.0);
        self.selected = Some(index);
        self.status = match self.form.parent_of(index) {
            Some(parent) => format!("Added {name} inside {}", self.form.controls[parent].name),
            None => format!("Added {name}"),
        };
    }

    fn delete_selected(&mut self) {
        if let Some(index) = self.selected.take() {
            self.checkpoint("");
            let mut doomed = self.form.subtree(index);
            let name = self.form.controls[index].name.clone();
            let inside = doomed.len() - 1;
            doomed.sort_unstable();
            for member in doomed.into_iter().rev() {
                self.form.controls.remove(member);
            }
            self.status = if inside > 0 {
                format!("Deleted {name} and the {inside} controls inside it")
            } else {
                format!("Deleted {name}")
            };
        }
    }

    fn duplicate(&mut self, source: Control) {
        self.checkpoint("");
        let mut copy = source;
        copy.name = self.form.next_name(copy.kind);
        copy.x = snap(copy.x + 16.0);
        copy.y = snap(copy.y + 16.0);
        self.status = format!("Added {}", copy.name);
        self.form.controls.push(copy);
        self.selected = Some(self.form.controls.len() - 1);
    }

    fn add_handler(&mut self, index: usize, event: Option<&str>) {
        let control = &self.form.controls[index];
        let Some(event) = event.or(control.kind.default_event()) else {
            self.status = format!("{} has no events", control.kind.label());
            return;
        };
        let event = event.to_string();
        let pointer = control.kind.passes_position(&event);
        let name = control.name.clone();
        if !self.saved.controls.iter().any(|saved| saved.name == name) && !self.save() {
            return;
        }
        self.insert_handler(&self.script_name(&name), &event, pointer);
    }

    /// Dialogs' controls and menu entries are "form.name" in scripts.
    fn script_name(&self, name: &str) -> String {
        if self.form_name == form::MAIN { name.to_string() } else { format!("{}.{name}", self.form_name) }
    }

    /// The handler that runs when the user closes this (dialog) form.
    fn add_close_handler(&mut self) {
        if self.dirty() && !self.save() {
            return;
        }
        let target = self.form_name.clone();
        self.insert_handler(&target, "close", false);
    }

    fn insert_handler(&mut self, name: &str, event: &str, pointer: bool) {
        match templates::insert_handler(&self.root, self.language, name, event, pointer) {
            Ok(templates::Inserted::Added) => {
                self.status = format!(
                    "Added a {event} handler for {name} to {}",
                    self.language.entry()
                );
                self.open_script();
            }
            Ok(templates::Inserted::Exists) => {
                self.status = format!(
                    "{} already handles {name} {event}",
                    self.language.entry()
                );
                self.open_script();
            }
            Err(error) => self.status = error,
        }
    }

    fn open_script(&mut self) {
        self.open_path(&self.root.join(self.language.entry()));
    }

    /// Open a file in its default app, or a folder in the file manager.
    fn open_path(&mut self, path: &Path) {
        #[cfg(target_os = "macos")]
        let command = Command::new("open").arg(path).spawn();
        #[cfg(target_os = "windows")]
        let command = Command::new("explorer").arg(path).spawn();
        #[cfg(all(unix, not(target_os = "macos")))]
        let command = Command::new("xdg-open").arg(path).spawn();
        if let Err(error) = command {
            self.status = format!("Could not open {}: {error}", path.display());
        }
    }

    fn start_task(&mut self, label: &'static str, args: &[&str]) {
        if self.task.is_some() {
            self.status = "Stop the running task first".into();
            return;
        }
        if !self.save() {
            return;
        }
        let exe = match super::own_executable() {
            Ok(exe) => exe,
            Err(error) => {
                self.status = format!("Could not find the NeoLOVE executable: {error}");
                return;
            }
        };
        let mut command = Command::new(exe);
        command
            .args(args)
            .arg(&self.root)
            .current_dir(&self.root)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        match command.spawn() {
            Ok(mut child) => {
                let console = self.console.clone();
                {
                    let mut lines = console.lock().unwrap_or_else(|poison| poison.into_inner());
                    lines.clear();
                    lines.push(format!("> neolove {} {}", args.join(" "), self.root.display()));
                }
                for stream in [
                    child.stdout.take().map(|out| Box::new(out) as Box<dyn std::io::Read + Send>),
                    child.stderr.take().map(|err| Box::new(err) as Box<dyn std::io::Read + Send>),
                ]
                .into_iter()
                .flatten()
                {
                    let console = console.clone();
                    std::thread::spawn(move || {
                        for line in BufReader::new(stream).lines().map_while(Result::ok) {
                            let line = strip_ansi(&line);
                            let mut lines =
                                console.lock().unwrap_or_else(|poison| poison.into_inner());
                            lines.push(line);
                            if lines.len() > 2000 {
                                lines.drain(..500);
                            }
                        }
                    });
                }
                self.status = format!("{label}...");
                self.task = Some(Task { label, child });
            }
            Err(error) => self.status = format!("Could not start: {error}"),
        }
    }

    /// Returns true when the task state changed.
    fn poll_task(&mut self) -> bool {
        let Some(task) = &mut self.task else {
            return false;
        };
        match task.child.try_wait() {
            Ok(Some(status)) => {
                self.status = if status.success() {
                    format!("{} finished", task.label)
                } else {
                    format!("{} failed ({status}); see the console", task.label)
                };
                self.task = None;
                true
            }
            Ok(None) => false,
            Err(error) => {
                self.status = format!("{} could not be checked: {error}", task.label);
                self.task = None;
                true
            }
        }
    }

    fn stop_task(&mut self) {
        if let Some(mut task) = self.task.take() {
            let _ = task.child.kill();
            let _ = task.child.wait();
            self.status = format!("{} stopped", task.label);
        }
    }

    pub(super) fn frame(&mut self, ui: &mut Ui) {
        let w = ui.painter.width();
        let h = ui.painter.height();
        ui.painter.clear(ui.theme.viewport_bg);
        if ui.input.mouse_pressed {
            self.last_checkpoint = None;
        }
        self.shortcuts(ui);

        let console_lines = self
            .console
            .lock()
            .map(|lines| lines.len())
            .unwrap_or(0);
        let console_h = if console_lines > 0 { CONSOLE_H } else { 0.0 };
        let body_y = TOOLBAR_H;
        let body_h = (h - TOOLBAR_H - STATUS_H - console_h).max(40.0);
        let body = Rect::new(0.0, body_y, w, body_h);
        self.drag_panes(ui, body);
        // The Project bin sits under the form, between the side panels.
        let at = self.arrange(body);

        // The canvas first, so the panels draw over a form panned beneath them.
        self.draw_canvas(ui, at.canvas);
        self.draw_toolbox(ui, at.toolbox);
        self.draw_properties(ui, at.properties);
        self.keep_layout();
        self.draw_bin(ui, at.bin);
        self.draw_pane_line(ui, body);
        if console_h > 0.0 {
            self.draw_console(ui, Rect::new(0.0, body_y + body_h, w, console_h));
        }
        self.draw_toolbar(ui, Rect::new(0.0, 0.0, w, TOOLBAR_H));
        self.draw_status(ui, Rect::new(0.0, h - STATUS_H, w, STATUS_H));

        // Finish a toolbox drag: dropping outside the form keeps the tool armed.
        if let Some(Drag::Tool(kind)) = self.drag {
            if ui.input.mouse_down {
                let ghost = Rect::new(
                    ui.input.mouse_x - 8.0,
                    ui.input.mouse_y - 8.0,
                    kind.default_size().0,
                    kind.default_size().1,
                );
                ui.painter.fill_round_rect(ghost, 3.0, [0, 122, 204, 60]);
                ui.painter.stroke_round_rect(ghost, 3.0, ui.theme.accent);
                ui.wants_redraw = true;
            } else {
                self.drag = None;
            }
        }
        // A file dragged from the bin: its name follows the mouse.
        if let Some(Drag::File(path)) = &self.drag {
            if ui.input.mouse_down {
                let name = path.rsplit('/').next().unwrap_or(path).to_string();
                let width = ui.painter.text_width(&name, 12.0) + 34.0;
                let ghost = Rect::new(ui.input.mouse_x + 10.0, ui.input.mouse_y + 6.0, width, 24.0);
                ui.painter.fill_round_rect(ghost, 4.0, ui.theme.panel_alt);
                ui.painter.stroke_round_rect(ghost, 4.0, ui.theme.accent);
                let glyph = if bin::is_image(path) { icon::IMAGE } else { icon::INSERT_DRIVE_FILE };
                ui.painter.icon_centered(ghost.x + 13.0, ghost.y + 12.0, glyph, 14.0, ui.theme.text);
                ui.painter.text(ghost.x + 26.0, ghost.y + 5.0, &name, 12.0, ui.theme.text);
                ui.wants_redraw = true;
            } else {
                // Let go somewhere that does not take files.
                self.drag = None;
            }
        }
        ui.draw_tooltip();
    }

    fn shortcuts(&mut self, ui: &mut Ui) {
        let typing = ui.has_focus();
        if ui.input.save {
            self.save();
        }
        if ui.input.undo && !typing {
            self.undo();
        }
        if ui.input.redo && !typing {
            self.redo();
        }
        if typing {
            return;
        }
        if self.bin.focused {
            // Delete/F2/Backspace belong to the Project bin.
            return;
        }
        if ui.input.escape {
            self.tool = None;
            self.selected = None;
        }
        if ui.input.delete_key() {
            self.delete_selected();
        }
        if ui.input.duplicate
            && let Some(index) = self.selected
        {
            self.duplicate(self.form.controls[index].clone());
        }
        if ui.input.copy
            && let Some(index) = self.selected
        {
            self.clipboard = Some(self.form.controls[index].clone());
            self.status = format!("Copied {}", self.form.controls[index].name);
        }
        if ui.input.paste
            && let Some(control) = self.clipboard.clone()
        {
            self.duplicate(control);
        }
        if let Some(index) = self.selected
            && (ui.input.nudge_x != 0.0 || ui.input.nudge_y != 0.0)
        {
            self.checkpoint("nudge");
            let step = if ui.input.shift { GRID * 2.0 } else { 1.0 };
            let control = &mut self.form.controls[index];
            control.x = (control.x + ui.input.nudge_x * step).max(0.0);
            control.y = (control.y + ui.input.nudge_y * step).max(0.0);
        }
    }

    fn draw_toolbar(&mut self, ui: &mut Ui, area: Rect) {
        ui.painter.fill_rect(area, ui.theme.toolbar);
        ui.painter.fill_rect(
            Rect::new(area.x, area.bottom() - 1.0, area.w, 1.0),
            ui.theme.border,
        );
        let y = area.y + 9.0;
        let mut x = 10.0;
        if ui.icon_button(Rect::new(x, y, 84.0, 30.0), icon::SAVE, "Save") {
            self.save();
        }
        x += 90.0;
        if self.task.as_ref().is_some_and(|task| task.label == "Run") {
            if ui.icon_button(Rect::new(x, y, 84.0, 30.0), icon::STOP, "Stop") {
                self.stop_task();
            }
        } else if ui.icon_button(Rect::new(x, y, 84.0, 30.0), icon::PLAY, "Run") {
            self.start_task("Run", &["run"]);
        }
        x += 90.0;
        if ui.icon_button(Rect::new(x, y, 84.0, 30.0), icon::BOLT, "Build") {
            let mut args = vec!["build"];
            args.extend(self.build_target.arg());
            self.start_task("Build", &args);
        }
        x += 88.0;
        let target = Rect::new(x, y, 92.0, 30.0);
        if ui.dropdown_button(target, self.build_target.label()) {
            self.build_target = self.build_target.next();
        }
        ui.tooltip(target, "Desktop build target. Native apps build for desktop only.");
        x += 100.0;
        if ui.icon_button(Rect::new(x, y, 92.0, 30.0), icon::CODE, "Script") {
            self.open_script();
        }
        x += 110.0;

        ui.painter
            .text(x, y + 7.0, "Preview", 13.0, ui.theme.text_dim);
        x += ui.painter.text_width("Preview", 13.0) + 8.0;
        for platform in Platform::ALL {
            let width = ui.painter.text_width(platform.label(), 13.0) + 22.0;
            let active = self.preview == platform;
            let rect = Rect::new(x, y, width, 30.0);
            if ui.button_colored(
                rect,
                platform.label(),
                if active { ui.theme.accent } else { ui.theme.panel_alt },
                ui.theme.text,
            ) {
                self.preview = platform;
            }
            x += width + 2.0;
        }
        x += 12.0;
        let unify = self.form.unify;
        let label = if unify.enabled {
            format!("Unified: {}", unify.base.label())
        } else {
            "Unify UI".to_string()
        };
        let width = ui.painter.text_width(&label, 13.0) + 24.0;
        let rect = Rect::new(x, y, width, 30.0);
        if ui.button_colored(
            rect,
            &label,
            if unify.enabled { ui.theme.accent } else { ui.theme.panel_alt },
            ui.theme.text,
        ) {
            self.checkpoint("");
            if unify.enabled {
                self.form.unify.enabled = false;
                self.status = "Unify UI off: each OS uses its own look".into();
            } else {
                self.form.unify.enabled = true;
                self.form.unify.base = Platform::host();
                self.status = format!(
                    "Unify UI on: every OS now uses the {} look (palette, font and style)",
                    Platform::host().label()
                );
            }
        }
        ui.tooltip(
            rect,
            "Make the app look the same on every OS, based on the current system's look",
        );
    }

    fn draw_status(&mut self, ui: &mut Ui, area: Rect) {
        ui.painter.fill_rect(area, ui.theme.toolbar);
        let language = self.language.label();
        let info = format!(
            "{} | {} controls | {}",
            language,
            self.form.controls.len(),
            self.form_file()
        );
        let info_w = ui.painter.text_width(&info, 12.0);
        ui.painter.text_clipped(
            area.x + 10.0,
            area.y + 6.0,
            &self.status,
            12.0,
            ui.theme.text,
            area.w - info_w - 40.0,
        );
        ui.painter.text(
            area.right() - info_w - 12.0,
            area.y + 6.0,
            &info,
            12.0,
            ui.theme.text_dim,
        );
    }

    fn draw_console(&mut self, ui: &mut Ui, area: Rect) {
        ui.painter.fill_rect(area, ui.theme.panel);
        ui.painter
            .fill_rect(Rect::new(area.x, area.y, area.w, 1.0), ui.theme.border);
        ui.painter.text(
            area.x + 10.0,
            area.y + 6.0,
            "Output",
            12.0,
            ui.theme.text_dim,
        );
        if self.task.is_none()
            && ui.button(Rect::new(area.right() - 70.0, area.y + 4.0, 60.0, 20.0), "Clear")
        {
            if let Ok(mut lines) = self.console.lock() {
                lines.clear();
            }
            return;
        }
        let lines = self
            .console
            .lock()
            .map(|lines| lines.clone())
            .unwrap_or_default();
        let line_h = 16.0;
        let visible = ((area.h - 30.0) / line_h).max(1.0) as usize;
        let start = lines.len().saturating_sub(visible);
        let clip = ui.painter.push_clip(area);
        for (row, line) in lines[start..].iter().enumerate() {
            let color = if line.contains("Error") || line.contains("error") {
                ui.theme.danger
            } else {
                ui.theme.text
            };
            ui.painter.text_clipped(
                area.x + 10.0,
                area.y + 26.0 + row as f32 * line_h,
                line,
                12.0,
                color,
                area.w - 20.0,
            );
        }
        ui.painter.set_clip_raw(clip);
    }

    fn draw_toolbox(&mut self, ui: &mut Ui, area: Rect) {
        ui.painter.fill_rect(area, ui.theme.panel);
        ui.painter.fill_rect(
            Rect::new(area.right() - 1.0, area.y, 1.0, area.h),
            ui.theme.border,
        );
        ui.painter
            .fill_rect(Rect::new(area.x, area.y, area.w, 28.0), ui.theme.header);
        ui.painter
            .text(area.x + 10.0, area.y + 6.0, "Toolbox", 13.0, ui.theme.text);
        const ROW: f32 = 22.0;
        let view = Rect::new(area.x, area.y + 28.0, area.w - 1.0, (area.h - 28.0).max(0.0));
        self.toolbox_scroll.turn(ui, view);
        let clip = ui.painter.push_clip(view);
        ui.set_input_clip(view);
        let top = view.y - self.toolbox_scroll.at;
        let mut y = top + 2.0;
        let pointer = Rect::new(area.x, y, area.w - 1.0, ROW);
        if ui.list_row(pointer, "Pointer", self.tool.is_none(), 18.0) {
            self.tool = None;
        }
        ui.painter.icon_centered(
            area.x + 14.0,
            y + ROW * 0.5,
            icon::OPEN_WITH,
            14.0,
            ui.theme.text_dim,
        );
        y += ROW;
        for kind in ControlKind::ALL {
            let row = Rect::new(area.x, y, area.w - 1.0, ROW);
            if ui.list_row(row, kind.label(), self.tool == Some(kind), 18.0) {
                self.tool = Some(kind);
                self.drag = Some(Drag::Tool(kind));
                self.status = format!(
                    "Click on the form (or drop there) to place a {}",
                    kind.label()
                );
            }
            ui.painter.icon_centered(
                area.x + 14.0,
                y + ROW * 0.5,
                tool_icon(kind),
                14.0,
                ui.theme.text_dim,
            );
            y += ROW;
        }

        // Forms: the main window and dialogs.
        y += 6.0;
        ui.painter
            .fill_rect(Rect::new(area.x, y, area.w, 26.0), ui.theme.header);
        ui.painter
            .text(area.x + 10.0, y + 5.0, "Forms", 13.0, ui.theme.text);
        let add = Rect::new(area.right() - 28.0, y + 3.0, 22.0, 20.0);
        if ui.icon_button(add, icon::ADD, "") {
            self.new_form();
        }
        ui.tooltip(add, "Add a dialog form (opened from scripts with forms.open)");
        y += 28.0;
        for name in form::form_names(&self.root) {
            let row = Rect::new(area.x, y, area.w - 1.0, 20.0);
            let label = if name == form::MAIN { "main (app window)".to_string() } else { name.clone() };
            if ui.list_row(row, &label, self.form_name == name, 16.0) {
                self.switch_form(&name);
            }
            y += 20.0;
        }

        y += 6.0;
        ui.painter
            .fill_rect(Rect::new(area.x, y, area.w, 28.0), ui.theme.header);
        ui.painter
            .text(area.x + 10.0, y + 6.0, "Controls", 13.0, ui.theme.text);
        y += 30.0;
        let form_row = Rect::new(area.x, y, area.w - 1.0, 22.0);
        if ui.list_row(form_row, &format!("{} (form)", self.form.title), self.selected.is_none(), 4.0) {
            self.selected = None;
        }
        y += 22.0;
        for index in self.tree_order() {
            let row = Rect::new(area.x, y, area.w - 1.0, 22.0);
            // Indent controls by how many containers they are in.
            let depth = self.form.depth(index).unwrap_or(0) as f32;
            let label = self.form.controls[index].name.clone();
            if ui.list_row(row, &label, self.selected == Some(index), 16.0 + depth * 12.0) {
                self.selected = Some(index);
                self.reveal(index);
                self.tool = None;
            }
            y += 22.0;
        }
        self.toolbox_scroll.end(ui, view, y - top + 8.0);
        ui.reset_input_clip();
        ui.painter.set_clip_raw(clip);
    }

    /// Screen position of the form's client area (below the preview title
    /// bar) without panning, at zoom `zoom`.
    fn form_base(&self, canvas: Rect, zoom: f32) -> (f32, f32) {
        let title_h = self.frame_heights().0;
        let x = canvas.x + ((canvas.w - self.form.width * zoom) * 0.5).max(32.0);
        let y = canvas.y + 32.0 + title_h * zoom;
        (x, y)
    }

    fn form_origin(&self, canvas: Rect) -> (f32, f32) {
        let (x, y) = self.form_base(canvas, self.zoom);
        (x - self.pan.0, y - self.pan.1)
    }

    /// Zoom to `zoom`, keeping the form point under screen point `at` still.
    fn zoom_to(&mut self, canvas: Rect, zoom: f32, at: (f32, f32)) {
        let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        let (fx, fy) = self.form_origin(canvas);
        let point = ((at.0 - fx) / self.zoom, (at.1 - fy) / self.zoom);
        let (bx, by) = self.form_base(canvas, zoom);
        self.pan = (bx - (at.0 - point.0 * zoom), by - (at.1 - point.1 * zoom));
        self.zoom = zoom;
        self.status = format!("Zoom {:.0}%", zoom * 100.0);
    }

    /// The zoom that shows the whole window, centred.
    fn zoom_to_fit(&mut self, canvas: Rect) {
        let (title_h, below) = self.frame_heights();
        let height = title_h + self.form.height + below;
        let zoom = ((canvas.w - 64.0) / self.form.width)
            .min((canvas.h - 80.0) / height)
            .clamp(MIN_ZOOM, MAX_ZOOM);
        self.zoom = zoom;
        let (_, by) = self.form_base(canvas, zoom);
        let used = height * zoom;
        self.pan = (0.0, by - title_h * zoom - (canvas.y + ((canvas.h - used) * 0.5).max(8.0)));
        self.status = format!("Zoom {:.0}% (fit)", zoom * 100.0);
    }

    fn reset_zoom(&mut self) {
        self.zoom = 1.0;
        self.pan = (0.0, 0.0);
        self.status = "Zoom 100%".into();
    }

    /// Wheel, keys and dragging empty space or with the middle button.
    fn navigate(&mut self, ui: &mut Ui, canvas: Rect, over_canvas: bool) {
        let mouse = (ui.input.mouse_x, ui.input.mouse_y);
        if ui.input.reset_view && !ui.has_focus() {
            self.reset_zoom();
        }
        let gesture = ui.input.view_gesture(true);
        if gesture.pinch != 0.0 && over_canvas {
            self.zoom_to(canvas, self.zoom * gesture.pinch.exp(), mouse);
        }
        if over_canvas {
            for (points, sideways) in [(gesture.pan[0], true), (gesture.pan[1], false)] {
                if points == 0.0 || self.wheel_scrolls_box(canvas, mouse, points / 40.0, sideways) {
                    continue;
                }
                if sideways {
                    self.pan.0 -= points;
                } else {
                    self.pan.1 -= points;
                }
            }
        }
        let zooms = ui.input.ctrl || ui.input.trackpad_zooms && ui.input.trackpad != [0.0; 2];
        if gesture.steps != 0.0 && (over_canvas || zooms) {
            if zooms {
                // Zoom around the mouse (or the canvas centre for Ctrl +/-).
                let at = if over_canvas {
                    mouse
                } else {
                    (canvas.x + canvas.w * 0.5, canvas.y + canvas.h * 0.5)
                };
                let factor = 1.15f32.powf(gesture.steps);
                self.zoom_to(canvas, self.zoom * factor, at);
            } else if over_canvas && self.wheel_scrolls_box(canvas, mouse, gesture.steps, ui.input.shift) {
                // A scroll box under the mouse took the wheel.
            } else {
                let delta = gesture.steps * 40.0;
                if ui.input.shift {
                    self.pan.0 -= delta;
                } else {
                    self.pan.1 -= delta;
                }
            }
        }
        if ui.input.middle_pressed && over_canvas {
            self.panning = Some((mouse, self.pan));
        }
        if let Some((start, pan)) = self.panning {
            if ui.input.middle_down || ui.input.mouse_down {
                self.pan = (pan.0 - (mouse.0 - start.0), pan.1 - (mouse.1 - start.1));
            } else {
                self.panning = None;
            }
        }
        // Keep at least part of the form on screen.
        let (bx, by) = self.form_base(canvas, self.zoom);
        let (w, h) = (self.form.width * self.zoom, self.form.height * self.zoom);
        self.pan.0 = self.pan.0.clamp(bx - canvas.right() + 40.0, bx + w - canvas.x - 40.0);
        self.pan.1 = self.pan.1.clamp(by - canvas.bottom() + 40.0, by + h - canvas.y - 40.0);
    }

    /// Zoom buttons in the canvas's bottom-right corner. True when the mouse
    /// is over them.
    fn zoom_bar(&mut self, ui: &mut Ui, canvas: Rect) -> bool {
        let bar = Rect::new(canvas.right() - 196.0, canvas.bottom() - 36.0, 184.0, 26.0);
        ui.painter.fill_round_rect(bar, 6.0, ui.theme.panel);
        ui.painter.stroke_round_rect(bar, 6.0, ui.theme.border);
        let out = Rect::new(bar.x + 2.0, bar.y + 2.0, 26.0, 22.0);
        if ui.button(out, "-") {
            let center = (canvas.x + canvas.w * 0.5, canvas.y + canvas.h * 0.5);
            self.zoom_to(canvas, self.zoom / 1.25, center);
        }
        ui.tooltip(out, "Zoom out (Ctrl+-, Ctrl+wheel)");
        let label = Rect::new(out.right() + 2.0, bar.y + 2.0, 56.0, 22.0);
        if ui.button(label, &format!("{:.0}%", self.zoom * 100.0)) {
            self.reset_zoom();
        }
        ui.tooltip(label, "Back to 100% (Ctrl+0)");
        let zoom_in = Rect::new(label.right() + 2.0, bar.y + 2.0, 26.0, 22.0);
        if ui.button(zoom_in, "+") {
            let center = (canvas.x + canvas.w * 0.5, canvas.y + canvas.h * 0.5);
            self.zoom_to(canvas, self.zoom * 1.25, center);
        }
        ui.tooltip(zoom_in, "Zoom in (Ctrl+=, Ctrl+wheel)");
        let fit = Rect::new(zoom_in.right() + 2.0, bar.y + 2.0, bar.right() - zoom_in.right() - 4.0, 22.0);
        if ui.button(fit, "Fit") {
            self.zoom_to_fit(canvas);
        }
        ui.tooltip(fit, "Show the whole window. Drag empty space or use the middle button to move the view.");
        ui.hovered(bar)
    }

    /// Draw the window frame, client area and controls with the client's
    /// top-left at (fx, fy), at 100%.
    fn paint_form(&mut self, p: &mut Zp, fx: f32, fy: f32, look: Look, look_platform: Platform) {
        let client = Rect::new(fx, fy, self.form.width, self.form.height);
        let (above, below) = controls::bars(&self.form);
        let contents = Rect::new(client.x, client.y - above, client.w, client.h + above + below);
        draw_window_chrome(p, self.preview, &look, contents, &self.form.title, false);
        p.fill_rect(client, look.window);
        controls::draw_bars(p, &self.form, client, &look);

        // Grid dots, like the WinForms design surface.
        let dot = [0, 0, 0, 28];
        let mut gy = client.y + 8.0;
        while gy < client.bottom() {
            let mut gx = client.x + 8.0;
            while gx < client.right() {
                p.fill_rect(Rect::new(gx, gy, 1.0, 1.0), dot);
                gx += 8.0;
            }
            gy += 8.0;
        }

        let form_clip = p.push_clip(client);
        // A hidden panel (a "page") is drawn in full while it, or anything in
        // it, is selected; otherwise only its outline shows.
        let peek = self.selected.and_then(|selected| self.hidden_root(selected));
        let mut hidden_outlines = Vec::new();
        for index in self.form.creation_order() {
            if !self.on_page(index) {
                continue;
            }
            let shown = self.shown(index);
            let hidden_root = self.hidden_root(index);
            let peeking = hidden_root.is_some() && hidden_root == peek;
            if !shown && !peeking && hidden_root != Some(index) {
                continue;
            }
            let area = self.control_rect(index);
            let rect = Rect::new(fx + area.x, fy + area.y, area.w, area.h);
            if peeking && hidden_root == Some(index) {
                // Cover what is behind the page so it reads like the app.
                p.fill_rect(rect, look.window);
            }
            let picture = if self.form.controls[index].kind == ControlKind::Image {
                let path = self.form.controls[index].image.clone();
                self.picture(&path).cloned()
            } else {
                None
            };
            let mut control = self.form.controls[index].clone();
            if control.kind == ControlKind::Tabs {
                control.selected = self.page_of(index);
            }
            if shown || peeking {
                // Scroll box contents only show inside the box.
                let clip = self
                    .visible_area(index)
                    .map(|area| p.push_clip(Rect::new(fx + area.x, fy + area.y, area.w, area.h)));
                draw_control(p, &control, rect, &look, look_platform, picture.as_ref());
                if let Some(clip) = clip {
                    p.set_clip_raw(clip);
                }
            } else {
                hidden_outlines.push((index, rect));
            }
        }
        // Hidden controls: dashed outlines on top, so their names stay readable.
        for (index, rect) in hidden_outlines {
            let mut hidden = self.form.controls[index].clone();
            hidden.visible = false;
            draw_control(p, &hidden, rect, &look, look_platform, None);
        }
        // Frameless panels and scroll boxes get a faint designer-only outline;
        // scroll boxes show a scroll bar when their contents overflow.
        for index in 0..self.form.controls.len() {
            let control = &self.form.controls[index];
            if !matches!(control.kind, ControlKind::Panel | ControlKind::ScrollBox)
                || !self.shown(index)
                || !self.on_page(index)
            {
                continue;
            }
            let area = self.control_rect(index);
            let rect = Rect::new(fx + area.x, fy + area.y, area.w, area.h);
            let clip = self
                .visible_area(index)
                .map(|area| p.push_clip(Rect::new(fx + area.x, fy + area.y, area.w, area.h)));
            if !control.border {
                p.stroke_rect(rect, [128, 128, 128, 90]);
            }
            if control.kind == ControlKind::ScrollBox {
                let (content_w, content_h) = self.scroll_extent(index);
                let (sx, sy) = self.scroll_of(index);
                let bar = [128, 128, 128, 150];
                if content_h > area.h {
                    let thumb_h = (area.h * area.h / content_h).max(16.0);
                    let top = sy / (content_h - area.h) * (area.h - thumb_h);
                    p.fill_round_rect(Rect::new(rect.right() - 7.0, rect.y + top, 5.0, thumb_h), 2.5, bar);
                }
                if content_w > area.w {
                    let thumb_w = (area.w * area.w / content_w).max(16.0);
                    let left = sx / (content_w - area.w) * (area.w - thumb_w);
                    p.fill_round_rect(Rect::new(rect.x + left, rect.bottom() - 7.0, thumb_w, 5.0), 2.5, bar);
                }
            }
            if let Some(clip) = clip {
                p.set_clip_raw(clip);
            }
        }
        p.set_clip_raw(form_clip);
    }

    fn draw_canvas(&mut self, ui: &mut Ui, canvas: Rect) {
        let clip = ui.painter.push_clip(canvas);
        ui.set_input_clip(canvas);
        let over_canvas = ui.hovered(canvas);
        self.navigate(ui, canvas, over_canvas);
        let zoom = self.zoom;

        let look_platform = if self.form.unify.enabled {
            self.form.unify.base
        } else {
            self.preview
        };
        let look = Look::of(look_platform);
        let (sx, sy) = self.form_origin(canvas);
        let (title_h, below) = self.frame_heights();
        // Controls are drawn in form space; the wrapper scales coordinates,
        // sizes and fonts so every zoom level is drawn sharp, directly.
        let (sx, sy) = (sx.round(), sy.round());
        let mut zp = Zp { p: &mut ui.painter, z: zoom, ax: sx, ay: sy };
        self.paint_form(&mut zp, sx, sy, look, look_platform);
        // From here on: screen coordinates.
        let (fx, fy) = (sx, sy);
        let client = Rect::new(fx, fy, self.form.width * zoom, self.form.height * zoom);
        let badge = format!(
            "Approximate {} look: the app shows the OS's real controls",
            self.preview.label()
        );
        ui.painter.text_clipped(
            client.x,
            client.bottom() + below * zoom + 8.0,
            &badge,
            11.0,
            ui.theme.text_dim,
            (client.w - 90.0).max(60.0),
        );

        // Selection adorners.
        if let Some(index) = self.selected.filter(|&index| self.on_page(index)) {
            let area = self.control_rect(index);
            let rect = Rect::new(fx + area.x * zoom, fy + area.y * zoom, area.w * zoom, area.h * zoom);
            ui.painter.stroke_rect(
                Rect::new(rect.x - 1.0, rect.y - 1.0, rect.w + 2.0, rect.h + 2.0),
                ui.theme.accent,
            );
            for handle in HANDLES {
                let (hx, hy) = handle.point(rect);
                let box_rect = Rect::new(hx - HANDLE * 0.5, hy - HANDLE * 0.5, HANDLE, HANDLE);
                ui.painter.fill_rect(box_rect, [255, 255, 255, 255]);
                ui.painter.stroke_rect(box_rect, ui.theme.accent);
            }
        }
        // Form resize grip.
        let grip = Rect::new(client.right() - 5.0, client.bottom() - 5.0, 10.0, 10.0);
        ui.painter.fill_rect(grip, [255, 255, 255, 255]);
        ui.painter.stroke_rect(grip, ui.theme.text_dim);
        let size_label = format!("{} x {}", self.form.width, self.form.height);
        ui.painter.text(
            client.right() - ui.painter.text_width(&size_label, 11.0),
            client.bottom() + below * zoom + 8.0,
            &size_label,
            11.0,
            ui.theme.text_dim,
        );

        let over_bar = self.zoom_bar(ui, canvas);
        // Form-space view of the mouse for editing.
        let logical = Rect::new(fx, fy, self.form.width, self.form.height);
        let over_form = over_canvas && !over_bar;
        if self.panning.is_none() {
            // Dragging empty space around the window moves the view.
            let (mx, my) = (ui.input.mouse_x, ui.input.mouse_y);
            let near_grip = (mx - client.right()).abs() <= 8.0 && (my - client.bottom()).abs() <= 8.0;
            if ui.input.mouse_pressed
                && over_form
                && self.tool.is_none()
                && self.drag.is_none()
                && !near_grip
                && !Rect::new(client.x, client.y - title_h * zoom, client.w, client.h + (title_h + below) * zoom)
                    .contains(mx, my)
            {
                self.panning = Some(((mx, my), self.pan));
                self.selected = None;
            } else {
                self.canvas_input(ui, logical, over_form);
            }
        }
        ui.reset_input_clip();
        ui.painter.set_clip_raw(clip);
    }

    /// The mouse in the unzoomed form space whose client area is `client`.
    fn form_mouse(&self, ui: &Ui, client: Rect) -> (f32, f32) {
        (
            client.x + (ui.input.mouse_x - client.x) / self.zoom,
            client.y + (ui.input.mouse_y - client.y) / self.zoom,
        )
    }

    fn hit_test(&self, client: Rect, x: f32, y: f32) -> Option<usize> {
        let order = self.form.creation_order();
        let (x, y) = (x - client.x, y - client.y);
        order.into_iter().rev().find(|&index| {
            // Contents scrolled out of a scroll box or on another page cannot be clicked.
            self.control_rect(index).contains(x, y)
                && self.on_page(index)
                && self.visible_area(index).is_none_or(|area| area.contains(x, y))
        })
    }

    fn canvas_input(&mut self, ui: &mut Ui, client: Rect, over_canvas: bool) {
        let (mx, my) = self.form_mouse(ui, client);
        // Grab distances stay the same on screen at any zoom.
        let reach = 1.0 / self.zoom;
        // Dropping a toolbox drag onto the form places the control there.
        if let Some(Drag::Tool(kind)) = self.drag
            && !ui.input.mouse_down
        {
            if client.contains(mx, my) {
                self.place(kind, mx - client.x - 8.0, my - client.y - 8.0);
                self.tool = None;
            }
            self.drag = None;
            return;
        }
        // A picture dragged from the Project bin.
        if let Some(Drag::File(path)) = &self.drag
            && !ui.input.mouse_down
            && over_canvas
        {
            let path = path.clone();
            self.drag = None;
            if client.contains(mx, my) {
                let target = self.hit_test(client, mx, my);
                self.drop_file(&path, mx - client.x - 8.0, my - client.y - 8.0, target);
            }
            return;
        }

        if ui.input.mouse_pressed && over_canvas {
            ui.clear_focus();
            if let Some(kind) = self.tool {
                if client.contains(mx, my) {
                    self.place(kind, mx - client.x, my - client.y);
                    self.tool = None;
                }
                return;
            }
            // Resize handles of the selection win over everything else.
            if let Some(index) = self.selected.filter(|&index| self.on_page(index)) {
                let control = &self.form.controls[index];
                let geometry = (control.x, control.y, control.width, control.height);
                let area = self.control_rect(index);
                let rect = Rect::new(client.x + area.x, client.y + area.y, area.w, area.h);
                if let Some(handle) = HANDLES.into_iter().find(|handle| {
                    let (hx, hy) = handle.point(rect);
                    (mx - hx).abs() <= HANDLE * reach && (my - hy).abs() <= HANDLE * reach
                }) {
                    self.checkpoint("");
                    self.begin_sizing();
                    self.drag = Some(Drag::Resize {
                        index,
                        handle,
                        start: geometry,
                        mouse: (mx, my),
                    });
                    return;
                }
            }
            if (mx - client.right()).abs() <= 8.0 * reach && (my - client.bottom()).abs() <= 8.0 * reach {
                self.checkpoint("");
                self.begin_sizing();
                self.drag = Some(Drag::FormResize {
                    start: (self.form.width, self.form.height),
                    mouse: (mx, my),
                });
                return;
            }
            match self.hit_test(client, mx, my) {
                Some(index) => {
                    self.selected = Some(index);
                    if self.form.controls[index].kind == ControlKind::Tabs {
                        let area = self.control_rect(index);
                        let (x, y) = (mx - client.x - area.x, my - client.y - area.y);
                        let platform = if self.form.unify.enabled { self.form.unify.base } else { self.preview };
                        let size = Look::of(platform).font_size;
                        let tab = controls::tabs(&self.form.controls[index], |text| ui.painter.text_width(text, size))
                            .iter()
                            .position(|(tab, _)| tab.contains(x, y));
                        if let Some(tab) = tab {
                            self.pages.insert(self.form.controls[index].name.clone(), tab as i32);
                            // No handler for a second click on a tab.
                            ui.input.double_click = false;
                        }
                    }
                    if ui.input.double_click {
                        self.add_handler(index, None);
                        return;
                    }
                    self.checkpoint("");
                    let area = self.control_rect(index);
                    self.drag = Some(Drag::Move {
                        index,
                        grab_x: mx - client.x - area.x,
                        grab_y: my - client.y - area.y,
                    });
                }
                None => self.selected = None,
            }
            return;
        }

        if !ui.input.mouse_down {
            // Dropping a moved control on a panel or group box puts it inside.
            if let Some(Drag::Move { index, .. }) = self.drag
                && index < self.form.controls.len()
            {
                self.reparent_at(index, mx - client.x, my - client.y);
            }
            if !matches!(self.drag, Some(Drag::Tool(_))) {
                self.drag = None;
            }
            self.sizing = None;
            return;
        }
        if matches!(self.drag, Some(Drag::Resize { .. } | Drag::FormResize { .. })) {
            self.restart_sizing();
        }
        match self.drag {
            Some(Drag::Move { index, grab_x, grab_y }) => {
                let (origin_x, origin_y) = self.origin_for(index);
                let control = &mut self.form.controls[index];
                control.x = snap((mx - client.x - grab_x - origin_x).max(0.0));
                control.y = snap((my - client.y - grab_y - origin_y).max(0.0));
            }
            Some(Drag::Resize {
                index,
                handle,
                start,
                mouse,
            }) => {
                let (dx, dy) = (mx - mouse.0, my - mouse.1);
                let (mut x, mut y, mut width, mut height) = start;
                if handle.left {
                    let right = x + width;
                    x = snap((x + dx).min(right - MIN_SIZE).max(0.0));
                    width = right - x;
                }
                if handle.right {
                    width = snap((width + dx).max(MIN_SIZE));
                }
                if handle.top {
                    let bottom = y + height;
                    y = snap((y + dy).min(bottom - MIN_SIZE).max(0.0));
                    height = bottom - y;
                }
                if handle.bottom {
                    height = snap((height + dy).max(MIN_SIZE));
                }
                let control = &mut self.form.controls[index];
                (control.x, control.y, control.width, control.height) = (x, y, width, height);
            }
            Some(Drag::FormResize { start, mouse }) => {
                self.form.width = snap((start.0 + mx - mouse.0).max(160.0));
                self.form.height = snap((start.1 + my - mouse.1).max(100.0));
            }
            _ => {}
        }
    }

    fn draw_properties(&mut self, ui: &mut Ui, area: Rect) {
        ui.painter.fill_rect(area, ui.theme.panel);
        ui.painter
            .fill_rect(Rect::new(area.x, area.y, 1.0, area.h), ui.theme.border);
        ui.painter
            .fill_rect(Rect::new(area.x, area.y, area.w, 28.0), ui.theme.header);
        ui.painter
            .text(area.x + 10.0, area.y + 6.0, "Properties", 13.0, ui.theme.text);
        let view = Rect::new(area.x + 1.0, area.y + 28.0, area.w - 1.0, (area.h - 28.0).max(0.0));
        if self.shown_properties != self.selected {
            self.shown_properties = self.selected;
            self.properties_scroll.at = 0.0;
        }
        self.properties_scroll.turn(ui, view);
        let clip = ui.painter.push_clip(view);
        ui.set_input_clip(view);
        let top = view.y - self.properties_scroll.at;
        let mut rows = PropertyRows { x: area.x + 10.0, y: top + 10.0, w: area.w - 24.0 };
        match self.selected {
            Some(index) => self.control_properties(ui, &mut rows, index),
            None => self.form_properties(ui, &mut rows),
        }
        self.properties_scroll.end(ui, view, rows.y - top);
        ui.reset_input_clip();
        ui.painter.set_clip_raw(clip);
    }

    fn form_properties(&mut self, ui: &mut Ui, rows: &mut PropertyRows) {
        let is_main = self.form_name == form::MAIN;
        rows.heading(ui, if is_main { "Form (app window)" } else { "Form (dialog)" });
        if !is_main
            && let Some(name) = rows.text(ui, "Name", "form_name", &self.form_name)
        {
            self.rename_form(&name);
        }
        if let Some(title) = rows.text(ui, "Title", "form_title", &self.form.title) {
            self.checkpoint("form_title");
            self.form.title = title;
        }
        let (width, height) = (self.form.width, self.form.height);
        if let Some(value) = rows.number(ui, "Width", "form_width", width as f64) {
            self.checkpoint("form_width");
            self.form.width = (value as f32).max(160.0);
        }
        if let Some(value) = rows.number(ui, "Height", "form_height", height as f64) {
            self.checkpoint("form_height");
            self.form.height = (value as f32).max(100.0);
        }
        if let Some(value) = rows.check(ui, "Resizable", self.form.resizable) {
            self.checkpoint("");
            self.form.resizable = value;
        }
        if !is_main {
            if let Some(value) = rows.check(ui, "Modal (blocks other windows)", self.form.modal) {
                self.checkpoint("");
                self.form.modal = value;
            }
            rows.gap();
            if ui.icon_button(Rect::new(rows.x, rows.y, rows.w, 28.0), icon::CODE, "Edit close handler") {
                self.add_close_handler();
            }
            rows.y += 34.0;
            if ui.icon_button(Rect::new(rows.x, rows.y, rows.w, 28.0), icon::DELETE, "Delete form") {
                self.delete_form();
                return;
            }
            rows.y += 36.0;
            rows.note(
                ui,
                &format!(
                    "Scripts show this window with forms.open(\"{0}\") and hide it with forms.close(\"{0}\"). Its controls are \"{0}.name\" in forms.get/set/on.",
                    self.form_name
                ),
            );
            rows.gap();
        }
        self.form_sections(ui, rows);
        rows.gap();
        rows.heading(ui, "Unify UI");
        let unify = self.form.unify;
        if let Some(value) = rows.check(ui, "One look on every OS", unify.enabled) {
            self.checkpoint("");
            self.form.unify.enabled = value;
        }
        if unify.enabled {
            ui.painter
                .text(rows.x, rows.y + 6.0, "Based on", 13.0, ui.theme.text_dim);
            let mut x = rows.x + 70.0;
            for platform in Platform::ALL {
                let label = match platform {
                    Platform::Linux => "Linux",
                    other => other.label(),
                };
                let width = ui.painter.text_width(label, 13.0) + 16.0;
                if ui.button_colored(
                    Rect::new(x, rows.y, width, 26.0),
                    label,
                    if unify.base == platform {
                        ui.theme.accent
                    } else {
                        ui.theme.panel_alt
                    },
                    ui.theme.text,
                ) {
                    self.checkpoint("");
                    self.form.unify.base = platform;
                }
                x += width + 4.0;
            }
            rows.y += 34.0;
        }
        rows.note(
            ui,
            "Select a control to edit it. Drop controls on a Panel, Group Box or Scroll Box to put them inside. Run starts the app with the host toolkit: Qt on Linux, Win32 on Windows, AppKit on macOS.",
        );
    }

    fn control_properties(&mut self, ui: &mut Ui, rows: &mut PropertyRows, index: usize) {
        let control = self.form.controls[index].clone();
        let id = |field: &str| format!("prop_{index}_{field}");
        rows.heading(ui, control.kind.label());
        if let Some(name) = rows.text(ui, "Name", &id("name"), &control.name) {
            if !form::is_valid_name(&name) {
                self.status = "Names start with a letter or _ and use letters, digits and _".into();
            } else if self.form.find(&name).is_some_and(|other| other != index) {
                self.status = format!("Another control is already named {name}");
            } else {
                self.checkpoint(&id("name"));
                let old = std::mem::replace(&mut self.form.controls[index].name, name.clone());
                for other in &mut self.form.controls {
                    if other.parent == old {
                        other.parent = name.clone();
                    }
                }
                for button in [&mut self.form.accept_button, &mut self.form.cancel_button] {
                    if *button == old {
                        button.clone_from(&name);
                    }
                }
                if let Some(page) = self.pages.remove(&old) {
                    self.pages.insert(name.clone(), page);
                }
                // Nothing moved.
                self.laid_out = self.form.clone();
            }
        }
        if control.kind.has_text()
            && let Some(text) = rows.text(ui, "Text", &id("text"), &control.text)
        {
            self.checkpoint(&id("text"));
            self.form.controls[index].text = text;
        }
        let fields = [
            ("X", "x", control.x),
            ("Y", "y", control.y),
            ("Width", "width", control.width),
            ("Height", "height", control.height),
        ];
        for (label, field, value) in fields {
            if let Some(value) = rows.number(ui, label, &id(field), value as f64) {
                self.checkpoint(&id(field));
                let value = value as f32;
                let control = &mut self.form.controls[index];
                match field {
                    "x" => control.x = value.max(0.0),
                    "y" => control.y = value.max(0.0),
                    "width" => control.width = value.max(MIN_SIZE),
                    _ => control.height = value.max(MIN_SIZE),
                }
            }
        }
        if let Some(value) = rows.check(ui, "Enabled", control.enabled) {
            self.checkpoint("");
            self.form.controls[index].enabled = value;
        }
        if let Some(value) = rows.check(ui, "Visible", control.visible) {
            self.checkpoint("");
            self.form.controls[index].visible = value;
        }
        if control.kind.has_checked()
            && let Some(value) = rows.check(ui, "Checked", control.checked)
        {
            self.checkpoint("");
            if value && control.kind == ControlKind::RadioButton {
                for other in &mut self.form.controls {
                    if other.kind == ControlKind::RadioButton && other.group == control.group {
                        other.checked = false;
                    }
                }
            }
            self.form.controls[index].checked = value;
        }
        if control.kind == ControlKind::RadioButton
            && let Some(group) = rows.text(ui, "Group", &id("group"), &control.group)
        {
            self.checkpoint(&id("group"));
            self.form.controls[index].group = group;
        }
        if control.kind.has_range() {
            for (label, field, value) in [
                ("Value", "value", control.value),
                ("Minimum", "min", control.min),
                ("Maximum", "max", control.max),
            ] {
                if let Some(value) = rows.number(ui, label, &id(field), value) {
                    self.checkpoint(&id(field));
                    let control = &mut self.form.controls[index];
                    match field {
                        "value" => control.value = value,
                        "min" => control.min = value,
                        _ => control.max = value,
                    }
                }
            }
        }
        if control.kind.has_items() && control.kind != ControlKind::Tree {
            let joined = control.items.join(", ");
            if let Some(items) = rows.text(ui, "Items", &id("items"), &joined) {
                self.checkpoint(&id("items"));
                self.form.controls[index].items = items
                    .split(',')
                    .map(|item| item.trim().to_string())
                    .filter(|item| !item.is_empty())
                    .collect();
            }
        }
        self.data_properties(ui, rows, index);
        if control.kind.has_selection() {
            if let Some(value) =
                rows.number(ui, "Selected index", &id("selected"), control.selected as f64)
            {
                self.checkpoint(&id("selected"));
                self.form.controls[index].selected = (value as i32).max(-1);
            }
        }
        if control.kind == ControlKind::Image {
            if let Some(path) = rows.text(ui, "Image", &id("image"), &control.image) {
                self.checkpoint(&id("image"));
                self.form.controls[index].image = path;
            }
            if ui.icon_button(Rect::new(rows.x + PropertyRows::LABEL_W, rows.y, rows.w - PropertyRows::LABEL_W, 26.0), icon::FOLDER_OPEN, "Browse...") {
                self.browse_image(index);
            }
            rows.y += 32.0;
            if !control.image.is_empty() && self.picture(&control.image).is_none() {
                rows.note(ui, &format!("Could not load {}", control.image));
            }
            ui.painter.text(rows.x, rows.y + 5.0, "Fit", 13.0, ui.theme.text_dim);
            if ui.dropdown_button(
                Rect::new(rows.x + PropertyRows::LABEL_W, rows.y, rows.w - PropertyRows::LABEL_W, 26.0),
                control.fit.as_str(),
            ) {
                self.checkpoint("");
                let next = Fit::ALL[(Fit::ALL.iter().position(|fit| *fit == control.fit).unwrap_or(0) + 1) % Fit::ALL.len()];
                self.form.controls[index].fit = next;
            }
            rows.y += 32.0;
        }
        if control.kind == ControlKind::FilePicker {
            ui.painter.text(rows.x, rows.y + 5.0, "Dialog", 13.0, ui.theme.text_dim);
            if ui.dropdown_button(
                Rect::new(rows.x + PropertyRows::LABEL_W, rows.y, rows.w - PropertyRows::LABEL_W, 26.0),
                control.mode.as_str(),
            ) {
                self.checkpoint("");
                let next = PickMode::ALL
                    [(PickMode::ALL.iter().position(|mode| *mode == control.mode).unwrap_or(0) + 1) % PickMode::ALL.len()];
                self.form.controls[index].mode = next;
            }
            rows.y += 32.0;
            if control.mode != PickMode::Folder
                && let Some(filter) = rows.text(ui, "File types", &id("filter"), &control.filter)
            {
                self.checkpoint(&id("filter"));
                self.form.controls[index].filter = filter;
            }
            if control.mode != PickMode::Folder {
                rows.note(ui, "File types: \"Images: png jpg | All files: *\". Empty allows any file.");
            }
        }
        if matches!(control.kind, ControlKind::Panel | ControlKind::ScrollBox)
            && let Some(value) = rows.check(ui, "Border", control.border)
        {
            self.checkpoint("");
            self.form.controls[index].border = value;
        }
        // Which panel or group box the control sits in.
        let mut containers: Vec<String> = vec![String::new()];
        let skip = self.form.subtree(index);
        for (other, candidate) in self.form.controls.iter().enumerate() {
            if candidate.kind.is_container() && !skip.contains(&other) {
                containers.push(candidate.name.clone());
            }
        }
        if containers.len() > 1 {
            ui.painter.text(rows.x, rows.y + 5.0, "Inside", 13.0, ui.theme.text_dim);
            let label = if control.parent.is_empty() { "(form)".to_string() } else { control.parent.clone() };
            if ui.dropdown_button(
                Rect::new(rows.x + PropertyRows::LABEL_W, rows.y, rows.w - PropertyRows::LABEL_W, 26.0),
                &label,
            ) {
                let position = containers.iter().position(|name| *name == control.parent).unwrap_or(0);
                let next = containers[(position + 1) % containers.len()].clone();
                self.checkpoint("");
                let (abs_x, abs_y) = self.view_origin(index);
                let target = self.form.find(&next);
                let page = target
                    .filter(|&target| self.form.controls[target].kind == ControlKind::Tabs)
                    .map_or(0, |target| self.page_of(target));
                let origin = self.content_origin(target, page, 0);
                let moved = &mut self.form.controls[index];
                moved.page = page;
                moved.parent = next;
                moved.x = (abs_x - origin.0).max(0.0);
                moved.y = (abs_y - origin.1).max(0.0);
            }
            rows.y += 32.0;
        }
        self.control_sections(ui, rows, index);
        rows.gap();
        rows.heading(ui, "Events");
        let own = control.kind.events();
        let all = self.open_sections.contains("events");
        let others = ControlKind::COMMON_EVENTS.iter().filter(|event| all && !own.contains(event));
        for event in own.iter().chain(others) {
            let label = format!("Edit {event} handler");
            if ui.icon_button(Rect::new(rows.x, rows.y, rows.w, 28.0), icon::CODE, &label) {
                self.add_handler(index, Some(event));
            }
            rows.y += 32.0;
        }
        if ui.button(Rect::new(rows.x, rows.y, rows.w, 24.0), if all { "Fewer events" } else { "More events" }) {
            if all {
                self.open_sections.remove("events");
            } else {
                self.open_sections.insert("events");
            }
        }
        rows.y += 34.0;
        if ui.icon_button(Rect::new(rows.x, rows.y, rows.w, 28.0), icon::DELETE, "Delete control") {
            self.delete_selected();
            return;
        }
        rows.y += 38.0;
        let script_name = if self.form_name == form::MAIN {
            control.name.clone()
        } else {
            format!("{}.{}", self.form_name, control.name)
        };
        let hint = match control.kind {
            ControlKind::Canvas => format!(
                "Script access: local c = forms.canvas(\"{script_name}\") then c:fillRect(x, y, w, h, \"#ff0000\"), c:line(...), c:text(...)"
            ),
            ControlKind::ScrollBox => format!(
                "Drop controls on it to put them inside; it scrolls when they go past its edges (the wheel scrolls it here). Scripts: forms.set(\"{script_name}\", \"scrollY\", 0)"
            ),
            ControlKind::FilePicker => format!(
                "Browse... opens the OS dialog and fills in the path. Script access: forms.get(\"{script_name}\", \"text\") and forms.on(\"{script_name}\", \"change\", ...)"
            ),
            ControlKind::Panel => format!(
                "Script access: forms.set(\"{script_name}\", \"visible\", false) hides the panel and everything in it"
            ),
            _ => format!(
                "Script access: forms.get(\"{script_name}\", \"text\") / forms.set(\"{script_name}\", ...)"
            ),
        };
        rows.note(ui, &hint);
    }
}

/// How far a panel is scrolled. Its contents' height is known once drawn.
#[derive(Default)]
struct Scroll {
    at: f32,
    height: f32,
}

impl Scroll {
    /// Let the wheel turn it, before the panel is drawn.
    fn turn(&mut self, ui: &mut Ui, view: Rect) {
        if ui.hovered(view) && !ui.input.ctrl {
            self.at -= ui.input.scroll * 40.0;
        }
        self.at = self.at.clamp(0.0, (self.height - view.h).max(0.0));
    }

    fn end(&mut self, ui: &mut Ui, view: Rect, height: f32) {
        self.height = height;
        ui.scroll_thumb(view, height, self.at);
    }
}

/// Lays out label/value rows in the properties panel.
struct PropertyRows {
    x: f32,
    y: f32,
    w: f32,
}

impl PropertyRows {
    const LABEL_W: f32 = 96.0;

    fn heading(&mut self, ui: &mut Ui, text: &str) {
        ui.painter.text(self.x, self.y, text, 14.0, ui.theme.text);
        self.y += 26.0;
    }

    fn gap(&mut self) {
        self.y += 8.0;
    }

    fn note(&mut self, ui: &mut Ui, text: &str) {
        // As many lines as the words fill.
        let (mut lines, mut used) = (1.0, 0.0);
        let space = ui.painter.text_width(" ", 12.0);
        for word in text.split_whitespace() {
            let width = ui.painter.text_width(word, 12.0);
            if used > 0.0 && used + space + width > self.w {
                lines += 1.0;
                used = 0.0;
            }
            used += width + if used > 0.0 { space } else { 0.0 };
        }
        let height = lines * 16.0 + 4.0;
        let rect = Rect::new(self.x, self.y, self.w, height);
        ui.painter.text_wrapped(rect, text, 12.0, 16.0, ui.theme.text_dim);
        self.y += height + 8.0;
    }

    fn text(&mut self, ui: &mut Ui, label: &str, id: &str, value: &str) -> Option<String> {
        ui.painter
            .text(self.x, self.y + 6.0, label, 13.0, ui.theme.text_dim);
        let rect = Rect::new(self.x + Self::LABEL_W, self.y, self.w - Self::LABEL_W, 26.0);
        let response = ui.text_field(id, rect, value);
        self.y += 32.0;
        response.changed.then_some(response.text)
    }

    fn number(&mut self, ui: &mut Ui, label: &str, id: &str, value: f64) -> Option<f64> {
        let shown = if value.fract() == 0.0 {
            format!("{value:.0}")
        } else {
            format!("{value}")
        };
        self.text(ui, label, id, &shown)
            .and_then(|text| text.trim().parse::<f64>().ok())
            .filter(|value| value.is_finite())
    }

    fn check(&mut self, ui: &mut Ui, label: &str, value: bool) -> Option<bool> {
        let toggled = ui.checkbox(Rect::new(self.x, self.y + 3.0, 18.0, 18.0), value);
        ui.painter
            .text(self.x + 28.0, self.y + 4.0, label, 13.0, ui.theme.text);
        self.y += 28.0;
        toggled
    }
}

fn snap(value: f32) -> f32 {
    (value / GRID).round() * GRID
}

fn strip_ansi(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

fn tool_icon(kind: ControlKind) -> char {
    match kind {
        ControlKind::Label => icon::TITLE,
        ControlKind::Button => icon::CROP_SQUARE,
        ControlKind::TextBox => icon::TEXT_FIELDS,
        ControlKind::TextArea => icon::ARTICLE,
        ControlKind::CheckBox => icon::CHECK_BOX,
        ControlKind::RadioButton => icon::MY_LOCATION,
        ControlKind::ComboBox => icon::EXPAND_MORE,
        ControlKind::ListBox => icon::FORMAT_LIST_BULLETED,
        ControlKind::ProgressBar => icon::TABLE_ROWS,
        ControlKind::Slider => icon::TUNE,
        ControlKind::NumberBox => icon::NUMBERS,
        ControlKind::GroupBox => icon::BORDER_ALL,
        ControlKind::Image => icon::IMAGE,
        ControlKind::Canvas => icon::PALETTE,
        ControlKind::Panel => icon::CROP_SQUARE,
        ControlKind::ScrollBox => icon::TABLE_ROWS,
        ControlKind::FilePicker => icon::FOLDER_OPEN,
        ControlKind::Tabs => icon::FOLDER,
        ControlKind::Split => icon::VIEW_QUILT,
        ControlKind::Table => icon::GRID_ON,
        ControlKind::Tree => icon::ACCOUNT_TREE,
        ControlKind::DatePicker => icon::GRID_4X4,
        ControlKind::TimePicker => icon::HISTORY,
        ControlKind::Link => icon::OPEN_IN_NEW,
        ControlKind::Separator => icon::UNFOLD_LESS,
        ControlKind::ColorButton => icon::PALETTE,
        ControlKind::Toggle => icon::PLAY,
    }
}

// ---- OS previews -----------------------------------------------------------

fn chrome_height(platform: Platform) -> f32 {
    match platform {
        Platform::Windows => 32.0,
        Platform::MacOs => 28.0,
        Platform::Linux => 30.0,
    }
}

/// Draw the window frame and title bar the host OS would put around the form.
fn draw_window_chrome(
    p: &mut Zp,
    platform: Platform,
    look: &Look,
    client: Rect,
    title: &str,
    themed: bool,
) {
    let chrome_look = if themed { *look } else { Look::of(platform) };
    let title_h = chrome_height(platform);
    let frame = Rect::new(client.x, client.y - title_h, client.w, client.h + title_h);
    let radius = match platform {
        Platform::Windows => 8.0,
        Platform::MacOs => 10.0,
        Platform::Linux => 4.0,
    };
    // Soft drop shadow.
    for spread in [12.0, 8.0, 4.0] {
        p.fill_round_rect(
            Rect::new(
                frame.x - spread * 0.5,
                frame.y - spread * 0.25,
                frame.w + spread,
                frame.h + spread,
            ),
            radius + spread * 0.5,
            [0, 0, 0, 22],
        );
    }
    p.fill_round_rect(frame, radius, look.window);
    let bar = Rect::new(frame.x, frame.y, frame.w, title_h + radius);
    let bar_clip = p.push_clip(Rect::new(frame.x, frame.y, frame.w, title_h));
    p
        .fill_round_rect(bar, radius, chrome_look.title_bar);
    p.set_clip_raw(bar_clip);
    let text_y = frame.y + (title_h - 13.0) * 0.5 - 1.0;
    match platform {
        Platform::Windows => {
            p.text_clipped(
                frame.x + 12.0,
                text_y,
                title,
                12.0,
                chrome_look.title_text,
                frame.w - 160.0,
            );
            // Minimize, maximize, close.
            let cy = frame.y + title_h * 0.5;
            let right = frame.right();
            let color = chrome_look.title_text;
            p
                .stroke_line(right - 130.0, cy, right - 120.0, cy, color);
            p
                .stroke_rect(Rect::new(right - 82.0, cy - 5.0, 10.0, 10.0), color);
            p
                .stroke_line(right - 28.0, cy - 5.0, right - 18.0, cy + 5.0, color);
            p
                .stroke_line(right - 28.0, cy + 5.0, right - 18.0, cy - 5.0, color);
        }
        Platform::MacOs => {
            let cy = frame.y + title_h * 0.5;
            for (offset, color) in [
                (14.0, [255, 95, 87, 255]),
                (34.0, [254, 188, 46, 255]),
                (54.0, [40, 200, 64, 255]),
            ] {
                p.fill_circle(frame.x + offset, cy, 6.0, color);
            }
            let width = p.text_width(title, 13.0);
            p.text_clipped(
                frame.x + ((frame.w - width) * 0.5).max(72.0),
                text_y,
                title,
                13.0,
                chrome_look.title_text,
                frame.w - 90.0,
            );
        }
        Platform::Linux => {
            let width = p.text_width(title, 13.0);
            p.text_clipped(
                frame.x + ((frame.w - width) * 0.5).max(32.0),
                text_y,
                title,
                13.0,
                chrome_look.title_text,
                frame.w - 120.0,
            );
            let cy = frame.y + title_h * 0.5;
            let right = frame.right();
            let color = chrome_look.title_text;
            p.icon_centered(right - 62.0, cy, icon::EXPAND_MORE, 16.0, color);
            p
                .icon_centered(right - 38.0, cy, icon::FULLSCREEN, 14.0, color);
            p.fill_circle(right - 14.0, cy, 8.0, [218, 68, 83, 255]);
            p
                .icon_centered(right - 14.0, cy, icon::CLOSE, 12.0, [255, 255, 255, 255]);
        }
    }
}

fn centered_text_y(rect: Rect, size: f32) -> f32 {
    rect.y + (rect.h - size * 1.2) * 0.5
}

fn dim(color: Rgba, enabled: bool) -> Rgba {
    if enabled {
        color
    } else {
        [color[0], color[1], color[2], 110]
    }
}

/// Draw one control in a host's look. Kept close to each toolkit's default
/// metrics so the layout you design is the layout you get.
fn draw_control(
    p: &mut Zp,
    control: &Control,
    rect: Rect,
    look: &Look,
    platform: Platform,
    picture: Option<&image::RgbaImage>,
) {
    if !control.visible {
        // Hidden controls stay visible to the designer, as a dashed outline.
        let mut x = rect.x;
        while x < rect.right() {
            p.fill_rect(Rect::new(x, rect.y, 3.0, 1.0), look.text_dim);
            p.fill_rect(Rect::new(x, rect.bottom() - 1.0, 3.0, 1.0), look.text_dim);
            x += 6.0;
        }
        p.text_clipped(
            rect.x + 4.0,
            centered_text_y(rect, 11.0),
            &format!("{} (hidden)", control.name),
            11.0,
            look.text_dim,
            rect.w - 8.0,
        );
        return;
    }
    let enabled = control.enabled;
    let own = |color: &str| crate::native_app::bitmap::parse_color(color);
    let text = dim(own(&control.color).unwrap_or(look.text), enabled);
    let size = if control.font_size > 0.0 { control.font_size } else { look.font_size };
    let radius = look.radius;
    let background = own(&control.background);
    let look = &match background {
        Some(color) => Look { button: color, field: color, ..*look },
        None => *look,
    };
    if let Some(color) = background
        && matches!(control.kind, ControlKind::Label | ControlKind::Panel | ControlKind::ScrollBox | ControlKind::GroupBox)
    {
        p.fill_rect(rect, color);
    }
    match control.kind {
        ControlKind::Label => {
            if rect.h > size * 2.2 {
                p.text_wrapped(rect, &control.text, size, size * 1.3, text);
            } else {
                controls::aligned_text(p, rect, &control.text, size, text, control.align);
            }
        }
        ControlKind::Button => {
            if platform == Platform::MacOs {
                p.fill_round_rect(
                    Rect::new(rect.x, rect.y + 1.0, rect.w, rect.h),
                    radius,
                    [0, 0, 0, 30],
                );
            }
            p.fill_round_rect(rect, radius, look.button);
            p.stroke_round_rect(rect, radius, look.button_border);
            if platform == Platform::Windows {
                p.fill_rect(
                    Rect::new(rect.x + radius, rect.bottom() - 1.0, rect.w - radius * 2.0, 1.0),
                    [0, 0, 0, 40],
                );
            }
            let width = p.text_width(&control.text, size).min(rect.w - 8.0);
            p.text_clipped(
                rect.x + (rect.w - width) * 0.5,
                centered_text_y(rect, size),
                &control.text,
                size,
                text,
                rect.w - 8.0,
            );
        }
        ControlKind::TextBox | ControlKind::NumberBox => {
            p.fill_round_rect(rect, radius, look.field);
            p.stroke_round_rect(rect, radius, look.field_border);
            if platform == Platform::Windows {
                p.fill_rect(
                    Rect::new(rect.x + 1.0, rect.bottom() - 1.0, rect.w - 2.0, 1.0),
                    [96, 96, 96, 255],
                );
            }
            let empty = control.kind == ControlKind::TextBox && control.text.is_empty();
            let shown = if control.kind == ControlKind::NumberBox {
                format!("{:.*}", control.decimals.min(10) as usize, control.value)
            } else if empty {
                control.placeholder.clone()
            } else if control.password {
                "\u{2022}".repeat(control.text.chars().count())
            } else {
                control.text.clone()
            };
            let text = if empty { look.text_dim } else { text };
            let spin_w = if control.kind == ControlKind::NumberBox { 22.0 } else { 0.0 };
            p.text_clipped(
                rect.x + 7.0,
                centered_text_y(rect, size),
                &shown,
                size,
                text,
                rect.w - 14.0 - spin_w,
            );
            if control.kind == ControlKind::NumberBox {
                let x = rect.right() - spin_w;
                p.fill_rect(Rect::new(x, rect.y + 3.0, 1.0, rect.h - 6.0), look.field_border);
                let cx = x + spin_w * 0.5;
                let cy = rect.y + rect.h * 0.5;
                p.fill_triangle((cx - 4.0, cy - 2.0), (cx + 4.0, cy - 2.0), (cx, cy - 7.0), text);
                p.fill_triangle((cx - 4.0, cy + 2.0), (cx + 4.0, cy + 2.0), (cx, cy + 7.0), text);
            }
        }
        ControlKind::TextArea => {
            p.fill_round_rect(rect, radius, look.field);
            p.stroke_round_rect(rect, radius, look.field_border);
            p.text_wrapped(
                Rect::new(rect.x + 6.0, rect.y + 5.0, rect.w - 12.0, rect.h - 10.0),
                &control.text,
                size,
                size * 1.3,
                text,
            );
        }
        ControlKind::CheckBox | ControlKind::RadioButton => {
            let box_size = 16.0;
            let bx = rect.x + 1.0;
            let by = rect.y + (rect.h - box_size) * 0.5;
            let check_rect = Rect::new(bx, by, box_size, box_size);
            let accent = dim(look.accent, enabled);
            if control.kind == ControlKind::CheckBox {
                let box_radius = if platform == Platform::MacOs { 4.0 } else { 3.0 };
                if control.checked {
                    p.fill_round_rect(check_rect, box_radius, accent);
                    let white = [255, 255, 255, 255];
                    p.stroke_line(bx + 4.0, by + 8.0, bx + 7.0, by + 11.0, white);
                    p.stroke_line(bx + 7.0, by + 11.0, bx + 12.0, by + 5.0, white);
                    p.stroke_line(bx + 4.0, by + 9.0, bx + 7.0, by + 12.0, white);
                    p.stroke_line(bx + 7.0, by + 12.0, bx + 12.0, by + 6.0, white);
                } else {
                    p.fill_round_rect(check_rect, box_radius, look.field);
                    p.stroke_round_rect(check_rect, box_radius, look.field_border);
                }
            } else {
                let (cx, cy) = (bx + box_size * 0.5, by + box_size * 0.5);
                if control.checked {
                    p.fill_circle(cx, cy, box_size * 0.5, accent);
                    p.fill_circle(cx, cy, 3.5, [255, 255, 255, 255]);
                } else {
                    p.fill_circle(cx, cy, box_size * 0.5, look.field_border);
                    p.fill_circle(cx, cy, box_size * 0.5 - 1.0, look.field);
                }
            }
            p.text_clipped(
                rect.x + box_size + 8.0,
                centered_text_y(rect, size),
                &control.text,
                size,
                text,
                rect.w - box_size - 8.0,
            );
        }
        ControlKind::ComboBox => {
            let face = if platform == Platform::MacOs { look.button } else { look.field };
            p.fill_round_rect(rect, radius, face);
            p.stroke_round_rect(rect, radius, look.button_border);
            let shown = usize::try_from(control.selected)
                .ok()
                .and_then(|index| control.items.get(index))
                .cloned()
                .unwrap_or_default();
            p.text_clipped(
                rect.x + 8.0,
                centered_text_y(rect, size),
                &shown,
                size,
                text,
                rect.w - 34.0,
            );
            let cx = rect.right() - 14.0;
            let cy = rect.y + rect.h * 0.5;
            if platform == Platform::MacOs {
                let arrow = Rect::new(rect.right() - 22.0, rect.y + 3.0, 18.0, rect.h - 6.0);
                p.fill_round_rect(arrow, 4.0, dim(look.accent, enabled));
                let white = [255, 255, 255, 255];
                p.fill_triangle((cx - 4.0, cy - 1.5), (cx + 4.0, cy - 1.5), (cx, cy - 6.0), white);
                p.fill_triangle((cx - 4.0, cy + 1.5), (cx + 4.0, cy + 1.5), (cx, cy + 6.0), white);
            } else {
                p.fill_triangle((cx - 5.0, cy - 2.5), (cx + 5.0, cy - 2.5), (cx, cy + 3.0), text);
            }
        }
        ControlKind::ListBox => {
            p.fill_round_rect(rect, radius.min(3.0), look.field);
            p.stroke_round_rect(rect, radius.min(3.0), look.field_border);
            let clip = p.push_clip(rect.shrink(1.0));
            let row_h = size + 9.0;
            for (row, item) in control.items.iter().enumerate() {
                let row_rect = Rect::new(rect.x + 1.0, rect.y + 1.0 + row as f32 * row_h, rect.w - 2.0, row_h);
                let selected = control.selected == row as i32;
                if selected {
                    p.fill_rect(row_rect, dim(look.accent, enabled));
                }
                p.text_clipped(
                    row_rect.x + 6.0,
                    centered_text_y(row_rect, size),
                    item,
                    size,
                    if selected { [255, 255, 255, 255] } else { text },
                    row_rect.w - 12.0,
                );
            }
            p.set_clip_raw(clip);
        }
        ControlKind::ProgressBar | ControlKind::Slider if control.vertical => controls::draw_upright(p, control, rect, look),
        ControlKind::ProgressBar => {
            let span = (control.max - control.min).max(f64::EPSILON);
            let fraction = ((control.value - control.min) / span).clamp(0.0, 1.0) as f32;
            // A busy bar has a piece of it moving along.
            let (start, fraction) = if control.indeterminate { (0.35, 0.3) } else { (0.0, fraction) };
            let (track, bar_radius) = match platform {
                Platform::Windows => (
                    Rect::new(rect.x, rect.y + rect.h * 0.5 - 2.0, rect.w, 4.0),
                    2.0,
                ),
                Platform::MacOs => (
                    Rect::new(rect.x, rect.y + rect.h * 0.5 - 3.0, rect.w, 6.0),
                    3.0,
                ),
                Platform::Linux => (rect, radius),
            };
            p.fill_round_rect(track, bar_radius, look.track);
            if fraction > 0.0 {
                p.fill_round_rect(
                    Rect::new(track.x + track.w * start, track.y, (track.w * fraction).max(bar_radius * 2.0), track.h),
                    bar_radius,
                    dim(look.accent, enabled),
                );
            }
        }
        ControlKind::Slider => {
            let span = (control.max - control.min).max(f64::EPSILON);
            let fraction = ((control.value - control.min) / span).clamp(0.0, 1.0) as f32;
            let thumb_r = if platform == Platform::Windows { 10.0 } else { 9.0 };
            let x0 = rect.x + thumb_r;
            let x1 = rect.right() - thumb_r;
            let cy = rect.y + rect.h * 0.5;
            p.fill_round_rect(Rect::new(x0, cy - 2.0, x1 - x0, 4.0), 2.0, look.track);
            let tx = x0 + (x1 - x0) * fraction;
            p.fill_round_rect(
                Rect::new(x0, cy - 2.0, (tx - x0).max(0.0), 4.0),
                2.0,
                dim(look.accent, enabled),
            );
            p.fill_circle(tx, cy, thumb_r, look.button_border);
            p.fill_circle(tx, cy, thumb_r - 1.0, look.button);
            if platform == Platform::Windows {
                p.fill_circle(tx, cy, 5.0, dim(look.accent, enabled));
            }
        }
        ControlKind::GroupBox => {
            let title_w = p.text_width(&control.text, size);
            match platform {
                Platform::Windows => {
                    let top = rect.y + size * 0.6;
                    let frame = Rect::new(rect.x, top, rect.w, rect.h - (top - rect.y));
                    p.stroke_round_rect(frame, 2.0, look.button_border);
                    p.fill_rect(Rect::new(rect.x + 6.0, rect.y, title_w + 6.0, size * 1.3), look.window);
                    p.text(rect.x + 9.0, rect.y - 1.0, &control.text, size, text);
                }
                _ => {
                    let top = rect.y + size * 1.5;
                    let frame = Rect::new(rect.x, top, rect.w, rect.h - (top - rect.y));
                    p.fill_round_rect(frame, radius + 2.0, [0, 0, 0, 10]);
                    p.stroke_round_rect(frame, radius + 2.0, look.button_border);
                    p.text(rect.x + 2.0, rect.y, &control.text, size, text);
                }
            }
        }
        ControlKind::Panel | ControlKind::ScrollBox => {
            if control.border {
                p.stroke_rect(rect, look.button_border);
            }
        }
        ControlKind::FilePicker => {
            let button_w = 80.0f32.min(rect.w * 0.5);
            let field = Rect::new(rect.x, rect.y, (rect.w - button_w - 6.0).max(10.0), rect.h);
            p.fill_round_rect(field, radius, look.field);
            p.stroke_round_rect(field, radius, look.field_border);
            p.text_clipped(field.x + 7.0, centered_text_y(field, size), &control.text, size, text, field.w - 14.0);
            let button = Rect::new(rect.right() - button_w, rect.y, button_w, rect.h);
            p.fill_round_rect(button, radius, look.button);
            p.stroke_round_rect(button, radius, look.button_border);
            let label = "Browse...";
            let width = p.text_width(label, size).min(button.w - 8.0);
            p.text_clipped(
                button.x + (button.w - width) * 0.5,
                centered_text_y(button, size),
                label,
                size,
                text,
                button.w - 8.0,
            );
        }
        ControlKind::Tabs
        | ControlKind::Split
        | ControlKind::Table
        | ControlKind::Tree
        | ControlKind::DatePicker
        | ControlKind::TimePicker
        | ControlKind::Link
        | ControlKind::Separator
        | ControlKind::ColorButton
        | ControlKind::Toggle => controls::draw(p, control, rect, look, text, size),
        ControlKind::Canvas => {
            p.fill_rect(rect, [255, 255, 255, 255]);
            p.stroke_rect(rect, [0, 0, 0, 40]);
            let label = format!("{} (canvas)", control.name);
            let width = p.text_width(&label, 11.0).min(rect.w - 8.0);
            p.text_clipped(
                rect.x + (rect.w - width) * 0.5,
                centered_text_y(rect, 11.0),
                &label,
                11.0,
                [128, 128, 128, 255],
                rect.w - 8.0,
            );
        }
        ControlKind::Image => match picture {
            Some(picture) => draw_picture(p, picture, rect, control.fit),
            None => {
                p.fill_rect(rect, [0, 0, 0, 12]);
                p.stroke_rect(rect, [0, 0, 0, 40]);
                p.icon_centered(rect.x + rect.w * 0.5, rect.y + rect.h * 0.5 - 6.0, icon::IMAGE, 22.0, look.text_dim);
                let label = if control.image.is_empty() { "No image".to_string() } else { control.image.clone() };
                let width = p.text_width(&label, 11.0).min(rect.w - 8.0);
                p.text_clipped(
                    rect.x + (rect.w - width) * 0.5,
                    rect.y + rect.h * 0.5 + 10.0,
                    &label,
                    11.0,
                    look.text_dim,
                    rect.w - 8.0,
                );
            }
        },
    }
}

/// Lay out a picture like the runtime does for an Image control's `fit`.
fn draw_picture(p: &mut Zp, picture: &image::RgbaImage, rect: Rect, fit: Fit) {
    let (sw, sh) = (picture.width() as f32, picture.height() as f32);
    if sw <= 0.0 || sh <= 0.0 {
        return;
    }
    let white = [255, 255, 255, 255];
    match fit {
        Fit::Stretch => p.draw_image(picture, rect, None, white),
        Fit::Contain | Fit::Center => {
            let scale = if fit == Fit::Contain { (rect.w / sw).min(rect.h / sh) } else { 1.0 };
            let (w, h) = (sw * scale, sh * scale);
            let clip = p.push_clip(rect);
            p.draw_image(
                picture,
                Rect::new(rect.x + (rect.w - w) * 0.5, rect.y + (rect.h - h) * 0.5, w, h),
                None,
                white,
            );
            p.set_clip_raw(clip);
        }
        Fit::Cover => {
            let scale = (rect.w / sw).max(rect.h / sh);
            let (w, h) = (rect.w / scale, rect.h / scale);
            p.draw_image(picture, rect, Some(Rect::new((sw - w) * 0.5, (sh - h) * 0.5, w, h)), white);
        }
    }
}

/// A painter view that zooms by `z` around (ax, ay): form drawing code uses
/// 100% coordinates and sizes, and lands on screen scaled, with fonts drawn
/// at the scaled size so text stays sharp.
struct Zp<'p, 'a> {
    p: &'p mut Painter<'a>,
    z: f32,
    ax: f32,
    ay: f32,
}

impl Zp<'_, '_> {
    fn x(&self, x: f32) -> f32 {
        self.ax + (x - self.ax) * self.z
    }

    fn y(&self, y: f32) -> f32 {
        self.ay + (y - self.ay) * self.z
    }

    fn rect(&self, rect: Rect) -> Rect {
        Rect::new(self.x(rect.x), self.y(rect.y), rect.w * self.z, rect.h * self.z)
    }

    fn fill_rect(&mut self, rect: Rect, color: Rgba) {
        let rect = self.rect(rect);
        self.p.fill_rect(rect, color);
    }

    fn stroke_rect(&mut self, rect: Rect, color: Rgba) {
        let rect = self.rect(rect);
        self.p.stroke_rect(rect, color);
    }

    fn fill_round_rect(&mut self, rect: Rect, radius: f32, color: Rgba) {
        let rect = self.rect(rect);
        self.p.fill_round_rect(rect, radius * self.z, color);
    }

    fn stroke_round_rect(&mut self, rect: Rect, radius: f32, color: Rgba) {
        let rect = self.rect(rect);
        self.p.stroke_round_rect(rect, radius * self.z, color);
    }

    fn fill_circle(&mut self, cx: f32, cy: f32, radius: f32, color: Rgba) {
        let (cx, cy) = (self.x(cx), self.y(cy));
        self.p.fill_circle(cx, cy, radius * self.z, color);
    }

    fn fill_triangle(&mut self, a: (f32, f32), b: (f32, f32), c: (f32, f32), color: Rgba) {
        let map = |point: (f32, f32)| (self.x(point.0), self.y(point.1));
        let (a, b, c) = (map(a), map(b), map(c));
        self.p.fill_triangle(a, b, c, color);
    }

    /// A line as thick as a 1px line would be at this zoom.
    fn stroke_line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, color: Rgba) {
        let (x0, y0, x1, y1) = (self.x(x0), self.y(y0), self.x(x1), self.y(y1));
        let thickness = self.z.round().max(1.0) as i32;
        for offset in 0..thickness {
            let offset = offset as f32 - (thickness - 1) as f32 * 0.5;
            self.p.stroke_line(x0, y0 + offset, x1, y1 + offset, color);
        }
    }

    fn icon_centered(&mut self, cx: f32, cy: f32, glyph: char, size: f32, color: Rgba) {
        let (cx, cy) = (self.x(cx), self.y(cy));
        self.p.icon_centered(cx, cy, glyph, size * self.z, color);
    }

    fn push_clip(&mut self, rect: Rect) -> [i64; 4] {
        let rect = self.rect(rect);
        self.p.push_clip(rect)
    }

    fn set_clip_raw(&mut self, clip: [i64; 4]) {
        self.p.set_clip_raw(clip);
    }

    fn text(&mut self, x: f32, y: f32, text: &str, size: f32, color: Rgba) {
        let (x, y) = (self.x(x), self.y(y));
        self.p.text(x, y, text, size * self.z, color);
    }

    fn text_clipped(&mut self, x: f32, y: f32, text: &str, size: f32, color: Rgba, max_width: f32) {
        let (x, y) = (self.x(x), self.y(y));
        self.p.text_clipped(x, y, text, size * self.z, color, max_width * self.z);
    }

    fn text_width(&self, text: &str, size: f32) -> f32 {
        self.p.text_width(text, size * self.z) / self.z
    }

    fn text_wrapped(&mut self, rect: Rect, text: &str, size: f32, line_height: f32, color: Rgba) {
        let rect = self.rect(rect);
        self.p.text_wrapped(rect, text, size * self.z, line_height * self.z, color);
    }

    fn draw_image(&mut self, image: &image::RgbaImage, dest: Rect, src: Option<Rect>, tint: Rgba) {
        let dest = self.rect(dest);
        self.p.draw_image(image, dest, src, tint);
    }
}

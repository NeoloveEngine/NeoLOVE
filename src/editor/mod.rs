//! The NeoLOVE visual editor.
//!
//! A lightweight, self-contained scene editor inspired by the Unity and Godot
//! editors. It opens a window with a dockable hierarchy, a 2D viewport and an
//! inspector, lets you build a scene out of entities and components (including
//! script components with inspector-exposed public variables), saves it as
//! JSON, and exports a runnable `main.luau` for the NeoLOVE runtime.
//!
//! The editor reuses the project's existing dependencies (winit, softbuffer and
//! fontdue) but renders its own immediate-mode UI, so it shares no state with
//! the Lua-driven game runtime. Its global `editor.json` stores theme, layout,
//! font, tooltip, overlay, and autosave preferences, and defaults to a Visual
//! Studio Code "Dark+" palette.

mod app;
mod color_picker;
mod dialog;
mod docs;
mod frame_pacer;
#[cfg_attr(not(feature = "vulkan"), allow(dead_code))]
mod canvas;
mod surface;
use surface::EditorSurface;
use std::sync::{Arc, Mutex};
mod hub;
pub(crate) mod inspector;
mod language_icon;
mod logger;
mod native_designer;
mod parity3d;
mod shader_library;
mod theme;
mod theme_editor;
mod trackpad;
mod ui;
pub(crate) mod visual_regression3d;

use std::collections::BTreeSet;
#[cfg_attr(test, allow(unused_imports))]
pub(crate) use app::global_config_path;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use winit::dpi::LogicalSize;
use winit::event::{
    DeviceEvent, ElementState, Event, KeyboardInput, MouseButton, MouseScrollDelta, VirtualKeyCode, WindowEvent,
};
use winit::event_loop::{ControlFlow, EventLoopWindowTarget};
use winit::window::{Window, WindowBuilder};

use crate::scene::{Scene, SceneKind};
use app::{EditorApp, EditorWidget};
use frame_pacer::FramePacer;
use ui::{Fonts, FrameInput, Ui};

// The Wayland app ID and X11 WM_CLASS must match the persistent desktop entry,
// independent of the executable path, build profile, project or panel title.
fn editor_window_builder() -> WindowBuilder {
    let builder = WindowBuilder::new();
    #[cfg(target_os = "linux")]
    let builder = winit::platform::wayland::WindowBuilderExtWayland::with_name(
        builder,
        crate::NEOLOVE_DESKTOP_ID,
        crate::NEOLOVE_DESKTOP_ID,
    );
    let icon = image::load_from_memory(crate::desktop_icon::LOGO_PNG).expect("bundled NeoLOVE icon");
    crate::desktop_icon::with_window_icons(builder, &icon)
}

/// Asks before quitting with unsaved changes, and names the app in its menu.
#[cfg(target_os = "macos")]
fn prepare_mac_app(window: &Window) {
    crate::macos::set_app_name("NeoLOVE");
    crate::macos::quit_by_closing(window);
}

/// The program to start for running games and opening more editors.
pub(crate) fn own_executable() -> std::io::Result<PathBuf> {
    std::env::current_exe().map(replaced_executable)
}

/// Once NeoLOVE is rebuilt or updated while it runs, Linux says its file is
/// `(deleted)`. The new one is in the same place.
fn replaced_executable(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(|path| path.strip_suffix(" (deleted)")) {
        Some(new) if !path.exists() && Path::new(new).is_file() => PathBuf::from(new),
        _ => path,
    }
}

const DEFAULT_SCENE_FILE: &str = "scene.neoscene";
const CONFIG_FILE: &str = "editor.json";
const RECENTS_FILE: &str = "recent_projects.json";
const WINDOW_W: f64 = 1280.0;
const WINDOW_H: f64 = 760.0;
const BACKGROUND_POLL_INTERVAL: Duration = Duration::from_millis(250);
/// Detached panels refresh this often while they, or the editor, are in use.
const AUXILIARY_FRAME_INTERVAL: Duration = Duration::from_nanos(16_666_667);
const AUXILIARY_IDLE_INTERVAL: Duration = Duration::from_millis(50);
const MAX_RECENT_PROJECTS: usize = 12;

/// Return a future wake-up without trying to replay missed frames. Resetting
/// from `now` after a stall prevents the event loop from entering a catch-up
/// spin, while preserving an already-future deadline avoids timer drift caused
/// by unrelated window events.
fn advance_capped_deadline(deadline: Instant, now: Instant, interval: Duration) -> Instant {
    if deadline > now {
        deadline
    } else {
        now.checked_add(interval).unwrap_or(now)
    }
}

/// Reusable logical-pixel framebuffer for the software editor. Winit exposes a
/// physical softbuffer surface, but editor layout and pointer coordinates are
/// intentionally logical. Rendering this smaller buffer once and expanding it
/// during presentation keeps Retina/4K windows from multiplying all viewport,
/// lighting-preview, and UI raster work by the display scale squared.
#[derive(Default)]
struct EditorFrameBuffer {
    pixels: Vec<u32>,
    canvas: Option<canvas::Canvas>,
}

impl EditorFrameBuffer {
    fn resize(&mut self, width: u32, height: u32) -> &mut [u32] {
        self.pixels
            .resize(width.max(1) as usize * height.max(1) as usize, 0);
        &mut self.pixels
    }
}

fn editor_surface_dimensions(window: &Window) -> (u32, u32, u32, u32) {
    let physical = window.inner_size();
    let physical_width = physical.width.max(1);
    let physical_height = physical.height.max(1);
    let (logical_width, logical_height) =
        logical_editor_dimensions(physical_width, physical_height, window.scale_factor());
    (
        physical_width,
        physical_height,
        logical_width,
        logical_height,
    )
}

fn logical_editor_dimensions(width: u32, height: u32, scale: f64) -> (u32, u32) {
    let scale = if scale.is_finite() {
        scale.max(1.0)
    } else {
        1.0
    };
    (
        ((width.max(1) as f64 / scale).round() as u32).max(1),
        ((height.max(1) as f64 / scale).round() as u32).max(1),
    )
}

fn blit_editor_frame(
    source: &[u32],
    source_width: u32,
    source_height: u32,
    destination: &mut [u32],
    destination_width: u32,
    destination_height: u32,
) {
    let source_width = source_width.max(1) as usize;
    let source_height = source_height.max(1) as usize;
    let destination_width = destination_width.max(1) as usize;
    let destination_height = destination_height.max(1) as usize;
    if source_width == destination_width && source_height == destination_height {
        let count = source.len().min(destination.len());
        destination[..count].copy_from_slice(&source[..count]);
        return;
    }
    if destination_width % source_width == 0 && destination_height % source_height == 0 {
        let scale_x = destination_width / source_width;
        let scale_y = destination_height / source_height;
        for source_y in 0..source_height {
            let destination_y = source_y * scale_y;
            let row_start = destination_y * destination_width;
            for source_x in 0..source_width {
                let pixel = source[source_y * source_width + source_x];
                let start = row_start + source_x * scale_x;
                destination[start..start + scale_x].fill(pixel);
            }
            let row_end = row_start + destination_width;
            for duplicate in 1..scale_y {
                destination.copy_within(
                    row_start..row_end,
                    row_start + duplicate * destination_width,
                );
            }
        }
        return;
    }
    for y in 0..destination_height {
        let source_y = y * source_height / destination_height;
        let destination_row = &mut destination[y * destination_width..(y + 1) * destination_width];
        for (x, pixel) in destination_row.iter_mut().enumerate() {
            let source_x = x * source_width / destination_width;
            *pixel = source[source_y * source_width + source_x];
        }
    }
}

fn present_editor_frame(
    surface: &mut EditorSurface, frame: &mut EditorFrameBuffer,
    _logical_width:u32, _logical_height:u32, _physical_width:u32, _physical_height:u32,
    screenshot:Option<&Path>,
) -> Result<(),String> { surface.present(frame,screenshot) }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct RecentProject {
    pub(crate) name: String,
    pub(crate) path: PathBuf,
    pub(crate) last_opened: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct RecentProjectsFile {
    projects: Vec<RecentProject>,
}

fn recent_projects_path() -> PathBuf {
    let mut path = app::global_config_path();
    path.set_file_name(RECENTS_FILE);
    path
}

fn project_recent_name(path: &Path) -> String {
    path.file_name()
        .and_then(|value| value.to_str())
        .filter(|value| !value.trim().is_empty())
        .unwrap_or("Untitled Project")
        .to_string()
}

fn normalize_recent_project_path(path: &Path) -> PathBuf {
    dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

pub(crate) fn load_recent_projects() -> Vec<RecentProject> {
    let path = recent_projects_path();
    let mut recents = match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str::<RecentProjectsFile>(&text)
            .map(|file| file.projects)
            .unwrap_or_else(|error| {
                eprintln!("warning: failed to parse {}: {error}", path.display());
                Vec::new()
            }),
        Err(_) => Vec::new(),
    };
    recents.retain(|project| {
        project.path.is_dir()
            && crate::ProjectLanguage::read(&project.path)
                .is_ok_and(|language| project.path.join(language.entry()).is_file())
    });
    recents.sort_by(|a, b| b.last_opened.cmp(&a.last_opened));
    recents.truncate(MAX_RECENT_PROJECTS);
    recents
}

pub(crate) fn record_recent_project(project_root: &Path) -> Result<(), String> {
    let project_root = normalize_recent_project_path(project_root);
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let mut recents = load_recent_projects();
    recents.retain(|project| project.path != project_root);
    recents.insert(
        0,
        RecentProject {
            name: project_recent_name(&project_root),
            path: project_root,
            last_opened: timestamp,
        },
    );
    recents.truncate(MAX_RECENT_PROJECTS);
    write_recent_projects(recents)
}

/// Take a project off the list. Its files stay.
pub(crate) fn forget_recent_project(path: &Path) -> Result<(), String> {
    let mut recents = load_recent_projects();
    recents.retain(|project| project.path != path);
    write_recent_projects(recents)
}

fn write_recent_projects(recents: Vec<RecentProject>) -> Result<(), String> {
    let path = recent_projects_path();
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("failed to create {}: {error}", parent.display()))?;
    }
    let text = serde_json::to_string_pretty(&RecentProjectsFile { projects: recents })
        .map_err(|error| format!("failed to serialize recent projects: {error}"))?;
    std::fs::write(&path, text)
        .map_err(|error| format!("failed to write {}: {error}", path.display()))
}

/// Launch the project Hub. The Hub is the GUI entrypoint used by Start Menu /
/// application launcher shortcuts.
pub fn run_hub() -> Result<(), String> {
    hub::run_hub()
}

/// Launch the visual editor for the project rooted at `project_root`.
///
/// The project's configured start scene is loaded if present; otherwise a
/// starter scene is created. Editor appearance and dock layout are read from a
/// user-wide `editor.json`, with older project-local files used as a migration
/// fallback. Saving and exporting write back into the project directory.
pub fn run_editor(project_root: PathBuf) -> Result<(), String> {
    // Automated one-frame renders must be observational: recording their
    // temporary/test project in the Hub makes it look user-opened and can lead
    // to an accidental edit of a fixture or sample. Detect smoke mode before
    // touching recent-project history.
    let smoke_var = std::env::var_os("NEOLOVE_EDITOR_SMOKE");
    let smoke_test = smoke_var.is_some();
    if !smoke_test
        && let Err(error) = record_recent_project(&project_root)
    {
        eprintln!("warning: failed to update recent projects: {error}");
    }

    let scene_path = app::configured_start_scene_path(&project_root);
    let legacy_config_path = project_root.join(CONFIG_FILE);
    let config_path = app::global_config_path();

    let project_kind = match crate::parse_project_settings(&project_root).kind {
        crate::ProjectKind::TwoD => SceneKind::TwoD,
        crate::ProjectKind::ThreeD => SceneKind::ThreeD,
        // Native apps have no scene: they open the WinForms-style designer.
        crate::ProjectKind::Native => return native_designer::run(project_root),
    };
    let scene = load_or_default(&scene_path, project_kind);
    let config = app::load_config_with_fallback(&config_path, &legacy_config_path);
    // Write the config on first launch so users have a file to customize.
    if !config_path.exists() {
        if let Err(error) = app::save_config(&config_path, &config) {
            eprintln!(
                "warning: failed to write {}: {error}",
                config_path.display()
            );
        }
    }

    let configured_font = config.settings.font_path.trim();
    let font_path = if configured_font.is_empty() {
        None
    } else {
        Some(PathBuf::from(configured_font))
    };
    let mut fonts = match font_path.as_deref() {
        Some(path) => ui::load_fonts_from_path(Some(path)).or_else(|error| {
            eprintln!("warning: {error}; falling back to bundled editor font");
            ui::load_fonts()
        })?,
        None => ui::load_fonts()?,
    };
    let mut editor =
        EditorApp::new_with_config_path(project_root, scene_path, scene, config, config_path);

    // When set, render a single frame and exit. Used for headless smoke testing.
    // If the value names a `.png` path, the frame is also written there.
    let smoke_png: Option<PathBuf> = smoke_var
        .map(PathBuf::from)
        .filter(|p| p.extension().is_some_and(|e| e == "png"));
    if !smoke_test {
        editor.start_update_check();
    }

    let event_loop = trackpad::event_loop();
    let window = editor_window_builder()
        .with_title(editor.title())
        .with_inner_size(LogicalSize::new(WINDOW_W, WINDOW_H))
        .with_min_inner_size(LogicalSize::new(640.0, 420.0))
        .build(&event_loop)
        .map_err(|e| format!("failed to create editor window: {e}"))?;
    #[cfg(target_os = "macos")]
    prepare_mac_app(&window);

    theme::system::window_says(window.theme());
    let window=Arc::new(window);
    let mut surface=EditorSurface::new(&event_loop,window.clone());
    let mut frame_buffer = EditorFrameBuffer::default();


    let mut detached_widgets = Vec::<DetachedWidgetWindow>::new();
    let mut input = PendingInput::default();
    let mut last_title = editor.title();
    let mut pacer = FramePacer::new(Instant::now());
    let mut next_auxiliary_frame = Instant::now();
    let mut window_focused = true;
    let mut mouse_captured = false;
    window.request_redraw();
    // A plugin's process said something for its window.
    let news = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (told, proxy) = (news.clone(), Mutex::new(event_loop.create_proxy()));
    app::plugin_panel::set_wake(move || {
        if !told.swap(true, std::sync::atomic::Ordering::Relaxed)
            && let Ok(proxy) = proxy.lock()
        {
            let _ = proxy.send_event(());
        }
    });

    event_loop.run(move |event, target, control_flow| {
        *control_flow = ControlFlow::Wait;
        #[cfg(target_os = "macos")]
        if matches!(event, Event::NewEvents(winit::event::StartCause::Init)) {
            crate::macos::set_dock_icon(crate::desktop_icon::LOGO_PNG);
        }

        if let Event::NewEvents(_) = event {
            if editor.poll_run() {
                window.request_redraw();
            }
            if editor.poll_build() {
                window.request_redraw();
            }
            if editor.poll_update_check() {
                window.request_redraw();
            }
        }

        match event {
            Event::WindowEvent { window_id, event }
                if detached_widgets
                    .iter()
                    .any(|widget| widget.window.id() == window_id) =>
            {
                if let Some(widget) = detached_widgets
                    .iter_mut()
                    .find(|widget| widget.window.id() == window_id)
                {
                    handle_detached_widget_event(event, widget, &mut editor);
                }
                pacer.wake(Instant::now());
                window.request_redraw();
                for widget in &detached_widgets {
                    widget.window.request_redraw();
                }
            }
            Event::WindowEvent { window_id, event } if window_id == window.id() => {
                pacer.wake(Instant::now());
                match event {
                    WindowEvent::CloseRequested => {
                        if editor.request_close() {
                            editor.flush_config();
                            *control_flow = ControlFlow::Exit;
                        } else {
                            // A save-confirmation dialog was opened; stay running.
                            window.request_redraw();
                        }
                    }
                    WindowEvent::ModifiersChanged(state) => {
                        input.ctrl = state.ctrl() || state.logo();
                        input.shift = state.shift();
                        input.alt = state.alt();
                    }
                    WindowEvent::CursorMoved { position, .. } => {
                        let display_scale = window.scale_factor().max(1.0);
                        let x = (position.x / display_scale) as f32;
                        let y = (position.y / display_scale) as f32;
                        if mouse_captured {
                            // The pointer stays where it was over the game.
                            input.locked_motion.cursor_moved(x, y);
                        } else {
                            input.mouse_x = x;
                            input.mouse_y = y;
                        }
                        if input.right_down {
                            let dx = input.mouse_x - input.right_press_x;
                            let dy = input.mouse_y - input.right_press_y;
                            input.right_dragged |= dx * dx + dy * dy > 9.0;
                        }
                    }
                    WindowEvent::MouseInput { state, button, .. } => {
                        let pressed = state == ElementState::Pressed;
                        match button {
                            MouseButton::Left => {
                                input.mouse_down = pressed;
                                if pressed {
                                    input.press_left();
                                }
                            }
                            MouseButton::Right => {
                                if !pressed && input.right_down {
                                    input.right_released = true;
                                }
                                input.right_down = pressed;
                                if pressed {
                                    input.right_pressed = true;
                                    input.right_dragged = false;
                                    input.right_press_x = input.mouse_x;
                                    input.right_press_y = input.mouse_y;
                                }
                            }
                            MouseButton::Middle => {
                                input.middle_down = pressed;
                                if pressed {
                                    input.middle_pressed = true;
                                }
                            }
                            // Side buttons report different codes across mice and
                            // platforms; accept the common back/forward values.
                            MouseButton::Other(1 | 8) => {
                                if pressed {
                                    input.back_pressed = true;
                                }
                            }
                            MouseButton::Other(2 | 9) => {
                                if pressed {
                                    input.forward_pressed = true;
                                }
                            }
                            _ => {}
                        }
                    }
                    WindowEvent::MouseWheel { delta, .. } => {
                        input.turn_wheel(delta, &window);
                    }
                    WindowEvent::TouchpadMagnify { delta, .. } => input.trackpad.magnify(delta),
                    WindowEvent::ReceivedCharacter(ch) => {
                        if !ch.is_control() {
                            input.typed.push(ch);
                        }
                    }
                    WindowEvent::KeyboardInput {
                        input:
                            KeyboardInput {
                                virtual_keycode: Some(key),
                                state,
                                ..
                            },
                        ..
                    } => {
                        let pressed = state == ElementState::Pressed;
                        if let Some(name) = crate::virtual_key_name(key) {
                            if pressed {
                                input.runtime_keys_down.insert(name.to_string());
                            } else {
                                input.runtime_keys_down.remove(name);
                            }
                        }
                        match key {
                            VirtualKeyCode::W => input.key_w = pressed,
                            VirtualKeyCode::A => input.key_a = pressed,
                            VirtualKeyCode::S => input.key_s = pressed,
                            VirtualKeyCode::D => input.key_d = pressed,
                            VirtualKeyCode::Q => input.key_q = pressed,
                            VirtualKeyCode::E => input.key_e = pressed,
                            _ => {}
                        }
                        if pressed
                            && input.right_down
                            && matches!(
                                key,
                                VirtualKeyCode::W
                                    | VirtualKeyCode::A
                                    | VirtualKeyCode::S
                                    | VirtualKeyCode::D
                                    | VirtualKeyCode::Q
                                    | VirtualKeyCode::E
                            )
                        {
                            input.right_dragged = true;
                        }
                        if pressed {
                            match key {
                                VirtualKeyCode::Back => input.backspace = true,
                                VirtualKeyCode::Delete => input.delete = true,
                                VirtualKeyCode::Return | VirtualKeyCode::NumpadEnter => {
                                    input.enter = true
                                }
                                VirtualKeyCode::Escape => input.escape = true,
                                VirtualKeyCode::C if input.ctrl => input.copy = true,
                                VirtualKeyCode::V if input.ctrl => input.paste = true,
                                VirtualKeyCode::X if input.ctrl => input.cut = true,
                                VirtualKeyCode::S if input.ctrl => input.save = true,
                                VirtualKeyCode::D if input.ctrl => input.duplicate = true,
                                VirtualKeyCode::Y if input.ctrl => input.redo = true,
                                VirtualKeyCode::Z if input.ctrl && input.shift => input.redo = true,
                                VirtualKeyCode::Z if input.ctrl => input.undo = true,
                                VirtualKeyCode::A if input.ctrl && input.shift => {
                                    input.invert_selection = true
                                }
                                VirtualKeyCode::A if input.ctrl => input.select_all = true,
                                VirtualKeyCode::G if input.ctrl && input.shift => {
                                    input.unparent_selection = true
                                }
                                VirtualKeyCode::G if input.ctrl => input.group_selection = true,
                                VirtualKeyCode::Key1 if input.ctrl => input.tool_shortcut = 1,
                                VirtualKeyCode::Key2 if input.ctrl => input.tool_shortcut = 2,
                                VirtualKeyCode::Key3 if input.ctrl => input.tool_shortcut = 3,
                                VirtualKeyCode::Key4 if input.ctrl => input.tool_shortcut = 4,
                                VirtualKeyCode::R if input.ctrl => input.command_key = 'r',
                                VirtualKeyCode::T if input.ctrl => input.command_key = 't',
                                VirtualKeyCode::L if input.ctrl => input.command_key = 'l',
                                VirtualKeyCode::E if input.ctrl => input.command_key = 'e',
                                VirtualKeyCode::F1 => input.command_key = '?',
                                VirtualKeyCode::F5 if input.shift => input.command_key = 's',
                                VirtualKeyCode::F5 => input.command_key = 'p',
                                VirtualKeyCode::H if input.shift => input.show_all = true,
                                VirtualKeyCode::H => input.hide_selection = true,
                                VirtualKeyCode::L if input.shift => input.unlock_all = true,
                                VirtualKeyCode::L => input.lock_selection = true,
                                VirtualKeyCode::Home => {
                                    input.home = true;
                                    input.frame_all = true;
                                }
                                VirtualKeyCode::End => input.end = true,
                                VirtualKeyCode::Tab => input.tab = true,
                                VirtualKeyCode::Space if input.shift => input.maximize_view = true,
                                VirtualKeyCode::G => input.toggle_grid = true,
                                VirtualKeyCode::S if input.shift => input.toggle_snap = true,
                                VirtualKeyCode::F2 => input.rename = true,
                                VirtualKeyCode::F => input.focus_selection = true,
                                VirtualKeyCode::Key0 | VirtualKeyCode::Numpad0 => {
                                    input.reset_view = true
                                }
                                VirtualKeyCode::Left => {
                                    input.left = true;
                                    input.nudge_x = -1.0;
                                }
                                VirtualKeyCode::Right => {
                                    input.right = true;
                                    input.nudge_x = 1.0;
                                }
                                VirtualKeyCode::Up => input.nudge_y = -1.0,
                                VirtualKeyCode::Down => input.nudge_y = 1.0,
                                _ => {}
                            }
                        }
                    }
                    WindowEvent::Focused(true) => {
                        window_focused = true;
                        theme::system::refresh();
                        window.request_redraw();
                    }
                    WindowEvent::ThemeChanged(theme) => {
                        theme::system::window_says(Some(theme));
                        window.request_redraw();
                    }
                    WindowEvent::Focused(false) => {
                        window_focused = false;
                        input.runtime_keys_down.clear();
                        input.mouse_down = false;
                        input.middle_down = false;
                        input.right_down = false;
                        input.key_w = false;
                        input.key_a = false;
                        input.key_s = false;
                        input.key_d = false;
                        input.key_q = false;
                        input.key_e = false;
                    }
                    WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                        window.request_redraw()
                    }
                    _ => {}
                }
                // The capped cadence below consumes retained input and refreshes
                // shared detached views. Avoid issuing one software redraw per
                // raw mouse-motion event; high-polling-rate mice can otherwise
                // render hundreds of full editor frames per second while a
                // button is held.
            }
            Event::DeviceEvent {
                event: DeviceEvent::MouseMotion { delta },
                ..
            } if mouse_captured => {
                pacer.wake(Instant::now());
                input.locked_motion.device_moved(delta.0 as f32, delta.1 as f32);
            }
            Event::UserEvent(()) => {
                news.store(false, std::sync::atomic::Ordering::Relaxed);
                pacer.wake(Instant::now());
                window.request_redraw();
            }
            Event::MainEventsCleared if !smoke_test => {
                let capture = window_focused && editor.wants_mouse_locked();
                if capture != mouse_captured {
                    mouse_captured = capture;
                    input.locked_motion = LockedMotion::default();
                    if let Err(error) = crate::grab_cursor(&window, capture) {
                        eprintln!("warning: could not lock or release the cursor: {error}");
                    }
                    window.set_cursor_visible(!capture);
                }
                let now = Instant::now();
                if pacer.due(now) {
                    window.request_redraw();
                }
                // Detached tools do not need the full scene viewport's
                // cadence, so several of them don't compete with it.
                if now >= next_auxiliary_frame {
                    for widget in &detached_widgets {
                        widget.window.request_redraw();
                    }
                    next_auxiliary_frame = advance_capped_deadline(
                        next_auxiliary_frame,
                        now,
                        if pacer.busy(now) {
                            AUXILIARY_FRAME_INTERVAL
                        } else {
                            AUXILIARY_IDLE_INTERVAL
                        },
                    );
                }
            }
            Event::RedrawRequested(id)
                if detached_widgets
                    .iter()
                    .any(|widget| widget.window.id() == id) =>
            {
                if let Some(widget) = detached_widgets
                    .iter_mut()
                    .find(|widget| widget.window.id() == id)
                {
                    if let Err(error) = redraw_detached_widget(widget, &mut editor, &fonts) {
                        eprintln!("detached widget render error: {error}");
                    }
                }
            }
            Event::RedrawRequested(id) if id == window.id() => {
                let frame_started = Instant::now();
                let shot = if smoke_test {
                    smoke_png.as_deref()
                } else {
                    None
                };
                let animating = match redraw(
                    &window,
                    &mut surface,
                    &mut frame_buffer,
                    &mut editor,
                    &mut input,
                    &fonts,
                    shot,
                ) {
                    Ok(animating) => animating,
                    Err(error) => {
                        eprintln!("editor render error: {error}");
                        *control_flow = ControlFlow::Exit;
                        return;
                    }
                };
                if let Some(path) = editor.take_font_reload_request() {
                    let next_fonts = if path.is_empty() {
                        ui::load_fonts()
                    } else {
                        ui::load_fonts_from_path(Some(Path::new(&path)))
                    };
                    match next_fonts {
                        Ok(next_fonts) => {
                            fonts = next_fonts;
                            window.request_redraw();
                            for widget in &detached_widgets {
                                widget.window.request_redraw();
                            }
                        }
                        Err(error) => eprintln!("warning: editor font reload failed: {error}"),
                    }
                }
                editor.flush_config();
                if editor.should_quit() {
                    editor.flush_config();
                    *control_flow = ControlFlow::Exit;
                    return;
                }
                let title = editor.title();
                if title != last_title {
                    window.set_title(&title);
                    last_title = title;
                }
                if smoke_test {
                    *control_flow = ControlFlow::Exit;
                } else {
                    // Input-triggered redraws are allowed for responsiveness,
                    // but restart the timer so continuous rendering cannot
                    // immediately request a second frame and busy-spin.
                    pacer.follow_display(&window, editor.frame_limit());
                    let active = animating || input.held() || editor.run_pending();
                    pacer.drawn(frame_started, Instant::now(), active);
                }
            }
            _ => {}
        }

        if *control_flow != ControlFlow::Exit
            && sync_detached_widgets(target, &surface, &mut detached_widgets, &mut editor)
        {
            window.request_redraw();
        }

        if *control_flow != ControlFlow::Exit {
            // `WaitUntil` lets the OS put the editor to sleep between frames;
            // MainEventsCleared requests one redraw when the deadline arrives.
            // Background work is polled by the same cadence (and never later
            // than the previous 250 ms polling interval).
            let mut wake = pacer.next_frame().min(next_auxiliary_frame);
            if editor.run_pending() || editor.work_pending() {
                wake = wake.min(Instant::now() + BACKGROUND_POLL_INTERVAL);
            }
            *control_flow = ControlFlow::WaitUntil(wake);
        }
    });
}

/// How far the mouse moved while the game preview holds the cursor.
#[derive(Default)]
struct LockedMotion {
    delta: [f32; 2],
    /// The delta comes from the device. Cursor positions, which stop or stick
    /// to the window's edge, only count while there is nothing better.
    raw: bool,
    cursor: Option<[f32; 2]>,
}

impl LockedMotion {
    fn device_moved(&mut self, dx: f32, dy: f32) {
        if !self.raw {
            self.raw = true;
            self.delta = [0.0; 2];
        }
        self.delta[0] += dx;
        self.delta[1] += dy;
    }

    fn cursor_moved(&mut self, x: f32, y: f32) {
        if let Some([last_x, last_y]) = self.cursor.replace([x, y])
            && !self.raw
        {
            self.delta[0] += x - last_x;
            self.delta[1] += y - last_y;
        }
    }

    fn take(&mut self) -> [f32; 2] {
        self.raw = false;
        std::mem::take(&mut self.delta)
    }
}

/// Retained input that survives between redraws, drained into a [`FrameInput`].
struct PendingInput {
    mouse_x: f32,
    mouse_y: f32,
    mouse_down: bool,
    mouse_pressed: bool,
    middle_down: bool,
    middle_pressed: bool,
    right_down: bool,
    right_pressed: bool,
    right_released: bool,
    right_dragged: bool,
    right_press_x: f32,
    right_press_y: f32,
    back_pressed: bool,
    forward_pressed: bool,
    double_click: bool,
    scroll: f32,
    wheel: ui::Wheel,
    /// Sideways wheel steps, for games.
    wheel_x: f32,
    trackpad: trackpad::Trackpad,
    typed: String,
    backspace: bool,
    enter: bool,
    escape: bool,
    delete: bool,
    left: bool,
    right: bool,
    home: bool,
    end: bool,
    tab: bool,
    ctrl: bool,
    shift: bool,
    alt: bool,
    copy: bool,
    paste: bool,
    cut: bool,
    save: bool,
    duplicate: bool,
    undo: bool,
    redo: bool,
    select_all: bool,
    invert_selection: bool,
    group_selection: bool,
    unparent_selection: bool,
    hide_selection: bool,
    show_all: bool,
    lock_selection: bool,
    unlock_all: bool,
    frame_all: bool,
    maximize_view: bool,
    toggle_grid: bool,
    toggle_snap: bool,
    tool_shortcut: u8,
    command_key: char,
    focus_selection: bool,
    rename: bool,
    reset_view: bool,
    nudge_x: f32,
    nudge_y: f32,
    key_w: bool,
    key_a: bool,
    key_s: bool,
    key_d: bool,
    key_q: bool,
    key_e: bool,
    runtime_keys_down: BTreeSet<String>,
    locked_motion: LockedMotion,
    last_click: Instant,
    last_click_x: f32,
    last_click_y: f32,
}

impl PendingInput {
    /// The left button went down, maybe for the second time in a row.
    fn press_left(&mut self) {
        self.mouse_pressed = true;
        let now = Instant::now();
        self.double_click |= now.duration_since(self.last_click) < Duration::from_millis(400)
            && (self.mouse_x - self.last_click_x).abs() < 4.0
            && (self.mouse_y - self.last_click_y).abs() < 4.0;
        self.last_click = now;
        self.last_click_x = self.mouse_x;
        self.last_click_y = self.mouse_y;
    }
}

impl Default for PendingInput {
    fn default() -> Self {
        Self {
            mouse_x: 0.0,
            mouse_y: 0.0,
            mouse_down: false,
            mouse_pressed: false,
            middle_down: false,
            middle_pressed: false,
            right_down: false,
            right_pressed: false,
            right_released: false,
            right_dragged: false,
            right_press_x: 0.0,
            right_press_y: 0.0,
            back_pressed: false,
            forward_pressed: false,
            double_click: false,
            scroll: 0.0,
            wheel: ui::Wheel::default(),
            wheel_x: 0.0,
            trackpad: trackpad::Trackpad::default(),
            typed: String::new(),
            backspace: false,
            enter: false,
            escape: false,
            delete: false,
            left: false,
            right: false,
            home: false,
            end: false,
            tab: false,
            ctrl: false,
            shift: false,
            alt: false,
            copy: false,
            paste: false,
            cut: false,
            save: false,
            duplicate: false,
            undo: false,
            redo: false,
            select_all: false,
            invert_selection: false,
            group_selection: false,
            unparent_selection: false,
            hide_selection: false,
            show_all: false,
            lock_selection: false,
            unlock_all: false,
            frame_all: false,
            maximize_view: false,
            toggle_grid: false,
            toggle_snap: false,
            tool_shortcut: 0,
            command_key: '\0',
            focus_selection: false,
            rename: false,
            reset_view: false,
            nudge_x: 0.0,
            nudge_y: 0.0,
            key_w: false,
            key_a: false,
            key_s: false,
            key_d: false,
            key_q: false,
            key_e: false,
            runtime_keys_down: BTreeSet::new(),
            locked_motion: LockedMotion::default(),
            last_click: Instant::now() - Duration::from_secs(10),
            last_click_x: 0.0,
            last_click_y: 0.0,
        }
    }
}

impl PendingInput {
    /// A mouse button or a camera key is down, so the view may be moving.
    fn held(&self) -> bool {
        self.mouse_down
            || self.middle_down
            || self.right_down
            || self.key_w
            || self.key_a
            || self.key_s
            || self.key_d
            || self.key_q
            || self.key_e
    }

    fn turn_wheel(&mut self, delta: MouseScrollDelta, window: &Window) {
        if self.trackpad.pinched_wheel(delta)
            || self.trackpad.scroll(delta, window.scale_factor(), self.ctrl, Instant::now())
        {
            return;
        }
        if let MouseScrollDelta::LineDelta(x, y) = delta {
            self.wheel.turn(y);
            self.wheel_x += x;
        }
    }

    /// Build the frame's input snapshot and clear the one-shot edge events.
    fn take_frame(&mut self) -> FrameInput {
        let (glide, steps) = self.wheel.take();
        let mut frame = FrameInput {
            mouse_x: self.mouse_x,
            mouse_y: self.mouse_y,
            mouse_pressed: self.mouse_pressed,
            mouse_down: self.mouse_down,
            double_click: self.double_click,
            right_pressed: self.right_pressed,
            right_down: self.right_down,
            right_released: self.right_released,
            right_dragged: self.right_dragged,
            middle_down: self.middle_down,
            middle_pressed: self.middle_pressed,
            back_pressed: self.back_pressed,
            forward_pressed: self.forward_pressed,
            scroll: self.scroll + glide,
            wheel: [std::mem::take(&mut self.wheel_x), self.scroll + steps],
            trackpad: [0.0; 2],
            trackpad_zooms: false,
            pinch: 0.0,
            scroll_gliding: self.wheel.gliding(),
            typed: std::mem::take(&mut self.typed),
            backspace: self.backspace,
            enter: self.enter,
            escape: self.escape,
            delete: self.delete,
            left: self.left,
            right: self.right,
            home: self.home,
            end: self.end,
            tab: self.tab,
            copy: self.copy,
            paste: self.paste,
            cut: self.cut,
            save: self.save,
            duplicate: self.duplicate,
            undo: self.undo,
            redo: self.redo,
            select_all: self.select_all,
            invert_selection: self.invert_selection,
            group_selection: self.group_selection,
            unparent_selection: self.unparent_selection,
            hide_selection: self.hide_selection,
            show_all: self.show_all,
            lock_selection: self.lock_selection,
            unlock_all: self.unlock_all,
            frame_all: self.frame_all,
            maximize_view: self.maximize_view,
            toggle_grid: self.toggle_grid,
            toggle_snap: self.toggle_snap,
            tool_shortcut: self.tool_shortcut,
            command_key: self.command_key,
            ctrl: self.ctrl,
            shift: self.shift,
            alt: self.alt,
            focus_selection: self.focus_selection,
            rename: self.rename,
            reset_view: self.reset_view,
            nudge_x: self.nudge_x,
            nudge_y: self.nudge_y,
            nudge_big: self.shift,
            key_w: self.key_w,
            key_a: self.key_a,
            key_s: self.key_s,
            key_d: self.key_d,
            key_q: self.key_q,
            key_e: self.key_e,
            runtime_keys_down: self.runtime_keys_down.iter().cloned().collect(),
            locked_motion: self.locked_motion.take(),
            display_scale: 1.0,
        };
        self.trackpad.drain_into(&mut frame);
        self.mouse_pressed = false;
        self.middle_pressed = false;
        self.right_pressed = false;
        self.right_released = false;
        if frame.right_released {
            self.right_dragged = false;
        }
        self.back_pressed = false;
        self.forward_pressed = false;
        self.double_click = false;
        self.scroll = 0.0;
        self.backspace = false;
        self.enter = false;
        self.escape = false;
        self.delete = false;
        self.left = false;
        self.right = false;
        self.home = false;
        self.tab = false;
        self.end = false;
        self.copy = false;
        self.paste = false;
        self.cut = false;
        self.save = false;
        self.duplicate = false;
        self.undo = false;
        self.redo = false;
        self.select_all = false;
        self.invert_selection = false;
        self.group_selection = false;
        self.unparent_selection = false;
        self.hide_selection = false;
        self.show_all = false;
        self.lock_selection = false;
        self.unlock_all = false;
        self.frame_all = false;
        self.maximize_view = false;
        self.toggle_grid = false;
        self.toggle_snap = false;
        self.tool_shortcut = 0;
        self.command_key = '\0';
        self.focus_selection = false;
        self.rename = false;
        self.reset_view = false;
        self.nudge_x = 0.0;
        self.nudge_y = 0.0;
        frame
    }
}

struct DetachedWidgetWindow {
    widget: EditorWidget,
    window: Arc<Window>,
    surface: EditorSurface,
    frame_buffer: EditorFrameBuffer,
    input: PendingInput,
    /// What is typed in it, unless that is shared with the editor's window.
    own_input: Option<docs::InputState>,
    title: String,
}

fn create_detached_widget(
    event_loop: &EventLoopWindowTarget<()>,
    editor_surface: &EditorSurface,
    widget: EditorWidget,
    title: &str,
    (width, height): (f32, f32),
) -> Result<DetachedWidgetWindow, String> {
    let builder = editor_window_builder().with_title(title);
    let builder = if widget == EditorWidget::Docs {
        builder
            .with_inner_size(LogicalSize::new(1000.0, 720.0))
            .with_min_inner_size(LogicalSize::new(650.0, 420.0))
    } else {
        builder
            .with_inner_size(LogicalSize::new(width, height))
            .with_min_inner_size(LogicalSize::new(200.0, 200.0))
    };
    let window = builder
        .build(event_loop)
        .map_err(|e| format!("failed to create detached widget window: {e}"))?;
    let window = Arc::new(window);
    let surface = editor_surface.auxiliary(window.clone());
    window.focus_window();
    window.request_redraw();
    Ok(DetachedWidgetWindow {
        widget,
        window,
        surface,
        frame_buffer: EditorFrameBuffer::default(),
        input: PendingInput::default(),
        own_input: matches!(widget, EditorWidget::Docs | EditorWidget::Plugin(_))
            .then(docs::InputState::default),
        title: title.to_owned(),
    })
}

fn sync_detached_widgets(
    target: &EventLoopWindowTarget<()>,
    editor_surface: &EditorSurface,
    windows: &mut Vec<DetachedWidgetWindow>,
    editor: &mut EditorApp,
) -> bool {
    // Wayland cannot hide a native window with set_visible. Drop its surface
    // and window when docking, then create a fresh window on the next undock.
    let previous_count = windows.len();
    windows.retain(|window| editor.widget_undocked(window.widget));
    let mut changed = windows.len() != previous_count;
    let plugins = editor.open_plugin_panels().into_iter().map(EditorWidget::Plugin);
    let fixed = [
        EditorWidget::Hierarchy,
        EditorWidget::Inspector,
        EditorWidget::Project,
        EditorWidget::Docs,
    ];
    for widget in fixed.into_iter().chain(plugins) {
        if editor.widget_undocked(widget) && !windows.iter().any(|window| window.widget == widget) {
            match create_detached_widget(
                target,
                editor_surface,
                widget,
                editor.widget_title(widget),
                editor.widget_window_size(widget),
            ) {
                Ok(window) => windows.push(window),
                Err(error) => {
                    editor.close_detached_widget(widget);
                    eprintln!("{error}");
                }
            }
            changed = true;
        }
    }
    for window in windows.iter_mut() {
        let EditorWidget::Plugin(id) = window.widget else {
            continue;
        };
        if editor.take_plugin_panel_raise(id) {
            window.window.set_minimized(false);
            window.window.focus_window();
        }
        let title = editor.widget_title(window.widget);
        if window.title != title {
            window.window.set_title(title);
            window.title = title.to_owned();
        }
    }
    changed
}

fn handle_detached_widget_event(
    event: WindowEvent,
    widget: &mut DetachedWidgetWindow,
    editor: &mut EditorApp,
) {
    match event {
        WindowEvent::CloseRequested => {
            editor.close_detached_widget(widget.widget);
        }
        WindowEvent::ModifiersChanged(state) => {
            widget.input.ctrl = state.ctrl() || state.logo();
            widget.input.shift = state.shift();
            widget.input.alt = state.alt();
        }
        WindowEvent::CursorMoved { position, .. } => {
            let display_scale = widget.window.scale_factor().max(1.0);
            widget.input.mouse_x = (position.x / display_scale) as f32;
            widget.input.mouse_y = (position.y / display_scale) as f32;
            if widget.input.right_down {
                let dx = widget.input.mouse_x - widget.input.right_press_x;
                let dy = widget.input.mouse_y - widget.input.right_press_y;
                widget.input.right_dragged |= dx * dx + dy * dy > 9.0;
            }
            widget.window.request_redraw();
        }
        WindowEvent::MouseInput { state, button, .. } => {
            let pressed = state == ElementState::Pressed;
            match button {
                MouseButton::Left => {
                    widget.input.mouse_down = pressed;
                    if pressed {
                        widget.input.press_left();
                    }
                }
                MouseButton::Right => {
                    if !pressed && widget.input.right_down {
                        widget.input.right_released = true;
                    }
                    widget.input.right_down = pressed;
                    if pressed {
                        widget.input.right_pressed = true;
                        widget.input.right_dragged = false;
                        widget.input.right_press_x = widget.input.mouse_x;
                        widget.input.right_press_y = widget.input.mouse_y;
                    }
                }
                MouseButton::Middle => {
                    widget.input.middle_down = pressed;
                    if pressed {
                        widget.input.middle_pressed = true;
                    }
                }
                _ => {}
            }
            widget.window.request_redraw();
        }
        WindowEvent::MouseWheel { delta, .. } => {
            widget.input.turn_wheel(delta, &widget.window);
            widget.window.request_redraw();
        }
        WindowEvent::ReceivedCharacter(ch) => {
            if !ch.is_control() {
                widget.input.typed.push(ch);
                widget.window.request_redraw();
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
                VirtualKeyCode::F if widget.widget == EditorWidget::Docs && widget.input.ctrl => {
                    widget.input.focus_selection = true;
                }
                VirtualKeyCode::Up => widget.input.nudge_y = -1.0,
                VirtualKeyCode::Down => widget.input.nudge_y = 1.0,
                VirtualKeyCode::PageUp if widget.widget == EditorWidget::Docs => widget.input.nudge_y = -10.0,
                VirtualKeyCode::PageDown if widget.widget == EditorWidget::Docs => widget.input.nudge_y = 10.0,
                VirtualKeyCode::Back => widget.input.backspace = true,
                VirtualKeyCode::Delete => widget.input.delete = true,
                VirtualKeyCode::Return | VirtualKeyCode::NumpadEnter => widget.input.enter = true,
                VirtualKeyCode::Escape => widget.input.escape = true,
                VirtualKeyCode::C if widget.input.ctrl => widget.input.copy = true,
                VirtualKeyCode::V if widget.input.ctrl => widget.input.paste = true,
                VirtualKeyCode::X if widget.input.ctrl => widget.input.cut = true,
                VirtualKeyCode::A if widget.input.ctrl => widget.input.select_all = true,
                VirtualKeyCode::Left => widget.input.left = true,
                VirtualKeyCode::Right => widget.input.right = true,
                VirtualKeyCode::Tab => widget.input.tab = true,
                VirtualKeyCode::Home => widget.input.home = true,
                VirtualKeyCode::End => widget.input.end = true,
                _ => {}
            }
            widget.window.request_redraw();
        }
        WindowEvent::Resized(size) => {
            let size = size.to_logical::<f32>(widget.window.scale_factor().max(1.0));
            // A maximized window opens at its normal size the next time.
            if !widget.window.is_maximized() {
                editor.widget_window_resized(widget.widget, size.width, size.height);
            }
            widget.window.request_redraw()
        }
        WindowEvent::ScaleFactorChanged { .. } => widget.window.request_redraw(),
        _ => {}
    }
}

fn redraw_detached_widget(
    widget: &mut DetachedWidgetWindow,
    editor: &mut EditorApp,
    fonts: &Fonts,
) -> Result<(), String> {
    let size=widget.window.inner_size();
    if size.width==0 || size.height==0 { return Ok(()); }
    let (physical_width, physical_height, logical_width, logical_height) =
        editor_surface_dimensions(&widget.window);
    let painter=widget.surface.painter(&mut widget.frame_buffer,logical_width,logical_height,fonts.clone())?;
    let mut frame_input = widget.input.take_frame();
    frame_input.display_scale = 1.0;
    if let Some(own_input) = widget.own_input.as_mut() {
        own_input.frame(painter, frame_input, editor.theme(), |ui| {
            editor.frame_detached_widget(ui, widget.widget);
        });
    } else {
        let mut ctx = Ui::new(
            painter,
            frame_input,
            editor.theme(),
            editor.take_focus(),
            editor.take_edit_buffer(),
            editor.take_edit_cursor(),
            editor.take_edit_selection_anchor(),
            editor.take_pointer_capture(),
        );
        editor.frame_detached_widget(&mut ctx, widget.widget);
        let (focus, edit_buffer, edit_cursor, edit_selection_anchor, pointer_capture) =
            ctx.into_focus_state();
        editor.set_focus(
            focus,
            edit_buffer,
            edit_cursor,
            edit_selection_anchor,
            pointer_capture,
        );
    }
    present_editor_frame(
        &mut widget.surface,
        &mut widget.frame_buffer,
        logical_width,
        logical_height,
        physical_width,
        physical_height,
        None,
    )?;
    Ok(())
}

/// Draw the editor. Returns whether it is in the middle of an animation.
fn redraw(
    window: &winit::window::Window,
    surface: &mut EditorSurface,
    frame_buffer: &mut EditorFrameBuffer,
    editor: &mut EditorApp,
    input: &mut PendingInput,
    fonts: &Fonts,
    screenshot: Option<&Path>,
) -> Result<bool, String> {
    let size=window.inner_size();
    if size.width==0 || size.height==0 { return Ok(false); }
    let (physical_width, physical_height, logical_width, logical_height) =
        editor_surface_dimensions(window);
    let painter=surface.painter(frame_buffer,logical_width,logical_height,fonts.clone())?;
    let mut frame_input = input.take_frame();
    frame_input.display_scale = 1.0;
    let theme = editor.theme();
    let mut ctx = Ui::new(
        painter,
        frame_input,
        theme,
        editor.take_focus(),
        editor.take_edit_buffer(),
        editor.take_edit_cursor(),
        editor.take_edit_selection_anchor(),
        editor.take_pointer_capture(),
    );
    editor.frame(&mut ctx);
    window.set_cursor_icon(editor.cursor_icon());
    let animating = ctx.wants_redraw;
    let (focus, edit_buffer, edit_cursor, edit_selection_anchor, pointer_capture) =
        ctx.into_focus_state();
    editor.set_focus(
        focus,
        edit_buffer,
        edit_cursor,
        edit_selection_anchor,
        pointer_capture,
    );

    present_editor_frame(
        surface,
        frame_buffer,
        logical_width,
        logical_height,
        physical_width,
        physical_height,
        screenshot,
    )?;

    Ok(animating)
}

/// Convert the presented `0x00RRGGBB` framebuffer to a PNG for smoke testing.
fn save_screenshot(buffer: &[u32], width: u32, height: u32, path: &Path) {
    let mut img = image::RgbaImage::new(width, height);
    for (i, pixel) in buffer.iter().enumerate() {
        let x = (i as u32) % width;
        let y = (i as u32) / width;
        if y >= height {
            break;
        }
        let r = ((pixel >> 16) & 0xff) as u8;
        let g = ((pixel >> 8) & 0xff) as u8;
        let b = (pixel & 0xff) as u8;
        img.put_pixel(x, y, image::Rgba([r, g, b, 255]));
    }
    if let Err(error) = img.save(path) {
        eprintln!(
            "warning: failed to write screenshot {}: {error}",
            path.display()
        );
    }
}

fn load_or_default(scene_path: &Path, project_kind: SceneKind) -> Scene {
    if scene_path.exists() {
        match Scene::load(scene_path) {
            Ok(scene) => return scene,
            Err(error) => {
                eprintln!("warning: failed to load {}: {error}", scene_path.display());
            }
        }
    }
    Scene::new_starter(project_kind)
}

#[cfg(test)]
mod high_dpi_tests {
    use super::*;

    #[test]
    fn editor_uses_logical_pixels_at_high_dpi() {
        assert_eq!(logical_editor_dimensions(2560, 1520, 2.0), (1280, 760));
        assert_eq!(logical_editor_dimensions(1920, 1080, 1.5), (1280, 720));
        assert_eq!(logical_editor_dimensions(0, 0, f64::NAN), (1, 1));
    }

    #[test]
    fn editor_frame_blit_expands_without_gaps() {
        let source = [0x0011_2233, 0x0044_5566, 0x0077_8899, 0x00aa_bbcc];
        let mut destination = [0; 16];
        blit_editor_frame(&source, 2, 2, &mut destination, 4, 4);
        let top = [source[0], source[0], source[1], source[1]];
        let bottom = [source[2], source[2], source[3], source[3]];
        assert_eq!(&destination[0..4], &top);
        assert_eq!(&destination[4..8], &top);
        assert_eq!(&destination[8..12], &bottom);
        assert_eq!(&destination[12..16], &bottom);
    }

    #[test]
    fn a_replaced_program_is_found_again() {
        let path = std::env::temp_dir().join(format!("neolove-replaced-{}", std::process::id()));
        let deleted = PathBuf::from(format!("{} (deleted)", path.display()));
        assert_eq!(replaced_executable(deleted.clone()), deleted, "nothing took its place");
        std::fs::write(&path, "").unwrap();
        assert_eq!(replaced_executable(deleted), path);
        assert_eq!(replaced_executable(path.clone()), path);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn detached_panels_keep_their_cadence_and_skip_catch_up_spins() {
        let now = Instant::now();
        let interval = AUXILIARY_FRAME_INTERVAL;
        let future = now + Duration::from_millis(8);
        assert_eq!(advance_capped_deadline(future, now, interval), future);
        let overdue = now - Duration::from_secs(2);
        assert_eq!(advance_capped_deadline(overdue, now, interval), now + interval);
    }
}

#[cfg(all(test, feature = "vulkan", target_os = "linux"))]
mod detached_window_tests {
    use super::*;
    use winit::event_loop::EventLoopBuilder;
    use winit::platform::run_return::EventLoopExtRunReturn;
    use winit::platform::wayland::EventLoopBuilderExtWayland;
    use winit::platform::x11::EventLoopBuilderExtX11;

    #[test]
    #[ignore = "requires a graphical session and a Vulkan device"]
    fn closing_a_detached_widget_keeps_the_editor_surface_rendering() {
        let mut builder = EventLoopBuilder::new();
        EventLoopBuilderExtWayland::with_any_thread(&mut builder, true);
        EventLoopBuilderExtX11::with_any_thread(&mut builder, true);
        let mut loop_ = builder.build();
        let window = Arc::new(
            editor_window_builder()
                .with_title("NeoLOVE docking test")
                .build(&loop_)
                .unwrap(),
        );
        let mut surface = EditorSurface::new(&loop_, window.clone());
        let mut frame = EditorFrameBuffer::default();
        let root =
            std::env::temp_dir().join(format!("neolove-docking-test-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut config = app::EditorConfig::default();
        config.layout.show_project = true;
        config.layout.undock_project = true;
        let mut editor = EditorApp::new(
            root.clone(),
            root.join("scene.neoscene"),
            Scene::default(),
            config,
        );
        let mut windows = Vec::new();
        assert!(sync_detached_widgets(
            &loop_,
            &surface,
            &mut windows,
            &mut editor
        ));
        let fonts = ui::load_fonts().unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut frames = 0;
        let mut detached_frames = 0;
        loop_.run_return(|event, target, flow| {
            assert!(
                Instant::now() < deadline,
                "timed out before redraw after docking"
            );
            *flow = ControlFlow::WaitUntil(deadline);
            match event {
                Event::MainEventsCleared => {
                    window.request_redraw();
                    for widget in &windows {
                        widget.window.request_redraw();
                    }
                }
                Event::RedrawRequested(id) if id == window.id() => {
                    redraw(
                        &window,
                        &mut surface,
                        &mut frame,
                        &mut editor,
                        &mut PendingInput::default(),
                        &fonts,
                        None,
                    )
                    .unwrap();
                    if windows.is_empty() {
                        frames += 1;
                        if frames == 5 {
                            *flow = ControlFlow::Exit;
                        }
                    }
                }
                Event::RedrawRequested(id) => {
                    if let Some(widget) = windows.iter_mut().find(|widget| widget.window.id() == id)
                    {
                        redraw_detached_widget(widget, &mut editor, &fonts).unwrap();
                        detached_frames += 1;
                        if detached_frames == 3 {
                            handle_detached_widget_event(
                                WindowEvent::CloseRequested,
                                widget,
                                &mut editor,
                            );
                            assert!(sync_detached_widgets(
                                target,
                                &surface,
                                &mut windows,
                                &mut editor
                            ));
                            assert!(windows.is_empty());
                        }
                    }
                }
                _ => {}
            }
        });
        assert_eq!(frames, 5);
    }
}

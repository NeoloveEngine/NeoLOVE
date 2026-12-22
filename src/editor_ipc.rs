//! Localhost IPC between the visual editor and a game process it launches.
//!
//! When the editor runs a scene it binds a loopback [`TcpListener`] and passes
//! its address to the game via the `NEOLOVE_EDITOR_IPC` environment variable.
//! The game connects an [`IpcClient`] and streams newline-delimited JSON
//! [`IpcMessage`]s: log lines and periodic live scene snapshots. The editor's
//! logger window reads them into a shared [`LoggerState`].

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::window::{EntitySnapshot, RuntimeLogLine};

/// The latest framebuffer and timing sample produced by an editor-embedded
/// runtime. Pixels normally travel through a [`FrameRing`] of shared files
/// (`pixels_path`, raw RGBA) so neither process encodes or decodes images;
/// `png_base64` is the fallback when no ring could be made.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RuntimeFrame {
    pub serial: u64,
    pub width: u32,
    pub height: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub png_base64: String,
    /// Ring slot holding this frame's raw RGBA (see [`FrameRing`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pixels_path: Option<String>,
    /// RGBA pixels, loaded by the editor's reader thread.
    #[serde(skip)]
    pub pixels: Option<Arc<Vec<u8>>>,
    pub backend: String,
    pub fps: f32,
    pub update_ms: f32,
    pub render_ms: f32,
    pub draw_calls: u32,
    pub triangles: u64,
}

/// One complete editor Game View input sample. The runtime diffs the held-key
/// and held-button lists against its own platform state so pressed/released
/// edges follow the same `begin_frame` lifecycle as native window input.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RuntimeInputSnapshot {
    pub mouse_x: f32,
    pub mouse_y: f32,
    pub mouse_buttons: Vec<String>,
    pub keys: Vec<String>,
    pub wheel_x: f32,
    pub wheel_y: f32,
    pub text: String,
    /// Mouse motion since the last sample while the game locks the mouse,
    /// when `mouse_x` and `mouse_y` stand still.
    #[serde(default)]
    pub motion_x: f32,
    #[serde(default)]
    pub motion_y: f32,
}

impl RuntimeFrame {
    /// The frame's RGBA pixels: already loaded, read from its ring slot, or
    /// decoded from the PNG.
    pub fn rgba(&self) -> Result<Arc<Vec<u8>>, String> {
        if let Some(pixels) = &self.pixels {
            return Ok(pixels.clone());
        }
        if let Some(path) = &self.pixels_path {
            return read_frame_slot(Path::new(path), self.serial, self.width, self.height)
                .map(Arc::new)
                .ok_or_else(|| "runtime frame slot was overwritten".to_string());
        }
        use base64::Engine as _;
        let png = base64::engine::general_purpose::STANDARD
            .decode(self.png_base64.as_bytes())
            .map_err(|error| format!("decode runtime frame transport: {error}"))?;
        let image = image::load_from_memory_with_format(&png, image::ImageFormat::Png)
            .map_err(|error| format!("decode runtime frame PNG: {error}"))?
            .into_rgba8();
        if image.dimensions() != (self.width, self.height) {
            return Err(format!(
                "Game View frame size mismatch: transport {}x{}, PNG {}x{}",
                self.width,
                self.height,
                image.width(),
                image.height()
            ));
        }
        Ok(Arc::new(image.into_raw()))
    }
}

/// Slots in a [`FrameRing`]. The editor reads a slot right after hearing of
/// it; the runtime reuses it only after this many newer frames.
const FRAME_RING_SLOTS: u64 = 4;
const FRAME_RING_PREFIX: &str = "neolove-frames-";

/// Runtime-side ring of shared files carrying raw frames to the editor. On
/// Linux they live in `/dev/shm` (memory); elsewhere in the temp folder,
/// which the OS keeps cached. Each slot starts with its frame serial, which
/// the reader checks before and after reading to reject a torn frame.
pub struct FrameRing {
    dir: PathBuf,
}

impl FrameRing {
    pub fn create() -> Option<FrameRing> {
        let shm = Path::new("/dev/shm");
        let base = if cfg!(target_os = "linux") && shm.is_dir() {
            shm.to_path_buf()
        } else {
            std::env::temp_dir()
        };
        static NEXT_RING: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let ring = NEXT_RING.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = base.join(format!("{FRAME_RING_PREFIX}{}-{ring}", std::process::id()));
        std::fs::create_dir_all(&dir).ok()?;
        Some(FrameRing { dir })
    }

    /// Write `pixels` for `serial` into its slot; returns the slot's path.
    pub fn write(&self, serial: u64, pixels: &[u8]) -> std::io::Result<String> {
        let path = self.dir.join(format!("slot{}.rgba", serial % FRAME_RING_SLOTS));
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(&path)?;
        // Serial first: a reader that still sees the old serial afterwards
        // knows the writer had not started on this slot.
        file.write_all(&serial.to_le_bytes())?;
        file.write_all(pixels)?;
        Ok(path.to_string_lossy().into_owned())
    }
}

impl Drop for FrameRing {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Read a ring slot, or `None` if it no longer holds `serial` (or was
/// overwritten while being read).
fn read_frame_slot(path: &Path, serial: u64, width: u32, height: u32) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).ok()?;
    let mut header = [0u8; 8];
    file.read_exact(&mut header).ok()?;
    if u64::from_le_bytes(header) != serial {
        return None;
    }
    let mut pixels = vec![0u8; width as usize * height as usize * 4];
    file.read_exact(&mut pixels).ok()?;
    let mut again = std::fs::File::open(path).ok()?;
    again.read_exact(&mut header).ok()?;
    (u64::from_le_bytes(header) == serial).then_some(pixels)
}

/// Remove a ring folder left by a runtime that exited without cleaning up.
fn remove_frame_ring(dir: &Path) {
    if dir
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with(FRAME_RING_PREFIX))
    {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Cap on retained log lines so a chatty game cannot grow memory without bound.
const MAX_LOG_LINES: usize = 4000;

/// One framed message on the editor<->game channel.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum IpcMessage {
    #[serde(rename = "log")]
    Log(RuntimeLogLine),
    #[serde(rename = "scene")]
    Scene { entities: Vec<EntitySnapshot> },
    /// Authoritative scene state immediately after runtime startup and before
    /// the first update. Retained separately so scripts and physics cannot
    /// create false authored/runtime serialization diffs.
    #[serde(rename = "initial_scene")]
    InitialScene { entities: Vec<EntitySnapshot> },
    #[serde(rename = "frame")]
    Frame(RuntimeFrame),
    /// The game locked or released the mouse. Its own window is hidden, so
    /// the editor has to hold the cursor for it.
    #[serde(rename = "mouse_lock")]
    MouseLock { locked: bool },
}

/// Editor-to-runtime play controls. These are handled by the real desktop
/// runtime loop, so pause and step never run a second editor-only simulation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum IpcCommand {
    Pause,
    Resume,
    Step,
    Stop,
    Input { snapshot: RuntimeInputSnapshot },
    Resize { width: u32, height: u32 },
}

/// Game-side handle. Serialization and socket writes happen on a background
/// thread so sending never blocks the game's frame loop.
pub struct IpcClient {
    tx: Sender<String>,
    commands: Receiver<IpcCommand>,
}

impl IpcClient {
    /// Connect to the editor's logger listener at `addr` (e.g. `127.0.0.1:54321`).
    /// Returns `None` if the editor is gone; the game then runs normally.
    pub fn connect(addr: &str) -> Option<IpcClient> {
        let stream = TcpStream::connect(addr).ok()?;
        let _ = stream.set_nodelay(true);
        let command_stream = stream.try_clone().ok()?;
        let (tx, rx) = channel::<String>();
        std::thread::spawn(move || {
            let mut writer = BufWriter::new(stream);
            for line in rx {
                if writer.write_all(line.as_bytes()).is_err()
                    || writer.write_all(b"\n").is_err()
                    || writer.flush().is_err()
                {
                    break;
                }
            }
        });
        let (command_tx, commands) = channel();
        std::thread::spawn(move || {
            let reader = BufReader::new(command_stream);
            for line in reader.lines() {
                let Ok(line) = line else { break };
                let Ok(command) = serde_json::from_str::<IpcCommand>(&line) else {
                    continue;
                };
                if command_tx.send(command).is_err() {
                    break;
                }
            }
        });
        Some(IpcClient { tx, commands })
    }

    /// Queue a message for delivery. Drops silently once the editor disconnects.
    pub fn send(&self, message: &IpcMessage) {
        if let Ok(line) = serde_json::to_string(message) {
            let _ = self.tx.send(line);
        }
    }

    /// Drain play controls without ever blocking the runtime frame loop.
    pub fn drain_commands(&self) -> Vec<IpcCommand> {
        self.commands.try_iter().collect()
    }

    /// A sending handle for another thread (frames are streamed off the
    /// game loop).
    pub fn sender(&self) -> IpcSender {
        IpcSender { tx: self.tx.clone() }
    }
}

/// Cloneable, thread-safe sending half of an [`IpcClient`].
#[derive(Clone)]
pub struct IpcSender {
    tx: Sender<String>,
}

impl IpcSender {
    pub fn send(&self, message: &IpcMessage) {
        if let Ok(line) = serde_json::to_string(message) {
            let _ = self.tx.send(line);
        }
    }
}

/// Live state the logger window renders, updated by the reader thread.
#[derive(Default)]
pub struct LoggerState {
    pub logs: VecDeque<RuntimeLogLine>,
    pub entities: Vec<EntitySnapshot>,
    pub initial_entities: Option<Vec<EntitySnapshot>>,
    pub latest_frame: Option<RuntimeFrame>,
    /// How many frames have arrived, so a capture can wait past start-up.
    pub frames_received: u64,
    /// The game wants the mouse locked to its view.
    pub mouse_locked: bool,
    /// The game has connected.
    pub connected: bool,
    /// The connection closed (the game exited or the socket dropped).
    pub finished: bool,
}

impl LoggerState {
    pub fn clear_logs(&mut self) {
        self.logs.clear();
    }
}

/// Editor-side listener for a single run. Hold it for the lifetime of the run;
/// dropping it stops accepting (the reader thread ends when the game exits).
pub struct LoggerSession {
    pub state: Arc<Mutex<LoggerState>>,
    /// Address to hand to the game via `NEOLOVE_EDITOR_IPC`.
    pub addr: String,
    command_tx: Sender<IpcCommand>,
}

impl LoggerSession {
    /// Bind a loopback listener and spawn a thread that accepts the game's
    /// connection and folds incoming messages into a shared [`LoggerState`].
    pub fn start() -> std::io::Result<LoggerSession> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let addr = listener.local_addr()?.to_string();
        let state = Arc::new(Mutex::new(LoggerState::default()));
        let (command_tx, command_rx) = channel::<IpcCommand>();

        let reader_state = state.clone();
        std::thread::spawn(move || {
            // A run launches exactly one game process, so a single accepted
            // connection is all we need.
            if let Ok((stream, _)) = listener.accept() {
                if let Ok(command_stream) = stream.try_clone() {
                    std::thread::spawn(move || write_commands(command_stream, command_rx));
                }
                if let Ok(mut guard) = reader_state.lock() {
                    guard.connected = true;
                }
                let reader = BufReader::new(stream);
                let mut frame_dir: Option<PathBuf> = None;
                for line in reader.lines() {
                    let Ok(line) = line else { break };
                    if line.trim().is_empty() {
                        continue;
                    }
                    let Ok(message) = serde_json::from_str::<IpcMessage>(&line) else {
                        continue;
                    };
                    let Ok(mut guard) = reader_state.lock() else {
                        break;
                    };
                    match message {
                        IpcMessage::Log(line) => {
                            guard.logs.push_back(line);
                            while guard.logs.len() > MAX_LOG_LINES {
                                guard.logs.pop_front();
                            }
                        }
                        IpcMessage::MouseLock { locked } => guard.mouse_locked = locked,
                        IpcMessage::Scene { entities } => guard.entities = entities,
                        IpcMessage::InitialScene { entities } => {
                            if guard.initial_entities.is_none() {
                                guard.initial_entities = Some(entities.clone());
                            }
                            guard.entities = entities;
                        }
                        IpcMessage::Frame(mut frame) => {
                            // Load the pixels here, off the editor's UI
                            // thread, without holding the state lock.
                            drop(guard);
                            if let Some(path) = &frame.pixels_path
                                && let Some(dir) = Path::new(path).parent()
                            {
                                frame_dir.get_or_insert_with(|| dir.to_path_buf());
                            }
                            let Ok(pixels) = frame.rgba() else {
                                continue;
                            };
                            frame.pixels = Some(pixels);
                            frame.png_base64 = String::new();
                            let Ok(mut guard) = reader_state.lock() else {
                                break;
                            };
                            guard.latest_frame = Some(frame);
                            guard.frames_received += 1;
                        }
                    }
                }
                // The runtime removes its ring on exit; this covers a crash.
                if let Some(dir) = frame_dir {
                    remove_frame_ring(&dir);
                }
            }
            if let Ok(mut guard) = reader_state.lock() {
                guard.finished = true;
            }
        });

        Ok(LoggerSession {
            state,
            addr,
            command_tx,
        })
    }

    pub fn command_sender(&self) -> Sender<IpcCommand> {
        self.command_tx.clone()
    }
}

fn write_commands(stream: TcpStream, commands: Receiver<IpcCommand>) {
    let mut writer = BufWriter::new(stream);
    for command in commands {
        let Ok(line) = serde_json::to_string(&command) else {
            continue;
        };
        if writer.write_all(line.as_bytes()).is_err()
            || writer.write_all(b"\n").is_err()
            || writer.flush().is_err()
        {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::{ComponentSnapshot, EntitySnapshot};
    use std::time::Duration;

    fn wait_until(mut predicate: impl FnMut() -> bool) -> bool {
        for _ in 0..200 {
            if predicate() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    #[test]
    fn the_editor_learns_when_the_game_locks_the_mouse() {
        let session = LoggerSession::start().expect("start session");
        let client = IpcClient::connect(&session.addr).expect("connect client");
        let locked = || session.state.lock().expect("state").mouse_locked;
        client.send(&IpcMessage::MouseLock { locked: true });
        assert!(wait_until(locked));
        client.send(&IpcMessage::MouseLock { locked: false });
        assert!(wait_until(|| !locked()));
    }

    #[test]
    fn client_log_and_scene_reach_logger_state() {
        let session = LoggerSession::start().expect("start session");
        let client = IpcClient::connect(&session.addr).expect("connect client");

        client.send(&IpcMessage::Log(RuntimeLogLine {
            level: "info".into(),
            message: "hello from game".into(),
            ..RuntimeLogLine::default()
        }));
        client.send(&IpcMessage::InitialScene {
            entities: vec![EntitySnapshot {
                id: 7,
                source_id: Some(42),
                name: "Player".into(),
                parent: None,
                x: 1.0,
                y: 2.0,
                rotation: 0.0,
                scale: 1.0,
                enabled: true,
                fields: vec![("size_x".into(), "32".into())],
                components: vec![ComponentSnapshot {
                    name: "Sprite2D".into(),
                    source_index: Some(0),
                    source_key: Some("core:Sprite2D".into()),
                    fields: vec![("visible".into(), "true".into())],
                }],
            }],
        });

        let state = session.state.clone();
        assert!(
            wait_until(|| {
                let guard = state.lock().expect("state mutex not poisoned");
                guard
                    .logs
                    .iter()
                    .any(|line| line.message == "hello from game")
                    && guard.entities.iter().any(|entity| entity.name == "Player")
                    && guard
                        .initial_entities
                        .as_ref()
                        .is_some_and(|entities| entities.iter().any(|entity| {
                            entity.source_id == Some(42) && entity.name == "Player"
                        }))
            }),
            "log line and scene snapshot should reach the shared logger state"
        );
    }

    fn ring_frame(ring: &FrameRing, serial: u64, pixels: &[u8]) -> RuntimeFrame {
        RuntimeFrame {
            serial,
            width: 2,
            height: 1,
            png_base64: String::new(),
            pixels_path: Some(ring.write(serial, pixels).expect("write slot")),
            pixels: None,
            backend: "vulkan-embedded".into(),
            fps: 60.0,
            update_ms: serial as f32,
            render_ms: serial as f32 * 2.0,
            draw_calls: 4,
            triangles: 120,
        }
    }

    #[test]
    fn embedded_frame_reaches_shared_state_without_growing_a_queue() {
        let session = LoggerSession::start().expect("start session");
        let client = IpcClient::connect(&session.addr).expect("connect client");
        let ring = FrameRing::create().expect("frame ring");
        for serial in 1..=3 {
            let shade = serial as u8 * 10;
            let frame = ring_frame(&ring, serial, &[shade, 0, 0, 255, 0, shade, 0, 255]);
            client.send(&IpcMessage::Frame(frame));
        }
        let state = session.state.clone();
        assert!(wait_until(|| {
            state
                .lock()
                .expect("state")
                .latest_frame
                .as_ref()
                .is_some_and(|frame| frame.serial == 3)
        }));
        let guard = state.lock().expect("state");
        let frame = guard.latest_frame.as_ref().expect("latest frame");
        // The reader thread loaded the raw pixels; nothing was PNG-encoded.
        assert_eq!(
            frame.pixels.as_deref().map(Vec::as_slice),
            Some(&[30, 0, 0, 255, 0, 30, 0, 255][..])
        );
        assert!(frame.png_base64.is_empty());
        assert_eq!(frame.render_ms, 6.0);
    }

    #[test]
    fn a_reused_ring_slot_is_never_shown_as_an_older_frame() {
        let ring = FrameRing::create().expect("frame ring");
        let old = ring_frame(&ring, 1, &[1, 1, 1, 255, 1, 1, 1, 255]);
        assert_eq!(old.rgba().expect("slot").as_slice(), &[1, 1, 1, 255, 1, 1, 1, 255]);
        // Serial 1 + FRAME_RING_SLOTS lands in the same slot.
        ring_frame(&ring, 1 + FRAME_RING_SLOTS, &[9, 9, 9, 255, 9, 9, 9, 255]);
        assert!(old.rgba().is_err(), "the overwritten frame must be rejected");
        let dir = ring.dir.clone();
        drop(ring);
        assert!(!dir.exists(), "the runtime removes its ring on exit");
    }

    #[test]
    fn editor_play_commands_reach_runtime_client_in_order() {
        let session = LoggerSession::start().expect("start session");
        let commands = session.command_sender();
        let client = IpcClient::connect(&session.addr).expect("connect client");
        for command in [
            IpcCommand::Pause,
            IpcCommand::Step,
            IpcCommand::Resume,
            IpcCommand::Stop,
            IpcCommand::Input {
                snapshot: RuntimeInputSnapshot {
                    mouse_x: 12.0,
                    mouse_y: 34.0,
                    mouse_buttons: vec!["left".into()],
                    keys: vec!["w".into()],
                    wheel_x: 0.0,
                    wheel_y: 1.0,
                    text: "x".into(),
                    motion_x: 3.0,
                    motion_y: -2.0,
                },
            },
            IpcCommand::Resize {
                width: 640,
                height: 360,
            },
        ] {
            commands.send(command).expect("queue command");
        }
        let mut received = Vec::new();
        assert!(
            wait_until(|| {
                received.extend(client.drain_commands());
                received.len() == 6
            }),
            "runtime should receive every queued command"
        );
        assert_eq!(
            received,
            [
                IpcCommand::Pause,
                IpcCommand::Step,
                IpcCommand::Resume,
                IpcCommand::Stop,
                IpcCommand::Input {
                    snapshot: RuntimeInputSnapshot {
                        mouse_x: 12.0,
                        mouse_y: 34.0,
                        mouse_buttons: vec!["left".into()],
                        keys: vec!["w".into()],
                        wheel_x: 0.0,
                        wheel_y: 1.0,
                        text: "x".into(),
                        motion_x: 3.0,
                        motion_y: -2.0,
                    },
                },
                IpcCommand::Resize {
                    width: 640,
                    height: 360,
                },
            ]
        );
    }
}

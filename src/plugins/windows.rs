//! Windows that plugins add to the editor.
//!
//! The script of a window has a function `draw`. It runs in a process of its own,
//! which lives as long as the window, and says through the module `panel` what the
//! window shows. The editor lays that out and paints it. When the person clicks or
//! types, the editor tells the process, which calls `draw` again: there `panel.button`
//! then returns true, and `panel.input` the new text. A script that is slow, or never
//! returns, can't stop the editor.
//!
//! Work that takes long, such as downloads, goes to other processes (`editor.start`),
//! so that the window still answers. Editor and process talk over a local
//! connection, because scripts and their languages use the standard streams.
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command as Process, Stdio},
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    time::{Duration, Instant, SystemTime},
};

use mlua::{Function, Lua, Table, Value};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};

use super::{
    Plugin,
    commands::{self, Edit, Job, Progress, Task, to_json, to_lua},
    libraries::{self, Library, LicenseFilter, Terms},
};
use crate::scene::{Scene, SceneKind};

/// More than any scene.
const MAX_MESSAGE: usize = 1 << 30;
/// How often `draw` runs again so that what the last run changed shows.
const SETTLE: usize = 4;
/// Finished jobs whose results are kept.
const JOBS_KEPT: usize = 200;

// ---- What a window shows -------------------------------------------------------

/// `text` or `3`, as text.
fn plain<'de, D: serde::Deserializer<'de>>(from: D) -> Result<String, D::Error> {
    match Json::deserialize(from)? {
        Json::String(text) => Ok(text),
        Json::Number(number) => Ok(number.to_string()),
        Json::Null => Ok(String::new()),
        _ => Err(serde::de::Error::custom("expected a text")),
    }
}

/// `true`, or why it is so.
fn reason<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<String>, D::Error> {
    match Json::deserialize(from)? {
        Json::Null | Json::Bool(false) => Ok(None),
        Json::Bool(true) => Ok(Some(String::new())),
        Json::String(why) => Ok(Some(why)),
        _ => Err(serde::de::Error::custom("expected true, false or a text")),
    }
}

macro_rules! options {
    ($(#[$doc:meta])* $name:ident { $($(#[$attribute:meta])* $field:ident: $type:ty),* $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
        #[serde(default, deny_unknown_fields, rename_all = "camelCase")]
        pub(crate) struct $name {
            #[serde(deserialize_with = "plain", skip_serializing_if = "String::is_empty")]
            pub(crate) id: String,
            /// In a row; otherwise as much as there is, or as is needed.
            #[serde(skip_serializing_if = "Option::is_none")]
            pub(crate) width: Option<f32>,
            $($(#[$attribute])* pub(crate) $field: $type,)*
        }
    };
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum TextSize {
    Small,
    #[default]
    Normal,
    Large,
    Title,
}

options!(TextOptions {
    size: TextSize,
    color: String,
    lines: usize,
});
options!(ButtonOptions {
    icon: String,
    tooltip: String,
    /// The most important one.
    primary: bool,
    /// Only its icon.
    compact: bool,
    /// Switched on.
    active: bool,
    #[serde(deserialize_with = "reason")]
    disabled: Option<String>,
});
options!(FieldOptions {
    hint: String,
    tooltip: String,
    label: String,
    min: Option<f64>,
    max: Option<f64>,
    step: Option<f64>,
});
options!(TabsOptions {
    vertical: bool,
    compact: bool,
});
options!(ImageOptions {
    height: Option<f32>,
    icon: String,
});
options!(BadgeOptions { color: String });
options!(LinkOptions {
    icon: String,
    tooltip: String,
});
options!(ProgressOptions {
    text: String,
    color: String,
});
options!(GridOptions {
    #[serde(deserialize_with = "plain")]
    selected: String,
    /// How wide a tile is, about.
    size: Option<f32>,
    height: Option<f32>,
    /// There are more items, which the script adds when it is asked.
    more: bool,
});
options!(GroupOptions {
    gap: Option<f32>,
    height: Option<f32>,
    open: Option<bool>,
});
options!(NoticeOptions { text: String });

/// One of a grid or a list, or something to choose.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Item {
    #[serde(deserialize_with = "plain")]
    pub(crate) id: String,
    #[serde(deserialize_with = "plain")]
    pub(crate) name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) icon: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) image: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) tooltip: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) badge: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) badge_color: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) check: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) progress: Option<f32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum Node {
    Text(String, TextOptions),
    Button(String, ButtonOptions),
    Input(String, FieldOptions),
    /// Counts once Enter is pressed.
    Search(String, FieldOptions),
    Number(f64, FieldOptions),
    Slider(f64, FieldOptions),
    Checkbox(bool, FieldOptions),
    Dropdown(String, Vec<Item>, FieldOptions),
    Tabs(String, Vec<Item>, TabsOptions),
    Image(String, ImageOptions),
    Badge(String, BadgeOptions),
    Link(String, String, LinkOptions),
    /// Plays a sound.
    Listen(String, LinkOptions),
    Progress(Option<f32>, ProgressOptions),
    Notice(String, NoticeOptions, String),
    Separator,
    Space(f32),
    Grid(Vec<Item>, GridOptions),
    List(Vec<Item>, GridOptions),
    Row(Vec<Node>, GroupOptions),
    Column(Vec<Node>, GroupOptions),
    Box(Vec<Node>, GroupOptions),
    Scroll(Vec<Node>, GroupOptions),
    Section(String, Vec<Node>, GroupOptions),
}

// ---- What both sides say to each other ------------------------------------------

/// What the window looks like to its script.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Look {
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) selection: Vec<u64>,
    pub(crate) three_d: bool,
    /// Counts changes of the scene, if the script looks at it.
    pub(crate) scene: u64,
    /// What `editor.use` does with a kind of file, if anything.
    pub(crate) uses: HashMap<String, String>,
    /// Where the window was opened from.
    pub(crate) place: String,
}

#[derive(Serialize, Deserialize)]
pub(crate) enum ToPlugin {
    /// Draw, after these events: the id of what was used, and its value.
    Draw {
        number: u64,
        look: Look,
        events: Vec<(String, Json)>,
    },
    Scene(#[serde(with = "packed")] Vec<u8>),
    /// The window was closed. The process ends when its jobs are done.
    Closed,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) enum ToEditor {
    /// The first message, with the secret.
    Hello(String),
    View {
        /// The last number of [`ToPlugin::Draw`].
        number: u64,
        nodes: Vec<Node>,
        title: Option<String>,
    },
    WantsScene,
    Changed(#[serde(with = "packed")] Vec<u8>),
    Select(Vec<u64>),
    /// A job ended, and may have changed files.
    Files,
    Do(Action),
    /// `draw` raised an error.
    Failed(String),
    /// The plugin's files changed.
    Reload,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum Action {
    /// Puts a file of the project to use.
    Use(String, Option<Vec<u64>>),
    /// In the project panel.
    Show(String),
    Open(String),
    Message(String),
    /// Looks for plugins.
    Plugins(String),
    Close,
}

/// Bytes in JSON.
mod packed {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub(super) fn serialize<S: Serializer>(bytes: &[u8], to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&STANDARD.encode(bytes))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<u8>, D::Error> {
        STANDARD
            .decode(String::deserialize(from)?)
            .map_err(D::Error::custom)
    }
}

fn send(stream: &mut TcpStream, message: &impl Serialize) -> std::io::Result<()> {
    let bytes = serde_json::to_vec(message)?;
    stream.write_all(&(bytes.len() as u32).to_le_bytes())?;
    stream.write_all(&bytes)
}

fn receive<T: serde::de::DeserializeOwned>(stream: &mut TcpStream) -> Option<T> {
    let mut length = [0; 4];
    stream.read_exact(&mut length).ok()?;
    let length = u32::from_le_bytes(length) as usize;
    if length > MAX_MESSAGE {
        return None;
    }
    let mut bytes = Vec::new();
    stream.take(length as u64).read_to_end(&mut bytes).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// The kind of file that `path` is, for [`Look::uses`].
pub(crate) fn use_kind(path: &str) -> Option<&'static str> {
    let extension = path.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match extension.as_str() {
        "neomaterial" => "material",
        "hdr" => "sky",
        "obj" | "fbx" | "gltf" | "glb" => "model",
        "png" | "jpg" | "jpeg" | "bmp" | "gif" | "webp" | "tga" | "tif" | "tiff" => "picture",
        "wav" | "mp3" | "ogg" | "oga" | "flac" => "sound",
        "ttf" | "otf" => "font",
        _ => return None,
    })
}

// ---- In the editor --------------------------------------------------------------

/// The process of a window that is open.
pub(crate) struct Connection {
    child: Child,
    folder: PathBuf,
    to: Sender<ToPlugin>,
    from: Receiver<ToEditor>,
    /// How much of what it printed was read.
    read: usize,
}

impl Connection {
    /// Starts the process. `wake` is called when it has said something.
    pub(crate) fn start(
        root: &Path,
        plugin: &str,
        window: usize,
        wake: impl Fn() + Send + 'static,
    ) -> Result<Self, String> {
        let text = |error: std::io::Error| format!("could not start the window: {error}");
        let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(text)?;
        let port = listener.local_addr().map_err(text)?.port();
        let secret = uuid::Uuid::new_v4().to_string();
        let folder = commands::new_folder(root)?;
        let job = Job {
            root: root.to_owned(),
            plugin: plugin.to_owned(),
            task: Task::Window {
                window,
                port,
                secret: secret.clone(),
            },
        };
        let log = commands::prepare(&folder, &job, b"")?;
        let child = Process::new(crate::editor::own_executable().map_err(text)?)
            .arg("plugin-command")
            .arg(&folder)
            .env("NEOLOVE_MUTE", "1")
            .stdin(Stdio::null())
            .stdout(log.try_clone().map_err(text)?)
            .stderr(log)
            .hidden()
            .spawn()
            .map_err(text)?;
        let (to, to_send) = channel::<ToPlugin>();
        let (received, from) = channel();
        std::thread::spawn(move || {
            // Dropping `received` tells the editor that the process is gone.
            let Some(mut stream) = accept(&listener, &secret) else {
                wake();
                return;
            };
            let Ok(mut writer) = stream.try_clone() else {
                return;
            };
            std::thread::spawn(move || {
                for message in to_send {
                    if send(&mut writer, &message).is_err() {
                        break;
                    }
                }
                let _ = writer.shutdown(std::net::Shutdown::Both);
            });
            while let Some(message) = receive(&mut stream) {
                if received.send(message).is_err() {
                    break;
                }
                wake();
            }
            drop(received);
            wake();
        });
        Ok(Self {
            child,
            folder,
            to,
            from,
            read: 0,
        })
    }

    pub(crate) fn send(&self, message: ToPlugin) {
        let _ = self.to.send(message);
    }

    /// What it said since the last time, and whether it is still there.
    pub(crate) fn receive(&self) -> (Vec<ToEditor>, bool) {
        let mut messages = Vec::new();
        loop {
            match self.from.try_recv() {
                Ok(message) => messages.push(message),
                Err(std::sync::mpsc::TryRecvError::Empty) => return (messages, true),
                Err(_) => return (messages, false),
            }
        }
    }

    /// What it printed since the last time.
    pub(crate) fn printed(&mut self) -> String {
        let log = std::fs::read(self.folder.join("log")).unwrap_or_default();
        let new = log.get(self.read..).unwrap_or_default();
        self.read = log.len().max(self.read);
        String::from_utf8_lossy(new).into_owned()
    }

    /// For one that does not answer.
    pub(crate) fn kill(&mut self) {
        let _ = self.child.kill();
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        // The writing thread ends with `to`, and closes the connection. The
        // process then stops its jobs. One that can't is stopped.
        self.to = channel().0;
        for _ in 0..40 {
            if matches!(self.child.try_wait(), Ok(Some(_)) | Err(_)) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// Waits for the process to connect. Others on this computer don't know the secret.
fn accept(listener: &TcpListener, secret: &str) -> Option<TcpStream> {
    listener.set_nonblocking(true).ok()?;
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(120) {
        match listener.accept() {
            Ok((mut stream, _)) => {
                stream.set_nonblocking(false).ok()?;
                stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
                let _ = stream.set_nodelay(true);
                if matches!(receive(&mut stream), Some(ToEditor::Hello(said)) if said == secret) {
                    stream.set_read_timeout(None).ok()?;
                    return Some(stream);
                }
            }
            Err(_) => std::thread::sleep(Duration::from_millis(10)),
        }
    }
    None
}

trait Hidden {
    fn hidden(&mut self) -> &mut Self;
}
impl Hidden for Process {
    fn hidden(&mut self) -> &mut Self {
        crate::language_tools::hide_console(self);
        self
    }
}

// ---- In the process of the window -------------------------------------------------

enum Message {
    Editor(ToPlugin),
    /// The editor closed the connection.
    Gone,
    #[cfg_attr(test, allow(dead_code))]
    Progress(u64, Progress),
    Done(u64, Result<Json, String>),
}

/// Something that runs in the background.
struct Work {
    cancel: Arc<AtomicBool>,
    progress: Progress,
    result: Option<Result<Json, String>>,
}

/// What a window's script has said while it draws, and its jobs.
pub(super) struct Window {
    root: PathBuf,
    plugin: String,
    script: String,
    tell: Box<dyn Fn(ToEditor)>,
    inbox: Receiver<Message>,
    outbox: Sender<Message>,
    /// Came while something else was waited for.
    waiting: VecDeque<Message>,
    look: Look,
    events: HashMap<String, Json>,
    /// The groups that are open, from the window itself on.
    groups: Vec<Vec<Node>>,
    /// How often each id was used.
    used: HashMap<String, usize>,
    title: Option<String>,
    refresh: Option<Instant>,
    /// The scene is as it was when this drawing began.
    has_scene: bool,
    before: Vec<u8>,
    /// Something happened that the next drawing shows.
    again: bool,
    jobs: HashMap<u64, Work>,
    last_job: u64,
    /// For the thread that notices when the editor is gone.
    cancels: Arc<Mutex<Vec<Arc<AtomicBool>>>>,
}

pub(super) type Shared = Rc<RefCell<Window>>;

impl Window {
    fn new(root: &Path, plugin: &str, script: &str, tell: Box<dyn Fn(ToEditor)>) -> Self {
        let (outbox, inbox) = channel();
        Self {
            root: root.to_owned(),
            plugin: plugin.to_owned(),
            script: script.to_owned(),
            tell,
            inbox,
            outbox,
            waiting: VecDeque::new(),
            look: Look::default(),
            events: HashMap::new(),
            groups: Vec::new(),
            used: HashMap::new(),
            title: None,
            refresh: None,
            has_scene: false,
            before: Vec::new(),
            again: false,
            jobs: HashMap::new(),
            last_job: 0,
            cancels: Arc::default(),
        }
    }

    fn put(&mut self, node: Node) -> Result<(), String> {
        self.groups
            .last_mut()
            .ok_or("only the function draw of a window can do this")?
            .push(node);
        Ok(())
    }

    /// The id of a part: what the script says, or else its label. The second
    /// "Delete" is not the first one.
    fn id(&mut self, wanted: &str, label: &str) -> String {
        let name = if wanted.is_empty() { label } else { wanted };
        let count = self.used.entry(name.to_owned()).or_default();
        *count += 1;
        match *count {
            1 => name.to_owned(),
            count => format!("{name}\n{count}"),
        }
    }

    fn work(&mut self, id: u64) -> Result<&mut Work, String> {
        self.jobs
            .get_mut(&id)
            .ok_or_else(|| format!("there is no job {id}"))
    }

    fn working(&self) -> bool {
        self.jobs.values().any(|work| work.result.is_none())
    }

    /// Runs `task` in a process of its own.
    fn start(&mut self, plugin: &str, task: Task, read: Reader) -> u64 {
        self.last_job += 1;
        let id = self.last_job;
        let cancel = Arc::<AtomicBool>::default();
        if let Ok(mut cancels) = self.cancels.lock() {
            cancels.retain(|cancel| Arc::strong_count(cancel) > 1);
            cancels.push(cancel.clone());
        }
        self.jobs.insert(
            id,
            Work {
                cancel: cancel.clone(),
                progress: Progress::default(),
                result: None,
            },
        );
        let kept = self.last_job.saturating_sub(JOBS_KEPT as u64);
        self.jobs
            .retain(|id, work| *id > kept || work.result.is_none());
        self.again = true;
        let job = Job {
            root: self.root.clone(),
            plugin: plugin.to_owned(),
            task,
        };
        let outbox = self.outbox.clone();
        // Tests have one process, whose answers from the internet belong to a thread.
        #[cfg(test)]
        {
            let result = commands::run_here(&job).and_then(read);
            let _ = outbox.send(Message::Done(id, result));
        }
        #[cfg(not(test))]
        {
            let mut scene = Scene::default();
            scene.kind = kind(&self.look);
            std::thread::spawn(move || {
                let watch = |progress| {
                    let _ = outbox.send(Message::Progress(id, progress));
                };
                let result = commands::run_watched(&job, &scene, &cancel, &watch)
                    .and_then(|(outcome, _)| outcome.error.map_or(Ok(outcome.answer), Err))
                    .and_then(read);
                let _ = outbox.send(Message::Done(id, result));
            });
        }
        id
    }

    /// Takes over news of jobs. Returns what is for someone else.
    fn job_news(&mut self, message: Message) -> Option<Message> {
        match message {
            Message::Progress(id, progress) => {
                if let Some(work) = self.jobs.get_mut(&id) {
                    work.progress = progress;
                }
            }
            Message::Done(id, result) => {
                // Windows show the reason to people who do not know the script.
                let result = result.map_err(|error| {
                    let reason = error.split("\nstack traceback:").next();
                    reason.unwrap_or(&error).trim_end().to_owned()
                });
                if let Some(work) = self.jobs.get_mut(&id) {
                    work.result = Some(result);
                }
                self.again = true;
                (self.tell)(ToEditor::Files);
            }
            other => return Some(other),
        }
        None
    }
}

/// What becomes of a job's answer before the script gets it.
type Reader = Box<dyn FnOnce(Json) -> Result<Json, String> + Send>;

fn kind(look: &Look) -> SceneKind {
    if look.three_d {
        SceneKind::ThreeD
    } else {
        SceneKind::TwoD
    }
}

/// Gives a command the scene it looks at or changes. The scene of a window is the
/// one that is open now, so it is asked for once per drawing.
pub(super) fn scene_for(window: Option<&Shared>, edit: &RefCell<Edit>) -> Result<(), String> {
    let Some(window) = window else {
        return Ok(());
    };
    let mut window = window.borrow_mut();
    if window.has_scene {
        return Ok(());
    }
    (window.tell)(ToEditor::WantsScene);
    let scene = loop {
        match window.inbox.recv() {
            Ok(Message::Editor(ToPlugin::Scene(scene))) => break scene,
            Ok(Message::Gone) | Err(_) => return Err("the editor is gone".into()),
            Ok(other) => window.waiting.push_back(other),
        }
    };
    edit.borrow_mut().scene = Scene::from_bytes(&scene)?;
    window.before = scene;
    window.has_scene = true;
    Ok(())
}

/// Hands over what the script changed in the scene.
fn hand_over(window: &Shared, edit: &RefCell<Edit>) -> Result<(), String> {
    let mut window = window.borrow_mut();
    let mut edit = edit.borrow_mut();
    if std::mem::take(&mut window.has_scene) {
        let after = edit.scene.to_bytes()?;
        // A scene that did not change is written as it was read.
        if after != window.before {
            (window.tell)(ToEditor::Changed(after));
        }
        window.before = Vec::new();
    }
    if let Some(selection) = edit.outcome.selection.take() {
        window.look.selection.clone_from(&selection);
        (window.tell)(ToEditor::Select(selection));
    }
    if let Some(message) = edit.outcome.message.take() {
        (window.tell)(ToEditor::Do(Action::Message(message)));
    }
    Ok(())
}

/// Calls `draw` until nothing changes any more, and returns what it showed.
fn draw(
    lua: &Lua,
    script: &Function,
    window: &Shared,
    edit: &RefCell<Edit>,
    mut events: Vec<(String, Json)>,
) -> Result<Vec<Node>, String> {
    let mut left = SETTLE;
    loop {
        {
            let mut window = window.borrow_mut();
            window.events.clear();
            // Two clicks on one button are two clicks.
            let mut later = Vec::new();
            for (id, value) in events {
                if window.events.contains_key(&id) {
                    later.push((id, value));
                } else {
                    window.events.insert(id, value);
                }
            }
            events = later;
            window.groups = vec![Vec::new()];
            window.used.clear();
            window.title = None;
            window.refresh = None;
            window.again = false;
            let mut edit = edit.borrow_mut();
            edit.scene.kind = kind(&window.look);
            edit.selected.clone_from(&window.look.selection);
        }
        let had_events = !window.borrow().events.is_empty();
        let result = script
            .call::<Value>(())
            .map_err(|error| crate::lua_error::describe_lua_error(&error));
        // What it changed before an error is not kept.
        if result.is_err() {
            window.borrow_mut().has_scene = false;
        } else {
            hand_over(window, edit)?;
        }
        result?;
        let mut window = window.borrow_mut();
        while let Ok(message) = window.inbox.try_recv() {
            if let Some(other) = window.job_news(message) {
                window.waiting.push_back(other);
            }
        }
        left -= 1;
        if events.is_empty() && (left == 0 || !(had_events || window.again)) {
            let _ = lua.gc_step();
            return Ok(std::mem::take(&mut window.groups).pop().unwrap_or_default());
        }
        left = left.max(1);
    }
}

/// Runs a window until the editor closes it. `load` gives its function.
pub(super) fn serve(
    lua: &Lua,
    plugin: &Plugin,
    window: &Shared,
    edit: &RefCell<Edit>,
    load: impl FnOnce() -> Result<Function, String>,
) {
    let tell = |message| (window.borrow().tell)(message);
    let started = SystemTime::now();
    let mut script = load().map_err(|error| tell(ToEditor::Failed(error))).ok();
    let mut number = 0;
    let mut events = Vec::new();
    let mut closed = false;
    let mut wanted = false;
    // Progress is shown a few times each second.
    let mut progress: Option<Instant> = None;
    let mut drawn = Instant::now();
    loop {
        let message = window.borrow_mut().waiting.pop_front();
        let message = message.or_else(|| {
            let window = window.borrow();
            let mut wait = Duration::from_millis(if wanted { 0 } else { 700 });
            for time in [progress, window.refresh].into_iter().flatten() {
                wait = wait.min(time.saturating_duration_since(Instant::now()));
            }
            match window.inbox.recv_timeout(wait) {
                Ok(message) => Some(message),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => Some(Message::Gone),
            }
        });
        if let Some(message) = message {
            if matches!(message, Message::Progress(..)) && progress.is_none() {
                progress = Some(drawn + Duration::from_millis(80));
            }
            wanted |= matches!(message, Message::Done(..));
            let news = window.borrow_mut().job_news(message);
            match news {
                Some(Message::Gone) => {
                    // The other thread ends the process, once the jobs are stopped.
                    std::thread::sleep(Duration::from_millis(500));
                    return;
                }
                Some(Message::Editor(ToPlugin::Closed)) => closed = true,
                Some(Message::Editor(ToPlugin::Draw {
                    number: now,
                    look,
                    events: new,
                })) => {
                    number = now;
                    window.borrow_mut().look = look;
                    events.extend(new);
                    closed = false;
                    wanted = true;
                }
                _ => {}
            }
            // Everything that is there already comes first.
            continue;
        }
        if closed && !window.borrow().working() && !wanted {
            return;
        }
        let now = Instant::now();
        let refresh = window.borrow().refresh;
        let due = [progress, refresh]
            .into_iter()
            .flatten()
            .any(|time| time <= now);
        if !(wanted || due) {
            if changed_since(&plugin.folder, started) {
                tell(ToEditor::Reload);
                return;
            }
            continue;
        }
        (wanted, progress, drawn) = (false, None, now);
        let Some(function) = &script else {
            continue;
        };
        let events = std::mem::take(&mut events);
        match draw(lua, function, window, edit, events) {
            Ok(nodes) => {
                let title = window.borrow_mut().title.take();
                tell(ToEditor::View {
                    number,
                    nodes,
                    title,
                });
            }
            Err(error) => {
                tell(ToEditor::Failed(error));
                window.borrow_mut().refresh = None;
                // Until the person starts it again, or its files change.
                script = None;
            }
        }
    }
}

/// Whether a file of the plugin was saved after `time`.
fn changed_since(folder: &Path, time: SystemTime) -> bool {
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|file| {
            file.file_name()
                .to_str()
                .is_some_and(|name| super::script_language(name).is_some() || name == "plugin.json")
        })
        .filter_map(|file| file.metadata().ok()?.modified().ok())
        .any(|modified| modified > time)
}

/// Connects to the editor. Returns what the script draws with.
pub(super) fn connect(
    root: &Path,
    plugin: &str,
    script: &str,
    port: u16,
    secret: String,
) -> Result<Shared, String> {
    let text = |error: std::io::Error| format!("could not reach the editor: {error}");
    let mut stream = TcpStream::connect(("127.0.0.1", port)).map_err(text)?;
    let _ = stream.set_nodelay(true);
    send(&mut stream, &ToEditor::Hello(secret)).map_err(text)?;
    let writer = Mutex::new(stream.try_clone().map_err(text)?);
    let window = Window::new(
        root,
        plugin,
        script,
        Box::new(move |message| {
            if let Ok(mut writer) = writer.lock() {
                let _ = send(&mut writer, &message);
            }
        }),
    );
    let (outbox, cancels) = (window.outbox.clone(), window.cancels.clone());
    std::thread::spawn(move || {
        while let Some(message) = receive(&mut stream) {
            if outbox.send(Message::Editor(message)).is_err() {
                return;
            }
        }
        let _ = outbox.send(Message::Gone);
        for cancel in cancels.lock().iter().flat_map(|cancels| cancels.iter()) {
            cancel.store(true, Ordering::Relaxed);
        }
        // The script may be busy, or never return.
        std::thread::sleep(Duration::from_millis(150));
        std::process::exit(0);
    });
    Ok(Rc::new(RefCell::new(window)))
}

// ---- The modules of the script ------------------------------------------------------

const ONLY_WINDOWS: &str = "only the script of a plugin's window can do this";

fn read_options<T: serde::de::DeserializeOwned>(options: Value) -> Result<T, String> {
    let options = match to_json(options).map_err(|error| error.to_string())? {
        Json::Null => Json::Object(Map::new()),
        Json::Array(list) if list.is_empty() => Json::Object(Map::new()),
        Json::Object(mut map) => {
            // C# and JavaScript say null for what is left out.
            map.retain(|_, value| !value.is_null());
            Json::Object(map)
        }
        _ => return Err("options must be a table".into()),
    };
    serde_json::from_value(options).map_err(|error| format!("options: {error}"))
}

/// Things to choose from, and their ids as the script gave them. A text stands
/// for an item with that name.
fn read_items(items: Value) -> Result<(Vec<Item>, Vec<Json>), String> {
    let list = match to_json(items).map_err(|error| error.to_string())? {
        Json::Array(list) => list,
        Json::Null => Vec::new(),
        Json::Object(map) if map.is_empty() => Vec::new(),
        _ => return Err("expected a list".into()),
    };
    let mut ids = Vec::with_capacity(list.len());
    let items = list
        .into_iter()
        .map(|item| match item {
            Json::Object(mut fields) => {
                fields.retain(|_, value| !value.is_null());
                let id = fields
                    .get("id")
                    .or(fields.get("name"))
                    .cloned()
                    .ok_or("every item needs an id")?;
                ids.push(id.clone());
                fields.insert("id".into(), id);
                let mut item: Item = serde_json::from_value(fields.into())
                    .map_err(|error| format!("an item: {error}"))?;
                if item.name.is_empty() {
                    item.name.clone_from(&item.id);
                }
                Ok(item)
            }
            other => {
                ids.push(other.clone());
                let id = plain(other).map_err(|error: serde_json::Error| error.to_string())?;
                Ok(Item {
                    name: id.clone(),
                    id,
                    ..Item::default()
                })
            }
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok((items, ids))
}

/// The item that `event` names, as the script knows it.
fn picked(event: Option<Json>, items: &[Item], ids: &[Json]) -> Option<Json> {
    let event = event?;
    let place = items
        .iter()
        .position(|item| Some(item.id.as_str()) == event.as_str())?;
    ids.get(place).cloned()
}

fn text(error: mlua::Error) -> String {
    error.to_string()
}

/// A text or a number that a script passed, as text.
fn as_text(value: Value) -> Result<String, String> {
    let value = to_json(value).map_err(text)?;
    plain(value).map_err(|error: serde_json::Error| error.to_string())
}

/// Installs the module `panel`, and what windows add to `editor`. Commands have
/// them as well, for an error that says what is wrong.
pub(super) fn install(
    lua: &Lua,
    editor: &Table,
    window: Option<&Shared>,
    root: &Path,
) -> mlua::Result<()> {
    let panel = lua.create_table()?;
    macro_rules! function {
        ($module:ident.$name:literal, |$lua:ident, $window:ident, $arguments:pat_param| -> $types:ty $body:block) => {{
            let shared = window.cloned();
            $module.set(
                $name,
                lua.create_function(move |$lua, $arguments: $types| {
                    let result: Result<_, String> = (|| {
                        let shared = shared.as_ref().ok_or(ONLY_WINDOWS)?;
                        #[allow(unused_mut)]
                        let mut $window = shared.borrow_mut();
                        $body
                    })();
                    result.map_err(|error| {
                        mlua::Error::external(format!(
                            concat!(stringify!($module), ".{}: {}"),
                            $name, error
                        ))
                    })
                })?,
            )?;
        }};
    }

    // ---- Parts of a window
    function!(panel."text", |_lua, window, (content, options)| -> (Value, Value) {
        let options = read_options::<TextOptions>(options)?;
        window.put(Node::Text(as_text(content)?, options))
    });
    function!(panel."button", |_lua, window, (label, options)| -> (String, Value) {
        let mut options = read_options::<ButtonOptions>(options)?;
        options.id = window.id(&options.id, &label);
        let clicked = window.events.remove(&options.id).is_some() && options.disabled.is_none();
        window.put(Node::Button(label, options))?;
        Ok(clicked)
    });
    macro_rules! field {
        ($name:literal, $node:ident, $type:ty, $accept:expr) => {
            function!(panel.$name, |_lua,
                                    window,
                                    (label, value, options)|
             -> (String, $type, Value) {
                let mut options = read_options::<FieldOptions>(options)?;
                options.id = window.id(&options.id, &label);
                if options.label.is_empty() {
                    options.label = label;
                }
                let accept: fn(&Json) -> Option<$type> = $accept;
                let event = window.events.remove(&options.id);
                let value = event.as_ref().and_then(accept).unwrap_or(value);
                window.put(Node::$node(value.clone(), options))?;
                Ok(value)
            });
        };
    }
    let _ = |json: &Json| json.as_f64();
    field!("input", Input, String, |json| json
        .as_str()
        .map(str::to_owned));
    field!("search", Search, String, |json| json
        .as_str()
        .map(str::to_owned));
    field!("number", Number, f64, |json| json.as_f64());
    field!("slider", Slider, f64, |json| json.as_f64());
    field!("checkbox", Checkbox, bool, |json| json.as_bool());
    function!(panel."dropdown", |lua, window, (label, value, choices, options)| -> (String, Value, Value, Value) {
        let mut options = read_options::<FieldOptions>(options)?;
        options.id = window.id(&options.id, &label);
        if options.label.is_empty() {
            options.label = label;
        }
        let (items, ids) = read_items(choices)?;
        let event = window.events.remove(&options.id);
        let value = match picked(event, &items, &ids) {
            Some(value) => to_lua(lua, &value).map_err(text)?,
            None => value,
        };
        window.put(Node::Dropdown(as_text(value.clone())?, items, options))?;
        Ok(value)
    });
    function!(panel."tabs", |lua, window, (name, value, choices, options)| -> (String, Value, Value, Value) {
        let mut options = read_options::<TabsOptions>(options)?;
        options.id = window.id(&options.id, &name);
        let (items, ids) = read_items(choices)?;
        let event = window.events.remove(&options.id);
        let value = match picked(event, &items, &ids) {
            Some(value) => to_lua(lua, &value).map_err(text)?,
            None => value,
        };
        window.put(Node::Tabs(as_text(value.clone())?, items, options))?;
        Ok(value)
    });
    macro_rules! items {
        ($name:literal, $node:ident) => {
            function!(panel.$name, |lua,
                                    window,
                                    (name, items, options)|
             -> (String, Value, Value) {
                let mut options = read_options::<GridOptions>(options)?;
                options.id = window.id(&options.id, &name);
                let (items, ids) = read_items(items)?;
                let event = window.events.remove(&options.id);
                let clicked = picked(event, &items, &ids).unwrap_or_default();
                window.put(Node::$node(items, options))?;
                to_lua(lua, &clicked).map_err(text)
            });
        };
    }
    items!("grid", Grid);
    items!("list", List);
    function!(panel."wantsMore", |_lua, window, name| -> String {
        Ok(window.events.remove(&format!("{name}\nmore")).is_some())
    });
    function!(panel."image", |_lua, window, (source, options)| -> (String, Value) {
        window.put(Node::Image(source, read_options(options)?))
    });
    function!(panel."badge", |_lua, window, (content, options)| -> (String, Value) {
        window.put(Node::Badge(content, read_options(options)?))
    });
    function!(panel."link", |_lua, window, (label, address, options)| -> (String, String, Value) {
        window.put(Node::Link(label, address, read_options(options)?))
    });
    function!(panel."listen", |_lua, window, (source, options)| -> (String, Value) {
        window.put(Node::Listen(source, read_options(options)?))
    });
    function!(panel."progress", |_lua, window, (part, options)| -> (Option<f32>, Value) {
        let part = part.map(|part| part.clamp(0.0, 1.0));
        window.put(Node::Progress(part, read_options(options)?))
    });
    function!(panel."notice", |_lua, window, (title, content, icon)| -> (String, Option<String>, Option<String>) {
        let options = NoticeOptions { text: content.unwrap_or_default(), ..Default::default() };
        window.put(Node::Notice(title, options, icon.unwrap_or_default()))
    });
    function!(panel."separator", |_lua, window, ()| -> () { window.put(Node::Separator) });
    function!(panel."space", |_lua, window, size| -> Option<f32> {
        window.put(Node::Space(size.unwrap_or(8.0).clamp(0.0, 1000.0)))
    });
    function!(panel."title", |_lua, window, title| -> String {
        window.title = Some(title);
        Ok(())
    });
    function!(panel."width", |_lua, window, ()| -> () { Ok(window.look.width) });
    function!(panel."height", |_lua, window, ()| -> () { Ok(window.look.height) });
    function!(panel."refresh", |_lua, window, seconds| -> f64 {
        let seconds = Duration::from_secs_f64(seconds.clamp(0.03, 86400.0));
        let at = Instant::now() + seconds;
        window.refresh = Some(window.refresh.map_or(at, |other| other.min(at)));
        Ok(())
    });

    // Groups call a function that draws what is in them.
    macro_rules! group {
        ($name:literal, |$children:ident, $options:ident| $node:expr) => {{
            let shared = window.cloned();
            panel.set(
                $name,
                lua.create_function(move |_, (content, options): (Function, Value)| {
                    let shared = shared
                        .as_ref()
                        .ok_or_else(|| mlua::Error::external(ONLY_WINDOWS))?;
                    let wrong = |error| mlua::Error::external(format!("panel.{}: {error}", $name));
                    #[allow(unused_mut)]
                    let mut $options = read_options::<GroupOptions>(options).map_err(wrong)?;
                    let $children = inside(shared, &content)?;
                    if $name == "scroll" {
                        $options.id = shared.borrow_mut().id(&$options.id, "scroll");
                    }
                    shared.borrow_mut().put($node).map_err(wrong)
                })?,
            )?;
        }};
    }
    group!("row", |children, options| Node::Row(children, options));
    group!("column", |children, options| Node::Column(
        children, options
    ));
    group!("box", |children, options| Node::Box(children, options));
    group!("scroll", |children, options| Node::Scroll(
        children, options
    ));
    let shared = window.cloned();
    panel.set(
        "section",
        lua.create_function(
            move |_, (title, content, options): (String, Function, Value)| {
                let shared = shared
                    .as_ref()
                    .ok_or_else(|| mlua::Error::external(ONLY_WINDOWS))?;
                let mut options = read_options::<GroupOptions>(options)
                    .map_err(|error| mlua::Error::external(format!("panel.section: {error}")))?;
                options.id = shared.borrow_mut().id(&options.id, &title);
                let children = inside(shared, &content)?;
                shared
                    .borrow_mut()
                    .put(Node::Section(title, children, options))
                    .map_err(mlua::Error::external)
            },
        )?,
    )?;

    // ---- The editor
    function!(editor."place", |_lua, window, ()| -> () { Ok(window.look.place.clone()) });
    function!(editor."useLabel", |_lua, window, path| -> String {
        Ok(use_kind(&path).and_then(|kind| window.look.uses.get(kind).cloned()))
    });
    function!(editor."use", |_lua, window, (path, entities)| -> (String, Option<Vec<u64>>) {
        if !window.root.join(&path).is_file() {
            return Err(format!("the project has no file {path}"));
        }
        (window.tell)(ToEditor::Do(Action::Use(path, entities)));
        Ok(())
    });
    function!(editor."showFile", |_lua, window, path| -> String {
        (window.tell)(ToEditor::Do(Action::Show(path)));
        Ok(())
    });
    function!(editor."openPage", |_lua, window, address| -> String {
        if !(address.starts_with("https://") || address.starts_with("http://")) {
            return Err(format!("{address:?} is not the address of a page"));
        }
        (window.tell)(ToEditor::Do(Action::Open(address)));
        Ok(())
    });
    function!(editor."findPlugins", |_lua, window, query| -> Option<String> {
        (window.tell)(ToEditor::Do(Action::Plugins(query.unwrap_or_default())));
        Ok(())
    });
    function!(editor."close", |_lua, window, ()| -> () {
        (window.tell)(ToEditor::Do(Action::Close));
        Ok(())
    });

    // ---- Jobs
    function!(editor."start", |_lua, window, (function, argument, script)| -> (String, Value, Option<String>) {
        let task = Task::Call {
            script: script.unwrap_or_else(|| window.script.clone()),
            function,
            argument: to_json(argument).map_err(text)?,
        };
        let plugin = window.plugin.clone();
        Ok(window.start(&plugin, task, Box::new(Ok)))
    });
    function!(editor."job", |lua, window, id| -> u64 {
        let work = window.work(id)?;
        let stopped = work.cancel.load(Ordering::Relaxed);
        let (result, error) = match &work.result {
            Some(Ok(result)) => (result.clone(), None),
            Some(Err(error)) if !stopped => (Json::Null, Some(error.clone())),
            _ => (Json::Null, None),
        };
        let job = serde_json::json!({
            "running": work.result.is_none(),
            "stopped": stopped,
            "error": error,
            "received": work.progress.received,
            "part": work.progress.size.filter(|size| *size > 0)
                .map(|size| (work.progress.current as f64 / size as f64).min(1.0)),
            "result": result,
        });
        to_lua(lua, &job).map_err(text)
    });
    function!(editor."stop", |_lua, window, id| -> u64 {
        window.work(id)?.cancel.store(true, Ordering::Relaxed);
        Ok(())
    });

    // ---- Libraries of assets
    let known = Rc::new(RefCell::new(None::<Vec<Library>>));
    let find = {
        let (known, root) = (known.clone(), root.to_owned());
        move |id: usize| {
            known
                .borrow_mut()
                .get_or_insert_with(|| libraries::libraries(&root))
                .get(id.wrapping_sub(1))
                .cloned()
                .ok_or_else(|| format!("there is no library {id}"))
        }
    };
    {
        let root = root.to_owned();
        editor.set(
            "libraries",
            lua.create_function(move |lua, ()| {
                let found = libraries::libraries(&root);
                let list: Vec<Json> = found
                    .iter()
                    .enumerate()
                    .map(|(index, library)| {
                        serde_json::json!({
                            "id": index + 1,
                            "title": library.title,
                            "website": library.website,
                            "types": library.types,
                        })
                    })
                    .collect();
                *known.borrow_mut() = Some(found);
                to_lua(lua, &list.into())
            })?,
        )?;
    }
    let library = find.clone();
    function!(editor."searchLibrary", |_lua, window, (id, search)| -> (usize, Value) {
        let library = library(id)?;
        #[derive(Deserialize)]
        #[serde(default, deny_unknown_fields)]
        struct Search {
            r#type: Json,
            query: String,
            offset: usize,
            license: LicenseFilter,
        }
        impl Default for Search {
            fn default() -> Self {
                Self { r#type: Json::Null, query: String::new(), offset: 0, license: LicenseFilter::Any }
            }
        }
        let search: Search = read_options(search)?;
        let license = search.license;
        let task = Task::Search {
            library: library.index,
            kind: serde_json::from_value(search.r#type).map_err(|error| format!("type: {error}"))?,
            license,
            query: search.query,
            offset: search.offset,
        };
        let read = move |answer| {
            let assets = libraries::read_assets(answer)?;
            // The next page starts after all of them.
            let count = assets.len();
            let shown: Vec<_> = assets
                .iter()
                .filter(|asset| license.allows(&asset.license))
                .map(libraries::Asset::to_json)
                .collect();
            Ok(serde_json::json!({ "assets": shown, "count": count }))
        };
        Ok(window.start(&library.plugin, task, Box::new(read)))
    });
    let library = find.clone();
    function!(editor."assetDetails", |_lua, window, (id, asset)| -> (usize, Value) {
        let library = library(id)?;
        let asset = libraries::Asset::read(to_json(asset).map_err(text)?)?;
        let task = Task::Details { library: library.index, asset: asset.to_json() };
        let read = move |answer| Ok(libraries::with_details(&asset, answer)?.to_json());
        Ok(window.start(&library.plugin, task, Box::new(read)))
    });
    let library = find.clone();
    function!(editor."installAsset", |_lua, window, (id, kind, asset, choice)| -> (usize, String, Value, Option<String>) {
        let library = library(id)?;
        let kind = serde_json::from_value(kind.into()).map_err(|error| error.to_string())?;
        let asset = libraries::Asset::read(to_json(asset).map_err(text)?)?;
        let task = libraries::install_task(library.index, kind, &asset, &choice.unwrap_or_default());
        Ok(window.start(&library.plugin, task, Box::new(Ok)))
    });
    let project = root.to_owned();
    editor.set(
        "installedAsset",
        lua.create_function(move |lua, (id, kind, asset): (usize, String, String)| {
            let find = || {
                let library = find(id)?;
                let kind =
                    serde_json::from_value(kind.into()).map_err(|error| error.to_string())?;
                let folder = libraries::asset_folder(kind, &library.title, &asset);
                let files = if libraries::installed(&project, &folder) {
                    libraries::files(&project, &folder)
                } else {
                    Vec::new()
                };
                Ok(serde_json::json!({
                    "folder": folder,
                    "installed": libraries::installed(&project, &folder),
                    "main": libraries::main_file(kind, &files),
                    "files": files,
                }))
            };
            let found = find().map_err(|error: String| {
                mlua::Error::external(format!("editor.installedAsset: {error}"))
            })?;
            to_lua(lua, &found)
        })?,
    )?;
    editor.set(
        "licenseTerms",
        lua.create_function(|lua, license: String| {
            let terms = Terms::of(&license);
            let color = match terms {
                Terms::Free => "good",
                Terms::Credit => "info",
                Terms::ShareAlike => "warning",
                Terms::Restricted => "bad",
                Terms::Unknown => "dim",
            };
            to_lua(
                lua,
                &serde_json::json!({ "meaning": terms.meaning(), "color": color }),
            )
        })?,
    )?;
    lua.globals().set("panel", panel)
}

/// What `content` draws.
fn inside(window: &Shared, content: &Function) -> mlua::Result<Vec<Node>> {
    window.borrow_mut().groups.push(Vec::new());
    let result = content.call::<Value>(());
    let children = window.borrow_mut().groups.pop().unwrap_or_default();
    result.map(|_| children)
}

#[cfg(test)]
#[path = "windows_tests.rs"]
mod tests;

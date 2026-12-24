//! Shared external-language adapter over the existing engine values; no duplicate engine bindings.
//! A private pipe keeps the interpreter isolated from the host's Lua lifetime.
use base64::Engine as _;
use mlua::{Lua, MultiValue, ObjectLike, Value};
use serde_json::{Value as Json, json};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    io::{BufRead, BufReader, BufWriter, Write},
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    rc::Rc,
};

/// Borrow either the readable control-message envelope or the compact hot-path
/// tuples without allocating a second map. Values retain the same wire codec.
struct WireMessage<'a>(&'a Json);
impl<'a> WireMessage<'a> {
    fn get(&self, key: &str) -> Option<&'a Json> {
        let Some(values) = self.0.as_array() else {
            return self.0.get(key);
        };
        let op = values.first()?.as_str()?;
        let index = match (op, key) {
            (_, "op") => 0,
            ("result", "value") => 1,
            ("result", "error") => 2,
            ("result", "release") => 3,
            ("callback", "id") => 1,
            ("callback", "args") => 2,
            ("callback", "release_callbacks") => 3,
            ("get" | "member" | "set" | "call" | "invoke", "id") => 1,
            ("get" | "member" | "set" | "invoke", "key") => 2,
            ("call" | "invoke", "args") | ("set", "value") => 3,
            ("get" | "member" | "set" | "call" | "invoke", "release") => 4,
            _ => return None,
        };
        values.get(index)
    }
}
impl std::ops::Index<&str> for WireMessage<'_> {
    type Output = Json;
    fn index(&self, key: &str) -> &Json {
        self.get(key).unwrap_or(&Json::Null)
    }
}

pub(crate) const WORKER: &str = concat!(include_str!("python_component.py"), include_str!("python_worker.py"));

/// Project runtime selection. Keep explicit worker constructors available for
/// cross-backend tests and for installations using an external interpreter.
pub(crate) enum ProjectRuntime {
    Worker(Rc<ScriptRuntime>),
    #[cfg(feature = "embedded-node")]
    Node(Rc<crate::native_runtime::NativeRuntime>),
    #[cfg(feature = "embedded-csharp")]
    CSharp(Rc<crate::csharp_embedded::EmbeddedCSharp>),
    #[cfg(feature = "embedded-python")]
    Python(Rc<crate::python_embedded::EmbeddedPython>),
}
impl ProjectRuntime {
    pub(crate) fn start(
        lua: &Lua,
        root: &Path,
        language: crate::ProjectLanguage,
    ) -> mlua::Result<Self> {
        use crate::ProjectLanguage;
        if matches!(
            language,
            ProjectLanguage::JavaScript | ProjectLanguage::TypeScript
        ) {
            let backend = std::env::var("NEOLOVE_NODE_BACKEND").unwrap_or_else(|_| "auto".into());
            match backend.as_str() {
                "auto" if std::env::var_os("NEOLOVE_NODE").is_some() => (),
                "auto" | "embedded" => {
                    #[cfg(feature = "embedded-node")]
                    return crate::native_runtime::NativeRuntime::start_javascript(lua, root)
                        .map(Self::Node);
                    #[cfg(not(feature = "embedded-node"))]
                    if backend == "embedded" {
                        return Err(mlua::Error::external(
                            "Embedded Node requires building NeoLOVE with --features embedded-node",
                        ));
                    }
                }
                "worker" => (),
                _ => {
                    return Err(mlua::Error::external(
                        "NEOLOVE_NODE_BACKEND must be auto, embedded, or worker",
                    ));
                }
            }
            return ScriptRuntime::start_javascript(lua, root).map(Self::Worker);
        }
        if language == ProjectLanguage::CSharp {
            let backend = std::env::var("NEOLOVE_CSHARP_BACKEND").unwrap_or_else(|_| "auto".into());
            match backend.as_str() {
                "auto" | "embedded" => {
                    #[cfg(feature = "embedded-csharp")]
                    return crate::csharp_embedded::EmbeddedCSharp::start(lua, root)
                        .map(Self::CSharp);
                    #[cfg(not(feature = "embedded-csharp"))]
                    if backend == "embedded" {
                        return Err(mlua::Error::external(
                            "Embedded C# requires building NeoLOVE with --features embedded-csharp",
                        ));
                    }
                }
                "worker" => (),
                _ => {
                    return Err(mlua::Error::external(
                        "NEOLOVE_CSHARP_BACKEND must be auto, embedded, or worker",
                    ));
                }
            }
            return ScriptRuntime::start_csharp(lua, root).map(Self::Worker);
        }
        if language == ProjectLanguage::Python {
            let backend = std::env::var("NEOLOVE_PYTHON_BACKEND").unwrap_or_else(|_| "auto".into());
            match backend.as_str() {
                // An explicitly selected executable may supply a virtualenv or
                // a different Python installation. Keep honoring that choice.
                "auto" if std::env::var_os("NEOLOVE_PYTHON").is_some() => (),
                "auto" | "embedded" => {
                    #[cfg(feature = "embedded-python")]
                    return crate::python_embedded::EmbeddedPython::start(lua, root)
                        .map(Self::Python);
                    #[cfg(not(feature = "embedded-python"))]
                    if backend == "embedded" {
                        return Err(mlua::Error::external(
                            "Embedded Python requires building NeoLOVE with --features embedded-python",
                        ));
                    }
                }
                "worker" => (),
                _ => {
                    return Err(mlua::Error::external(
                        "NEOLOVE_PYTHON_BACKEND must be auto, embedded, or worker",
                    ));
                }
            }
            return ScriptRuntime::start(lua, root).map(Self::Worker);
        }
        match language {
            ProjectLanguage::CSharp => ScriptRuntime::start_csharp(lua, root),
            ProjectLanguage::JavaScript | ProjectLanguage::TypeScript => {
                ScriptRuntime::start_javascript(lua, root)
            }
            _ => Err(mlua::Error::external(
                "Luau does not require an external project runtime",
            )),
        }
        .map(Self::Worker)
    }
    /// Defines `requirePython` and its siblings for the languages the project
    /// itself is not written in. A runtime starts when its first script loads,
    /// which also replaces these functions with its own.
    pub(crate) fn install_loaders(
        lua: &Lua,
        root: &Path,
        project: crate::ProjectLanguage,
        started: &Rc<RefCell<Vec<Rc<Self>>>>,
    ) -> mlua::Result<()> {
        use crate::ProjectLanguage;
        for (language, loader) in [
            (ProjectLanguage::Python, "requirePython"),
            (ProjectLanguage::CSharp, "requireCSharp"),
            (ProjectLanguage::JavaScript, "requireJavaScript"),
        ] {
            let own = language == project
                || (language, project) == (ProjectLanguage::JavaScript, ProjectLanguage::TypeScript);
            if own {
                continue;
            }
            let root = root.to_path_buf();
            let started = Rc::downgrade(started);
            let start = lua.create_function(move |lua, path: String| {
                let started = started
                    .upgrade()
                    .ok_or_else(|| mlua::Error::external("Script runtime has stopped"))?;
                let runtime = Self::start(lua, &root, language)?;
                started.borrow_mut().push(Rc::new(runtime));
                lua.globals().get::<mlua::Function>(loader)?.call::<Value>(path)
            })?;
            lua.globals().set(loader, start)?;
        }
        Ok(())
    }
    pub(crate) fn run(&self, lua: &Lua, path: &Path) -> mlua::Result<()> {
        match self {
            Self::Worker(runtime) => runtime.run(lua, path),
            #[cfg(feature = "embedded-node")]
            Self::Node(runtime) => runtime.run(path),
            #[cfg(feature = "embedded-csharp")]
            Self::CSharp(runtime) => runtime.run(path),
            #[cfg(feature = "embedded-python")]
            Self::Python(runtime) => runtime.run(path),
        }
    }
    pub(crate) fn tick(&self) -> mlua::Result<()> {
        #[cfg(feature = "embedded-node")]
        if let Self::Node(runtime) = self {
            runtime.tick()?;
        }
        Ok(())
    }
}

pub(crate) fn command() -> Command {
    Command::new(crate::language_tools::python())
}

struct ObjectHandle {
    value: Value,
    leases: usize,
    key: Option<(&'static str, usize)>,
}

pub(crate) struct ScriptRuntime {
    child: RefCell<Child>,
    input: RefCell<BufWriter<ChildStdin>>,
    output: RefCell<BufReader<ChildStdout>>,
    read_buffer: RefCell<String>,
    values: RefCell<HashMap<u64, ObjectHandle>>,
    object_ids: RefCell<HashMap<(&'static str, usize), u64>>,
    /// Global tables captured before project code runs, mapped to the shape id
    /// describing their callable members.
    namespaces: HashMap<usize, u32>,
    methods: HashSet<&'static str>,
    next_id: Cell<u64>,
    stable_proxies: bool,
    released_callbacks: Rc<RefCell<Vec<u64>>>,
    /// Interned bound-method name sets. A proxy carries only its shape id, and
    /// a worker fetches each set once, so `obj.method(...)` resolves without a
    /// round trip for the lookup. See [`ScriptRuntime::shape_of`].
    shapes: RefCell<Shapes>,
}

/// Deduplicated method-name sets shared by every object of the same shape.
#[derive(Default)]
struct Shapes {
    names: Vec<Vec<String>>,
    ids: HashMap<Vec<String>, u32>,
}

impl Shapes {
    /// Intern one sorted name set, reusing the id when an identical set — every
    /// entity builds its own metadata table with the same keys — is already known.
    fn intern(&mut self, mut names: Vec<String>) -> u32 {
        names.sort_unstable();
        if let Some(id) = self.ids.get(&names) {
            return *id;
        }
        let id = self.names.len() as u32;
        self.names.push(names.clone());
        self.ids.insert(names, id);
        id
    }
}

/// Key holding a table's interned shape id inside its `__neolove_bound_methods`
/// table. Caching it there keeps repeat encodes O(1) and, unlike a pointer-keyed
/// cache, stays correct when Lua reuses the address of a collected table.
const SHAPE_KEY: &str = "__neolove_shape";

/// Binary payloads travel as base64. A JSON array of integers cost roughly four
/// bytes of wire per byte of data plus a boxed number per element on both sides,
/// which made image, audio and network buffers the slowest values to pass.
fn encode_bytes(bytes: &[u8]) -> Json {
    json!(base64::engine::general_purpose::STANDARD.encode(bytes))
}

fn decode_bytes(value: &Json) -> mlua::Result<Vec<u8>> {
    match value {
        Json::String(text) => base64::engine::general_purpose::STANDARD
            .decode(text)
            .map_err(mlua::Error::external),
        // Older payload shape, still accepted so a worker and host that differ
        // by a build do not corrupt binary data.
        Json::Array(values) => Ok(values
            .iter()
            .map(|v| v.as_u64().unwrap_or(0) as u8)
            .collect()),
        _ => Err(mlua::Error::external("invalid binary payload")),
    }
}
/// Watch briefly for data. A worker usually answers within microseconds, and
/// noticing that is much faster than being put to sleep and woken again.
#[cfg(unix)]
fn watch_pipe(pipe: &impl std::os::fd::AsRawFd) {
    const LIMIT: std::time::Duration = std::time::Duration::from_micros(50);
    #[repr(C)]
    struct PollFd {
        fd: std::ffi::c_int,
        events: std::ffi::c_short,
        revents: std::ffi::c_short,
    }
    #[cfg(target_os = "macos")]
    type Count = std::ffi::c_uint;
    #[cfg(not(target_os = "macos"))]
    type Count = std::ffi::c_ulong;
    unsafe extern "C" {
        fn poll(fds: *mut PollFd, count: Count, timeout: std::ffi::c_int) -> std::ffi::c_int;
    }
    // With one processor, watching would only keep the worker from running.
    static WORTH_IT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !WORTH_IT.get_or_init(|| std::thread::available_parallelism().is_ok_and(|count| count.get() > 1)) {
        return;
    }
    const POLLIN: std::ffi::c_short = 1;
    let mut fd = PollFd { fd: pipe.as_raw_fd(), events: POLLIN, revents: 0 };
    let start = std::time::Instant::now();
    // SAFETY: `fd` is one valid entry, and the call returns immediately.
    while unsafe { poll(&mut fd, 1, 0) } == 0 && start.elapsed() < LIMIT {
        std::hint::spin_loop();
    }
}

struct CallbackLease {
    id: u64,
    released: Rc<RefCell<Vec<u64>>>,
}
impl CallbackLease {
    fn id(&self) -> u64 {
        self.id
    }
}
impl Drop for CallbackLease {
    fn drop(&mut self) {
        self.released.borrow_mut().push(self.id);
    }
}
impl Drop for ScriptRuntime {
    fn drop(&mut self) {
        let child = self.child.get_mut();
        let _ = child.kill();
        let _ = child.wait();
    }
}
impl ScriptRuntime {
    pub fn start(lua: &Lua, root: &Path) -> mlua::Result<Rc<Self>> {
        let mut command = command();
        command.args(["-u", "-c", WORKER]);
        Self::start_with(lua, root, command, "Python", "requirePython")
    }
    pub fn start_javascript(lua: &Lua, root: &Path) -> mlua::Result<Rc<Self>> {
        let mut command =
            Command::new(crate::language_tools::node());
        command.args([
            "--experimental-strip-types",
            "-e",
            include_str!("javascript_worker.cjs"),
        ]);
        Self::start_with(
            lua,
            root,
            command,
            "JavaScript/TypeScript (V8)",
            "requireJavaScript",
        )
    }
    pub fn start_csharp(lua: &Lua, root: &Path) -> mlua::Result<Rc<Self>> {
        let command = crate::csharp_runtime::prepare(root).map_err(mlua::Error::external)?;
        Self::start_with(lua, root, command, "C#", "requireCSharp")
    }
    fn start_with(
        lua: &Lua,
        root: &Path,
        mut command: Command,
        language: &str,
        loader: &str,
    ) -> mlua::Result<Rc<Self>> {
        let needs = match loader {
            "requirePython" => crate::ProjectLanguage::Python,
            "requireCSharp" => crate::ProjectLanguage::CSharp,
            _ => crate::ProjectLanguage::JavaScript,
        };
        let mut child = command.current_dir(root).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn()
            .map_err(|e| mlua::Error::external(format!("could not start {language}: {e}; {}", crate::language_tools::how_to_get(needs))))?;
        // Namespace tables live for the whole process, so their callable members
        // are interned once here and every later encode is a hash lookup.
        let mut shapes = Shapes::default();
        let mut namespaces = HashMap::new();
        for pair in lua.globals().pairs::<Value, Value>() {
            let Ok((_, Value::Table(table))) = pair else {
                continue;
            };
            let names = table
                .clone()
                .pairs::<String, Value>()
                .filter_map(|pair| match pair.ok()? {
                    (name, Value::Function(_)) => Some(name),
                    _ => None,
                })
                .collect();
            namespaces.insert(table.to_pointer() as usize, shapes.intern(names));
        }
        let runtime = Rc::new(Self {
            input: RefCell::new(BufWriter::new(child.stdin.take().expect("stdin is piped"))),
            output: RefCell::new(BufReader::new(child.stdout.take().expect("stdout is piped"))),
            read_buffer: RefCell::new(String::with_capacity(1024)),
            child: RefCell::new(child),
            values: RefCell::new(HashMap::new()),
            object_ids: RefCell::new(HashMap::new()),
            namespaces,
            shapes: RefCell::new(shapes),
            methods: include_str!("project_template/neolove_engine_api.d.luau")
                .lines()
                .filter_map(|line| {
                    let (name, signature) = line.trim().split_once(':')?;
                    signature.trim_start().starts_with("(self:").then_some(name)
                })
                .collect(),
            next_id: Cell::new(1),
            stable_proxies: language.starts_with("JavaScript"),
            released_callbacks: Rc::new(RefCell::new(Vec::new())),
        });
        let weak = Rc::downgrade(&runtime);
        lua.globals().set(
            loader,
            lua.create_function(move |lua, path: String| {
                let runtime = weak
                    .upgrade()
                    .ok_or_else(|| mlua::Error::external("Script runtime has stopped"))?;
                runtime.request(lua, json!({"op":"module", "path":path}))
            })?,
        )?;
        runtime.request(lua, json!({"op":"init"}))?;
        Ok(runtime)
    }
    pub fn run(self: &Rc<Self>, lua: &Lua, path: &Path) -> mlua::Result<()> {
        self.request(lua, json!({"op":"run", "path":path.to_string_lossy()}))?;
        Ok(())
    }
    fn send(&self, message: &Json) -> mlua::Result<()> {
        let mut input = self.input.borrow_mut();
        // Serialize into one buffered message instead of a syscall per JSON token.
        // Flush before waiting so reentrant callbacks retain their ordering.
        serde_json::to_writer(&mut *input, message).map_err(mlua::Error::external)?;
        input
            .write_all(b"\n")
            .and_then(|_| input.flush())
            .map_err(mlua::Error::external)
    }
    fn read(&self) -> mlua::Result<Json> {
        let mut line = self.read_buffer.borrow_mut();
        line.clear();
        #[cfg(unix)]
        {
            let output = self.output.borrow();
            if output.buffer().is_empty() {
                watch_pipe(output.get_ref());
            }
        }
        if self
            .output
            .borrow_mut()
            .read_line(&mut line)
            .map_err(mlua::Error::external)?
            == 0
        {
            return Err(mlua::Error::external(
                "Script interpreter exited unexpectedly",
            ));
        }
        let result = serde_json::from_str(&line).map_err(mlua::Error::external);
        if line.capacity() > 1024 * 1024 && line.len() < 65536 {
            line.shrink_to(65536);
        }
        result
    }
    fn request(self: &Rc<Self>, lua: &Lua, mut message: Json) -> mlua::Result<Value> {
        let released = std::mem::take(&mut *self.released_callbacks.borrow_mut());
        if let Some(values) = message.as_array_mut() {
            debug_assert_eq!(values.first().and_then(Json::as_str), Some("callback"));
            values.push(json!(released));
        } else {
            message["release_callbacks"] = json!(released);
        }
        self.send(&message)?;
        loop {
            let message = self.read()?;
            let wire = WireMessage(&message);
            if wire["op"] == "result" {
                if let Some(error) = wire.get("error").and_then(Json::as_str) {
                    self.release(&message);
                    return Err(mlua::Error::external(error.to_owned()));
                }
                let result = self.decode(lua, &wire["value"]);
                self.release(&message);
                return result;
            }
            let result = self.dispatch(lua, &message);
            self.release(&message);
            self.send(&match result {
                Ok(value) => json!(["result", value]),
                Err(error) => json!(["result", null, error.to_string()]),
            })?;
        }
    }
    fn release(&self, message: &Json) {
        if let Some(ids) = WireMessage(message).get("release").and_then(Json::as_array) {
            let mut values = self.values.borrow_mut();
            for id in ids {
                if let Some(id) = id.as_u64() {
                    if let Some(handle) = values.get_mut(&id) {
                        handle.leases -= 1;
                        if handle.leases == 0 {
                            if let Some(key) = values.remove(&id).and_then(|handle| handle.key) {
                                self.object_ids.borrow_mut().remove(&key);
                            }
                        }
                    }
                }
            }
        }
    }
    fn encode(&self, value: Value) -> mlua::Result<Json> {
        Ok(match value {
            Value::Nil => Json::Null,
            Value::Boolean(value) => json!(value),
            Value::Integer(value) => json!(value),
            Value::Number(value) => {
                if value.is_finite() {
                    json!(value)
                } else {
                    json!({"float":value.to_string()})
                }
            }
            Value::String(value) => match value.to_str() {
                Ok(text) => json!(text.to_string()),
                Err(_) => json!({"bytes":encode_bytes(&value.as_bytes())}),
            },
            value => {
                let namespace = match &value {
                    Value::Table(t) => self.namespaces.get(&(t.to_pointer() as usize)).copied(),
                    _ => None,
                };
                let kind = match &value {
                    Value::Table(_) if namespace.is_some() => "namespace",
                    Value::Function(_) => "function",
                    Value::UserData(_) => "userdata",
                    Value::Buffer(_) => "buffer",
                    _ => "table",
                };
                let shape = match &value {
                    Value::Table(t) if namespace.is_none() => self.shape_of(t),
                    _ => namespace,
                };
                // Repeated callback arguments share a host value, while every
                // transmitted occurrence still owns a separately released lease.
                // Remove the pointer index with the final lease so a reused Lua
                // address can never identify an expired object.
                let pointer = value.to_pointer() as usize;
                let key = (pointer != 0).then(|| (value.type_name(), pointer));
                let existing = key.and_then(|key| self.object_ids.borrow().get(&key).copied());
                let id = if let Some(id) = existing {
                    self.values
                        .borrow_mut()
                        .get_mut(&id)
                        .expect("an object id lives as long as its handle")
                        .leases += 1;
                    id
                } else {
                    let id = self.next_id.get();
                    self.next_id.set(id + 1);
                    self.values.borrow_mut().insert(
                        id,
                        ObjectHandle {
                            value,
                            leases: 1,
                            key,
                        },
                    );
                    if let Some(key) = key {
                        self.object_ids.borrow_mut().insert(key, id);
                    }
                    id
                };
                let mut encoded = json!({"ref":id,"kind":kind});
                if self.stable_proxies {
                    encoded["identity"] = json!(id);
                }
                if let Some(shape) = shape {
                    encoded["shape"] = json!(shape);
                }
                encoded
            }
        })
    }
    fn decode(self: &Rc<Self>, lua: &Lua, value: &Json) -> mlua::Result<Value> {
        Ok(match value {
            Json::Null => Value::Nil,
            Json::Bool(v) => Value::Boolean(*v),
            Json::Number(v) => {
                if let Some(v) = v.as_i64() {
                    Value::Integer(v)
                } else {
                    Value::Number(v.as_f64().unwrap_or(f64::NAN))
                }
            }
            Json::String(v) => Value::String(lua.create_string(v)?),
            Json::Array(values) => {
                let table = lua.create_table()?;
                for (index, value) in values.iter().enumerate() {
                    table.raw_set(index + 1, self.decode(lua, value)?)?;
                }
                Value::Table(table)
            }
            Json::Object(object) => {
                if object.get("noop").and_then(Json::as_bool) == Some(true) {
                    return Ok(Value::Function(
                        lua.create_function(|_, _: MultiValue| Ok(()))?,
                    ));
                }
                if let Some(id) = object.get("ref").and_then(Json::as_u64) {
                    return self.value(id);
                }
                if let Some(id) = object.get("callback").and_then(Json::as_u64) {
                    let weak = Rc::downgrade(self);
                    let callback = CallbackLease {
                        id,
                        released: self.released_callbacks.clone(),
                    };
                    return Ok(Value::Function(lua.create_function(
                        move |lua, args: MultiValue| {
                            let runtime = weak.upgrade().ok_or_else(|| {
                                mlua::Error::external("Script runtime has stopped")
                            })?;
                            let args = args
                                .into_iter()
                                .map(|v| runtime.encode(v))
                                .collect::<mlua::Result<Vec<_>>>()?;
                            let result =
                                runtime.request(lua, json!(["callback", callback.id(), args]))?;
                            // Language tuples are marked explicitly for multiple return values.
                            if let Value::Table(table) = &result
                                && table.raw_get::<bool>("__script_returns").unwrap_or(false)
                            {
                                return (1..=table.raw_get::<usize>("__script_return_count")?)
                                    .map(|i| table.raw_get::<Value>(i))
                                    .collect::<mlua::Result<MultiValue>>();
                            }
                            Ok(MultiValue::from_vec(vec![result]))
                        },
                    )?));
                }
                if let Some(bytes) = object.get("bytes") {
                    return Ok(Value::Buffer(lua.create_buffer(decode_bytes(bytes)?)?));
                }
                if let Some(value) = object.get("float").and_then(Json::as_str) {
                    return Ok(Value::Number(value.parse().map_err(mlua::Error::external)?));
                }
                let table = lua.create_table()?;
                if let Some(pairs) = object.get("dict").and_then(Json::as_array) {
                    for pair in pairs {
                        table.raw_set(self.decode(lua, &pair[0])?, self.decode(lua, &pair[1])?)?;
                    }
                } else if let Some(values) = object.get("returns").and_then(Json::as_array) {
                    table.raw_set("__script_returns", true)?;
                    table.raw_set("__script_return_count", values.len())?;
                    for (index, value) in values.iter().enumerate() {
                        table.raw_set(index + 1, self.decode(lua, value)?)?;
                    }
                } else {
                    return Err(mlua::Error::external("invalid script bridge value"));
                }
                Value::Table(table)
            }
        })
    }
    /// The interned shape id for a table that declares bound methods, or `None`
    /// when it has none and the worker must fall back to a `member` lookup.
    ///
    /// The id is memoized inside the metadata table on first use, so entities —
    /// which each build their own metadata table with identical keys — cost one
    /// scan apiece and share a single shape.
    ///
    /// A shape names members, never their values: `invoke` re-reads the member
    /// on every call, so replacing a method keeps working. Only replacing one
    /// with a value that is not callable and then *reading* rather than calling
    /// it would notice, and the worker falls back to a `member` lookup for every
    /// name a shape does not list.
    fn shape_of(&self, table: &mlua::Table) -> Option<u32> {
        let Ok(Value::Table(metadata)) = table.raw_get::<Value>("__neolove_bound_methods") else {
            return None;
        };
        if let Ok(shape) = metadata.raw_get::<u32>(SHAPE_KEY) {
            return Some(shape);
        }
        let names = metadata
            .clone()
            .pairs::<String, Value>()
            .filter_map(|pair| match pair.ok()? {
                (name, Value::Boolean(true)) if name != SHAPE_KEY => Some(name),
                _ => None,
            })
            .collect();
        let shape = self.shapes.borrow_mut().intern(names);
        metadata.raw_set(SHAPE_KEY, shape).ok()?;
        Some(shape)
    }
    fn value(&self, id: u64) -> mlua::Result<Value> {
        self.values
            .borrow()
            .get(&id)
            .map(|handle| handle.value.clone())
            .ok_or_else(|| mlua::Error::external("engine object has expired"))
    }
    fn member(&self, object: &Value, key: Value) -> mlua::Result<(Value, bool)> {
        let namespace = matches!(object, Value::Table(t) if self.namespaces.contains_key(&(t.to_pointer() as usize)));
        crate::script_values::resolve_member(object, key, namespace, &self.methods)
    }
    fn fields(self: &Rc<Self>, lua: &Lua, message: &Json, write: bool) -> mlua::Result<Json> {
        let objects = message["objects"]
            .as_array()
            .ok_or_else(|| mlua::Error::external("field batches require an object array"))?;
        let fields = message["fields"]
            .as_array()
            .ok_or_else(|| mlua::Error::external("field batches require field names"))?;
        let keys = fields
            .iter()
            .map(|field| {
                let name = field
                    .as_str()
                    .ok_or_else(|| mlua::Error::external("field names must be strings"))?;
                Ok(Value::String(lua.create_string(name)?))
            })
            .collect::<mlua::Result<Vec<_>>>()?;
        let objects = objects
            .iter()
            .map(|id| {
                let value = self.value(
                    id.as_u64()
                        .ok_or_else(|| mlua::Error::external("invalid engine object id"))?,
                )?;
                if !matches!(value, Value::Table(_) | Value::UserData(_)) {
                    return Err(mlua::Error::external("engine object has no fields"));
                }
                Ok(value)
            })
            .collect::<mlua::Result<Vec<_>>>()?;
        if write {
            let rows = message["rows"]
                .as_array()
                .ok_or_else(|| mlua::Error::external("field writes require value rows"))?;
            if rows.len() != objects.len()
                || rows
                    .iter()
                    .any(|row| row.as_array().is_none_or(|row| row.len() != keys.len()))
            {
                return Err(mlua::Error::external(
                    "field write dimensions must match objects and field names",
                ));
            }
            // Validate and retain all values before writing. In particular,
            // callbacks in rows after a failed setter still get normal leases.
            let rows = rows
                .iter()
                .map(|row| {
                    row.as_array()
                        .ok_or_else(|| mlua::Error::external("every row must be a list"))?
                        .iter()
                        .map(|value| self.decode(lua, value))
                        .collect::<mlua::Result<Vec<_>>>()
                })
                .collect::<mlua::Result<Vec<_>>>()?;
            for (row, (object, values)) in objects.iter().zip(rows).enumerate() {
                for (column, (key, value)) in keys.iter().zip(values).enumerate() {
                    crate::script_values::write_field(object, key, value).map_err(|error| {
                        mlua::Error::external(format!(
                            "field write at row {row}, column {column} failed: {error}"
                        ))
                    })?;
                }
            }
            Ok(Json::Null)
        } else {
            // Do not allocate outgoing proxy leases until every getter succeeds.
            // Otherwise a later failing getter would strand earlier handles.
            let rows = objects
                .iter()
                .enumerate()
                .map(|(row, object)| {
                    keys.iter()
                        .enumerate()
                        .map(|(column, key)| {
                            crate::script_values::read_field(object, key).map_err(|error| {
                                mlua::Error::external(format!(
                                    "field read at row {row}, column {column} failed: {error}"
                                ))
                            })
                        })
                        .collect::<mlua::Result<Vec<_>>>()
                })
                .collect::<mlua::Result<Vec<_>>>()?;
            let rows = rows
                .into_iter()
                .map(|row| {
                    let items = row
                        .into_iter()
                        .map(|value| self.encode(value))
                        .collect::<mlua::Result<Vec<_>>>()?;
                    Ok(json!({"items":items}))
                })
                .collect::<mlua::Result<Vec<_>>>()?;
            Ok(json!({"items":rows}))
        }
    }
    fn dispatch(self: &Rc<Self>, lua: &Lua, message: &Json) -> mlua::Result<Json> {
        let message = WireMessage(message);
        let op = message["op"].as_str().unwrap_or_default();
        if op == "read_fields" || op == "write_fields" {
            return self.fields(lua, message.0, op == "write_fields");
        }
        if op == "call_many" || op == "invoke_many" {
            let rows = message["rows"]
                .as_array()
                .ok_or_else(|| mlua::Error::external("bulk calls require argument rows"))?;
            // Validate the full envelope before performing any side effects.
            if rows.iter().any(|row| !row.is_array()) {
                return Err(mlua::Error::external(
                    "each bulk argument row must be an array",
                ));
            }
            let object = self.value(
                message["id"]
                    .as_u64()
                    .ok_or_else(|| mlua::Error::external("missing engine object id"))?,
            )?;
            let key = if op == "invoke_many" {
                self.decode(lua, &message["key"])?
            } else {
                Value::Nil
            };
            // Acquire callback leases for every row before execution. If an
            // earlier operation fails, dropping the remaining rows releases
            // callbacks that were encoded by the worker but never invoked.
            let rows = rows
                .iter()
                .map(|row| {
                    row.as_array()
                        .ok_or_else(|| mlua::Error::external("every row must be a list"))?
                        .iter()
                        .map(|value| self.decode(lua, value))
                        .collect::<mlua::Result<MultiValue>>()
                })
                .collect::<mlua::Result<Vec<_>>>()?;
            for (index, mut args) in rows.into_iter().enumerate() {
                let result = (|| {
                    let callable = if op == "invoke_many" {
                        let (member, bound) = self.member(&object, key.clone())?;
                        if bound {
                            args.push_front(object.clone());
                        }
                        member
                    } else {
                        object.clone()
                    };
                    crate::script_values::call_value(callable, args)
                })();
                // Do not encode discarded results: returned objects must not
                // create worker leases that no proxy can ever release.
                result.map_err(|error| {
                    mlua::Error::external(format!("bulk call at index {index} failed: {error}"))
                })?;
            }
            return Ok(Json::Null);
        }
        if op == "methods" {
            let names: Vec<&str> = include_str!("project_template/neolove_engine_api.d.luau")
                .lines()
                .filter_map(|line| {
                    let (name, signature) = line.trim().split_once(':')?;
                    signature.trim_start().starts_with("(self:").then_some(name)
                })
                .collect();
            return Ok(json!(names));
        }
        if op == "shape" {
            let id = message["shape"].as_u64().unwrap_or_default() as usize;
            let shapes = self.shapes.borrow();
            return Ok(json!(shapes.names.get(id).cloned().unwrap_or_default()));
        }
        if op == "globals" {
            return Ok(json!(
                lua.globals()
                    .pairs::<String, Value>()
                    .filter_map(|v| v.ok().map(|(key, _)| key))
                    .filter(|key| !key.starts_with('_'))
                    .collect::<Vec<_>>()
            ));
        }
        if op == "global" {
            return self.encode(
                lua.globals()
                    .get(message["key"].as_str().unwrap_or_default())?,
            );
        }
        let object = self.value(
            message["id"]
                .as_u64()
                .ok_or_else(|| mlua::Error::external("missing engine object id"))?,
        )?;
        match op {
            "bytes" => match object {
                Value::Buffer(b) => Ok(json!({"bytes":encode_bytes(&b.to_vec())})),
                _ => Err(mlua::Error::external("object is not a buffer")),
            },
            "member" | "invoke" => {
                let key = self.decode(lua, &message["key"])?;
                let (member, bound) = self.member(&object, key)?;
                if op == "member" {
                    if bound {
                        let Value::Function(function) = member else {
                            unreachable!()
                        };
                        let receiver = object.clone();
                        return self.encode(Value::Function(lua.create_function(
                            move |_, mut args: MultiValue| {
                                args.push_front(receiver.clone());
                                function.call::<MultiValue>(args)
                            },
                        )?));
                    }
                    return self.encode(member);
                }
                let mut args = message["args"]
                    .as_array()
                    .ok_or_else(|| mlua::Error::external("missing arguments"))?
                    .iter()
                    .map(|v| self.decode(lua, v))
                    .collect::<mlua::Result<MultiValue>>()?;
                if bound {
                    args.push_front(object);
                }
                let result: MultiValue = match member {
                    Value::Function(f) => f.call(args)?,
                    Value::Table(t) => t.call(args)?,
                    _ => return Err(mlua::Error::external("engine member is not callable")),
                };
                Ok(
                    json!({"results": result.into_iter().map(|v| self.encode(v)).collect::<mlua::Result<Vec<_>>>()?}),
                )
            }
            "get" => {
                let key = self.decode(lua, &message["key"])?;
                let value = match &object {
                    Value::Table(t) => t.get::<Value>(key)?,
                    Value::UserData(t) => t.get::<Value>(key)?,
                    _ => return Err(mlua::Error::external("object has no fields")),
                };
                self.encode(value)
            }
            "set" => {
                let key = self.decode(lua, &message["key"])?;
                let value = self.decode(lua, &message["value"])?;
                match object {
                    Value::Table(t) => t.set(key, value)?,
                    Value::UserData(t) => t.set(key, value)?,
                    _ => return Err(mlua::Error::external("object has no fields")),
                };
                Ok(Json::Null)
            }
            "call" => {
                let args = message["args"]
                    .as_array()
                    .ok_or_else(|| mlua::Error::external("missing arguments"))?
                    .iter()
                    .map(|v| self.decode(lua, v))
                    .collect::<mlua::Result<MultiValue>>()?;
                let result: MultiValue = match object {
                    Value::Function(f) => f.call(args)?,
                    Value::Table(t) => t.call(args)?,
                    _ => return Err(mlua::Error::external("engine value is not callable")),
                };
                let results = result
                    .into_iter()
                    .map(|v| self.encode(v))
                    .collect::<mlua::Result<Vec<_>>>()?;
                Ok(json!({"results":results}))
            }
            "len" => match object {
                Value::Buffer(b) => Ok(json!(b.len())),
                Value::Table(t) => Ok(json!(t.len()?)),
                _ => Err(mlua::Error::external("object has no length")),
            },
            "keys" => match object {
                Value::Table(t) => Ok(
                    json!({"items":t.pairs::<Value, Value>().map(|pair| self.encode(pair?.0)).collect::<mlua::Result<Vec<_>>>()?}),
                ),
                _ => Err(mlua::Error::external("object is not a table")),
            },
            // One message for a whole sequence. Iterating used to cost a `len`
            // plus a `get` per element, which dominated any loop over an
            // engine array.
            "values" => match object {
                Value::Table(t) => Ok(json!({"items":t
                    .sequence_values::<Value>()
                    .map(|value| self.encode(value?))
                    .collect::<mlua::Result<Vec<_>>>()?})),
                _ => Err(mlua::Error::external("object is not a table")),
            },
            "equal" => Ok(json!(object.equals(&self.decode(lua, &message["other"])?)?)),
            _ => Err(mlua::Error::external(format!(
                "unknown script bridge operation {op}"
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn named_fields_preserve_metatables_method_binding_and_distinct_keys() -> mlua::Result<()> {
        let lua = mlua::Lua::new();
        lua.load(r#"
            reads, writes, metadataReads = 0, 0, 0
            backing = { computed = 7 }
            target = setmetatable({}, {
                __index = function(self, key)
                    if key == "explode" then error("getter failed") end
                    if key == "__neolove_bound_methods" then
                        metadataReads += 1
                        return { move = true }
                    end
                    if key == "move" then return function(self, delta) return self.computed + delta end end
                    reads += 1
                    return backing[key]
                end,
                __newindex = function(self, key, value)
                    if key == "explode" then error("setter failed") end
                    writes += 1
                    backing[key] = value
                end,
            })
        "#).exec()?;
        let object = mlua::Value::Table(lua.globals().get("target")?);
        assert_eq!(
            crate::script_values::read_named_field(&object, "computed")?,
            mlua::Value::Integer(7)
        );
        crate::script_values::write_named_field(&object, "computed", mlua::Value::Integer(12))?;
        let (method, bound) = crate::script_values::resolve_named_member(
            &object,
            "move",
            false,
            &std::collections::HashSet::new(),
        )?;
        assert!(bound);
        let mlua::Value::Function(method) = method else {
            panic!("method missing")
        };
        assert_eq!(method.call::<i64>((object.clone(), 3))?, 15);
        assert_eq!(lua.globals().get::<i64>("reads")?, 2);
        assert_eq!(lua.globals().get::<i64>("writes")?, 1);
        assert_eq!(lua.globals().get::<i64>("metadataReads")?, 1);
        assert!(
            crate::script_values::read_named_field(&object, "explode")
                .unwrap_err()
                .to_string()
                .contains("getter failed")
        );
        assert!(
            crate::script_values::write_named_field(&object, "explode", mlua::Value::Nil)
                .unwrap_err()
                .to_string()
                .contains("setter failed")
        );
        for name in ["é\0field", "1"] {
            crate::script_values::write_named_field(&object, name, mlua::Value::Integer(99))?;
            assert_eq!(
                crate::script_values::read_named_field(&object, name)?,
                mlua::Value::Integer(99)
            );
        }
        assert_eq!(
            crate::script_values::read_field(&object, &mlua::Value::Integer(1))?,
            mlua::Value::Nil
        );
        Ok(())
    }
    use super::*;

    #[test]
    fn csharp_callbacks_preserve_typed_arguments_delegates_and_errors() -> mlua::Result<()> {
        let root =
            std::env::temp_dir().join(format!("neolove_csharp_callbacks_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        let lua = Lua::new();
        lua.globals().set(
            "entity",
            crate::window::create_entity_table(&lua, "typed", 3.0, 4.0, None)?,
        )?;
        lua.globals().set("state", lua.create_table()?)?;
        lua.load("transform = { getWorldPosition = function(entity) return entity.x, entity.y end }; function run(callback, ...) return callback(...) end; function echo(value) return value end; function failTyped(n) error('typed-native-failure') end; function store(callback) saved = callback end; function callSaved() return saved() end").exec()?;
        let entry = root.join("main.cs");
        std::fs::write(&entry, r#"
using System;
using System.Collections.Generic;
using NeoLOVE;
public enum Mode { First, Second }
public class Optional {
 public long Sum(long value, int bonus = 7) => value + bonus;
 public double Fail() => throw new InvalidOperationException("callback-specific failure");
}
public class ReentrantArgument {
 private readonly GameContext game;
 public ReentrantArgument(GameContext game) { this.game = game; }
 public object Value { get { game.Global("store")((Func<long>)(() => 42)); return this; } }
}
public class AsyncComponent : Component {
 public AsyncComponent(GameContext game) : base(game) { }
 public override async void Update(Entity entity, ComponentState self, double dt) { await System.Threading.Tasks.Task.Yield(); }
}
public class Game : IGame {
 public void Start(GameContext game) {
  dynamic run = game.Global("run"), echo = game.Global("echo");
  var handle = (EngineValue)game.Global("entity");
  if (!object.ReferenceEquals(handle, (EngineValue)game.Global("entity"))) throw new Exception("namespace handle cache");
  var typedEcho = game.Function("echo");
  if (typedEcho.Call<int>(7) != 7 || typedEcho.Call<string>('é') != "é") throw new Exception("typed function conversion");
  if (typedEcho.Call<Entity>(new Entity(handle)).Name != "typed") throw new Exception("typed handle argument");
  if (game.Function<long, long>("echo").Invoke(42) != 42 || game.Function<int, double>("echo").Invoke(42) != 42
      || game.Function<double, int>("echo").Invoke(1.5) != 2 || game.Function<bool, bool>("echo").Invoke(false)
      || game.Function<string, string>("echo").Invoke("typed 🌏") != "typed 🌏"
      || game.Function<Entity, Entity>("echo").Invoke(new Entity(handle)).X != 3)
      throw new Exception("bound typed function");
  if (!new ComponentState((EngineValue)game.Global("state")).Get<bool>("missing", true)) throw new Exception("typed missing fallback");
  try { game.Function<long, int>("echo").Invoke(long.MaxValue); throw new Exception("accepted overflow"); }
  catch (OverflowException) { }
  try { game.Function<long, long>("echo").Invoke(42); } catch (Exception) { throw new Exception("failed conversion poisoned runtime"); }
  try { game.Function<long, long>("failTyped").Invoke(1); throw new Exception("lost typed engine error"); }
  catch (InvalidOperationException e) when (e.Message.Contains("typed-native-failure")) { }
  try { game.Function("state"); throw new Exception("accepted non-function"); }
  catch (ArgumentException) { }
  if ((string)echo('é') != "é" || (long)echo((uint)42) != 42 || (double)echo((decimal)1.25) != 1.25
      || (double)echo(ulong.MaxValue) != (double)ulong.MaxValue) throw new Exception("scalar argument conversion");
  new Entity(handle).X = 3;
  dynamic method = game.Global("entity").GetWorldPosition;
  object[] position = method();
  if (Convert.ToDouble(position[0]) != 3 || Convert.ToDouble(position[1]) != 4) throw new Exception("saved bound method");
  double result = run((Func<Entity, ComponentState, double, double>)((entity, state, dt) => {
   state.Set("seen", entity.X);
   return entity.X + dt;
  }), game.Global("entity"), game.Global("state"), 0.5);
  if (result != 3.5) throw new Exception("typed arguments");
  if ((long)run((Func<int?, Mode, long>)((n, mode) => (n ?? 5) + (int)mode), null, 1) != 6) throw new Exception("nullable/enum conversion");
  int calls = 0;
  Func<long, long> multi = n => { calls++; return n; };
  multi += n => { calls++; return n + 1; };
  if ((long)run(multi, 3) != 4 || calls != 2) throw new Exception("multicast callback");
  var open = (Func<string, int>)typeof(string).GetProperty("Length").GetMethod.CreateDelegate(typeof(Func<string, int>));
  if ((long)run(open, "hello") != 5) throw new Exception("open delegate");
  object[] tuple = run((Func<(int, object, string)>)(() => (7, null, "end")));
  if (tuple.Length != 3 || (long)tuple[0] != 7 || tuple[1] != null || (string)tuple[2] != "end") throw new Exception("tuple results");
  dynamic optional = echo(new Optional());
  if ((long)optional.Sum(3) != 10 || (long)optional.Sum(3, 4) != 7) throw new Exception("optional parameters");
  try { optional.Sum(); throw new Exception("accepted missing argument"); }
  catch (InvalidOperationException e) when (e.Message.Contains("missing required argument")) { }
  try { optional.Fail(); throw new Exception("lost exception"); }
  catch (InvalidOperationException e) when (e.Message.Contains("callback-specific failure")) { }
  try { echo((Func<System.Threading.Tasks.Task>)(async () => await System.Threading.Tasks.Task.Yield())); throw new Exception("accepted async callback"); }
  catch (ArgumentException e) when (e.Message.Contains("synchronous")) { }
  try { echo(new AsyncComponent(game)); throw new Exception("accepted async lifecycle hook"); }
  catch (ArgumentException e) when (e.Message.Contains("synchronous")) { }
  var cycle = new Dictionary<string, object>(); cycle["self"] = cycle;
  try { echo(cycle); throw new Exception("accepted cycle"); }
  catch (ArgumentException e) when (e.Message.Contains("Cyclic")) { }
  var shared = new { value = 42 };
  dynamic copy = echo(new[] { shared, shared });
  if ((long)copy[1].value != 42 || (long)copy[2].value != 42) throw new Exception("shared value mistaken for cycle");
  if (!double.IsPositiveInfinity((double)echo(float.PositiveInfinity))) throw new Exception("float infinity");
  // Failed encodes must release callbacks created before discovering the cycle.
  int CallbackCount() => ((System.Collections.IDictionary)typeof(Bridge).GetField("Callbacks", System.Reflection.BindingFlags.Static | System.Reflection.BindingFlags.NonPublic).GetValue(null)).Count;
  int before = CallbackCount();
  try { echo(new object[] { (Action)(() => {}), cycle }); } catch (ArgumentException) { }
  if (CallbackCount() != before) throw new Exception("failed encode leaked callback");
  try { echo((Action)(() => {}), cycle); } catch (ArgumentException) { }
  if (CallbackCount() != before) throw new Exception("failed argument list leaked callback");
  try { echo(new ReentrantArgument(game)); } catch (ArgumentException) { }
  if ((long)game.Global("callSaved")() != 42) throw new Exception("failed outer encoding released a nested successful callback");
  var boundEcho = game.Function<long, long>("echo");
  var entityView = new Entity(handle);
  int threadErrors = 0;
  var thread = new System.Threading.Thread(() => {
   try { boundEcho.Invoke(1); } catch (InvalidOperationException) { threadErrors++; }
   try { _ = entityView.X; } catch (InvalidOperationException) { threadErrors++; }
   try { entityView.X = 100; } catch (InvalidOperationException) { threadErrors++; }
  });
  thread.Start(); thread.Join();
  if (threadErrors != 3 || entityView.X != 3) throw new Exception("typed engine thread affinity");
 }
}
"#).map_err(mlua::Error::external)?;
        let variants: &[bool] = if cfg!(feature = "embedded-csharp") {
            &[false, true]
        } else {
            &[false]
        };
        for native in variants {
            let runtime = if *native {
                #[cfg(feature = "embedded-csharp")]
                {
                    ProjectRuntime::CSharp(crate::csharp_embedded::EmbeddedCSharp::start(
                        &lua, &root,
                    )?)
                }
                #[cfg(not(feature = "embedded-csharp"))]
                {
                    unreachable!("embedded C# is not compiled")
                }
            } else {
                ProjectRuntime::Worker(ScriptRuntime::start_csharp(&lua, &root)?)
            };
            runtime.run(&lua, &entry)?;
            assert_eq!(
                lua.globals()
                    .get::<mlua::Table>("state")?
                    .get::<f64>("seen")?,
                3.0
            );
            drop(runtime);
        }
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    #[ignore = "manual C# inherited idle-hook benchmark; requires .NET"]
    fn benchmark_csharp_idle_components() -> mlua::Result<()> {
        let root =
            std::env::temp_dir().join(format!("neolove_csharp_idle_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        let lua = Lua::new();
        lua.globals().set(
            "install",
            lua.create_function(|lua, (idle, legacy): (mlua::Table, mlua::Table)| {
                lua.globals().set("idle", idle)?;
                lua.globals().set("legacy", legacy)
            })?,
        )?;
        let entry = root.join("main.cs");
        std::fs::write(&entry, r#"
using NeoLOVE;
public class Idle : Component { public Idle(GameContext game) : base(game) { } }
public class ExplicitIdle : Component {
 public ExplicitIdle(GameContext game) : base(game) { }
 public override void update(dynamic entity, dynamic self, double dt) { }
}
public class Game : IGame {
 public void Start(GameContext game) { game.Global("install")(new Idle(game), new ExplicitIdle(game)); }
}
"#).map_err(mlua::Error::external)?;
        let runtime = ScriptRuntime::start_csharp(&lua, &root)?;
        runtime.run(&lua, &entry)?;
        let idle: mlua::Table = lua.globals().get("idle")?;
        let legacy: mlua::Table = lua.globals().get("legacy")?;
        assert!(idle.get::<Value>("awake")?.is_nil());
        let entity = crate::window::create_entity_table(&lua, "idle", 0.0, 0.0, None)?;
        for trial in 0..6 {
            let cases = [("C# inherited idle", &idle), ("C# explicit idle", &legacy)];
            let order = if trial % 2 == 0 { [0, 1] } else { [1, 0] };
            for index in order {
                let (name, state) = cases[index];
                let update: mlua::Function = state.get("update")?;
                let start = std::time::Instant::now();
                for _ in 0..2000 {
                    assert!(
                        update
                            .call::<Value>((entity.clone(), state.clone(), 0.25))?
                            .is_nil()
                    );
                }
                if trial > 0 {
                    println!(
                        "{name} trial {trial}: {:.3} ms / 2000 callbacks",
                        start.elapsed().as_secs_f64() * 1000.0
                    );
                }
            }
        }
        drop(runtime);
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn v8_transport_handles_large_unicode_and_nested_replies() -> mlua::Result<()> {
        let root = std::env::temp_dir().join(format!("neolove_framing_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        let lua = Lua::new();
        lua.load("function echo(value) return value end; function nested(callback) return callback() end").exec()?;
        let entry = root.join("main.js");
        std::fs::write(
            &entry,
            r#"
const echo = neolove.echo;
for (const count of [1, 32767, 500000, 1, 2, 500000, 1]) {
    const value = '🌏é\n\0'.repeat(count);
    if (echo(value) !== value) throw Error('fragmented UTF-8 response');
    if (neolove.nested(() => echo(value)) !== value) throw Error('nested fragmented response');
}
let cycle = {}; cycle.self = cycle;
let failed = false;
try { echo(cycle); } catch (error) { failed = String(error).includes('Cyclic'); }
if (!failed) throw Error('cycle detection');
const shared = {x: 1};
const result = echo([shared, shared]);
if (result[1].x !== 1 || result[2].x !== 1) throw Error('shared argument is not a cycle');
"#,
        )
        .map_err(mlua::Error::external)?;
        let runtime = ScriptRuntime::start_javascript(&lua, &root)?;
        runtime.run(&lua, &entry)?;
        drop(runtime);
        // A preload can initialize libuv's stdout pipe before the worker starts.
        // Exercise partial writes/EAGAIN with that descriptor configuration too.
        let preload = root.join("preload.cjs");
        std::fs::write(&preload, "void process.stdout;").map_err(mlua::Error::external)?;
        let mut command =
            Command::new(crate::language_tools::node());
        command
            .arg("--require")
            .arg(&preload)
            .args(["-e", include_str!("javascript_worker.cjs")]);
        let runtime = ScriptRuntime::start_with(
            &lua,
            &root,
            command,
            "JavaScript/TypeScript (V8)",
            "requireJavaScript",
        )?;
        runtime.run(&lua, &entry)?;
        drop(runtime);
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn repeated_object_handles_release_only_after_the_final_lease() -> mlua::Result<()> {
        let lua = Lua::new();
        let root = std::env::temp_dir();
        let runtime = ScriptRuntime::start(&lua, &root)?;
        let table = Value::Table(lua.create_table()?);
        let first = runtime.encode(table.clone())?["ref"].as_u64().unwrap();
        for _ in 0..100 {
            assert_eq!(runtime.encode(table.clone())?["ref"].as_u64(), Some(first));
        }
        for _ in 0..100 {
            runtime.release(&json!({"release": [first]}));
            assert_eq!(runtime.value(first)?.to_pointer(), table.to_pointer());
        }
        runtime.release(&json!({"release": [first]}));
        assert!(runtime.value(first).is_err());
        assert!(
            !runtime
                .object_ids
                .borrow()
                .contains_key(&(table.type_name(), table.to_pointer() as usize))
        );
        let second = runtime.encode(table)?["ref"].as_u64().unwrap();
        assert_ne!(first, second);
        // A delayed or repeated release cannot expire a newer handle.
        runtime.release(&json!({"release": [first]}));
        assert!(runtime.value(second).is_ok());
        runtime.release(&json!({"release": [second]}));
        Ok(())
    }

    #[test]
    fn workers_run_only_scripts_of_the_project() -> mlua::Result<()> {
        let folder = std::env::temp_dir().join(format!("neolove_inside_{}", uuid::Uuid::new_v4()));
        let root = folder.join("project");
        // Its name starts like the project's.
        let sibling = folder.join("project2");
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        std::fs::create_dir_all(&sibling).map_err(mlua::Error::external)?;
        for name in ["main.py", "main.js"] {
            for folder in [&root, &sibling] {
                std::fs::write(folder.join(name), "").map_err(mlua::Error::external)?;
            }
        }
        // On Windows the canonical path is spelled `\\?\C:\...`.
        let canonical = root.canonicalize().map_err(mlua::Error::external)?;
        let lua = Lua::new();
        for (name, start) in [
            ("main.py", ScriptRuntime::start as fn(&Lua, &Path) -> _),
            ("main.js", ScriptRuntime::start_javascript),
        ] {
            for runtime in [start(&lua, &root)?, start(&lua, &canonical)?] {
                runtime.run(&lua, &root.join(name))?;
                runtime.run(&lua, &canonical.join(name))?;
                for outside in [sibling.join(name), root.join("..").join("project2").join(name)] {
                    let error = runtime.run(&lua, &outside).unwrap_err().to_string();
                    assert!(error.contains("must be inside the project"), "{error}");
                }
            }
        }
        std::fs::remove_dir_all(folder).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn compact_error_result_releases_temporary_handles() -> mlua::Result<()> {
        let root =
            std::env::temp_dir().join(format!("neolove_error_leases_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        let lua = Lua::new();
        lua.load("function make() return {} end").exec()?;
        let runtime = ScriptRuntime::start(&lua, &root)?;
        let leases = runtime.values.borrow().len();
        let entry = root.join("main.py");
        std::fs::write(&entry,"import neolove as neo\nvalue = neo.make()\ndel value\nraise RuntimeError('after releasing handles')\n").map_err(mlua::Error::external)?;
        let error = runtime.run(&lua, &entry).unwrap_err().to_string();
        assert!(error.contains("after releasing handles"));
        assert_eq!(runtime.values.borrow().len(), leases);
        drop(runtime);
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    #[ignore = "manual component-callback benchmark; requires Python, Node and .NET"]
    fn benchmark_component_callback_dispatch() -> mlua::Result<()> {
        let root = std::env::temp_dir().join(format!("neolove_callbacks_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        for (extension, name, code) in [
            (
                "luau",
                "Luau",
                "function update(entity, state, dt) return dt * 2 end",
            ),
            (
                "py",
                "Python",
                "import neolove as neo\nneo.install(lambda entity, state, dt: dt * 2)\n",
            ),
            (
                "js",
                "JavaScript",
                "neolove.install((entity, state, dt) => dt * 2);",
            ),
            (
                "ts",
                "TypeScript",
                "neolove.install((entity, state, dt: number) => dt * 2);",
            ),
            (
                "cs",
                "C#",
                r#"using NeoLOVE;
public class Game : IGame {
    public void Start(GameContext game) {
        game.Global("install")((System.Func<object,object,double,double>)((entity,state,dt) => dt*2));
    }
}"#,
            ),
        ] {
            let lua = Lua::new();
            lua.globals().set(
                "install",
                lua.create_function(|lua, update: mlua::Function| {
                    lua.globals().set("update", update)
                })?,
            )?;
            let _runtime = if extension == "luau" {
                lua.load(code).exec()?;
                None
            } else {
                let entry = root.join(format!("main.{extension}"));
                std::fs::write(&entry, code).map_err(mlua::Error::external)?;
                let runtime = match extension {
                    "py" => ScriptRuntime::start(&lua, &root)?,
                    "cs" => ScriptRuntime::start_csharp(&lua, &root)?,
                    _ => ScriptRuntime::start_javascript(&lua, &root)?,
                };
                runtime.run(&lua, &entry)?;
                Some(runtime)
            };
            let entity = crate::window::create_entity_table(&lua, "callback", 0.0, 0.0, None)?;
            let state = lua.create_table()?;
            let update: mlua::Function = lua.globals().get("update")?;
            for _ in 0..1000 {
                assert_eq!(
                    update.call::<f64>((entity.clone(), state.clone(), 0.25))?,
                    0.5
                );
            }
            for trial in 0..5 {
                let start = std::time::Instant::now();
                for _ in 0..2000 {
                    assert_eq!(
                        update.call::<f64>((entity.clone(), state.clone(), 0.25))?,
                        0.5
                    );
                }
                println!(
                    "{name} callback trial {trial}: {:.3} ms / 2000 callbacks",
                    start.elapsed().as_secs_f64() * 1000.0
                );
            }
        }
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    /// A system callback integrates 1,000 real engine entity tables. Timings
    /// include callback transport, field transfer, local computation and writes.
    #[test]
    #[ignore = "manual entity-update benchmark; requires Python, Node and .NET"]
    fn benchmark_entity_updates() -> mlua::Result<()> {
        const COUNT: usize = 1000;
        const FRAMES: usize = 10;
        const DT: f64 = 1.0 / 64.0;
        let root =
            std::env::temp_dir().join(format!("neolove_entity_bench_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        let python = r#"
import neolove as neo
objects = list(neo.entities)
fields = ['x','y','vx','vy']
positions = ['x','y']
def direct(dt):
    for obj in objects:
        obj.x = obj.x + obj.vx * dt
        obj.y = obj.y + obj.vy * dt
def batched(dt):
    rows = neo.read_fields(objects, fields)
    neo.write_fields(objects, positions, [[x + vx * dt, y + vy * dt] for x,y,vx,vy in rows])
neo.install(direct, batched)
"#;
        let javascript = r#"
const objects = [...neolove.entities], fields = ['x','y','vx','vy'], positions = ['x','y'];
function direct(dt) {
    for (const obj of objects) {
        obj.x = obj.x + obj.vx * dt;
        obj.y = obj.y + obj.vy * dt;
    }
}
function batched(dt) {
    const rows = neolove.readFields(objects, fields);
    neolove.writeFields(objects, positions, rows.map(([x,y,vx,vy]) => [x + vx * dt, y + vy * dt]));
}
neolove.install(direct, batched);
"#;
        let csharp = r#"
using NeoLOVE;
public class Game : IGame {
    public void Start(GameContext game) {
        var objects = ((EngineValue)game.Global("entities")).Cast<EngineValue>().ToArray();
        var fields = new[] {"x","y","vx","vy"};
        var positions = new[] {"x","y"};
        void Direct(double dt) {
            foreach (dynamic obj in objects) {
                obj.x = obj.x + obj.vx * dt;
                obj.y = obj.y + obj.vy * dt;
            }
        }
        void Batched(double dt) {
            var rows = Engine.ReadFields(objects, fields);
            var updates = new object[rows.Length][];
            for (int i=0; i<rows.Length; i++) {
                updates[i] = new object[] {
                    System.Convert.ToDouble(rows[i][0]) + System.Convert.ToDouble(rows[i][2]) * dt,
                    System.Convert.ToDouble(rows[i][1]) + System.Convert.ToDouble(rows[i][3]) * dt
                };
            }
            Engine.WriteFields(objects, positions, updates);
        }
        game.Global("install")((System.Action<double>)Direct, (System.Action<double>)Batched);
    }
}
"#;
        let luau = r#"
local objects = entities
function direct_update(dt)
    for _, obj in objects do
        obj.x = obj.x + obj.vx * dt
        obj.y = obj.y + obj.vy * dt
    end
end
"#;
        for (extension, name, code) in [
            ("luau", "Luau", luau),
            ("py", "Python", python),
            ("js", "JavaScript", javascript),
            ("ts", "TypeScript", javascript),
            ("cs", "C#", csharp),
        ] {
            let lua = Lua::new();
            let mut objects = Vec::with_capacity(COUNT);
            for index in 0..COUNT {
                let entity = crate::window::create_entity_table(
                    &lua,
                    "moving",
                    index as f64,
                    -(index as f64),
                    None,
                )?;
                entity.set("vx", (index % 7) as f64 - 3.0)?;
                entity.set("vy", (index % 5) as f64 - 2.0)?;
                objects.push(entity);
            }
            lua.globals().set(
                "entities",
                lua.create_sequence_from(objects.iter().cloned())?,
            )?;
            lua.globals().set(
                "install",
                lua.create_function(|lua, (direct, batched): (mlua::Function, mlua::Function)| {
                    lua.globals().set("direct_update", direct)?;
                    lua.globals().set("batch_update", batched)
                })?,
            )?;
            let _runtime = if extension == "luau" {
                lua.load(code).exec()?;
                None
            } else {
                let entry = root.join(format!("main.{extension}"));
                std::fs::write(&entry, code).map_err(mlua::Error::external)?;
                let runtime = match extension {
                    "py" => ScriptRuntime::start(&lua, &root)?,
                    "cs" => ScriptRuntime::start_csharp(&lua, &root)?,
                    _ => ScriptRuntime::start_javascript(&lua, &root)?,
                };
                runtime.run(&lua, &entry)?;
                Some(runtime)
            };
            let direct: mlua::Function = lua.globals().get("direct_update")?;
            let batched: Option<mlua::Function> = lua.globals().get("batch_update")?;
            let measure = |update: &mlua::Function, frames: usize| -> mlua::Result<f64> {
                for (index, object) in objects.iter().enumerate() {
                    object.set("x", index as f64)?;
                    object.set("y", -(index as f64))?;
                }
                let start = std::time::Instant::now();
                for _ in 0..frames {
                    update.call::<()>(DT)?;
                }
                let elapsed = start.elapsed().as_secs_f64() * 1000.0 / frames as f64;
                for (index, object) in objects.iter().enumerate() {
                    assert_eq!(
                        object.get::<f64>("x")?,
                        index as f64 + ((index % 7) as f64 - 3.0) * DT * frames as f64,
                        "{name} entity {index} x"
                    );
                    assert_eq!(
                        object.get::<f64>("y")?,
                        -(index as f64) + ((index % 5) as f64 - 2.0) * DT * frames as f64,
                        "{name} entity {index} y"
                    );
                }
                Ok(elapsed)
            };
            measure(&direct, 3)?;
            if let Some(batched) = &batched {
                measure(batched, 3)?;
            }
            for trial in 0..5 {
                if let Some(batched) = &batched {
                    let (direct_ms, fields_ms) = if trial % 2 == 0 {
                        (measure(&direct, FRAMES)?, measure(batched, FRAMES)?)
                    } else {
                        let fields_ms = measure(batched, FRAMES)?;
                        (measure(&direct, FRAMES)?, fields_ms)
                    };
                    println!(
                        "{name} entity updates trial {trial}: direct {direct_ms:.3} ms/frame, fields {fields_ms:.3} ms/frame"
                    );
                } else {
                    println!(
                        "{name} entity updates trial {trial}: direct {:.3} ms/frame",
                        measure(&direct, FRAMES)?
                    );
                }
            }
        }
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn field_batches_preserve_values_setters_callbacks_and_errors() -> mlua::Result<()> {
        struct Probe(i64);
        impl mlua::UserData for Probe {
            fn add_fields<F: mlua::UserDataFields<Self>>(fields: &mut F) {
                fields.add_field_method_get("x", |_, this| Ok(this.0));
                fields.add_field_method_set("x", |_, this, value: i64| {
                    this.0 = value;
                    Ok(())
                });
            }
        }
        let root = std::env::temp_dir().join(format!("neolove_fields_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        let python = r#"
import neolove as neo
objects = list(neo.entities)
rows = neo.read_fields(objects, ['x', 'y', 'missing'])
assert rows == [[1, 2, None], [3, 4, None]]
rows[0][0] = 100
assert objects[0].x == 1
neo.write_fields(objects, ['x', 'x'], [[9, 10], [11, 12]])
assert neo.read_fields(objects, ['x', 'x']) == [[10, 10], [12, 12]]
neo.write_fields(objects, ['peer', 'flag'], [[objects[1], True], [objects[0], False]])
rows = neo.read_fields(objects, ['peer', 'flag'])
assert rows[0][0] == objects[1] and rows[1][0] == objects[0]
assert rows[0][1] is True and rows[1][1] is False
assert neo.read_fields([], ['x']) == []
assert neo.read_fields(objects, []) == [[], []]
neo.write_fields(objects, [], [[], []])
try:
    neo.write_fields(objects, ['x'], [[100], [200, 300]])
    raise AssertionError('expected validation error')
except ValueError: pass
hook = neo.hook
neo.write_fields([hook], ['callback'], [[lambda: neo.read_fields(objects, ['x'])[0][0]]])
assert neo.read_fields([hook], ['nested']) == [[10]]
try:
    neo.write_fields([hook, hook], ['value'], [[1], [-1]])
    raise AssertionError('expected setter error')
except RuntimeError as error: assert 'row 1, column 0' in str(error)
try:
    neo.read_fields([hook], ['object', 'fail'])
    raise AssertionError('expected getter error')
except RuntimeError as error: assert 'row 0, column 1' in str(error)
neo.write_fields([neo.probe], ['x'], [[42]])
assert neo.read_fields([neo.probe], ['x']) == [[42]]
"#;
        let javascript = r#"
const neo = neolove, objects = [...neo.entities];
const check = (ok) => { if (!ok) throw Error('field batch check'); };
let rows = neo.readFields(objects, ['x', 'y', 'missing']);
check(JSON.stringify(rows) === '[[1,2,null],[3,4,null]]');
rows[0][0] = 100; check(objects[0].x === 1);
neo.writeFields(objects, ['x', 'x'], [[9,10],[11,12]]);
check(JSON.stringify(neo.readFields(objects, ['x','x'])) === '[[10,10],[12,12]]');
neo.writeFields(objects, ['peer','flag'], [[objects[1],true],[objects[0],false]]);
rows = neo.readFields(objects, ['peer','flag']);
check(rows[0][0] === objects[1] && rows[1][0] === objects[0] && rows[0][1] === true && rows[1][1] === false);
check(JSON.stringify(neo.readFields([], ['x'])) === '[]');
check(JSON.stringify(neo.readFields(objects, [])) === '[[],[]]');
neo.writeFields(objects, [], [[],[]]);
let failed = false;
try { neo.writeFields(objects, ['x'], [[100],[200,300]]); } catch (error) { failed = error instanceof TypeError; }
check(failed);
const hook = neo.hook;
neo.writeFields([hook], ['callback'], [[() => neo.readFields(objects, ['x'])[0][0]]]);
check(neo.readFields([hook], ['nested'])[0][0] === 10);
failed = false;
try { neo.writeFields([hook,hook], ['value'], [[1],[-1]]); } catch (error) { failed = String(error).includes('row 1, column 0'); }
check(failed);
failed = false;
try { neo.readFields([hook], ['object','fail']); } catch (error) { failed = String(error).includes('row 0, column 1'); }
check(failed);
neo.writeFields([neo.probe], ['x'], [[42]]);
check(neo.readFields([neo.probe], ['x'])[0][0] === 42);
"#;
        let csharp = r#"
using NeoLOVE;
public class Game : IGame {
    public void Start(GameContext game) {
        void Check(bool ok) { if (!ok) throw new System.Exception("field batch check"); }
        var objects = ((EngineValue)game.Global("entities")).Cast<EngineValue>().ToArray();
        var rows = Engine.ReadFields(objects, new[] {"x","y","missing"});
        Check(System.Convert.ToDouble(rows[0][0]) == 1 && System.Convert.ToDouble(rows[1][1]) == 4 && rows[0][2] == null);
        rows[0][0] = 100;
        Check((double)((dynamic)objects[0]).x == 1);
        Engine.WriteFields(objects, new[] {"x","x"}, new[] {new object[] {9,10}, new object[] {11,12}});
        rows = Engine.ReadFields(objects, new[] {"x","x"});
        Check((long)rows[0][0] == 10 && (long)rows[0][1] == 10 && (long)rows[1][1] == 12);
        Engine.WriteFields(objects, new[] {"peer","flag"}, new[] {new object[] {objects[1],true}, new object[] {objects[0],false}});
        rows = Engine.ReadFields(objects, new[] {"peer","flag"});
        Check((EngineValue)rows[0][0] == objects[1] && (EngineValue)rows[1][0] == objects[0] && (bool)rows[0][1] && !(bool)rows[1][1]);
        Check(Engine.ReadFields(System.Array.Empty<EngineValue>(), new[] {"x"}).Length == 0);
        Check(Engine.ReadFields(objects, System.Array.Empty<string>()).All(row => row.Length == 0));
        Engine.WriteFields(objects, System.Array.Empty<string>(), new[] {new object[0],new object[0]});
        bool failed = false;
        try { Engine.WriteFields(objects, new[] {"x"}, new[] {new object[] {100}, new object[] {200,300}}); }
        catch (System.ArgumentException) { failed = true; } Check(failed);
        EngineValue hook = game.Global("hook");
        Engine.WriteFields(new[] {hook}, new[] {"callback"}, new[] {new object[] {(System.Func<object>)(() => Engine.ReadFields(objects, new[] {"x"})[0][0])}});
        Check((long)Engine.ReadFields(new[] {hook}, new[] {"nested"})[0][0] == 10);
        failed = false;
        try { Engine.WriteFields(new[] {hook,hook}, new[] {"value"}, new[] {new object[] {1},new object[] {-1}}); }
        catch (System.Exception error) { failed = error.Message.Contains("row 1, column 0"); } Check(failed);
        failed = false;
        try { Engine.ReadFields(new[] {hook}, new[] {"object","fail"}); }
        catch (System.Exception error) { failed = error.Message.Contains("row 0, column 1"); } Check(failed);
        EngineValue probe = game.Global("probe");
        Engine.WriteFields(new[] {probe}, new[] {"x"}, new[] {new object[] {42}});
        Check((long)Engine.ReadFields(new[] {probe}, new[] {"x"})[0][0] == 42);
    }
}
"#;
        for (extension, code) in [
            ("py", python),
            ("js", javascript),
            ("ts", javascript),
            ("cs", csharp),
        ] {
            let lua = Lua::new();
            let entities = lua.create_table()?;
            for index in 0..2 {
                entities.set(
                    index + 1,
                    crate::window::create_entity_table(
                        &lua,
                        "probe",
                        (index * 2 + 1) as f64,
                        (index * 2 + 2) as f64,
                        None,
                    )?,
                )?;
            }
            lua.globals().set("entities", entities.clone())?;
            lua.globals().set("probe", lua.create_userdata(Probe(1))?)?;
            lua.load(
                r#"
                stored = 0; setter_calls = 0
                hook = setmetatable({}, {
                    __index = function(self, key)
                        if key == 'nested' then return self.callback() end
                        if key == 'object' then return {} end
                        if key == 'fail' then error('getter failed') end
                    end,
                    __newindex = function(self, key, value)
                        if key == 'value' then
                            if value < 0 then error('setter failed') end
                            stored = value; setter_calls += 1
                            assert(self.callback() == 10)
                        else rawset(self, key, value) end
                    end
                })
            "#,
            )
            .exec()?;
            let entry = root.join(format!("main.{extension}"));
            std::fs::write(&entry, code).map_err(mlua::Error::external)?;
            let runtime = match extension {
                "py" => ScriptRuntime::start(&lua, &root)?,
                "cs" => ScriptRuntime::start_csharp(&lua, &root)?,
                _ => ScriptRuntime::start_javascript(&lua, &root)?,
            };
            runtime.run(&lua, &entry)?;
            assert_eq!(entities.get::<mlua::Table>(1)?.get::<i64>("x")?, 10);
            assert_eq!(entities.get::<mlua::Table>(2)?.get::<i64>("x")?, 12);
            assert_eq!(lua.globals().get::<i64>("stored")?, 1);
            assert_eq!(lua.globals().get::<i64>("setter_calls")?, 1);
            let hook = runtime.encode(lua.globals().get("hook")?)?;
            let leases = runtime.values.borrow().len();
            assert!(runtime.dispatch(&lua,&json!({"op":"read_fields","objects":[hook["ref"]],"fields":["object","fail"]})).is_err());
            assert_eq!(
                runtime.values.borrow().len(),
                leases,
                "failed read must not strand object leases"
            );
            assert!(runtime.dispatch(&lua,&json!({"op":"write_fields","objects":[hook["ref"],hook["ref"]],"fields":["value"],"rows":[[-1],[{"callback":999998}]]})).is_err());
            lua.gc_collect()?;
            lua.gc_collect()?;
            assert!(runtime.released_callbacks.borrow().contains(&999998));
        }
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn bulk_calls_preserve_order_callbacks_errors_and_leases() -> mlua::Result<()> {
        let root =
            std::env::temp_dir().join(format!("neolove_bulk_calls_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        let python = r#"
import neolove as neo
neo.call_many(neo.record, [[1], [2]])
neo.invoke_many(neo.object, 'move', [[3], [4]])
neo.call_many(neo.callback, [[lambda: neo.call_many(neo.record, [[5]])]])
try:
    neo.call_many(neo.record, [[6], [-1], [100]])
    raise AssertionError('expected error')
except RuntimeError as error:
    assert 'index 1' in str(error)
neo.call_many(neo.record, [])
try:
    neo.call_many(neo.record, [[100], 42])
    raise AssertionError('expected validation error')
except TypeError: pass
"#;
        let javascript = r#"
const neo = neolove;
neo.callMany(neo.record, [[1], [2]]);
neo.invokeMany(neo.object, 'move', [[3], [4]]);
neo.callMany(neo.callback, [[() => neo.callMany(neo.record, [[5]])]]);
let failed = false;
try { neo.callMany(neo.record, [[6], [-1], [100]]); }
catch (error) { failed = String(error).includes('index 1'); }
if (!failed) throw Error('expected indexed error');
neo.callMany(neo.record, []);
failed = false;
try { neo.callMany(neo.record, [[100], 42]); } catch (error) { failed = error instanceof TypeError; }
if (!failed) throw Error('expected validation error');
"#;
        let csharp = r#"
using NeoLOVE;
public class Game : IGame {
    public void Start(GameContext game) {
        EngineValue record = game.Global("record");
        Engine.CallMany(record, new[] { new object[] {1}, new object[] {2} });
        Engine.InvokeMany((EngineValue)game.Global("object"), "move", new[] { new object[] {3}, new object[] {4} });
        Engine.CallMany((EngineValue)game.Global("callback"), new[] { new object[] {
            (System.Action)(() => Engine.CallMany(record, new[] { new object[] {5} })) } });
        bool failed = false;
        try { Engine.CallMany(record, new[] { new object[] {6}, new object[] {-1}, new object[] {100} }); }
        catch (System.Exception error) { failed = error.Message.Contains("index 1"); }
        if (!failed) throw new System.Exception("expected indexed error");
        Engine.CallMany(record, System.Array.Empty<object[]>());
        failed = false;
        try { Engine.CallMany(record, new object[][] { new object[] {100}, null }); }
        catch (System.ArgumentException) { failed = true; }
        if (!failed) throw new System.Exception("expected validation error");
    }
}
"#;
        for (extension, code) in [
            ("py", python),
            ("js", javascript),
            ("ts", javascript),
            ("cs", csharp),
        ] {
            let lua = Lua::new();
            lua.load(
                r#"
                total = 0; order = ''
                function record(x)
                    if x < 0 then error('negative') end
                    total += x; order ..= tostring(x)
                    return { discarded = x }
                end
                object = {__neolove_bound_methods = {move = true}}
                function object:move(x) return record(x) end
                function callback(fn) fn() end
            "#,
            )
            .exec()?;
            let entry = root.join(format!("main.{extension}"));
            std::fs::write(&entry, code).map_err(mlua::Error::external)?;
            let runtime = match extension {
                "py" => ScriptRuntime::start(&lua, &root)?,
                "cs" => ScriptRuntime::start_csharp(&lua, &root)?,
                _ => ScriptRuntime::start_javascript(&lua, &root)?,
            };
            runtime.run(&lua, &entry)?;
            assert_eq!(lua.globals().get::<i64>("total")?, 21, "{extension}");
            assert_eq!(
                lua.globals().get::<String>("order")?,
                "123456",
                "{extension}"
            );
            lua.load("changing = {__neolove_bound_methods = {move = true}, x = 0}; function changing:move(x) self.x += x; self.move = function(self, x) self.x += x * 10 end end").exec()?;
            let changing = runtime.encode(lua.globals().get("changing")?)?;
            runtime.dispatch(
                &lua,
                &json!({"op":"invoke_many", "id":changing["ref"], "key":"move", "rows":[[1],[2]]}),
            )?;
            assert_eq!(
                lua.globals()
                    .get::<mlua::Table>("changing")?
                    .get::<i64>("x")?,
                21
            );
            let encoded = runtime.encode(lua.globals().get("record")?)?;
            let leases = runtime.values.borrow().len();
            runtime.dispatch(
                &lua,
                &json!({"op":"call_many", "id":encoded["ref"], "rows":[[1],[2]]}),
            )?;
            assert_eq!(
                runtime.values.borrow().len(),
                leases,
                "discarded returns must not allocate leases"
            );
            let failed = runtime.dispatch(&lua, &json!({"op":"call_many", "id":encoded["ref"], "rows":[[-1],[{"callback":999999}]]}));
            assert!(failed.is_err());
            lua.gc_collect()?;
            lua.gc_collect()?;
            assert!(
                runtime.released_callbacks.borrow().contains(&999999),
                "unexecuted callback must be released"
            );
        }
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn python_messages_of_any_size_and_content_arrive_whole() -> mlua::Result<()> {
        let root = std::env::temp_dir().join(format!("neolove_sizes_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        let entry = root.join("main.py");
        std::fs::write(
            &entry,
            r#"
from neolove import echo, relay
# Around and far beyond the size of one read and of a pipe's buffer.
for size in (0, 1, 65000, 65530, 65536, 65540, 131072, 3000000):
    text = "x" * size
    assert echo(text) == text, size
for value in ("line\nbreak \" \\ \u00e9 \U0001f600", 1.5, -3, True, False, None, 2**40):
    assert echo(value) == value, value
assert echo(float("inf")) == float("inf") and echo(float("nan")) != echo(float("nan"))
# A callback in the middle of a call, with large values both ways.
big = "y" * 200000
assert relay(lambda value: value + big, big) == big + big
"#,
        )
        .map_err(mlua::Error::external)?;
        let lua = Lua::new();
        lua.load("function echo(value) return value end; function relay(callback, value) return callback(value) end")
            .exec()?;
        ScriptRuntime::start(&lua, &root)?.run(&lua, &entry)?;
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    #[ignore = "manual bulk-call benchmark; requires Python, Node and .NET"]
    fn benchmark_language_bulk_calls() -> mlua::Result<()> {
        let root =
            std::env::temp_dir().join(format!("neolove_bulk_bench_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        let python = r#"
import time, sys
import neolove as neo
record = neo.record
for _ in range(1000): record(1)
neo.call_many(record, [[1] for _ in range(1000)])
for trial in range(5):
    start = time.perf_counter()
    for _ in range(10000): record(1)
    direct = time.perf_counter() - start
    start = time.perf_counter()
    for _ in range(10): neo.call_many(record, [[1] for _ in range(1000)])
    bulk = time.perf_counter() - start
    print(f'Python trial {trial}: direct {direct*1000:.3f} ms, bulk {bulk*1000:.3f} ms', file=sys.stderr)
"#;
        let javascript = r#"
const record = neolove.record;
for (let i=0; i<1000; i++) record(1);
neolove.callMany(record, Array.from({length:1000}, () => [1]));
for (let trial=0; trial<5; trial++) {
    let start = performance.now();
    for (let i=0; i<10000; i++) record(1);
    const direct = performance.now() - start;
    start = performance.now();
    for (let i=0; i<10; i++) neolove.callMany(record, Array.from({length:1000}, () => [1]));
    const bulk = performance.now() - start;
    process.stderr.write(`${__filename.endsWith('.ts') ? 'TypeScript' : 'JavaScript'} trial ${trial}: direct ${direct.toFixed(3)} ms, bulk ${bulk.toFixed(3)} ms\n`);
}
"#;
        let csharp = r#"
using NeoLOVE;
using System.Diagnostics;
public class Game : IGame {
    public void Start(GameContext game) {
        dynamic record = game.Global("record");
        object[][] Rows() => System.Linq.Enumerable.Range(0, 1000).Select(_ => new object[] {1}).ToArray();
        for (int i=0; i<1000; i++) record(1);
        Engine.CallMany((EngineValue)record, Rows());
        for (int trial=0; trial<5; trial++) {
            var timer = Stopwatch.StartNew();
            for (int i=0; i<10000; i++) record(1);
            double direct = timer.Elapsed.TotalMilliseconds;
            timer.Restart();
            for (int i=0; i<10; i++) Engine.CallMany((EngineValue)record, Rows());
            double bulk = timer.Elapsed.TotalMilliseconds;
            System.Console.Error.WriteLine($"C# trial {trial}: direct {direct:F3} ms, bulk {bulk:F3} ms");
        }
    }
}
"#;
        for (extension, code) in [
            ("luau", ""),
            ("py", python),
            ("js", javascript),
            ("ts", javascript),
            ("cs", csharp),
        ] {
            let lua = Lua::new();
            let total = Rc::new(Cell::new(0i64));
            let count = total.clone();
            lua.globals().set(
                "record",
                lua.create_function(move |_, x: i64| {
                    count.set(count.get() + x);
                    Ok(())
                })?,
            )?;
            if extension == "luau" {
                let calls = lua
                    .load("local record = record; for i=1,10000 do record(1) end")
                    .into_function()?;
                calls.call::<()>(())?;
                for trial in 0..5 {
                    let start = std::time::Instant::now();
                    calls.call::<()>(())?;
                    println!(
                        "Luau trial {trial}: {:.3} ms",
                        start.elapsed().as_secs_f64() * 1000.0
                    );
                }
                assert_eq!(total.get(), 60000);
                continue;
            }
            let entry = root.join(format!("main.{extension}"));
            std::fs::write(&entry, code).map_err(mlua::Error::external)?;
            let runtime = match extension {
                "py" => ScriptRuntime::start(&lua, &root)?,
                "cs" => ScriptRuntime::start_csharp(&lua, &root)?,
                _ => ScriptRuntime::start_javascript(&lua, &root)?,
            };
            runtime.run(&lua, &entry)?;
            assert_eq!(total.get(), 102000, "{extension}: every call must execute");
        }
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    /// Same native function and checked result in every runtime. Startup and JIT
    /// warmup are excluded; report each trial so scheduler noise stays visible.
    #[test]
    #[ignore = "manual cross-language benchmark; requires Python, Node and .NET"]
    fn benchmark_language_calls() -> mlua::Result<()> {
        let root = std::env::temp_dir().join(format!("neolove_languages_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        let lua = Lua::new();
        lua.globals()
            .set("step", lua.create_function(|_, x: i64| Ok(x + 1))?)?;
        let luau = lua
            .load("local step = step; local x = 0; for i = 1, 10000 do x = step(x) end; return x")
            .into_function()?;
        assert_eq!(luau.call::<i64>(())?, 10000);
        for trial in 0..5 {
            let start = std::time::Instant::now();
            assert_eq!(luau.call::<i64>(())?, 10000);
            println!(
                "Luau trial {trial}: {:.3} ms / 10000 native calls",
                start.elapsed().as_secs_f64() * 1000.0
            );
        }
        std::fs::write(root.join("main.py"), r#"
import time
from neolove import step
for _ in range(1000): assert step(1) == 2
for trial in range(5):
    x = 0
    start = time.perf_counter()
    for _ in range(10000): x = step(x)
    elapsed = time.perf_counter() - start
    assert x == 10000
    print(f'Python trial {trial}: {elapsed * 1000:.3f} ms / 10000 native calls', file=__import__('sys').stderr)
"#).map_err(mlua::Error::external)?;
        let javascript = r#"
const step = neolove.step;
for (let i = 0; i < 1000; i++) if (step(1) !== 2) throw Error('warmup');
for (let trial = 0; trial < 5; trial++) {
    let x = 0;
    const start = performance.now();
    for (let i = 0; i < 10000; i++) x = step(x);
    const elapsed = performance.now() - start;
    if (x !== 10000) throw Error('result');
    process.stderr.write(`${__filename.endsWith('.ts') ? 'TypeScript' : 'JavaScript'} trial ${trial}: ${elapsed.toFixed(3)} ms / 10000 native calls\n`);
}
"#;
        for extension in ["js", "ts"] {
            std::fs::write(root.join(format!("main.{extension}")), javascript)
                .map_err(mlua::Error::external)?;
        }
        std::fs::write(root.join("main.cs"), r#"
using NeoLOVE;
using System.Diagnostics;
public class Game : IGame {
    public void Start(GameContext game) {
        dynamic step = game.Global("step");
        for (int i = 0; i < 1000; i++) if ((long)step(1) != 2) throw new System.Exception("warmup");
        for (int trial = 0; trial < 5; trial++) {
            long x = 0;
            var timer = Stopwatch.StartNew();
            for (int i = 0; i < 10000; i++) x = (long)step(x);
            timer.Stop();
            if (x != 10000) throw new System.Exception("result");
            System.Console.Error.WriteLine($"C# trial {trial}: {timer.Elapsed.TotalMilliseconds:F3} ms / 10000 native calls");
        }
    }
}
"#).map_err(mlua::Error::external)?;
        for extension in ["py", "js", "ts", "cs"] {
            let runtime = match extension {
                "py" => ScriptRuntime::start(&lua, &root)?,
                "cs" => ScriptRuntime::start_csharp(&lua, &root)?,
                _ => ScriptRuntime::start_javascript(&lua, &root)?,
            };
            runtime.run(&lua, &root.join(format!("main.{extension}")))?;
        }
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    #[ignore = "manual bridge latency benchmark; prints timings without hardware-specific assertions"]
    fn benchmark_external_method_dispatch() -> mlua::Result<()> {
        let root =
            std::env::temp_dir().join(format!("neolove_bridge_bench_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        let lua = Lua::new();
        lua.load("object = {__neolove_bound_methods = {move = true}}; function object:move(x) return x + 1 end").exec()?;
        lua.globals().set(
            "report",
            lua.create_function(|_, (name, baseline, optimized): (String, f64, f64)| {
                println!(
                    "{name}: 2000 calls, legacy {baseline:.4}s, optimized {optimized:.4}s, {:.2}x",
                    baseline / optimized
                );
                Ok(())
            })?,
        )?;
        std::fs::write(
            root.join("main.py"),
            r#"
import time
import neolove as neo
obj = neo.object
for i in range(500):
    obj.move(i)
    obj["move"](obj, i)
start = time.perf_counter()
checksum = 0
for i in range(2000):
    method = obj['move']
    metadata = obj['__neolove_bound_methods']
    bound = metadata['move']
    checksum += method(obj, i)
baseline = time.perf_counter() - start
assert checksum == 2001000
start = time.perf_counter()
checksum = 0
for i in range(2000): checksum += obj.move(i)
elapsed = time.perf_counter() - start
assert checksum == 2001000
neo.report('Python', baseline, elapsed)
"#,
        )
        .map_err(mlua::Error::external)?;
        let runtime = ScriptRuntime::start(&lua, &root)?;
        runtime.run(&lua, &root.join("main.py"))?;
        drop(runtime);
        std::fs::write(root.join("main.cs"), r#"
using NeoLOVE;
using System.Diagnostics;
public class Game : IGame {
    public void Start(GameContext game) {
        dynamic obj = game.Global("object");
        for (int warm = 0; warm < 500; warm++) { obj.move(warm); dynamic method = obj["move"]; method(obj, warm); }
        var timer = Stopwatch.StartNew();
        long checksum = 0;
        for (int i = 0; i < 2000; i++) {
            dynamic method = obj["move"];
            dynamic metadata = obj.__neolove_bound_methods;
            bool bound = metadata.move;
            checksum += (long)method(obj, i);
        }
        double baseline = timer.Elapsed.TotalSeconds;
        if (checksum != 2001000) throw new System.Exception("legacy result");
        checksum = 0;
        timer.Restart();
        for (int i = 0; i < 2000; i++) checksum += (long)obj.move(i);
        double elapsed = timer.Elapsed.TotalSeconds;
        if (checksum != 2001000) throw new System.Exception("optimized result");
        game.Global("report")("C#", baseline, elapsed);
    }
}
"#).map_err(mlua::Error::external)?;
        let runtime = ScriptRuntime::start_csharp(&lua, &root)?;
        runtime.run(&lua, &root.join("main.cs"))?;
        drop(runtime);
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    /// Sequence reads and binary payloads, the two places where the bridge used
    /// to scale badly: iteration cost a round trip per element, and buffers
    /// crossed as a JSON array of integers.
    #[test]
    #[ignore = "manual bulk transfer benchmark; prints timings without hardware-specific assertions"]
    fn benchmark_bulk_transfer() -> mlua::Result<()> {
        let root =
            std::env::temp_dir().join(format!("neolove_bulk_bench_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        let lua = Lua::new();
        let values = lua.create_table()?;
        for index in 1..=1000i64 {
            values.raw_set(index, index)?;
        }
        lua.globals().set("values", values)?;
        lua.globals()
            .set("blob", lua.create_buffer(vec![7u8; 256 * 1024])?)?;
        lua.globals().set(
            "report",
            lua.create_function(|_, (name, label, seconds): (String, String, f64)| {
                println!("{name} {label}: {seconds:.4}s");
                Ok(())
            })?,
        )?;

        std::fs::write(
            root.join("main.py"),
            r#"
import time
import neolove as neo
values = neo.values
start = time.perf_counter()
for _ in range(20): assert len(list(values)) == 1000
neo.report('Python', '20 x 1000-element reads, bulk', time.perf_counter() - start)
start = time.perf_counter()
for _ in range(2): [values[i] for i in range(1, 1001)]
neo.report('Python', '2 x 1000-element reads, per element', time.perf_counter() - start)
start = time.perf_counter()
for _ in range(20): assert len(bytes(neo.blob)) == 256 * 1024
neo.report('Python', '20 x 256 KiB buffer reads', time.perf_counter() - start)
"#,
        )
        .map_err(mlua::Error::external)?;
        let runtime = ScriptRuntime::start(&lua, &root)?;
        runtime.run(&lua, &root.join("main.py"))?;
        drop(runtime);

        std::fs::write(
            root.join("main.js"),
            r#"
const values = neolove.values;
let start = performance.now();
for (let n = 0; n < 20; n++) if ([...values].length !== 1000) throw new Error('bulk');
report('JavaScript', '20 x 1000-element reads, bulk', (performance.now() - start) / 1000);
start = performance.now();
for (let n = 0; n < 2; n++) for (let i = 1; i <= 1000; i++) values[i];
report('JavaScript', '2 x 1000-element reads, per element', (performance.now() - start) / 1000);
start = performance.now();
for (let n = 0; n < 20; n++) if (neolove.blob[Symbol.iterator]().next().value !== 7) throw new Error('buffer');
report('JavaScript', '20 x 256 KiB buffer reads', (performance.now() - start) / 1000);
"#,
        )
        .map_err(mlua::Error::external)?;
        let runtime = ScriptRuntime::start_javascript(&lua, &root)?;
        runtime.run(&lua, &root.join("main.js"))?;
        drop(runtime);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    #[ignore = "manual transport benchmark"]
    fn benchmark_v8_transport() -> mlua::Result<()> {
        let root = std::env::temp_dir().join(format!("neolove_transport_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        let lua = Lua::new();
        lua.load("object = {x = 1}").exec()?;
        for extension in ["js", "ts"] {
            let file = root.join(format!("main.{extension}"));
            std::fs::write(&file, "const obj = neolove.object; for (let i=0; i<500; i++) obj.x; const start=performance.now(); for (let i=0; i<10000; i++) obj.x; require('node:process').stderr.write(`V8 10000 reads: ${performance.now()-start}ms\\n`);")
                .map_err(mlua::Error::external)?;
            let runtime = ScriptRuntime::start_javascript(&lua, &root)?;
            runtime.run(&lua, &file)?;
            drop(runtime);
        }
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn v8_javascript_and_typescript_preserve_bridge_semantics() -> mlua::Result<()> {
        for native in [false, true] {
            if native && !cfg!(feature = "embedded-node") {
                continue;
            }
            for extension in ["js", "ts"] {
                let root =
                    std::env::temp_dir().join(format!("neolove_v8_{}", uuid::Uuid::new_v4()));
                std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
                let lua = Lua::new();
                lua.load(
                    r#"
                object = {x = 4, values = {10, 20}, __neolove_bound_methods = {move = true}}
                function object:move(dx) self.x += dx; return self.x, self.x + 1 end
                function echo(value) return value end
                function invoke(callback) return callback(object, 3) end
            "#,
                )
                .exec()?;
                let annotation = if extension == "ts" { ": number" } else { "" };
                let code = r#"
                const obj = neolove.object;
                const amountANNOTATION = 2;
                const result = obj.move(amount);
                if (result[0] !== 6 || result[1] !== 7) throw new Error('multiple returns');
                if (obj.values[1] !== 10) throw new Error('one-based indexing');
                if (obj !== neolove.object || obj !== neolove.echo(obj)) throw new Error('object identity');
                const bytes = Uint8Array.from(neolove.echo(new Uint8Array([255, 0])));
                if (bytes[0] !== 255 || bytes[1] !== 0) throw new Error('binary data');
                const options = neolove.echo({items: [1, 2], keys: 'value'});
                if (options.items[2] !== 2 || options.keys !== 'value') throw new Error('options');
                const updated = neolove.invoke((entity, dt) => { entity.x += dt; return entity.x; });
                if (updated !== 9) throw new Error('nested callback');
                obj.move = (self, dx) => { self.x += dx * 2; return self.x; };
                if (obj.move(1) !== 11) throw new Error('live method replacement');
                console.log('V8 bridge passed');
            "#.replace("ANNOTATION", annotation);
                let entry = root.join(format!("main.{extension}"));
                std::fs::write(&entry, code).map_err(mlua::Error::external)?;
                let runtime = if native {
                    #[cfg(feature = "embedded-node")]
                    {
                        ProjectRuntime::Node(
                            crate::native_runtime::NativeRuntime::start_javascript(&lua, &root)?,
                        )
                    }
                    #[cfg(not(feature = "embedded-node"))]
                    {
                        unreachable!()
                    }
                } else {
                    ProjectRuntime::Worker(ScriptRuntime::start_javascript(&lua, &root)?)
                };
                runtime.run(&lua, &entry)?;
                drop(runtime);
                std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
            }
        }
        Ok(())
    }

    #[test]
    fn csharp_bridge_preserves_objects_callbacks_and_binary_data() -> mlua::Result<()> {
        let root =
            std::env::temp_dir().join(format!("neolove_csharp_bridge_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        std::fs::write(root.join("main.cs"), r#"
using System;
using NeoLOVE;
public static class Game {
    public static void Start() {
        dynamic obj = Engine.Global("object");
        object[] positions = obj.move(2);
        if (Convert.ToInt64(positions[0]) != 6 || Convert.ToInt64(positions[1]) != 7) throw new Exception("multiple returns");
        if (obj != Engine.Global("object")) throw new Exception("object identity");
        if (obj.values[1] != 10) throw new Exception("one-based indexing");
        dynamic echo = Engine.Global("echo");
        byte[] bytes = (byte[])echo(new byte[] {255, 0});
        if (bytes[0] != 255 || bytes[1] != 0) throw new Exception("binary data");
        dynamic mutable = Engine.Table(("x", 1), ("nested", Engine.Table(("label", "ok"))));
        mutable.x = 2;
        dynamic copied = echo(mutable);
        if (copied.x != 2 || copied.nested.label != "ok") throw new Exception("mutable options tables");
        dynamic options = echo(new {items = new[] {1, 2}, keys = "value"});
        if (options.items[2] != 2 || options.keys != "value") throw new Exception("options tables");
        Engine.Global("invoke")((Func<dynamic, double, double>)((entity, dt) => { entity.x += dt; return (double)entity.x; }));
        Engine.Global("multi")((Func<(object, int)>)(() => (null, 5)));
    }
}
"#).map_err(mlua::Error::external)?;
        let lua = Lua::new();
        lua.load(
            r#"
            object = {x = 4, values = {10, 20}, __neolove_bound_methods = {move = true}}
            function object:move(dx) self.x += dx; return self.x, self.x + 1 end
            function echo(value) return value end
            function invoke(callback) assert(callback(object, 3) == 9) end
            function multi(callback) local a, b = callback(); assert(a == nil and b == 5) end
        "#,
        )
        .exec()?;
        let runtime = ScriptRuntime::start_csharp(&lua, &root)?;
        runtime.run(&lua, &root.join("main.cs"))?;
        drop(runtime);
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn python_bridge_preserves_objects_callbacks_and_nested_calls() -> mlua::Result<()> {
        let root =
            std::env::temp_dir().join(format!("neolove_python_bridge_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        let lua = Lua::new();
        lua.load(
            r#"
            object = {x = 4, values = {10, 20}, __neolove_bound_methods = {move = true}}
            function object:move(dx) self.x += dx; return self.x, self.x + 1 end
            function echo(value) return value end
            function invoke(callback) return callback(object, 3) end
            function store(callback) saved = callback end
            function multi(callback) local a, b = callback(); assert(a == nil and b == 5) end
        "#,
        )
        .exec()?;
        let runtime = ScriptRuntime::start(&lua, &root)?;
        let path = root.join("main.py");
        std::fs::write(
            &path,
            r#"
import neolove as neo
import gc
obj = neo.object
assert obj.move(2) == (6, 7)
assert obj == neo.object
assert list(obj.values) == [10, 20]
assert obj.values[1] == 10
obj.x = 9
assert bytes(neo.echo(b'\xff\x00')) == b'\xff\x00'
assert neo.echo({'nested': [1, 2]}).nested[2] == 2
assert neo.echo({'items': [1, 2], 'keys': 'value'}).items[2] == 2
assert neo.echo({'keys': 'value'}).keys == 'value'

def callback(entity, dt):
    entity.x += dt
    assert neo.echo(entity) == entity
    return entity.x

assert neo.invoke(callback) == 12
neo.multi(lambda: (None, 5))
neo.store(callback)
for _ in range(100):
    assert neo.echo(neo.object).x == 12
# The only reference to a temporary table can die before its message is sent.
assert neo.echo(neo.echo({'x': 7})).x == 7
gc.collect()
"#,
        )
        .map_err(mlua::Error::external)?;
        runtime.run(&lua, &path)?;
        let saved: mlua::Function = lua.globals().get("saved")?;
        let object: mlua::Table = lua.globals().get("object")?;
        assert_eq!(saved.call::<i64>((object, 2))?, 14);
        assert!(
            runtime.values.borrow().len() < 30,
            "temporary engine handles must be released"
        );
        drop(runtime);
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    /// The single-round-trip method path must key off what an object actually
    /// declares, not off the engine's list of API method names: `width`,
    /// `angle` and `size` are all method names somewhere in the API and plain
    /// data fields here.
    #[test]
    fn method_fast_path_never_captures_data_fields() -> mlua::Result<()> {
        let root = std::env::temp_dir().join(format!("neolove_shape_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        let lua = Lua::new();
        lua.load(
            r#"
            object = {width = 42, angle = 3.5, size = "wide", values = {10, 20, 30},
                      __neolove_bound_methods = {move = true}}
            function object:move(dx) self.width += dx; return self.width end
            box = {width = 1}
            function pack(bytes) return bytes end
        "#,
        )
        .exec()?;

        let python = root.join("main.py");
        std::fs::write(
            &python,
            r#"
import neolove as neo
obj = neo.object
# Data fields that collide with engine method names stay data.
assert obj.width == 42, obj.width
assert obj.angle == 3.5
assert obj.size == "wide"
# A table that declares no methods has no fast path at all.
assert neo.box.width == 1
# The declared method still binds its receiver and returns through one request.
assert obj.move(8) == 50
assert obj.width == 50
# Whole-sequence reads match element-by-element reads.
assert list(obj.values) == [obj.values[1], obj.values[2], obj.values[3]] == [10, 20, 30]
# Every byte value survives the binary encoding.
payload = bytes(range(256))
assert bytes(neo.pack(payload)) == payload
"#,
        )
        .map_err(mlua::Error::external)?;
        let runtime = ScriptRuntime::start(&lua, &root)?;
        runtime.run(&lua, &python)?;
        drop(runtime);

        lua.load("object.width = 42").exec()?;
        let javascript = root.join("main.js");
        std::fs::write(
            &javascript,
            r#"
const obj = neolove.object;
if (obj.width !== 42 || obj.angle !== 3.5 || obj.size !== 'wide') throw new Error('data fields');
if (neolove.box.width !== 1) throw new Error('table without methods');
if (obj.move(8) !== 50 || obj.width !== 50) throw new Error('bound method');
const values = [...obj.values];
if (values.length !== 3 || values[0] !== obj.values[1] || values[2] !== 30) throw new Error('bulk read');
const payload = Uint8Array.from({length: 256}, (_, i) => i);
const returned = Uint8Array.from(neolove.pack(payload));
if (returned.length !== 256 || returned[255] !== 255 || returned[1] !== 1) throw new Error('binary');
"#,
        )
        .map_err(mlua::Error::external)?;
        let runtime = ScriptRuntime::start_javascript(&lua, &root)?;
        runtime.run(&lua, &javascript)?;
        drop(runtime);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    /// Runs in the backend that a project of the language gets.
    fn check_component(
        language: crate::ProjectLanguage,
        file: &str,
        source: &str,
        load: &str,
        lines: &[&str],
    ) -> mlua::Result<()> {
        let root = std::env::temp_dir().join(format!("neolove_component_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        std::fs::write(root.join(file), source).map_err(mlua::Error::external)?;
        let lua = Lua::new();
        lua.load(
            r#"
            printed = {}
            function print(line) table.insert(printed, tostring(line)) end
            function Inspector(value) return value end
            function Color4(r, g, b, a) return { r = r, g = g, b = b, a = a or 255 } end
            "#,
        )
        .exec()?;
        let runtime = super::ProjectRuntime::start(&lua, &root, language)?;
        lua.load(format!(
            r#"
            local component = {load}("./{file}")
            local state = {{}}
            for name, value in component do state[name] = value end
            local entity = {{ id = 7 }}
            if component.awake then component.awake(entity, state) end
            component.update(entity, state, 0.5)
            "#
        ))
        .exec()?;
        let printed: Vec<String> = lua.globals().get("printed")?;
        assert_eq!(printed, lines, "{file}");
        drop(runtime);
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)
    }

    #[test]
    fn python_components_can_have_any_class_name_and_log() -> mlua::Result<()> {
        check_component(
            crate::ProjectLanguage::Python,
            "ledge_walker.py",
            r#"
import sys
from neolove import Inspector, component

@component
class LedgeWalker:
    speed = Inspector(80.0)

    def update(self, dt):
        print(f"speed {self.speed:g}")
        sys.stderr.write("careful\n")
"#,
            "requirePython",
            &["speed 80", "careful"],
        )
    }

    #[test]
    fn javascript_components_log_with_every_console_function() -> mlua::Result<()> {
        check_component(
            crate::ProjectLanguage::JavaScript,
            "logger.js",
            r#"
export default neolove.component({
    speed: Inspector(80),
    update(dt) {
        console.log("speed", this.speed);
        console.warn("careful");
        console.error("bad");
    },
});
"#,
            "requireJavaScript",
            &["speed 80", "careful", "bad"],
        )
    }

    #[test]
    fn csharp_components_have_typed_inspector_fields_and_log() -> mlua::Result<()> {
        check_component(
            crate::ProjectLanguage::CSharp,
            "Turret.cs",
            r#"
using System;
using NeoLOVE;
public class Turret : ScriptComponent
{
    public Turret(GameContext game) : base(game) { }
    [Inspector(1, 10)] public int Lives => Field(3);
    [Inspector] public Color4Value Tint => Field(new Color4Value(255, 120, 80, 255));
    [Inspector] public string[] Items => Field(new[] { "sword", "key" });
    [Inspector] public Entity Target => Field<Entity>(null);
    [Inspector] public Rigidbody2D Body => Field<Rigidbody2D>(null);
    [Inspector] public ImageHandle Sprite => Field<ImageHandle>(null);
    protected override void OnUpdate(double dt)
    {
        Console.WriteLine($"lives {Lives}, green {Tint.G}, {Items[1]}");
        Console.Write("target ");
        Console.WriteLine(Target == null && Body == null && Sprite == null ? "none" : "some");
        Console.Error.WriteLine("careful");
        State.Set("Target", Entity);
        Console.WriteLine($"target {Target.Id}");
    }
}
"#,
            "requireCSharp",
            &["lives 3, green 120, key", "target none", "careful", "target 7"],
        )
    }

    #[test]
    fn python_errors_include_source_tracebacks() -> mlua::Result<()> {
        let root =
            std::env::temp_dir().join(format!("neolove_python_error_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        let path = root.join("main.py");
        std::fs::write(&path, "raise ValueError('specific failure')")
            .map_err(mlua::Error::external)?;
        let lua = Lua::new();
        let runtime = ScriptRuntime::start(&lua, &root)?;
        let error = runtime.run(&lua, &path).unwrap_err().to_string();
        assert!(
            error.contains("main.py") && error.contains("ValueError: specific failure"),
            "{error}"
        );
        drop(runtime);
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }
}

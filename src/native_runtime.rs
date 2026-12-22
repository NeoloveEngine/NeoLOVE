//! Shared direct-runtime value bridge for CLR, Node and native (Rust/C/C++)
//! libraries. References use counted handles; no Rust or Lua addresses escape
//! into game objects.
use crate::script_handles::Handles;
use mlua::{Lua, MultiValue, Value};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    ffi::c_void,
    path::Path,
    rc::{Rc, Weak},
    sync::atomic::{AtomicU64, Ordering},
};

#[repr(C, align(8))]
#[derive(Clone, Copy, Default)]
pub(crate) struct NativeValue {
    tag: u32,
    flags: u32,
    integer: i64,
    number: f64,
    data: *const c_void,
    length: usize,
    owner: usize,
}
type Dispatch = unsafe extern "C" fn(u64, u32, u64, *const NativeValue, *mut NativeValue) -> i32;
#[derive(Default)]
struct Arena {
    bytes: Vec<Box<[u8]>>,
    arrays: Vec<Box<[NativeValue]>>,
}
impl Arena {
    fn bytes(&mut self, tag: u32, bytes: &[u8]) -> NativeValue {
        let bytes = bytes.to_vec().into_boxed_slice();
        let value = NativeValue {
            tag,
            data: bytes.as_ptr().cast(),
            length: bytes.len(),
            ..Default::default()
        };
        self.bytes.push(bytes);
        value
    }
    fn array(&mut self, tag: u32, values: Vec<NativeValue>) -> NativeValue {
        let values = values.into_boxed_slice();
        let value = NativeValue {
            tag,
            data: values.as_ptr().cast(),
            length: values.len(),
            ..Default::default()
        };
        self.arrays.push(values);
        value
    }
    fn finish(self, mut value: NativeValue) -> NativeValue {
        if !self.bytes.is_empty() || !self.arrays.is_empty() {
            value.owner = Box::into_raw(Box::new(self)) as usize;
        }
        value
    }
}
impl NativeValue {
    fn integer(value: i64) -> Self {
        Self {
            tag: 2,
            integer: value,
            ..Default::default()
        }
    }
    // SAFETY contract: peer-owned buffers remain live for the entire synchronous
    // call. Validate framing, alignment and lengths before borrowing a slice.
    fn items(&self) -> mlua::Result<&[Self]> {
        if self.length == 0 {
            return Ok(&[]);
        }
        if self.data.is_null()
            || (self.data as usize) % std::mem::align_of::<Self>() != 0
            || self
                .length
                .checked_mul(std::mem::size_of::<Self>())
                .is_none_or(|size| size > isize::MAX as usize)
        {
            return Err(mlua::Error::external("Invalid .NET value array"));
        }
        Ok(unsafe { std::slice::from_raw_parts(self.data.cast(), self.length) })
    }
    fn bytes(&self) -> mlua::Result<&[u8]> {
        if self.length == 0 {
            return Ok(&[]);
        }
        if self.data.is_null() || self.length > isize::MAX as usize {
            return Err(mlua::Error::external("Invalid .NET byte span"));
        }
        Ok(unsafe { std::slice::from_raw_parts(self.data.cast(), self.length) })
    }
    fn text(&self) -> mlua::Result<&str> {
        std::str::from_utf8(self.bytes()?).map_err(mlua::Error::external)
    }
}
enum Host {
    #[cfg(all(feature = "embedded-csharp", not(target_os = "emscripten")))]
    CSharp(std::sync::Arc<crate::csharp_host::Host>),
    #[cfg(feature = "embedded-node")]
    Node(std::sync::Arc<crate::node_host::Host>),
    Library(crate::native_module::Library),
}
impl Host {
    fn open(&self, source: &Path, context: u64, callback: usize) -> Result<(u64, usize), String> {
        match self {
            #[cfg(all(feature = "embedded-csharp", not(target_os = "emscripten")))]
            Self::CSharp(host) => host
                .open(source, context, callback)
                .map(|session| (session.id, session.dispatch)),
            #[cfg(feature = "embedded-node")]
            Self::Node(host) => host.open(source, context, callback),
            Self::Library(library) => {
                let _ = source;
                library.open(context, callback)
            }
        }
    }
    fn close(&self, session: u64) {
        match self {
            #[cfg(all(feature = "embedded-csharp", not(target_os = "emscripten")))]
            Self::CSharp(host) => host.close(session),
            #[cfg(feature = "embedded-node")]
            Self::Node(host) => host.close(session),
            Self::Library(library) => library.close(session),
        }
    }
}
struct ManagedResult {
    value: NativeValue,
    dispatch: Dispatch,
    session: u64,
}
impl Drop for ManagedResult {
    fn drop(&mut self) {
        if self.value.owner != 0 {
            let mut ignored = NativeValue::default();
            unsafe {
                (self.dispatch)(self.session, 0, 0, &self.value, &mut ignored);
            }
        }
    }
}
pub(crate) struct Handle {
    value: Value,
    leases: usize,
    key: Option<(&'static str, usize)>,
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
thread_local! { static CONTEXTS: RefCell<HashMap<u64, Weak<NativeRuntime>>> = RefCell::new(HashMap::new()); }
static NEXT_CONTEXT: AtomicU64 = AtomicU64::new(1);
pub(crate) struct NativeRuntime {
    id: u64,
    lua: Lua,
    host: Host,
    session: Cell<u64>,
    dispatch: Cell<Option<Dispatch>>,
    pub(crate) values: RefCell<Handles<Handle>>,
    object_ids: RefCell<HashMap<(&'static str, usize), u64>>,
    namespaces: HashSet<usize>,
    methods: HashSet<&'static str>,
    released_callbacks: Rc<RefCell<Vec<u64>>>,
    /// Depth of calls into data-only modules (`requireNative(path, { access =
    /// "data" })`). While non-zero, native code cannot reach the engine.
    data_calls: Cell<u32>,
}
/// Marks a call into a data-only module for its duration, unwinding included.
struct DataCall<'a>(&'a Cell<u32>);
impl<'a> DataCall<'a> {
    fn enter(depth: &'a Cell<u32>) -> Self {
        depth.set(depth.get() + 1);
        Self(depth)
    }
}
impl Drop for DataCall<'_> {
    fn drop(&mut self) {
        self.0.set(self.0.get() - 1);
    }
}
/// Nesting limit for copying script tables into a data-only call.
const DATA_DEPTH: usize = 64;
impl Drop for NativeRuntime {
    fn drop(&mut self) {
        CONTEXTS.with(|contexts| contexts.borrow_mut().remove(&self.id));
        if self.session.get() != 0 {
            self.host.close(self.session.get());
        }
    }
}
impl NativeRuntime {
    #[cfg(all(test, feature = "embedded-csharp"))]
    pub(crate) fn test_session_id(&self) -> u64 {
        self.session.get()
    }
    #[cfg(all(feature = "embedded-csharp", not(target_os = "emscripten")))]
    pub(crate) fn start(lua: &Lua, root: &Path) -> mlua::Result<Rc<Self>> {
        let command = crate::csharp_runtime::prepare(root).map_err(mlua::Error::external)?;
        let assembly = command
            .get_args()
            .next()
            .ok_or_else(|| mlua::Error::external("C# assembly missing"))?;
        Self::open(
            lua,
            root,
            Host::CSharp(crate::csharp_host::Host::get().map_err(mlua::Error::external)?),
            Path::new(assembly),
            Some("requireCSharp"),
        )
    }
    #[cfg(feature = "embedded-node")]
    pub(crate) fn start_javascript(lua: &Lua, root: &Path) -> mlua::Result<Rc<Self>> {
        Self::open(
            lua,
            root,
            Host::Node(crate::node_host::Host::get().map_err(mlua::Error::external)?),
            root,
            Some("requireJavaScript"),
        )
    }
    /// A Rust/C/C++ library from [`crate::native_module`]. Its globals
    /// (`native`, `requireNative`) belong to `NativeModules`.
    pub(crate) fn start_library(
        lua: &Lua,
        library: crate::native_module::Library,
    ) -> mlua::Result<Rc<Self>> {
        Self::open(lua, Path::new(""), Host::Library(library), Path::new(""), None)
    }
    /// The module value for `path` (the managed side's `require`). With
    /// `data_only`, the module's functions receive copies of their arguments
    /// and cannot call back into the engine: they can only compute and return
    /// data.
    pub(crate) fn require(self: &Rc<Self>, path: &str, data_only: bool) -> mlua::Result<Value> {
        // Module dispatch is synchronous and borrows the path for this call.
        let input = NativeValue {
            tag: 4,
            data: path.as_ptr().cast(),
            length: path.len(),
            ..Default::default()
        };
        let result = self.managed(2, 0, &input)?;
        self.decode_in(&result.value, data_only)
    }
    fn open(
        lua: &Lua,
        _root: &Path,
        host: Host,
        source: &Path,
        module_name: Option<&str>,
    ) -> mlua::Result<Rc<Self>> {
        let runtime = Rc::new(Self {
            id: NEXT_CONTEXT.fetch_add(1, Ordering::Relaxed),
            lua: lua.clone(),
            host,
            session: Cell::new(0),
            dispatch: Cell::new(None),
            values: RefCell::new(Handles::default()),
            object_ids: RefCell::new(HashMap::new()),
            namespaces: lua
                .globals()
                .pairs::<Value, Value>()
                .filter_map(|pair| match pair.ok()? {
                    (_, Value::Table(table)) => Some(table.to_pointer() as usize),
                    _ => None,
                })
                .collect(),
            methods: include_str!("project_template/neolove_engine_api.d.luau")
                .lines()
                .filter_map(|line| {
                    let (name, signature) = line.trim().split_once(':')?;
                    signature.trim_start().starts_with("(self:").then_some(name)
                })
                .collect(),
            released_callbacks: Rc::default(),
            data_calls: Cell::new(0),
        });
        CONTEXTS.with(|contexts| {
            contexts
                .borrow_mut()
                .insert(runtime.id, Rc::downgrade(&runtime))
        });
        if let Some(module_name) = module_name {
            let weak = Rc::downgrade(&runtime);
            lua.globals().set(
                module_name,
                lua.create_function(move |_, path: String| {
                    weak.upgrade()
                        .ok_or_else(|| mlua::Error::external("Native runtime stopped"))?
                        .require(&path, false)
                })?,
            )?;
        }
        let session = runtime
            .host
            .open(source, runtime.id, engine_call as *const () as usize)
            .map_err(mlua::Error::external)?;
        runtime.session.set(session.0);
        // SAFETY: Open returns a dispatch entry point with the shared ABI.
        // The host keeps its game context alive until this runtime is dropped.
        runtime.dispatch.set(Some(unsafe {
            std::mem::transmute::<usize, Dispatch>(session.1)
        }));
        Ok(runtime)
    }
    pub(crate) fn run(self: &Rc<Self>, path: &Path) -> mlua::Result<()> {
        let mut arena = Arena::default();
        let input = arena.bytes(4, path.to_string_lossy().as_bytes());
        self.managed(1, 0, &input)?;
        Ok(())
    }
    #[cfg(feature = "embedded-node")]
    pub(crate) fn tick(&self) -> mlua::Result<()> {
        self.managed(5, 0, &NativeValue::default())?;
        Ok(())
    }
    fn raw_managed(
        &self,
        operation: u32,
        id: u64,
        input: &NativeValue,
    ) -> mlua::Result<ManagedResult> {
        let dispatch = self
            .dispatch
            .get()
            .ok_or_else(|| mlua::Error::external("Native runtime stopped"))?;
        let mut value = NativeValue::default();
        let status = unsafe { dispatch(self.session.get(), operation, id, input, &mut value) };
        let result = ManagedResult {
            value,
            dispatch,
            session: self.session.get(),
        };
        if status != 0 {
            if status < 0 {
                return Err(mlua::Error::external(
                    "Native host session dispatch failed or closed",
                ));
            }
            return Err(mlua::Error::external(result.value.text()?.to_owned()));
        }
        Ok(result)
    }
    fn managed(&self, operation: u32, id: u64, input: &NativeValue) -> mlua::Result<ManagedResult> {
        let released = std::mem::take(&mut *self.released_callbacks.borrow_mut());
        if !released.is_empty() {
            let mut arena = Arena::default();
            let input = arena.array(
                6,
                released
                    .into_iter()
                    .map(|id| NativeValue::integer(id as i64))
                    .collect(),
            );
            self.raw_managed(4, 0, &input)?;
        }
        self.raw_managed(operation, id, input)
    }
    fn value(&self, id: u64) -> mlua::Result<Value> {
        self.values
            .borrow()
            .get(&id)
            .map(|value| value.value.clone())
            .ok_or_else(|| mlua::Error::external("Native engine value expired"))
    }
    fn encode(&self, value: Value, arena: &mut Arena) -> mlua::Result<NativeValue> {
        Ok(match value {
            Value::Nil => NativeValue::default(),
            Value::Boolean(value) => NativeValue {
                tag: 1,
                integer: i64::from(value),
                ..Default::default()
            },
            Value::Integer(value) => NativeValue::integer(i64::from(value)),
            Value::Number(value) => NativeValue {
                tag: 3,
                number: value,
                ..Default::default()
            },
            Value::String(value) => arena.bytes(
                if value.to_str().is_ok() { 4 } else { 7 },
                &value.as_bytes(),
            ),
            value => {
                let namespace = matches!(&value, Value::Table(table) if self.namespaces.contains(&(table.to_pointer() as usize)));
                let flags = match &value {
                    Value::Table(_) if namespace => 1,
                    Value::Function(_) => 2,
                    Value::UserData(_) => 3,
                    Value::Buffer(_) => 4,
                    _ => 0,
                };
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
                    let inserted = self.values.borrow_mut().insert(Handle {
                        value,
                        leases: 1,
                        key,
                    });
                    let id = inserted.map_err(|_| {
                        mlua::Error::external("Native engine handle range exhausted")
                    })?;
                    if let Some(key) = key {
                        self.object_ids.borrow_mut().insert(key, id);
                    }
                    id
                };
                NativeValue {
                    tag: 5,
                    flags,
                    integer: id as i64,
                    ..Default::default()
                }
            }
        })
    }
    /// A by-value copy of a script value for a data-only call: tables become
    /// records or arrays, so nothing the native code receives refers back to
    /// the game. Functions and other engine objects nested in tables (entity
    /// methods, for example) are left out; passing one directly is an error.
    fn encode_data(
        &self,
        value: Value,
        arena: &mut Arena,
        path: &mut Vec<usize>,
    ) -> mlua::Result<Option<NativeValue>> {
        Ok(Some(match value {
            Value::Nil
            | Value::Boolean(_)
            | Value::Integer(_)
            | Value::Number(_)
            | Value::String(_) => self.encode(value, arena)?,
            Value::Buffer(buffer) => arena.bytes(7, &buffer.to_vec()),
            Value::Table(table) => {
                let pointer = table.to_pointer() as usize;
                if path.contains(&pointer) {
                    return Err(mlua::Error::external(
                        "data-only native modules cannot receive a table that contains itself",
                    ));
                }
                if path.len() >= DATA_DEPTH {
                    return Err(mlua::Error::external(format!(
                        "tables passed to data-only native modules are limited to {DATA_DEPTH} levels"
                    )));
                }
                path.push(pointer);
                let mut pairs = Vec::new();
                for pair in table.pairs::<Value, Value>() {
                    let (key, value) = pair?;
                    let Some(key) = self.encode_data(key, arena, path)? else { continue };
                    if matches!(key.tag, 5 | 6 | 7 | 8) {
                        continue;
                    }
                    if let Some(value) = self.encode_data(value, arena, path)? {
                        pairs.push((key, value));
                    }
                }
                path.pop();
                // 1..n integer keys and nothing else: send an array.
                let length = pairs.len();
                let sequence = length > 0
                    && pairs.iter().all(|(key, _)| {
                        key.tag == 2 && key.integer >= 1 && key.integer as usize <= length
                    });
                if sequence {
                    let mut items = vec![NativeValue::default(); length];
                    for (key, value) in pairs {
                        items[key.integer as usize - 1] = value;
                    }
                    arena.array(6, items)
                } else {
                    let flat = pairs.into_iter().flat_map(|(key, value)| [key, value]).collect();
                    arena.array(8, flat)
                }
            }
            _ if path.is_empty() => {
                return Err(mlua::Error::external(format!(
                    "data-only native modules accept plain data; got a {}",
                    value.type_name()
                )));
            }
            _ => return Ok(None),
        }))
    }
    fn decode(self: &Rc<Self>, value: &NativeValue) -> mlua::Result<Value> {
        self.decode_in(value, false)
    }
    /// `data_only` marks native functions found in `value` (a data-only
    /// module and the callbacks it returns) as data-only calls.
    fn decode_in(self: &Rc<Self>, value: &NativeValue, data_only: bool) -> mlua::Result<Value> {
        Ok(match value.tag {
            0 => Value::Nil,
            1 => Value::Boolean(value.integer != 0),
            // Luau integers are 32-bit on wasm32; wider values become numbers.
            2 => mlua::Integer::try_from(value.integer)
                .map_or(Value::Number(value.integer as f64), Value::Integer),
            3 => Value::Number(value.number),
            4 => Value::String(self.lua.create_string(value.bytes()?)?),
            5 => self.value(value.integer as u64)?,
            6 | 8 => {
                let values = value.items()?;
                let table = if value.tag == 8 {
                    self.lua.create_table_with_capacity(0, values.len() / 2)?
                } else {
                    self.lua.create_table_with_capacity(values.len(), 0)?
                };
                if value.tag == 8 {
                    if values.len() % 2 != 0 {
                        return Err(mlua::Error::external("Invalid native record"));
                    }
                    for pair in values.chunks_exact(2) {
                        table.raw_set(
                            self.decode_in(&pair[0], data_only)?,
                            self.decode_in(&pair[1], data_only)?,
                        )?;
                    }
                } else {
                    for (index, value) in values.iter().enumerate() {
                        table.raw_set(index + 1, self.decode_in(value, data_only)?)?;
                    }
                }
                Value::Table(table)
            }
            7 => Value::Buffer(self.lua.create_buffer(value.bytes()?)?),
            9 => {
                let weak = Rc::downgrade(self);
                let lease = CallbackLease {
                    id: value.integer as u64,
                    released: self.released_callbacks.clone(),
                };
                Value::Function(self.lua.create_function(move |_, args: MultiValue| {
                    let runtime = weak
                        .upgrade()
                        .ok_or_else(|| mlua::Error::external("Native runtime stopped"))?;
                    let mut arena = Arena::default();
                    let mut path = Vec::new();
                    let mut encode = |value| {
                        if data_only {
                            runtime.encode_data(value, &mut arena, &mut path)
                                .map(Option::unwrap_or_default)
                        } else {
                            runtime.encode(value, &mut arena)
                        }
                    };
                    // Keep the input alive through dispatch. Both access modes
                    // reuse the incoming argument queue for the return values.
                    let mut args = args;
                    let length = args.len();
                    let mut small = [NativeValue::default(); 8];
                    let large;
                    let data = if length <= small.len() {
                        for (slot, value) in small.iter_mut().zip(args.drain(..)) {
                            *slot = encode(value)?;
                        }
                        small.as_ptr()
                    } else {
                        large = args.drain(..).map(encode).collect::<mlua::Result<Vec<_>>>()?;
                        large.as_ptr()
                    };
                    let input = NativeValue {
                        tag: 6,
                        data: data.cast(),
                        length,
                        ..Default::default()
                    };
                    let result = {
                        let _call = data_only.then(|| DataCall::enter(&runtime.data_calls));
                        runtime.managed(3, lease.id(), &input)?
                    };
                    if result.value.tag == 6 && result.value.flags == 1 {
                        for item in result.value.items()? {
                            args.push_back(runtime.decode_in(item, data_only)?);
                        }
                    } else {
                        args.push_back(runtime.decode_in(&result.value, data_only)?);
                    }
                    Ok(args)
                })?)
            }
            10 => Value::Function(self.lua.create_function(|_, _: MultiValue| Ok(()))?),
            _ => return Err(mlua::Error::external("Invalid native value tag")),
        })
    }
    fn member(&self, object: &Value, key: Value) -> mlua::Result<(Value, bool)> {
        let namespace = matches!(object, Value::Table(table) if self.namespaces.contains(&(table.to_pointer() as usize)));
        crate::script_values::resolve_member(object, key, namespace, &self.methods)
    }
    fn call(
        &self,
        object: Value,
        key: Option<Value>,
        args: impl mlua::IntoLuaMulti,
    ) -> mlua::Result<MultiValue> {
        let callable = if let Some(key) = key {
            let (callable, bound) = self.member(&object, key)?;
            if bound {
                return crate::script_values::call_value(callable, (object, args));
            }
            callable
        } else {
            object
        };
        crate::script_values::call_value(callable, args)
    }
    fn args(self: &Rc<Self>, input: &NativeValue) -> mlua::Result<MultiValue> {
        if input.tag != 6 {
            return Err(mlua::Error::external("Missing native argument array"));
        }
        input
            .items()?
            .iter()
            .map(|value| self.decode(value))
            .collect()
    }
    fn result(&self, values: MultiValue, arena: &mut Arena) -> mlua::Result<NativeValue> {
        match values.len() {
            0 | 1 => values
                .into_iter()
                .next()
                .map_or_else(|| Ok(NativeValue::default()), |value| self.encode(value, arena)),
            _ => {
                let values = values
                    .into_iter()
                    .map(|value| self.encode(value, arena))
                    .collect::<mlua::Result<Vec<_>>>()?;
                Ok(arena.array(6, values))
            }
        }
    }
    fn dispatch(
        self: &Rc<Self>,
        operation: u32,
        id: u64,
        key: &NativeValue,
        input: &NativeValue,
        arena: &mut Arena,
    ) -> mlua::Result<NativeValue> {
        // Releasing handles is bookkeeping, not engine access.
        if self.data_calls.get() > 0 && operation != 16 {
            return Err(mlua::Error::external(
                "this native module was loaded with access = \"data\": it can compute \
                 and return values, but cannot read or change the game (engine globals, \
                 entities, or callbacks)",
            ));
        }
        if operation == 1 {
            return self.encode(self.lua.globals().get::<Value>(key.text()?)?, arena);
        }
        if operation == 18 {
            let names = self
                .lua
                .globals()
                .pairs::<Value, Value>()
                .filter_map(|pair| match pair {
                    Ok((Value::String(name), _)) => Some(Ok(arena.bytes(4, &name.as_bytes()))),
                    Ok(_) => None,
                    Err(error) => Some(Err(error)),
                })
                .collect::<mlua::Result<Vec<_>>>()?;
            return Ok(arena.array(6, names));
        }
        if operation == 16 {
            let mut removed = Vec::new();
            {
                let mut values = self.values.borrow_mut();
                for id in input.items()? {
                    let id = id.integer as u64;
                    if let Some(handle) = values.get_mut(&id) {
                        handle.leases -= 1;
                        if handle.leases == 0 {
                            let handle = values.remove(&id);
                            if let Some(key) = handle.as_ref().and_then(|handle| handle.key) {
                                self.object_ids.borrow_mut().remove(&key);
                            }
                            // Dropped after the borrow, as dropping runs code.
                            removed.extend(handle);
                        }
                    }
                }
            }
            drop(removed);
            return Ok(NativeValue::default());
        }
        if operation == 14 || operation == 15 {
            return self.fields(key, input, operation == 15, arena);
        }
        let object = self.value(id)?;
        match operation {
            17 => {
                let mut names = Vec::new();
                if let Value::Table(table) = object {
                    let namespace = self.namespaces.contains(&(table.to_pointer() as usize));
                    let metadata = if namespace {
                        Some(table)
                    } else {
                        match table.raw_get::<Value>("__neolove_bound_methods")? {
                            Value::Table(metadata) => Some(metadata),
                            _ => None,
                        }
                    };
                    if let Some(metadata) = metadata {
                        for pair in metadata.pairs::<Value, Value>() {
                            let (name, value) = pair?;
                            let Value::String(name) = name else { continue };
                            if (namespace && matches!(value, Value::Function(_)))
                                || (!namespace && matches!(value, Value::Boolean(true)))
                            {
                                names.push(arena.bytes(4, &name.as_bytes()));
                            }
                        }
                    }
                }
                Ok(arena.array(6, names))
            }
            2 => {
                let name = if key.tag == 4 {
                    std::str::from_utf8(key.bytes()?).ok()
                } else {
                    None
                };
                let value = if let Some(name) = name {
                    crate::script_values::read_named_field(&object, name)?
                } else {
                    crate::script_values::read_field(&object, &self.decode(key)?)?
                };
                self.encode(value, arena)
            }
            3 => {
                let name = if key.tag == 4 {
                    std::str::from_utf8(key.bytes()?).ok()
                } else {
                    None
                };
                let (member, bound) = if let Some(name) = name {
                    let namespace = matches!(&object, Value::Table(table) if self.namespaces.contains(&(table.to_pointer() as usize)));
                    crate::script_values::resolve_named_member(&object, name, namespace, &self.methods)?
                } else {
                    self.member(&object, self.decode(key)?)?
                };
                if !bound {
                    return self.encode(member, arena);
                }
                let Value::Function(function) = member else {
                    return Err(mlua::Error::external("Invalid native method"));
                };
                self.encode(
                    Value::Function(self.lua.create_function(move |_, mut args: MultiValue| {
                        args.push_front(object.clone());
                        function.call::<MultiValue>(args)
                    })?),
                    arena,
                )
            }
            4 => {
                let name = if key.tag == 4 {
                    std::str::from_utf8(key.bytes()?).ok()
                } else {
                    None
                };
                if let Some(name) = name {
                    crate::script_values::write_named_field(&object, name, self.decode(input)?)?;
                } else {
                    crate::script_values::write_field(&object, &self.decode(key)?, self.decode(input)?)?;
                }
                Ok(NativeValue::default())
            }
            5 | 6 => {
                if input.tag != 6 {
                    return Err(mlua::Error::external("Missing native argument array"));
                }
                let key = if operation == 6 {
                    Some(self.decode(key)?)
                } else {
                    None
                };
                // mlua pushes tuples directly onto its stack. Small native calls
                // need no temporary argument deque, including bound receivers.
                let returned = match input.items()? {
                    [] => self.call(object, key, ())?,
                    [a] => self.call(object, key, self.decode(a)?)?,
                    [a, b] => self.call(object, key, (self.decode(a)?, self.decode(b)?))?,
                    [a, b, c] => self.call(
                        object,
                        key,
                        (self.decode(a)?, self.decode(b)?, self.decode(c)?),
                    )?,
                    _ => self.call(object, key, self.args(input)?)?,
                };
                self.result(returned, arena)
            }
            7 => match object {
                Value::Table(table) => Ok(NativeValue::integer(i64::from(table.len()?))),
                Value::Buffer(buffer) => Ok(NativeValue::integer(buffer.len() as i64)),
                _ => Err(mlua::Error::external("object has no length")),
            },
            8 => match object {
                Value::Buffer(buffer) => Ok(arena.bytes(7, &buffer.to_vec())),
                _ => Err(mlua::Error::external("object is not a buffer")),
            },
            9 | 10 => {
                let Value::Table(table) = object else {
                    return Err(mlua::Error::external("object is not a table"));
                };
                let values = if operation == 9 {
                    table
                        .sequence_values::<Value>()
                        .collect::<mlua::Result<Vec<_>>>()?
                } else {
                    table
                        .pairs::<Value, Value>()
                        .map(|pair| pair.map(|(key, _)| key))
                        .collect::<mlua::Result<Vec<_>>>()?
                };
                let values = values
                    .into_iter()
                    .map(|value| self.encode(value, arena))
                    .collect::<mlua::Result<Vec<_>>>()?;
                Ok(arena.array(6, values))
            }
            11 => Ok(NativeValue {
                tag: 1,
                integer: i64::from(object.equals(&self.decode(input)?)?),
                ..Default::default()
            }),
            12 | 13 => {
                let rows = input
                    .items()?
                    .iter()
                    .map(|row| self.args(row))
                    .collect::<mlua::Result<Vec<_>>>()?;
                let key = if operation == 13 {
                    Some(self.decode(key)?)
                } else {
                    None
                };
                for (index, args) in rows.into_iter().enumerate() {
                    self.call(object.clone(), key.clone(), args).map_err(|e| {
                        mlua::Error::external(format!("bulk call at index {index} failed: {e}"))
                    })?;
                }
                Ok(NativeValue::default())
            }
            _ => Err(mlua::Error::external("Unknown native operation")),
        }
    }
    fn fields(
        self: &Rc<Self>,
        names: &NativeValue,
        input: &NativeValue,
        write: bool,
        arena: &mut Arena,
    ) -> mlua::Result<NativeValue> {
        let names = names
            .items()?
            .iter()
            .map(|name| self.lua.create_string(name.text()?).map(Value::String))
            .collect::<mlua::Result<Vec<_>>>()?;
        let parts = input.items()?;
        let targets = if write {
            parts
                .first()
                .ok_or_else(|| mlua::Error::external("Missing field targets"))?
                .items()?
        } else {
            parts
        };
        let targets = targets
            .iter()
            .map(|id| self.value(id.integer as u64))
            .collect::<mlua::Result<Vec<_>>>()?;
        if write {
            let rows = parts
                .get(1)
                .ok_or_else(|| mlua::Error::external("Missing field rows"))?
                .items()?
                .iter()
                .map(|row| self.args(row))
                .collect::<mlua::Result<Vec<_>>>()?;
            if rows.len() != targets.len() || rows.iter().any(|row| row.len() != names.len()) {
                return Err(mlua::Error::external(
                    "Field write dimensions must match objects and field names",
                ));
            }
            for (row, (target, values)) in targets.iter().zip(rows).enumerate() {
                for (column, (name, value)) in names.iter().zip(values).enumerate() {
                    crate::script_values::write_field(target, name, value).map_err(|e| {
                        mlua::Error::external(format!(
                            "field write at object index {row}, field index {column} failed: {e}"
                        ))
                    })?;
                }
            }
            Ok(NativeValue::default())
        } else {
            // Finish every getter before issuing proxy leases. If a later
            // getter fails, no unreachable managed result can own those leases.
            let mut rows = Vec::new();
            for (row, target) in targets.iter().enumerate() {
                let mut values = Vec::new();
                for (column, name) in names.iter().enumerate() {
                    let value = crate::script_values::read_field(target, name).map_err(|e| {
                        mlua::Error::external(format!(
                            "field read at object index {row}, field index {column} failed: {e}"
                        ))
                    })?;
                    values.push(value);
                }
                rows.push(values);
            }
            let rows = rows
                .into_iter()
                .map(|row| {
                    let values = row
                        .into_iter()
                        .map(|value| self.encode(value, arena))
                        .collect::<mlua::Result<Vec<_>>>()?;
                    Ok(arena.array(6, values))
                })
                .collect::<mlua::Result<Vec<_>>>()?;
            Ok(arena.array(6, rows))
        }
    }
}

unsafe extern "C" fn engine_call(
    context: u64,
    operation: u32,
    id: u64,
    key: *const NativeValue,
    input: *const NativeValue,
    output: *mut NativeValue,
) -> i32 {
    if output.is_null() {
        return 1;
    }
    unsafe {
        *output = NativeValue::default();
    }
    if operation == 0 {
        if !input.is_null() && unsafe { (*input).owner } != 0 {
            // Only Rust-created result owners are sent to this release entry.
            unsafe {
                drop(Box::from_raw((*input).owner as *mut Arena));
            }
        }
        return 0;
    }
    let mut arena = Arena::default();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let runtime = CONTEXTS
            .with(|contexts| contexts.borrow().get(&context).and_then(Weak::upgrade))
            .ok_or_else(|| {
                mlua::Error::external(
                    "Native engine access outside its engine thread or after runtime shutdown",
                )
            })?;
        let empty = NativeValue::default();
        let key = if key.is_null() {
            &empty
        } else {
            unsafe { &*key }
        };
        let input = if input.is_null() {
            &empty
        } else {
            unsafe { &*input }
        };
        runtime.dispatch(operation, id, key, input, &mut arena)
    }));
    let (status, value) = match result {
        Ok(Ok(value)) => (0, value),
        Ok(Err(error)) => (1, arena.bytes(4, error.to_string().as_bytes())),
        Err(_) => (1, arena.bytes(4, b"Native engine panic during script call")),
    };
    unsafe {
        *output = arena.finish(value);
    }
    status
}

#[cfg(all(test, feature = "embedded-node"))]
mod node_tests {
    use super::*;

    #[test]
    fn native_node_frame_tick_releases_redundant_callback_reference_leases() -> mlua::Result<()> {
        let root =
            std::env::temp_dir().join(format!("neolove_node_leases_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        std::fs::write(
            root.join("main.js"),
            "const object = neolove.object; globalThis.pinnedInstall = neolove.install; pinnedInstall(entity => entity === object);",
        )
        .map_err(mlua::Error::external)?;
        let lua = Lua::new();
        lua.load("object = {}; function install(callback) held = callback end")
            .exec()?;
        let runtime = NativeRuntime::start_javascript(&lua, &root)?;
        runtime.run(&root.join("main.js"))?;
        let leases = || {
            runtime
                .values
                .borrow()
                .values()
                .map(|value| value.leases)
                .sum::<usize>()
        };
        let initial = leases();
        let callback: mlua::Function = lua.globals().get("held")?;
        let object: mlua::Table = lua.globals().get("object")?;
        for _ in 0..1000 {
            assert!(callback.call::<bool>(object.clone())?);
        }
        assert_eq!(leases(), initial + 1000);
        runtime.tick()?;
        assert_eq!(leases(), initial);
        assert!(callback.call::<bool>(object)?);
        runtime.tick()?;
        assert_eq!(leases(), initial);
        drop(runtime);
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }
}

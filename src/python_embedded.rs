//! Direct CPython adapter over the shared engine bindings.
//! Python objects contain integer handles, never Lua pointers or Rust Rc values.
use crate::script_handles::Handles;
use mlua::{Lua, MultiValue, Value};
use pyo3::{
    IntoPyObjectExt,
    exceptions::{PyRuntimeError, PyTypeError, PyValueError},
    prelude::*,
    types::{PyBool, PyByteArray, PyBytes, PyDict, PyFloat, PyInt, PyList, PyString, PyTuple},
};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    ffi::CString,
    path::Path,
    rc::{Rc, Weak},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

thread_local! {
    static CONTEXTS: RefCell<HashMap<u64, Weak<EmbeddedPython>>> = RefCell::new(HashMap::new());
}
static NEXT_CONTEXT: AtomicU64 = AtomicU64::new(1);
#[derive(Default)]
struct PendingReleases {
    ids: Mutex<Vec<u64>>,
    pending: AtomicBool,
}
impl PendingReleases {
    fn push(&self, id: u64) {
        self.ids
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(id);
        self.pending.store(true, Ordering::Release);
    }
    fn take(&self) -> Vec<u64> {
        // Cached functions with primitive arguments/results usually have
        // nothing to release. Avoid locking the destructor queue on that path.
        if !self.pending.swap(false, Ordering::Acquire) {
            return Vec::new();
        }
        std::mem::take(
            &mut *self
                .ids
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }
}
type Releases = Arc<PendingReleases>;
fn error(e: impl std::fmt::Display) -> PyErr {
    PyRuntimeError::new_err(e.to_string())
}
fn traceback(py: Python<'_>, e: PyErr) -> mlua::Error {
    let text = py
        .import("traceback")
        .and_then(|m| m.call_method1("format_exception", (e.value(py),)))
        .and_then(|parts| parts.extract::<Vec<String>>())
        .map(|parts| parts.concat())
        .unwrap_or_else(|_| e.to_string());
    mlua::Error::external(text)
}
fn context(id: u64) -> PyResult<Rc<EmbeddedPython>> {
    let runtime = CONTEXTS
        .with(|contexts| contexts.borrow().get(&id).and_then(Weak::upgrade))
        .ok_or_else(|| {
            error("Python engine object used outside its engine thread or after runtime shutdown")
        })?;
    runtime.collect();
    Ok(runtime)
}

pub(crate) struct EmbeddedPython {
    id: u64,
    lua: Lua,
    globals: Py<PyDict>,
    environment: RefCell<Option<Py<PyAny>>>,
    values: RefCell<Handles<Value>>,
    released: Releases,
    namespaces: HashSet<usize>,
    methods: HashSet<&'static str>,
}
impl Drop for EmbeddedPython {
    fn drop(&mut self) {
        CONTEXTS.with(|contexts| {
            contexts.borrow_mut().remove(&self.id);
        });
        Python::attach(|py| {
            if let Some(environment) = self.environment.get_mut().take() {
                let _ = environment.bind(py).call_method0("close");
            }
            self.globals.bind(py).clear();
        });
    }
}
impl EmbeddedPython {
    #[cfg(test)]
    pub(crate) fn new(lua: &Lua) -> PyResult<Rc<Self>> {
        Self::with_root(lua, None)
    }
    pub(crate) fn start(lua: &Lua, root: &Path) -> mlua::Result<Rc<Self>> {
        let root = dunce::canonicalize(root).map_err(mlua::Error::external)?;
        let runtime =
            Self::with_root(lua, Some(&root)).map_err(|e| Python::attach(|py| traceback(py, e)))?;
        let weak = Rc::downgrade(&runtime);
        lua.globals().set(
            "requirePython",
            lua.create_function(move |_, path: String| {
                let runtime = weak
                    .upgrade()
                    .ok_or_else(|| mlua::Error::external("Python runtime stopped"))?;
                runtime.module(&path)
            })?,
        )?;
        Ok(runtime)
    }
    fn with_root(lua: &Lua, root: Option<&Path>) -> PyResult<Rc<Self>> {
        Python::attach(|py| {
            let globals = PyDict::new(py);
            let runtime = Rc::new(Self {
                id: NEXT_CONTEXT.fetch_add(1, Ordering::Relaxed),
                lua: lua.clone(),
                globals: globals.clone().unbind(),
                environment: RefCell::new(None),
                values: RefCell::new(Handles::default()),
                released: Arc::default(),
                namespaces: lua
                    .globals()
                    .pairs::<Value, Value>()
                    .filter_map(|p| match p.ok()? {
                        (_, Value::Table(t)) => Some(t.to_pointer() as usize),
                        _ => None,
                    })
                    .chain(std::iter::once(lua.globals().to_pointer() as usize))
                    .collect(),
                methods: crate::script_values::declared_methods(),
            });
            CONTEXTS.with(|contexts| {
                contexts
                    .borrow_mut()
                    .insert(runtime.id, Rc::downgrade(&runtime));
            });
            let support = PyDict::new(py);
            support.set_item("__name__", "_neolove_embedded_support")?;
            py.run(
                &CString::new(concat!(include_str!("python_component.py"), include_str!("python_embedded.py"))).expect("no null bytes"),
                Some(&support),
                None,
            )?;
            let environment = support.get_item("Environment")?.expect("python_embedded.py defines it").call1((
                runtime.to_python(py, Value::Table(lua.globals()))?,
                Py::new(
                    py,
                    NativeApi {
                        runtime: runtime.id,
                    },
                )?,
                runtime.id,
                root.map(|root| root.to_string_lossy().into_owned()),
            ))?;
            globals.update(
                environment
                    .getattr("globals")?
                    .cast::<PyDict>()?
                    .as_mapping(),
            )?;
            // Entry execution and exec() must share the same dictionary.
            environment.setattr("globals", &globals)?;
            *runtime.environment.borrow_mut() = Some(environment.unbind());
            Ok(runtime)
        })
    }
    fn environment(&self, py: Python<'_>) -> Py<PyAny> {
        self.environment.borrow().as_ref().expect("set when it started").clone_ref(py)
    }
    pub(crate) fn run(self: &Rc<Self>, path: &Path) -> mlua::Result<()> {
        self.collect();
        Python::attach(|py| {
            let environment = self.environment(py);
            let result = environment
                .bind(py)
                .call_method1("run", (path.to_string_lossy().as_ref(),));
            self.finish(py, result.map(|_| ()))
        })
    }
    fn module(self: &Rc<Self>, path: &str) -> mlua::Result<Value> {
        self.collect();
        Python::attach(|py| {
            let result = self
                .environment(py)
                .bind(py)
                .call_method1("require", (path,))
                .and_then(|value| self.from_python(&value));
            self.finish(py, result)
        })
    }
    fn finish<T>(&self, py: Python<'_>, result: PyResult<T>) -> mlua::Result<T> {
        // Preserve the original exception if both script execution and flushing
        // pending output fail. Never hold a RefCell borrow across Python code.
        let flush = self.environment(py).bind(py).call_method0("flush");
        let result = result
            .and_then(|value| flush.map(|_| value))
            .map_err(|e| traceback(py, e));
        self.collect();
        result
    }
    #[cfg(test)]
    pub(crate) fn exec(self: &Rc<Self>, code: &str) -> mlua::Result<()> {
        self.collect();
        Python::attach(|py| {
            let code = CString::new(code).map_err(mlua::Error::external)?;
            self.finish(py, py.run(&code, Some(self.globals.bind(py)), None))
        })
    }
    fn collect(&self) {
        // Drop Lua/Python values only after releasing the queue/map borrows:
        // destructors may themselves enqueue handles or invoke Python cleanup.
        let ids = self.released.take();
        let removed: Vec<_> = {
            let mut values = self.values.borrow_mut();
            ids.into_iter()
                .filter_map(|id| values.remove(&id))
                .collect()
        };
        drop(removed);
    }
    fn value(&self, id: u64) -> PyResult<Value> {
        self.values
            .borrow()
            .get(&id)
            .cloned()
            .ok_or_else(|| error("engine value expired"))
    }
    fn proxy(&self, py: Python<'_>, value: Value, member: Option<String>) -> PyResult<Py<PyAny>> {
        let inserted = self.values.borrow_mut().insert(value);
        let id = inserted.map_err(|_| error("Python engine handle range exhausted"))?;
        let proxy = if let Some(name) = member {
            Py::new(
                py,
                BoundMethod {
                    runtime: self.id,
                    id,
                    name,
                    released: self.released.clone(),
                },
            )
            .map(Py::into_any)
        } else {
            Py::new(
                py,
                EngineValue {
                    runtime: self.id,
                    id,
                    released: self.released.clone(),
                },
            )
            .map(Py::into_any)
        };
        match proxy {
            Ok(proxy) => Ok(proxy),
            Err(e) => {
                let removed = self.values.borrow_mut().remove(&id);
                drop(removed);
                Err(e)
            }
        }
    }
    fn to_python(&self, py: Python<'_>, value: Value) -> PyResult<Py<PyAny>> {
        match value {
            Value::Nil => Ok(py.None()),
            Value::Boolean(v) => v.into_py_any(py),
            Value::Integer(v) => v.into_py_any(py),
            Value::Number(v) => v.into_py_any(py),
            Value::String(v) => match v.to_str() {
                Ok(v) => v.as_ref().into_py_any(py),
                Err(_) => Ok(PyBytes::new(py, &v.as_bytes()).into_any().unbind()),
            },
            value => self.proxy(py, value, None),
        }
    }
    fn call_python<'py>(
        &self,
        py: Python<'py>,
        callback: &Bound<'py, PyAny>,
        mut args: MultiValue,
    ) -> PyResult<Bound<'py, PyAny>> {
        // Rust tuples let PyO3 use CPython vectorcall with stack arguments.
        // Lifecycle calls normally have three arguments; avoid constructing
        // both a Vec and a Python tuple for every entity/component update.
        macro_rules! call {
            ($($arg:ident),+) => {{
                $(let $arg = self.to_python(py, args.pop_front().unwrap())?;)+
                callback.call1(($($arg,)+))
            }};
        }
        match args.len() {
            0 => callback.call0(),
            1 => call!(a),
            2 => call!(a, b),
            3 => call!(a, b, c),
            4 => call!(a, b, c, d),
            5 => call!(a, b, c, d, e),
            6 => call!(a, b, c, d, e, f),
            7 => call!(a, b, c, d, e, f, g),
            8 => call!(a, b, c, d, e, f, g, h),
            _ => {
                let args = args
                    .into_iter()
                    .map(|arg| self.to_python(py, arg))
                    .collect::<PyResult<Vec<_>>>()?;
                callback.call1(PyTuple::new(py, args)?)
            }
        }
    }
    fn from_python(self: &Rc<Self>, value: &Bound<'_, PyAny>) -> PyResult<Value> {
        self.convert(value, &mut HashSet::new())
    }
    fn convert(
        self: &Rc<Self>,
        value: &Bound<'_, PyAny>,
        seen: &mut HashSet<usize>,
    ) -> PyResult<Value> {
        if value.is_none() {
            return Ok(Value::Nil);
        }
        if value.is_instance_of::<EngineValue>() {
            let proxy = value.extract::<PyRef<EngineValue>>()?;
            if proxy.runtime != self.id {
                return Err(error("cannot mix engine runtimes"));
            }
            return self.value(proxy.id);
        }
        if value.is_instance_of::<BoundMethod>() {
            let proxy = value.extract::<PyRef<BoundMethod>>()?;
            if proxy.runtime != self.id {
                return Err(error("cannot mix engine runtimes"));
            }
            let object = self.value(proxy.id)?;
            let name = proxy.name.clone();
            let weak = Rc::downgrade(self);
            return self
                .lua
                .create_function(move |_, args: MultiValue| {
                    let runtime = weak
                        .upgrade()
                        .ok_or_else(|| mlua::Error::external("Python runtime stopped"))?;
                    runtime
                        .invoke(object.clone(), Some(&name), args)
                        .map_err(mlua::Error::external)
                })
                .map(Value::Function)
                .map_err(error);
        }
        if value.is_instance_of::<PyBool>() {
            return Ok(Value::Boolean(value.extract()?));
        }
        if value.is_instance_of::<PyInt>() {
            return Ok(Value::Integer(value.extract()?));
        }
        if value.is_instance_of::<PyFloat>() {
            return Ok(Value::Number(value.extract()?));
        }
        if let Ok(v) = value.cast::<PyString>() {
            return Ok(Value::String(
                self.lua.create_string(v.to_str()?).map_err(error)?,
            ));
        }
        if let Ok(v) = value.cast::<PyBytes>() {
            return Ok(Value::Buffer(
                self.lua.create_buffer(v.as_bytes()).map_err(error)?,
            ));
        }
        if let Ok(value) = value.cast::<PyByteArray>() {
            return Ok(Value::Buffer(
                self.lua.create_buffer(&value.to_vec()).map_err(error)?,
            ));
        }
        if value.is_callable() {
            let callback = value.clone().unbind();
            let weak = Rc::downgrade(self);
            return self
                .lua
                .create_function(move |_, args: MultiValue| {
                    let runtime = weak
                        .upgrade()
                        .ok_or_else(|| mlua::Error::external("Python runtime stopped"))?;
                    runtime.collect();
                    Python::attach(|py| {
                        let result = (|| -> PyResult<MultiValue> {
                            let result = runtime.call_python(py, callback.bind(py), args)?;
                            if let Ok(tuple) = result.cast::<PyTuple>() {
                                tuple
                                    .iter()
                                    .map(|v| runtime.from_python(&v))
                                    .collect::<PyResult<Vec<_>>>()
                                    .map(MultiValue::from_vec)
                            } else {
                                Ok(MultiValue::from_vec(vec![runtime.from_python(&result)?]))
                            }
                        })();
                        runtime.finish(py, result)
                    })
                })
                .map(Value::Function)
                .map_err(error);
        }
        let pointer = value.as_ptr() as usize;
        if !seen.insert(pointer) {
            return Err(error("cyclic engine argument"));
        }
        let result = (|| {
            let table = self.lua.create_table().map_err(error)?;
            if let Ok(dict) = value.cast::<PyDict>() {
                for (key, value) in dict.iter() {
                    table
                        .raw_set(self.convert(&key, seen)?, self.convert(&value, seen)?)
                        .map_err(error)?;
                }
            } else if value.is_instance_of::<PyList>() || value.is_instance_of::<PyTuple>() {
                for (index, value) in value.try_iter()?.enumerate() {
                    table
                        .raw_set(index + 1, self.convert(&value?, seen)?)
                        .map_err(error)?;
                }
            } else {
                return Err(error("unsupported engine argument"));
            }
            Ok(Value::Table(table))
        })();
        seen.remove(&pointer);
        result
    }
    fn member(&self, object: &Value, name: &str) -> PyResult<(Value, bool)> {
        let namespace = matches!(object, Value::Table(t) if self.namespaces.contains(&(t.to_pointer() as usize)));
        crate::script_values::resolve_named_member(object, name, namespace, &self.methods).map_err(error)
    }
    fn invoke(
        &self,
        mut object: Value,
        member: Option<&str>,
        mut args: MultiValue,
    ) -> PyResult<MultiValue> {
        if let Some(name) = member {
            let (callable, bound) = self.member(&object, name)?;
            if bound {
                args.push_front(object);
            }
            object = callable;
        }
        crate::script_values::call_value(object, args).map_err(error)
    }
    fn python_results(&self, py: Python<'_>, values: MultiValue) -> PyResult<Py<PyAny>> {
        match values.len() {
            0 | 1 => values
                .into_iter()
                .next()
                .map_or_else(|| Ok(py.None()), |value| self.to_python(py, value)),
            _ => {
                let values = values
                    .into_iter()
                    .map(|value| self.to_python(py, value))
                    .collect::<PyResult<Vec<_>>>()?;
                Ok(PyTuple::new(py, values)?.into_any().unbind())
            }
        }
    }
}

#[pyclass(frozen)]
struct BoundMethod {
    runtime: u64,
    id: u64,
    name: String,
    released: Releases,
}
impl Drop for BoundMethod {
    fn drop(&mut self) {
        self.released.push(self.id);
    }
}
#[pymethods]
impl BoundMethod {
    #[pyo3(signature = (*args))]
    fn __call__(&self, py: Python<'_>, args: &Bound<'_, PyTuple>) -> PyResult<Py<PyAny>> {
        let runtime = context(self.runtime)?;
        let args = args
            .iter()
            .map(|value| runtime.from_python(&value))
            .collect::<PyResult<MultiValue>>()?;
        let result = runtime.invoke(runtime.value(self.id)?, Some(&self.name), args)?;
        runtime.python_results(py, result)
    }
    fn __repr__(&self) -> String {
        format!("<NeoLOVE method {} of #{}>", self.name, self.id)
    }
}

/// Native batch entry points. All argument rows are validated and converted
/// before any engine side effects, matching the worker adapter's contract.
#[pyclass(frozen)]
struct NativeApi {
    runtime: u64,
}
impl NativeApi {
    fn objects(runtime: &EmbeddedPython, objects: &Bound<'_, PyAny>) -> PyResult<Vec<Value>> {
        objects
            .try_iter()?
            .map(|value| {
                let value = value?;
                let proxy = value
                    .extract::<PyRef<EngineValue>>()
                    .map_err(|_| PyTypeError::new_err("Field batches require engine objects"))?;
                if proxy.runtime != runtime.id {
                    return Err(PyTypeError::new_err(
                        "Field batches require objects from this engine runtime",
                    ));
                }
                runtime.value(proxy.id)
            })
            .collect()
    }
    fn fields(runtime: &EmbeddedPython, fields: &Bound<'_, PyAny>) -> PyResult<Vec<Value>> {
        fields
            .try_iter()?
            .map(|name| {
                let name = name?
                    .extract::<String>()
                    .map_err(|_| PyTypeError::new_err("Field names must be strings"))?;
                Ok(Value::String(
                    runtime.lua.create_string(name).map_err(error)?,
                ))
            })
            .collect()
    }
    fn rows(runtime: &Rc<EmbeddedPython>, rows: &Bound<'_, PyAny>) -> PyResult<Vec<MultiValue>> {
        rows.try_iter()?
            .map(|row| {
                let row = row?;
                if !row.is_instance_of::<PyList>() && !row.is_instance_of::<PyTuple>() {
                    return Err(PyTypeError::new_err(
                        "Each bulk argument row must be a list or tuple",
                    ));
                }
                row.try_iter()?
                    .map(|value| runtime.from_python(&value?))
                    .collect()
            })
            .collect()
    }
    fn bulk(
        &self,
        receiver: &Bound<'_, PyAny>,
        name: Option<&str>,
        rows: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let runtime = context(self.runtime)?;
        let (owner, id, member) = if let Ok(proxy) = receiver.extract::<PyRef<EngineValue>>() {
            (proxy.runtime, proxy.id, None)
        } else if let Ok(proxy) = receiver.extract::<PyRef<BoundMethod>>() {
            if name.is_some() {
                return Err(PyTypeError::new_err(
                    "invoke_many requires an engine receiver",
                ));
            }
            (proxy.runtime, proxy.id, Some(proxy.name.clone()))
        } else {
            return Err(PyTypeError::new_err(
                "call_many requires an engine function",
            ));
        };
        if owner != self.runtime {
            return Err(error("cannot mix engine runtimes"));
        }
        let object = runtime.value(id)?;
        let name = name.or(member.as_deref());
        let rows = Self::rows(&runtime, rows)?;
        for (index, args) in rows.into_iter().enumerate() {
            runtime
                .invoke(object.clone(), name, args)
                .map_err(|e| error(format!("bulk call at index {index} failed: {e}")))?;
        }
        Ok(())
    }
}
#[pymethods]
impl NativeApi {
    fn global_names(&self) -> PyResult<Vec<String>> {
        let runtime = context(self.runtime)?;
        Ok(runtime
            .lua
            .globals()
            .pairs::<Value, Value>()
            .filter_map(|p| match p.ok()? {
                (Value::String(name), _) => name.to_str().ok().map(|name| name.to_string()),
                _ => None,
            })
            .filter(|name| !name.starts_with('_'))
            .collect())
    }
    fn global_value(&self, py: Python<'_>, name: &str) -> PyResult<(Py<PyAny>, bool)> {
        let runtime = context(self.runtime)?;
        let value: Value = runtime.lua.globals().get(name).map_err(error)?;
        let namespace = matches!(&value, Value::Table(table) if runtime.namespaces.contains(&(table.to_pointer() as usize)));
        Ok((runtime.to_python(py, value)?, namespace))
    }
    fn read_fields(
        &self,
        py: Python<'_>,
        objects: &Bound<'_, PyAny>,
        fields: &Bound<'_, PyAny>,
    ) -> PyResult<Py<PyAny>> {
        let runtime = context(self.runtime)?;
        let objects = Self::objects(&runtime, objects)?;
        let fields = Self::fields(&runtime, fields)?;
        let rows = PyList::empty(py);
        for (row_index, object) in objects.iter().enumerate() {
            let row = PyList::empty(py);
            for (field_index, key) in fields.iter().enumerate() {
                let value = crate::script_values::read_field(object, key)
                    .map_err(|e| error(format!("field read at object index {row_index}, field index {field_index} failed: {e}")))?;
                row.append(runtime.to_python(py, value)?)?;
            }
            rows.append(row)?;
        }
        Ok(rows.into_any().unbind())
    }
    fn write_fields(
        &self,
        objects: &Bound<'_, PyAny>,
        fields: &Bound<'_, PyAny>,
        rows: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let runtime = context(self.runtime)?;
        let objects = Self::objects(&runtime, objects)?;
        let fields = Self::fields(&runtime, fields)?;
        let rows = Self::rows(&runtime, rows)?;
        if rows.len() != objects.len() || rows.iter().any(|row| row.len() != fields.len()) {
            return Err(PyValueError::new_err(
                "Field write dimensions must match objects and field names",
            ));
        }
        for (row_index, (object, row)) in objects.iter().zip(rows).enumerate() {
            for (field_index, (key, value)) in fields.iter().zip(row).enumerate() {
                crate::script_values::write_field(object, key, value)
                    .map_err(|e| error(format!("field write at object index {row_index}, field index {field_index} failed: {e}")))?;
            }
        }
        Ok(())
    }
    fn call_many(&self, function: &Bound<'_, PyAny>, rows: &Bound<'_, PyAny>) -> PyResult<()> {
        self.bulk(function, None, rows)
    }
    fn invoke_many(
        &self,
        receiver: &Bound<'_, PyAny>,
        name: &str,
        rows: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        self.bulk(receiver, Some(name), rows)
    }
}

#[pyclass(frozen)]
struct EngineValue {
    runtime: u64,
    id: u64,
    released: Releases,
}
impl Drop for EngineValue {
    fn drop(&mut self) {
        self.released.push(self.id);
    }
}
impl EngineValue {
    fn calculate(&self, py: Python<'_>, name: &str, other: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        let runtime = context(self.runtime)?;
        let object = runtime.value(self.id)?;
        if !matches!(object, Value::Table(_)) || !matches!(runtime.member(&object, name)?.0, Value::Function(_)) {
            return Ok(py.NotImplemented());
        }
        let arguments = MultiValue::from_iter([runtime.from_python(other)?]);
        let values = runtime.invoke(object, Some(name), arguments)?;
        runtime.python_results(py, values)
    }
}
#[pymethods]
impl EngineValue {
    fn __bool__(&self) -> bool {
        true
    }
    fn __repr__(&self) -> String {
        format!("<NeoLOVE engine value #{}>", self.id)
    }
    fn __eq__(&self, other: &Bound<'_, PyAny>) -> PyResult<bool> {
        let runtime = context(self.runtime)?;
        runtime
            .value(self.id)?
            .equals(&runtime.from_python(other)?)
            .map_err(error)
    }
    fn __len__(&self) -> PyResult<usize> {
        let runtime = context(self.runtime)?;
        match runtime.value(self.id)? {
            Value::Table(table) => usize::try_from(table.len().map_err(error)?).map_err(error),
            Value::Buffer(buffer) => Ok(buffer.len()),
            _ => Err(PyTypeError::new_err("object has no length")),
        }
    }
    fn __bytes__(&self, py: Python<'_>) -> PyResult<Py<PyBytes>> {
        let runtime = context(self.runtime)?;
        match runtime.value(self.id)? {
            Value::Buffer(buffer) => Ok(PyBytes::new(py, &buffer.to_vec()).unbind()),
            _ => Err(PyTypeError::new_err("object is not a buffer")),
        }
    }
    fn __iter__(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let runtime = context(self.runtime)?;
        let Value::Table(table) = runtime.value(self.id)? else {
            return Err(PyTypeError::new_err("object is not a table"));
        };
        let values = table
            .sequence_values::<Value>()
            .map(|value| runtime.to_python(py, value.map_err(error)?))
            .collect::<PyResult<Vec<_>>>()?;
        Ok(PyList::new(py, values)?.call_method0("__iter__")?.unbind())
    }
    fn __dir__(&self) -> PyResult<Vec<String>> {
        let runtime = context(self.runtime)?;
        let Value::Table(table) = runtime.value(self.id)? else {
            return Ok(Vec::new());
        };
        table
            .pairs::<Value, Value>()
            .filter_map(|pair| match pair {
                Ok((Value::String(name), _)) => {
                    Some(name.to_str().map(|name| name.to_string()).map_err(error))
                }
                Ok(_) => None,
                Err(e) => Some(Err(error(e))),
            })
            .collect()
    }
    fn __getattr__(&self, py: Python<'_>, name: &str) -> PyResult<Py<PyAny>> {
        let runtime = context(self.runtime)?;
        let object = runtime.value(self.id)?;
        let (value, bound) = runtime.member(&object, name)?;
        if bound {
            runtime.proxy(py, object, Some(name.into()))
        } else {
            runtime.to_python(py, value)
        }
    }
    // Vec3 and Pose calculate; other engine values have no such method.
    fn __add__(&self, py: Python<'_>, other: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        self.calculate(py, "add", other)
    }
    fn __sub__(&self, py: Python<'_>, other: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        self.calculate(py, "sub", other)
    }
    fn __mul__(&self, py: Python<'_>, other: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        self.calculate(py, "mul", other)
    }
    fn __rmul__(&self, py: Python<'_>, other: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        self.calculate(py, "mul", other)
    }
    fn __truediv__(&self, py: Python<'_>, other: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        self.calculate(py, "div", other)
    }
    fn __neg__(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        self.calculate(py, "mul", pyo3::types::PyFloat::new(py, -1.0).as_any())
    }
    fn __setattr__(&self, name: &str, value: &Bound<'_, PyAny>) -> PyResult<()> {
        let runtime = context(self.runtime)?;
        crate::script_values::write_named_field(
            &runtime.value(self.id)?,
            name,
            runtime.from_python(value)?,
        )
        .map_err(error)
    }
    fn __getitem__(&self, py: Python<'_>, key: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        let runtime = context(self.runtime)?;
        let value = crate::script_values::read_field(&runtime.value(self.id)?, &runtime.from_python(key)?)
            .map_err(error)?;
        runtime.to_python(py, value)
    }
    fn __setitem__(&self, key: &Bound<'_, PyAny>, value: &Bound<'_, PyAny>) -> PyResult<()> {
        let runtime = context(self.runtime)?;
        crate::script_values::write_field(
            &runtime.value(self.id)?,
            &runtime.from_python(key)?,
            runtime.from_python(value)?,
        )
        .map_err(error)
    }
    #[pyo3(signature = (*args))]
    fn __call__(&self, py: Python<'_>, args: &Bound<'_, PyTuple>) -> PyResult<Py<PyAny>> {
        let runtime = context(self.runtime)?;
        let object = runtime.value(self.id)?;
        let args = args
            .iter()
            .map(|v| runtime.from_python(&v))
            .collect::<PyResult<MultiValue>>()?;
        let result = runtime.invoke(object, None, args)?;
        runtime.python_results(py, result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn project() -> std::path::PathBuf {
        let root =
            std::env::temp_dir().join(format!("neolove_embedded_python_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        root
    }
    #[test]
    fn embedded_imports_are_scoped_and_modules_share_component_identity() -> mlua::Result<()> {
        let root = project();
        std::fs::create_dir_all(root.join("package")).unwrap();
        std::fs::write(
            root.join("package/__init__.py"),
            "from . import behaviour\n",
        )
        .unwrap();
        std::fs::write(
            root.join("package/behaviour.py"),
            r#"
from dataclasses import dataclass
from neolove import Inspector
@dataclass
class Settings:
    speed: int = 3
settings = Settings()
marker = 0
Behaviour = {'speed': settings.speed}
"#,
        )
        .unwrap();
        std::fs::write(
            root.join("main.py"),
            r#"
from neolove import *
import package.behaviour as behaviour
import importlib.util
import importlib.resources
import sys, math, sqlite3
assert callable(requirePython)
assert sys.modules['package.behaviour'] is behaviour
assert importlib.import_module('package.behaviour') is behaviour
assert requirePython('./package/behaviour.py').speed == behaviour.settings.speed
assert math.sqrt(81) == 9
with sqlite3.connect(':memory:') as database:
    assert database.execute('select 42').fetchone() == (42,)
marker = behaviour.marker
behaviour.marker = marker + 1
neo.marker = marker
"#,
        )
        .unwrap();
        let first_lua = Lua::new();
        let second_lua = Lua::new();
        let first = EmbeddedPython::start(&first_lua, &root)?;
        let second = EmbeddedPython::start(&second_lua, &root)?;
        first.run(&root.join("main.py"))?;
        first.run(&root.join("main.py"))?;
        second.run(&root.join("main.py"))?;
        assert_eq!(first_lua.globals().get::<i64>("marker")?, 1);
        assert_eq!(second_lua.globals().get::<i64>("marker")?, 0);
        // Module exceptions are removed from both caches and can be retried.
        std::fs::write(
            root.join("broken.py"),
            "raise RuntimeError('module-load failure')",
        )
        .unwrap();
        let failure = first.exec("import broken").unwrap_err().to_string();
        assert!(
            failure.contains("broken.py") && failure.contains("module-load failure"),
            "{failure}"
        );
        std::fs::write(root.join("broken.py"), "value = 42\n").unwrap();
        first.exec("import broken\nassert broken.value == 42")?;
        let prefix = format!("_neolove_project_{}", first.id);
        drop(first);
        Python::attach(|py| -> PyResult<()> {
            let sys = py.import("sys")?;
            let modules = sys.getattr("modules")?.cast_into::<PyDict>()?;
            for (name, _) in modules.iter() {
                let name: String = name.extract()?;
                assert!(
                    !name.starts_with(&prefix),
                    "module was not unloaded: {name}"
                );
            }
            Ok(())
        })
        .map_err(mlua::Error::external)?;
        second.exec("import package.behaviour\nassert package.behaviour.marker == 1")?;
        drop(second);
        std::fs::remove_dir_all(root).unwrap();
        Ok(())
    }

    #[test]
    fn embedded_callback_arities_preserve_roots_multi_returns_and_exceptions() -> mlua::Result<()> {
        let lua = Lua::new();
        lua.load("function install(callback) held = callback end")
            .exec()?;
        let runtime = EmbeddedPython::new(&lua).map_err(mlua::Error::external)?;
        runtime.exec(
            r#"
import gc
def callback(*args):
    gc.collect()
    return args
neo.install(callback)
"#,
        )?;
        let callback: mlua::Function = lua.globals().get("held")?;
        let object = Value::Table(lua.create_table()?);
        let text = Value::String(lua.create_string("é\0callback")?);
        for length in 0..=12 {
            let values: Vec<_> = (0..length)
                .map(|index| match index % 5 {
                    0 => object.clone(),
                    1 => Value::Integer(index as i64),
                    2 => text.clone(),
                    3 => Value::Boolean(true),
                    _ => Value::Nil,
                })
                .collect();
            let returned = callback.call::<MultiValue>(MultiValue::from_vec(values.clone()))?;
            assert_eq!(returned.into_vec(), values, "callback arity {length}");
        }
        runtime.exec(
            r#"
def fail(*args):
    raise ValueError('callback arity failure')
neo.install(fail)
"#,
        )?;
        let fail: mlua::Function = lua.globals().get("held")?;
        for length in [0, 1, 3, 8, 9, 12] {
            let args = MultiValue::from_vec(vec![Value::Nil; length]);
            let message = fail.call::<MultiValue>(args).unwrap_err().to_string();
            assert!(
                message.contains("ValueError") && message.contains("callback arity failure"),
                "{message}"
            );
        }
        Ok(())
    }

    #[test]
    fn embedded_vectors_and_poses_calculate() -> mlua::Result<()> {
        let lua = Lua::new();
        crate::pose::install(&lua, &lua.globals())?;
        lua.load("plain = {}").exec()?;
        let runtime = EmbeddedPython::new(&lua).map_err(mlua::Error::external)?;
        runtime.exec(
            r#"
from neolove import Pose, Vec3
a = Vec3(1, 2, 3)
assert (2 * a + a / 2 - {'x': 0.5, 'y': 1, 'z': 1.5}) == a * 2 and -a == a * -1
assert a.dot(a) == 14 and Vec3(3, 4, 0).magnitude == 5
pose = Pose.new(1, 2, 3).turn(0, 90, 0)
assert pose.lookVector == Vec3(-1, 0, 0)
assert (pose * Vec3(0, 0, -5)) == Vec3(-4, 2, 3) and (pose + a).position == a * 2
try: neo.plain + 1
except TypeError: pass
else: raise AssertionError('a plain table was added')
"#,
        )?;
        Ok(())
    }

    #[test]
    fn embedded_batches_buffers_methods_and_cleanup_preserve_engine_contracts() -> mlua::Result<()>
    {
        let lua = Lua::new();
        lua.load(r#"
            object = { x = 1, flag = true, values = {10, 20}, __neolove_bound_methods = {move = true} }
            function object:move(n) self.x += n; return self.x end
            function replace() function object:move(n) self.x += n * 2; return self.x end end
            function echo(value) return value end
            function call(callback, ...) return callback(...) end
            events = {}
            function record(n) table.insert(events, n) end
            function fail(n) if n == 2 then error('bulk failure') end; record(n) end
            target = setmetatable({}, {
                __index = function(_, key) return getter(key) end,
                __newindex = function(_, key, value) setter(key, value) end
            })
        "#).exec()?;
        let runtime = EmbeddedPython::new(&lua).map_err(mlua::Error::external)?;
        runtime.exec(
            r#"
from neolove import read_fields, write_fields, call_many, invoke_many
obj = neo.object
assert obj == neo.echo(obj) and obj != None and bool(neo.echo({}))
assert len(obj.values) == 2 and list(obj.values) == [10, 20]
assert 'x' in dir(obj)
payload = bytes(range(256))
assert bytes(neo.echo(payload)) == payload
assert bytes(neo.echo(bytearray(payload))) == payload
method = obj.move
assert method != obj
try: len(method)
except TypeError: pass
else: raise AssertionError('bound method exposed its owner as a table')
assert neo.call(method, 2) == 3
neo.replace()
assert neo.call(method, 2) == 7
snapshot = read_fields([obj], ['x', 'flag', 'missing', 'x'])
assert snapshot == [[7, True, None, 7]]
snapshot[0][0] = 100
assert obj.x == 7
write_fields([obj], ['x', 'flag'], [[5, False]])
assert obj.x == 5 and obj.flag is False
call_many(method, [(1,), (2,)])
assert obj.x == 11
invoke_many(obj, 'move', [(3,)])
assert obj.x == 17
try: write_fields([obj], ['x'], [[1], [2]])
except ValueError: pass
else: raise AssertionError('dimensions accepted')
assert obj.x == 17
try: call_many(neo.fail, [(1,), (2,), (3,)])
except RuntimeError as e: assert 'index 1' in str(e) and 'bulk failure' in str(e)
else: raise AssertionError('bulk error lost')
assert list(neo.events) == [1]
def setter(key, value):
    neo.record(value)
    if value == 9: raise ValueError('nested setter failure')
neo.setter = setter
neo.getter = lambda key: neo.echo(7)
assert read_fields([neo.target], ['x']) == [[7]]
write_fields([neo.target], ['x', 'x'], [[4, 5]])
assert list(neo.events) == [1, 4, 5]
try: write_fields([neo.target], ['x', 'x'], [[9, 10]])
except RuntimeError as e: assert 'field index 0' in str(e) and 'nested setter failure' in str(e)
else: raise AssertionError('setter error lost')
assert list(neo.events) == [1, 4, 5, 9]
assert neo.call(lambda: (3, None, 5)) == (3, None, 5)
import gc
gc.collect()
"#,
        )?;
        runtime.collect();
        let handles = runtime.values.borrow().len();
        runtime.exec("for _ in range(1000): neo.echo({})\nimport gc; gc.collect()")?;
        runtime.collect();
        lua.gc_collect()?;
        assert_eq!(runtime.values.borrow().len(), handles);
        Ok(())
    }

    #[test]
    fn embedded_project_imports_can_run_on_concurrent_engine_threads() {
        let root = project();
        std::fs::write(root.join("module.py"), "value = 0\n").unwrap();
        let threads: Vec<_> = (0..4).map(|_| {
            let root = root.clone();
            std::thread::spawn(move || {
                let lua = Lua::new();
                let runtime = EmbeddedPython::start(&lua, &root).unwrap();
                runtime.exec("import module, time\nmodule.value += 1\ntime.sleep(0.01)\nassert module.value == 1\nneo.value = module.value").unwrap();
                assert_eq!(lua.globals().get::<i64>("value").unwrap(), 1);
            })
        }).collect();
        for thread in threads {
            thread.join().unwrap();
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn direct_python_calls_real_engine_values() -> mlua::Result<()> {
        let lua = Lua::new();
        let entity = crate::window::create_entity_table(&lua, "embedded", 1.0, 2.0, None)?;
        lua.globals().set("entity", entity.clone())?;
        lua.load("function nested(callback) return callback(21) end; function echo(value) return value end").exec()?;
        let runtime = EmbeddedPython::new(&lua)
            .map_err(error)
            .map_err(mlua::Error::external)?;
        runtime.exec("assert neo.nested(lambda x: x * 2) == 42\nneo.entity.x = 12\nassert neo.entity.x == 12\nassert neo.echo({'x': [True, None, 3]})['x'][3] == 3\nneo.update = lambda entity, state, dt: dt * 2\n")?;
        let update: mlua::Function = lua.globals().get("update")?;
        assert_eq!(
            update.call::<f64>((entity, lua.create_table()?, 0.25))?,
            0.5
        );
        let error = runtime
            .exec("neo.nested(lambda x: 1 / 0)")
            .unwrap_err()
            .to_string();
        assert!(error.contains("ZeroDivisionError"), "{error}");
        runtime.exec("cycle = {}; cycle['self'] = cycle\ntry: neo.echo(cycle)\nexcept RuntimeError as e: assert 'cyclic' in str(e)\nelse: raise AssertionError('cycle accepted')")?;
        drop(runtime);
        assert!(
            update
                .call::<()>((Value::Nil, Value::Nil, 0.25))
                .unwrap_err()
                .to_string()
                .contains("runtime stopped")
        );
        Ok(())
    }
    #[test]
    fn direct_python_handles_methods_threads_and_runtime_shutdown() -> mlua::Result<()> {
        let lua = Lua::new();
        lua.load("thing = {x = 5, __neolove_bound_methods = {bump = true}}; function thing:bump(n) self.x += n; return self.x end; function replace() function thing:bump(n) self.x += n * 2; return self.x end end; function echo(value) return value end").exec()?;
        let first = EmbeddedPython::new(&lua).map_err(mlua::Error::external)?;
        first.exec("method = neo.thing.bump\nassert method(2) == 7\nneo.replace()\nassert method(3) == 13\nimport threading\nerrors = []\ndef wrong_thread():\n    try: neo.thing.x\n    except RuntimeError as e: errors.append(str(e))\nt = threading.Thread(target=wrong_thread)\nt.start(); t.join()\nassert len(errors) == 1 and 'engine thread' in errors[0]")?;
        let second = EmbeddedPython::new(&Lua::new()).map_err(mlua::Error::external)?;
        Python::attach(|py| -> PyResult<()> {
            let proxy = first.to_python(py, Value::Table(lua.globals()))?;
            second.globals.bind(py).set_item("foreign", proxy)?;
            assert!(
                second
                    .from_python(&second.globals.bind(py).get_item("foreign")?.unwrap())
                    .is_err()
            );
            Ok(())
        })
        .map_err(mlua::Error::external)?;
        drop(first);
        let error = second.exec("foreign.thing").unwrap_err().to_string();
        assert!(error.contains("shutdown"), "{error}");
        second.exec("import gc\ndel foreign\ngc.collect()")?;
        Ok(())
    }

    #[test]
    #[ignore = "manual direct embedding/worker/Luau benchmark"]
    fn benchmark_direct_python_engine_calls() -> mlua::Result<()> {
        let root = project();
        let lua = Lua::new();
        lua.globals()
            .set("step", lua.create_function(|_, n: i64| Ok(n + 1))?)?;
        lua.globals().set(
            "install",
            lua.create_function(|lua, callback: mlua::Function| {
                lua.globals().set("update", callback)
            })?,
        )?;
        lua.globals().set(
            "report",
            lua.create_function(|_, (label, trial, elapsed): (String, usize, f64)| {
                println!(
                    "{label} native trial {trial}: {:.3} ms / 10000 calls",
                    elapsed * 1000.0
                );
                Ok(())
            })?,
        )?;
        let luau = lua
            .load("local step = step; local x = 0; for i = 1, 10000 do x = step(x) end; return x")
            .into_function()?;
        assert_eq!(luau.call::<i64>(())?, 10000);
        for trial in 0..5 {
            let start = std::time::Instant::now();
            assert_eq!(luau.call::<i64>(())?, 10000);
            println!(
                "Luau native trial {trial}: {:.3} ms / 10000 calls",
                start.elapsed().as_secs_f64() * 1000.0
            );
        }
        let entry = root.join("main.py");
        std::fs::write(
            &entry,
            r#"
from time import perf_counter
from neolove import step, install, report, label
for _ in range(1000): assert step(1) == 2
for trial in range(5):
    x = 0
    start = perf_counter()
    for _ in range(10000): x = step(x)
    elapsed = perf_counter() - start
    assert x == 10000
    report(label, trial, elapsed)
install(lambda entity, state, dt: dt * 2)
"#,
        )
        .unwrap();
        let entity = crate::window::create_entity_table(&lua, "callback", 0.0, 0.0, None)?;
        let state = lua.create_table()?;
        let luau_update = lua
            .load("return function(entity, state, dt) return dt * 2 end")
            .eval::<mlua::Function>()?;
        for trial in 0..6 {
            let start = std::time::Instant::now();
            for _ in 0..2000 {
                assert_eq!(
                    luau_update.call::<f64>((entity.clone(), state.clone(), 0.25))?,
                    0.5
                );
            }
            if trial > 0 {
                println!(
                    "Luau callback trial {trial}: {:.3} ms / 2000 callbacks",
                    start.elapsed().as_secs_f64() * 1000.0
                );
            }
        }
        for embedded in [false, true] {
            let label = if embedded {
                "Embedded Python"
            } else {
                "Worker Python"
            };
            lua.globals().set("label", label)?;
            let runtime = if embedded {
                crate::script_runtime::ProjectRuntime::Python(EmbeddedPython::start(&lua, &root)?)
            } else {
                crate::script_runtime::ProjectRuntime::Worker(
                    crate::script_runtime::ScriptRuntime::start(&lua, &root)?,
                )
            };
            runtime.run(&lua, &entry)?;
            let update: mlua::Function = lua.globals().get("update")?;
            for trial in 0..6 {
                let start = std::time::Instant::now();
                for _ in 0..2000 {
                    assert_eq!(
                        update.call::<f64>((entity.clone(), state.clone(), 0.25))?,
                        0.5
                    );
                }
                if trial > 0 {
                    println!(
                        "{label} callback trial {trial}: {:.3} ms / 2000 callbacks",
                        start.elapsed().as_secs_f64() * 1000.0
                    );
                }
            }
        }
        std::fs::remove_dir_all(root).unwrap();
        Ok(())
    }
}

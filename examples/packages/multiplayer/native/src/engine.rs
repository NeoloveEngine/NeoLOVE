//! The way to the engine: the library's entry points, functions that may call
//! themselves, and reading and writing many entities at once.
//!
//! `neolove::entry!` is enough for most libraries. This one opens the session
//! itself for two reasons. Game code calls the package from within a call of
//! the package all the time (`onJoin` spawns something, which runs `onSpawn`),
//! and moving hundreds of entities one field at a time would be slow.
use neolove::{Error, Native, RawValue, Result, Value};
use std::cell::{Cell, RefCell, UnsafeCell};
use std::collections::HashMap;
use std::ffi::{c_char, c_void};
use std::rc::Rc;

/// How often a function can be inside of itself.
const DEPTH: usize = 12;

/// Laid out like `neolove::RawValue`, whose parts are private.
#[repr(C, align(8))]
#[derive(Clone, Copy)]
struct Raw {
    tag: u32,
    flags: u32,
    integer: i64,
    number: f64,
    data: *const c_void,
    length: usize,
    owner: usize,
}
const NOTHING: Raw = Raw {
    tag: 0,
    flags: 0,
    integer: 0,
    number: 0.0,
    data: std::ptr::null(),
    length: 0,
    owner: 0,
};
const _: () = assert!(std::mem::size_of::<Raw>() == std::mem::size_of::<RawValue>());

impl Raw {
    fn int(integer: i64) -> Self {
        Self {
            tag: 2,
            integer,
            ..NOTHING
        }
    }
    fn number(number: f64) -> Self {
        Self {
            tag: 3,
            number,
            ..NOTHING
        }
    }
    fn text(text: &str) -> Self {
        Self {
            tag: 4,
            data: text.as_ptr().cast(),
            length: text.len(),
            ..NOTHING
        }
    }
    fn array(items: &[Raw]) -> Self {
        Self {
            tag: 6,
            data: items.as_ptr().cast(),
            length: items.len(),
            ..NOTHING
        }
    }
    /// SAFETY: only for values of the engine that weren't released yet.
    unsafe fn items(&self) -> &[Raw] {
        if self.tag != 6 || self.length == 0 || self.data.is_null() {
            return &[];
        }
        unsafe { std::slice::from_raw_parts(self.data.cast(), self.length) }
    }
    unsafe fn bytes(&self) -> &[u8] {
        if self.length == 0 || self.data.is_null() {
            return &[];
        }
        unsafe { std::slice::from_raw_parts(self.data.cast(), self.length) }
    }
}

type Copies = HashMap<u64, (Vec<u64>, usize)>;
struct Bridge {
    engine: Cell<Option<(u64, neolove::EngineFn)>>,
    dispatch: Cell<Option<neolove::DispatchFn>>,
    copies: RefCell<Copies>,
}
/// Not thread-local: those would have to be cleaned up after the library is gone.
struct Shared(UnsafeCell<Option<Bridge>>);
// SAFETY: the engine calls the library from one thread only.
unsafe impl Sync for Shared {}
static BRIDGE: Shared = Shared(UnsafeCell::new(None));

fn bridge() -> &'static Bridge {
    // SAFETY: created once on the engine's thread, and only shared afterwards.
    unsafe { &mut *BRIDGE.0.get() }.get_or_insert_with(|| Bridge {
        engine: Cell::new(None),
        dispatch: Cell::new(None),
        copies: RefCell::default(),
    })
}

#[no_mangle]
pub extern "C" fn neolove_native_abi() -> u32 {
    neolove::ABI_VERSION
}
/// # Safety
/// Called by the engine only.
#[no_mangle]
pub unsafe extern "C" fn neolove_native_open(
    context: u64,
    engine: neolove::EngineFn,
    session: *mut u64,
    dispatch: *mut neolove::DispatchFn,
) -> *const c_char {
    let bridge = bridge();
    // SAFETY: the engine's own arguments, passed on.
    let trouble = unsafe { neolove::__open(context, engine, session, dispatch, crate::register) };
    if trouble.is_null() {
        bridge.engine.set(Some((context, engine)));
        // SAFETY: a successful open has written it.
        unsafe {
            bridge.dispatch.set(Some(*dispatch));
            *dispatch = enter;
        }
    }
    trouble
}
#[no_mangle]
pub extern "C" fn neolove_native_close(_session: u64) {
    // Says goodbye to other players, without the engine.
    let _ = std::panic::catch_unwind(crate::close);
    bridge().engine.set(None);
    neolove::__close();
}

unsafe extern "C" fn enter(
    session: u64,
    operation: u32,
    id: u64,
    input: *const RawValue,
    output: *mut RawValue,
) -> i32 {
    let bridge = bridge();
    let Some(dispatch) = bridge.dispatch.get() else {
        return 1;
    };
    let mut called = id;
    let mut counted = false;
    if operation == 3 {
        if let Some((copies, depth)) = bridge.copies.borrow_mut().get_mut(&id) {
            called = copies[(*depth).min(copies.len() - 1)];
            *depth += 1;
            counted = true;
        }
    }
    // SAFETY: the engine's own arguments, with a function that does the same.
    let status = unsafe { dispatch(session, operation, called, input, output) };
    if counted {
        if let Some((_, depth)) = bridge.copies.borrow_mut().get_mut(&id) {
            *depth -= 1;
        }
    }
    status
}

fn function_id(value: &Value) -> u64 {
    // The only place where a function tells its number.
    match value {
        Value::Function(function) => digits(&format!("{function:?}")),
        _ => 0,
    }
}
fn digits(text: &str) -> u64 {
    text.bytes()
        .filter(u8::is_ascii_digit)
        .fold(0, |id, digit| id * 10 + u64::from(digit - b'0'))
}
/// The number of a table or entity. It stays the same while a `Value` of it is kept.
pub fn object_id(value: &Value) -> Option<u64> {
    let Value::Object(object) = value else {
        return None;
    };
    Some(digits(&format!("{object:?}")))
}

type Code = Rc<dyn Fn(&[Value]) -> Result<Value>>;
fn add_copies(id: u64, code: &Code) {
    let mut copies = vec![id];
    for _ in 1..DEPTH {
        let code = code.clone();
        let copy = neolove::function(move |args| code(args));
        copies.push(function_id(&copy));
        // It lives as long as the game.
        std::mem::forget(copy);
    }
    bridge().copies.borrow_mut().insert(id, (copies, 0));
}

/// Offers a function to the game.
pub fn export(native: &mut Native, name: &str, code: impl Fn(&[Value]) -> Result<Value> + 'static) {
    // The next function gets the number that this one gives back.
    let id = function_id(&neolove::function(|_| Ok(Value::Nil)));
    let code: Code = Rc::new(code);
    let first = code.clone();
    native.export(name, move |args| first(args));
    add_copies(id, &code);
}
/// A function for the engine that lives as long as the game.
pub fn callback(code: impl Fn(&[Value]) -> Result<Value> + 'static) -> Value {
    let code: Code = Rc::new(code);
    let first = code.clone();
    let value = neolove::function(move |args| first(args));
    std::mem::forget(value.clone());
    add_copies(function_id(&value), &code);
    value
}

/// A table that stays the same table each time it is given to the game.
pub fn table<const N: usize>(fields: [(&str, Value); N]) -> Result<Value> {
    neolove::global("table")?.invoke("clone", (neolove::record(fields),))
}

fn call(operation: u32, key: Raw, input: Raw, read: impl FnOnce(&Raw)) -> Result<()> {
    let (context, engine) = bridge()
        .engine
        .get()
        .ok_or_else(|| Error("the game is over".into()))?;
    let mut output = NOTHING;
    let pointer = |raw: &Raw| (raw as *const Raw).cast::<RawValue>();
    // SAFETY: the arguments live until the call returns, and the result is
    // released after it was read.
    unsafe {
        let out = (&mut output as *mut Raw).cast::<RawValue>();
        let status = engine(context, operation, 0, pointer(&key), pointer(&input), out);
        let result = if status == 0 {
            read(&output);
            Ok(())
        } else {
            Err(Error(String::from_utf8_lossy(output.bytes()).into_owned()))
        };
        if output.owner != 0 {
            let mut ignored = NOTHING;
            let ignored = (&mut ignored as *mut Raw).cast::<RawValue>();
            engine(context, 0, 0, std::ptr::null(), pointer(&output), ignored);
        }
        result
    }
}

/// A field as it is read in bulk.
pub enum Field {
    Nil,
    Bool(bool),
    Number(f64),
    Text(String),
    /// A table or something else that takes its own call.
    Other,
}

/// Reads the same fields of many entities. `each` gets the row, the column and the value.
pub fn read_fields(
    ids: &[u64],
    names: &[&str],
    mut each: impl FnMut(usize, usize, Field),
) -> Result<()> {
    if ids.is_empty() || names.is_empty() {
        return Ok(());
    }
    let names: Vec<Raw> = names.iter().map(|name| Raw::text(name)).collect();
    let ids: Vec<Raw> = ids.iter().map(|id| Raw::int(*id as i64)).collect();
    let mut leases = Vec::new();
    call(14, Raw::array(&names), Raw::array(&ids), |rows| {
        // SAFETY: a result that is still there.
        for (row, cells) in unsafe { rows.items() }.iter().enumerate() {
            for (column, cell) in unsafe { cells.items() }.iter().enumerate() {
                let value = match cell.tag {
                    0 => Field::Nil,
                    1 => Field::Bool(cell.integer != 0),
                    2 => Field::Number(cell.integer as f64),
                    3 => Field::Number(cell.number),
                    4 => Field::Text(String::from_utf8_lossy(unsafe { cell.bytes() }).into_owned()),
                    5 => {
                        leases.push(Raw::int(cell.integer));
                        Field::Other
                    }
                    _ => Field::Other,
                };
                each(row, column, value);
            }
        }
    })?;
    if !leases.is_empty() {
        call(16, NOTHING, Raw::array(&leases), |_| ())?;
    }
    Ok(())
}

/// Writes the same number fields of many entities, row after row.
pub fn write_numbers(ids: &[u64], names: &[&str], values: &[f64]) -> Result<()> {
    if ids.is_empty() || names.is_empty() {
        return Ok(());
    }
    let names: Vec<Raw> = names.iter().map(|name| Raw::text(name)).collect();
    let ids: Vec<Raw> = ids.iter().map(|id| Raw::int(*id as i64)).collect();
    let values: Vec<Raw> = values.iter().map(|value| Raw::number(*value)).collect();
    let rows: Vec<Raw> = values.chunks_exact(names.len()).map(Raw::array).collect();
    let input = [Raw::array(&ids), Raw::array(&rows)];
    call(15, Raw::array(&names), Raw::array(&input), |_| ())
}

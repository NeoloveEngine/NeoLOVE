//! Reads the fields of Luau tables straight from memory.
//!
//! A frame reads dozens of fields of every entity. Through Lua's C API each
//! costs a call that pushes the name, looks it up and copies the value back;
//! a compiled Luau function does better, but web and Android builds interpret
//! Luau. Here a read is a few instructions everywhere.
//!
//! The structures below mirror `lobject.h` of the Luau version in `Cargo.lock`.
//! [`KeySet::of`] checks them against tables Luau made before anything is read,
//! so an update of Luau that changes them is reported instead of misread.
//!
//! Reading runs no metamethods, so callers must leave tables that are not
//! [`RawTable::is_plain`] to the general API.
//!
//! Why this is sound:
//! - Luau never moves objects, and only frees those it can't reach. A
//!   [`RawTable`] starts from a table that a `Table` or the registry holds, and
//!   the others are reached from it while nothing runs that could unlink them.
//! - Adding a field may move a table's fields elsewhere. Nothing keeps a
//!   pointer to them: every read starts from the table again.
//! - Only numbers and booleans are overwritten, and only by one another, which
//!   the garbage collector doesn't need to hear about.
//! - Nothing here calls Lua, so no error can unwind through it.
//! - Compiled Luau code writes its tables before it calls anything, and
//!   reads them again after.
use mlua::{Lua, Table, Value, ffi};
use std::marker::PhantomData;
use std::rc::Rc;

/// `CommonHeader` and the fields before `next`.
#[repr(C)]
struct StringHeader {
    kind: u8,
    marked: u8,
    memory_category: u8,
    atom: i16,
    next: *const u8,
    hash: u32,
    len: u32,
    data: [u8; 0],
}

#[repr(C)]
struct TableHeader {
    kind: u8,
    marked: u8,
    memory_category: u8,
    metamethod_cache: u8,
    readonly: u8,
    safe_environment: u8,
    node_bits: u8,
    node_mask: u8,
    array_len: i32,
    last_free: i32,
    metatable: *const TableHeader,
    array: *const Slot,
    nodes: *const Node,
    gc_list: *const u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
union Payload {
    object: *const u8,
    number: f64,
    boolean: i32,
}

/// A value in a table.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Slot {
    payload: Payload,
    extra: i32,
    kind: i32,
}

#[repr(C)]
struct Node {
    value: Slot,
    key: Payload,
    key_extra: i32,
    /// The kind in the low 4 bits, then the distance to the next node.
    key_kind_next: i32,
}

// The offsets in C, for pointers of 8 and of 4 bytes.
const _: () = {
    use std::mem::offset_of;
    const POINTER: usize = size_of::<usize>();
    assert!(offset_of!(StringHeader, next) == 8);
    assert!(offset_of!(StringHeader, len) == 12 + POINTER);
    assert!(offset_of!(StringHeader, data) == 16 + POINTER);
    assert!(offset_of!(TableHeader, node_bits) == 6);
    assert!(offset_of!(TableHeader, array_len) == 8);
    assert!(offset_of!(TableHeader, metatable) == 16);
    assert!(offset_of!(TableHeader, nodes) == 16 + 2 * POINTER);
    assert!(size_of::<Slot>() == 16 && offset_of!(Slot, kind) == 12);
    assert!(size_of::<Node>() == 32 && offset_of!(Node, key_kind_next) == 28);
};

/// The name of a field.
pub(crate) struct Key {
    address: *const StringHeader,
    hash: u32,
    /// Keeps the string, and so its address, alive.
    pub name: mlua::String,
}

impl Key {
    pub(crate) fn new(lua: &Lua, name: &str) -> mlua::Result<Self> {
        let name = lua.create_string(name)?;
        let address = name.to_pointer().cast::<StringHeader>();
        Ok(Self {
            address,
            // SAFETY: Luau strings start with this header.
            hash: unsafe { (*address).hash },
            name,
        })
    }
}

/// A Luau table. `'a` is how long the table is known to be alive and unchanged:
/// no Lua code or API that writes may run while one is held.
#[derive(Clone, Copy)]
pub(crate) struct RawTable<'a>(*const TableHeader, PhantomData<&'a Table>);

/// The value of a field.
#[derive(Clone, Copy)]
pub(crate) struct RawValue<'a>(Slot, PhantomData<&'a Table>);

const NIL: Slot = Slot {
    payload: Payload { number: 0.0 },
    extra: 0,
    kind: ffi::LUA_TNIL,
};

impl<'a> RawTable<'a> {
    pub(crate) fn new(table: &'a Table) -> Self {
        Self(table.to_pointer().cast(), PhantomData)
    }

    /// SAFETY: `address` must come from [`Self::address`] or
    /// `Table::to_pointer`, and the table must be alive for `'a`.
    pub(crate) unsafe fn from_address(address: usize) -> Self {
        Self(address as *const TableHeader, PhantomData)
    }

    /// The same as `Table::to_pointer`.
    pub(crate) fn address(self) -> usize {
        self.0 as usize
    }

    #[inline]
    fn header(self) -> &'a TableHeader {
        // SAFETY: the table is alive, and only read until it may change.
        unsafe { &*self.0 }
    }

    /// Whether it has no metatable, so that raw reads are the same as others.
    #[inline]
    pub(crate) fn is_plain(self) -> bool {
        self.header().metatable.is_null()
    }

    pub(crate) fn is_readonly(self) -> bool {
        self.header().readonly != 0
    }

    /// Ask the processor to load what every other method needs first.
    #[inline]
    pub(crate) fn prefetch(self) {
        prefetch(self.0);
    }

    /// After [`Self::prefetch`], ask for the fields and values.
    pub(crate) fn prefetch_contents(self) {
        const LINE: usize = 64;
        let header = self.header();
        prefetch(header.array);
        // More than the tables of the engine need would only push out others.
        let bytes = (size_of::<Node>() << header.node_bits).min(LINE * 64);
        for at in (0..bytes).step_by(LINE) {
            prefetch(header.nodes.wrapping_byte_add(at));
        }
    }

    /// After [`Self::prefetch`], ask for one field.
    pub(crate) fn prefetch_field(self, key: &Key) {
        prefetch(self.main_node(key));
    }

    /// Where a key is unless others were there first.
    #[inline]
    fn main_node(self, key: &Key) -> *const Node {
        let header = self.header();
        let mask = (1u32 << header.node_bits) - 1;
        // SAFETY: there are `mask + 1` nodes.
        unsafe { header.nodes.add((key.hash & mask) as usize) }
    }

    #[inline]
    fn slot(self, key: &Key) -> Option<*const Slot> {
        let mut node = self.main_node(key);
        // SAFETY: `luaH_getstr` walks the nodes in the same way.
        unsafe {
            loop {
                let kind_next = (*node).key_kind_next;
                if kind_next & 15 == ffi::LUA_TSTRING
                    && (*node).key.object == key.address.cast::<u8>()
                {
                    return Some(&raw const (*node).value);
                }
                let next = kind_next >> 4;
                if next == 0 {
                    return None;
                }
                node = node.offset(next as isize);
            }
        }
    }

    #[inline]
    pub(crate) fn get(self, key: &Key) -> RawValue<'a> {
        // SAFETY: slots of a live table are readable.
        let slot = self.slot(key).map_or(NIL, |slot| unsafe { *slot });
        RawValue(slot, PhantomData)
    }

    /// The first of two spellings that is set.
    #[inline]
    pub(crate) fn get_either(self, first: &Key, second: &Key) -> RawValue<'a> {
        let value = self.get(first);
        if value.is_nil() {
            self.get(second)
        } else {
            value
        }
    }

    /// The values of a list up to the first `nil`. `None` if some of the
    /// table's keys are not positions in it.
    #[inline]
    pub(crate) fn list(self) -> Option<impl Iterator<Item = RawValue<'a>> + Clone> {
        let header = self.header();
        // SAFETY: a table has at least one node, and `array_len` slots.
        let array = unsafe {
            if header.node_bits != 0 || (*header.nodes).key_kind_next & 15 != ffi::LUA_TNIL {
                return None;
            }
            if header.array_len == 0 {
                &[]
            } else {
                std::slice::from_raw_parts(header.array, header.array_len as usize)
            }
        };
        Some(
            array
                .iter()
                .take_while(|slot| slot.kind != ffi::LUA_TNIL)
                .map(|slot| RawValue(*slot, PhantomData)),
        )
    }

    /// Every key and value, in the order of Lua's `next`.
    fn entries(self) -> impl Iterator<Item = (Slot, Slot)> + 'a {
        let header = self.header();
        let nodes = 1usize << header.node_bits;
        // SAFETY: a table has `array_len` slots and `nodes` nodes.
        let array = (0..header.array_len as usize).map(move |index| unsafe {
            let position = Payload {
                number: (index + 1) as f64,
            };
            let key = Slot {
                payload: position,
                extra: 0,
                kind: ffi::LUA_TNUMBER,
            };
            (key, *header.array.add(index))
        });
        let nodes = (0..nodes).map(move |index| unsafe {
            let node = &*header.nodes.add(index);
            let key = Slot {
                payload: node.key,
                extra: node.key_extra,
                kind: node.key_kind_next & 15,
            };
            (key, node.value)
        });
        array
            .chain(nodes)
            .filter(|(_, value)| value.kind != ffi::LUA_TNIL)
    }

    pub(crate) fn is_empty(self) -> bool {
        self.entries().next().is_none()
    }

    /// The keys that are numbers, in the order of Lua's `next`.
    pub(crate) fn number_keys(self) -> impl Iterator<Item = f64> + 'a {
        self.entries()
            .filter_map(|(key, _)| RawValue(key, PhantomData).number())
    }

    /// Replace the number or boolean in a field. False, having done nothing, if
    /// the field holds something else or the table can't be written to.
    #[inline]
    pub(crate) fn replace(self, key: &Key, value: impl Into<Simple>) -> bool {
        let Some(slot) = self.slot(key).map(<*const Slot>::cast_mut) else {
            return false;
        };
        // SAFETY: the slot belongs to Luau's heap, which is only accessed
        // through raw pointers here. Neither the old nor the new value is an
        // object, so the garbage collector need not know.
        unsafe {
            if self.is_readonly() || !matches!((*slot).kind, ffi::LUA_TNUMBER | ffi::LUA_TBOOLEAN) {
                return false;
            }
            match value.into() {
                Simple::Number(number) => {
                    (*slot).payload.number = number;
                    (*slot).kind = ffi::LUA_TNUMBER;
                }
                Simple::Boolean(boolean) => {
                    (*slot).payload.boolean = i32::from(boolean);
                    (*slot).kind = ffi::LUA_TBOOLEAN;
                }
            }
        }
        true
    }
}

/// A value that is not an object.
#[derive(Clone, Copy)]
pub(crate) enum Simple {
    Number(f64),
    Boolean(bool),
}

impl From<f32> for Simple {
    fn from(value: f32) -> Self {
        Self::Number(f64::from(value))
    }
}

impl From<f64> for Simple {
    fn from(value: f64) -> Self {
        Self::Number(value)
    }
}

impl From<bool> for Simple {
    fn from(value: bool) -> Self {
        Self::Boolean(value)
    }
}

impl<'a> RawValue<'a> {
    #[inline]
    pub(crate) fn is_nil(self) -> bool {
        self.0.kind == ffi::LUA_TNIL
    }

    pub(crate) fn is_boolean(self) -> bool {
        self.0.kind == ffi::LUA_TBOOLEAN
    }

    pub(crate) fn is_userdata(self) -> bool {
        self.0.kind == ffi::LUA_TUSERDATA
    }

    /// Anything but `nil` and `false`, like a condition in Lua and like
    /// `Table::get::<bool>`.
    #[inline]
    pub(crate) fn truthy(self) -> bool {
        // SAFETY: the kind tells which member is set.
        match self.0.kind {
            ffi::LUA_TNIL => false,
            ffi::LUA_TBOOLEAN => unsafe { self.0.payload.boolean != 0 },
            _ => true,
        }
    }

    pub(crate) fn is_false(self) -> bool {
        self.0.kind == ffi::LUA_TBOOLEAN && !self.truthy()
    }

    #[inline]
    pub(crate) fn number(self) -> Option<f64> {
        // SAFETY: the kind tells which member is set.
        (self.0.kind == ffi::LUA_TNUMBER).then(|| unsafe { self.0.payload.number })
    }

    #[inline]
    pub(crate) fn table(self) -> Option<RawTable<'a>> {
        (self.0.kind == ffi::LUA_TTABLE).then(|| RawTable(self.object().cast(), PhantomData))
    }

    /// The object's address, which is null for numbers and the like. For tables
    /// and functions it is the same as `to_pointer`.
    #[inline]
    fn object(self) -> *const u8 {
        if self.0.kind >= ffi::LUA_TSTRING {
            // SAFETY: values of these kinds are objects.
            unsafe { self.0.payload.object }
        } else {
            std::ptr::null()
        }
    }

    /// Identifies an object as long as it is alive.
    pub(crate) fn identity(self) -> usize {
        self.object() as usize
    }

    #[inline]
    pub(crate) fn text(self) -> Option<&'a [u8]> {
        (self.0.kind == ffi::LUA_TSTRING).then(|| {
            let header = self.object().cast::<StringHeader>();
            // SAFETY: a live string has `len` bytes after its header, and
            // strings never change.
            unsafe {
                std::slice::from_raw_parts(
                    (&raw const (*header).data).cast(),
                    (*header).len as usize,
                )
            }
        })
    }
}

#[inline]
fn prefetch<T>(address: *const T) {
    // SAFETY: a hint, which is valid for any address.
    #[cfg(target_arch = "x86_64")]
    unsafe {
        use std::arch::x86_64::{_MM_HINT_T0, _mm_prefetch};
        _mm_prefetch::<_MM_HINT_T0>(address.cast());
    }
    #[cfg(not(target_arch = "x86_64"))]
    let _ = address;
}

/// The names of the fields a module reads. Made with [`keys!`].
pub(crate) trait KeySet: Sized + 'static {
    fn new(lua: &Lua) -> mlua::Result<Self>;

    /// The keys for this Lua instance, made once.
    fn of(lua: &Lua) -> mlua::Result<Rc<Self>> {
        if let Some(keys) = lua.app_data_ref::<Rc<Self>>() {
            return Ok(Rc::clone(&keys));
        }
        check_layout(lua)?;
        let keys = Rc::new(Self::new(lua)?);
        lua.set_app_data(Rc::clone(&keys));
        Ok(keys)
    }
}

/// Defines a [`KeySet`] with a [`Key`] for each name.
macro_rules! keys {
    ($(#[$meta:meta])* $name:ident { $($field:ident,)* }) => {
        $(#[$meta])*
        #[allow(non_snake_case)]
        pub(crate) struct $name {
            $(pub $field: crate::raw_table::Key,)*
        }

        impl crate::raw_table::KeySet for $name {
            fn new(lua: &mlua::Lua) -> mlua::Result<Self> {
                Ok(Self {
                    $($field: crate::raw_table::Key::new(lua, stringify!($field))?,)*
                })
            }
        }
    };
}
pub(crate) use keys;

/// An error if Luau stores tables in another way than this module expects.
fn check_layout(lua: &Lua) -> mlua::Result<()> {
    let supported = (|| -> mlua::Result<bool> {
        let text = lua.create_string("neolove layout")?;
        // SAFETY: at least as long as the header, whatever its layout.
        let header = unsafe { &*text.to_pointer().cast::<StringHeader>() };
        if usize::from(header.kind) != ffi::LUA_TSTRING as usize
            || header.len as usize != text.as_bytes().len()
        {
            return Ok(false);
        }
        let table = lua.create_table()?;
        let raw = |table: &Table| RawTable(table.to_pointer().cast(), PhantomData);
        let empty = raw(&table).header();
        if usize::from(empty.kind) != ffi::LUA_TTABLE as usize
            || (empty.node_bits, empty.array_len, empty.readonly) != (0, 0, 0)
            || !empty.metatable.is_null()
        {
            return Ok(false);
        }
        // Enough keys to need every part of a node.
        let names: Vec<String> = (0..20).map(|index| format!("neolove{index}")).collect();
        for (index, name) in names.iter().enumerate() {
            match index % 3 {
                0 => table.raw_set(name.as_str(), index as f64 + 0.5)?,
                1 => table.raw_set(name.as_str(), true)?,
                _ => table.raw_set(name.as_str(), &text)?,
            }
        }
        if raw(&table).header().node_bits != 5 {
            return Ok(false);
        }
        for (index, name) in names.iter().enumerate() {
            let value = raw(&table).get(&Key::new(lua, name)?);
            let same = match index % 3 {
                0 => value.number() == Some(index as f64 + 0.5),
                1 => value.0.kind == ffi::LUA_TBOOLEAN && value.truthy(),
                _ => value.text() == Some(&*text.as_bytes()),
            };
            if !same {
                return Ok(false);
            }
        }
        let list = lua.create_sequence_from([Value::Number(3.5), Value::Table(table.clone())])?;
        list.set_metatable(Some(table.clone()))?;
        list.set_readonly(true);
        let found: Vec<_> = raw(&list).list().into_iter().flatten().collect();
        Ok(raw(&list).header().readonly == 1
            && !raw(&list).is_plain()
            && found.len() == 2
            && found[0].number() == Some(3.5)
            && found[1].table().map(RawTable::address) == Some(table.to_pointer() as usize))
    })()?;
    if supported {
        Ok(())
    } else {
        Err::<_, mlua::Error>(mlua::Error::external(
            "this version of Luau stores tables in a way the engine can't read; update raw_table.rs",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_match_lua_while_a_table_grows_and_shrinks() {
        let lua = Lua::new();
        check_layout(&lua).expect("a known layout");
        let table = lua.create_table().expect("table");
        let names: Vec<String> = (0..60).map(|index| format!("field{index}")).collect();
        let keys: Vec<Key> = names
            .iter()
            .map(|name| Key::new(&lua, name).expect("key"))
            .collect();
        let mut rng = crate::rng::Rng::from_seed(7);
        for round in 0..4_000 {
            let name = names[rng.next_u64() as usize % names.len()].as_str();
            let value = match rng.next_u64() % 7 {
                0..=2 => Value::Nil,
                3 => Value::Number(round as f64 * 0.25),
                4 => Value::Boolean(round % 2 == 0),
                5 => Value::String(lua.create_string(format!("text {round}")).expect("text")),
                _ => Value::Table(lua.create_table().expect("table")),
            };
            table.raw_set(name, value).expect("set");
            // Keys that are not strings share the nodes.
            table
                .raw_set(round as f64 + 0.5, round % 3 == 0)
                .expect("set");
            table.raw_set(round as f64 - 9.5, Value::Nil).expect("set");
            if round % 500 == 0 {
                lua.gc_collect().expect("collect");
            }
            let numbers: Vec<f64> = RawTable::new(&table).number_keys().collect();
            let expected: Vec<f64> = table
                .pairs::<Value, Value>()
                .filter_map(|pair| pair.expect("pair").0.as_f64())
                .collect();
            assert_eq!(numbers, expected);
            for (name, key) in names.iter().zip(&keys) {
                let found = RawTable::new(&table).get(key);
                match table.raw_get::<Value>(name.as_str()).expect("get") {
                    Value::Nil => assert!(found.is_nil() && !found.truthy()),
                    Value::Boolean(value) => {
                        assert_eq!((found.truthy(), found.is_false()), (value, !value));
                    }
                    Value::String(value) => assert_eq!(found.text(), Some(&*value.as_bytes())),
                    Value::Table(value) => {
                        assert_eq!(found.identity(), value.to_pointer() as usize);
                    }
                    Value::Integer(value) => assert_eq!(found.number(), Some(value as f64)),
                    Value::Number(value) => assert_eq!(found.number(), Some(value)),
                    other => panic!("unexpected {other:?}"),
                }
            }
        }
    }

    #[test]
    fn a_table_kept_by_the_registry_survives_collections_and_growth() {
        let lua = Lua::new();
        let entity = lua
            .load("return { x = 1, components = { { size = 2 } } }")
            .eval::<Table>()
            .and_then(|table| crate::hierarchy::Entity::new(&lua, 1, &table))
            .expect("entity");
        let keys = ["x", "components", "size"].map(|name| Key::new(&lua, name).expect("key"));
        let [x, components, size] = &keys;
        let change: mlua::Function = lua
            .load(
                r#"
                local entity, round = ...
                -- Garbage of the same size as what is read, to reuse freed memory.
                for i = 1, 20 do local _ = { x = -1, components = { { size = -1 } } } end
                entity["extra" .. round % 90] = if round % 3 == 0 then nil else round
                entity.x = round
                if round % 7 == 0 then entity.components = { { size = round } } end
                entity.components[1].size = round
                table.insert(entity.components, { size = -round })
                "#,
            )
            .into_function()
            .expect("function");
        for round in 0..3_000 {
            let table: Table = lua.registry_value(&entity.luau_key).expect("table");
            change.call::<()>((table, round)).expect("change");
            // Leaves collections unfinished between reads.
            lua.gc_step().expect("step");
            let raw = entity.table();
            assert_eq!(raw.get(x).number(), Some(f64::from(round)));
            let first = raw.get(components).table().and_then(RawTable::list);
            let first = first.and_then(|mut list| list.next()).expect("component");
            let first = first.table().expect("table");
            assert_eq!(first.get(size).number(), Some(f64::from(round)));
            // Also while the collector has seen some tables and not others.
            assert!(first.replace(size, 0.5f32) && raw.replace(x, true));
            assert!(raw.get(x).truthy());
        }
    }

    #[test]
    fn compiled_code_and_the_engine_see_each_others_writes() {
        for compiled in [false, true] {
            let lua = Lua::new();
            #[cfg(not(target_arch = "wasm32"))]
            lua.enable_jit(compiled);
            let _ = compiled;
            let read = lua
                .create_function(|lua, table: Table| {
                    let [x, flag] = ["x", "flag"].map(|name| Key::new(lua, name));
                    let (x, flag) = (x?, flag?);
                    let raw = RawTable::new(&table);
                    let seen = raw.get(&x).number().unwrap_or(-1.0);
                    assert!(raw.replace(&x, seen * 2.0) && raw.replace(&flag, seen > 50.0));
                    Ok(seen)
                })
                .expect("function");
            lua.globals().set("read", read).expect("global");
            lua.load(
                r#"
                --!native
                local function run(t)
                    for i = 1, 2000 do
                        t.x = i - 1
                        t.x += 1
                        t.flag = nil == t
                        local seen = read(t)
                        assert(seen == i and t.x == i * 2 and t.flag == (i > 50))
                    end
                end
                run({ x = 0, flag = false })
                run({ flag = false, other = 1, x = 0 })
                "#,
            )
            .exec()
            .expect("the same values on both sides");
        }
    }

    #[test]
    fn tables_are_whole_after_a_script_error_and_metatables_are_noticed() {
        let lua = Lua::new();
        let x = Key::new(&lua, "x").expect("key");
        let table: Table = lua.load("t = { x = 1 } return t").eval().expect("table");
        for round in 0..200 {
            lua.load(format!(
                "for i = 1, 50 do t['a' .. i + {round}] = i end t.x = {round} error('stop')"
            ))
            .exec()
            .expect_err("an error");
            assert_eq!(
                RawTable::new(&table).get(&x).number(),
                Some(f64::from(round))
            );
        }
        for (edit, plain, value) in [
            (
                "setmetatable(t, { __index = { x = 5 } }) t.x = nil",
                false,
                None,
            ),
            ("t.x = 6", false, Some(6.0)),
            ("setmetatable(t, { __mode = 'kvs' })", false, Some(6.0)),
            ("setmetatable(t, nil)", true, Some(6.0)),
        ] {
            lua.load(edit).exec().expect(edit);
            // Tables with weak fields shrink when they are collected.
            lua.gc_collect().expect("collect");
            let raw = RawTable::new(&table);
            assert_eq!(
                (raw.is_plain(), raw.get(&x).number()),
                (plain, value),
                "{edit}"
            );
        }
    }

    #[test]
    fn lists_end_at_a_hole_and_other_tables_are_refused() {
        let lua = Lua::new();
        for (source, expected) in [
            ("{}", Some(vec![])),
            ("{ nil, nil }", Some(vec![])),
            ("{ 4, 5, 6 }", Some(vec![4.0, 5.0, 6.0])),
            ("{ 4, nil, 6 }", Some(vec![4.0])),
            ("{ 4, name = 5 }", None),
            ("{ [2.5] = 4 }", None),
        ] {
            let table: Table = lua.load(format!("return {source}")).eval().expect(source);
            let found = RawTable::new(&table)
                .list()
                .map(|list| list.filter_map(RawValue::number).collect::<Vec<_>>());
            assert_eq!(found, expected, "{source}");
        }
        // As `AddComponent` and `table.insert` build one.
        let table = lua.create_table().expect("table");
        for value in 1..40 {
            table.push(value).expect("push");
            assert!(!RawTable::new(&table).is_empty());
            let list = RawTable::new(&table).list().expect("a list");
            assert_eq!(list.count(), value);
        }
    }

    #[test]
    fn only_numbers_and_booleans_are_replaced() {
        let lua = Lua::new();
        let table: Table = lua
            .load("return { number = 1, flag = false, text = 'a', frozen = 1 }")
            .eval()
            .expect("table");
        let replace = |name: &str, value: Simple| {
            let key = Key::new(&lua, name).expect("key");
            RawTable::new(&table).replace(&key, value)
        };
        assert!(replace("number", 2.5f32.into()));
        assert!(replace("flag", true.into()));
        assert!(!replace("text", 3.0f32.into()));
        assert!(!replace("missing", 3.0f32.into()));
        table.set_readonly(true);
        assert!(!replace("frozen", 3.0f32.into()));
        lua.globals().set("t", table).expect("global");
        lua.load("assert(t.number == 2.5 and t.flag == true and t.text == 'a' and t.missing == nil and t.frozen == 1)")
            .exec()
            .expect("the table as left");
    }
}

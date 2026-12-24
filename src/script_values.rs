//! Field, method and call helpers shared by every script bridge (the worker
//! protocol, embedded Python, and the native value ABI). Kept free of
//! desktop-only dependencies so the web runtime can use the native bridge.
use mlua::{MultiValue, ObjectLike, Value};
use std::collections::HashSet;

/// The names of methods that get their object as `self` in every table. Those of
/// `Vec3` and `Pose` are short names that a script's own table may use as well,
/// so these tell about their methods themselves.
pub(crate) fn declared_methods() -> HashSet<&'static str> {
    let mut own = false;
    include_str!("project_template/neolove_engine_api.d.luau")
        .lines()
        .filter_map(|line| {
            if line.starts_with("export type ") {
                own = line.starts_with("export type Vec3Value ")
                    || line.starts_with("export type Pose ");
            }
            let (name, signature) = line.trim().split_once(':')?;
            (!own && signature.trim_start().starts_with("(self:")).then_some(name)
        })
        .collect()
}

// Named native fields can push the string directly with the table access.
// Building a separate Lua String/Value first allocates a registry reference
// and clones it again before every scalar read/write.
pub(crate) fn read_named_field(object: &Value, name: &str) -> mlua::Result<Value> {
    match object {
        Value::Table(table) => table.get(name),
        Value::UserData(data) => data.get(name),
        _ => Err(mlua::Error::external("engine object has no fields")),
    }
}
pub(crate) fn write_named_field(object: &Value, name: &str, value: Value) -> mlua::Result<()> {
    match object {
        Value::Table(table) => table.set(name, value),
        Value::UserData(data) => data.set(name, value),
        _ => Err(mlua::Error::external("engine object has no fields")),
    }
}
pub(crate) fn resolve_named_member(
    object: &Value,
    name: &str,
    namespace: bool,
    methods: &HashSet<&str>,
) -> mlua::Result<(Value, bool)> {
    let member = read_named_field(object, name)?;
    let bound = if matches!(member, Value::Function(_)) {
        match object {
            Value::UserData(_) => true,
            Value::Table(table) => {
                let named = !namespace && methods.contains(name);
                // Keep the metadata read even for a known method: a table
                // metatable may observe it or raise an error.
                let metadata: Value = table.get("__neolove_bound_methods")?;
                named
                    || matches!(metadata, Value::Table(ref methods) if methods.get::<bool>(name).unwrap_or(false))
            }
            _ => false,
        }
    } else {
        false
    };
    Ok((member, bound))
}
pub(crate) fn resolve_member(
    object: &Value,
    key: Value,
    namespace: bool,
    methods: &HashSet<&str>,
) -> mlua::Result<(Value, bool)> {
    let member = match object {
        Value::Table(t) => t.get::<Value>(key.clone())?,
        Value::UserData(t) => t.get::<Value>(key.clone())?,
        _ => return Err(mlua::Error::external("object has no fields")),
    };
    let bound = if let Value::Function(_) = &member {
        match object {
            Value::UserData(_) => true,
            Value::Table(t) => {
                let named = if let Value::String(name) = &key {
                    !namespace && methods.contains(name.to_str()?.as_ref())
                } else {
                    false
                };
                let metadata: Value = t.get("__neolove_bound_methods")?;
                named
                    || matches!(metadata, Value::Table(ref methods) if methods.get::<bool>(key.clone()).unwrap_or(false))
            }
            _ => false,
        }
    } else {
        false
    };
    Ok((member, bound))
}
pub(crate) fn call_value(
    object: Value,
    args: impl mlua::IntoLuaMulti,
) -> mlua::Result<MultiValue> {
    match object {
        Value::Function(f) => f.call(args),
        Value::Table(t) => t.call(args),
        _ => Err(mlua::Error::external("engine value is not callable")),
    }
}
pub(crate) fn read_field(object: &Value, key: &Value) -> mlua::Result<Value> {
    match object {
        Value::Table(table) => table.get(key.clone()),
        Value::UserData(data) => data.get(key.clone()),
        _ => Err(mlua::Error::external("engine object has no fields")),
    }
}
pub(crate) fn write_field(object: &Value, key: &Value, value: Value) -> mlua::Result<()> {
    match object {
        Value::Table(table) => table.set(key.clone(), value),
        Value::UserData(data) => data.set(key.clone(), value),
        _ => Err(mlua::Error::external("engine object has no fields")),
    }
}

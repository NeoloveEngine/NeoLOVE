//! Named save games. Tables become JSON files next to the game's other data;
//! browsers keep them in `localStorage`, because their files last only as long
//! as the page.
use mlua::{Lua, Table, Value};
use serde_json::{Map, Value as Json, json};
use std::ffi::c_void;
use std::path::Path;

const VERSION: u64 = 1;
/// Low enough for the JSON parser, which stops at 128 levels of its own.
const MAX_DEPTH: usize = 40;
/// Marks for values that JSON has no way to write.
const PAIRS: &str = "$pairs";
const NUMBER: &str = "$number";

fn error(message: impl Into<String>) -> mlua::Error {
    mlua::Error::external(message.into())
}

/// The place of a value in the saved data, for messages.
struct Location<'a> {
    parent: Option<&'a Location<'a>>,
    key: String,
    table: *const c_void,
}

impl Location<'_> {
    fn describe(&self) -> String {
        match self.parent {
            Some(parent) => parent.describe() + &self.key,
            None => self.key.clone(),
        }
    }
    fn depth(&self) -> usize {
        1 + self.parent.map_or(0, Location::depth)
    }
    fn contains(&self, table: *const c_void) -> bool {
        self.table == table || self.parent.is_some_and(|parent| parent.contains(table))
    }
}

fn encode_number(number: f64) -> Json {
    if number.fract() == 0.0 && number.abs() < 9e15 && !(number == 0.0 && number.is_sign_negative())
    {
        return json!(number as i64);
    }
    let json = json!(number);
    // JSON has no infinity, and the parser can be off by the last digit.
    let exact = serde_json::from_str::<f64>(&json.to_string()).is_ok_and(|read| read == number);
    if exact {
        json
    } else {
        json!({ NUMBER: number.to_string() })
    }
}

fn encode_string(text: &mlua::String, location: &Location) -> mlua::Result<String> {
    text.to_str().map(|text| text.to_owned()).map_err(|_| {
        error(format!(
            "saves.save: {} is not valid UTF-8 text",
            location.describe()
        ))
    })
}

fn encode(value: &Value, location: &Location) -> mlua::Result<Json> {
    Ok(match value {
        Value::Boolean(value) => json!(value),
        Value::Integer(value) => encode_number(*value as f64),
        Value::Number(value) => encode_number(*value),
        Value::String(text) => Json::String(encode_string(text, location)?),
        Value::Table(table) => encode_table(table, location)?,
        other => {
            return Err(error(format!(
                "saves.save: {} is a {}, which cannot be saved; use numbers, strings, booleans and tables of them",
                location.describe(),
                crate::lua_error::type_name(other)
            )));
        }
    })
}

fn encode_table(table: &Table, location: &Location) -> mlua::Result<Json> {
    if location
        .parent
        .is_some_and(|parent| parent.contains(table.to_pointer()))
    {
        return Err(error(format!(
            "saves.save: {} contains itself",
            location.describe()
        )));
    }
    if location.depth() > MAX_DEPTH {
        return Err(error(format!(
            "saves.save: {} is nested deeper than {MAX_DEPTH} tables",
            location.describe()
        )));
    }
    let mut pairs = Vec::new();
    let mut named = true;
    let length = table.raw_len();
    let mut in_sequence = 0;
    for pair in table.pairs::<Value, Value>() {
        let (key, value) = pair?;
        let (key, label) = match &key {
            Value::String(text) => {
                let text = encode_string(text, location)?;
                named &= !text.starts_with('$');
                let label = format!(".{text}");
                (Json::String(text), label)
            }
            Value::Integer(_) | Value::Number(_) | Value::Boolean(_) => {
                named = false;
                let key = encode(&key, location)?;
                if key
                    .as_u64()
                    .is_some_and(|key| (1..=length as u64).contains(&key))
                {
                    in_sequence += 1;
                }
                let label = format!("[{key}]");
                (key, label)
            }
            other => {
                return Err(error(format!(
                    "saves.save: {} has a {} as a key, which cannot be saved",
                    location.describe(),
                    crate::lua_error::type_name(other)
                )));
            }
        };
        let place = Location {
            parent: Some(location),
            key: label,
            table: match &value {
                Value::Table(table) => table.to_pointer(),
                _ => std::ptr::null(),
            },
        };
        let value = encode(&value, &place)?;
        pairs.push((key, value));
    }
    if length > 0 && in_sequence == length && pairs.len() == length {
        pairs.sort_by_key(|(key, _)| key.as_u64());
        return Ok(pairs.into_iter().map(|(_, value)| value).collect());
    }
    if named {
        let fields: Map<String, Json> = pairs
            .into_iter()
            .map(|(key, value)| match key {
                Json::String(key) => (key, value),
                other => (other.to_string(), value),
            })
            .collect();
        return Ok(Json::Object(fields));
    }
    let pairs: Vec<Json> = pairs
        .into_iter()
        .map(|(key, value)| json!([key, value]))
        .collect();
    Ok(json!({ PAIRS: pairs }))
}

fn decode(lua: &Lua, json: Json) -> mlua::Result<Value> {
    Ok(match json {
        Json::Null => Value::Nil,
        Json::Bool(value) => Value::Boolean(value),
        Json::Number(number) => Value::Number(number.as_f64().unwrap_or_default()),
        Json::String(text) => Value::String(lua.create_string(text)?),
        Json::Array(values) => {
            let table = lua.create_table_with_capacity(values.len(), 0)?;
            for (index, value) in values.into_iter().enumerate() {
                table.raw_set(index + 1, decode(lua, value)?)?;
            }
            Value::Table(table)
        }
        Json::Object(mut fields) => {
            if let Some(number) = fields.get(NUMBER) {
                let number = number.as_str().and_then(|number| number.parse().ok());
                return number
                    .map(Value::Number)
                    .ok_or_else(|| error("it has an unreadable number"));
            }
            let table = lua.create_table()?;
            if let Some(pairs) = fields.remove(PAIRS) {
                let Json::Array(pairs) = pairs else {
                    return Err(error("it has an unreadable table"));
                };
                for pair in pairs {
                    let Json::Array(pair) = pair else {
                        return Err(error("it has an unreadable table"));
                    };
                    let mut pair = pair.into_iter();
                    let (Some(key), Some(value)) = (pair.next(), pair.next()) else {
                        return Err(error("it has an unreadable table"));
                    };
                    if !(key.is_string() || key.is_number() || key.is_boolean()) {
                        return Err(error("it has an unreadable table"));
                    }
                    table.raw_set(decode(lua, key)?, decode(lua, value)?)?;
                }
            } else {
                for (key, value) in fields {
                    table.raw_set(key, decode(lua, value)?)?;
                }
            }
            Value::Table(table)
        }
    })
}

/// Names are file names on every platform, also on those that ignore case or
/// reserve some words.
fn check_name(function: &str, name: &str) -> mlua::Result<()> {
    let plain = (1..=64).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    let lower = name.to_ascii_lowercase();
    let reserved = matches!(lower.as_str(), "con" | "prn" | "aux" | "nul")
        || matches!(
            lower.as_bytes(),
            [b'c', b'o', b'm', b'0'..=b'9'] | [b'l', b'p', b't', b'0'..=b'9']
        );
    if !plain {
        return Err(error(format!(
            "saves.{function}: '{name}' is not a usable name; use up to 64 letters, digits, '-' and '_'"
        )));
    }
    if reserved {
        return Err(error(format!(
            "saves.{function}: Windows reserves the name '{name}'; choose another one"
        )));
    }
    Ok(())
}

#[cfg(not(target_os = "emscripten"))]
mod storage {
    use std::fs::{self, File};
    use std::io::{ErrorKind, Write};
    use std::path::{Path, PathBuf};

    pub(super) struct Storage {
        folder: PathBuf,
    }

    impl Storage {
        pub(super) fn new(project: &Path, data: &Path) -> Self {
            // A project that runs from its own folder must not export the
            // developer's saves, and `.neolove` is never exported.
            let folder = if project == data {
                data.join(".neolove/saves")
            } else {
                data.join("saves")
            };
            Self { folder }
        }

        fn path(&self, name: &str) -> PathBuf {
            self.folder.join(format!("{name}.json"))
        }

        /// A save is complete or absent, whenever the game or computer stops.
        pub(super) fn write(&self, name: &str, text: &str) -> Result<(), String> {
            let path = self.path(name);
            let temporary = self.folder.join(format!("{name}.tmp"));
            let write = || -> std::io::Result<()> {
                fs::create_dir_all(&self.folder)?;
                let mut file = File::create(&temporary)?;
                file.write_all(text.as_bytes())?;
                file.sync_all()?;
                drop(file);
                fs::rename(&temporary, &path)
            };
            write().map_err(|error| {
                let _ = fs::remove_file(&temporary);
                format!("could not write '{}': {error}", path.display())
            })
        }

        pub(super) fn read(&self, name: &str) -> Result<Option<String>, String> {
            let path = self.path(name);
            match fs::read_to_string(&path) {
                Ok(text) => Ok(Some(text)),
                Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
                Err(error) => Err(format!("could not read '{}': {error}", path.display())),
            }
        }

        pub(super) fn exists(&self, name: &str) -> bool {
            self.path(name).is_file()
        }

        pub(super) fn delete(&self, name: &str) -> Result<bool, String> {
            let path = self.path(name);
            match fs::remove_file(&path) {
                Ok(()) => Ok(true),
                Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
                Err(error) => Err(format!("could not delete '{}': {error}", path.display())),
            }
        }

        pub(super) fn names(&self) -> Result<Vec<String>, String> {
            let failed = |error| format!("could not list '{}': {error}", self.folder.display());
            let entries = match fs::read_dir(&self.folder) {
                Ok(entries) => entries,
                Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
                Err(error) => return Err(failed(error)),
            };
            let mut names = Vec::new();
            for entry in entries {
                let name = entry.map_err(failed)?.file_name();
                if let Some(name) = name.to_str().and_then(|name| name.strip_suffix(".json")) {
                    names.push(name.to_owned());
                }
            }
            Ok(names)
        }
    }
}

#[cfg(target_os = "emscripten")]
mod storage {
    use std::ffi::{CStr, CString, c_char};
    use std::path::Path;

    unsafe extern "C" {
        fn neolove_web_storage_set(key: *const c_char, value: *const c_char) -> i32;
        fn neolove_web_storage_remove(key: *const c_char) -> i32;
        /// The length of the text. If it needs more room, that room, negated. 0 if absent.
        fn neolove_web_storage_get(key: *const c_char, buffer: *mut c_char, capacity: i32) -> i32;
        /// The ends of all keys that start with `prefix`, one per line.
        fn neolove_web_storage_names(
            prefix: *const c_char,
            buffer: *mut c_char,
            capacity: i32,
        ) -> i32;
    }

    pub(super) struct Storage {
        prefix: String,
    }

    fn c_string(text: &str) -> Result<CString, String> {
        CString::new(text).map_err(|_| "it contains a zero byte".to_string())
    }

    fn read(copy: impl Fn(*mut c_char, i32) -> i32) -> Option<String> {
        let mut capacity = 4096;
        loop {
            let mut buffer = vec![0u8; capacity as usize];
            let length = copy(buffer.as_mut_ptr().cast(), capacity);
            if length == 0 {
                return None;
            }
            if length > 0 {
                let text = unsafe { CStr::from_ptr(buffer.as_ptr().cast()) };
                return Some(text.to_string_lossy().into_owned());
            }
            if -length <= capacity {
                return None;
            }
            capacity = -length;
        }
    }

    impl Storage {
        pub(super) fn new(project: &Path, _data: &Path) -> Self {
            // Games of one site share its storage. A name stays the same when a
            // new version moves to another address.
            let game = std::fs::read_to_string(project.join("neolove.toml"))
                .ok()
                .and_then(|settings| super::package_name(&settings))
                .unwrap_or_default();
            Self {
                prefix: format!("neolove-save:{game}:"),
            }
        }

        fn key(&self, name: &str) -> Result<CString, String> {
            c_string(&format!("{}{name}", self.prefix))
        }

        pub(super) fn write(&self, name: &str, text: &str) -> Result<(), String> {
            let (key, text) = (self.key(name)?, c_string(text)?);
            if unsafe { neolove_web_storage_set(key.as_ptr(), text.as_ptr()) } == 1 {
                Ok(())
            } else {
                Err("the browser refused to store it; its storage is full or turned off".into())
            }
        }

        pub(super) fn read(&self, name: &str) -> Result<Option<String>, String> {
            let key = self.key(name)?;
            Ok(read(|buffer, capacity| unsafe {
                neolove_web_storage_get(key.as_ptr(), buffer, capacity)
            }))
        }

        pub(super) fn exists(&self, name: &str) -> bool {
            self.read(name).is_ok_and(|text| text.is_some())
        }

        pub(super) fn delete(&self, name: &str) -> Result<bool, String> {
            let key = self.key(name)?;
            Ok(unsafe { neolove_web_storage_remove(key.as_ptr()) } == 1)
        }

        pub(super) fn names(&self) -> Result<Vec<String>, String> {
            let prefix = c_string(&self.prefix)?;
            let names = read(|buffer, capacity| unsafe {
                neolove_web_storage_names(prefix.as_ptr(), buffer, capacity)
            });
            Ok(names
                .iter()
                .flat_map(|names| names.lines())
                .map(str::to_owned)
                .collect())
        }
    }
}

#[cfg(any(test, target_os = "emscripten"))]
fn package_name(settings: &str) -> Option<String> {
    let mut in_package = false;
    for line in settings.lines().map(str::trim) {
        if line.starts_with('[') {
            in_package = line.starts_with("[package]");
        } else if in_package
            && let Some((key, value)) = line.split_once('=')
            && key.trim() == "name"
        {
            let name = value.trim().strip_prefix('"')?.split('"').next()?;
            return (!name.is_empty()).then(|| name.to_owned());
        }
    }
    None
}

fn parse(lua: &Lua, text: &str) -> mlua::Result<Value> {
    let mut save: Json =
        serde_json::from_str(text).map_err(|_| error("it is damaged or not a save"))?;
    match save.get("version").and_then(Json::as_u64) {
        Some(VERSION) => {}
        Some(_) => return Err(error("a newer version of the engine wrote it")),
        None => return Err(error("it is damaged or not a save")),
    }
    decode(lua, save["data"].take())
}

pub(crate) fn add_saves_module(lua: &Lua, project: &Path, data: &Path) -> mlua::Result<()> {
    let storage = std::rc::Rc::new(storage::Storage::new(project, data));
    let module = lua.create_table()?;

    let shared = storage.clone();
    module.set(
        "save",
        lua.create_function(move |_, (name, data): (String, Value)| {
            check_name("save", &name)?;
            if data.is_nil() {
                return Err(error(
                    "saves.save needs data to save; use saves.delete to remove a save",
                ));
            }
            let root = Location {
                parent: None,
                key: "data".into(),
                table: match &data {
                    Value::Table(table) => table.to_pointer(),
                    _ => std::ptr::null(),
                },
            };
            let data = encode(&data, &root)?;
            let text = json!({ "version": VERSION, "data": data }).to_string();
            shared
                .write(&name, &text)
                .map_err(|problem| error(format!("saves.save: {problem}")))
        })?,
    )?;

    let shared = storage.clone();
    module.set(
        "load",
        lua.create_function(move |lua, (name, default): (String, Value)| {
            check_name("load", &name)?;
            let text = shared
                .read(&name)
                .map_err(|problem| error(format!("saves.load: {problem}")))?;
            match text {
                Some(text) => parse(lua, &text).map_err(|problem| {
                    error(format!("saves.load: cannot use '{name}': {problem}"))
                }),
                None => Ok(default),
            }
        })?,
    )?;

    let shared = storage.clone();
    module.set(
        "exists",
        lua.create_function(move |_, name: String| {
            check_name("exists", &name)?;
            Ok(shared.exists(&name))
        })?,
    )?;

    let shared = storage.clone();
    module.set(
        "delete",
        lua.create_function(move |_, name: String| {
            check_name("delete", &name)?;
            shared
                .delete(&name)
                .map_err(|problem| error(format!("saves.delete: {problem}")))
        })?,
    )?;

    module.set(
        "list",
        lua.create_function(move |_, ()| {
            let mut names = storage
                .names()
                .map_err(|problem| error(format!("saves.list: {problem}")))?;
            names.retain(|name| check_name("list", name).is_ok());
            names.sort();
            Ok(names)
        })?,
    )?;
    lua.globals().set("saves", module)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    struct Folder(PathBuf);
    impl Folder {
        fn new() -> Self {
            Self(std::env::temp_dir().join(format!("neolove_saves_{}", uuid::Uuid::new_v4())))
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn runtime(folder: &Folder) -> mlua::Result<Lua> {
        let lua = Lua::new();
        add_saves_module(&lua, Path::new("project"), &folder.0)?;
        lua.load(
            r#"
            function same(a, b)
                if type(a) ~= "table" or type(b) ~= "table" then return a == b end
                for key, value in a do if not same(value, b[key]) then return false end end
                for key in b do if a[key] == nil then return false end end
                return true
            end
            function fails(expected, call, ...)
                local ok, problem = pcall(call, ...)
                assert(not ok and string.find(tostring(problem), expected, 1, true), tostring(problem))
            end
        "#,
        )
        .exec()?;
        Ok(lua)
    }

    #[test]
    fn data_comes_back_in_another_session() -> mlua::Result<()> {
        let folder = Folder::new();
        runtime(&folder)?
            .load(
                r#"
            assert(saves.load("slot1") == nil and not saves.exists("slot1") and #saves.list() == 0)
            assert(same(saves.load("slot1", {level = 1}), {level = 1}))
            saves.save("slot1", {level = 1})
            saves.save("slot1", {
                level = 3, name = "Zoë \0 \"x\"", alive = true, position = {x = 0.1 + 0.2, y = -1e300},
                items = {"key", "gem", {count = 2}}, empty = {},
                doors = {[3] = true, [70] = false}, holes = {1, nil, 3}, mixed = {5, tag = "a"},
                flags = {[true] = 1, [0.5] = 2, [-1] = 3}, ["$pairs"] = 7, money = {["$number"] = "x"},
                best = math.huge, tiny = 5e-324,
            })
            saves.save("a-number", 12.5)
        "#,
            )
            .exec()?;
        runtime(&folder)?
            .load(
                r#"
            assert(same(saves.list(), {"a-number", "slot1"}) and saves.exists("slot1"))
            local data = saves.load("slot1", {level = 1})
            assert(same(data, {
                level = 3, name = "Zoë \0 \"x\"", alive = true, position = {x = 0.1 + 0.2, y = -1e300},
                items = {"key", "gem", {count = 2}}, empty = {},
                doors = {[3] = true, [70] = false}, holes = {1, nil, 3}, mixed = {5, tag = "a"},
                flags = {[true] = 1, [0.5] = 2, [-1] = 3}, ["$pairs"] = 7, money = {["$number"] = "x"},
                best = math.huge, tiny = 5e-324,
            }))
            assert(#data.items == 3)
            assert(saves.load("a-number") == 12.5)
            -- Every fraction is exact, not only those the parser reads well.
            local random, numbers = Random and Random.new(1), {}
            math.randomseed(4)
            for index = 1, 2000 do numbers[index] = (math.random() - 0.5) * 10 ^ math.random(-30, 30) end
            saves.save("numbers", numbers)
            assert(same(saves.load("numbers"), numbers))
            assert(saves.delete("numbers") and not saves.delete("numbers"))
            assert(same(saves.list(), {"a-number", "slot1"}))
        "#,
            )
            .exec()?;
        let leftovers = fs::read_dir(folder.0.join("saves")).map_err(mlua::Error::external)?;
        assert_eq!(leftovers.count(), 2, "temporary files stay behind");
        Ok(())
    }

    #[test]
    fn what_cannot_be_saved_is_named_and_the_old_save_stays() -> mlua::Result<()> {
        let folder = Folder::new();
        runtime(&folder)?
            .load(
                r#"
            saves.save("slot", "old")
            fails("data.player.attack is a function", saves.save, "slot", {player = {attack = print}})
            fails("data.items[2] is a thread", saves.save, "slot", {items = {1, coroutine.create(print)}})
            fails("data.key is not valid UTF-8", saves.save, "slot", {key = "\255"})
            fails("data has a table as a key", saves.save, "slot", {[{}] = 1})
            fails("needs data", saves.save, "slot")
            local parent = {child = {}}
            parent.child.parent = parent
            fails("data.child.parent contains itself", saves.save, "slot", parent)
            local deep = {}
            for _ = 1, 60 do deep = {deep} end
            fails("nested deeper than 40", saves.save, "slot", deep)
            -- One table in two places is fine.
            local shared = {x = 1}
            saves.save("shared", {shared, shared})
            assert(same(saves.load("shared"), {shared, shared}))
            for _, name in {"", "../slot", "a b", "a.b", "a/b", "ä", string.rep("a", 65)} do
                fails("is not a usable name", saves.save, name, 1)
                fails("is not a usable name", saves.load, name)
                fails("is not a usable name", saves.delete, name)
                fails("is not a usable name", saves.exists, name)
            end
            fails("Windows reserves the name 'Con'", saves.save, "Con", 1)
            assert(saves.load("slot") == "old")
        "#,
            )
            .exec()
    }

    #[test]
    fn the_deepest_allowed_data_can_be_read_again() -> mlua::Result<()> {
        runtime(&Folder::new())?
            .load(
                r#"
            local deep = {}
            for _ = 1, 39 do deep = {[true] = deep} end
            saves.save("deep", deep)
            assert(same(saves.load("deep"), deep))
        "#,
            )
            .exec()
    }

    #[test]
    fn damaged_saves_are_reported_and_kept() -> mlua::Result<()> {
        let folder = Folder::new();
        let lua = runtime(&folder)?;
        lua.load(r#"saves.save("slot", 1)"#).exec()?;
        for (text, problem) in [
            ("", "it is damaged"),
            ("{\"version\":1,\"da", "it is damaged"),
            ("[1]", "it is damaged"),
            ("{\"version\":2,\"data\":1}", "a newer version"),
            (
                "{\"version\":1,\"data\":{\"$pairs\":[[1]]}}",
                "unreadable table",
            ),
            (
                "{\"version\":1,\"data\":{\"$pairs\":[[null,1]]}}",
                "unreadable table",
            ),
            (
                "{\"version\":1,\"data\":{\"$number\":\"x\"}}",
                "unreadable number",
            ),
        ] {
            fs::write(folder.0.join("saves/slot.json"), text).map_err(mlua::Error::external)?;
            lua.load("fails(..., saves.load, 'slot', 5)")
                .call::<()>(problem)?;
            assert!(folder.0.join("saves/slot.json").exists());
        }
        Ok(())
    }

    #[test]
    fn projects_keep_their_saves_out_of_exports() -> mlua::Result<()> {
        let folder = Folder::new();
        let lua = Lua::new();
        add_saves_module(&lua, &folder.0, &folder.0)?;
        lua.load(r#"saves.save("slot", 1)"#).exec()?;
        assert!(folder.0.join(".neolove/saves/slot.json").is_file());
        Ok(())
    }

    #[test]
    fn the_package_name_tells_web_games_apart() {
        let settings =
            "[window]\nname = \"no\"\n[package]\n# name\nname = \"com.example.cats\" # id\n";
        assert_eq!(package_name(settings).as_deref(), Some("com.example.cats"));
        assert_eq!(package_name("[package]\nname = \"\"\n"), None);
        assert_eq!(package_name("[project]\nkind = \"2d\"\n"), None);
    }
}

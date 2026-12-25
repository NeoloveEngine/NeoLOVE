//! The `packages` module: how a game gets at what its packages contain. The
//! functions that it shares with `plugins` are in the module above.
use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap},
    path::Path,
    rc::Rc,
};

use mlua::{Lua, Table, Value};

use super::{Family, Manifest, Plugins, stays_inside, valid_name};

/// Whether a file or folder of a package stays out of exported games: its
/// description, its picture and its examples.
pub(crate) fn left_out(root: &Path, relative: &Path) -> bool {
    let mut parts = relative
        .iter()
        .map(|part| part.to_str().unwrap_or_default());
    let (Some(folder), Some(name), Some(file), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    folder == Family::Package.folder()
        && valid_name(name)
        && (matches!(file, "README.md" | "examples")
            || Manifest::read(&root.join(folder).join(name), Family::Package)
                .is_ok_and(|manifest| manifest.icon == file))
}

impl Plugins {
    /// The project path of a file or folder in a package.
    fn path_in(&self, name: &str, file: Option<&str>) -> mlua::Result<String> {
        let package = self.plugin(name).ok_or_else(|| self.missing(name))?;
        let Some(file) = file.filter(|file| !file.is_empty()) else {
            return Ok(package.place());
        };
        let file = file.trim_end_matches('/');
        if !stays_inside(file) {
            return Err(mlua::Error::external(format!(
                "{file:?} must be a path in the package {name}, such as sounds/coin.wav"
            )));
        }
        if !package.folder.join(file).exists() {
            return Err(mlua::Error::external(format!(
                "the package {name} {} has no {file:?}",
                package.manifest.version
            )));
        }
        Ok(format!("{}/{file}", package.place()))
    }

    fn files_in(&self, name: &str, folder: Option<&str>) -> mlua::Result<BTreeSet<String>> {
        let start = self.path_in(name, folder)?;
        let mut files = BTreeSet::new();
        let mut folders = vec![start];
        while let Some(folder) = folders.pop() {
            let entries = std::fs::read_dir(self.root.join(&folder))
                .map_err(|error| mlua::Error::external(format!("{folder}: {error}")))?;
            for entry in entries.flatten() {
                let Ok(file) = entry.file_name().into_string() else {
                    continue;
                };
                if file.starts_with('.') {
                    continue;
                }
                let path = format!("{folder}/{file}");
                match entry.file_type() {
                    Ok(kind) if kind.is_dir() => folders.push(path),
                    Ok(kind) if kind.is_file() => {
                        files.insert(path);
                    }
                    _ => {}
                }
            }
        }
        Ok(files)
    }
}

pub(super) fn install(lua: &Lua, module: &Table, packages: &Rc<Plugins>) -> mlua::Result<()> {
    let of = packages.clone();
    module.set(
        "path",
        lua.create_function(move |_, (name, file): (String, Option<String>)| {
            of.path_in(&name, file.as_deref())
        })?,
    )?;
    let of = packages.clone();
    module.set(
        "files",
        lua.create_function(move |lua, (name, folder): (String, Option<String>)| {
            lua.create_sequence_from(of.files_in(&name, folder.as_deref())?)
        })?,
    )?;
    let of = packages.clone();
    // Read once: a game can spawn the same prefab many times a second.
    let templates: RefCell<HashMap<String, Table>> = RefCell::default();
    module.set(
        "spawn",
        lua.create_function(
            move |lua, (name, file, parent, fields): (String, String, Option<Table>, Option<Table>)| {
                let file = if file.ends_with(".neoprefab") {
                    file
                } else {
                    file + ".neoprefab"
                };
                let path = of.path_in(&name, Some(&file))?;
                let prefabs: Table = lua.globals().get("prefabs")?;
                let known = templates.borrow().get(&path).cloned();
                let template = match known {
                    Some(template) => template,
                    None => {
                        let template: Table =
                            prefabs.get::<mlua::Function>("load")?.call(path.as_str())?;
                        templates.borrow_mut().insert(path, template.clone());
                        template
                    }
                };
                let template = match fields {
                    // Before the components start, so that they see the fields.
                    Some(fields) => {
                        let copy = crate::prefabs::capture_entity_tree_template(lua, &template)?;
                        for pair in fields.pairs::<String, Value>() {
                            let (field, value) = pair?;
                            if matches!(field.as_str(), "id" | "parent" | "children" | "components") {
                                return Err(mlua::Error::external(format!(
                                    "packages.spawn can't set {field:?}"
                                )));
                            }
                            copy.raw_set(field, value)?;
                        }
                        copy
                    }
                    None => template,
                };
                let parent = match parent {
                    Some(parent) => parent,
                    None => lua.globals().get::<Table>("ecs")?.get("root")?,
                };
                prefabs
                    .get::<mlua::Function>("instantiate")?
                    .call::<Table>((template, parent))
            },
        )?,
    )
}

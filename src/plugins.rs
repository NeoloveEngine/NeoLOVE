//! Plugins: packages of scripts, assets, editor commands and native code that a
//! project keeps in `plugins/<name>/`.
//!
//! A plugin is described by its `plugin.json` ([`Manifest`]). Its files are part
//! of the project like any others, so components, scenes, images and shaders
//! work without being declared. Four things are declared:
//!
//! * `main`: a script that runs before the game does. What it returns is what
//!   `plugins.require(name)` gives to the rest of the game.
//! * `commands`: functions that the editor lists in its Plugins window. They change
//!   the open scene through the `editor` module (see [`commands`]).
//! * `libraries`: online libraries for the editor's asset browser (see [`libraries`]).
//! * `requires`: other plugins, installed along with this one.
//!
//! `plugins/plugins.json` ([`Record`]) says where each installed plugin came
//! from. A folder that is not in it is one that is being written.
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    rc::Rc,
};

use mlua::{Lua, Table, Value};

use crate::project_language::ProjectLanguage;

#[cfg(all(
    not(neolove_packaged),
    not(target_arch = "wasm32"),
    not(target_os = "android")
))]
pub(crate) mod commands;
#[cfg(not(any(neolove_packaged, target_arch = "wasm32", target_os = "android")))]
pub(crate) mod libraries;
#[cfg(all(
    not(neolove_packaged),
    not(target_arch = "wasm32"),
    not(target_os = "android")
))]
pub(crate) mod packages;

pub(crate) const FOLDER: &str = "plugins";
pub(crate) const MANIFEST: &str = "plugin.json";
const RECORDS: &str = "plugins.json";
/// What `main` or a command's `script` says to use the plugin's native library.
const NATIVE: &str = "native";

/// `plugin.json`.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Manifest {
    pub(crate) name: String,
    pub(crate) version: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) description: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) author: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) license: String,
    /// The GitHub repository it is published in, as `owner/name`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) repository: String,
    /// The oldest NeoLOVE it works with.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) neolove: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) main: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) commands: Vec<Command>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) libraries: Vec<Library>,
    /// Plugins this one uses: their names, and the repositories they are in.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) requires: BTreeMap<String, String>,
}

/// Something a plugin can do in the editor.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Command {
    pub(crate) title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) description: String,
    pub(crate) script: String,
    /// The function of the script to call, if not `run`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) function: String,
    /// What the editor asks for first, with the values it starts from.
    #[serde(skip_serializing_if = "serde_json::Map::is_empty")]
    pub(crate) options: serde_json::Map<String, serde_json::Value>,
}

/// What a library can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum AssetType {
    /// Has a `.neomaterial`, for 3D.
    Material,
    /// A picture that repeats.
    Texture,
    /// Characters, tiles, icons and other pictures for 2D.
    Sprite,
    Model,
    /// A `.hdr` for the sky.
    Hdri,
    Sound,
    Music,
    Font,
}

/// An online library that the editor's asset browser shows. Its script has the
/// functions `search` and `install`, and may have `details`.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Library {
    pub(crate) title: String,
    pub(crate) script: String,
    pub(crate) types: Vec<AssetType>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) website: String,
}

/// An entry of `plugins/plugins.json`.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Record {
    /// `owner/name` on GitHub, or the path it was copied from.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) source: String,
    /// SHA-256 of the package.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) sha256: String,
    /// Of the files as they were installed, to notice changes made since.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) files: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) disabled: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Plugin {
    pub(crate) manifest: Manifest,
    pub(crate) folder: PathBuf,
    /// `None` for a plugin that is written in this project.
    pub(crate) record: Option<Record>,
}

/// Whether `name` can be a plugin's: also a folder and part of a file name on
/// every system, and an address.
pub(crate) fn valid_name(name: &str) -> bool {
    name.len() <= 64
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && !name.ends_with('-')
        && !name.contains("--")
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// `1.2.3`, for comparing.
pub(crate) fn parse_version(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.split('.').map(|part| {
        part.bytes()
            .all(|byte| byte.is_ascii_digit())
            .then(|| part.parse().ok())
            .flatten()
    });
    let version = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(version)
}

/// A path that stays inside the folder it is in.
fn stays_inside(path: &str) -> bool {
    !path.contains('\\')
        && Path::new(path)
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)))
}

impl Manifest {
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let manifest: Self = serde_json::from_str(text).map_err(|error| {
            // The first plugins with materials, before there were other assets.
            if error.to_string().contains("unknown field `materials`") {
                return format!(
                    "{MANIFEST}: this plugin is for an older NeoLOVE; get its newest version, with \"libraries\""
                );
            }
            format!("{MANIFEST}: {error}")
        })?;
        manifest
            .check()
            .map_err(|error| format!("{MANIFEST}: {error}"))?;
        Ok(manifest)
    }

    pub(crate) fn read(folder: &Path) -> Result<Self, String> {
        let path = folder.join(MANIFEST);
        let text = std::fs::read_to_string(&path)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        Self::parse(&text)
    }

    fn check(&self) -> Result<(), String> {
        if !valid_name(&self.name) {
            return Err(format!(
                "name {:?} must be lowercase letters, digits and dashes, and start with a letter",
                self.name
            ));
        }
        if parse_version(&self.version).is_none() {
            return Err(format!(
                "version {:?} must be three numbers, such as 1.0.0",
                self.version
            ));
        }
        if !self.neolove.is_empty() && parse_version(&self.neolove).is_none() {
            return Err(format!(
                "neolove {:?} must be three numbers, such as 1.0.0",
                self.neolove
            ));
        }
        for script in std::iter::once(&self.main)
            .filter(|main| !main.is_empty())
            .chain(self.commands.iter().map(|command| &command.script))
            .chain(self.libraries.iter().map(|library| &library.script))
        {
            if script != NATIVE && (!stays_inside(script) || script_language(script).is_none()) {
                return Err(format!(
                    "{script:?} must be a script in the plugin's folder, or \"{NATIVE}\""
                ));
            }
        }
        if self
            .commands
            .iter()
            .any(|command| command.title.trim().is_empty())
        {
            return Err("every command needs a title".into());
        }
        for library in &self.libraries {
            if library.title.trim().is_empty() {
                return Err("every library needs a title".into());
            }
            if library.types.is_empty() {
                return Err(format!(
                    "the library {:?} needs types, such as [\"sound\", \"music\"]",
                    library.title
                ));
            }
        }
        if let Some(name) = self.requires.keys().find(|name| !valid_name(name)) {
            return Err(format!("requires {name:?}, which is not a plugin's name"));
        }
        Ok(())
    }

    pub(crate) fn title(&self) -> &str {
        if self.title.is_empty() {
            &self.name
        } else {
            &self.title
        }
    }

    /// Why this version of NeoLOVE can't use it.
    pub(crate) fn unsupported(&self) -> Option<String> {
        let needed = parse_version(&self.neolove)?;
        let current = parse_version(env!("CARGO_PKG_VERSION"))?;
        (needed > current).then(|| {
            format!(
                "{} {} needs NeoLOVE {} or newer; this is {}",
                self.name,
                self.version,
                self.neolove,
                env!("CARGO_PKG_VERSION")
            )
        })
    }
}

impl Plugin {
    pub(crate) fn enabled(&self) -> bool {
        !self.record.as_ref().is_some_and(|record| record.disabled)
    }

    /// The path that loads `script`, from the project's folder.
    pub(crate) fn script_path(&self, script: &str) -> String {
        format!(
            "{FOLDER}/{}/{}",
            self.manifest.name,
            if script == NATIVE { "native/" } else { script }
        )
    }
}

/// The language of a script, or `None` for a file that is not one.
fn script_language(path: &str) -> Option<ProjectLanguage> {
    Some(match path.rsplit_once('.')?.1 {
        "luau" | "lua" => ProjectLanguage::Luau,
        "py" => ProjectLanguage::Python,
        "cs" => ProjectLanguage::CSharp,
        "js" => ProjectLanguage::JavaScript,
        "ts" => ProjectLanguage::TypeScript,
        "rs" => ProjectLanguage::Rust,
        "c" => ProjectLanguage::C,
        "cc" | "cpp" | "cxx" => ProjectLanguage::Cpp,
        _ => return None,
    })
}

pub(crate) fn records(root: &Path) -> Result<BTreeMap<String, Record>, String> {
    let path = root.join(FOLDER).join(RECORDS);
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

/// Every plugin in the project, by name, and what is wrong with the others.
pub(crate) fn find(root: &Path) -> (Vec<Plugin>, Vec<String>) {
    let mut errors = Vec::new();
    let records = records(root).unwrap_or_else(|error| {
        errors.push(error);
        BTreeMap::new()
    });
    let mut folders: Vec<_> = std::fs::read_dir(root.join(FOLDER))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|folder| folder.join(MANIFEST).is_file())
        .collect();
    folders.sort();
    let mut plugins = Vec::new();
    for folder in folders {
        let name = folder
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        match Manifest::read(&folder) {
            Ok(manifest) if manifest.name == name => {
                let record = records.get(&name).cloned();
                plugins.push(Plugin {
                    manifest,
                    folder,
                    record,
                });
            }
            Ok(manifest) => errors.push(format!(
                "{FOLDER}/{name} holds the plugin {}: a plugin's folder must have its name",
                manifest.name
            )),
            Err(error) => errors.push(format!("{FOLDER}/{name}: {error}")),
        }
    }
    (plugins, errors)
}

/// The plugin a project path is in, and the rest of the path.
pub(crate) fn split_path(path: &str) -> Option<(&str, &str)> {
    let path = path.strip_prefix("./").unwrap_or(path);
    path.strip_prefix(FOLDER)?
        .strip_prefix('/')?
        .split_once('/')
        .filter(|(name, _)| valid_name(name))
}

/// The folders of enabled plugins, whose `native/` is compiled like a project's.
pub(crate) fn enabled_folders(root: &Path) -> Vec<PathBuf> {
    find(root)
        .0
        .into_iter()
        .filter(Plugin::enabled)
        .map(|plugin| plugin.folder)
        .collect()
}

/// Whether `relative` is the folder of a plugin that is switched off, which
/// stays out of exported games.
pub(crate) fn switched_off(root: &Path, relative: &Path) -> bool {
    relative
        .parent()
        .is_some_and(|parent| parent == Path::new(FOLDER))
        && relative
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| {
                records(root)
                    .is_ok_and(|records| records.get(name).is_some_and(|record| record.disabled))
            })
}

/// Loads a script of any language: what `require` and its siblings return.
pub(crate) fn load_script(lua: &Lua, root: &Path, path: &str) -> mlua::Result<Value> {
    let loader = match script_language(path) {
        // `require` is relative to a script that exists. The project may have
        // none in Luau, so the script requires itself.
        Some(ProjectLanguage::Luau) => {
            let module = path.rsplit_once('.').map_or(path, |(module, _)| module);
            // `init` stands for its folder.
            let module = module.strip_suffix("/init").unwrap_or(module);
            let name = module.rsplit('/').next().unwrap_or(module);
            return lua
                .load("return require(...)")
                .set_name(format!("@{}", root.join(module).display()))
                .call(format!("./{name}"));
        }
        Some(ProjectLanguage::Python) => "requirePython",
        Some(ProjectLanguage::CSharp) => "requireCSharp",
        Some(ProjectLanguage::JavaScript | ProjectLanguage::TypeScript) => "requireJavaScript",
        Some(ProjectLanguage::Rust | ProjectLanguage::C | ProjectLanguage::Cpp) | None => {
            "requireNative"
        }
    };
    lua.globals().get::<mlua::Function>(loader)?.call(path)
}

enum Loaded {
    Running,
    Ready(Value),
}

/// The plugins of a game that is running.
pub(crate) struct Plugins {
    root: PathBuf,
    plugins: Vec<Plugin>,
    loaded: RefCell<HashMap<String, Loaded>>,
}

impl Plugins {
    /// Installs the `plugins` module.
    pub(crate) fn install(lua: &Lua, root: &Path) -> mlua::Result<Rc<Self>> {
        let (plugins, errors) = find(root);
        for error in errors {
            eprintln!("Plugin ignored: {error}");
        }
        let plugins = Rc::new(Self {
            root: root.to_path_buf(),
            plugins: plugins.into_iter().filter(Plugin::enabled).collect(),
            loaded: RefCell::default(),
        });
        let module = lua.create_table()?;
        let list = plugins.clone();
        module.set(
            "list",
            lua.create_function(move |lua, ()| {
                let result = lua.create_table()?;
                for plugin in &list.plugins {
                    result.push(describe(lua, plugin)?)?;
                }
                Ok(result)
            })?,
        )?;
        let has = plugins.clone();
        module.set(
            "has",
            lua.create_function(move |_, name: String| Ok(has.plugin(&name).is_some()))?,
        )?;
        let get = plugins.clone();
        module.set(
            "require",
            lua.create_function(move |lua, name: String| get.get(lua, &name))?,
        )?;
        lua.globals().set("plugins", module)?;
        Ok(plugins)
    }

    fn plugin(&self, name: &str) -> Option<&Plugin> {
        self.plugins
            .iter()
            .find(|plugin| plugin.manifest.name == name)
    }

    /// Runs the `main` script of every plugin that has not run yet.
    pub(crate) fn start(&self, lua: &Lua) -> mlua::Result<()> {
        for plugin in &self.plugins {
            self.get(lua, &plugin.manifest.name)?;
        }
        Ok(())
    }

    /// What the plugin's `main` returned. One plugin can ask for another's
    /// before that one had its turn.
    fn get(&self, lua: &Lua, name: &str) -> mlua::Result<Value> {
        match self.loaded.borrow().get(name) {
            Some(Loaded::Ready(value)) => return Ok(value.clone()),
            Some(Loaded::Running) => {
                return Err(mlua::Error::external(format!(
                    "plugin {name} is still starting: two plugins can't wait for each other"
                )));
            }
            None => {}
        }
        let Some(plugin) = self.plugin(name) else {
            return Err(mlua::Error::external(format!(
                "there is no plugin named {name:?} in {FOLDER}/, or it is switched off; plugins.has() tells"
            )));
        };
        self.loaded
            .borrow_mut()
            .insert(name.to_owned(), Loaded::Running);
        let result = plugin
            .manifest
            .unsupported()
            .map_or(Ok(()), |reason| Err(mlua::Error::external(reason)))
            .and_then(|()| match plugin.manifest.main.as_str() {
                "" => Ok(Value::Nil),
                main => load_script(lua, &self.root, &plugin.script_path(main)),
            });
        match result {
            Ok(value) => {
                self.loaded
                    .borrow_mut()
                    .insert(name.to_owned(), Loaded::Ready(value.clone()));
                Ok(value)
            }
            Err(error) => {
                self.loaded.borrow_mut().remove(name);
                let place = format!("plugin {name}: ");
                let error = error.to_string();
                Err(mlua::Error::external(format!(
                    "{place}{}",
                    error.strip_prefix(&place).unwrap_or(&error)
                )))
            }
        }
    }
}

fn describe(lua: &Lua, plugin: &Plugin) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.set("name", plugin.manifest.name.as_str())?;
    table.set("title", plugin.manifest.title())?;
    table.set("version", plugin.manifest.version.as_str())?;
    table.set("description", plugin.manifest.description.as_str())?;
    table.set("author", plugin.manifest.author.as_str())?;
    table.set("path", format!("{FOLDER}/{}", plugin.manifest.name))?;
    Ok(table)
}

#[cfg(all(test, not(neolove_packaged)))]
mod tests;

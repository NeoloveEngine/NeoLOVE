//! Plugins: packages of scripts, assets, editor commands and native code that a
//! project keeps in `plugins/<name>/`.
//!
//! A plugin is described by its `plugin.json` ([`Manifest`]). Its files are part
//! of the project like any others, so components, scenes, images and shaders
//! work without being declared. Five things are declared:
//!
//! * `main`: a script that runs before the game does. What it returns is what
//!   `plugins.require(name)` gives to the rest of the game.
//! * `commands`: functions that the editor lists in its Plugins window. They change
//!   the open scene through the `editor` module (see [`commands`]).
//! * `windows`: windows that the plugin adds to the editor (see [`windows`]).
//! * `libraries`: online libraries of assets, for windows that look through them
//!   (see [`libraries`]).
//! * `requires`: other plugins, installed along with this one.
//!
//! `plugins/plugins.json` ([`Record`]) says where each installed plugin came
//! from. A folder that is not in it is one that is being written.
//!
//! Packages are the other [`Family`]: libraries of scripts, prefabs and assets
//! for games, in `packages/<name>/`. They share the manifest, the records, and
//! how they are packed, installed and published. They add nothing to the editor,
//! and run only when the game asks for them (see [`content`]).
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
mod clashes;
#[cfg(all(
    not(neolove_packaged),
    not(target_arch = "wasm32"),
    not(target_os = "android")
))]
pub(crate) mod commands;
pub(crate) mod content;
#[cfg(all(
    not(neolove_packaged),
    not(target_arch = "wasm32"),
    not(target_os = "android")
))]
pub(crate) mod export;
#[cfg(not(any(neolove_packaged, target_arch = "wasm32", target_os = "android")))]
pub(crate) mod libraries;
#[cfg(all(
    not(neolove_packaged),
    not(target_arch = "wasm32"),
    not(target_os = "android")
))]
pub(crate) mod library;
#[cfg(all(
    not(neolove_packaged),
    not(target_arch = "wasm32"),
    not(target_os = "android")
))]
pub(crate) mod packages;
pub(crate) mod requirement;
#[cfg(all(
    not(neolove_packaged),
    not(target_arch = "wasm32"),
    not(target_os = "android")
))]
mod resolve;
#[cfg(not(any(neolove_packaged, target_arch = "wasm32", target_os = "android")))]
pub(crate) mod windows;

/// The two kinds of things that a project installs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum Family {
    /// Extends the editor, and starts with the game.
    #[default]
    Plugin,
    /// Content and code that a game uses.
    Package,
}

impl Family {
    pub(crate) const ALL: [Self; 2] = [Self::Plugin, Self::Package];

    pub(crate) fn folder(self) -> &'static str {
        match self {
            Self::Plugin => "plugins",
            Self::Package => "packages",
        }
    }
    pub(crate) fn manifest(self) -> &'static str {
        match self {
            Self::Plugin => "plugin.json",
            Self::Package => "package.json",
        }
    }
    fn records(self) -> &'static str {
        match self {
            Self::Plugin => "plugins.json",
            Self::Package => "packages.json",
        }
    }
    /// What to call one of them.
    pub(crate) fn noun(self) -> &'static str {
        match self {
            Self::Plugin => "plugin",
            Self::Package => "package",
        }
    }
}

/// What `main` or a command's `script` says to use the plugin's native library.
const NATIVE: &str = "native";

/// `plugin.json` or `package.json`.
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
    pub(crate) windows: Vec<Window>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) libraries: Vec<Library>,
    /// Plugins this one uses: their names, and the repositories they are in.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) requires: BTreeMap<String, String>,
    /// Packages this one uses: their names, and where they are from and which
    /// versions will do, such as `owner/name@^1.2.0`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) dependencies: BTreeMap<String, String>,
    /// Of a package: the kinds of projects it works in. None stands for all.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) kinds: Vec<String>,
    /// Of a package: a picture for lists of packages.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) icon: String,
}

/// What `package.json` can say. The rest is for plugins.
const PACKAGE_FIELDS: [&str; 12] = [
    "name",
    "version",
    "title",
    "description",
    "author",
    "license",
    "repository",
    "neolove",
    "main",
    "dependencies",
    "kinds",
    "icon",
];
pub(crate) const KINDS: [&str; 3] = ["2d", "3d", "native"];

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

/// A window that a plugin adds to the editor.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Window {
    pub(crate) title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) description: String,
    pub(crate) script: String,
    /// The function of the script that draws it, if not `draw`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) function: String,
    /// The name of one of the editor's icons.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) icon: String,
    /// How large it is at first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) width: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) height: Option<f32>,
    /// Where the editor has a button for it, besides the menus: [`PLACES`].
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) places: Vec<String>,
}

/// In the Project panel, and in the window that chooses a material.
pub(crate) const PLACES: [&str; 2] = ["project", "materials"];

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

/// An online library of assets, for windows that look through them. Its script has the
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

/// An entry of `plugins/plugins.json` or `packages/packages.json`.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Record {
    /// `owner/name` on GitHub, `library`, or the path it was copied from.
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
    /// Installed because another needed it, and removed along with that.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) automatic: bool,
}

/// A plugin or a package of a project.
#[derive(Clone, Debug)]
pub(crate) struct Plugin {
    pub(crate) family: Family,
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
    pub(crate) fn parse(text: &str, family: Family) -> Result<Self, String> {
        let place = |error: String| format!("{}: {error}", family.manifest());
        let manifest: Self = serde_json::from_str(text).map_err(|error| {
            // The first plugins with materials, before there were other assets.
            if family == Family::Plugin && error.to_string().contains("unknown field `materials`") {
                return place(
                    "this plugin is for an older NeoLOVE; get its newest version, with \"libraries\""
                        .into(),
                );
            }
            place(error.to_string())
        })?;
        if family == Family::Package {
            let fields: serde_json::Map<String, serde_json::Value> =
                serde_json::from_str(text).map_err(|error| place(error.to_string()))?;
            if let Some(field) = fields
                .keys()
                .find(|field| !PACKAGE_FIELDS.contains(&field.as_str()))
            {
                return Err(place(format!(
                    "{field:?} is for plugins; packages add nothing to the editor and can't require plugins"
                )));
            }
        }
        manifest.check(family).map_err(place)?;
        Ok(manifest)
    }

    pub(crate) fn read(folder: &Path, family: Family) -> Result<Self, String> {
        let path = folder.join(family.manifest());
        let text = std::fs::read_to_string(&path)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        Self::parse(&text, family)
    }

    fn check(&self, family: Family) -> Result<(), String> {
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
            .chain(self.windows.iter().map(|window| &window.script))
            .chain(self.libraries.iter().map(|library| &library.script))
        {
            if script != NATIVE && (!stays_inside(script) || script_language(script).is_none()) {
                return Err(format!(
                    "{script:?} must be a script in the {}'s folder, or \"{NATIVE}\"",
                    family.noun()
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
        for window in &self.windows {
            if window.title.trim().is_empty() {
                return Err("every window needs a title".into());
            }
            if let Some(place) = window
                .places
                .iter()
                .find(|place| !PLACES.contains(&place.as_str()))
            {
                return Err(format!(
                    "the window {:?} has the place {place:?}; the places are \"project\" and \"materials\"",
                    window.title
                ));
            }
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
        for (name, text) in &self.dependencies {
            if !valid_name(name) {
                return Err(format!(
                    "dependencies has {name:?}, which is not a package's name"
                ));
            }
            if *name == self.name && family == Family::Package {
                return Err("a package can't depend on itself".into());
            }
            requirement::Requirement::parse(text)
                .map_err(|error| format!("dependencies: {name}: {error}"))?;
        }
        if family == Family::Plugin && !(self.kinds.is_empty() && self.icon.is_empty()) {
            return Err("kinds and icon are for packages".into());
        }
        if let Some(kind) = self
            .kinds
            .iter()
            .find(|kind| !KINDS.contains(&kind.as_str()))
        {
            return Err(format!(
                "kinds has {kind:?}; the kinds of projects are \"2d\", \"3d\" and \"native\""
            ));
        }
        if !self.icon.is_empty() && !stays_inside(&self.icon) {
            return Err(format!(
                "icon {:?} must be a picture in the package's folder",
                self.icon
            ));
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

    /// Whether it works in projects of `kind`, such as `2d`.
    pub(crate) fn supports(&self, kind: &str) -> bool {
        self.kinds.is_empty() || self.kinds.iter().any(|supported| supported == kind)
    }

    /// Such as `2D and 3D`.
    pub(crate) fn kinds_text(&self) -> String {
        let kinds: Vec<_> = self
            .kinds
            .iter()
            .map(|kind| match kind.as_str() {
                "2d" => "2D",
                "3d" => "3D",
                _ => "native",
            })
            .collect();
        match &kinds[..] {
            [] => "all kinds of".into(),
            [first @ .., last] if !first.is_empty() => format!("{} and {last}", first.join(", ")),
            _ => kinds.concat(),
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
    /// Such as `plugins/screen-shake`.
    pub(crate) fn place(&self) -> String {
        format!("{}/{}", self.family.folder(), self.manifest.name)
    }

    pub(crate) fn enabled(&self) -> bool {
        !self.record.as_ref().is_some_and(|record| record.disabled)
    }

    /// The path that loads `script`, from the project's folder.
    pub(crate) fn script_path(&self, script: &str) -> String {
        format!(
            "{}/{}/{}",
            self.family.folder(),
            self.manifest.name,
            if script == NATIVE { "native/" } else { script }
        )
    }
}

/// The language of a script, or `None` for a file that is not one.
pub(crate) fn script_language(path: &str) -> Option<ProjectLanguage> {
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

pub(crate) fn records(root: &Path, family: Family) -> Result<BTreeMap<String, Record>, String> {
    let path = root.join(family.folder()).join(family.records());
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
    find_all(root, Family::Plugin)
}

pub(crate) fn find_all(root: &Path, family: Family) -> (Vec<Plugin>, Vec<String>) {
    let (directory, noun) = (family.folder(), family.noun());
    let mut errors = Vec::new();
    let records = records(root, family).unwrap_or_else(|error| {
        errors.push(error);
        BTreeMap::new()
    });
    let mut folders: Vec<_> = std::fs::read_dir(root.join(directory))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|folder| folder.join(family.manifest()).is_file())
        .collect();
    folders.sort();
    let mut plugins = Vec::new();
    for folder in folders {
        let name = folder
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        match Manifest::read(&folder, family) {
            Ok(manifest) if manifest.name == name => {
                let record = records.get(&name).cloned();
                plugins.push(Plugin {
                    family,
                    manifest,
                    folder,
                    record,
                });
            }
            Ok(manifest) => errors.push(format!(
                "{directory}/{name} holds the {noun} {}: a {noun}'s folder must have its name",
                manifest.name
            )),
            Err(error) => errors.push(format!("{directory}/{name}: {error}")),
        }
    }
    (plugins, errors)
}

/// The plugin or package a project path is in, and the rest of the path.
pub(crate) fn split_path(path: &str) -> Option<(Family, &str, &str)> {
    let path = path.strip_prefix("./").unwrap_or(path);
    Family::ALL.into_iter().find_map(|family| {
        path.strip_prefix(family.folder())?
            .strip_prefix('/')?
            .split_once('/')
            .filter(|(name, _)| valid_name(name))
            .map(|(name, rest)| (family, name, rest))
    })
}

/// Whether `folder` is where a project keeps a plugin or a package.
#[allow(dead_code)] // Only used on the web.
pub(crate) fn is_installed_folder(folder: &Path) -> bool {
    let parent = folder.parent().and_then(Path::file_name);
    Family::ALL
        .iter()
        .any(|family| parent == Some(family.folder().as_ref()))
}

/// The folders of packages and enabled plugins, whose `native/` is compiled like a project's.
pub(crate) fn enabled_folders(root: &Path) -> Vec<PathBuf> {
    Family::ALL
        .into_iter()
        .flat_map(|family| find_all(root, family).0)
        .filter(Plugin::enabled)
        .map(|plugin| plugin.folder)
        .collect()
}

/// The language of a plugin's or package's `main`, if that language does not
/// run on the web and phones.
#[allow(dead_code)] // Only used to export.
pub(crate) fn needs_desktop(folder: &Path) -> Option<&'static str> {
    let manifest = Family::ALL
        .into_iter()
        .find_map(|family| Manifest::read(folder, family).ok())?;
    match script_language(&manifest.main)? {
        ProjectLanguage::Luau => None,
        language => Some(language.label()),
    }
}

/// Whether `relative` is the folder of a plugin that is switched off, which
/// stays out of exported games.
pub(crate) fn switched_off(root: &Path, relative: &Path) -> bool {
    relative
        .parent()
        .is_some_and(|parent| parent == Path::new(Family::Plugin.folder()))
        && relative
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| {
                records(root, Family::Plugin)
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

/// The plugins or the packages of a game that is running.
pub(crate) struct Plugins {
    family: Family,
    root: PathBuf,
    plugins: Vec<Plugin>,
    loaded: RefCell<HashMap<String, Loaded>>,
}

impl Plugins {
    /// Installs the `plugins` or the `packages` module.
    pub(crate) fn install(lua: &Lua, root: &Path, family: Family) -> mlua::Result<Rc<Self>> {
        let (plugins, errors) = find_all(root, family);
        for error in errors {
            eprintln!("Ignored a {}: {error}", family.noun());
        }
        let plugins = Rc::new(Self {
            family,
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
        if family == Family::Package {
            content::install(lua, &module, &plugins)?;
        }
        lua.globals().set(family.folder(), module)?;
        Ok(plugins)
    }

    fn missing(&self, name: &str) -> mlua::Error {
        mlua::Error::external(match self.family {
            Family::Plugin => format!(
                "there is no plugin named {name:?} in plugins/, or it is switched off; plugins.has() tells"
            ),
            Family::Package => {
                format!("there is no package named {name:?} in packages/; packages.has() tells")
            }
        })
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
        let noun = self.family.noun();
        match self.loaded.borrow().get(name) {
            Some(Loaded::Ready(value)) => return Ok(value.clone()),
            Some(Loaded::Running) => {
                return Err(mlua::Error::external(format!(
                    "{noun} {name} is still starting: two {noun}s can't wait for each other"
                )));
            }
            None => {}
        }
        // A package's name, or that and one of its scripts.
        let (owner, script) = match name.split_once('/') {
            Some((owner, script)) if self.family == Family::Package => (owner, Some(script)),
            _ => (name, None),
        };
        let Some(plugin) = self.plugin(owner) else {
            return Err(self.missing(owner));
        };
        self.loaded
            .borrow_mut()
            .insert(name.to_owned(), Loaded::Running);
        let result = plugin
            .manifest
            .unsupported()
            .map_or(Ok(()), |reason| Err(mlua::Error::external(reason)))
            .and_then(|()| match script.unwrap_or(&plugin.manifest.main) {
                "" => Ok(Value::Nil),
                script if script != NATIVE && !stays_inside(script) => Err(mlua::Error::external(
                    format!("{script:?} is not a script of the package"),
                )),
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
                let place = format!("{noun} {name}: ");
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
    table.set("path", plugin.place())?;
    Ok(table)
}

#[cfg(all(test, not(neolove_packaged)))]
mod package_tests;
#[cfg(all(test, not(neolove_packaged)))]
mod tests;

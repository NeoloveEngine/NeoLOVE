//! What a project contains: its files, what is in its scenes and prefabs, and
//! the names that its scripts give to things.
use super::queries::{Field, code_only, script_stem};
use super::strings::{Literal, Syntax, is_word, normalized, scan};
use crate::scene::{self, Component, Entity, PropValue, Scene, VarValue};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// What a string in a script or a field of a scene names.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Kind {
    Scene,
    Prefab,
    Image,
    Sound,
    Mesh,
    Material,
    PhysicsMaterial,
    Shader,
    Compute,
    Animation,
    Font,
    Script,
    Tag,
    Entity,
    Component,
    Action,
    Key,
    MouseButton,
    /// A key or mouse button that an action is bound to.
    Binding,
    /// One of the words that a setting of `neolove.toml` can be.
    Choice(&'static [&'static str]),
}

impl Kind {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Scene => "scene",
            Self::Prefab => "prefab",
            Self::Image => "image",
            Self::Sound => "sound",
            Self::Mesh => "model",
            Self::Material => "material",
            Self::PhysicsMaterial => "physics material",
            Self::Shader => "shader",
            Self::Compute => "compute shader",
            Self::Animation => "animation",
            Self::Font => "font",
            Self::Script => "script",
            Self::Tag => "tag",
            Self::Entity => "entity",
            Self::Component => "component",
            Self::Action => "action",
            Self::Key => "key",
            Self::MouseButton => "mouse button",
            Self::Binding => "key or mouse button",
            Self::Choice(_) => "setting",
        }
    }

    /// The extensions of its files. Empty for what isn't a file.
    pub(super) fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Scene => &["neoscene"],
            Self::Prefab => &["neoprefab"],
            Self::Image => &[
                "png", "jpg", "jpeg", "bmp", "gif", "webp", "tga", "tif", "tiff", "pnm", "ppm", "pgm",
                "hdr", "exr", "dds", "ico",
            ],
            Self::Sound => &["wav", "mp3", "ogg", "oga", "flac"],
            Self::Mesh => &["obj", "fbx", "gltf", "glb"],
            Self::Material => &["neomaterial"],
            Self::PhysicsMaterial => &["neophysicsmaterial"],
            Self::Shader => &["glsl", "frag", "vert", "fs", "vs", "shader"],
            Self::Compute => &["comp", "glsl"],
            Self::Animation => &["neoanim", "animation", "anim"],
            Self::Font => &["ttf", "otf"],
            Self::Script => &["luau", "lua", "py", "cs", "js", "ts", "rs", "c", "cc", "cpp", "cxx"],
            _ => &[],
        }
    }

    pub(super) fn is_file(self) -> bool {
        !self.extensions().is_empty()
    }

    pub(super) fn accepts(self, path: &str) -> bool {
        path.rsplit_once('.')
            .is_some_and(|(_, extension)| self.extensions().iter().any(|one| one.eq_ignore_ascii_case(extension)))
    }

    /// The engine looks for these in `assets/` first.
    fn in_assets(self) -> bool {
        matches!(
            self,
            Self::Image | Self::Sound | Self::Mesh | Self::Material | Self::PhysicsMaterial | Self::Font
        )
    }
}

/// Method, the modules it is in (empty: only the method counts), argument, kind.
type Rule = (&'static str, &'static [&'static str], usize, Kind);

const RULES: &[Rule] = &[
    ("loadscene", &[], 0, Kind::Scene),
    ("load", &["prefabs", "prefab"], 0, Kind::Prefab),
    ("instantiate", &["prefabs", "prefab"], 0, Kind::Prefab),
    ("duplicate", &["prefabs", "prefab"], 0, Kind::Prefab),
    ("register", &["prefabs", "prefab"], 1, Kind::Prefab),
    ("load", &["animation", "animations"], 0, Kind::Animation),
    ("load", &["gpu"], 0, Kind::Compute),
    ("load", &["shaders"], 0, Kind::Shader),
    ("load", &["shaders"], 1, Kind::Shader),
    ("loadfragment", &[], 0, Kind::Shader),
    ("load3dfragment", &[], 0, Kind::Shader),
    ("loadimage", &[], 0, Kind::Image),
    ("unloadimage", &[], 0, Kind::Image),
    ("loadcubemap", &[], 0, Kind::Image),
    ("loadsound", &[], 0, Kind::Sound),
    ("unloadsound", &[], 0, Kind::Sound),
    ("loadmesh", &[], 0, Kind::Mesh),
    ("unloadmesh", &[], 0, Kind::Mesh),
    ("loadmaterial", &[], 0, Kind::Material),
    ("loadmaterial3d", &[], 0, Kind::Material),
    ("unloadmaterial3d", &[], 0, Kind::Material),
    ("loadphysicsmaterial", &[], 0, Kind::PhysicsMaterial),
    ("loadphysicsmaterial3d", &[], 0, Kind::PhysicsMaterial),
    ("unloadphysicsmaterial", &[], 0, Kind::PhysicsMaterial),
    ("unloadphysicsmaterial3d", &[], 0, Kind::PhysicsMaterial),
    ("findbytag", &[], 0, Kind::Tag),
    ("findbytag3d", &[], 0, Kind::Tag),
    ("hastag", &[], 0, Kind::Tag),
    ("hastag3d", &[], 0, Kind::Tag),
    ("findfirstchild", &["ecs"], 1, Kind::Entity),
    ("findfirstchild", &[], 0, Kind::Entity),
    ("getcomponent", &[], 0, Kind::Component),
    ("getcomponents", &[], 0, Kind::Component),
    ("getcomponentinchildren", &[], 0, Kind::Component),
    ("getcomponentsinchildren", &[], 0, Kind::Component),
    ("hascomponent", &[], 0, Kind::Component),
    ("getcomponentvalue", &[], 0, Kind::Component),
    ("getcomponentsvalue", &[], 0, Kind::Component),
    ("getcomponentinchildrenvalue", &[], 0, Kind::Component),
    ("getcomponentsinchildrenvalue", &[], 0, Kind::Component),
    ("isactiondown", &[], 0, Kind::Action),
    ("isactionpressed", &[], 0, Kind::Action),
    ("isactionreleased", &[], 0, Kind::Action),
    ("getactionbindings", &[], 0, Kind::Action),
    ("unbindaction", &[], 0, Kind::Action),
    ("bindaction", &[], 0, Kind::Action),
    ("bindaction", &[], 1, Kind::Binding),
    ("iskeydown", &[], 0, Kind::Key),
    ("iskeypressed", &[], 0, Kind::Key),
    ("iskeyreleased", &[], 0, Kind::Key),
    ("ismousedown", &[], 0, Kind::MouseButton),
    ("ismousepressed", &[], 0, Kind::MouseButton),
    ("ismousereleased", &[], 0, Kind::MouseButton),
];

/// The call as its module, method and argument. The C functions have one long
/// name and take the module or entity first.
fn called(literal: &Literal, method: &str, modules: &[&str]) -> Option<usize> {
    let (name, before) = literal.call.split_last()?;
    if let ([], Some(rest)) = (before, name.strip_prefix("neoapi")) {
        let matches = if modules.is_empty() {
            rest.ends_with(method)
                && ["ecsmodule", "assetsmodule", "shadersmodule", "inputmodule", "entity"]
                    .contains(&&rest[..rest.len() - method.len()])
        } else {
            modules.iter().any(|module| {
                rest.strip_prefix(module)
                    .and_then(|rest| rest.strip_prefix("module"))
                    .is_some_and(|rest| rest == method)
            })
        };
        return matches.then(|| literal.argument.checked_sub(1)).flatten();
    }
    let matches = name == method
        && (modules.is_empty() || before.last().is_some_and(|module| modules.contains(&module.as_str())));
    matches.then_some(literal.argument)
}

/// What `literal` names, if the engine gives it a meaning.
pub(super) fn kind_of(literal: &Literal, syntax: Syntax) -> Option<Kind> {
    if syntax == Syntax::Toml {
        return match literal.key.as_deref()? {
            "startscene" => Some(Kind::Scene),
            "icon" => Some(Kind::Image),
            "kind" => Some(Kind::Choice(&["2d", "3d", "native"])),
            "language" => Some(Kind::Choice(&[
                "luau", "python", "csharp", "javascript", "typescript", "rust", "c", "cpp",
            ])),
            _ => None,
        };
    }
    let kind = RULES.iter().find_map(|(method, modules, argument, kind)| {
        (called(literal, method, modules)? == *argument).then_some(*kind)
    })?;
    // Fields of a table, except the sides of a cube map, mean something else.
    let cube = literal.call.last().is_some_and(|name| name.ends_with("loadcubemap"));
    (literal.key.is_none() || cube).then_some(kind)
}

/// One use of a name in a script.
pub(super) struct Use {
    pub(super) kind: Kind,
    pub(super) name: String,
    pub(super) range: Range<usize>,
    /// Whether it makes the action, rather than asking for it.
    pub(super) defines: bool,
}

#[derive(Default)]
pub(super) struct Script {
    pub(super) uses: Vec<Use>,
    /// Files that it writes, which needn't be there yet.
    writes: Vec<String>,
    /// What it calls things: entities that it renames, components, classes.
    names: BTreeSet<String>,
    /// The properties of its component, with the values they start with.
    fields: BTreeMap<String, String>,
    /// It makes entities whose names aren't written out.
    pub(super) names_entities: bool,
    /// The components it attaches, such as `rect2d`, in the form of [`normalized`].
    pub(super) attaches: BTreeSet<String>,
}

/// The words behind each `what` in the code.
fn words_behind<'a>(code: &'a str, what: &'a str) -> impl Iterator<Item = &'a str> {
    code.match_indices(what).filter_map(move |(at, _)| {
        let alone = code[..at].bytes().next_back().is_none_or(|byte| !is_word(byte));
        let rest = &code[at + what.len()..];
        let end = rest.bytes().position(|byte| !is_word(byte)).unwrap_or(rest.len());
        (alone && end > 0).then(|| &rest[..end])
    })
}

/// Finds the properties of a component: what the Inspector shows, what the
/// script sets on itself, and in Luau what its table contains.
fn read_fields(text: &str, code: &str, syntax: Syntax, fields: &mut BTreeMap<String, String>) {
    let mut add = |name: &str, value: &str| {
        let name = name.trim();
        if !name.is_empty() && name.bytes().all(is_word) && !name.as_bytes()[0].is_ascii_digit() {
            let value = value.trim().trim_end_matches([',', ';']);
            let short: String = value.chars().take(60).collect();
            let old = fields.entry(name.to_owned()).or_default();
            if old.is_empty() {
                *old = short;
            }
        }
    };
    let mut depth = 0i32;
    let mut table = None;
    let mut at = 0;
    for line in code.split_inclusive('\n') {
        let original = &text[at..at + line.len()];
        at += line.len();
        let words = line.trim();
        if let Some(inspector) = line.find("Inspector(")
            && let Some((name, _)) = line[..inspector].trim_end().rsplit_once(['=', ':'])
        {
            let name = name.trim_end().rsplit([' ', '\t', '.']).next().unwrap_or_default();
            add(name, &original[inspector..]);
        }
        // `[Inspector] public double Speed => Field(100.0);`
        if let Some((declared, value)) = words.strip_prefix("[Inspector]").and_then(|rest| rest.split_once(['=', '{'])) {
            add(declared.trim_end().rsplit(' ').next().unwrap_or_default(), value.trim_start_matches('>'));
        }
        for own in ["self.", "this."] {
            for name in words_behind(line, own) {
                let behind = line.split_once(&format!("{own}{name}")).map_or("", |(_, rest)| rest.trim_start());
                if behind.starts_with('=') && !behind.starts_with("==") {
                    add(name, "");
                }
            }
        }
        if syntax == Syntax::Luau {
            if let Some((Some(name), "{" | "{}")) =
                words.split_once('=').map(|(left, right)| (left.trim().strip_prefix("local "), right.trim()))
                && depth == 0
            {
                table = Some(name.trim().to_owned());
            } else if depth == 1
                && table.is_some()
                && let Some((name, _)) = line.split_once('=')
            {
                let value = original.split_once('=').map_or("", |(_, value)| value);
                add(name, value);
            }
            if let (Some(table), Some(rest)) = (&table, words.strip_prefix("function "))
                && let Some(name) = rest.strip_prefix(table.as_str()).and_then(|rest| rest.strip_prefix(['.', ':']))
            {
                add(name.split('(').next().unwrap_or_default(), "function");
            }
            depth += line.bytes().map(|byte| i32::from(byte == b'{') - i32::from(byte == b'}')).sum::<i32>();
        } else if syntax == Syntax::Python
            && let Some(name) = words.strip_prefix("def ").and_then(|rest| rest.split('(').next())
            && line.starts_with([' ', '\t'])
        {
            add(name, "function");
        }
    }
}

pub(super) fn read_script(text: &str, syntax: Syntax) -> Script {
    let mut script = Script::default();
    let code = code_only(text, syntax);
    if syntax != Syntax::Toml {
        read_fields(text, &code, syntax, &mut script.fields);
        script.names.extend(words_behind(&code, "class ").map(str::to_owned));
        let plain = normalized(&code).replace("()", "").replace(['?', '&'], "");
        script.attaches.extend(words_behind(&plain, "neoapientityadd").map(str::to_owned));
        for (at, called) in plain.match_indices("addcomponent") {
            let rest = plain[at + called.len()..].trim_start_matches(|c| c != '(').trim_start_matches('(');
            let argument = &rest[..rest.find([')', ',', '{', '(', '\n']).unwrap_or(rest.len())];
            script.attaches.insert(argument.rsplit(['.', ':']).next().unwrap_or(argument).trim().to_owned());
        }
        let quoted = |at: usize| code[at..].trim_start_matches([' ', '(']).starts_with(['"', '\'']);
        for made in ["newEntity(", "new_entity(", "NewEntity("] {
            script.names_entities |= code.match_indices(made).any(|(at, _)| !quoted(at + made.len()));
        }
    }
    for literal in scan(text, syntax) {
        if literal.partial && normalized(literal.call.last().map_or("", String::as_str)).ends_with("newentity") {
            script.names_entities = true;
        }
        if literal.closed && matches!(literal.key.as_deref(), Some("name" | "neolovecomponent" | "neoloveclass")) {
            script.names.insert(text[literal.range.clone()].to_owned());
        }
        if literal.partial || !literal.closed {
            continue;
        }
        let name = &text[literal.range.clone()];
        let method = literal.call.last().map_or("", String::as_str);
        if ["save", "write", "export", "download", "createdir", "copy", "rename", "convertimage"]
            .iter()
            .any(|word| method.contains(word))
        {
            script.writes.push(name.replace('\\', "/"));
        }
        let kind = kind_of(&literal, syntax).or_else(|| {
            let creates = called(&literal, "newentity", &[]) == Some(0)
                || (method == "neoapiecsmodulenewentity" && literal.argument == 1);
            (creates && literal.key.is_none()).then_some(Kind::Entity)
        });
        if let Some(kind) = kind {
            script.uses.push(Use {
                kind,
                name: name.to_owned(),
                defines: called(&literal, "bindaction", &[]).is_some()
                    || matches!(method, "newentity" | "neoapiecsmodulenewentity"),
                range: literal.range,
            });
        }
    }
    script
}

/// A scene or prefab.
pub(super) struct Document {
    pub(super) entities: Vec<Entity>,
    pub(super) error: Option<String>,
}

/// A file that an entity of a scene uses.
pub(super) struct SceneUse<'a> {
    pub(super) entity: &'a Entity,
    pub(super) kind: Kind,
    pub(super) path: &'a str,
}

impl Document {
    fn load(path: &Path) -> Self {
        let loaded = if path.extension().is_some_and(|extension| extension == "neoprefab") {
            scene::load_prefab(path)
        } else {
            Scene::load(path).map(|scene| scene.entities)
        };
        match loaded {
            Ok(entities) => Self { entities, error: None },
            Err(error) => Self { entities: Vec::new(), error: Some(error) },
        }
    }

    pub(super) fn uses(&self) -> Vec<SceneUse<'_>> {
        fn of_variable<'a>(value: &'a VarValue, add: &mut dyn FnMut(Kind, &'a str)) {
            match value {
                VarValue::Image(path) => add(Kind::Image, path),
                VarValue::Audio(path) => add(Kind::Sound, path),
                VarValue::Shader(path) => add(Kind::Shader, path),
                VarValue::Animation(path) => add(Kind::Animation, path),
                VarValue::List(values) => values.iter().for_each(|value| of_variable(value, add)),
                VarValue::Dictionary(entries) => {
                    entries.iter().for_each(|entry| of_variable(&entry.value, add));
                }
                _ => {}
            }
        }
        let mut uses = Vec::new();
        for entity in &self.entities {
            let mut add = |kind, path| {
                if !str::is_empty(path) {
                    uses.push(SceneUse { entity, kind, path });
                }
            };
            if let Some(source) = &entity.prefab_source {
                add(Kind::Prefab, source);
            }
            for component in &entity.components {
                match component {
                    Component::Core { props, .. } => {
                        for prop in props {
                            match &prop.value {
                                PropValue::Image(path) => add(Kind::Image, path),
                                PropValue::Font(path) => add(Kind::Font, path),
                                PropValue::Sound(path) => add(Kind::Sound, path),
                                PropValue::Shader(path) => add(Kind::Shader, path),
                                PropValue::Animation(path) => add(Kind::Animation, path),
                                PropValue::Mesh(path) => add(Kind::Mesh, path),
                                PropValue::Material(path) => add(Kind::Material, path),
                                PropValue::PhysicsMaterial(path) => add(Kind::PhysicsMaterial, path),
                                _ => {}
                            }
                        }
                    }
                    Component::Script { path, variables, .. } => {
                        add(Kind::Script, path);
                        for variable in variables {
                            of_variable(&variable.value, &mut add);
                        }
                    }
                }
            }
        }
        uses
    }

    pub(super) fn tags(&self) -> impl Iterator<Item = (&Entity, &str)> {
        self.entities.iter().flat_map(|entity| {
            entity.components.iter().filter_map(move |component| match component {
                Component::Core { name, props } if name == "Tag" || name == "Tag3D" => {
                    props.iter().find_map(|prop| match &prop.value {
                        PropValue::Text(tag) if prop.name == "tag" => Some((entity, tag.as_str())),
                        _ => None,
                    })
                }
                _ => None,
            })
        })
    }
}

/// Where a path in a script or scene leads.
#[derive(Debug, Eq, PartialEq)]
pub(super) enum Found {
    File(String),
    /// There is one, but its name has other capital letters.
    OtherCase(String),
    Missing,
    /// Not something to look for, such as `builtin:grid` or an image in Base64.
    Elsewhere,
}

type Stamp = (Option<SystemTime>, u64);

pub(super) struct Project {
    pub(super) root: PathBuf,
    /// Every file, by its path from the project folder with `/`.
    pub(super) files: BTreeMap<String, Stamp>,
    pub(super) documents: BTreeMap<String, Document>,
    pub(super) scripts: BTreeMap<String, Script>,
}

/// Folders with nothing that a person made.
fn is_skipped(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    matches!(
        name,
        ".git" | ".neolove" | ".vscode" | ".idea" | ".venv" | "venv" | "node_modules" | "__pycache__"
    ) || matches!(path, "target" | "dist" | "bin" | "obj" | "types" | "native/sdk" | "native/target" | "native/lib")
}

impl Project {
    pub(super) fn new(root: PathBuf) -> Self {
        let mut project = Self {
            root,
            files: BTreeMap::new(),
            documents: BTreeMap::new(),
            scripts: BTreeMap::new(),
        };
        project.refresh();
        project
    }

    pub(super) fn relative(&self, path: &Path) -> Option<String> {
        Some(path.strip_prefix(&self.root).ok()?.to_str()?.replace('\\', "/"))
    }

    /// Reads what has changed on disk. Returns whether anything has.
    pub(super) fn refresh(&mut self) -> bool {
        let mut files = BTreeMap::new();
        let mut folders = vec![String::new()];
        while let Some(folder) = folders.pop() {
            let Ok(entries) = std::fs::read_dir(self.root.join(&folder)) else { continue };
            for entry in entries.flatten() {
                let Ok(name) = entry.file_name().into_string() else { continue };
                let path = if folder.is_empty() { name } else { format!("{folder}/{name}") };
                // Without following links, which can lead in circles.
                let Ok(data) = entry.metadata() else { continue };
                if data.is_file() {
                    files.insert(path, (data.modified().ok(), data.len()));
                } else if data.is_dir() && !is_skipped(&path) {
                    folders.push(path);
                }
            }
        }
        if files == self.files {
            return false;
        }
        for (path, stamp) in &files {
            if self.files.get(path) != Some(stamp) {
                self.read(path);
            }
        }
        self.documents.retain(|path, _| files.contains_key(path));
        self.scripts.retain(|path, _| files.contains_key(path));
        self.files = files;
        true
    }

    fn read(&mut self, path: &str) {
        let full = self.root.join(path);
        if Kind::Scene.accepts(path) || Kind::Prefab.accepts(path) {
            self.documents.insert(path.to_owned(), Document::load(&full));
        } else if let Some(syntax) = Syntax::of(path)
            && let Ok(text) = std::fs::read_to_string(&full)
        {
            self.scripts.insert(path.to_owned(), read_script(&text, syntax));
        }
    }

    /// Whether the path in a scene leads to the script `file`.
    pub(super) fn is_script(&self, path: &str, file: &str) -> bool {
        path == file || matches!(self.find(Kind::Script, path), Found::File(found) if found == file)
    }

    /// The scripts that `GetComponent("Player")` can mean.
    pub(super) fn scripts_called(&self, name: &str) -> impl Iterator<Item = &str> {
        self.scripts.iter().filter_map(move |(path, script)| {
            (script_stem(path) == name || script.names.contains(name)).then_some(path.as_str())
        })
    }

    /// Whether a script gives `name` to an entity or a component itself.
    pub(super) fn is_named(&self, name: &str) -> bool {
        self.scripts.values().any(|script| script.names.contains(name))
    }

    /// The properties of a script's component, also those that only a scene has.
    pub(super) fn fields_of_script(&self, file: &str) -> Vec<Field> {
        let mut fields = self.scripts.get(file).map(|script| script.fields.clone()).unwrap_or_default();
        for entity in self.documents.values().flat_map(|document| &document.entities) {
            for component in &entity.components {
                if let Component::Script { path, variables, .. } = component
                    && self.is_script(path, file)
                {
                    for variable in variables {
                        fields.entry(variable.name.clone()).or_default();
                    }
                }
            }
        }
        let note = format!("Of `{file}`");
        fields.into_iter().map(|(name, kind)| Field { name, kind, note: note.clone() }).collect()
    }

    pub(super) fn find(&self, kind: Kind, path: &str) -> Found {
        // `C:\a.png`, `builtin:grid`, `shader:name`, `data:image/png;base64,...`
        if path.is_empty() || path.len() > 260 || path.contains(':') || path.starts_with(['/', '\\']) {
            return Found::Elsewhere;
        }
        let path = path.replace('\\', "/");
        let path = path.trim_start_matches("./");
        if path.split('/').any(|part| part == "..") {
            return Found::Elsewhere;
        }
        let mut places = Vec::new();
        if kind.in_assets() && !path.starts_with("assets/") {
            places.push(format!("assets/{path}"));
        }
        // A component in native/src can go without the folder and extension.
        if kind == Kind::Script && !kind.accepts(path) {
            let end = format!("/{}", path.rsplit('/').next().unwrap_or(path));
            let native = |file: &&String| {
                file.starts_with("native/src/")
                    && file.rsplit_once('.').is_some_and(|(name, _)| name.ends_with(&end))
            };
            return self.files.keys().find(native).map_or(Found::Missing, |file| Found::File(file.clone()));
        }
        places.push(path.to_owned());
        for place in &places {
            if self.files.contains_key(place) {
                return Found::File(place.clone());
            }
        }
        for place in &places {
            if let Some(file) = self.files.keys().find(|file| file.eq_ignore_ascii_case(place)) {
                return Found::OtherCase(file.clone());
            }
        }
        // In a folder that isn't looked through, or made by the game itself.
        let written = |place: &String| self.scripts.values().any(|script| script.writes.contains(place));
        if places.iter().any(|place| self.root.join(place).exists() || written(place)) {
            return Found::Elsewhere;
        }
        Found::Missing
    }

    /// The names that `kind` can have. For files, those are their paths.
    pub(super) fn names(&self, kind: Kind) -> BTreeSet<&str> {
        if kind.is_file() {
            return self.files.keys().map(String::as_str).filter(|path| kind.accepts(path)).collect();
        }
        let mut names: BTreeSet<&str> = BTreeSet::new();
        match kind {
            Kind::Tag => names.extend(self.documents.values().flat_map(|document| document.tags().map(|(_, tag)| tag))),
            Kind::Entity => names.extend(
                self.documents.values().flat_map(|document| document.entities.iter().map(|entity| entity.name.as_str())),
            ),
            Kind::Component => {
                names.extend(scene::CORE_COMPONENTS.iter().chain(scene::ADVANCED_COMPONENTS));
                let scripts = self.documents.values().flat_map(Document::uses);
                names.extend(scripts.filter(|one| one.kind == Kind::Script).map(|one| script_stem(one.path)));
            }
            Kind::Key => names.extend(crate::input_actions::KEYS),
            Kind::MouseButton => names.extend(["left", "middle", "right"]),
            Kind::Binding => {
                names.extend(crate::input_actions::KEYS);
                names.extend(["mouse left", "mouse middle", "mouse right", "wheel up", "wheel down"]);
            }
            Kind::Choice(choices) => names.extend(choices),
            _ => {}
        }
        if matches!(kind, Kind::Tag | Kind::Entity | Kind::Action) {
            names.extend(self.uses(kind).map(|(_, one)| one.name.as_str()));
        }
        names.retain(|name| !name.is_empty());
        names
    }

    pub(super) fn uses(&self, kind: Kind) -> impl Iterator<Item = (&str, &Use)> {
        self.scripts.iter().flat_map(move |(path, script)| {
            script.uses.iter().filter(move |one| one.kind == kind).map(move |one| (path.as_str(), one))
        })
    }

    /// What was probably meant by a name that doesn't exist.
    pub(super) fn closest(&self, kind: Kind, name: &str) -> Option<String> {
        if !kind.is_file() {
            return closest(name, self.names(kind).into_iter());
        }
        let wanted = name.replace('\\', "/").to_lowercase();
        let file = |path: &str| path.rsplit('/').next().unwrap_or(path).to_lowercase();
        let names = self.names(kind);
        let (distance, best) = names
            .iter()
            .filter(|other| **other != name)
            .map(|other| {
                let distance = distance(&wanted, &other.to_lowercase());
                let moved = kind.is_file() && file(other) == file(&wanted);
                (if moved { distance.min(1) } else { distance.min(distance_of_files(kind, &wanted, other)) }, *other)
            })
            .min()?;
        (distance <= 1 + wanted.chars().count() / 5).then(|| best.to_owned())
    }
}

/// The one of `names` that `name` is probably a misspelling of.
pub(super) fn closest<'a>(name: &str, names: impl Iterator<Item = &'a str>) -> Option<String> {
    let wanted = name.to_lowercase();
    let (distance, best) = names
        .filter(|other| *other != name)
        .map(|other| (distance(&wanted, &other.to_lowercase()), other))
        .min()?;
    // `x` is no misspelling of `y`.
    let letters = wanted.chars().count();
    (distance <= 1 + letters / 5 && distance < letters.max(2) - 1).then(|| best.to_owned())
}

/// `player.png` is close to `assets/playr.png`.
fn distance_of_files(kind: Kind, wanted: &str, other: &str) -> usize {
    if !kind.is_file() || wanted.contains('/') {
        return usize::MAX;
    }
    distance(wanted, &other.rsplit('/').next().unwrap_or(other).to_lowercase())
}

/// How many letters have to be added, removed or changed.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (diagonal + usize::from(x != *y)).min(above + 1).min(row[j] + 1);
            diagonal = above;
        }
    }
    row[b.len()]
}

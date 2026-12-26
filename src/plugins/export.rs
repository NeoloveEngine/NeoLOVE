//! Makes a package from files of a project: finds what the chosen files need,
//! and changes the paths in the copies so that they work from the package's
//! folder. The project itself stays as it is.
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
    path::Path,
};

use serde_json::Value as Json;

use super::{
    Family, Manifest, clashes, find_all,
    packages::{at, build, pack, valid_repository, write_manifest},
    split_path,
};
use crate::project_language::ProjectLanguage;

/// Longer files are data, not something that names other files.
const MAX_TEXT: u64 = 8 << 20;
/// How many files a script may name with the start of a path.
const MAX_STARTED: usize = 500;

/// What goes into a package.
#[derive(Clone, Debug, Default)]
pub(crate) struct Found {
    /// Paths in the project, and the file that needs each one that was not chosen.
    pub(crate) files: BTreeMap<String, Option<String>>,
    /// Packages that the files use, for the manifest.
    pub(crate) dependencies: BTreeMap<String, String>,
    pub(crate) warnings: Vec<String>,
    /// The kinds of projects it is for, as far as the files show.
    pub(crate) kinds: Vec<String>,
    /// The folder that all files are in, which the package leaves out. Ends
    /// with a slash if there is one.
    pub(crate) base: String,
}

impl Found {
    /// Where a file goes in the package.
    pub(crate) fn place<'a>(&self, file: &'a str) -> &'a str {
        file.strip_prefix(&self.base).unwrap_or(file)
    }

    /// The scripts that could be the package's `main`, the likely one first.
    pub(crate) fn scripts(&self) -> Vec<&str> {
        let mut scripts: Vec<_> = self
            .files
            .keys()
            .map(|file| self.place(file))
            .filter(|file| is_script(file) && !file.starts_with("native/"))
            .collect();
        scripts.sort_by_key(|file| {
            let stem = file.rsplit('/').next().unwrap_or(file);
            let stem = stem.split('.').next().unwrap_or(stem).to_lowercase();
            (
                !matches!(stem.as_str(), "init" | "main" | "index"),
                file.matches('/').count(),
            )
        });
        scripts
    }
}

pub(crate) fn is_script(path: &str) -> bool {
    super::script_language(path).is_some()
}

fn extension(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.').map_or("", |(_, extension)| extension)
}

fn folder_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// `path`, as seen from `folder`. `None` if it leaves the project.
fn join(folder: &str, path: &str) -> Option<String> {
    let mut parts: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// The files of a project that people make, by their paths in it.
pub(crate) fn project_files(root: &Path) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut folders = vec![String::new()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(root.join(&folder))
            .into_iter()
            .flatten()
            .flatten()
        {
            let (Ok(name), Ok(kind)) = (entry.file_name().into_string(), entry.file_type()) else {
                continue;
            };
            let path = if folder.is_empty() {
                name.clone()
            } else {
                format!("{folder}/{name}")
            };
            let made = matches!(
                name.as_str(),
                "node_modules" | "__pycache__" | "target" | "neolove_components.rs"
            ) || matches!(path.as_str(), "dist" | "types" | "bin" | "obj")
                || path.ends_with("native/sdk")
                || path.ends_with("native/build")
                || path.ends_with("native/lib")
                || [
                    ".d.luau",
                    ".d.ts",
                    ".pyi",
                    ".csproj",
                    ".neopackage",
                    ".neoplugin",
                ]
                .iter()
                .any(|end| path.ends_with(end));
            if name.starts_with('.') || made || kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                folders.push(path);
            } else if !matches!(
                path.as_str(),
                "neolove.toml" | "tsconfig.json" | "jsconfig.json"
            ) {
                out.insert(path);
            }
        }
    }
    out
}

/// The text of a file, or of the JSON that a scene or prefab stands for.
/// `None` for one that names no others, such as a picture.
pub(crate) fn text_of(path: &Path) -> Option<String> {
    if std::fs::metadata(path).ok()?.len() > MAX_TEXT {
        return None;
    }
    let name = path.to_string_lossy();
    match extension(&name) {
        "neoscene" => crate::scene::Scene::load(path).ok()?.to_json().ok(),
        "neoprefab" => crate::scene::prefab_to_json(&crate::scene::load_prefab(path).ok()?).ok(),
        "json" | "gltf" | "neomaterial" | "neophysicsmaterial" | "neoanim" | "obj" | "mtl"
        | "toml" | "txt" | "csv" | "xml" => std::fs::read_to_string(path).ok(),
        _ if is_script(&name) => std::fs::read_to_string(path).ok(),
        "h" | "hpp" | "glsl" | "frag" | "vert" | "fs" | "vs" | "comp" => {
            std::fs::read_to_string(path).ok()
        }
        _ => None,
    }
}

// ---- What a file names --------------------------------------------------------

/// Other files that a piece of text stands for.
#[derive(Debug, PartialEq)]
enum Link {
    /// The path of a file in the project.
    File(String),
    /// The start of the paths of several files.
    Start(String, Vec<String>),
    /// A file, by its place next to this one. That stays the same.
    Beside(String),
    /// Another package or plugin.
    Other(Family, String),
}

struct Project<'a> {
    files: &'a BTreeSet<String>,
    packages: Vec<String>,
    plugins: Vec<String>,
    /// The files that declare each C# class.
    classes: BTreeMap<String, String>,
}

impl Project<'_> {
    fn has(&self, path: &str) -> bool {
        self.files.contains(path)
    }

    /// The file or files that `text` names, if it is the path of any.
    fn path(&self, text: &str) -> Option<Link> {
        let path = text.strip_prefix("./").unwrap_or(text);
        if path.is_empty() || path.len() > 512 || path.starts_with('/') || path.contains('\\') {
            return None;
        }
        if let Some((family, name, _)) = split_path(path) {
            return Some(Link::Other(family, name.to_owned()));
        }
        if self.has(path) {
            return Some(Link::File(path.to_owned()));
        }
        // `scripts/health` for `scripts/health.luau`.
        if path.contains('/')
            && let Some(file) = ["luau", "lua", "rs", "c", "cpp"]
                .iter()
                .map(|extension| format!("{path}.{extension}"))
                .find(|file| self.has(file))
        {
            return Some(Link::File(file));
        }
        // `images/enemy_`, to which code adds the rest.
        let folder = folder_of(path);
        if folder.is_empty() || path.contains("..") {
            return None;
        }
        let started: Vec<_> = self
            .files
            .range(path.to_owned()..)
            .take_while(|file| file.starts_with(path))
            .take(MAX_STARTED + 1)
            .cloned()
            .collect();
        (!started.is_empty()).then(|| Link::Start(path.to_owned(), started))
    }

    fn beside(&self, from: &str, text: &str) -> Option<Link> {
        let path = join(folder_of(from), text)?;
        self.has(&path).then_some(Link::Beside(path))
    }

    /// The script that `require` or `import` in `from` loads.
    fn module(&self, from: &str, text: &str) -> Option<Link> {
        let folder = folder_of(from);
        let luau = matches!(extension(from), "luau" | "lua");
        // An `init.luau` stands for its folder.
        let init = luau && matches!(from.rsplit('/').next(), Some("init.luau" | "init.lua"));
        let (folders, text) = match text.strip_prefix("@self/") {
            Some(text) => (vec![folder], text),
            None if init => (vec![folder_of(folder), folder], text),
            None => (vec![folder], text),
        };
        for folder in folders {
            let Some(path) = join(folder, text) else {
                continue;
            };
            let found = [
                "",
                ".luau",
                ".lua",
                ".js",
                ".ts",
                ".json",
                "/init.luau",
                "/init.lua",
                "/index.js",
                "/index.ts",
            ]
            .iter()
            .map(|end| format!("{path}{end}"))
            .find(|path| self.has(path));
            if let Some(found) = found {
                return Some(Link::Beside(found));
            }
        }
        None
    }

    /// What a piece of text in a script stands for. `before` is the code in
    /// front of it.
    fn text(&self, from: &str, text: &str, before: &str) -> Option<Link> {
        let before = before.trim_end().trim_end_matches('(').trim_end();
        let word = before
            .rsplit(|c: char| {
                !(c.is_alphanumeric() || c == '_' || c == '.' || c == '>' || c == ':')
            })
            .next()
            .unwrap_or("");
        let lower = word.to_ascii_lowercase();
        for (family, names) in [
            (Family::Package, &self.packages),
            (Family::Plugin, &self.plugins),
        ] {
            let near = &before[before
                .char_indices()
                .rev()
                .take(48)
                .last()
                .map_or(0, |(at, _)| at)..];
            let name = text.split('/').next().unwrap_or(text);
            if names.iter().any(|known| known == name)
                && near.to_ascii_lowercase().contains(family.folder())
            {
                return Some(Link::Other(family, name.to_owned()));
            }
        }
        let dotted = text.starts_with('.') || text.starts_with("@self/");
        if matches!(lower.as_str(), "require" | "import" | "from") && dotted {
            return self.module(from, text);
        }
        self.path(text).or_else(|| {
            (text.contains('.') && !text.contains(['\n', '\\']))
                .then(|| self.beside(from, text))
                .flatten()
        })
    }
}

/// Calls `visit` for what a file names. It can return other text to put there.
/// Returns the new text of the file.
fn rewrite(
    project: &Project,
    from: &str,
    text: &str,
    visit: &mut dyn FnMut(&str, Link) -> Option<String>,
) -> Result<String, String> {
    match extension(from) {
        "neoscene" | "neoprefab" | "json" | "gltf" | "neomaterial" | "neophysicsmaterial"
        | "neoanim" => {
            let Ok(mut json) = serde_json::from_str::<Json>(text) else {
                return Ok(text.to_owned());
            };
            let beside_first = matches!(extension(from), "gltf" | "neomaterial");
            let mut changed = false;
            rewrite_json(&mut json, &mut |text| {
                let beside = || {
                    (text.contains('.') && !text.contains(':'))
                        .then(|| project.beside(from, text))
                        .flatten()
                };
                let link = if beside_first {
                    beside().or_else(|| project.path(text))
                } else {
                    project.path(text).or_else(beside)
                }?;
                // Whole paths only: "a/b" can also be a caption.
                if matches!(link, Link::Start(..)) {
                    return None;
                }
                let new = visit(text, link);
                changed |= new.is_some();
                new
            });
            if !changed {
                return Ok(text.to_owned());
            }
            serde_json::to_string_pretty(&json).map_err(|error| error.to_string())
        }
        "obj" | "mtl" => {
            for line in text.lines() {
                let line = line.trim();
                let Some((word, rest)) = line.split_once(char::is_whitespace) else {
                    continue;
                };
                let names = word == "mtllib"
                    || word.starts_with("map_")
                    || matches!(word, "bump" | "disp" | "norm" | "decal" | "refl");
                if names {
                    let rest = rest.trim();
                    let last = rest.rsplit(char::is_whitespace).next().unwrap_or(rest);
                    if let Some(link) = project
                        .beside(from, rest)
                        .or_else(|| project.beside(from, last))
                    {
                        visit(rest, link);
                    }
                }
            }
            Ok(text.to_owned())
        }
        _ if is_script(from) => {
            let mut out = String::new();
            let mut done = 0;
            for range in strings(from, text) {
                let link = project.text(from, &text[range.clone()], &text[..range.start - 1]);
                if let Some(new) = link.and_then(|link| visit(&text[range.clone()], link)) {
                    out += &text[done..range.start];
                    out += &new;
                    done = range.end;
                }
            }
            out += &text[done..];
            if extension(from) == "py" {
                out = rewrite_imports(project, from, &out, visit);
            }
            if extension(from) == "cs" {
                let words: BTreeSet<_> = text
                    .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .collect();
                for (class, file) in &project.classes {
                    if file != from && words.contains(class.as_str()) {
                        visit(class, Link::Beside(file.clone()));
                    }
                }
            }
            Ok(out)
        }
        _ => Ok(text.to_owned()),
    }
}

fn rewrite_json(json: &mut Json, new: &mut dyn FnMut(&str) -> Option<String>) {
    match json {
        Json::String(text) => {
            if let Some(changed) = new(text) {
                *text = changed;
            }
        }
        Json::Array(list) => list.iter_mut().for_each(|json| rewrite_json(json, new)),
        Json::Object(map) => map.values_mut().for_each(|json| rewrite_json(json, new)),
        _ => {}
    }
}

/// Where the contents of the strings in a script are. Comments are passed over.
fn strings(path: &str, text: &str) -> Vec<Range<usize>> {
    #[derive(PartialEq)]
    enum Like {
        Luau,
        Python,
        C,
    }
    let like = match extension(path) {
        "luau" | "lua" => Like::Luau,
        "py" => Like::Python,
        _ => Like::C,
    };
    let scripts = matches!(extension(path), "js" | "ts") || like != Like::C;
    let mut out = Vec::new();
    let mut at = 0;
    let find = |from: usize, what: &str| {
        text.get(from..)
            .and_then(|rest| rest.find(what))
            .map_or(text.len(), |place| from + place)
    };
    while let Some(first) = text[at..].chars().next() {
        let rest = &text[at..];
        let long = |rest: &str| -> Option<usize> {
            // `[[` or `[==[`
            let equals = rest
                .strip_prefix('[')?
                .bytes()
                .take_while(|b| *b == b'=')
                .count();
            (rest.as_bytes().get(equals + 1) == Some(&b'[')).then_some(equals)
        };
        if like == Like::Luau && rest.starts_with("--") {
            at = match long(&rest[2..]) {
                Some(equals) => find(at, &format!("]{}]", "=".repeat(equals))) + equals + 2,
                None => find(at, "\n"),
            };
        } else if like == Like::Luau
            && let Some(equals) = long(rest)
        {
            let end = find(at, &format!("]{}]", "=".repeat(equals)));
            out.push(at + equals + 2..end);
            at = end + equals + 2;
        } else if like == Like::Python && first == '#' || like == Like::C && rest.starts_with("//")
        {
            at = find(at, "\n");
        } else if like == Like::C && rest.starts_with("/*") {
            at = find(at + 2, "*/") + 2;
        } else if like == Like::Python && (rest.starts_with("\"\"\"") || rest.starts_with("'''")) {
            at = find(at + 3, &rest[..3]) + 3;
        } else if first == '"' || scripts && matches!(first, '\'' | '`') {
            let start = at + 1;
            let mut escaped = false;
            let end = text[start..].char_indices().find(|(_, c)| {
                let ends = !escaped && (*c == first || *c == '\n' && first != '`');
                escaped = !escaped && *c == '\\';
                ends
            });
            let end = end.map_or(text.len(), |(place, _)| start + place);
            out.push(start..end);
            at = end + 1;
        } else if first == '\'' {
            // A character, or a lifetime in Rust.
            let end = rest[1..]
                .char_indices()
                .take(8)
                .find(|(place, c)| *c == '\'' && !(rest[1..].starts_with('\\') && *place == 1));
            at += end.map_or(1, |(place, _)| place + 2);
        } else {
            at += first.len_utf8();
        }
        if at >= text.len() {
            break;
        }
    }
    out.retain(|range| range.start <= range.end && range.end <= text.len());
    out
}

/// Python finds modules from the project's folder, which a package is not. Its
/// imports become relative to the script.
fn rewrite_imports(
    project: &Project,
    from: &str,
    text: &str,
    visit: &mut dyn FnMut(&str, Link) -> Option<String>,
) -> String {
    let file_of = |module: &str| {
        let path = module.replace('.', "/");
        [format!("{path}.py"), format!("{path}/__init__.py")]
            .into_iter()
            .find(|path| project.has(path))
    };
    let is_folder = |module: &str| {
        let start = module.replace('.', "/") + "/";
        project
            .files
            .range(start.clone()..)
            .next()
            .is_some_and(|file| file.starts_with(&start))
    };
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let body = line.trim_start();
        let indent = &line[..line.len() - body.len()];
        let (code, ending) = body.split_at(body.trim_end().len());
        let mut new = None;
        if let Some((module, names)) = code
            .strip_prefix("from ")
            .and_then(|rest| rest.split_once(" import "))
        {
            let module = module.trim();
            let dots = module.len() - module.trim_start_matches('.').len();
            let (base, rest) = if dots > 0 {
                let mut folder = folder_of(from);
                for _ in 1..dots {
                    folder = folder_of(folder);
                }
                (folder.replace('/', "."), &module[dots..])
            } else {
                (String::new(), module)
            };
            let whole = match (base.is_empty(), rest.is_empty()) {
                (true, _) => rest.to_owned(),
                (_, true) => base,
                _ => format!("{base}.{rest}"),
            };
            let mut ours = false;
            if let Some(file) = file_of(&whole) {
                visit(module, Link::Beside(file));
                ours = true;
            }
            for name in names.trim_matches(['(', ')', ' ']).split(',') {
                let name = name.split_whitespace().next().unwrap_or("");
                let inner = if whole.is_empty() {
                    name.to_owned()
                } else {
                    format!("{whole}.{name}")
                };
                if let Some(file) = file_of(&inner).filter(|_| !name.is_empty()) {
                    visit(name, Link::Beside(file));
                    ours = true;
                }
            }
            if dots == 0
                && (ours || is_folder(module))
                && let Some(new_module) =
                    visit(module, Link::Start(module.replace('.', "/"), Vec::new()))
            {
                new = Some(format!("from {new_module} import {names}"));
            }
        } else if let Some(module) = code.strip_prefix("import ").map(str::trim)
            && !module.contains(',')
        {
            let (module, name) = match module.split_once(" as ") {
                Some((module, name)) => (module.trim(), Some(name.trim())),
                None => (module, None),
            };
            if let Some(file) = file_of(module) {
                visit(module, Link::Beside(file));
                let (parent, last) = module.rsplit_once('.').unwrap_or(("", module));
                let start = |module: &str| Link::Start(module.replace('.', "/"), Vec::new());
                if let Some(parent_module) = visit(parent, start(parent)) {
                    let mut line = format!("from {parent_module} import {last}");
                    match name {
                        Some(name) => line += &format!(" as {name}"),
                        // `import a.b` gives the script the name `a`.
                        None if !parent.is_empty() => {
                            let first = module.split('.').next().unwrap_or(module);
                            let top = visit("", start("")).unwrap_or_default();
                            line = format!("from {top} import {first}; {line} as _{last}");
                        }
                        None => {}
                    }
                    new = Some(line);
                }
            }
        }
        match new {
            Some(new) => {
                out += indent;
                out += &new;
                out += ending;
            }
            None => out += line,
        }
    }
    out
}

// ---- Finding and making ---------------------------------------------------------

/// Finds everything that the chosen files and folders need.
pub(crate) fn collect(root: &Path, chosen: &[String]) -> Result<Found, String> {
    let files = project_files(root);
    let installed = |family| -> Vec<String> {
        let (found, _) = find_all(root, family);
        found.into_iter().map(|found| found.manifest.name).collect()
    };
    let project = Project {
        files: &files,
        packages: installed(Family::Package),
        plugins: installed(Family::Plugin),
        classes: classes(root, &files),
    };
    let mut found = Found::default();
    let mut waiting = Vec::new();
    for path in chosen {
        let path = path.replace('\\', "/");
        let path = path.trim_start_matches("./").trim_end_matches('/');
        if split_path(&format!("{path}/")).is_some() || matches!(path, "packages" | "plugins") {
            return Err(format!(
                "{path} is a package or plugin already; choose files of the project"
            ));
        }
        let inside = format!("{path}/");
        let before = found.files.len();
        for file in &files {
            let whole = path.is_empty() || path == ".";
            if file == path || file.starts_with(&inside) || whole && split_path(file).is_none() {
                found.files.insert(file.clone(), None);
                waiting.push(file.clone());
            }
        }
        if found.files.len() == before {
            return Err(format!("there is nothing to put in a package at {path:?}"));
        }
    }
    let mut used_plugins = BTreeSet::new();
    let mut components = BTreeSet::new();
    let mut native = false;
    while let Some(file) = waiting.pop() {
        // Native code is compiled as a whole.
        if file.starts_with("native/") && !native {
            native = true;
            for other in files.iter().filter(|other| other.starts_with("native/")) {
                if !found.files.contains_key(other) {
                    found.files.insert(other.clone(), Some(file.clone()));
                    waiting.push(other.clone());
                }
            }
        }
        let Some(text) = text_of(&root.join(&file)) else {
            continue;
        };
        if matches!(extension(&file), "neoscene" | "neoprefab") {
            components.extend(component_names(&text));
        }
        let mut needed = Vec::new();
        rewrite(&project, &file, &text, &mut |text, link| {
            match link {
                Link::File(path) | Link::Beside(path) => needed.push(path),
                Link::Start(_, started) if started.len() > MAX_STARTED => {
                    found.warnings.push(format!(
                        "{file} uses paths that start with {text:?}, which are too many files to add; choose them yourself"
                    ));
                }
                Link::Start(_, started) => needed.extend(started),
                Link::Other(Family::Package, name) => {
                    found.dependencies.insert(name, String::new());
                }
                Link::Other(Family::Plugin, name) => {
                    used_plugins.insert(name);
                }
            }
            None
        })?;
        for path in needed {
            if !found.files.contains_key(&path) {
                found.files.insert(path.clone(), Some(file.clone()));
                waiting.push(path);
            }
        }
    }
    found.warnings.sort();
    found.warnings.dedup();
    for name in used_plugins {
        found.warnings.push(format!(
            "It uses the plugin {name}, which a package can't bring along; say so in its description"
        ));
    }
    if native {
        found.warnings.push(
            "All of the project's native code is in it, because it is compiled as a whole".into(),
        );
    }
    let (packages, _) = find_all(root, Family::Package);
    for (name, text) in &mut found.dependencies {
        if let Some(package) = packages
            .iter()
            .find(|package| package.manifest.name == *name)
        {
            let source = package
                .record
                .as_ref()
                .map(|record| record.source.as_str())
                .filter(|source| valid_repository(source))
                .unwrap_or(&package.manifest.repository);
            let at = if source.is_empty() { "" } else { "@" };
            *text = format!("{source}{at}^{}", package.manifest.version);
        }
    }
    let only_3d = components.iter().any(|name| name.ends_with("3D"))
        && !components.iter().any(|name| name.ends_with("2D"));
    if only_3d {
        found.kinds.push("3d".into());
    }
    if !native {
        found.base = common_folder(found.files.keys());
        // Python code that says `folder.module` everywhere needs the folder.
        let dotted = format!("import {}", found.base.replace('/', "."));
        let needs_folder = !found.base.is_empty()
            && found.files.keys().any(|file| {
                extension(file) == "py"
                    && text_of(&root.join(file)).is_some_and(|text| {
                        text.lines()
                            .any(|line| line.trim().starts_with(&dotted) && !line.contains(" as "))
                    })
            });
        if needs_folder {
            found.base.clear();
        }
    }
    Ok(found)
}

fn common_folder<'a>(mut files: impl Iterator<Item = &'a String>) -> String {
    let Some(first) = files.next() else {
        return String::new();
    };
    let mut base = folder_of(first).to_owned();
    for file in files {
        while !base.is_empty() && !file.starts_with(&format!("{base}/")) {
            base = folder_of(&base).to_owned();
        }
    }
    if base.is_empty() { base } else { base + "/" }
}

/// The core components in the JSON of a scene or prefab.
fn component_names(text: &str) -> BTreeSet<String> {
    fn walk(json: &Json, out: &mut BTreeSet<String>) {
        match json {
            Json::Array(list) => list.iter().for_each(|json| walk(json, out)),
            Json::Object(map) => {
                if map.get("kind").is_some_and(|kind| kind == "Core")
                    && let Some(name) = map.get("name").and_then(Json::as_str)
                {
                    out.insert(name.to_owned());
                }
                map.values().for_each(|json| walk(json, out));
            }
            _ => {}
        }
    }
    let mut out = BTreeSet::new();
    if let Ok(json) = serde_json::from_str(text) {
        walk(&json, &mut out);
    }
    out
}

/// Whether a prefab only works in 3D scenes.
pub(crate) fn is_3d(prefab: &Path) -> bool {
    let names = text_of(prefab)
        .map(|text| component_names(&text))
        .unwrap_or_default();
    names.iter().any(|name| name.ends_with("3D"))
}

fn classes(root: &Path, files: &BTreeSet<String>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for file in files {
        if extension(file) == "cs"
            && file != ProjectLanguage::CSharp.entry()
            && split_path(file).is_none()
            && let Ok(text) = std::fs::read_to_string(root.join(file))
        {
            for class in clashes::declared(&text) {
                let name = class.rsplit('.').next().unwrap_or(&class);
                out.insert(name.to_owned(), file.clone());
            }
        }
    }
    out
}

/// Makes the package. `main` and `icon` in the manifest are places in the
/// package, or paths in the project.
pub(crate) fn make(root: &Path, found: &Found, manifest: &Manifest) -> Result<Vec<u8>, String> {
    let staging = root
        .join(".neolove")
        .join(format!("package-{}", uuid::Uuid::new_v4()));
    let result = make_in(&staging, root, found, manifest);
    let _ = std::fs::remove_dir_all(&staging);
    result
}

fn make_in(
    staging: &Path,
    root: &Path,
    found: &Found,
    manifest: &Manifest,
) -> Result<Vec<u8>, String> {
    let family = Family::Package;
    let files = project_files(root);
    let project = Project {
        files: &files,
        packages: Vec::new(),
        plugins: Vec::new(),
        classes: BTreeMap::new(),
    };
    let mut manifest = manifest.clone();
    if manifest.dependencies.is_empty() {
        manifest.dependencies.clone_from(&found.dependencies);
    }
    // Next to a file with the same name as the package's own.
    if let Some(file) = found
        .files
        .keys()
        .find(|file| found.place(file) == family.manifest())
    {
        return Err(format!(
            "{file} has the name of the file that describes a package"
        ));
    }
    let in_package = |file: &str| format!("{}/{}/{file}", family.folder(), manifest.name);
    for file in found.files.keys() {
        let source = root.join(file);
        let place = found.place(file);
        let target = staging.join(place);
        let parent = target.parent().unwrap_or(staging);
        std::fs::create_dir_all(parent).map_err(at(parent))?;
        if let Some(text) = started_text(file, &source) {
            std::fs::write(&target, text).map_err(at(&target))?;
            continue;
        }
        let Some(text) = text_of(&source) else {
            std::fs::copy(&source, &target).map_err(at(&source))?;
            continue;
        };
        let new = rewrite(&project, file, &text, &mut |text, link| match link {
            Link::File(path) if found.files.contains_key(&path) => {
                // `scripts/health` stays without its extension.
                let cut = path.len() - text.trim_start_matches("./").len();
                let place = found.place(&path);
                let dot = if text.starts_with("./") { "./" } else { "" };
                Some(format!("{dot}{}", in_package(&place[..place.len() - cut])))
            }
            Link::Start(start, started) if started.is_empty() => {
                // The name of a Python module.
                let start = start.strip_prefix(found.base.trim_end_matches('/'))?;
                let depth = place.matches('/').count() + 1;
                Some(".".repeat(depth) + &start.trim_start_matches('/').replace('/', "."))
            }
            Link::Start(start, started)
                if start.starts_with(&found.base)
                    && started.iter().any(|file| found.files.contains_key(file)) =>
            {
                Some(in_package(found.place(&start)))
            }
            _ => None,
        })?;
        if new == text {
            std::fs::copy(&source, &target).map_err(at(&source))?;
            continue;
        }
        let bytes = match extension(file) {
            "neoscene" => crate::scene::Scene::from_json(&new)?.to_bytes()?,
            "neoprefab" => crate::scene::prefab_to_bytes(&crate::scene::prefab_from_json(&new)?)?,
            _ => new.into_bytes(),
        };
        std::fs::write(&target, bytes).map_err(at(&target))?;
    }
    if manifest.main.is_empty() && staging.join("native").is_dir() && found.scripts().is_empty() {
        manifest.main = super::NATIVE.into();
    }
    if !manifest.main.is_empty() && manifest.main != super::NATIVE {
        manifest.main = found.place(&manifest.main).to_owned();
        if !staging.join(&manifest.main).is_file() {
            return Err(format!("the package has no script {:?}", manifest.main));
        }
    }
    if !manifest.icon.is_empty() && !staging.join(&manifest.icon).is_file() {
        let source = root.join(&manifest.icon);
        let icon = format!("icon.{}", extension(&manifest.icon));
        std::fs::copy(&source, staging.join(&icon)).map_err(at(&source))?;
        manifest.icon = icon;
    }
    let readme = staging.join("README.md");
    if !readme.exists() {
        let text = format!("# {}\n\n{}\n", manifest.title(), manifest.description);
        std::fs::write(&readme, text).map_err(at(&readme))?;
    }
    write_manifest(staging, family, &manifest)?;
    // Before the native code is compiled, which takes long.
    Manifest::read(staging, family)?;
    build(staging)?;
    pack(staging, family)
}

/// What the start file of a native project becomes. In a package it must not
/// open the project's scene.
fn started_text(file: &str, source: &Path) -> Option<String> {
    let language = [
        ProjectLanguage::Rust,
        ProjectLanguage::C,
        ProjectLanguage::Cpp,
    ]
    .into_iter()
    .find(|language| language.entry() == file)?;
    let text = std::fs::read_to_string(source).ok()?;
    if !text.starts_with("// Generated by the NeoLOVE visual editor") {
        return None;
    }
    Some(match language {
        ProjectLanguage::Rust => "pub fn start() -> neolove::Result<()> {\n    Ok(())\n}\n".into(),
        ProjectLanguage::C => "void game_start(void *user) {\n    (void)user;\n}\n".into(),
        _ => "extern \"C\" void game_start(void *user) {\n    (void)user;\n}\n".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_are_found_in_every_language() {
        for (path, text, expected) in [
            (
                "a.luau",
                "-- don't\nlocal a = 'x' .. \"y\" --[[ 'no'\n]] .. [[z]] .. `w`",
                &["x", "y", "z", "w"][..],
            ),
            (
                "a.py",
                "# don't\na = 'x' + \"y\\\"z\"\n'''\n\"no\"\n'''\n",
                &["x", "y\\\"z"],
            ),
            ("a.js", "// don't\n/* 'no' */ f('x', `y`)", &["x", "y"]),
            ("a.cs", "var a = '\"'; var b = \"x\"; // \"no\"", &["x"]),
            ("a.rs", "fn a<'a>(b: &'a str) { c(\"x\", '\\'') }", &["x"]),
            ("a.luau", "local a = '", &[""]),
        ] {
            let found: Vec<_> = strings(path, text)
                .into_iter()
                .map(|range| &text[range])
                .collect();
            assert_eq!(found, expected, "{path}: {text}");
        }
    }
}

//! `neolove lsp`: a language server for what only NeoLOVE knows.
//!
//! Each language already has a server that knows its syntax and, through the
//! declarations in `types/` or `native/sdk`, the engine's functions. This one
//! runs next to it and knows the project: its scenes, prefabs, assets, tags,
//! entities and input actions. It completes and checks their names inside
//! strings, in all of the project languages.
//!
//! It speaks the Language Server Protocol over standard input and output, so it
//! works in every editor that does. `editors/vscode` is the VS Code extension.
mod index;
mod queries;
mod strings;

use index::{Document, Found, Kind, Project};
use queries::{Field, Queries, is_core, is_top, same_component};
use crate::scene::Component;
use serde_json::{Value as Json, json};
use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use strings::{Literal, Syntax};

const MAX_MESSAGE: usize = 64 * 1024 * 1024;

// ---- Files and positions -----------------------------------------------------

fn path_of(uri: &str) -> Option<PathBuf> {
    let path = uri.strip_prefix("file://")?;
    let mut bytes = Vec::with_capacity(path.len());
    let mut rest = path.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        rest = after;
        if byte == b'%'
            && let Some(code) = after.get(..2).and_then(|code| std::str::from_utf8(code).ok())
            && let Ok(code) = u8::from_str_radix(code, 16)
        {
            bytes.push(code);
            rest = &after[2..];
        } else {
            bytes.push(byte);
        }
    }
    let path = String::from_utf8(bytes).ok()?;
    // `/c:/games` on Windows.
    #[cfg(windows)]
    let path = {
        let mut path = path.trim_start_matches('/').to_owned();
        if let Some(drive) = path.get_mut(..1) {
            drive.make_ascii_uppercase();
        }
        path
    };
    Some(PathBuf::from(path))
}

fn uri_of(path: &Path) -> String {
    let path = path.to_string_lossy().replace('\\', "/");
    let mut uri = String::from(if path.starts_with('/') { "file://" } else { "file:///" });
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            uri.push(byte as char);
        } else {
            let _ = write!(uri, "%{byte:02X}");
        }
    }
    uri
}

/// Where a byte of `text` is, counted in lines and UTF-16 units.
fn position(text: &str, offset: usize) -> Json {
    let before = &text[..offset];
    let line = before.rfind('\n').map_or(0, |at| at + 1);
    json!({
        "line": before.matches('\n').count(),
        "character": before[line..].encode_utf16().count(),
    })
}

fn range(text: &str, range: &Range<usize>) -> Json {
    json!({ "start": position(text, range.start), "end": position(text, range.end) })
}

fn offset(text: &str, position: &Json) -> Option<usize> {
    let line = position.get("line")?.as_u64()?;
    let character = position.get("character")?.as_u64()?;
    let mut start = 0;
    for _ in 0..line {
        start += text[start..].find('\n')? + 1;
    }
    let mut units = 0;
    for (at, letter) in text[start..].char_indices() {
        if units >= character || letter == '\n' {
            return Some(start + at);
        }
        units += letter.len_utf16() as u64;
    }
    Some(text.len())
}

/// A place in a file that isn't text, such as a scene.
fn whole_file(path: &Path) -> Json {
    let start = json!({ "line": 0, "character": 0 });
    json!({ "uri": uri_of(path), "range": { "start": start, "end": start } })
}

fn plural(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

// ---- The server --------------------------------------------------------------

struct Open {
    path: PathBuf,
    text: String,
}

/// The string at a position in an open file, and what it names.
struct Target<'a> {
    project: &'a Project,
    open: &'a Open,
    literal: Literal,
    kind: Kind,
    /// Where the position is.
    offset: usize,
}

impl Target<'_> {
    fn name(&self) -> &str {
        &self.open.text[self.literal.range.clone()]
    }
}

#[derive(Default)]
struct Server {
    projects: Vec<Project>,
    open: HashMap<String, Open>,
    /// Open files whose problems have to be looked for again.
    unchecked: BTreeSet<String>,
    /// Files other than open ones that problems were reported for.
    reported: BTreeSet<String>,
    /// Bring the declarations of a project up to date when it is opened.
    set_up: bool,
    /// The editor only tells about changed files if it is asked to.
    asks_to_watch: bool,
    outgoing: Vec<Json>,
    stopping: bool,
}

impl Server {
    fn notify(&mut self, method: &str, params: Json) {
        self.outgoing.push(json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    fn log(&mut self, message: &str) {
        self.notify("window/logMessage", json!({ "type": 3, "message": message }));
    }

    fn add_project(&mut self, root: &Path) {
        let root = root.to_path_buf();
        if self.projects.iter().any(|project| project.root == root) {
            return;
        }
        if self.set_up {
            match crate::handle_api_command(root.to_str()) {
                Ok(_) => {}
                Err(error) => self.log(&format!("Could not set up {}: {error}", root.display())),
            }
        }
        let project = Project::new(root);
        self.log(&format!(
            "{}: {}, {}",
            project.root.display(),
            plural(project.names(Kind::Scene).len(), "scene", "scenes"),
            plural(project.names(Kind::Prefab).len(), "prefab", "prefabs"),
        ));
        self.projects.push(project);
        self.projects_changed();
    }

    /// The projects in an opened folder, which may hold several.
    fn add_folder(&mut self, folder: &Path) {
        let mut folders = vec![(folder.to_path_buf(), 0)];
        while let Some((folder, depth)) = folders.pop() {
            if folder.join("neolove.toml").is_file() {
                self.add_project(&folder);
                continue;
            }
            let Ok(entries) = std::fs::read_dir(&folder) else { continue };
            for entry in entries.flatten() {
                let hidden = entry.file_name().to_string_lossy().starts_with('.');
                if depth < 2 && !hidden && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    folders.push((entry.path(), depth + 1));
                }
            }
        }
    }

    fn project_of(&self, path: &Path) -> Option<&Project> {
        self.projects
            .iter()
            .filter(|project| path.starts_with(&project.root))
            .max_by_key(|project| project.root.as_os_str().len())
    }

    /// Takes the text of an open file, which may not be saved yet.
    fn read_open(&mut self, uri: &str) {
        let Some(open) = self.open.get(uri) else { return };
        let project = self
            .projects
            .iter_mut()
            .filter(|project| open.path.starts_with(&project.root))
            .max_by_key(|project| project.root.as_os_str().len());
        if let Some(project) = project
            && let Some(path) = project.relative(&open.path)
            && let Some(syntax) = Syntax::of(&path)
            && project.files.contains_key(&path)
        {
            project.scripts.insert(path, index::read_script(&open.text, syntax));
        }
        self.unchecked.insert(uri.to_owned());
    }

    fn refresh(&mut self) {
        let mut changed = false;
        for project in &mut self.projects {
            changed |= project.refresh();
        }
        if changed {
            self.projects_changed();
        }
    }

    fn projects_changed(&mut self) {
        let open: Vec<String> = self.open.keys().cloned().collect();
        for uri in open {
            self.read_open(&uri);
        }
        self.check_documents();
        self.notify("neolove/projectChanged", Json::Null);
    }

    // ---- Problems ------------------------------------------------------------

    fn check_open(&mut self) {
        for uri in std::mem::take(&mut self.unchecked) {
            if let Some(open) = self.open.get(&uri) {
                let problems = self.problems(open);
                self.notify("textDocument/publishDiagnostics", json!({ "uri": uri, "diagnostics": problems }));
            }
        }
    }

    fn problems(&self, open: &Open) -> Vec<Json> {
        let mut problems = Vec::new();
        let Some(project) = self.project_of(&open.path) else { return problems };
        let Some(path) = project.relative(&open.path) else { return problems };
        let Some(syntax) = Syntax::of(&path) else { return problems };
        let queries = Queries::new(project, &path, &open.text, syntax);
        let mut report = |place: &Range<usize>, severity: u32, message: String, meant: Option<String>| {
            problems.push(json!({
                "range": range(&open.text, place),
                "severity": severity,
                "source": "NeoLOVE",
                "message": message,
                "data": { "meant": meant },
            }));
        };
        for literal in strings::scan(&open.text, syntax) {
            if literal.partial || !literal.closed {
                continue;
            }
            let Some(kind) = index::kind_of(&literal, syntax) else { continue };
            // New projects name an icon and a scene before there are any.
            if syntax == Syntax::Toml && kind.is_file() && (kind != Kind::Scene || project.names(kind).is_empty()) {
                continue;
            }
            let name = &open.text[literal.range.clone()];
            // These may be made while the game runs, so they are no errors.
            if let Some((message, meant)) = problem(project, kind, name) {
                report(&literal.range, 2, message, meant);
            } else if let Some((severity, message, meant)) = scene_problem(project, &queries, kind, name, &literal.range) {
                report(&literal.range, severity, message, meant);
            }
        }
        if syntax == Syntax::Toml {
            return problems;
        }
        for (component, place) in queries.members() {
            let name = &open.text[place.clone()];
            let fields = queries.fields(&component, true);
            if fields.iter().any(|field| field.name == name) {
                continue;
            }
            let meant = index::closest(name, fields.iter().map(|field| field.name.as_str()));
            // A script may set whatever it likes on a component of its own.
            if is_core(&component) || meant.is_some() {
                let component = queries::script_stem(&component);
                report(&place, 2, format!("{component} has no property \"{name}\"."), meant);
            }
        }
        problems
    }

    /// Scenes and prefabs are binary, so their problems are at their first line.
    fn check_documents(&mut self) {
        let mut reports: Vec<(String, Vec<Json>)> = Vec::new();
        for project in &self.projects {
            for (path, document) in &project.documents {
                let messages = document_problems(project, document);
                if !messages.is_empty() {
                    let start = json!({ "line": 0, "character": 0 });
                    let problems = messages
                        .into_iter()
                        .map(|(severity, message)| {
                            json!({
                                "range": { "start": start, "end": start },
                                "severity": severity,
                                "source": "NeoLOVE",
                                "message": message,
                            })
                        })
                        .collect();
                    reports.push((uri_of(&project.root.join(path)), problems));
                }
            }
        }
        let now: BTreeSet<String> = reports.iter().map(|(uri, _)| uri.clone()).collect();
        for gone in std::mem::replace(&mut self.reported, now.clone()).difference(&now) {
            reports.push((gone.clone(), Vec::new()));
        }
        for (uri, problems) in reports {
            self.notify("textDocument/publishDiagnostics", json!({ "uri": uri, "diagnostics": problems }));
        }
    }

    // ---- Requests ------------------------------------------------------------

    fn target(&self, params: &Json) -> Option<Target<'_>> {
        let open = self.open.get(params["textDocument"]["uri"].as_str()?)?;
        let project = self.project_of(&open.path)?;
        let syntax = Syntax::of(&project.relative(&open.path)?)?;
        let offset = offset(&open.text, &params["position"])?;
        let literal = strings::scan(&open.text, syntax)
            .into_iter()
            .find(|literal| (literal.range.start..=literal.range.end).contains(&offset))?;
        let kind = index::kind_of(&literal, syntax)?;
        Some(Target { project, open, literal, kind, offset })
    }

    /// The script that `params` is about, ready for questions about the scene.
    fn script(&self, params: &Json) -> Option<(&Project, &Open, Syntax, String, usize)> {
        let open = self.open.get(params["textDocument"]["uri"].as_str()?)?;
        let project = self.project_of(&open.path)?;
        let path = project.relative(&open.path)?;
        let syntax = Syntax::of(&path).filter(|syntax| *syntax != Syntax::Toml)?;
        Some((project, open, syntax, path, offset(&open.text, &params["position"])?))
    }

    /// The component whose property is at the position, and where its name is.
    fn member(&self, params: &Json, whole: bool) -> Option<(String, Range<usize>, Vec<Field>, bool)> {
        let (project, open, syntax, path, at) = self.script(params)?;
        let queries = Queries::new(project, &path, &open.text, syntax);
        let inside = strings::scan(&open.text, syntax)
            .into_iter()
            .find(|literal| (literal.range.start..=literal.range.end).contains(&at));
        if let Some(literal) = inside {
            let component = queries.member_in_string(literal.range.start)?;
            let end = if literal.closed || whole { literal.range.end } else { at };
            let fields = queries.fields(&component, false);
            return Some((component, literal.range.start..end, fields, true));
        }
        let end = at + open.text[at..].bytes().position(|byte| !strings::is_word(byte)).unwrap_or(0);
        let (component, range) = queries.member_at(end)?;
        let fields = queries.fields(&component, whole);
        Some((component, range, fields, false))
    }

    /// The properties of `door:GetComponent("Sprite2D")`.
    fn complete_member(&self, params: &Json) -> Option<Json> {
        let (component, replaced, fields, in_string) = self.member(params, false)?;
        let (_, open, syntax, _, _) = self.script(params)?;
        let methods = open.text[..replaced.start].ends_with(':');
        let replaced = range(&open.text, &replaced);
        let items: Vec<Json> = fields
            .iter()
            .filter(|field| {
                let method = field.is_method() || field.kind == "function";
                if in_string { !method } else { syntax != Syntax::Luau || method == methods }
            })
            .map(|field| {
                let method = field.is_method() || field.kind == "function";
                json!({
                    "label": field.name,
                    "kind": if method { 2 } else { 10 },
                    "detail": format!("{} · {component}", field.kind),
                    "documentation": { "kind": "markdown", "value": field.note },
                    "filterText": field.name,
                    "sortText": format!(" {}", field.name),
                    "textEdit": { "range": replaced, "newText": field.name },
                })
            })
            .collect();
        Some(json!({ "isIncomplete": false, "items": items }))
    }

    /// Names in the scene that fit exactly here, with what they are:
    /// the children of an entity, or the components on it.
    fn fitting(&self, target: &Target, syntax: Syntax) -> HashMap<String, String> {
        let mut fitting = HashMap::new();
        let Some(path) = target.project.relative(&target.open.path) else { return fitting };
        let queries = Queries::new(target.project, &path, &target.open.text, syntax);
        let inside = target.literal.range.start;
        match target.kind {
            Kind::Entity => {
                for (file, entity) in queries.choices_of_child(inside).unwrap_or_default() {
                    let components: Vec<&str> = entity.components.iter().map(component_name).collect();
                    let components = if components.is_empty() { String::new() } else { format!(": {}", components.join(", ")) };
                    fitting.entry(entity.name.clone()).or_insert_with(|| format!("{file}{components}"));
                }
            }
            Kind::Component => {
                for (component, entity) in queries.choices_of_component(inside).unwrap_or_default() {
                    fitting.insert(component, format!("on {entity}"));
                }
            }
            _ => {}
        }
        fitting
    }

    fn completion(&self, params: &Json) -> Option<Json> {
        let Some(target) = self.target(params) else { return self.complete_member(params) };
        let syntax = Syntax::of(&target.project.relative(&target.open.path)?)?;
        let fitting = self.fitting(&target, syntax);
        let Target { project, open, literal, kind, offset } = &target;
        // Without its second quote, the rest of the line isn't part of the string.
        let end = if literal.closed { literal.range.end } else { *offset };
        let replaced = range(&open.text, &(literal.range.start..end));
        let typed = &open.text[literal.range.start..*offset];
        let here = target.name();
        let mut names = project.names(*kind);
        // The name being typed is in the project by now, too.
        if !kind.is_file() && !typed.is_empty() && !matches!(kind, Kind::Choice(_)) {
            let elsewhere = project.uses(*kind).filter(|(_, one)| one.name == here).count() > 1
                || project.documents.values().any(|document| {
                    document.tags().any(|(_, tag)| tag == here)
                        || document.entities.iter().any(|entity| entity.name == here)
                })
                || !matches!(kind, Kind::Tag | Kind::Entity | Kind::Action);
            if !elsewhere {
                names.remove(here);
            }
        }
        names.extend(fitting.keys().map(String::as_str));
        let items: Vec<Json> = names
            .into_iter()
            .map(|name| {
                let icon = match kind {
                    Kind::Component => 7,
                    Kind::Key | Kind::MouseButton | Kind::Binding | Kind::Choice(_) => 20,
                    _ if kind.is_file() => 17,
                    _ => 18,
                };
                let mut item = json!({
                    "label": name,
                    "kind": icon,
                    "detail": fitting.get(name).map_or(kind.label(), String::as_str),
                    // First what is really there.
                    "sortText": format!("{}{name}", if fitting.contains_key(name) { " " } else { " ~" }),
                    "filterText": name,
                    "textEdit": { "range": replaced, "newText": name },
                });
                if kind.is_file()
                    && let Some(text) = describe(project, *kind, name)
                {
                    item["documentation"] = json!({ "kind": "markdown", "value": text });
                }
                item
            })
            .collect();
        Some(json!({ "isIncomplete": false, "items": items }))
    }

    fn hover(&self, params: &Json) -> Option<Json> {
        let Some(target) = self.target(params) else {
            let (component, place, fields, _) = self.member(params, true)?;
            let (_, open, ..) = self.script(params)?;
            let field = fields.iter().find(|field| field.name == open.text[place.clone()])?;
            let text = format!("```luau\n{component}.{}: {}\n```\n{}", field.name, field.kind, field.note);
            return Some(json!({
                "contents": { "kind": "markdown", "value": text },
                "range": range(&open.text, &place),
            }));
        };
        let text = describe(target.project, target.kind, target.name())?;
        Some(json!({
            "contents": { "kind": "markdown", "value": text },
            "range": range(&target.open.text, &target.literal.range),
        }))
    }

    fn definition(&self, params: &Json) -> Option<Json> {
        let target = self.target(params)?;
        let project = target.project;
        if target.kind.is_file() {
            return match project.find(target.kind, target.name()) {
                Found::File(file) | Found::OtherCase(file) => Some(whole_file(&project.root.join(file))),
                _ => None,
            };
        }
        let mut places = in_documents(project, target.kind, target.name());
        // An action is defined where it is bound.
        if target.kind == Kind::Action {
            places.extend(self.in_scripts(project, target.kind, target.name()));
        }
        (!places.is_empty()).then(|| json!(places))
    }

    fn references(&self, params: &Json) -> Option<Json> {
        let target = self.target(params)?;
        let (project, kind) = (target.project, target.kind);
        let name = target.name();
        let mut places = in_documents(project, kind, name);
        places.extend(self.in_scripts(project, kind, name));
        Some(json!(places))
    }

    /// The uses of a name in all scripts of the project.
    fn in_scripts(&self, project: &Project, kind: Kind, name: &str) -> Vec<Json> {
        let file = |name: &str| match project.find(kind, name) {
            Found::File(file) | Found::OtherCase(file) => file,
            _ => name.to_owned(),
        };
        let wanted = if kind.is_file() { file(name) } else { name.to_owned() };
        let mut places = Vec::new();
        for (path, script) in &project.scripts {
            let uses: Vec<_> = script
                .uses
                .iter()
                .filter(|one| one.kind == kind && (one.name == name || kind.is_file() && file(&one.name) == wanted))
                .collect();
            if uses.is_empty() {
                continue;
            }
            let full = project.root.join(path);
            let open = self.open.values().find(|open| open.path == full).map(|open| open.text.clone());
            let Some(text) = open.or_else(|| std::fs::read_to_string(&full).ok()) else { continue };
            for one in uses {
                // The file may have changed since it was read.
                if text.get(one.range.clone()) == Some(one.name.as_str()) {
                    places.push(json!({ "uri": uri_of(&full), "range": range(&text, &one.range) }));
                }
            }
        }
        places
    }

    fn code_actions(&self, params: &Json) -> Option<Json> {
        let uri = params["textDocument"]["uri"].as_str()?;
        let actions: Vec<Json> = params["context"]["diagnostics"]
            .as_array()?
            .iter()
            .filter_map(|problem| {
                let meant = problem["data"]["meant"].as_str()?;
                Some(json!({
                    "title": format!("Change to \"{meant}\""),
                    "kind": "quickfix",
                    "isPreferred": true,
                    "diagnostics": [problem],
                    "edit": { "changes": { uri: [{ "range": problem["range"], "newText": meant }] } },
                }))
            })
            .collect();
        Some(json!(actions))
    }

    fn symbols(&self, params: &Json) -> Json {
        const MOST: usize = 1000;
        let query = params["query"].as_str().unwrap_or("").to_lowercase();
        // As in the editor's own search, letters may be left out.
        let matches = |name: &str| {
            let mut name = name.chars().flat_map(char::to_lowercase);
            query.chars().all(|wanted| name.any(|letter| letter == wanted))
        };
        let mut symbols = Vec::new();
        for project in &self.projects {
            for (path, document) in &project.documents {
                let place = whole_file(&project.root.join(path));
                let mut add = |name: &str, kind: u32, container: &str| {
                    if matches(name) && symbols.len() < MOST {
                        symbols.push(json!({
                            "name": name, "kind": kind, "containerName": container, "location": place,
                        }));
                    }
                };
                add(path, 1, if Kind::Scene.accepts(path) { "scene" } else { "prefab" });
                for entity in &document.entities {
                    add(&entity.name, 19, path);
                }
            }
        }
        json!(symbols)
    }

    /// Everything for the extension's list of scenes and prefabs.
    fn contents(&self) -> Json {
        let projects: Vec<Json> = self
            .projects
            .iter()
            .map(|project| {
                let documents: Vec<Json> = project
                    .documents
                    .iter()
                    .map(|(path, document)| {
                        let entities: Vec<Json> = document
                            .entities
                            .iter()
                            .map(|entity| {
                                let components: Vec<Json> = entity
                                    .components
                                    .iter()
                                    .map(|component| match component {
                                        Component::Core { name, .. } => json!({ "name": name }),
                                        Component::Script { path, .. } => json!({
                                            "name": component_name(component),
                                            "script": match project.find(Kind::Script, path) {
                                                Found::File(file) | Found::OtherCase(file) => {
                                                    Some(uri_of(&project.root.join(file)))
                                                }
                                                _ => None,
                                            },
                                        }),
                                    })
                                    .collect();
                                json!({
                                    "id": entity.id,
                                    "name": entity.name,
                                    "parent": entity.parent,
                                    "enabled": entity.enabled,
                                    "prefab": entity.prefab_source,
                                    "components": components,
                                })
                            })
                            .collect();
                        json!({
                            "path": path,
                            "uri": uri_of(&project.root.join(path)),
                            "kind": if Kind::Scene.accepts(path) { "scene" } else { "prefab" },
                            "error": document.error,
                            "entities": entities,
                        })
                    })
                    .collect();
                json!({
                    "root": project.root.to_string_lossy(),
                    "name": project.root.file_name().unwrap_or_default().to_string_lossy(),
                    "documents": documents,
                })
            })
            .collect();
        json!(projects)
    }

    fn initialize(&mut self, params: &Json) -> Json {
        self.set_up = params["initializationOptions"]["setUpProjects"] == true;
        self.asks_to_watch =
            params["capabilities"]["workspace"]["didChangeWatchedFiles"]["dynamicRegistration"] == true;
        let folders = params["workspaceFolders"].as_array().cloned().unwrap_or_default();
        let mut folders: Vec<PathBuf> =
            folders.iter().filter_map(|folder| path_of(folder["uri"].as_str()?)).collect();
        if folders.is_empty() {
            folders.extend(params["rootUri"].as_str().and_then(path_of));
        }
        for folder in folders {
            self.add_folder(&folder);
        }
        json!({
            // For the VS Code extension, which may be older than the engine.
            "neolove": { "extension": crate::vscode::build() },
            "serverInfo": { "name": "NeoLOVE", "version": env!("CARGO_PKG_VERSION") },
            "capabilities": {
                "positionEncoding": "utf-16",
                "textDocumentSync": { "openClose": true, "change": 1, "save": true },
                "completionProvider": { "triggerCharacters": ["\"", "'", "`", "/", ".", ":"] },
                "hoverProvider": true,
                "definitionProvider": true,
                "referencesProvider": true,
                "codeActionProvider": { "codeActionKinds": ["quickfix"] },
                "workspaceSymbolProvider": true,
                "workspace": { "workspaceFolders": { "supported": true, "changeNotifications": true } },
            },
        })
    }

    fn request(&mut self, method: &str, params: &Json) -> Option<Json> {
        Some(match method {
            "initialize" => self.initialize(params),
            "shutdown" => Json::Null,
            "textDocument/completion" => self.completion(params).unwrap_or(Json::Null),
            "textDocument/hover" => self.hover(params).unwrap_or(Json::Null),
            "textDocument/definition" => self.definition(params).unwrap_or(Json::Null),
            "textDocument/references" => self.references(params).unwrap_or(Json::Null),
            "textDocument/codeAction" => self.code_actions(params).unwrap_or(Json::Null),
            "workspace/symbol" => self.symbols(params),
            "neolove/project" => self.contents(),
            _ => return None,
        })
    }

    fn notification(&mut self, method: &str, params: &Json) {
        let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
        match method {
            "initialized" if self.asks_to_watch => self.outgoing.push(json!({
                "jsonrpc": "2.0",
                "id": "watch",
                "method": "client/registerCapability",
                "params": { "registrations": [{
                    "id": "watch",
                    "method": "workspace/didChangeWatchedFiles",
                    "registerOptions": { "watchers": [{ "globPattern": "**/*" }] },
                }] },
            })),
            "textDocument/didOpen" => {
                let Some(path) = path_of(uri) else { return };
                let text = params["textDocument"]["text"].as_str().unwrap_or_default().to_owned();
                // A file of a project whose folder isn't open.
                if self.project_of(&path).is_none()
                    && let Some(root) = path.ancestors().skip(1).find(|folder| folder.join("neolove.toml").is_file())
                {
                    self.add_project(root);
                }
                self.open.insert(uri.to_owned(), Open { path, text });
                self.read_open(uri);
            }
            "textDocument/didChange" => {
                let text = params["contentChanges"].as_array().and_then(|changes| changes.last()?["text"].as_str());
                if let (Some(open), Some(text)) = (self.open.get_mut(uri), text) {
                    open.text = text.to_owned();
                    self.read_open(uri);
                }
            }
            "textDocument/didClose" => {
                self.open.remove(uri);
                self.notify("textDocument/publishDiagnostics", json!({ "uri": uri, "diagnostics": [] }));
            }
            "textDocument/didSave" | "workspace/didChangeWatchedFiles" => self.refresh(),
            "workspace/didChangeWorkspaceFolders" => {
                let folders = |key: &str| -> Vec<PathBuf> {
                    let folders = params["event"][key].as_array().cloned().unwrap_or_default();
                    folders.iter().filter_map(|folder| path_of(folder["uri"].as_str()?)).collect()
                };
                let removed = folders("removed");
                self.projects.retain(|project| !removed.iter().any(|folder| project.root.starts_with(folder)));
                for folder in folders("added") {
                    self.add_folder(&folder);
                }
                self.projects_changed();
            }
            "exit" => self.stopping = true,
            _ => {}
        }
    }

    fn handle(&mut self, message: &Json) {
        let Some(method) = message["method"].as_str() else { return };
        let Some(id) = message.get("id") else {
            return self.notification(method, &message["params"]);
        };
        let mut answer = json!({ "jsonrpc": "2.0", "id": id });
        match self.request(method, &message["params"]) {
            Some(result) => answer["result"] = result,
            None => answer["error"] = json!({ "code": -32601, "message": format!("{method} is not supported") }),
        }
        // Before the messages that were caused by it, since nothing may come
        // in front of the answer to `initialize`.
        self.outgoing.insert(0, answer);
    }
}

/// What is wrong with a name in a script, and what was probably meant.
fn problem(project: &Project, kind: Kind, name: &str) -> Option<(String, Option<String>)> {
    if name.is_empty() {
        return None;
    }
    let label = kind.label();
    if kind.is_file() {
        // Prefabs can go by a name that a script gave them.
        if kind == Kind::Prefab && !kind.accepts(name) {
            return None;
        }
        return match project.find(kind, name) {
            Found::File(_) | Found::Elsewhere => None,
            Found::OtherCase(file) => Some((
                format!("The file is called \"{file}\". Capital letters matter on Linux, Android and the web."),
                // Keep out the `assets/` that was left out.
                Some(file.get(file.len().saturating_sub(name.len())..).unwrap_or(&file).to_owned()),
            )),
            Found::Missing => Some((format!("This project has no {label} \"{name}\"."), project.closest(kind, name))),
        };
    }
    if matches!(kind, Kind::Key) {
        let known = crate::input_actions::KEYS.contains(&crate::user_input::normalize_name(name).as_str());
        return (!known).then(|| (format!("There is no key \"{name}\"."), project.closest(kind, name)));
    }
    if let Kind::Choice(choices) = kind {
        // `kind` and `icon` are words that other tables may use as well.
        let short = ["c#", "js", "ts", "rs", "c++", "cxx"].contains(&name);
        return (!choices.contains(&name) && !short)
            .then(|| (format!("This can be {}.", choices.join(", ")), project.closest(kind, name)));
    }
    if kind == Kind::Action {
        // Without any, the names may come from somewhere else, such as a list.
        let bound: Vec<&str> =
            project.uses(kind).filter(|(_, one)| one.defines).map(|(_, one)| one.name.as_str()).collect();
        return (!bound.is_empty() && !bound.contains(&name)).then(|| {
            let meant = project.closest(kind, name).filter(|meant| bound.contains(&meant.as_str()));
            (format!("No script binds an action \"{name}\"."), meant)
        });
    }
    None
}

/// What is wrong with a question to the scene, such as `FindFirstChild("Dor")`.
fn scene_problem(
    project: &Project,
    queries: &Queries,
    kind: Kind,
    name: &str,
    place: &Range<usize>,
) -> Option<(u32, String, Option<String>)> {
    let scripts = project.scripts.values();
    match kind {
        Kind::Component => {
            let known = is_core(name) || project.scripts_called(name).next().is_some();
            if name.trim().is_empty() || project.is_named(name) {
                return None;
            }
            if !known {
                let meant = project.closest(kind, name);
                return Some((2, format!("There is no component \"{name}\"."), meant));
            }
            let there = queries.choices_of_component(place.start)?;
            // Scripts can attach it while the game runs.
            let attached = scripts.into_iter().any(|script| {
                script.attaches.iter().any(|other| is_core_written(other, name) || !is_core(name) && !is_any_core(other))
            });
            if attached || there.keys().any(|other| other == name || same_component(other, name)) {
                return None;
            }
            let on: BTreeSet<&str> = there.values().map(String::as_str).collect();
            let on = on.into_iter().collect::<Vec<_>>().join("\", \"");
            Some((3, format!("\"{on}\" has no component \"{name}\"."), None))
        }
        Kind::Entity => {
            // Without a scene, or with names that scripts put together, nothing is certain.
            if name.is_empty() || project.documents.is_empty() || project.is_named(name) {
                return None;
            }
            let children = queries.choices_of_child(place.start);
            let is_child = |children: &Vec<(&str, &crate::scene::Entity)>| children.iter().any(|(_, entity)| entity.name == name);
            if children.as_ref().is_some_and(is_child) {
                return None;
            }
            let made_up = scripts.into_iter().any(|script| script.names_entities);
            let exists = project
                .documents
                .values()
                .any(|document| document.entities.iter().any(|entity| entity.name == name));
            // Prefabs and entities from scripts can end up anywhere.
            let placed = project.documents.iter().any(|(path, document)| {
                Kind::Prefab.accepts(path)
                    && document.entities.iter().any(|entity| entity.name == name && is_top(document, entity))
            }) || project.uses(kind).any(|(_, one)| one.name == name && one.defines);
            if placed {
                return None;
            }
            let near = children.as_ref().and_then(|children| {
                index::closest(name, children.iter().map(|(_, entity)| entity.name.as_str()))
            });
            if !exists {
                let meant = near.or_else(|| {
                    let entities = project.documents.values().flat_map(|document| &document.entities);
                    index::closest(name, entities.map(|entity| entity.name.as_str()))
                });
                let severity = if made_up && meant.is_none() { 3 } else { 2 };
                return Some((severity, format!("No scene or prefab has an entity \"{name}\"."), meant));
            }
            children.map(|_| (3, format!("\"{name}\" is not a direct child here. FindFirstChild doesn't look deeper."), near))
        }
        _ => None,
    }
}

/// Whether `written`, such as `rect2d`, is how `name` looks in the index.
fn is_core_written(written: &str, name: &str) -> bool {
    is_core(name) && strings::normalized(name) == written
}

fn is_any_core(written: &str) -> bool {
    crate::scene::CORE_COMPONENTS
        .iter()
        .chain(crate::scene::ADVANCED_COMPONENTS)
        .any(|name| strings::normalized(name) == written)
}

fn document_problems(project: &Project, document: &Document) -> Vec<(u32, String)> {
    if let Some(error) = &document.error {
        return vec![(1, error.clone())];
    }
    let mut problems = Vec::new();
    for one in document.uses() {
        let (entity, label, path) = (&one.entity.name, one.kind.label(), one.path);
        let message = match project.find(one.kind, path) {
            Found::Missing => format!("\"{entity}\" uses the {label} \"{path}\", which doesn't exist."),
            Found::OtherCase(file) => {
                format!("\"{entity}\" uses the {label} \"{path}\", but the file is called \"{file}\".")
            }
            _ => continue,
        };
        if !problems.iter().any(|(_, other)| *other == message) {
            problems.push((2, message));
        }
    }
    problems
}

/// `Image2D`, or the file of a script.
fn component_name(component: &Component) -> &str {
    match component {
        Component::Core { name, .. } => name,
        Component::Script { path, .. } => path.rsplit(['/', '\\']).next().unwrap_or(path),
    }
}

/// The scenes and prefabs in which a name is used.
fn in_documents(project: &Project, kind: Kind, name: &str) -> Vec<Json> {
    let file = |path: &str| match project.find(kind, path) {
        Found::File(file) | Found::OtherCase(file) => Some(file),
        _ => None,
    };
    let wanted = kind.is_file().then(|| file(name)).flatten();
    project
        .documents
        .iter()
        .filter(|(_, document)| match kind {
            Kind::Tag => document.tags().any(|(_, tag)| tag == name),
            Kind::Entity => document.entities.iter().any(|entity| entity.name == name),
            Kind::Component => document.entities.iter().any(|entity| {
                entity.components.iter().any(|component| {
                    let own = component_name(component);
                    own == name || Path::new(own).file_stem().is_some_and(|stem| stem == name)
                })
            }),
            _ => {
                wanted.is_some()
                    && document.uses().iter().any(|one| one.kind == kind && file(one.path) == wanted)
            }
        })
        .map(|(path, _)| whole_file(&project.root.join(path)))
        .collect()
}

/// A few words in Markdown about what a name stands for.
fn describe(project: &Project, kind: Kind, name: &str) -> Option<String> {
    if !kind.is_file() {
        let places: Vec<&str> = project
            .documents
            .iter()
            .filter(|(_, document)| match kind {
                Kind::Tag => document.tags().any(|(_, tag)| tag == name),
                Kind::Entity => document.entities.iter().any(|entity| entity.name == name),
                _ => false,
            })
            .map(|(path, _)| path.as_str())
            .collect();
        return (!places.is_empty()).then(|| format!("{} in `{}`", kind.label(), places.join("`, `")));
    }
    let (Found::File(file) | Found::OtherCase(file)) = project.find(kind, name) else { return None };
    let full = project.root.join(&file);
    let mut text = format!("**{}** `{file}`", kind.label());
    match kind {
        Kind::Scene | Kind::Prefab => {
            const MOST: usize = 12;
            let document = project.documents.get(&file)?;
            if let Some(error) = &document.error {
                return Some(format!("{text}\n\n{error}"));
            }
            let _ = write!(text, "\n\n{}", plural(document.entities.len(), "entity", "entities"));
            let ids: BTreeSet<u64> = document.entities.iter().map(|entity| entity.id).collect();
            let top = document
                .entities
                .iter()
                .filter(|entity| entity.parent.is_none_or(|parent| !ids.contains(&parent)));
            for entity in top.clone().take(MOST) {
                let components: Vec<&str> = entity.components.iter().map(component_name).collect();
                let name = entity.name.replace(['`', '\n'], "'");
                let _ = write!(text, "\n- `{name}`");
                if !components.is_empty() {
                    let _ = write!(text, ": {}", components.join(", ").replace(['`', '*'], ""));
                }
            }
            if top.count() > MOST {
                text.push_str("\n- …");
            }
        }
        Kind::Image => {
            let size = image::io::Reader::open(&full)
                .and_then(|reader| reader.with_guessed_format())
                .ok()
                .and_then(|reader| reader.into_dimensions().ok());
            if let Some((width, height)) = size {
                let _ = write!(text, "\n\n{width} × {height}\n\n![{file}|height={}]({})", height.min(160), uri_of(&full));
            }
        }
        _ => {
            let bytes = project.files.get(&file)?.1;
            let _ = write!(text, "\n\n{} KB", bytes.div_ceil(1000));
        }
    }
    Some(text)
}

// ---- Messages ----------------------------------------------------------------

/// The next message, or `None` at the end.
fn read_message(reader: &mut impl BufRead) -> Result<Option<Json>, String> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).map_err(|error| error.to_string())? == 0 {
            return Ok(None);
        }
        let line = line.trim();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse::<usize>().ok();
        }
    }
    let length = length.filter(|length| *length <= MAX_MESSAGE).ok_or("a message has no valid Content-Length")?;
    let mut body = vec![0; length];
    reader.read_exact(&mut body).map_err(|error| error.to_string())?;
    serde_json::from_slice(&body).map(Some).map_err(|error| format!("a message is not JSON: {error}"))
}

fn write_messages(writer: &mut impl Write, messages: Vec<Json>) -> std::io::Result<()> {
    for message in messages {
        let body = message.to_string();
        write!(writer, "Content-Length: {}\r\n\r\n{body}", body.len())?;
    }
    writer.flush()
}

/// `neolove lsp`. Editors add arguments of their own, such as `--stdio`.
pub(crate) fn command(arguments: &[String]) -> Result<(), String> {
    if let Some(unknown) = arguments.iter().find(|argument| *argument != "--stdio") {
        return Err(format!("usage: neolove lsp (unknown argument {unknown})"));
    }
    let (sender, messages) = mpsc::channel();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(std::io::stdin().lock());
        loop {
            let message = read_message(&mut reader);
            let last = !matches!(message, Ok(Some(_)));
            if sender.send(message).is_err() || last {
                break;
            }
        }
    });
    let mut writer = std::io::BufWriter::new(std::io::stdout().lock());
    let mut server = Server::default();
    while !server.stopping {
        // Problems wait until there is nothing else to do, so that typing
        // quickly doesn't check every letter.
        let message = match messages.try_recv() {
            Ok(message) => message,
            Err(_) => {
                server.check_open();
                write_messages(&mut writer, std::mem::take(&mut server.outgoing)).map_err(|error| error.to_string())?;
                match messages.recv() {
                    Ok(message) => message,
                    Err(_) => break,
                }
            }
        };
        let Some(message) = message? else { break };
        server.handle(&message);
        write_messages(&mut writer, std::mem::take(&mut server.outgoing)).map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{PropValue, Scene};

    struct Game {
        root: PathBuf,
        server: Server,
    }

    impl Game {
        fn new() -> Self {
            // The space and the ü have to survive the way into a URI and back.
            let root = std::env::temp_dir().join(format!("neolove lsp ü {}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(root.join("assets")).unwrap();
            std::fs::create_dir_all(root.join("levels")).unwrap();
            std::fs::write(root.join("neolove.toml"), "[project]\nstart_scene = \"levels/cave.neoscene\"\n").unwrap();
            let image = image::RgbaImage::new(3, 2);
            image.save(root.join("assets/hero.png")).unwrap();
            let mut scene = Scene::default();
            let hero = scene.add_entity("Hero", 0.0, 0.0).id;
            let mut tag = Component::core("Tag");
            assert!(tag.set_core_text("tag", "player"));
            let mut sprite = Component::core("Image2D");
            let Component::Core { props, .. } = &mut sprite else { unreachable!() };
            let picture = props.iter_mut().find(|prop| matches!(prop.value, PropValue::Image(_))).unwrap();
            picture.value = PropValue::Image("assets/gone.png".into());
            scene.entity_mut(hero).unwrap().components.extend([tag, sprite]);
            scene.save(&root.join("levels/cave.neoscene")).unwrap();
            crate::scene::save_prefab(&root.join("enemy.neoprefab"), &scene.subtree(hero)).unwrap();
            let mut game = Self { root, server: Server::default() };
            game.request("initialize", json!({ "workspaceFolders": [{ "uri": uri_of(&game.root), "name": "game" }] }));
            game
        }

        fn uri(&self, file: &str) -> String {
            uri_of(&self.root.join(file))
        }

        fn request(&mut self, method: &str, params: Json) -> Json {
            self.server.handle(&json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }));
            let answer = self.server.outgoing.remove(0);
            assert_eq!(answer["id"], 1, "{answer}");
            answer["result"].clone()
        }

        fn notify(&mut self, method: &str, params: Json) {
            self.server.handle(&json!({ "jsonrpc": "2.0", "method": method, "params": params }));
        }

        fn open(&mut self, file: &str, text: &str) {
            let uri = self.uri(file);
            self.notify("textDocument/didOpen", json!({ "textDocument": { "uri": uri, "text": text } }));
        }

        /// Asks at the `|` in `text`, which becomes the text of `file`.
        fn ask(&mut self, method: &str, file: &str, text: &str) -> Json {
            let at = text.find('|').unwrap();
            let text = text.replacen('|', "", 1);
            self.open(file, &text);
            let params = json!({ "textDocument": { "uri": self.uri(file) }, "position": position(&text, at) });
            self.request(method, params)
        }

        fn labels(&mut self, file: &str, text: &str) -> Vec<String> {
            let items = self.ask("textDocument/completion", file, text)["items"].clone();
            let items = items.as_array().cloned().unwrap_or_default();
            items.iter().map(|item| item["label"].as_str().unwrap().to_owned()).collect()
        }

        /// The problems that were reported last for `file`.
        fn problems(&mut self, file: &str) -> Vec<Json> {
            self.server.check_open();
            let uri = self.uri(file);
            let reports = &self.server.outgoing;
            let report = reports.iter().rev().find(|message| message["params"]["uri"] == uri.as_str());
            report.map_or_else(Vec::new, |report| report["params"]["diagnostics"].as_array().unwrap().clone())
        }
    }

    impl Drop for Game {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn every_language_completes_and_checks_names() {
        let mut game = Game::new();
        for (file, scene, image, tag) in [
            ("a.luau", "ecs.loadScene(\"@\")", "assets.loadImage('@')", "entity:HasTag(\"@\")"),
            ("a.py", "ecs.loadScene('@')", "assets.loadImage(\"@\")", "entity.HasTag(\"@\")"),
            ("a.js", "ecs.loadScene(`@`)", "assets.loadImage('@')", "entity.HasTag('@')"),
            ("a.ts", "ecs.loadScene('@');", "assets.loadImage('@')", "entity.HasTag('@')"),
            ("A.cs", "game.Ecs.LoadScene(\"@\");", "game.Assets.LoadImage(\"@\")", "entity.HasTag(\"@\")"),
            ("native/src/a.rs", "ecs()?.load_scene(\"@\")?;", "assets()?.load_image(\"@\")?", "entity.has_tag(\"@\")?"),
            (
                "native/src/a.c",
                "neo_api_ecs_module_load_scene(neo_api_ecs(), \"@\");",
                "neo_api_assets_module_load_image(neo_api_assets(), \"@\")",
                "neo_api_entity_has_tag(entity, \"@\")",
            ),
            ("native/src/a.cpp", "ecs().load_scene(\"@\");", "assets().load_image(\"@\")", "entity.has_tag(\"@\")"),
        ] {
            assert_eq!(game.labels(file, &scene.replace('@', "|")), ["levels/cave.neoscene"], "{file}");
            assert_eq!(game.labels(file, &image.replace('@', "ass|")), ["assets/hero.png"], "{file}");
            assert_eq!(game.labels(file, &tag.replace('@', "|")), ["player"], "{file}");
            game.open(file, &scene.replace('@', "levels/cave.neoscene"));
            assert!(game.problems(file).is_empty(), "{file}");
            game.open(file, &scene.replace('@', "levels/cav.neoscene"));
            let problems = game.problems(file);
            assert_eq!(problems[0]["data"]["meant"], "levels/cave.neoscene", "{file}");
            assert_eq!(problems[0]["severity"], 2);
        }
    }

    #[test]
    fn a_completion_replaces_the_whole_string() {
        let mut game = Game::new();
        let items = game.ask("textDocument/completion", "a.luau", "-- ü😀\nlocal ü = assets.loadImage(\"as|s/x.png\")");
        let range = &items["items"][0]["textEdit"]["range"];
        assert_eq!(range["start"], json!({ "line": 1, "character": 28 }));
        assert_eq!(range["end"], json!({ "line": 1, "character": 37 }));
        // Without the second quote, what follows isn't part of it.
        let items = game.ask("textDocument/completion", "a.luau", "assets.loadImage(\"as|, 3)");
        assert_eq!(items["items"][0]["textEdit"]["range"]["end"]["character"], 20);
    }

    #[test]
    fn only_real_mistakes_are_reported() {
        let mut game = Game::new();
        std::fs::write(game.root.join("b.luau"), "fs.writeFile(\"made.png\", picture)\ninput.bindAction(\"jump\", \"space\")")
            .unwrap();
        game.notify("textDocument/didSave", json!({}));
        for fine in [
            "assets.loadImage(\"hero.png\")",
            "assets.loadImage(\"./assets/hero.png\")",
            "assets.loadImage(\"assets/\" .. name)",
            "assets.loadImage(`assets/{name}.png`)",
            "assets.loadImage(\"data:image/png;base64,AAAA\")",
            "assets.loadMesh(\"builtin:grid\")",
            "assets.loadImage(\"\")",
            "prefabs.instantiate(\"registered name\")",
            "saves.load(\"progress\")",
            "assets.loadImage(\"made.png\")",
            "input.isKeyDown(\"Left Shift\")",
            "input.isActionDown(\"jump\")",
            "-- ecs.loadScene(\"nope\")",
        ] {
            game.open("a.luau", fine);
            assert_eq!(game.problems("a.luau"), Vec::<Json>::new(), "{fine}");
        }
        for (wrong, meant) in [
            ("assets.loadImage(\"heroo.png\")", json!("assets/hero.png")),
            ("assets.loadImage(\"art/hero.png\")", json!("assets/hero.png")),
            ("assets.loadImage(\"Hero.png\")", json!("hero.png")),
            ("prefabs.load(\"enemi.neoprefab\")", json!("enemy.neoprefab")),
            ("ecs.loadScene(\"something else\")", Json::Null),
            ("input.isKeyDown(\"spcae\")", json!("space")),
            ("input.isActionDown(\"jumpp\")", json!("jump")),
        ] {
            game.open("a.luau", wrong);
            let problems = game.problems("a.luau");
            assert_eq!(problems.len(), 1, "{wrong}");
            assert_eq!(problems[0]["data"]["meant"], meant, "{wrong}");
        }
        game.open("neolove.toml", "[project]\nlanguage = \"pyton\"\nstart_scene = \"cave.neoscene\"\n");
        assert_eq!(game.problems("neolove.toml").len(), 2);
        assert_eq!(game.labels("neolove.toml", "start_scene = \"|\""), ["levels/cave.neoscene"]);
    }

    #[test]
    fn scenes_are_checked_searched_and_kept_up_to_date() {
        let mut game = Game::new();
        let problems = game.problems("levels/cave.neoscene");
        assert_eq!(problems[0]["message"], "\"Hero\" uses the image \"assets/gone.png\", which doesn't exist.");
        // Adding the file solves it.
        std::fs::copy(game.root.join("assets/hero.png"), game.root.join("assets/gone.png")).unwrap();
        game.notify("workspace/didChangeWatchedFiles", json!({}));
        assert!(game.problems("levels/cave.neoscene").is_empty());

        let symbols = game.request("workspace/symbol", json!({ "query": "hro" }));
        let found: Vec<_> = symbols.as_array().unwrap().iter().map(|symbol| &symbol["containerName"]).collect();
        assert_eq!(found, ["enemy.neoprefab", "levels/cave.neoscene"]);

        let contents = game.request("neolove/project", Json::Null);
        assert_eq!(contents[0]["documents"][1]["path"], "levels/cave.neoscene");
        std::fs::write(game.root.join("broken.neoscene"), "{").unwrap();
        game.notify("textDocument/didSave", json!({}));
        assert_eq!(game.problems("broken.neoscene")[0]["severity"], 1);
        assert_eq!(game.labels("a.py", "ecs.loadScene('|')").len(), 2);
    }

    #[test]
    fn names_lead_to_where_they_are_used() {
        let mut game = Game::new();
        std::fs::write(game.root.join("b.py"), "x = 1\necs.loadScene('levels/cave.neoscene')\n").unwrap();
        game.notify("textDocument/didSave", json!({}));
        let scene = game.uri("levels/cave.neoscene");
        let use_scene = "ecs.loadScene(\"levels/|cave.neoscene\")";
        assert_eq!(game.ask("textDocument/definition", "a.luau", use_scene)["uri"], scene.as_str());
        let hover = game.ask("textDocument/hover", "a.luau", use_scene);
        assert!(hover["contents"]["value"].as_str().unwrap().contains("`Hero`: Tag, Image2D"), "{hover}");
        let places = game.ask("textDocument/references", "a.luau", use_scene);
        // And in neolove.toml, but a.luau is not a file yet.
        assert_eq!(places.as_array().unwrap().len(), 2, "{places}");
        assert_eq!(places[0]["range"]["start"], json!({ "line": 1, "character": 15 }));
        let tagged = game.ask("textDocument/definition", "a.luau", "ecs.findByTag(\"pla|yer\")");
        assert_eq!(tagged.as_array().unwrap().len(), 2);
        let image = game.ask("textDocument/hover", "a.luau", "assets.loadImage(\"he|ro.png\")");
        assert!(image["contents"]["value"].as_str().unwrap().contains("3 × 2"), "{image}");

        game.open("a.luau", "ecs.loadScene(\"levels/cav.neoscene\")");
        let problems = game.problems("a.luau");
        let uri = game.uri("a.luau");
        let params = json!({ "textDocument": { "uri": uri }, "context": { "diagnostics": problems } });
        let actions = game.request("textDocument/codeAction", params);
        assert_eq!(actions[0]["edit"]["changes"][&uri][0]["newText"], "levels/cave.neoscene");
    }

    /// Hero, with a tag and an image, has a Door with a Sprite2D and the script
    /// Opener. Inside that is a Handle.
    fn door_game() -> Game {
        let mut game = Game::new();
        std::fs::write(
            game.root.join("Opener.luau"),
            "local Opener = {\n\tspeed = Inspector(4),\n\topen = false,\n}\nfunction Opener.update(entity, self, dt)\n\tself.angle = 1\nend\nfunction Opener:slam() end\nreturn Opener\n",
        )
        .unwrap();
        let path = game.root.join("levels/cave.neoscene");
        let mut scene = Scene::load(&path).unwrap();
        let hero = scene.entities.iter().find(|entity| entity.name == "Hero").unwrap().id;
        let door = scene.add_entity("Door", 0.0, 0.0).id;
        let handle = scene.add_entity("Handle", 0.0, 0.0).id;
        scene.entity_mut(door).unwrap().parent = Some(hero);
        scene.entity_mut(door).unwrap().components.extend([
            Component::core("Sprite2D"),
            Component::Script { enabled: true, path: "Opener.luau".into(), variables: Vec::new() },
        ]);
        scene.entity_mut(handle).unwrap().parent = Some(door);
        scene.entity_mut(handle).unwrap().components.push(Component::core("Rect2D"));
        scene.save(&path).unwrap();
        game.notify("textDocument/didSave", json!({}));
        game
    }

    /// The labels that are really in the scene, which come before the others.
    fn first(game: &mut Game, file: &str, text: &str) -> Vec<String> {
        let items = game.ask("textDocument/completion", file, text)["items"].clone();
        let items = items.as_array().cloned().unwrap_or_default();
        let first = items.iter().filter(|item| !item["sortText"].as_str().unwrap().starts_with(" ~"));
        first.map(|item| item["label"].as_str().unwrap().to_owned()).collect()
    }

    #[test]
    fn queries_offer_what_is_in_the_scene() {
        let mut game = door_game();
        for (file, before, child, component) in [
            (
                "a.luau",
                "local hero = ecs.root:FindFirstChild(\"Hero\")\nlocal door = hero:FindFirstChild(\"Door\")\n",
                "door:FindFirstChild(\"|\")",
                "door:GetComponent(\"|\")",
            ),
            (
                "a.py",
                "door = ecs.root.FindFirstChild('Hero').FindFirstChild('Door')  # door = nothing\n",
                "door.FindFirstChild('|')",
                "door.GetComponent('|')",
            ),
            (
                "a.ts",
                "const door: Entity = ecs.findFirstChild(ecs.root.findFirstChild('Hero')!, 'Door')!;\n",
                "door?.findFirstChild('|')",
                "door!.getComponent('|')",
            ),
            (
                "A.cs",
                "var door = game.Ecs.Root.FindFirstChild(\"Hero\")?.FindFirstChild(\"Door\");\n",
                "door.FindFirstChild(\"|\")",
                "door.GetComponent(\"|\")",
            ),
            (
                "native/src/a.rs",
                "let door = ecs()?.root()?.find_first_child(\"Hero\")?.unwrap().find_first_child(\"Door\")?.unwrap();\n",
                "door.find_first_child(\"|\")?",
                "door.get_component_value(\"|\")?",
            ),
            (
                "native/src/a.cpp",
                "auto door = ecs().root().find_first_child(\"Hero\")->find_first_child(\"Door\");\n",
                "door->find_first_child(\"|\")",
                "door->get_component(\"|\")",
            ),
            (
                "native/src/a.c",
                "NeoApiEntity hero = neo_api_entity_find_first_child(neo_api_ecs_module_get_root(neo_api_ecs()), \"Hero\");\n\
                 NeoApiEntity door = neo_api_entity_find_first_child(hero, \"Door\");\n",
                "neo_api_entity_find_first_child(door, \"|\")",
                "neo_api_entity_get_component(door, \"|\")",
            ),
        ] {
            assert_eq!(first(&mut game, file, &format!("{before}{child}")), ["Handle"], "{file}");
            assert_eq!(first(&mut game, file, &format!("{before}{component}")), ["Opener", "Sprite2D"], "{file}");
        }
        assert_eq!(first(&mut game, "a.luau", "ecs.root:FindFirstChild(\"|\")"), ["Entity", "Hero"]);
        assert_eq!(
            first(&mut game, "a.luau", "for _, one in ecs.findByTag(\"player\") do one:FindFirstChild(\"|\") end"),
            ["Door"]
        );
        // The script's own entity, and a field that another function fills in.
        let own = "local O = {}\nfunction O.update(entity, self, dt)\n\tself.handle:GetComponent(\"|\")\nend\n\
                   function O.awake(entity, self)\n\tself.handle = entity:FindFirstChild(\"Handle\")\nend\nreturn O";
        assert_eq!(first(&mut game, "Opener.luau", own), ["Rect2D"]);
        // In another function, the name is something else.
        let other = "local door = ecs.root:FindFirstChild(\"Hero\")\nlocal function f(door) door:FindFirstChild(\"|\") end";
        assert!(first(&mut game, "a.luau", other).is_empty());
    }

    #[test]
    fn components_offer_their_properties() {
        let mut game = door_game();
        for (file, text) in [
            ("a.luau", "local s = x:GetComponent(\"Sprite2D\")\nif s then s.| end"),
            ("a.luau", "x:FindFirstChild(\"Door\"):GetComponent(\"Sprite2D\").col|"),
            ("a.luau", "for _, s in x:GetComponents(\"Sprite2D\") do s.| end"),
            ("a.py", "s = x.GetComponent('Sprite2D')\ns.|"),
            ("a.py", "if x:\n    s = x.GetComponent('Sprite2D')\n    if s:\n        s.|"),
            ("a.py", "for s in x.GetComponents('Sprite2D'):\n    s.|"),
            ("a.js", "x.getComponent('Sprite2D')?.|"),
            ("A.cs", "var s = x.GetComponent(\"Sprite2D\"); s[\"|\"]"),
            ("native/src/a.rs", "let s = x.get_component_value(\"Sprite2D\")?.unwrap(); s.get(\"|\")"),
            ("native/src/a.cpp", "auto s = x.get_component(\"Sprite2D\"); s->get(\"|\")"),
            (
                "native/src/a.c",
                "NeoApiComponentInstance s = neo_api_entity_get_component(x, \"Sprite2D\"); neo_api_component_field_number(s, \"|\")",
            ),
        ] {
            let labels = game.labels(file, text);
            for wanted in ["color", "image", "source_x", "visible"] {
                assert!(labels.iter().any(|label| label == wanted), "{wanted} in {file}: {labels:?}");
            }
            assert!(!labels.iter().any(|label| label == "sourceX" || label.starts_with("__")), "{labels:?}");
        }
        let opener = "local o = x:GetComponent(\"Opener\")\n";
        assert_eq!(game.labels("a.luau", &format!("{opener}o.|")), ["angle", "open", "speed"]);
        assert_eq!(game.labels("a.luau", &format!("{opener}o:|")), ["slam"]);
        let hover = game.ask("textDocument/hover", "a.luau", &format!("{opener}print(o.sp|eed)"));
        assert!(hover["contents"]["value"].as_str().unwrap().contains("Inspector(4)"), "{hover}");
        // Nothing is known here.
        for text in ["local o = x\no.|", "\"a\" .. o.|", "o = o\no.|"] {
            assert!(game.labels("a.luau", text).is_empty(), "{text}");
        }
    }

    #[test]
    fn queries_are_checked_against_the_scene() {
        let mut game = door_game();
        let hero = "local hero = ecs.root:FindFirstChild(\"Hero\")\n";
        for (code, meant, severity) in [
            ("hero:FindFirstChild(\"Dor\")", json!("Door"), 2),
            ("hero:FindFirstChild(\"Handle\")", Json::Null, 3),
            ("hero:GetComponent(\"Sprit2D\")", json!("Sprite2D"), 2),
            ("hero:GetComponent(\"Openr\")", json!("Opener"), 2),
            ("hero:GetComponent(\"Sprite3D\")", json!("Sprite2D"), 2),
            ("hero:GetComponent(\"TextLabel\")", Json::Null, 3),
            ("local i = hero:GetComponent(\"Image2D\") i.colr = 1", json!("color"), 2),
            ("local i = hero:GetComponent(core.Rect2D) i.zzzzzz = 1", Json::Null, 2),
            // An entity that isn't known still has known components.
            ("local d = ecs.root:FindFirstChild(name) local i = d:GetComponent(\"Image2D\") i.colr = 1", json!("color"), 2),
            ("local o = hero:GetComponentInChildren(\"Opener\") o.sped = 1", json!("speed"), 2),
        ] {
            game.open("a.luau", &format!("{hero}{code}"));
            let problems = game.problems("a.luau");
            assert_eq!(problems.len(), 1, "{code}: {problems:?}");
            assert_eq!((&problems[0]["data"]["meant"], &problems[0]["severity"]), (&meant, &json!(severity)), "{code}");
        }
        for fine in [
            "hero:FindFirstChild(\"Door\"):GetComponent(\"Sprite2D\").sourceX = 1",
            "hero:GetComponent(\"Sprite2D\").color = 1", // Another name of Image2D.
            "hero:GetComponentInChildren(\"Rect2D\"):remove()",
            "hero:GetComponent(\"Tag\").tag = \"x\"",
            "hero:GetComponent(\"Opener\"):slam()",
            "hero.anything.at_all = hero:something()",
            "local n = ecs.newEntity(\"New\", ecs.root, 0, 0) ecs.root:FindFirstChild(\"New\")",
        ] {
            // Only an unsaved file, so what it makes has to be on disk.
            std::fs::write(game.root.join("a.luau"), format!("{hero}{fine}")).unwrap();
            game.notify("textDocument/didSave", json!({}));
            game.open("a.luau", &format!("{hero}{fine}"));
            let problems: Vec<_> =
                game.problems("a.luau").into_iter().filter(|problem| problem["severity"] == 2).collect();
            assert!(problems.is_empty(), "{fine}: {problems:?}");
        }
    }

    #[test]
    fn half_written_scripts_do_no_harm() {
        let mut game = door_game();
        for (file, text) in [
            (
                "a.luau",
                "-- ü\nlocal d = ecs.root:FindFirstChild(\"Hero ü\") for _, ö in d.children do ö:GetComponent 'Tag'.tag = `{d}` end\n\
                 self.x[1].y = d:GetComponents(core.Rect2D)[1] .. [[ü]] d = d function a.update(entity, d) entity:GetComponent(d) end",
            ),
            ("a.py", "d: Entity = (ecs.root.FindFirstChild(f'{ü}').children[0])\nfor e in d: e.GetComponent('ü').tag"),
            ("a.ts", "const d = (await ecs)?.root!.findFirstChild<T>('ü')!.getComponent(`a${b}`)?.x; for (const e of d) { e['ü'] }"),
            ("a.rs", "let mut d: Option<Entity> = &ecs()?.root()?.find_first_child(\"ü\")?; d.get('ü'); d::<'a>(b\"\")"),
            ("a.c", "NeoApiEntity d = neo_api_entity_find_first_child(neo_api_ecs_module_get_root(), \"ü\"), *e = &d; neo_api_entity_x(,)"),
        ] {
            let ends: Vec<usize> = text.char_indices().map(|(at, _)| at).chain([text.len()]).collect();
            for end in &ends {
                let _ = game.labels(file, &format!("{}|", &text[..*end]));
                let _ = game.problems(file);
                // And a hole in the middle.
                let _ = game.labels(file, &format!("|{}", &text[*end..]));
                let _ = game.ask("textDocument/hover", file, &format!("{}|{}", &text[..*end], &text[*end..]));
                let _ = game.problems(file);
            }
        }
    }

    #[test]
    fn messages_are_framed_by_their_length() {
        let mut written = Vec::new();
        write_messages(&mut written, vec![json!({ "text": "ü" }), json!(2)]).unwrap();
        let mut reader = written.as_slice();
        assert_eq!(read_message(&mut reader).unwrap(), Some(json!({ "text": "ü" })));
        assert_eq!(read_message(&mut reader).unwrap(), Some(json!(2)));
        assert_eq!(read_message(&mut reader).unwrap(), None);
        assert!(read_message(&mut "Content-Length: 99999999999\r\n\r\n".as_bytes()).is_err());
    }
}

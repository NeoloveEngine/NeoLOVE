//! What a script asks the scene for: which entity `ecs.root:FindFirstChild("Door")`
//! is, which component `door:GetComponent("Sprite2D")` gives, and so what may
//! follow. It understands calls, variables, loops and the script's own `entity`.
//! Everything else is unknown, about which nothing is offered or reported.
use super::index::{Document, Project};
use super::strings::{Syntax, is_word, normalized, scan_all};
use crate::scene::{self, Component, Entity};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;
use std::sync::LazyLock;

/// A field or method of a component.
#[derive(Clone, Debug)]
pub(super) struct Field {
    pub(super) name: String,
    /// Its type, as the engine's Luau declarations have it.
    pub(super) kind: String,
    pub(super) note: String,
}

impl Field {
    pub(super) fn is_method(&self) -> bool {
        self.kind.starts_with("(self:")
    }
}

/// The declared types with their fields, and the types they build on.
struct Types {
    fields: HashMap<&'static str, Vec<Field>>,
    bases: HashMap<&'static str, Vec<&'static str>>,
}

static TYPES: LazyLock<Types> = LazyLock::new(|| {
    let mut types = Types { fields: HashMap::new(), bases: HashMap::new() };
    let mut current = None;
    let mut note = String::new();
    for line in crate::TEMPLATE_NEOLOVE_ENGINE_API.lines() {
        if let Some((name, value)) = line.strip_prefix("export type ").and_then(|rest| rest.split_once(" = ")) {
            let bases = value.split('&').map(str::trim).filter(|base| base.bytes().all(is_word) && !base.is_empty());
            types.bases.insert(name, bases.collect());
            current = value.ends_with('{').then_some(name);
            note.clear();
        } else if line == "}" {
            current = None;
        } else if let (Some(name), Some(line)) = (current, line.strip_prefix('\t')) {
            if let Some(more) = line.strip_prefix("-- ") {
                note.push_str(if note.is_empty() { "" } else { " " });
                note.push_str(more);
            } else if let Some((field, kind)) = line.split_once(": ")
                && field.bytes().all(is_word)
            {
                types.fields.entry(name).or_default().push(Field {
                    name: field.to_owned(),
                    kind: kind.trim_end_matches(',').to_owned(),
                    note: std::mem::take(&mut note),
                });
            } else {
                note.clear();
            }
        }
    }
    types
});

/// The fields of an engine component, its own ones first.
fn core_fields(name: &str) -> Option<Vec<&'static Field>> {
    fn collect(name: &str, fields: &mut Vec<&'static Field>) {
        fields.extend(TYPES.fields.get(name).into_iter().flatten());
        for base in TYPES.bases.get(name).into_iter().flatten() {
            collect(base, fields);
        }
    }
    let known = TYPES.fields.get("CoreModule")?.iter().find(|field| field.name == name)?;
    let mut fields = Vec::new();
    collect(&known.kind, &mut fields);
    Some(fields)
}

/// The one name of a component that has several, such as Image2D and Sprite2D.
fn canonical(name: &str) -> &str {
    match TYPES.bases.get(name).map(Vec::as_slice) {
        Some([base]) if !TYPES.fields.contains_key(name) && core_fields(base).is_some() => base,
        _ => name,
    }
}

/// The engine component with this name in any language: `core.Rect2D`,
/// `Core.Rect2D` or `core().rect_2d()`.
fn core_name(written: &str) -> Option<&'static str> {
    let wanted = normalized(written);
    let core = TYPES.fields.get("CoreModule")?;
    core.iter().map(|field| field.name.as_str()).find(|name| normalized(name) == wanted)
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Value {
    /// The top of every scene.
    Root,
    /// Entities by the file they are in and their number there. A name can be
    /// in several scenes, and any of them may be meant.
    Entities(BTreeSet<(String, u64)>),
    /// An engine component, or the path of a script.
    Component(String),
    List(Box<Value>),
}

/// One part of `a.b(c)[d]`.
struct Part {
    name: String,
    arguments: Option<Range<usize>>,
    index: bool,
    end: usize,
}

pub(super) struct Queries<'a> {
    project: &'a Project,
    text: &'a str,
    /// The text without what is in its strings and comments.
    code: String,
    syntax: Syntax,
    /// The script itself, from the project's folder.
    path: &'a str,
    /// Where each variable gets a value: the place of its name and of the
    /// value, and whether it goes through a list.
    assigned: HashMap<String, Vec<(usize, usize, bool)>>,
    steps: Cell<u32>,
}

/// The index behind the bracket that closes the one at `open`.
fn closing(code: &[u8], open: usize) -> usize {
    let mut depth = 0;
    for (at, byte) in code.iter().enumerate().skip(open) {
        match byte {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    return at + 1;
                }
            }
            _ => {}
        }
    }
    code.len()
}

/// The index of the bracket that is still open at `end`.
fn opening(code: &[u8], end: usize) -> Option<usize> {
    let mut depth = 0;
    for at in (0..end).rev() {
        match code[at] {
            b')' | b']' | b'}' => depth += 1,
            b'(' | b'[' | b'{' if depth == 0 => return Some(at),
            b'(' | b'[' | b'{' => depth -= 1,
            _ => {}
        }
    }
    None
}

fn skip_spaces(code: &[u8], mut at: usize) -> usize {
    while code.get(at).is_some_and(u8::is_ascii_whitespace) {
        at += 1;
    }
    at
}

fn word_end(code: &[u8], mut at: usize) -> usize {
    while code.get(at).is_some_and(|byte| is_word(*byte)) {
        at += 1;
    }
    at
}

fn word_start(code: &[u8], mut end: usize) -> usize {
    while end > 0 && is_word(code[end - 1]) {
        end -= 1;
    }
    end
}

/// The length of what joins two names, such as `.` or `?.`, at `at`.
fn joint(code: &[u8], at: usize) -> usize {
    let rest = &code[at.min(code.len())..];
    if rest.starts_with(b"..") {
        return 0;
    }
    [b"?.".as_slice(), b"::", b"->", b".", b":"]
        .iter()
        .find(|joint| rest.starts_with(joint))
        .map_or(0, |joint| joint.len())
}

/// Where the expression that ends at `end` starts: at `a` in `a.b(c)[d]`.
fn start_of(code: &[u8], mut end: usize) -> usize {
    loop {
        // Brackets and marks behind a name.
        loop {
            while end > 0 && matches!(code[end - 1], b'?' | b'!') {
                end -= 1;
            }
            if end > 0 && matches!(code[end - 1], b')' | b']') {
                match opening(code, end - 1) {
                    Some(open) => end = open,
                    None => return end,
                }
            } else {
                break;
            }
        }
        let start = word_start(code, end);
        let mut before = start;
        // A chain may go on in the next line.
        while before > 0 && code[before - 1].is_ascii_whitespace() {
            before -= 1;
        }
        let joint = if before == 0 || code[..before].ends_with(b"..") {
            0
        } else if code[..before].ends_with(b"::") || code[..before].ends_with(b"->") || code[..before].ends_with(b"?.") {
            2
        } else {
            // Python ends a line with `if door:`, so nothing may be behind a colon.
            usize::from(code[before - 1] == b'.' || code[before - 1] == b':' && before == start)
        };
        if joint == 0 || start == end {
            return start;
        }
        end = before - joint;
        while end > 0 && code[end - 1].is_ascii_whitespace() {
            end -= 1;
        }
    }
}

impl<'a> Queries<'a> {
    pub(super) fn new(project: &'a Project, path: &'a str, text: &'a str, syntax: Syntax) -> Self {
        let code = code_only(text, syntax);
        let assigned = assignments(&code);
        Self { project, text, code, syntax, path, assigned, steps: Cell::new(0) }
    }

    // ---- Reading expressions ---------------------------------------------------

    /// The parts of the expression at `start`, as far as it is in front of `limit`.
    fn parts(&self, start: usize, limit: usize) -> Vec<Part> {
        let code = &self.code.as_bytes()[..limit.min(self.code.len())];
        let mut parts = Vec::new();
        let mut at = start;
        loop {
            let end = word_end(code, at);
            if end == at {
                break;
            }
            let mut part = Part { name: normalized(&self.code[at..end]), arguments: None, index: false, end };
            loop {
                match code.get(part.end) {
                    Some(b'(') => {
                        let close = closing(code, part.end);
                        part.arguments = Some(part.end + 1..close.saturating_sub(1).max(part.end + 1));
                        part.end = close;
                    }
                    Some(b'[') => {
                        part.index = true;
                        part.end = closing(code, part.end);
                    }
                    Some(b'?' | b'!') if joint(code, part.end) == 0 => part.end += 1,
                    // Luau can call with a string and no brackets.
                    Some(b'"' | b'\'') if self.syntax == Syntax::Luau && part.arguments.is_none() => {
                        let quote = code[part.end];
                        let from = part.end + 1;
                        let Some(length) = code[from..].iter().position(|byte| *byte == quote) else { break };
                        part.arguments = Some(part.end..from + length + 1);
                        part.end = from + length + 1;
                    }
                    _ => break,
                }
            }
            let next = skip_spaces(code, part.end);
            let at_end = part.end;
            parts.push(part);
            let joint = joint(code, next);
            let colon = joint == 1 && code[next] == b':';
            if joint == 0 || colon && (next != at_end || !code.get(next + 1).is_some_and(|byte| is_word(*byte))) {
                break;
            }
            at = skip_spaces(code, next + joint);
        }
        parts
    }

    fn arguments(&self, range: &Range<usize>) -> Vec<Range<usize>> {
        let code = self.code.as_bytes();
        let mut arguments = Vec::new();
        let (mut start, mut at) = (range.start, range.start);
        while at < range.end {
            match code[at] {
                b'(' | b'[' | b'{' => at = closing(code, at),
                b',' => {
                    arguments.push(start..at);
                    at += 1;
                    start = at;
                }
                _ => at += 1,
            }
        }
        arguments.push(start..range.end.max(start));
        arguments
    }

    /// What a whole string says.
    fn string(&self, argument: &Range<usize>) -> Option<&'a str> {
        let text = self.text.get(argument.clone())?.trim();
        let quote = text.chars().next().filter(|quote| matches!(quote, '"' | '\'' | '`'))?;
        let inside = text.strip_prefix(quote)?.strip_suffix(quote)?;
        (!inside.contains([quote, '\\', '{'])).then_some(inside)
    }

    /// The component that a call asks for: `"Rect2D"`, `"Player"` or `core.Rect2D`.
    fn component(&self, argument: &Range<usize>) -> Option<String> {
        if let Some(name) = self.string(argument) {
            return self.component_called(name.trim());
        }
        let start = skip_spaces(self.code.as_bytes(), argument.start);
        let parts = self.parts(start + usize::from(self.code[start..].starts_with('&')), argument.end);
        let [.., module, part] = parts.as_slice() else { return None };
        (module.name == "core").then(|| core_name(&part.name).map(str::to_owned)).flatten()
    }

    fn component_called(&self, name: &str) -> Option<String> {
        if core_fields(name).is_some() {
            return Some(name.to_owned());
        }
        self.project.scripts_called(name).next().map(str::to_owned)
    }

    /// The value of the expression that starts at `start`, up to `end`.
    fn value(&self, start: usize, end: usize) -> Option<Value> {
        // Variables can be made from each other in a circle.
        if self.steps.get() > 64 {
            return None;
        }
        self.steps.set(self.steps.get() + 1);
        let value = self.value_of_parts(start, end);
        self.steps.set(self.steps.get() - 1);
        value
    }

    fn value_of_parts(&self, start: usize, end: usize) -> Option<Value> {
        let code = self.code.as_bytes();
        let start = skip_marks(code, start);
        let parts = self.parts(start, end);
        // The longest run of names that is a variable: `self.door` in `self.door.x`.
        let plain = parts.iter().take_while(|part| part.arguments.is_none()).count();
        let mut known = None;
        for length in (1..=plain).rev() {
            let path = parts[..length].iter().map(|part| part.name.as_str()).collect::<Vec<_>>().join(".");
            if let Some(found) = self.variable(&path, start) {
                let value = found.or_else(|| self.own_entity(&path, start));
                let index = parts[length - 1].index;
                known = Some((length, if index { value.and_then(element) } else { value }));
                break;
            }
            if let Some(value) = self.own_entity(&path, start) {
                known = Some((length, Some(value)));
                break;
            }
        }
        let (mut done, mut value) = known.unwrap_or((0, None));
        while let Some(part) = parts.get(done) {
            let module = done.checked_sub(1).map(|before| parts[before].name.as_str());
            value = self.step(value, module, part);
            // Unknown, unless a module or a component comes later in the chain.
            if part.index {
                value = value.and_then(element);
            }
            done += 1;
        }
        value
    }

    fn step(&self, value: Option<Value>, module: Option<&str>, part: &Part) -> Option<Value> {
        let mut arguments = part.arguments.as_ref().map(|range| self.arguments(range)).unwrap_or_default();
        let mut name = part.name.as_str();
        let mut value = value;
        let mut module = module;
        // C's functions take what they belong to first.
        if let Some(rest) = name.strip_prefix("neoapi") {
            for (prefix, of) in [("ecsmodule", Some("ecs")), ("entity", None)] {
                if let Some(rest) = rest.strip_prefix(prefix) {
                    let first = arguments.first().cloned()?;
                    arguments.remove(0);
                    if of.is_none() {
                        value = self.value(first.start, first.end);
                    }
                    (name, module) = (rest, of);
                    break;
                }
            }
        }
        match name {
            "root" | "getroot" if module == Some("ecs") => Some(Value::Root),
            "findfirstchild" => {
                if module == Some("ecs") {
                    let parent = arguments.first().cloned()?;
                    arguments.remove(0);
                    value = self.value(parent.start, parent.end);
                }
                let wanted = self.string(arguments.first()?)?;
                self.entities(self.children(&value?)?, |entity| entity.name == wanted)
            }
            "findbytag" | "findbytag3d" => {
                let tag = self.string(arguments.first()?)?;
                let mut found = BTreeSet::new();
                for (path, document) in &self.project.documents {
                    let tagged = document.tags().filter(|(_, other)| *other == tag);
                    found.extend(tagged.map(|(entity, _)| (path.clone(), entity.id)));
                }
                (!found.is_empty()).then(|| Value::List(Box::new(Value::Entities(found))))
            }
            "children" | "getchildren" => {
                let children = self.entities(self.children(&value?)?, |_| true)?;
                Some(Value::List(Box::new(children)))
            }
            "parent" | "getparent" => {
                let parents = self.every(&value?).iter().filter_map(|(path, entity)| Some((path.to_string(), entity.parent?))).collect::<BTreeSet<_>>();
                (!parents.is_empty()).then_some(Value::Entities(parents))
            }
            "getcomponent" | "getcomponentinchildren" | "getcomponentvalue" | "getcomponentinchildrenvalue" => {
                self.component(arguments.first()?).map(Value::Component)
            }
            "getcomponents" | "getcomponentsinchildren" | "getcomponentsvalue" | "getcomponentsinchildrenvalue" => {
                let component = self.component(arguments.first()?)?;
                Some(Value::List(Box::new(Value::Component(component))))
            }
            "addcomponent" => self.component(arguments.first()?).map(Value::Component),
            // What languages put around a value.
            "unwrap" | "expect" | "clone" | "value" | "iter" | "asref" | "okor" | "okorelse" | "toarray" | "tolist" => value,
            "first" | "at" | "firstordefault" => value.and_then(element),
            _ => None,
        }
    }

    // ---- Variables --------------------------------------------------------------

    /// What `path` was set to before `at`. The outer `None` means that it isn't
    /// a variable of this file.
    fn variable(&self, path: &str, at: usize) -> Option<Option<Value>> {
        let places = self.assigned.get(path)?;
        // Fields are often filled in a function further down.
        let field = path.contains('.');
        let place = places
            .iter()
            .rev()
            .find(|(name, value, _)| *name < at && *value <= at)
            .or_else(|| places.first().filter(|(name, _, _)| field && *name != at))?;
        let (name, start, each) = *place;
        if !field && self.parameter_between(path, name, at) {
            return None;
        }
        let value = self.value(start, self.end_of_value(start));
        Some(if each { value.and_then(element) } else { value })
    }

    fn end_of_value(&self, start: usize) -> usize {
        self.parts(skip_marks(self.code.as_bytes(), start), usize::MAX).last().map_or(start, |part| part.end)
    }

    /// The parameters of the last function in front of `at` that has `name` as
    /// one, and where that function starts.
    fn function_with(&self, name: &str, at: usize) -> Option<usize> {
        let code = &self.code[..at];
        let mut end = code.len();
        while let Some(start) = ["function", "def ", "fn "].iter().filter_map(|word| code[..end].rfind(word)).max() {
            if let Some(open) = code[start..].find('(').map(|open| start + open) {
                let close = closing(code.as_bytes(), open);
                let parameters = &code[open + 1..close.max(open + 1).min(code.len())];
                if parameters.split(|c: char| !(c.is_alphanumeric() || c == '_')).any(|word| normalized(word) == name) {
                    return Some(start);
                }
            }
            end = start;
        }
        None
    }

    fn parameter_between(&self, name: &str, from: usize, at: usize) -> bool {
        self.function_with(name, at).is_some_and(|start| start > from)
    }

    /// The entities that have this script, for `entity` in its callbacks.
    fn own_entity(&self, path: &str, at: usize) -> Option<Value> {
        match path {
            "entity" => {
                if let Some(start) = self.function_with("entity", at) {
                    let line = self.code[..start].rfind('\n').map_or(0, |line| line + 1);
                    let header = &self.code[line..self.code[start..].find('(').map_or(start, |open| start + open)];
                    let mut words = header.split(|c: char| !(c.is_alphanumeric() || c == '_')).map(normalized);
                    if !words.any(|word| ["awake", "update", "draw", "destroy", "ondestroy"].contains(&word.as_str())) {
                        return None;
                    }
                }
            }
            "self.entity" | "this.entity" => {}
            _ => return None,
        }
        let mut found = BTreeSet::new();
        for (path, document) in &self.project.documents {
            let own = document.entities.iter().filter(|entity| {
                entity.components.iter().any(|component| {
                    matches!(component, Component::Script { path, .. } if self.project.is_script(path, self.path))
                })
            });
            found.extend(own.map(|entity| (path.clone(), entity.id)));
        }
        (!found.is_empty()).then_some(Value::Entities(found))
    }

    // ---- Entities ---------------------------------------------------------------

    fn every<'v>(&'v self, value: &'v Value) -> Vec<(&'v str, &'v Entity)> {
        let Value::Entities(found) = value else { return Vec::new() };
        found
            .iter()
            .filter_map(|(path, id)| {
                let document = self.project.documents.get(path)?;
                Some((path.as_str(), document.entities.iter().find(|entity| entity.id == *id)?))
            })
            .collect()
    }

    fn children(&self, value: &Value) -> Option<Vec<(&'a str, &'a Entity)>> {
        let project = self.project;
        let of = |path: &'a str, document: &'a Document, parent: Option<u64>| {
            document
                .entities
                .iter()
                .filter(move |entity| match parent {
                    Some(parent) => entity.parent == Some(parent),
                    None => is_top(document, entity),
                })
                .map(move |entity| (path, entity))
        };
        Some(match value {
            Value::Root => project
                .documents
                .iter()
                .filter(|(path, _)| path.ends_with(".neoscene"))
                .flat_map(|(path, document)| of(path, document, None))
                .collect(),
            Value::Entities(found) => found
                .iter()
                .filter_map(|(path, id)| Some((project.documents.get_key_value(path)?, id)))
                .flat_map(|((path, document), id)| of(path, document, Some(*id)))
                .collect(),
            _ => return None,
        })
    }

    fn entities(&self, all: Vec<(&str, &Entity)>, wanted: impl Fn(&Entity) -> bool) -> Option<Value> {
        let found: BTreeSet<_> =
            all.into_iter().filter(|(_, entity)| wanted(entity)).map(|(path, entity)| (path.to_owned(), entity.id)).collect();
        (!found.is_empty()).then_some(Value::Entities(found))
    }

    // ---- For completion and problems --------------------------------------------

    /// The call around the string that starts at `inside`: the value it is
    /// called on and its method.
    fn call_around(&self, inside: usize) -> Option<(Option<Value>, String)> {
        let code = self.code.as_bytes();
        let quote = inside.checked_sub(1)?;
        // Luau's `door:FindFirstChild "Handle"`.
        let before = self.code[..quote].trim_end_matches(' ').len();
        let bare = self.syntax == Syntax::Luau && before > 0 && is_word(code[before - 1]);
        let end = if bare { before } else { opening(code, quote)? };
        if !bare && code[end] != b'(' {
            return None;
        }
        let method_start = word_start(code, end);
        let method = normalized(&self.code[method_start..end]);
        let first = || {
            let argument = self.arguments(&(end + 1..closing(code, end).saturating_sub(1).max(end + 1))).first().cloned()?;
            self.value(argument.start, argument.end)
        };
        if let Some(rest) = method.strip_prefix("neoapi") {
            let rest = rest.strip_prefix("ecsmodule").or(rest.strip_prefix("entity")).unwrap_or(rest);
            return Some((first(), rest.to_owned()));
        }
        let mut receiver = self.code[..method_start].trim_end().len();
        for joint in ["?.", "::", "->", ".", ":"] {
            if self.code[..receiver].ends_with(joint) {
                receiver = self.code[..receiver - joint.len()].trim_end().len();
                let module = normalized(&self.code[start_of(code, receiver)..receiver]);
                let module = module.trim_end_matches(['(', ')', '?', '!']);
                if module == "ecs" || module.ends_with(".ecs") {
                    return Some((first(), method));
                }
                return Some((self.value(start_of(code, receiver), receiver), method));
            }
        }
        Some((None, method))
    }

    /// The entities that a name in `FindFirstChild("...")` chooses from, when
    /// that is known.
    pub(super) fn choices_of_child(&self, inside: usize) -> Option<Vec<(&'a str, &'a Entity)>> {
        self.children(&self.call_around(inside)?.0?)
    }

    /// The components that a name in `GetComponent("...")` chooses from, with
    /// the entity each is on.
    pub(super) fn choices_of_component(&self, inside: usize) -> Option<BTreeMap<String, String>> {
        let (value, method) = self.call_around(inside)?;
        let value = value?;
        let mut found = BTreeMap::new();
        let mut open: Vec<Value> = vec![value];
        while let Some(value) = open.pop() {
            for (_, entity) in self.every(&value) {
                for component in &entity.components {
                    let name = match component {
                        Component::Core { name, .. } => name.clone(),
                        Component::Script { path, .. } => script_stem(path).to_owned(),
                    };
                    found.entry(name).or_insert_with(|| entity.name.clone());
                }
            }
            if method.contains("inchildren")
                && let Some(children) = self.children(&value).and_then(|children| self.entities(children, |_| true))
            {
                open.push(children);
            }
        }
        (!found.is_empty()).then_some(found)
    }

    /// The component whose property is written at `at`, and the part of its
    /// name that is there: `Sprite2D` and `col` in `sprite.col`.
    pub(super) fn member_at(&self, at: usize) -> Option<(String, Range<usize>)> {
        if !matches!(self.syntax, Syntax::Luau | Syntax::Python | Syntax::JavaScript) {
            return None;
        }
        let code = self.code.as_bytes();
        let start = word_start(code, at);
        let before = &self.code[..start];
        let end = [".", ":"].iter().find_map(|joint| before.strip_suffix(joint))?;
        // `a..b` joins strings, and `::` is a type.
        if end.ends_with(['.', ':']) || before.ends_with(':') && self.syntax != Syntax::Luau {
            return None;
        }
        let end = end.trim_end_matches('?').trim_end().len();
        match self.value(start_of(code, end), end)? {
            Value::Component(name) => Some((name, start..at)),
            _ => None,
        }
    }

    /// The component in `component["..."]`, `component.get("...")` or
    /// `neo_api_component_field_number(component, "...")`.
    pub(super) fn member_in_string(&self, inside: usize) -> Option<String> {
        let code = self.code.as_bytes();
        let open = opening(code, inside.checked_sub(1)?)?;
        let value = if code[open] == b'[' {
            self.value(start_of(code, open), open)?
        } else {
            let (value, method) = self.call_around(inside)?;
            let reads = matches!(method.as_str(), "get" | "set" | "invoke" | "getfield" | "setfield")
                || method.starts_with("componentfield")
                || method.starts_with("componentsetfield");
            value.filter(|_| reads)?
        };
        match value {
            Value::Component(name) => Some(name),
            _ => None,
        }
    }

    /// Every `component.name` in the script.
    pub(super) fn members(&self) -> Vec<(String, Range<usize>)> {
        let code = self.code.as_bytes();
        // Most scripts never ask for a component, and then there is nothing to do.
        if !normalized(&self.code).contains("component(") && !normalized(&self.code).contains("children(") {
            return Vec::new();
        }
        let mut found = Vec::new();
        for (at, byte) in code.iter().enumerate() {
            let end = word_end(code, at + 1);
            if matches!(byte, b'.' | b':')
                && end > at + 1
                && !code[at + 1].is_ascii_digit()
                && let Some(member) = self.member_at(end)
            {
                found.push(member);
            }
        }
        found
    }

    /// The properties of a component. Those that every component has are left
    /// out unless `all` are wanted, because each language knows them.
    pub(super) fn fields(&self, component: &str, all: bool) -> Vec<Field> {
        let common = TYPES.fields.get("ComponentInstance").map(Vec::as_slice).unwrap_or_default();
        let mut fields: Vec<Field> = match core_fields(component) {
            Some(fields) => fields.into_iter().cloned().collect(),
            None => {
                let mut fields: Vec<Field> = self.project.fields_of_script(component);
                fields.extend(common.iter().cloned());
                fields
            }
        };
        let mut names = BTreeSet::new();
        fields.retain(|field| {
            // `source_x` is also there as `sourceX`, which only has to be allowed.
            let new = names.insert(if all { field.name.clone() } else { normalized(&field.name) });
            new && (all || !field.name.starts_with("__") && common.iter().all(|other| other.name != field.name))
        });
        fields
    }
}

pub(super) fn is_top(document: &Document, entity: &Entity) -> bool {
    entity.parent.is_none_or(|parent| !document.entities.iter().any(|other| other.id == parent))
}

/// `Player` for `scripts/Player.luau`, which is what the engine calls it.
pub(super) fn script_stem(path: &str) -> &str {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    name.split('.').next().unwrap_or(name)
}

/// Whether two names stand for the same engine component.
pub(super) fn same_component(a: &str, b: &str) -> bool {
    canonical(a) == canonical(b)
}

/// Whether the engine has a component with exactly this name.
pub(super) fn is_core(name: &str) -> bool {
    core_fields(name).is_some()
        || scene::CORE_COMPONENTS.contains(&name)
        || scene::ADVANCED_COMPONENTS.contains(&name)
}

fn element(value: Value) -> Option<Value> {
    match value {
        Value::List(value) => Some(*value),
        _ => None,
    }
}

fn skip_marks(code: &[u8], mut at: usize) -> usize {
    loop {
        at = skip_spaces(code, at);
        let word = &code[at..word_end(code, at)];
        if matches!(word, b"await" | b"mut" | b"new") {
            at += word.len();
        } else if matches!(code.get(at), Some(b'&' | b'*' | b'(')) {
            at += 1;
        } else {
            return at;
        }
    }
}

/// The text with spaces for everything inside its strings and comments.
pub(super) fn code_only(text: &str, syntax: Syntax) -> String {
    let mut bytes = text.as_bytes().to_vec();
    let (literals, comments) = scan_all(text, syntax);
    for range in literals.into_iter().map(|literal| literal.range).chain(comments) {
        for byte in &mut bytes[range] {
            if *byte != b'\n' {
                *byte = b' ';
            }
        }
    }
    String::from_utf8(bytes).unwrap_or_else(|_| " ".repeat(text.len()))
}

/// Finds `name = value`, `name: Type = value` and `for name in list`.
fn assignments(code: &str) -> HashMap<String, Vec<(usize, usize, bool)>> {
    let bytes = code.as_bytes();
    let mut found: HashMap<String, Vec<(usize, usize, bool)>> = HashMap::new();
    let mut add = |end: usize, value: usize, each: bool| {
        let start = start_of(bytes, end);
        let name = &code[start..end];
        if !name.is_empty() && name.bytes().all(|byte| is_word(byte) || byte == b'.') {
            let path = name.split('.').map(normalized).collect::<Vec<_>>().join(".");
            found.entry(path).or_default().push((start, value, each));
        }
    };
    let mut line_start = 0;
    for line in code.split_inclusive('\n') {
        let mut from = 0;
        while let Some(at) = line[from..].find('=').map(|at| from + at) {
            let before = line[..at].bytes().next_back();
            let after = line.as_bytes().get(at + 1);
            from = at + 1;
            if after == Some(&b'=') || after == Some(&b'>') {
                from += 1;
                continue;
            }
            if before.is_some_and(|byte| b"=!<>~+-*/%.|&^".contains(&byte)) {
                continue;
            }
            let mut name = line[..at].trim_end();
            // The type that is written behind a name.
            if let Some((left, kind)) = name.rsplit_once(':')
                && !left.ends_with(':')
                && !kind.contains(['(', ')', ','])
                && left.ends_with(|c: char| c.is_alphanumeric() || c == '_')
            {
                name = left;
            }
            add(line_start + name.len(), line_start + at + 1, false);
        }
        let words = line.trim_start().trim_start_matches(['}', ' ']);
        if let Some(rest) = words.strip_prefix("for").filter(|rest| rest.starts_with([' ', '('])).or(words.strip_prefix("foreach")) {
            let offset = line_start + line.len() - rest.len();
            for word in [" in ", " of ", " : "] {
                if let Some(at) = rest.find(word) {
                    add(offset + rest[..at].trim_end().len(), offset + at + word.len(), true);
                    break;
                }
            }
        }
        line_start += line.len();
    }
    found
}

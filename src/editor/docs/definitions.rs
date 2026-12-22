//! API definitions in the reader's language.
//!
//! Manual pages carry one shared definition, written in Luau type notation.
//! Readers of another language see the same types from their own generated
//! bindings instead. A definition their binding doesn't have is left out.
use crate::ProjectLanguage;
use std::collections::HashSet;

/// Starts the paragraph in front of a shared definition.
const LABEL: &str = "**Shared API contract";

/// The title readers see above a definition.
const TITLE: &str = "**Definition**";

/// Replace every shared Luau definition in a page with `language`'s own.
pub(super) fn localize(source: &str, language: ProjectLanguage) -> String {
    let mut output = String::with_capacity(source.len());
    let mut lines = source.lines().peekable();
    while let Some(line) = lines.next() {
        if !line.starts_with(LABEL) {
            output.push_str(line);
            output.push('\n');
            continue;
        }
        while lines.next_if(|next| next.trim().is_empty()).is_some() {}
        if lines.next_if(|next| next.trim() == "```luau").is_none() {
            continue;
        }
        let mut shared = String::new();
        for line in lines.by_ref().take_while(|line| line.trim() != "```") {
            shared.push_str(line);
            shared.push('\n');
        }
        let definition = if language == ProjectLanguage::Luau {
            Some(shared)
        } else {
            translate(&shared, language)
        };
        if let Some(definition) = definition {
            let tag = match language {
                // The JavaScript binding is a TypeScript declaration file.
                ProjectLanguage::JavaScript => "typescript",
                _ => language.code_tag(),
            };
            output.push_str(&format!("{TITLE}\n\n```{tag}\n{}\n```\n", definition.trim_end()));
        }
    }
    output
}

/// Inline code in the reader's spelling: `nil` and method-call colons are Luau.
pub(super) fn localize_code(text: String, language: ProjectLanguage) -> String {
    if language == ProjectLanguage::Luau {
        return text;
    }
    if text == "nil" {
        return match language {
            ProjectLanguage::Python | ProjectLanguage::Rust => "None",
            ProjectLanguage::C => "NULL",
            ProjectLanguage::Cpp => "nullopt",
            _ => "null",
        }
        .to_string();
    }
    let bytes = text.as_bytes();
    let word = |byte: Option<&u8>| byte.is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_');
    let mut output = String::with_capacity(text.len());
    for (index, character) in text.char_indices() {
        // `object:method(`, but not `name: type` or `a:b`.
        let method = character == ':' && index > 0 && word(bytes.get(index - 1)) && {
            let rest = &bytes[index + 1..];
            let length = rest.iter().take_while(|byte| word(Some(byte))).count();
            length > 0 && !rest[0].is_ascii_digit() && rest.get(length) == Some(&b'(')
        };
        output.push(if method { '.' } else { character });
    }
    output
}

fn translate(shared: &str, language: ProjectLanguage) -> Option<String> {
    let members = members(shared);
    let mut found = Vec::new();
    for name in shared.lines().filter_map(|line| line.strip_prefix("export type ")) {
        let name: String = name.chars().take_while(|ch| ch.is_alphanumeric() || *ch == '_').collect();
        found.extend(match language {
            ProjectLanguage::Luau => None,
            ProjectLanguage::Python => python(&name),
            ProjectLanguage::JavaScript | ProjectLanguage::TypeScript => typescript(&name),
            ProjectLanguage::CSharp => csharp(&name),
            ProjectLanguage::Rust => rust(&name, &members),
            ProjectLanguage::C => c(&name, &members),
            ProjectLanguage::Cpp => cpp(&name),
        });
    }
    if found.is_empty() {
        // Global functions, listed as `name(parameters) -> result`.
        for name in shared.lines().filter_map(|line| line.split_once('(')).map(|(name, _)| name) {
            if name.is_empty() || !name.chars().all(|ch| ch.is_alphanumeric()) {
                continue;
            }
            found.extend(match language {
                ProjectLanguage::Python => line_starting(PYTHON, &format!("def {name}(")),
                ProjectLanguage::JavaScript | ProjectLanguage::TypeScript => {
                    line_starting(TYPESCRIPT, &format!("declare function {name}("))
                }
                _ => None,
            });
        }
    }
    (!found.is_empty()).then(|| found.join("\n\n"))
}

const PYTHON: &str = include_str!("../../project_template/neolove.pyi");
const TYPESCRIPT: &str = include_str!("../../project_template/neolove.d.ts");
const CSHARP: &str = include_str!("../../project_template/Engine.cs");
use crate::native_module::{SDK_C_API as C, SDK_CPP_API as CPP, SDK_RUST_API as RUST};

/// Spelling shared by every binding's naming style.
fn plain(name: &str) -> String {
    name.chars().filter(|ch| *ch != '_').flat_map(char::to_lowercase).collect()
}

/// Every `name:` in the shared definition.
fn members(shared: &str) -> HashSet<String> {
    let mut names = HashSet::new();
    for line in shared.lines() {
        let mut parts = line.split(':').peekable();
        while let Some(part) = parts.next() {
            if parts.peek().is_none() {
                break;
            }
            let part = part.trim_end_matches('?');
            let start = part
                .rfind(|ch: char| !ch.is_alphanumeric() && ch != '_')
                .map_or(0, |index| index + 1);
            if start < part.len() {
                names.insert(plain(&part[start..]));
            }
        }
    }
    names
}

fn is_member(function: &str, members: &HashSet<String>) -> bool {
    let is = |name: &str| members.contains(&plain(name));
    is(function)
        || ["get_", "set_"].iter().any(|prefix| function.strip_prefix(prefix).is_some_and(is))
}

fn is_internal(line: &str) -> bool {
    let line = line.to_ascii_lowercase();
    line.contains("neolove_component") || line.contains("neolovecomponent") || line.contains("neolove_rendering")
}

fn line_starting(source: &'static str, start: &str) -> Option<String> {
    source.lines().find(|line| line.starts_with(start)).map(str::to_string)
}

/// Lines from the one `opens` accepts through the one `closes` accepts.
fn block(
    source: &'static str,
    opens: impl Fn(&str) -> bool,
    closes: impl Fn(&str) -> bool,
) -> Option<Vec<&'static str>> {
    let mut lines = source.lines().skip_while(|line| !opens(line));
    let mut found = vec![lines.next()?];
    if closes(found[0]) {
        return Some(found);
    }
    for line in lines {
        found.push(line);
        if closes(line) {
            break;
        }
    }
    Some(found)
}

/// Whether `line` declares exactly `name` after `keyword`.
fn declares(line: &str, keyword: &str, name: &str) -> bool {
    line.split_once(keyword)
        .and_then(|(_, rest)| rest.strip_prefix(name))
        .is_some_and(|rest| !rest.starts_with(|ch: char| ch.is_alphanumeric() || ch == '_'))
}

fn python(name: &str) -> Option<String> {
    if let Some(alias) = line_starting(PYTHON, &format!("{name}: TypeAlias")) {
        return Some(alias);
    }
    let mut lines = PYTHON
        .lines()
        .skip_while(|line| !(line.starts_with("class ") && declares(line, "class ", name)));
    let mut output = lines.next()?.to_string();
    let mut empty = true;
    for line in lines.take_while(|line| line.is_empty() || line.starts_with(' ')) {
        if line.is_empty() || is_internal(line) {
            continue;
        }
        if line.trim() == "..." {
            output.push_str(" ...");
        } else {
            output.push('\n');
            output.push_str(line);
        }
        empty = false;
    }
    if empty {
        output.push_str(" ...");
    }
    Some(output)
}

fn typescript(name: &str) -> Option<String> {
    let lines = block(
        TYPESCRIPT,
        |line| line.starts_with("type ") && declares(line, "type ", name),
        |line| line.ends_with(';') && !line.starts_with(' '),
    )?;
    Some(lines.into_iter().filter(|line| !is_internal(line)).collect::<Vec<_>>().join("\n"))
}

fn csharp(name: &str) -> Option<String> {
    let lines = block(
        CSHARP,
        |line| line.starts_with("public ") && declares(line, "class ", name),
        |line| line == "}",
    )?;
    let constructor = format!("public {name}(EngineValue ");
    let mut output = Vec::new();
    for line in lines {
        if is_internal(line) || line.contains(&constructor) {
            continue;
        }
        // Signatures only: how a member reaches the engine is noise here.
        output.push(if let Some((property, accessors)) = line.split_once(" { get => ") {
            let set = if accessors.contains(" set => ") { " set;" } else { "" };
            format!("{property} {{ get;{set} }}")
        } else if let Some((method, _)) = line.split_once(") => ") {
            format!("{method});")
        } else {
            line.to_string()
        });
    }
    Some(output.join("\n"))
}

fn cpp(name: &str) -> Option<String> {
    let lines = block(
        CPP,
        |line| {
            ["class ", "struct ", "enum class "]
                .iter()
                .any(|keyword| line.starts_with(keyword) && declares(line, keyword, name))
                && line.contains('{')
        },
        |line| line.ends_with("};"),
    )?;
    let explicit = format!("explicit {name}(");
    let default = format!("{name}() = default;");
    Some(
        lines
            .into_iter()
            .filter(|line| !is_internal(line) && !line.contains(&explicit) && !line.contains(&default))
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

/// `line` up to its body.
fn signature(line: &str) -> String {
    match line.split_once(" { ") {
        Some((signature, _)) => format!("{signature};"),
        None => line.to_string(),
    }
}

fn rust(name: &str, members: &HashSet<String>) -> Option<String> {
    if let Some(record) = block(
        RUST,
        |line| line.starts_with("pub struct ") && declares(line, "struct ", name) && line.contains('{'),
        |line| line.ends_with('}'),
    ) {
        return Some(record.join("\n"));
    }
    let open = format!("impl {name} {{");
    let methods: Vec<String> = block(RUST, |line| line == open, |line| line == "}")?
        .into_iter()
        .filter(|line| {
            line.trim_start().strip_prefix("pub fn ").is_some_and(|rest| {
                let function: String =
                    rest.chars().take_while(|ch| ch.is_alphanumeric() || *ch == '_').collect();
                is_member(&function, members) && !is_internal(&function)
            })
        })
        .map(signature)
        .collect();
    (!methods.is_empty()).then(|| format!("impl {name} {{\n{}\n}}", methods.join("\n")))
}

fn c(name: &str, members: &HashSet<String>) -> Option<String> {
    let handle = format!("typedef struct NeoApi{name} {{ NeoValue raw; }}");
    if let Some(record) = block(
        C,
        |line| {
            line.starts_with("typedef struct ")
                && declares(line, "struct NeoApi", name)
                && line.contains('{')
                && !line.starts_with(&handle)
        },
        |line| line.contains('}'),
    ) {
        return Some(record.join("\n"));
    }
    let receiver = format!("(NeoApi{name} object");
    let functions: Vec<String> = C
        .lines()
        .filter_map(|line| line.strip_prefix("static inline "))
        .filter(|line| {
            let Some((head, rest)) = line.split_once(&receiver) else { return false };
            if !rest.starts_with([')', ',']) || is_internal(head) {
                return false;
            }
            let function = head.rsplit([' ', '*']).next().unwrap_or("");
            // The function's prefix is the type's name in snake case.
            let mut skipped = String::new();
            let mut parts = function.trim_start_matches("neo_api_");
            while skipped.len() < name.len() {
                let Some((part, rest)) = parts.split_once('_') else { return false };
                skipped.push_str(part);
                parts = rest;
            }
            is_member(parts, members)
        })
        .map(signature)
        .collect();
    (!functions.is_empty()).then(|| functions.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SLIDER: &str = "# Slider\n\n**Shared API contract (Luau type notation):**\n\n```luau\nexport type Slider = BaseDrawableComponent & {\n    min: number,\n    setValue: (self: Slider, value: number) -> (),\n}\n```\n\nAfter.\n";

    #[test]
    fn definitions_are_written_in_the_readers_language() {
        for (language, tag, expected) in [
            (ProjectLanguage::Luau, "luau", "min: number,"),
            (ProjectLanguage::Python, "python", "    min: float"),
            (ProjectLanguage::CSharp, "csharp", "public double Min { get; set; }"),
            (ProjectLanguage::JavaScript, "typescript", "min: number;"),
            (ProjectLanguage::TypeScript, "typescript", "min: number;"),
            (ProjectLanguage::Rust, "rust", "pub fn min(&self) -> Result<f64>;"),
            (ProjectLanguage::C, "c", "double neo_api_slider_get_min(NeoApiSlider object);"),
            (ProjectLanguage::Cpp, "cpp", "double min() const;"),
        ] {
            let page = localize(SLIDER, language);
            assert!(page.contains(&format!("```{tag}\n")), "{page}");
            assert!(page.contains(expected), "{}: {page}", language.label());
            assert!(page.contains("After."), "{page}");
            assert!(!page.contains("contract"), "{page}");
            assert_eq!(page.contains("luau"), language == ProjectLanguage::Luau);
        }
    }

    #[test]
    fn a_definition_the_binding_lacks_is_left_out() {
        let source = SLIDER.replace("Slider", "NotInAnyBinding");
        for language in ProjectLanguage::ALL.into_iter().skip(1) {
            let page = localize(&source, language);
            assert!(!page.contains("```") && !page.contains("Definition"), "{page}");
            assert!(page.contains("After."));
        }
    }

    #[test]
    fn inline_code_uses_the_readers_spelling() {
        let code = |text: &str, language| localize_code(text.to_string(), language);
        assert_eq!(code("nil", ProjectLanguage::Python), "None");
        assert_eq!(code("nil", ProjectLanguage::CSharp), "null");
        assert_eq!(code("task:getResult()", ProjectLanguage::Python), "task.getResult()");
        assert_eq!(code("task:getResult()", ProjectLanguage::Luau), "task:getResult()");
        assert_eq!(code("name: string", ProjectLanguage::Python), "name: string");
        assert_eq!(code("builtin:grid", ProjectLanguage::Python), "builtin:grid");
        assert_eq!(code("http://x(y)", ProjectLanguage::Python), "http://x(y)");
    }
}

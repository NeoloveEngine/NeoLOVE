//! The files that let code editors understand a project: the engine's
//! declarations, and the settings that point each language's tools at them.
//!
//! `neolove new`, `neolove api` and the language server all come here. Files
//! that NeoLOVE generates are replaced. In files that people edit, such as
//! `.vscode/settings.json`, only what is missing is added.
use crate::ProjectLanguage;
use serde_json::{Value as Json, json};
use std::path::{Path, PathBuf};

/// Gives Luau's language server the types of the engine's callbacks.
const LUAU_TYPES: &str = include_str!("project_template/neolove_types.luau");
const PYRIGHT: &str = include_str!("project_template/pyrightconfig.json");
const LUAU_SETTINGS: &str = include_str!("project_template/vscode_settings.json");

/// Brings everything up to date and returns the files that changed.
pub(crate) fn refresh(root: &Path) -> Result<Vec<PathBuf>, String> {
    let language = ProjectLanguage::read(root)?;
    let mut changed = Vec::new();
    let mut write = |path: PathBuf, text: &str| -> Result<(), String> {
        if crate::write_text_if_changed(&path, text)
            .map_err(|error| format!("could not write {}: {error}", path.display()))?
        {
            changed.push(path);
        }
        Ok(())
    };
    if language == ProjectLanguage::Luau {
        write(root.join("types/neolove_types.luau"), LUAU_TYPES)?;
    }
    // Pyright's own file, because editors other than VS Code read it as well.
    if language == ProjectLanguage::Python
        && !root.join("pyrightconfig.json").exists()
        && !std::fs::read_to_string(root.join("pyproject.toml"))
            .is_ok_and(|text| text.contains("[tool.pyright"))
    {
        write(root.join("pyrightconfig.json"), PYRIGHT)?;
    }
    let native = language.is_native() || crate::native_module::has_sources(root);
    for (path, wanted) in [
        (".vscode/settings.json", settings(root, language, native)),
        (".vscode/extensions.json", json!({ "recommendations": extensions(root, language, native) })),
    ] {
        let path = root.join(path);
        let old = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(format!("could not read {}: {error}", path.display())),
        };
        // A file that can't be understood is somebody's work in progress.
        if let Some(new) = add_missing(&old, &wanted) {
            write(path, &new)?;
        }
    }
    Ok(changed)
}

/// Which of the languages in `native/` a project uses.
fn native_languages(root: &Path, language: ProjectLanguage) -> (bool, bool) {
    let rust = language == ProjectLanguage::Rust || root.join("native/Cargo.toml").is_file();
    (rust, language != ProjectLanguage::Rust && !rust)
}

fn settings(root: &Path, language: ProjectLanguage, native: bool) -> Json {
    let mut settings = match language {
        ProjectLanguage::Luau => serde_json::from_str(LUAU_SETTINGS).unwrap_or_else(|_| json!({})),
        ProjectLanguage::Python => json!({ "python.analysis.extraPaths": ["types"] }),
        _ => json!({}),
    };
    if native {
        let (rust, c) = native_languages(root, language);
        if rust {
            settings["rust-analyzer.linkedProjects"] = json!(["native/Cargo.toml"]);
            // A folder of its own, so that checking the code never holds up Play.
            settings["rust-analyzer.cargo.targetDir"] = json!(true);
        }
        if c {
            // For Microsoft's C/C++ extension; clangd reads compile_flags.txt.
            settings["C_Cpp.default.includePath"] =
                json!(["${workspaceFolder}/native/sdk", "${workspaceFolder}/native/src"]);
            settings["C_Cpp.default.cStandard"] = json!("c11");
            settings["C_Cpp.default.cppStandard"] = json!("c++17");
        }
    }
    settings
}

/// The extensions that know each language. VS Code offers to install them.
fn extensions(root: &Path, language: ProjectLanguage, native: bool) -> Vec<&'static str> {
    let mut extensions = match language {
        ProjectLanguage::Luau => vec!["JohnnyMorganz.luau-lsp"],
        ProjectLanguage::Python => vec!["ms-python.python", "ms-python.vscode-pylance"],
        ProjectLanguage::CSharp => vec!["ms-dotnettools.csharp"],
        _ => Vec::new(),
    };
    if native {
        let (rust, c) = native_languages(root, language);
        if rust {
            extensions.push("rust-lang.rust-analyzer");
        }
        if c {
            extensions.push("ms-vscode.cpptools");
        }
    }
    extensions
}

/// `text`, a JSON object that may have comments, with the keys of `wanted` that
/// it lacks. The rest stays as it was written. `None` if it isn't an object.
fn add_missing(text: &str, wanted: &Json) -> Option<String> {
    let wanted = wanted.as_object()?;
    if text.trim().is_empty() {
        return Some(format!("{}\n", serde_json::to_string_pretty(wanted).ok()?));
    }
    let plain = plain_json(text);
    let existing: Json = serde_json::from_str(&plain).ok()?;
    let existing = existing.as_object()?;
    let missing: serde_json::Map<String, Json> = wanted
        .iter()
        .filter(|(key, _)| !existing.contains_key(*key))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    if missing.is_empty() {
        return Some(text.to_owned());
    }
    let close = plain.rfind('}')?;
    // Right behind the last value, in front of a comment that follows it.
    let last = plain[..close].trim_end().len();
    let comma = if existing.is_empty() || text[last..close].trim_start().starts_with(',') {
        ""
    } else {
        ","
    };
    let added = serde_json::to_string_pretty(&missing).ok()?;
    let added = added.trim_start_matches('{').trim_end_matches('}').trim_end();
    let between = text[last..close].trim_end();
    Some(format!("{}{comma}{between}{added}\n{}", &text[..last], &text[close..]))
}

/// `text` as strict JSON: comments and commas behind the last item become
/// spaces, so that every byte keeps its place.
fn plain_json(text: &str) -> String {
    let mut bytes = text.as_bytes().to_vec();
    let mut at = 0;
    let mut comma = None;
    while at < bytes.len() {
        match bytes[at] {
            b'"' => {
                comma = None;
                at += 1;
                while at < bytes.len() && bytes[at] != b'"' {
                    at += if bytes[at] == b'\\' { 2 } else { 1 };
                }
            }
            b'/' if matches!(bytes.get(at + 1), Some(b'/' | b'*')) => {
                let line = bytes[at + 1] == b'/';
                let end = if line {
                    text[at..].find('\n').map(|length| at + length)
                } else {
                    text[at + 2..].find("*/").map(|length| at + length + 4)
                }
                .unwrap_or(bytes.len());
                for byte in &mut bytes[at..end] {
                    if *byte != b'\n' {
                        *byte = b' ';
                    }
                }
                at = end;
                continue;
            }
            b',' => comma = Some(at),
            b'}' | b']' => {
                if let Some(comma) = comma.take() {
                    bytes[comma] = b' ';
                }
            }
            byte if byte.is_ascii_whitespace() => {}
            _ => comma = None,
        }
        at += 1;
    }
    String::from_utf8(bytes).unwrap_or_else(|_| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_added_without_touching_what_is_there() {
        let wanted = json!({ "a": [1], "b": true });
        let read = |text: &str| -> Json {
            serde_json::from_str(&plain_json(text)).unwrap_or_else(|error| panic!("{error}: {text}"))
        };
        for (old, kept) in [
            ("{}\n", ""),
            ("{\n  \"b\": false\n}\n", "\"b\": false"),
            ("{\n  \"b\": false, // mine }\n}\n", "// mine }"),
            ("{\n  \"z\": \"// no, comment\", /* ü */\n}\n", "/* ü */"),
            ("{ \"z\": {\"b\": [1, 2,],} } // }", "} // }"),
        ] {
            let new = add_missing(old, &wanted).expect("an object");
            assert!(new.contains(kept), "{new}");
            let (old, new) = (read(old), read(&new));
            assert_eq!(new["a"], json!([1]));
            for (key, value) in old.as_object().expect("an object") {
                assert_eq!(new[key], *value);
            }
            assert_eq!(new["b"], old.get("b").cloned().unwrap_or(json!(true)));
        }
        let complete = "{ \"b\": 1,\n\"a\": 2 }";
        assert_eq!(add_missing(complete, &wanted).as_deref(), Some(complete));
        assert_eq!(add_missing("{ \"unfinished\": ", &wanted), None);
        assert_eq!(add_missing("[1]", &wanted), None);
    }
}

//! All C# files of a project are compiled together, so two classes with the
//! same name keep the whole game from starting. This finds them before a
//! package is installed.
use std::{collections::HashMap, path::Path};

/// Why the C# files in `new` can't join those of the project. `replaced` is the
/// folder they will take the place of.
pub(super) fn find(root: &Path, replaced: &Path, new: &Path) -> Option<String> {
    let added = classes(new, None);
    if added.is_empty() {
        return None;
    }
    let present = classes(root, Some(replaced));
    let mut clashes: Vec<_> = added
        .into_iter()
        .filter_map(|(name, file)| Some((present.get(&name)?.clone(), name, file)))
        .collect();
    clashes.sort();
    let (theirs, name, file) = clashes.into_iter().next()?;
    Some(format!(
        "its {file} has a class {name}, and so does {theirs}; C# allows only one"
    ))
}

/// The classes in the C# files of a folder, and the files.
fn classes(root: &Path, except: Option<&Path>) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut folders = vec![root.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                let skipped = name.starts_with('.')
                    || matches!(&*name, "dist" | "bin" | "obj" | "types" | "node_modules");
                if !skipped && except != Some(path.as_path()) {
                    folders.push(path);
                }
            } else if kind.is_file()
                && name.ends_with(".cs")
                && let Ok(text) = std::fs::read_to_string(&path)
            {
                let relative = path.strip_prefix(root).unwrap_or(&path);
                let relative = relative.to_string_lossy().replace('\\', "/");
                for class in declared(&text) {
                    out.insert(class, relative.clone());
                }
            }
        }
    }
    out
}

/// The types that a C# file declares outside of others, with their namespaces.
pub(super) fn declared(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    // The namespaces that are open, and the depth of braces that they end at.
    let mut spaces: Vec<(String, usize)> = Vec::new();
    let mut depth = 0usize;
    let mut words = Words(text);
    let mut partial = false;
    while let Some(word) = words.next() {
        match word {
            "{" => depth += 1,
            "}" => {
                depth = depth.saturating_sub(1);
                spaces.retain(|(_, end)| *end <= depth);
            }
            "namespace" => {
                let mut name = String::new();
                for part in words.by_ref() {
                    match part {
                        ";" => {
                            spaces.push((name, 0));
                            break;
                        }
                        "{" => {
                            depth += 1;
                            spaces.push((name, depth));
                            break;
                        }
                        part => name += part,
                    }
                }
            }
            "partial" => {
                partial = true;
                continue;
            }
            "class" | "struct" | "interface" | "enum" | "record"
                if depth == spaces.last().map_or(0, |(_, depth)| *depth) =>
            {
                let mut name = words.next().unwrap_or_default();
                if word == "record" && matches!(name, "class" | "struct") {
                    name = words.next().unwrap_or_default();
                }
                if !partial && name.starts_with(|c: char| c.is_alphabetic() || c == '_') {
                    let spaces: String = spaces
                        .iter()
                        .map(|(space, _)| format!("{space}."))
                        .collect();
                    out.push(spaces + name);
                }
            }
            _ => {}
        }
        partial = false;
    }
    out
}

/// The words and signs of C# code, without comments, strings and spaces.
struct Words<'a>(&'a str);

impl<'a> Iterator for Words<'a> {
    type Item = &'a str;
    fn next(&mut self) -> Option<&'a str> {
        loop {
            self.0 = self.0.trim_start();
            let text = self.0;
            let first = text.chars().next()?;
            let after = |found: Option<usize>, length: usize| {
                found.map_or("", |place| text.get(place + length..).unwrap_or(""))
            };
            if text.starts_with("//") || first == '#' {
                self.0 = after(text.find('\n'), 1);
            } else if text.starts_with("/*") {
                self.0 = after(text.find("*/"), 2);
            } else if let Some(rest) = text.strip_prefix("\"\"\"") {
                self.0 = after(rest.find("\"\"\"").map(|place| place + 3), 3);
            } else if first == '"' || first == '\'' {
                let mut escaped = false;
                let end = text[1..].find(|c: char| {
                    let ends = !escaped && (c == first || c == '\n');
                    escaped = !escaped && c == '\\';
                    ends
                });
                self.0 = after(end, 2);
            } else {
                let end = if first.is_alphanumeric() || first == '_' {
                    text.find(|c: char| !(c.is_alphanumeric() || c == '_'))
                        .unwrap_or(text.len())
                } else {
                    first.len_utf8()
                };
                let (word, rest) = text.split_at(end);
                self.0 = rest;
                return Some(word);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::declared;

    #[test]
    fn classes_are_found_with_their_namespaces() {
        let text = r#"
            using System; // class No
            /* class No */
            public class One : Component { class Inner {} string s = "class No {"; char c = '{'; }
            partial class Two {}
            namespace A.B { enum Three { X } public record struct Four(int X); }
            namespace C;
            interface Five {}
        "#;
        assert_eq!(declared(text), ["One", "A.B.Three", "A.B.Four", "C.Five"]);
    }
}

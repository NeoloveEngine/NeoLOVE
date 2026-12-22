//! Starter files for Native projects and the event-handler stubs the designer
//! inserts when a control is double-clicked (like WinForms' code-behind).

use super::form::{self, Form};
use crate::ProjectLanguage;
use std::path::Path;

/// Generated handlers go directly above the line containing this marker.
pub(crate) const MARKER: &str = "@neolove-handlers";
/// C keeps handler functions at file scope, above this second marker.
const C_FUNCTIONS_MARKER: &str = "@neolove-handler-functions";

/// Write `forms/main.form.json` and the language's entry script. For Rust, C
/// and C++ the caller first creates the `native/` crate or sources; this then
/// replaces the generated start file with the forms version.
pub(crate) fn create_project(
    root: &Path,
    title: &str,
    language: ProjectLanguage,
) -> Result<(), String> {
    Form::starter(title).save(&form::main_form_path(root))?;
    let path = root.join(language.entry());
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("could not create {}: {error}", parent.display()))?;
    }
    std::fs::write(&path, entry_script(language))
        .map_err(|error| format!("could not write {}: {error}", path.display()))
}

fn entry_script(language: ProjectLanguage) -> String {
    match language {
        ProjectLanguage::Luau => format!(
            "-- Your app's script. Open the Native designer (neolove editor) to lay out\n\
             -- forms/main.form.json; double-clicking a control adds a handler here.\n\
             -- forms.get(control, property) and forms.set(control, property, value)\n\
             -- read and change controls (text, checked, value, selectedIndex, items, ...).\n\
             \n\
             forms.on(\"helloButton\", \"click\", function()\n\
             \tlocal name = forms.get(\"nameBox\", \"text\")\n\
             \tif name == \"\" then\n\
             \t\tname = \"world\"\n\
             \tend\n\
             \tforms.set(\"output\", \"text\", \"Hello, \" .. name .. \"!\")\n\
             end)\n\
             \n\
             -- {MARKER} (the designer inserts new handlers above this line)\n"
        ),
        ProjectLanguage::Python => format!(
            "# Your app's script. Open the Native designer (neolove editor) to lay out\n\
             # forms/main.form.json; double-clicking a control adds a handler here.\n\
             from neolove import forms\n\
             \n\
             \n\
             def helloButton_click(control):\n\
             \x20   name = forms.get(\"nameBox\", \"text\") or \"world\"\n\
             \x20   forms.set(\"output\", \"text\", f\"Hello, {{name}}!\")\n\
             \n\
             \n\
             forms.on(\"helloButton\", \"click\", helloButton_click)\n\
             \n\
             # {MARKER} (the designer inserts new handlers above this line)\n"
        ),
        ProjectLanguage::JavaScript | ProjectLanguage::TypeScript => format!(
            "// Your app's script. Open the Native designer (neolove editor) to lay out\n\
             // forms/main.form.json; double-clicking a control adds a handler here.\n\
             \n\
             forms.on(\"helloButton\", \"click\", () => {{\n\
             \x20   const name = forms.get(\"nameBox\", \"text\") || \"world\";\n\
             \x20   forms.set(\"output\", \"text\", `Hello, ${{name}}!`);\n\
             }});\n\
             \n\
             // {MARKER} (the designer inserts new handlers above this line)\n"
        ),
        ProjectLanguage::CSharp => format!(
            "// Your app's script. Open the Native designer (neolove editor) to lay out\n\
             // forms/main.form.json; double-clicking a control adds a handler here.\n\
             using System;\n\
             using NeoLOVE;\n\
             \n\
             public class Game : IGame\n\
             {{\n\
             \x20   public void Start(GameContext game)\n\
             \x20   {{\n\
             \x20       var forms = game.forms;\n\
             \x20       forms.on(\"helloButton\", \"click\", (Action<string>)(control =>\n\
             \x20       {{\n\
             \x20           string name = forms.get(\"nameBox\", \"text\");\n\
             \x20           forms.set(\"output\", \"text\", $\"Hello, {{(name == \"\" ? \"world\" : name)}}!\");\n\
             \x20       }}));\n\
             \n\
             \x20       // {MARKER} (the designer inserts new handlers above this line)\n\
             \x20   }}\n\
             }}\n"
        ),
        ProjectLanguage::Rust => format!(
            "//! Your app's start function, registered in lib.rs with\n\
             //! `native.on_start(game::start)`. Double-clicking a control in the\n\
             //! Native designer adds a handler here.\n\
             use neolove::{{function, global, Value}};\n\
             \n\
             pub fn start() -> neolove::Result<()> {{\n\
             \x20   let forms = global(\"forms\")?;\n\
             \x20   forms.invoke(\"on\", (\"helloButton\", \"click\", function(|_| {{\n\
             \x20       let forms = global(\"forms\")?;\n\
             \x20       let name = forms.invoke(\"get\", (\"nameBox\", \"text\"))?;\n\
             \x20       let name = name.as_str().filter(|name| !name.is_empty()).unwrap_or(\"world\").to_string();\n\
             \x20       forms.invoke(\"set\", (\"output\", \"text\", format!(\"Hello, {{name}}!\")))?;\n\
             \x20       Ok(Value::Nil)\n\
             \x20   }})))?;\n\
             \n\
             \x20   // {MARKER} (the designer inserts new handlers above this line)\n\
             \x20   Ok(())\n\
             }}\n"
        ),
        ProjectLanguage::Cpp => format!(
            "// Your app's start function, registered in main.cpp. Double-clicking a\n\
             // control in the Native designer adds a handler here.\n\
             #include \"neolove.hpp\"\n\
             \n\
             extern \"C\" void game_start(void *user) {{\n\
             \x20   (void)user;\n\
             \x20   neo::Value forms = neo::global(\"forms\");\n\
             \x20   forms.invoke(\"on\", \"helloButton\", \"click\", neo::function([](neo::Args) {{\n\
             \x20       neo::Value forms = neo::global(\"forms\");\n\
             \x20       std::string name = forms.invoke(\"get\", \"nameBox\", \"text\").string();\n\
             \x20       if (name.empty()) name = \"world\";\n\
             \x20       forms.invoke(\"set\", \"output\", \"text\", \"Hello, \" + name + \"!\");\n\
             \x20   }}));\n\
             \n\
             \x20   // {MARKER} (the designer inserts new handlers above this line)\n\
             }}\n"
        ),
        ProjectLanguage::C => format!(
            "/* Your app's start function, registered in main.c. Double-clicking a\n\
             \x20* control in the Native designer adds a handler here. */\n\
             #include \"neolove.h\"\n\
             #include <stdio.h>\n\
             \n\
             static NeoValue helloButton_click(const NeoValue *args, size_t count, void *user) {{\n\
             \x20   (void)args; (void)count; (void)user;\n\
             \x20   NeoValue forms = neo_global(\"forms\");\n\
             \x20   NeoValue get[2] = {{neo_string(\"nameBox\"), neo_string(\"text\")}};\n\
             \x20   const char *name = neo_to_string(neo_invoke(forms, \"get\", get, 2));\n\
             \x20   char greeting[512];\n\
             \x20   snprintf(greeting, sizeof greeting, \"Hello, %s!\", name[0] ? name : \"world\");\n\
             \x20   NeoValue set[3] = {{neo_string(\"output\"), neo_string(\"text\"), neo_string(greeting)}};\n\
             \x20   neo_invoke(forms, \"set\", set, 3);\n\
             \x20   return neo_nil();\n\
             }}\n\
             \n\
             /* {C_FUNCTIONS_MARKER} (the designer inserts handler functions above this line) */\n\
             \n\
             void game_start(void *user) {{\n\
             \x20   (void)user;\n\
             \x20   NeoValue forms = neo_global(\"forms\");\n\
             \x20   NeoValue on[3] = {{neo_string(\"helloButton\"), neo_string(\"click\"), neo_function(helloButton_click, NULL)}};\n\
             \x20   neo_invoke(forms, \"on\", on, 3);\n\
             \n\
             \x20   /* {MARKER} (the designer inserts new handlers above this line) */\n\
             }}\n"
        ),
    }
}

/// An identifier for a handler function: `settings.ok` + `click` becomes
/// `settings_ok_click`.
fn function_name(control: &str, event: &str) -> String {
    format!("{}_{event}", control.replace('.', "_"))
}

/// The handler stub for `control`'s `event`, before indentation. Pointer
/// handlers (mouse events, Image/Canvas clicks) also receive `x` and `y`.
fn handler_stub(language: ProjectLanguage, control: &str, event: &str, pointer: bool) -> String {
    let function = function_name(control, event);
    match language {
        ProjectLanguage::Luau => {
            let params = if pointer { "control, x, y" } else { "" };
            format!("forms.on(\"{control}\", \"{event}\", function({params})\n\t\nend)\n\n")
        }
        ProjectLanguage::Python => {
            let params = if pointer { "control, x, y" } else { "control" };
            format!(
                "def {function}({params}):\n    pass\n\n\nforms.on(\"{control}\", \"{event}\", {function})\n\n"
            )
        }
        ProjectLanguage::JavaScript | ProjectLanguage::TypeScript => {
            let params = if pointer { "(control, x, y)" } else { "()" };
            format!("forms.on(\"{control}\", \"{event}\", {params} => {{\n    \n}});\n\n")
        }
        ProjectLanguage::CSharp if pointer => format!(
            "forms.on(\"{control}\", \"{event}\", (Action<string, double, double>)((control, x, y) =>\n{{\n    \n}}));\n\n"
        ),
        ProjectLanguage::CSharp => format!(
            "forms.on(\"{control}\", \"{event}\", (Action<string>)(control =>\n{{\n    \n}}));\n\n"
        ),
        ProjectLanguage::Rust if pointer => format!(
            "forms.invoke(\"on\", (\"{control}\", \"{event}\", function(|args| {{\n    // args: control name, x, y\n    let _ = args;\n    Ok(Value::Nil)\n}})))?;\n\n"
        ),
        ProjectLanguage::Rust => format!(
            "forms.invoke(\"on\", (\"{control}\", \"{event}\", function(|_| {{\n    \n    Ok(Value::Nil)\n}})))?;\n\n"
        ),
        ProjectLanguage::Cpp => format!(
            "forms.invoke(\"on\", \"{control}\", \"{event}\", neo::function([](neo::Args) {{\n    \n}}));\n\n"
        ),
        ProjectLanguage::C => format!(
            "NeoValue {function}_on[3] = {{neo_string(\"{control}\"), neo_string(\"{event}\"), neo_function({function}, NULL)}};\nneo_invoke(forms, \"on\", {function}_on, 3);\n\n"
        ),
    }
}

/// What [`insert_handler`] did.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Inserted {
    Added,
    /// The script already registers this control's event.
    Exists,
}

/// Add a handler for `control`'s `event` to the project's entry script, the
/// way double-clicking a control in WinForms opens its event handler.
pub(crate) fn insert_handler(
    root: &Path,
    language: ProjectLanguage,
    control: &str,
    event: &str,
    pointer: bool,
) -> Result<Inserted, String> {
    let path = root.join(language.entry());
    let text = std::fs::read_to_string(&path)
        .map_err(|error| format!("could not read {}: {error}", path.display()))?;
    let updated = match add_handler(&text, language, control, event, pointer)? {
        Some(updated) => updated,
        None => return Ok(Inserted::Exists),
    };
    std::fs::write(&path, updated)
        .map_err(|error| format!("could not write {}: {error}", path.display()))?;
    Ok(Inserted::Added)
}

fn add_handler(
    text: &str,
    language: ProjectLanguage,
    control: &str,
    event: &str,
    pointer: bool,
) -> Result<Option<String>, String> {
    if text.contains(&registration(language, control, event)) {
        return Ok(None);
    }
    let mut text = text.to_string();
    if language == ProjectLanguage::C {
        let name = function_name(control, event);
        let function = format!(
            "static NeoValue {name}(const NeoValue *args, size_t count, void *user) {{\n    (void)args; (void)count; (void)user;\n    NeoValue forms = neo_global(\"forms\");\n    (void)forms;\n    \n    return neo_nil();\n}}\n\n"
        );
        text = insert_above(&text, C_FUNCTIONS_MARKER, &function).ok_or_else(|| {
            format!("add a /* {C_FUNCTIONS_MARKER} */ line at file scope so the designer can add handler functions")
        })?;
    }
    let stub = handler_stub(language, control, event, pointer);
    match insert_above(&text, MARKER, &stub) {
        Some(updated) => Ok(Some(updated)),
        // Scripts without a marker get handlers appended where that is valid.
        None if matches!(
            language,
            ProjectLanguage::Luau
                | ProjectLanguage::Python
                | ProjectLanguage::JavaScript
                | ProjectLanguage::TypeScript
        ) =>
        {
            let separator = if text.ends_with('\n') { "\n" } else { "\n\n" };
            Ok(Some(format!("{text}{separator}{}", stub.trim_end()) + "\n"))
        }
        None => Err(format!(
            "add a `{MARKER}` comment inside the start function so the designer knows where to add handlers"
        )),
    }
}

/// The text every handler registration for `control`'s `event` contains.
fn registration(language: ProjectLanguage, control: &str, event: &str) -> String {
    if language == ProjectLanguage::C {
        format!("neo_string(\"{control}\"), neo_string(\"{event}\")")
    } else {
        format!("\"{control}\", \"{event}\"")
    }
}

/// Insert `block` above the line containing `marker`, indented like it.
fn insert_above(text: &str, marker: &str, block: &str) -> Option<String> {
    let start = text.find(marker)?;
    let line_start = text[..start].rfind('\n').map_or(0, |index| index + 1);
    let indent: String = text[line_start..]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    let indented: String = block
        .split_inclusive('\n')
        .map(|line| {
            if line.trim().is_empty() && !line.starts_with("    ") && !line.starts_with('\t') {
                line.to_string()
            } else {
                format!("{indent}{line}")
            }
        })
        .collect();
    Some(format!("{}{indented}{}", &text[..line_start], &text[line_start..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [ProjectLanguage; 8] = [
        ProjectLanguage::Luau,
        ProjectLanguage::Python,
        ProjectLanguage::CSharp,
        ProjectLanguage::JavaScript,
        ProjectLanguage::TypeScript,
        ProjectLanguage::Rust,
        ProjectLanguage::C,
        ProjectLanguage::Cpp,
    ];

    #[test]
    fn every_template_registers_the_starter_handler_and_has_a_marker() {
        for language in ALL {
            let script = entry_script(language);
            assert!(
                script.contains(&registration(language, "helloButton", "click")),
                "{language:?}"
            );
            assert!(script.contains(MARKER), "{language:?}");
        }
    }

    #[test]
    fn handlers_are_inserted_once_above_the_marker_with_its_indent() {
        for language in ALL {
            let script = entry_script(language);
            let updated = add_handler(&script, language, "button1", "click", false)
                .unwrap()
                .expect("added");
            let handler = updated
                .find(&registration(language, "button1", "click"))
                .expect("registered");
            assert!(handler < updated.find(MARKER).unwrap(), "{language:?}");
            assert!(
                add_handler(&updated, language, "button1", "click", false)
                    .unwrap()
                    .is_none(),
                "{language:?}"
            );
        }
        let csharp = add_handler(
            &entry_script(ProjectLanguage::CSharp),
            ProjectLanguage::CSharp,
            "b",
            "click",
            false,
        )
        .unwrap()
        .unwrap();
        assert!(csharp.contains("\n        forms.on(\"b\", \"click\""));
    }

    #[test]
    fn pointer_and_dialog_handlers_get_positions_and_valid_names() {
        for language in ALL {
            let script = entry_script(language);
            let updated = add_handler(&script, language, "settings.pad", "mousedown", true)
                .unwrap()
                .expect("added");
            assert!(updated.contains(&registration(language, "settings.pad", "mousedown")), "{language:?}");
            if matches!(language, ProjectLanguage::Python | ProjectLanguage::C) {
                assert!(updated.contains("settings_pad_mousedown"), "{language:?}");
            }
        }
        let luau = add_handler(&entry_script(ProjectLanguage::Luau), ProjectLanguage::Luau, "c", "mousemove", true)
            .unwrap()
            .unwrap();
        assert!(luau.contains("function(control, x, y)"));
    }

    #[test]
    fn scripts_without_a_marker_get_appended_handlers() {
        let updated = add_handler("print('hi')", ProjectLanguage::Luau, "b", "change", false)
            .unwrap()
            .unwrap();
        assert!(updated.starts_with("print('hi')\n\nforms.on(\"b\", \"change\""));
        assert!(add_handler("class X {}", ProjectLanguage::CSharp, "b", "click", false).is_err());
    }
}

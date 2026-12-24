use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;

use mlua::{Lua, Table, Value, Variadic, VmState};

use crate::scene::{DictionaryEntry, ScriptVar, VarControl, VarKey, VarValue};

const MAX_INSPECTOR_INSTRUCTIONS: usize = 200_000;

/// The editor-relevant facts a behaviour module exposes: its `Inspector(...)`
/// fields plus whether it opted into the "Add Component" picker by calling
/// `IComponentPicker(Behaviour)` at module scope.
pub(crate) struct InspectorModule {
    pub variables: Vec<ScriptVar>,
    pub registers_component_picker: bool,
}

/// Backwards-compatible helper returning only a module's inspector variables.
pub(crate) fn parse_inspector_variables(
    source: &str,
    source_name: &str,
) -> Result<Vec<ScriptVar>, String> {
    parse_inspector_module(source, source_name).map(|module| module.variables)
}

/// Whether a behaviour script registers itself as a picker component via
/// `IComponentPicker(Behaviour)`. Parse failures resolve to `false` so a broken
/// script never blocks the picker.
pub(crate) fn script_registers_component_picker(source: &str, source_name: &str) -> bool {
    parse_inspector_module(source, source_name)
        .map(|module| module.registers_component_picker)
        .unwrap_or(false)
}

/// The length of the string or character literal `text` starts with, if it does.
/// A Rust lifetime (`'a`) or a C++ digit separator (`1'000`) is not a literal.
fn c_literal_len(text: &str) -> Option<usize> {
    let quote = text.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    if quote == '\'' {
        let mut after = text.chars().skip(1);
        if after.next()? != '\\' && after.next()? != '\'' {
            return None;
        }
    }
    let mut escaped = false;
    for (index, c) in text.char_indices().skip(1) {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == quote {
            return Some(index + 1);
        }
    }
    Some(text.len())
}

/// Remove the comments of a language with C's syntax (C#, Rust, C, C++), keeping
/// quoted text and the gaps between declarations.
fn strip_c_comments(source: &str) -> String {
    let mut clean = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(c) = rest.chars().next() {
        let used = if let Some(length) = c_literal_len(rest) {
            clean.push_str(&rest[..length]);
            length
        } else if rest.starts_with("//") {
            clean.push('\n');
            rest.find('\n').map_or(rest.len(), |end| end + 1)
        } else if let Some(comment) = rest.strip_prefix("/*") {
            clean.push(' ');
            comment.find("*/").map_or(rest.len(), |end| end + 4)
        } else {
            clean.push(c);
            c.len_utf8()
        };
        rest = &rest[used..];
    }
    clean
}

/// C# Inspector declarations are read without compiling or executing project code.
/// Literal defaults deliberately form a small, predictable authoring syntax.
fn parse_csharp_inspector(source: &str) -> Result<InspectorModule, String> {
    let mut variables = Vec::new();
    let clean = strip_c_comments(source);
    // Mask string contents at identical byte offsets so markers and semicolons
    // inside a string literal cannot become declarations.
    let mut masked = String::new();
    let mut quoted = false;
    let mut escaped = false;
    for c in clean.chars() {
        if quoted {
            masked.extend(std::iter::repeat_n(' ', c.len_utf8()));
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                quoted = false;
            }
        } else if c == '"' {
            quoted = true;
            masked.push(' ');
        } else {
            masked.push(c);
        }
    }
    for (offset, marker) in masked.match_indices("[Inspector") {
        let start = offset + marker.len();
        let (start, range) = match masked[start..].chars().next() {
            Some(']') => (start + 1, None),
            Some('(') => {
                let end = start
                    + masked[start..]
                        .find(")]")
                        .ok_or("Expected ')]' after a C# Inspector range")?;
                let bounds = clean[start + 1..end]
                    .split(',')
                    .map(csharp_number)
                    .collect::<Result<Vec<_>, _>>()?;
                let [min, max] = bounds[..] else {
                    return Err("Use [Inspector(minimum, maximum)] for a slider".into());
                };
                (end + 2, Some((min, max)))
            }
            // Another attribute, such as [InspectorName].
            _ => continue,
        };
        let end = start
            + masked[start..]
                .find(';')
                .ok_or("Expected ';' after C# Inspector field")?;
        let declaration = clean[start..end].trim();
        let (head, value) = declaration
            .split_once('=')
            .ok_or("C# [Inspector] fields need an initializer")?;
        let parts: Vec<_> = head.split_whitespace().collect();
        if parts.len() != 3 || parts[0] != "public" {
            return Err("Use [Inspector] public TYPE name = literal;".into());
        }
        let (kind, name) = (parts[1], parts[2]);
        let value = value.trim();
        let value = if let Some(expression) = value.strip_prefix('>') {
            expression
                .trim()
                .strip_prefix("Field")
                .map(|rest| rest.strip_prefix(&format!("<{kind}>")).unwrap_or(rest))
                .and_then(|rest| rest.strip_prefix('('))
                .and_then(|rest| rest.strip_suffix(')'))
                .ok_or("Use [Inspector] public TYPE Name => Field(literal);")?
        } else {
            value
        };
        let control = match range {
            Some((min, max)) if matches!(kind, "double" | "float" | "int" | "long") => {
                VarControl::Slider {
                    min,
                    max,
                    fractional: matches!(kind, "double" | "float"),
                }
            }
            Some(_) => return Err(format!("{name}: only numbers can have an Inspector range")),
            None => VarControl::Field,
        };
        variables.push(ScriptVar {
            name: name.into(),
            value: csharp_value(kind, value.trim()).map_err(|error| format!("{name}: {error}"))?,
            control,
        });
    }
    Ok(InspectorModule {
        variables,
        registers_component_picker: masked.contains("[ComponentPicker]"),
    })
}

fn csharp_number(value: &str) -> Result<f32, String> {
    value
        .trim()
        .trim_end_matches(['f', 'F', 'd', 'D', 'l', 'L'])
        .replace('_', "")
        .parse()
        .map_err(|_| "expected a numeric literal".into())
}

/// What the Inspector edits for the default value of a C# field.
fn csharp_value(kind: &str, value: &str) -> Result<VarValue, String> {
    let kind = kind.trim_end_matches('?');
    if let Some(item) = kind.strip_suffix("[]") {
        let items = value
            .strip_prefix("new")
            .map(|rest| rest.trim_start().strip_prefix(item).unwrap_or(rest).trim_start())
            .and_then(|rest| rest.strip_prefix("[]"))
            .and_then(|rest| rest.trim().strip_prefix('{')?.strip_suffix('}'))
            .or_else(|| value.strip_prefix('[')?.strip_suffix(']'))
            .ok_or("expected new[] { literals }")?;
        return split_arguments(items)
            .into_iter()
            .map(|value| csharp_value(item, value))
            .collect::<Result<_, _>>()
            .map(VarValue::List);
    }
    let reference = match kind {
        "bool" => {
            return value
                .parse()
                .map(VarValue::Bool)
                .map_err(|_| "expected true or false".into());
        }
        "string" => {
            return serde_json::from_str(value)
                .map(VarValue::Text)
                .map_err(|_| "expected a quoted string literal".into());
        }
        "double" | "float" | "int" | "long" => return csharp_number(value).map(VarValue::Number),
        "Color4Value" => {
            let channels = value
                .strip_prefix("new")
                .map(|rest| rest.trim_start())
                .map(|rest| rest.strip_prefix("Color4Value").unwrap_or(rest))
                .and_then(|rest| rest.trim_start().strip_prefix('(')?.strip_suffix(')'))
                .ok_or("expected new Color4Value(red, green, blue, alpha)")?;
            let channels = split_arguments(channels)
                .into_iter()
                .map(|channel| Ok(csharp_number(channel)?.round().clamp(0.0, 255.0) as u8))
                .collect::<Result<Vec<_>, String>>()?;
            return <[u8; 4]>::try_from(channels)
                .map(VarValue::Color)
                .map_err(|_| "a Color4Value has four numbers".into());
        }
        "dynamic" | "object" | "var" => {
            return Err(format!("the Inspector can't edit fields of type {kind}"));
        }
        "Entity" => VarValue::Entity(None),
        "ImageHandle" => VarValue::Image(String::new()),
        "SoundHandle" => VarValue::Audio(String::new()),
        "ShaderHandle" => VarValue::Shader(String::new()),
        "AnimationClip" => VarValue::Animation(String::new()),
        // Rigidbody2D, TextLabel and the like.
        _ => VarValue::Component(None),
    };
    if value == "null" {
        Ok(reference)
    } else {
        Err(format!("expected null as the initial {kind}"))
    }
}

/// Split at commas that aren't inside of strings.
fn split_arguments(text: &str) -> Vec<&str> {
    let (mut parts, mut start, mut quoted, mut escaped) = (Vec::new(), 0, false, false);
    for (index, letter) in text.char_indices() {
        match letter {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            ',' if !quoted => {
                parts.push(text[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    parts.push(text[start..].trim());
    // C# allows a comma after the last item.
    if parts.last() == Some(&"") {
        parts.pop();
    }
    parts
}

/// Extract only literal Inspector calls. Never execute JavaScript or project imports.
fn javascript_declaration(source: &str) -> Result<String, String> {
    let mut tokens = Vec::<String>::new();
    let mut chars = source.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_whitespace() {
            continue;
        }
        if c == '/' && chars.peek() == Some(&'/') {
            for c in chars.by_ref() {
                if c == '\n' {
                    break;
                }
            }
            continue;
        }
        if c == '/' && chars.peek() == Some(&'*') {
            chars.next();
            while let Some(c) = chars.next() {
                if c == '*' && chars.peek() == Some(&'/') {
                    chars.next();
                    break;
                }
            }
            continue;
        }
        let mut token = c.to_string();
        if c == '"' || c == '\'' || c == '`' {
            while let Some(next) = chars.next() {
                token.push(next);
                if next == '\\' {
                    if let Some(next) = chars.next() {
                        token.push(next);
                    }
                } else if next == c {
                    break;
                }
            }
        } else if c.is_alphanumeric() || c == '_' {
            while let Some(c) =
                chars.next_if(|c| c.is_alphanumeric() || *c == '_' || *c == '.')
            {
                token.push(c);
            }
        }
        tokens.push(token);
    }
    let allowed = [
        "Inspector",
        "Color4",
        "IEntity",
        "IComponent",
        "IImage",
        "IAudio",
        "IFont",
        "IShader",
        "IAnimation",
    ];
    let mut fields = Vec::new();
    for i in 2..tokens.len().saturating_sub(1) {
        if tokens[i] != "Inspector" || tokens[i - 1] != ":" || tokens[i + 1] != "(" {
            continue;
        }
        let key = &tokens[i - 2];
        let key = if key.starts_with('"') || key.starts_with('\'') {
            key.clone()
        } else if key.chars().all(|c| c.is_alphanumeric() || c == '_') {
            serde_json::Value::from(key.as_str()).to_string()
        } else {
            return Err("Inspector fields must have literal names".into());
        };
        let mut output = String::from("Inspector");
        let mut depth = 0i32;
        let mut finished = false;
        for j in i + 1..tokens.len() {
            let token = &tokens[j];
            if token == "(" {
                depth += 1;
            }
            if token == ")" {
                depth -= 1;
            }
            let next = tokens.get(j + 1).map(String::as_str);
            if token == "(" && !allowed.contains(&tokens[j - 1].as_str()) {
                return Err(
                    "Inspector defaults only allow literal values and engine constructors".into(),
                );
            }
            let text = match token.as_str() {
                "[" => "{".into(),
                "]" => "}".into(),
                ":" => "=".into(),
                "null" | "undefined" => "nil".into(),
                "(" | ")" | "{" | "}" | "," | "-" | "true" | "false" => token.clone(),
                _ if token.starts_with('"') || token.starts_with('\'') => {
                    if next == Some(":") {
                        format!("[{token}]")
                    } else {
                        token.clone()
                    }
                }
                _ if token.replace('_', "").parse::<f64>().is_ok() => token.replace('_', ""),
                _ if allowed.contains(&token.as_str()) => token.clone(),
                _ if next == Some(":")
                    && token.chars().all(|c| c.is_alphanumeric() || c == '_') =>
                {
                    token.clone()
                }
                _ => {
                    return Err(format!(
                        "Unsupported Inspector default token {token:?}; use literals"
                    ));
                }
            };
            output.push_str(&text);
            output.push(' ');
            if depth == 0 {
                finished = true;
                break;
            }
        }
        if !finished {
            return Err("Unclosed Inspector declaration".into());
        }
        fields.push(format!("[{key}] = {output}"));
    }
    let picker = tokens
        .windows(2)
        .any(|pair| pair[0] == "IComponentPicker" && pair[1] == "(");
    Ok(format!(
        "local Behaviour = {{{}}}\n{}\nreturn Behaviour",
        fields.join(","),
        if picker {
            "IComponentPicker(Behaviour)"
        } else {
            ""
        }
    ))
}

/// The arguments of a native call, given the text after its opening parenthesis.
/// `None` when the call never closes or holds statements.
fn native_arguments(text: &str) -> Option<Vec<&str>> {
    let mut arguments = Vec::new();
    let (mut depth, mut start, mut index) = (0usize, 0, 0);
    while let Some(c) = text[index..].chars().next() {
        if let Some(length) = c_literal_len(&text[index..]) {
            index += length;
            continue;
        }
        match c {
            '(' | '[' => depth += 1,
            ')' if depth == 0 => {
                let last = text[start..index].trim();
                // Nothing follows a trailing comma.
                if arguments.is_empty() || !last.is_empty() {
                    arguments.push(last);
                }
                return Some(arguments);
            }
            ')' | ']' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                arguments.push(text[start..index].trim());
                start = index + 1;
            }
            ';' => return None,
            _ => {}
        }
        index += c.len_utf8();
    }
    None
}

/// A Rust, C or C++ number literal: `100`, `1_000.5`, `2.0f`, `10u8`.
fn native_number(text: &str) -> Option<f64> {
    if !text.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '.')) {
        return None;
    }
    let text = text.replace(['_', '\''], "");
    let digits = [
        "f32", "f64", "i8", "i16", "i32", "i64", "isize", "u8", "u16", "u32", "u64", "usize",
    ]
    .iter()
    .find_map(|suffix| text.strip_suffix(suffix))
    .unwrap_or_else(|| text.trim_end_matches(['f', 'F', 'l', 'L', 'u', 'U']));
    digits.parse().ok().filter(|number: &f64| number.is_finite())
}

/// A string literal that means the same in Rust, C, C++ and Luau.
fn native_string(text: &str) -> Option<&str> {
    if !text.starts_with('"') || c_literal_len(text) != Some(text.len()) || text.len() < 2 {
        return None;
    }
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\n' || (c == '\\' && !matches!(chars.next(), Some('n' | 'r' | 't' | '\\' | '"' | '\''))) {
            return None;
        }
    }
    Some(text)
}

/// Native components declare Inspector values by calling the SDK: `field("speed", 100)`
/// (Rust, C++), `neo_api_define_number_field("speed", 100)` (C), and
/// `slider_field`, `entity_field` and so on, which C prefixes with `neo_`.
/// Rewrite the literal ones as an equivalent Luau table for the shared parser.
fn native_inspector_source(source: &str) -> String {
    let clean = strip_c_comments(source);
    let mut fields = String::new();
    let mut picker = false;
    let mut index = 0;
    while let Some(c) = clean[index..].chars().next() {
        if let Some(length) = c_literal_len(&clean[index..]) {
            index += length;
            continue;
        }
        if c != '_' && !c.is_alphanumeric() {
            index += c.len_utf8();
            continue;
        }
        let rest = &clean[index..];
        let end = rest.find(|c: char| c != '_' && !c.is_alphanumeric()).unwrap_or(rest.len());
        let (function, rest) = rest.split_at(end);
        index += end;
        let kind = match function.strip_prefix("neo_").unwrap_or(function) {
            "field" | "module_field" | "api_define_number_field" | "api_define_boolean_field"
            | "api_define_string_field" => "",
            "slider_field" => "slider",
            "color_field" => "color",
            "entity_field" => "IEntity",
            "component_field" => "IComponent",
            "image_field" => "IImage",
            "audio_field" => "IAudio",
            "shader_field" => "IShader",
            "animation_field" => "IAnimation",
            "component_picker" => "picker",
            _ => continue,
        };
        let Some(arguments) = rest.trim_start().strip_prefix('(').and_then(native_arguments) else {
            continue;
        };
        if kind == "picker" {
            picker |= arguments == [""];
            continue;
        }
        let Some(name) = arguments[0].strip_prefix('"').and_then(|name| name.strip_suffix('"')) else {
            continue;
        };
        if name.is_empty() || !name.chars().all(|c| c == '_' || c.is_ascii_alphanumeric()) {
            continue;
        }
        let value = match (kind, &arguments[1..]) {
            ("", [value]) => {
                let mut value = *value;
                for wrapper in ["neo_number(", "neo_int(", "neo_bool(", "neo_string(", "neo::Value("] {
                    if let Some(inner) = value.strip_prefix(wrapper).and_then(|v| v.strip_suffix(')')) {
                        value = inner.trim();
                    }
                }
                if matches!(value, "true" | "false") {
                    Some(value.to_owned())
                } else {
                    native_number(value)
                        .map(|number| number.to_string())
                        .or_else(|| native_string(value).map(str::to_owned))
                }
            }
            ("slider", [first, last]) => native_number(first).zip(native_number(last)).map(|(a, b)| {
                format!("{a}, {b}, {}", first.contains('.') || last.contains('.'))
            }),
            ("color", channels @ ([_, _, _] | [_, _, _, _])) => channels
                .iter()
                .map(|channel| native_number(channel).map(|number| number.to_string()))
                .collect::<Option<Vec<_>>>()
                .map(|channels| format!("Color4({})", channels.join(", "))),
            (placeholder, []) if placeholder.starts_with('I') => Some(placeholder.to_owned()),
            _ => None,
        };
        if let Some(value) = value {
            fields.push_str(&format!("\t[\"{name}\"] = Inspector({value}),\n"));
        }
    }
    format!(
        "local Behaviour = {{\n{fields}}}\n{}return Behaviour\n",
        if picker { "IComponentPicker(Behaviour)\n" } else { "" }
    )
}

pub(crate) fn parse_inspector_module(
    source: &str,
    source_name: &str,
) -> Result<InspectorModule, String> {
    if source_name.ends_with(".cs") {
        return parse_csharp_inspector(source);
    }
    if [".rs", ".c", ".cc", ".cpp", ".cxx"]
        .iter()
        .any(|extension| source_name.ends_with(extension))
    {
        return parse_inspector_module(&native_inspector_source(source), "native.luau");
    }
    let javascript_source;
    let source = if source_name.ends_with(".js") || source_name.ends_with(".ts") {
        javascript_source = javascript_declaration(source)?;
        javascript_source.as_str()
    } else {
        source
    };
    let python_source;
    let source = if source_name.ends_with(".py") {
        use std::io::Write;
        use std::process::Stdio;
        let mut child = crate::script_runtime::command()
            .args(["-c", crate::script_runtime::WORKER, "--inspect"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Python Inspector requires Python 3.10+: {e}"))?;
        child
            .stdin
            .take()
            .ok_or("Python took no input")?
            .write_all(source.as_bytes())
            .map_err(|e| e.to_string())?;
        let output = child.wait_with_output().map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(format!(
                "{source_name}: {}",
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        python_source = String::from_utf8(output.stdout).map_err(|e| e.to_string())?;
        &python_source
    } else {
        source
    };
    let lua = Lua::new();
    let environment = lua.create_table().map_err(|error| error.to_string())?;
    let declaration_order = Rc::new(Cell::new(0usize));
    let order_for_inspector = declaration_order.clone();

    // `IComponentPicker(Behaviour)` marks a script for the "Add Component"
    // picker. We only need to know that it was called; the argument is ignored.
    let registers_component_picker = Rc::new(Cell::new(false));
    let registers_flag = registers_component_picker.clone();
    let picker_fn = lua
        .create_function(move |_, _args: Variadic<Value>| {
            registers_flag.set(true);
            Ok(())
        })
        .map_err(|error| error.to_string())?;
    environment
        .raw_set("IComponentPicker", picker_fn)
        .map_err(|error| error.to_string())?;
    let inspector = lua
        .create_function(move |lua, arguments: Variadic<Value>| {
            if arguments.is_empty() {
                return Err(mlua::Error::external(
                    "Inspector requires at least one default value",
                ));
            }
            let marker = lua.create_table()?;
            marker.raw_set("__neolove_inspector", true)?;
            marker.raw_set("order", order_for_inspector.get())?;
            order_for_inspector.set(order_for_inspector.get() + 1);
            let values = lua.create_table()?;
            for value in arguments {
                values.push(value)?;
            }
            marker.raw_set("arguments", values)?;
            Ok(marker)
        })
        .map_err(|error| error.to_string())?;
    environment
        .raw_set("Inspector", inspector)
        .map_err(|error| error.to_string())?;

    let color4 = lua
        .create_function(|lua, (r, g, b, a): (f32, f32, f32, Option<f32>)| {
            let marker = lua.create_table()?;
            marker.raw_set("__neolove_color4", true)?;
            marker.raw_set("r", r)?;
            marker.raw_set("g", g)?;
            marker.raw_set("b", b)?;
            marker.raw_set("a", a.unwrap_or(255.0))?;
            Ok(marker)
        })
        .map_err(|error| error.to_string())?;
    environment
        .raw_set("Color4", color4)
        .map_err(|error| error.to_string())?;

    crate::pose::install(&lua, &environment).map_err(|error| error.to_string())?;

    // These globals are type-shaped defaults for scene references. At runtime
    // Inspector still returns its first argument; in the editor they become an
    // initially-unassigned entity/component picker.
    environment
        .raw_set(
            "IEntity",
            create_reference_stub(&lua, "entity").map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
    environment
        .raw_set(
            "IComponent",
            create_reference_stub(&lua, "component").map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
    for (global, kind) in [
        ("IImage", "image"),
        ("IAudio", "audio"),
        ("IShader", "shader"),
        ("IAnimation", "animation"),
    ] {
        environment
            .raw_set(
                global,
                create_reference_stub(&lua, kind).map_err(|error| error.to_string())?,
            )
            .map_err(|error| error.to_string())?;
    }

    // Preserve reference types for concrete values created at module scope,
    // such as `local target = ecs.newEntity(...)` and
    // `local shape = target:AddComponent(core.Shape2D)`.
    let entity_factory = lua
        .create_function(|lua, _arguments: Variadic<Value>| create_entity_stub(lua))
        .map_err(|error| error.to_string())?;
    let component_factory = lua
        .create_function(|lua, _arguments: Variadic<Value>| create_reference_stub(lua, "component"))
        .map_err(|error| error.to_string())?;
    let ecs = create_lenient_stub(&lua).map_err(|error| error.to_string())?;
    ecs.raw_set("newEntity", entity_factory.clone())
        .map_err(|error| error.to_string())?;
    ecs.raw_set("findFirstChild", entity_factory.clone())
        .map_err(|error| error.to_string())?;
    ecs.raw_set("duplicateEntity", entity_factory.clone())
        .map_err(|error| error.to_string())?;
    ecs.raw_set("addComponent", component_factory)
        .map_err(|error| error.to_string())?;
    ecs.raw_set(
        "root",
        create_entity_stub(&lua).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    environment
        .raw_set("ecs", ecs)
        .map_err(|error| error.to_string())?;

    let prefabs = create_lenient_stub(&lua).map_err(|error| error.to_string())?;
    prefabs
        .raw_set("instantiate", entity_factory.clone())
        .map_err(|error| error.to_string())?;
    prefabs
        .raw_set("duplicate", entity_factory)
        .map_err(|error| error.to_string())?;
    environment
        .raw_set("prefabs", prefabs.clone())
        .map_err(|error| error.to_string())?;
    // Keep the historical singular spelling permissive too.
    environment
        .raw_set("prefab", prefabs)
        .map_err(|error| error.to_string())?;
    environment
        .raw_set("_G", environment.clone())
        .map_err(|error| error.to_string())?;

    // Behaviour scripts often touch engine globals (`prefab`, `ecs`, `require`,
    // ...) at module scope, e.g. `local T = prefab.load("...")`. The runtime
    // isn't present while we only parse the script for its `Inspector(...)`
    // fields, so any such name would be nil and abort the whole parse. Resolve
    // unknown globals to a permissive stub that can be indexed, called, and
    // assigned to without error, so module-scope engine usage is harmless here.
    let lenient_stub = create_lenient_stub(&lua).map_err(|error| error.to_string())?;
    let real_globals = lua.globals();
    let index_stub = lenient_stub.clone();
    let metatable = lua.create_table().map_err(|error| error.to_string())?;
    metatable
        .raw_set(
            "__index",
            lua.create_function(move |_, (_env, key): (Table, Value)| {
                // `require` would hit the filesystem; always stub it out. Other
                // real standard-library globals (string, math, table, ...) pass
                // through so legitimate top-level code keeps working.
                if let Value::String(name) = &key {
                    if name != "require" {
                        if let Ok(value) = real_globals.get::<Value>(name.clone()) {
                            if !matches!(value, Value::Nil) {
                                return Ok(value);
                            }
                        }
                    }
                }
                Ok(Value::Table(index_stub.clone()))
            })
            .map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
    environment
        .set_metatable(Some(metatable))
        .map_err(|error| error.to_string())?;

    let instruction_count = Rc::new(Cell::new(0usize));
    let instruction_count_interrupt = instruction_count.clone();
    lua.set_interrupt(move |_lua| {
        let next = instruction_count_interrupt.get() + 1;
        instruction_count_interrupt.set(next);
        if next > MAX_INSPECTOR_INSTRUCTIONS {
            Err(mlua::Error::external(
                "script exceeded the Inspector parsing instruction limit",
            ))
        } else {
            Ok(VmState::Continue)
        }
    });

    let component: Table = lua
        .load(source)
        .set_name(source_name)
        .set_environment(environment)
        .eval()
        .map_err(|error| format!("failed to inspect {source_name}: {error}"))?;

    let mut variables = Vec::<(usize, ScriptVar)>::new();
    for pair in component.pairs::<Value, Value>() {
        let (key, value) = pair.map_err(|error| error.to_string())?;
        let Value::String(name) = key else {
            continue;
        };
        let Value::Table(marker) = value else {
            continue;
        };
        if !marker
            .raw_get::<bool>("__neolove_inspector")
            .unwrap_or(false)
        {
            continue;
        }
        let order = marker.raw_get::<usize>("order").unwrap_or(variables.len());
        let arguments: Table = marker
            .raw_get("arguments")
            .map_err(|error| format!("invalid Inspector declaration: {error}"))?;
        let variable = parse_declaration(name.to_string_lossy().as_ref(), &arguments)?;
        variables.push((order, variable));
    }
    variables.sort_by_key(|(order, _)| *order);
    Ok(InspectorModule {
        variables: variables
            .into_iter()
            .map(|(_, variable)| variable)
            .collect(),
        registers_component_picker: registers_component_picker.get(),
    })
}

/// A permissive placeholder table used in place of engine globals during
/// Inspector parsing. Indexing it yields itself, calling it yields itself, and
/// assigning to its fields is a no-op, so chains like
/// `prefab.instantiate(prefab.load("..."), parent)` evaluate without the real
/// runtime being present.
fn create_lenient_stub(lua: &Lua) -> mlua::Result<Table> {
    let stub = lua.create_table()?;
    let metatable = lua.create_table()?;

    let index_target = stub.clone();
    metatable.raw_set(
        "__index",
        lua.create_function(move |_, (_table, _key): (Table, Value)| {
            Ok(Value::Table(index_target.clone()))
        })?,
    )?;

    let call_target = stub.clone();
    metatable.raw_set(
        "__call",
        lua.create_function(move |_, _args: Variadic<Value>| {
            Ok(Value::Table(call_target.clone()))
        })?,
    )?;

    metatable.raw_set(
        "__newindex",
        lua.create_function(|_, (_table, _key, _value): (Table, Value, Value)| Ok(()))?,
    )?;

    stub.set_metatable(Some(metatable))?;
    Ok(stub)
}

fn create_reference_stub(lua: &Lua, kind: &str) -> mlua::Result<Table> {
    let stub = create_lenient_stub(lua)?;
    stub.raw_set("__neolove_inspector_reference", kind)?;
    Ok(stub)
}

fn create_entity_stub(lua: &Lua) -> mlua::Result<Table> {
    let stub = create_reference_stub(lua, "entity")?;
    let metatable = stub.metatable().expect("lenient stub metatable");
    let fallback = stub.clone();
    metatable.raw_set(
        "__index",
        lua.create_function(move |lua, (_table, key): (Table, Value)| {
            if let Value::String(key) = key {
                let key = key.to_string_lossy();
                if key == "AddComponent" || key == "addComponent" {
                    return Ok(Value::Function(lua.create_function(
                        |lua, _arguments: Variadic<Value>| create_reference_stub(lua, "component"),
                    )?));
                }
            }
            Ok(Value::Table(fallback.clone()))
        })?,
    )?;
    Ok(stub)
}

fn parse_declaration(name: &str, arguments: &Table) -> Result<ScriptVar, String> {
    let first = arguments
        .raw_get::<Value>(1)
        .map_err(|error| format!("Inspector({name}) has no default value: {error}"))?;
    let argument_count = arguments.raw_len();
    let mut control = VarControl::Field;
    let value = if argument_count >= 2 {
        match (&first, arguments.raw_get::<Value>(2)) {
            (Value::Integer(min), Ok(Value::Integer(max))) => {
                let min = *min as f32;
                let max = max as f32;
                let fractional = arguments.raw_get::<bool>(3).unwrap_or(false);
                control = VarControl::Slider {
                    min: min.min(max),
                    max: min.max(max),
                    fractional,
                };
                VarValue::Number(min)
            }
            (Value::Number(min), Ok(Value::Number(max))) => {
                let min = *min as f32;
                let max = max as f32;
                let fractional = arguments.raw_get::<bool>(3).unwrap_or(false)
                    || min.fract() != 0.0
                    || max.fract() != 0.0;
                control = VarControl::Slider {
                    min: min.min(max),
                    max: min.max(max),
                    fractional,
                };
                VarValue::Number(min)
            }
            (Value::Integer(min), Ok(Value::Number(max))) => {
                let min = *min as f32;
                let max = max as f32;
                control = VarControl::Slider {
                    min: min.min(max),
                    max: min.max(max),
                    fractional: true,
                };
                VarValue::Number(min)
            }
            (Value::Number(min), Ok(Value::Integer(max))) => {
                let min = *min as f32;
                let max = max as f32;
                control = VarControl::Slider {
                    min: min.min(max),
                    max: min.max(max),
                    fractional: true,
                };
                VarValue::Number(min)
            }
            _ => {
                return Err(format!(
                    "Inspector({name}, ...) only accepts a second argument for numeric sliders"
                ));
            }
        }
    } else {
        lua_value_to_var(first, &mut HashSet::new())?
    };

    Ok(ScriptVar {
        name: name.to_string(),
        value,
        control,
    })
}

fn lua_value_to_var(value: Value, visiting: &mut HashSet<usize>) -> Result<VarValue, String> {
    match value {
        Value::Integer(value) => Ok(VarValue::Number(value as f32)),
        Value::Number(value) => Ok(VarValue::Number(value as f32)),
        Value::Boolean(value) => Ok(VarValue::Bool(value)),
        Value::String(value) => Ok(VarValue::Text(value.to_string_lossy())),
        Value::Table(table) => table_to_var(table, visiting),
        other => Err(format!(
            "Inspector does not support default values of type {}",
            other.type_name()
        )),
    }
}

fn table_to_var(table: Table, visiting: &mut HashSet<usize>) -> Result<VarValue, String> {
    match table
        .raw_get::<String>("__neolove_inspector_reference")
        .ok()
        .as_deref()
    {
        Some("entity") => return Ok(VarValue::Entity(None)),
        Some("component") => return Ok(VarValue::Component(None)),
        Some("image") => return Ok(VarValue::Image(String::new())),
        Some("audio") => return Ok(VarValue::Audio(String::new())),
        Some("shader") => return Ok(VarValue::Shader(String::new())),
        Some("animation") => return Ok(VarValue::Animation(String::new())),
        _ => {}
    }

    // Also accept concrete engine-shaped values if a script constructs one
    // without going through the sandboxed ecs helpers above.
    if !matches!(
        table.raw_get::<Value>("__neolove_component"),
        Ok(Value::Nil) | Err(_)
    ) {
        return Ok(VarValue::Component(None));
    }
    let has_entity_id = matches!(
        table.raw_get::<Value>("id"),
        Ok(Value::Integer(_)) | Ok(Value::Number(_))
    );
    let has_components = matches!(table.raw_get::<Value>("components"), Ok(Value::Table(_)));
    if has_entity_id && has_components {
        return Ok(VarValue::Entity(None));
    }

    if table.raw_get::<bool>("__neolove_color4").unwrap_or(false) {
        let channel = |name: &str| {
            table
                .raw_get::<f32>(name)
                .unwrap_or(0.0)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        return Ok(VarValue::Color([
            channel("r"),
            channel("g"),
            channel("b"),
            channel("a"),
        ]));
    }

    let pointer = table.to_pointer() as usize;
    if !visiting.insert(pointer) {
        return Err("Inspector tables cannot contain cycles".to_string());
    }

    let mut entries = Vec::<(VarKey, Value)>::new();
    for pair in table.pairs::<Value, Value>() {
        let (key, value) = pair.map_err(|error| error.to_string())?;
        let key = match key {
            Value::Integer(value) => VarKey::Number(value as f32),
            Value::Number(value) => VarKey::Number(value as f32),
            Value::Boolean(value) => VarKey::Bool(value),
            Value::String(value) => VarKey::Text(value.to_string_lossy()),
            other => {
                visiting.remove(&pointer);
                return Err(format!(
                    "Inspector dictionary keys cannot use type {}",
                    other.type_name()
                ));
            }
        };
        entries.push((key, value));
    }

    let sequence_len = entries.len();
    let is_list = entries.iter().all(|(key, _)| match key {
        VarKey::Number(value) => {
            value.fract() == 0.0 && *value >= 1.0 && *value <= sequence_len as f32
        }
        _ => false,
    }) && (1..=sequence_len).all(|index| {
        entries
            .iter()
            .any(|(key, _)| matches!(key, VarKey::Number(value) if *value == index as f32))
    });

    let result = if is_list {
        entries.sort_by(|(a, _), (b, _)| match (a, b) {
            (VarKey::Number(a), VarKey::Number(b)) => a.total_cmp(b),
            _ => std::cmp::Ordering::Equal,
        });
        VarValue::List(
            entries
                .into_iter()
                .map(|(_, value)| lua_value_to_var(value, visiting))
                .collect::<Result<Vec<_>, _>>()?,
        )
    } else {
        VarValue::Dictionary(
            entries
                .into_iter()
                .map(|(key, value)| {
                    Ok(DictionaryEntry {
                        key,
                        value: lua_value_to_var(value, visiting)?,
                    })
                })
                .collect::<Result<Vec<_>, String>>()?,
        )
    };
    visiting.remove(&pointer);
    Ok(result)
}

#[cfg(test)]
mod tests {
    #[test]
    fn javascript_and_typescript_inspector_reads_literals_without_execution() {
        for extension in ["js", "ts"] {
            let source = r#"
                const note = "fake: Inspector(999)";
                // ignored: Inspector(999)
                const Behaviour = {
                    speed: Inspector(100),
                    tint: Inspector(Color4(255, 120, 80)),
                    inventory: Inspector(["sword", "key"]),
                    stats: Inspector({health: 100, "mana": 40}),
                    target: Inspector(IEntity),
                    update() { throw new Error("must never run in editor"); }
                };
                IComponentPicker(Behaviour);
                export default Behaviour;
            "#;
            let parsed = parse_inspector_module(source, &format!("Player.{extension}")).unwrap();
            assert_eq!(parsed.variables.len(), 5);
            assert!(parsed.registers_component_picker);
            assert!(
                parse_inspector_module(
                    "export default {x: Inspector(dangerous())}",
                    &format!("Bad.{extension}")
                )
                .is_err()
            );
        }
    }

    #[test]
    fn csharp_inspector_reads_literals_without_executing_code() {
        let parsed = super::parse_inspector_module(
            r#"
            // [Inspector] public int ignored = 1;
            [ComponentPicker] public class Player {
                [Inspector] public double speed = 100;
                [Inspector] public string label = "Player ☃; [Inspector]";
                [Inspector] public bool active = true;
                public Player() { throw new System.Exception("must not run"); }
            }
        "#,
            "Player.cs",
        )
        .unwrap();
        assert!(parsed.registers_component_picker);
        assert_eq!(parsed.variables.len(), 3);
        assert_eq!(
            parsed.variables[1].value,
            crate::scene::VarValue::Text("Player ☃; [Inspector]".into())
        );
        assert!(
            super::parse_inspector_module(
                "[Inspector] public double speed = RunCode();",
                "Player.cs"
            )
            .is_err()
        );
    }

    use super::*;

    #[test]
    fn native_c_typed_fields_are_editable_in_the_inspector() {
        let source = crate::native_module::component_template(crate::project_language::ProjectLanguage::C, "mover");
        let parsed = parse_inspector_module(&source, "mover.c").expect("typed C Inspector declarations");
        assert!(parsed.variables.iter().any(|value| value.name == "speed" && value.value == VarValue::Number(100.0)));
    }

    #[test]
    fn native_fields_cover_every_inspector_control_and_skip_comments() {
        let rust = r#"
//! script.field("in_docs", 1);
pub fn component(script: &mut Component<'_>) {
    // script.field("old", 5.0); 'quote
    /* script.field("older", 5.0); */
    script.component_picker();
    let quote = '"'; // script.field("after_quote", 1);
    script.field("speed", 1_000.5_f64).field("label", "a // \"b\", c");
    script.field("active", true).field("end", 2u8).field("computed", speed());
    script.slider_field("lives", 1, 10);
    script.slider_field("opacity", 0.0, 1.0);
    script.color_field("tint", 255, 120, 80, 128);
    script
        .entity_field(
            "target", // a trailing comment
        )
        .component_field("renderer");
    script.image_field("sprite").audio_field("sound");
    script.shader_field("material").animation_field("clip");
}
"#;
        let c = r#"
NEO_COMPONENT(mover) {
    neo_component_picker();
    neo_api_define_number_field("speed", 1000.5f);
    neo_api_define_string_field("label", "a // \"b\", c");
    neo_api_define_boolean_field("active", true);
    neo_module_field("end", neo_int(2));
    /* neo_slider_field("old", 1, 2); */
    neo_slider_field("lives", 1, 10);
    neo_slider_field("opacity", 0.0, 1.0);
    neo_color_field("tint", 255, 120, 80, 128);
    neo_entity_field("target");
    neo_component_field("renderer");
    neo_image_field("sprite");
    neo_audio_field("sound");
    neo_shader_field("material");
    neo_animation_field("clip");
}
"#;
        let cpp = c
            .replace("neo_module_field", "neo::field")
            .replace("neo_int(2)", "2")
            .replace("neo_api_define_number_field", "neo::field")
            .replace("neo_api_define_string_field", "field")
            .replace("neo_api_define_boolean_field", "neo::field")
            .replace("neo_", "neo::");
        let slider = |max, fractional| VarControl::Slider { min: if fractional { 0.0 } else { 1.0 }, max, fractional };
        let field = VarControl::Field;
        let expected = [
            ("speed", VarValue::Number(1000.5), field.clone()),
            ("label", VarValue::Text("a // \"b\", c".into()), field.clone()),
            ("active", VarValue::Bool(true), field.clone()),
            ("end", VarValue::Number(2.0), field.clone()),
            ("lives", VarValue::Number(1.0), slider(10.0, false)),
            ("opacity", VarValue::Number(0.0), slider(1.0, true)),
            ("tint", VarValue::Color([255, 120, 80, 128]), field.clone()),
            ("target", VarValue::Entity(None), field.clone()),
            ("renderer", VarValue::Component(None), field.clone()),
            ("sprite", VarValue::Image(String::new()), field.clone()),
            ("sound", VarValue::Audio(String::new()), field.clone()),
            ("material", VarValue::Shader(String::new()), field.clone()),
            ("clip", VarValue::Animation(String::new()), field),
        ];
        for (name, source) in [("mover.rs", rust), ("mover.c", c), ("mover.cpp", &cpp)] {
            let module = parse_inspector_module(source, name).unwrap();
            assert!(module.registers_component_picker, "{name}");
            let found: Vec<_> = module
                .variables
                .iter()
                .map(|variable| (variable.name.as_str(), variable.value.clone(), variable.control.clone()))
                .collect();
            assert_eq!(found, expected, "{name}");
        }
        assert!(
            !script_registers_component_picker("// script.component_picker();", "plain.rs"),
            "a commented marker must not register"
        );
    }

    #[test]
    fn starter_components_expose_literal_defaults_without_running_scripts() {
        for (name, source, key) in [
            (
                "script.py",
                include_str!("../project_template/script.py"),
                "speed",
            ),
            (
                "script.js",
                include_str!("../project_template/script.js"),
                "speed",
            ),
            (
                "script.ts",
                include_str!("../project_template/script.ts"),
                "speed",
            ),
            (
                "Script.cs",
                include_str!("../project_template/Script.cs"),
                "Speed",
            ),
        ] {
            let module = parse_inspector_module(source, name).unwrap();
            assert!(
                module
                    .variables
                    .iter()
                    .any(|v| v.name == key && v.value == VarValue::Number(100.0)),
                "{name}"
            );
        }
        for (name, source) in [
            (
                "script.py",
                "@component\nclass Behaviour:\n    speed = Inspector(dangerous())",
            ),
            (
                "Script.cs",
                "[Inspector] public double Speed => Field(Dangerous());",
            ),
        ] {
            assert!(parse_inspector_module(source, name).is_err());
        }
    }

    #[test]
    fn csharp_inspector_has_the_controls_of_other_languages() {
        let source = r#"
            public class Turret : ScriptComponent {
                [Inspector(1, 10)] public int Lives => Field(3);
                [Inspector(0, 1)] public double Opacity => Field(0.5);
                [Inspector] public Color4Value Tint => Field(new Color4Value(255, 120, 80, 255));
                [Inspector] public string[] Items => Field(new[] { "a, b", "key" });
                [Inspector] public double[] Waves => Field(new double[] { 1, 2.5, });
                [Inspector] public Entity Target => Field<Entity>(null);
                [Inspector] public Rigidbody2D Body => Field<Rigidbody2D>(null);
                [Inspector] public ImageHandle Sprite => Field<ImageHandle>(null);
            }
        "#;
        let module = parse_inspector_module(source, "Turret.cs").unwrap();
        let text = |text: &str| VarValue::Text(text.into());
        assert_eq!(
            module.variables.iter().map(|field| field.value.clone()).collect::<Vec<_>>(),
            [
                VarValue::Number(3.0),
                VarValue::Number(0.5),
                VarValue::Color([255, 120, 80, 255]),
                VarValue::List(vec![text("a, b"), text("key")]),
                VarValue::List(vec![VarValue::Number(1.0), VarValue::Number(2.5)]),
                VarValue::Entity(None),
                VarValue::Component(None),
                VarValue::Image(String::new()),
            ]
        );
        let slider = |min, max, fractional| VarControl::Slider { min, max, fractional };
        assert_eq!(module.variables[0].control, slider(1.0, 10.0, false));
        assert_eq!(module.variables[1].control, slider(0.0, 1.0, true));
        for wrong in ["[Inspector] public Entity Target => Field(Find());",
            "[Inspector(1, 2)] public string Name => Field(\"\");",
            "[Inspector] public dynamic Any => Field<dynamic>(null);"] {
            assert!(parse_inspector_module(wrong, "Wrong.cs").is_err(), "{wrong}");
        }
    }

    #[test]
    fn python_inspector_finds_component_classes_of_any_name() {
        let source = r#"
import neolove as neo
class Helper:
    speed = neo.Inspector(1)
@neo.component
class LedgeWalker:
    speed = neo.Inspector(80.0)
    tint = neo.Inspector(neo.Color4(10, 20, 30))
if neo.IComponentPicker:
    neo.IComponentPicker(LedgeWalker)
"#;
        let module = parse_inspector_module(source, "ledge_walker.py").unwrap();
        assert!(module.registers_component_picker);
        assert_eq!(module.variables.len(), 2);
        assert_eq!(module.variables[0].value, VarValue::Number(80.0));
    }

    #[test]
    fn python_inspector_reads_declarations_without_executing_code() {
        let source = r#"
from neolove import Inspector, Color4, IEntity, IComponentPicker
raise RuntimeError("must never execute during inspection")
Behaviour = {"speed": Inspector(100), "tint": Inspector(Color4(10, 20, 30)), "target": Inspector(IEntity)}
IComponentPicker(Behaviour)
"#;
        let unicode = parse_inspector_variables(
            "Behaviour = {'label': Inspector('caf\u{00e9}')} ",
            "unicode.py",
        )
        .unwrap();
        assert!(matches!(&unicode[0].value, VarValue::Text(value) if value == "caf\u{00e9}"));
        let module = parse_inspector_module(source, "behaviour.py").unwrap();
        assert!(module.registers_component_picker);
        assert_eq!(
            module
                .variables
                .iter()
                .map(|v| v.name.as_str())
                .collect::<Vec<_>>(),
            vec!["speed", "tint", "target"]
        );
        assert!(
            parse_inspector_module("Behaviour = {\"x\": Inspector(dangerous())}", "bad.py")
                .is_err()
        );
    }

    #[test]
    fn parses_scalar_slider_color_list_and_dictionary_declarations() {
        let source = r#"
            local Component = {
                speed = Inspector(4),
                volume = Inspector(0, 10),
                opacity = Inspector(0, 1, true),
                title = Inspector("Player"),
                enabled = Inspector(true),
                tint = Inspector(Color4(10, 20, 30, 40)),
                items = Inspector({ 1, "two", false }),
                lookup = Inspector({ name = "Neo", [4] = true }),
            }
            function Component.awake(entity, self) end
            return Component
        "#;
        let variables = parse_inspector_variables(source, "test.luau").expect("parse");
        assert_eq!(variables.len(), 8);
        assert!(matches!(variables[0].value, VarValue::Number(4.0)));
        assert!(matches!(
            variables[1].control,
            VarControl::Slider {
                fractional: false,
                ..
            }
        ));
        assert!(matches!(
            variables[2].control,
            VarControl::Slider {
                fractional: true,
                ..
            }
        ));
        assert!(matches!(
            variables[5].value,
            VarValue::Color([10, 20, 30, 40])
        ));
        assert!(matches!(variables[6].value, VarValue::List(ref values) if values.len() == 3));
        assert!(
            matches!(variables[7].value, VarValue::Dictionary(ref values) if values.len() == 2)
        );
    }

    #[test]
    fn module_scope_engine_calls_do_not_abort_parsing() {
        // `prefab.load`/`require` at module scope used to make Inspector parsing
        // fail outright, dropping every Inspector(...) field. They must now be
        // tolerated so the declared fields are still extracted.
        let source = r#"
            local Behaviour = {
                Padding = Inspector(10),
            }
            local ButtonTemplate = prefab.load("prefabs/ui/UI_Background.neoprefab")
            local Helper = require("scripts/Helper")
            local TestButtons = 3
            function Behaviour.awake(entity, self)
                for i = 1, TestButtons do
                    local bt = prefab.instantiate(ButtonTemplate, entity)
                    bt.x = bt.size_x * i + self.Padding * i
                end
            end
            return Behaviour
        "#;
        let variables = parse_inspector_variables(source, "Behaviour.luau").expect("parse");
        assert_eq!(variables.len(), 1);
        assert_eq!(variables[0].name, "Padding");
        assert!(matches!(variables[0].value, VarValue::Number(10.0)));
    }

    #[test]
    fn detects_component_picker_registration() {
        let registered = r#"
            local Behaviour = {
                speed = Inspector(100),
            }
            function Behaviour.awake(entity, self) end
            IComponentPicker(Behaviour)
            return Behaviour
        "#;
        assert!(script_registers_component_picker(
            registered,
            "Registered.luau"
        ));
        // Inspector variables are still extracted from a registered module.
        let variables = parse_inspector_variables(registered, "Registered.luau").expect("parse");
        assert_eq!(variables.len(), 1);
        assert_eq!(variables[0].name, "speed");

        let plain = r#"
            local Behaviour = { speed = Inspector(100) }
            return Behaviour
        "#;
        assert!(!script_registers_component_picker(plain, "Plain.luau"));
    }

    #[test]
    fn parses_entity_and_component_placeholders_and_concrete_values() {
        let source = r#"
            local actualEntity = ecs.newEntity("Target", ecs.root)
            local actualComponent = actualEntity:AddComponent(core.Rect2D)
            local entityTable = { id = 7, components = {} }
            local componentTable = { __neolove_component = "Rect2D" }
            local Component = {
                entityType = Inspector(IEntity),
                entityValue = Inspector(actualEntity),
                componentType = Inspector(IComponent),
                componentValue = Inspector(actualComponent),
                entityTable = Inspector(entityTable),
                componentTable = Inspector(componentTable),
            }
            return Component
        "#;
        let variables = parse_inspector_variables(source, "references.luau").expect("parse");
        assert_eq!(variables.len(), 6);
        assert!(matches!(variables[0].value, VarValue::Entity(None)));
        assert!(matches!(variables[1].value, VarValue::Entity(None)));
        assert!(matches!(variables[2].value, VarValue::Component(None)));
        assert!(matches!(variables[3].value, VarValue::Component(None)));
        assert!(matches!(variables[4].value, VarValue::Entity(None)));
        assert!(matches!(variables[5].value, VarValue::Component(None)));
    }

    #[test]
    fn vectors_and_poses_work_at_module_scope() {
        let source = r#"
            local up = Vec3(0, 2, 0).unit
            local start = Pose.lookAt(Vec3(0, 0, 0), Vec3(-1, 0, 0), up)
            return { turned = Inspector(start.rotation.y), height = Inspector(up.y) }
        "#;
        let variables = parse_inspector_variables(source, "poses.luau").expect("parse");
        assert_eq!(variables.len(), 2);
        assert!(matches!(variables[0].value, VarValue::Number(value) if value == 90.0));
        assert!(matches!(variables[1].value, VarValue::Number(value) if value == 1.0));
    }
}

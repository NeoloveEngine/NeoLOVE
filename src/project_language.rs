//! Project-wide script selection. Old projects remain Luau projects.
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum ProjectLanguage {
    #[default]
    Luau,
    Python,
    CSharp,
    JavaScript,
    TypeScript,
    /// Native languages compile `native/` into a shared library that the
    /// engine loads in-process (see `crate::native_module`); web exports link
    /// it into the engine instead.
    Rust,
    C,
    Cpp,
}

/// First line after the header of generated native scene loaders. Editor play
/// previews read the scene path from it instead of compiling a staged copy.
pub(crate) const SCENE_MARKER: &str = "// neolove-scene: ";

impl ProjectLanguage {
    /// Every selectable language, in the order the Hub offers them.
    pub const ALL: [Self; 8] = [
        Self::Luau,
        Self::Python,
        Self::CSharp,
        Self::JavaScript,
        Self::TypeScript,
        Self::Rust,
        Self::C,
        Self::Cpp,
    ];
    /// The highest [`speed`](Self::speed) rating.
    pub const MAX_SPEED: u8 = 5;
    /// A 1-[`MAX_SPEED`](Self::MAX_SPEED) rating of how fast game code in the
    /// language runs *in NeoLOVE*, shown as lightning bolts in the Hub. It is
    /// mostly about raw computation: compiled native code first, then the JIT
    /// runtimes (.NET, V8), then Luau's interpreter, then CPython. Engine calls
    /// are cheapest from Luau and cost more through the other bridges (see
    /// `docs/language-performance.md`). These are coarse UI hints, not
    /// measured guarantees for a particular game.
    pub fn speed(self) -> u8 {
        match self {
            Self::Rust | Self::C | Self::Cpp => 5,
            Self::CSharp | Self::JavaScript | Self::TypeScript => 4,
            Self::Luau => 3,
            Self::Python => 1,
        }
    }
    /// The name shown in the editor UI (`as_str` is the on-disk id).
    pub fn label(self) -> &'static str {
        match self {
            Self::Luau => "Luau",
            Self::Python => "Python",
            Self::CSharp => "C#",
            Self::JavaScript => "JavaScript",
            Self::TypeScript => "TypeScript",
            Self::Rust => "Rust",
            Self::C => "C",
            Self::Cpp => "C++",
        }
    }
    /// Compiled into a native library from the project's `native/` folder.
    pub fn is_native(self) -> bool {
        matches!(self, Self::Rust | Self::C | Self::Cpp)
    }
    /// The Markdown code-fence tag used for this language's examples.
    pub fn code_tag(self) -> &'static str {
        match self {
            Self::Luau => "luau",
            Self::Python => "python",
            Self::CSharp => "csharp",
            Self::JavaScript => "javascript",
            Self::TypeScript => "typescript",
            Self::Rust => "rust",
            Self::C => "c",
            Self::Cpp => "cpp",
        }
    }
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "luau" => Ok(Self::Luau),
            "python" => Ok(Self::Python),
            "csharp" | "c#" => Ok(Self::CSharp),
            "javascript" | "js" => Ok(Self::JavaScript),
            "typescript" | "ts" => Ok(Self::TypeScript),
            "rust" | "rs" => Ok(Self::Rust),
            "c" => Ok(Self::C),
            "cpp" | "c++" | "cxx" => Ok(Self::Cpp),
            _ => Err(format!(
                "unsupported project language {value:?}; choose luau, python, csharp, javascript, typescript, rust, c or cpp"
            )),
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Luau => "luau",
            Self::Python => "python",
            Self::CSharp => "csharp",
            Self::JavaScript => "javascript",
            Self::TypeScript => "typescript",
            Self::Rust => "rust",
            Self::C => "c",
            Self::Cpp => "cpp",
        }
    }
    pub fn entry(self) -> &'static str {
        match self {
            Self::Luau => "main.luau",
            Self::Python => "main.py",
            Self::CSharp => "main.cs",
            Self::JavaScript => "main.js",
            Self::TypeScript => "main.ts",
            // Generated scene loaders; the user-owned lib.rs/main.c/main.cpp
            // registers them as the start function.
            Self::Rust => "native/src/game.rs",
            Self::C => "native/src/game.c",
            Self::Cpp => "native/src/game.cpp",
        }
    }
    pub fn script(self) -> &'static str {
        match self {
            Self::Luau => "script.luau",
            Self::Python => "script.py",
            Self::CSharp => "Script.cs",
            Self::JavaScript => "script.js",
            Self::TypeScript => "script.ts",
            Self::Rust => "native/src/script.rs",
            Self::C => "native/src/script.c",
            Self::Cpp => "native/src/script.cpp",
        }
    }
    pub fn read(root: &Path) -> Result<Self, String> {
        let text = match std::fs::read_to_string(root.join("neolove.toml")) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::Luau),
            Err(e) => return Err(format!("could not read neolove.toml: {e}")),
        };
        let mut project = false;
        for line in text.lines() {
            let line = without_comment(line).trim();
            if line.starts_with('[') {
                project = line == "[project]";
            }
            if project
                && let Some((key, value)) = line.split_once('=')
                && key.trim() == "language"
            {
                let value = value.trim();
                if value.len() < 2
                    || !((value.starts_with('"') && value.ends_with('"'))
                        || (value.starts_with('\'') && value.ends_with('\'')))
                {
                    return Err(
                        "project.language must be a quoted string: \"luau\", \"python\", or another supported language id".into(),
                    );
                }
                return Self::parse(&value[1..value.len() - 1]);
            }
        }
        Ok(Self::Luau)
    }
    pub fn scene_loader(self, scene: &crate::scene::Scene, path: &str) -> String {
        match self {
            Self::Luau => scene.to_luau_loader(path),
            Self::JavaScript | Self::TypeScript => format!(
                "// Generated by the NeoLOVE visual editor. Edits may be overwritten.\necs.loadScene({});\n",
                serde_json::Value::from(path).to_string()
            ),
            Self::CSharp => format!(
                "// Generated by the NeoLOVE visual editor. Edits may be overwritten.\nusing NeoLOVE;\npublic class Game : IGame {{ public void Start(GameContext game) {{ game.Ecs.LoadScene({}); }} }}\n",
                serde_json::Value::from(path).to_string()
            ),
            Self::Python => format!(
                "# Generated by the NeoLOVE visual editor. Edits may be overwritten.\nfrom neolove import ecs\n\necs.loadScene({})\n",
                serde_json::Value::from(path).to_string()
            ),
            Self::Rust => format!(
                "// Generated by the NeoLOVE visual editor. Edits may be overwritten.\n{SCENE_MARKER}{path}\n// Registered in lib.rs with `native.on_start(game::start)`.\npub fn start() -> neolove::Result<()> {{\n    neolove::api::ecs()?.load_scene({path})\n}}\n",
                path = serde_json::Value::from(path).to_string()
            ),
            Self::Cpp => format!(
                "// Generated by the NeoLOVE visual editor. Edits may be overwritten.\n{SCENE_MARKER}{path}\n// Registered in main.cpp with neo_on_start(game_start, NULL).\n#include \"neolove_api.hpp\"\n\nextern \"C\" void game_start(void *user) {{\n    (void)user;\n    try {{\n        neo::api::ecs().load_scene({path});\n    }} catch (const std::exception &error) {{\n        neo_raise(\"%s\", error.what());\n    }}\n}}\n",
                path = serde_json::Value::from(path).to_string(),
            ),
            Self::C => format!(
                "// Generated by the NeoLOVE visual editor. Edits may be overwritten.\n{SCENE_MARKER}{path}\n// Registered in main.c with neo_on_start(game_start, NULL).\n#include \"neolove_api.h\"\n\nvoid game_start(void *user) {{\n    (void)user;\n    neo_api_ecs_module_load_scene(neo_api_ecs(), {path});\n}}\n",
                path = serde_json::Value::from(path).to_string(),
            ),
        }
    }
}
/// A line of `neolove.toml` up to its comment. A `#` in a string starts none.
pub(crate) fn without_comment(line: &str) -> &str {
    let mut quoted = None;
    let mut escaped = false;
    for (index, c) in line.char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' && quoted == Some('"') {
            escaped = true;
        } else if c == '"' || c == '\'' {
            if quoted == Some(c) {
                quoted = None;
            } else if quoted.is_none() {
                quoted = Some(c);
            }
        } else if c == '#' && quoted.is_none() {
            return &line[..index];
        }
    }
    line
}

/// The text of a TOML string in double quotes.
pub(crate) fn parse_toml_string(value: &str) -> Option<String> {
    let value = value.trim().strip_prefix('"')?.strip_suffix('"')?;
    let mut text = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            text.push(c);
            continue;
        }
        match chars.next()? {
            'n' => text.push('\n'),
            'r' => text.push('\r'),
            't' => text.push('\t'),
            c @ ('"' | '\\') => text.push(c),
            // Not an escape. Paths have been written with single backslashes.
            c => text.extend(['\\', c]),
        }
    }
    Some(text)
}

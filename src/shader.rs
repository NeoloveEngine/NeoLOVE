use mlua::{AnyUserData, Lua, Table, UserData, UserDataMethods};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::fs;
#[cfg(all(not(target_os = "emscripten"), feature = "vulkan"))]
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};

#[cfg(feature = "shader-compiler")]
mod software;
#[cfg(not(feature = "shader-compiler"))]
#[path = "shader/unavailable.rs"]
mod software;
pub(crate) use software::{FragmentInput, SoftwareShader};

/// Exported games without shaders leave the compiler out.
pub(crate) const NO_COMPILER: &str = "this game was exported without the shader compiler; \
    add \"shaders\" to [build] include in neolove.toml";

#[derive(Clone, Debug, Default)]
pub(crate) struct ShaderUniforms {
    floats: HashMap<String, [f32; 4]>,
    textures: HashMap<String, crate::assets::ImageHandle>,
}

impl ShaderUniforms {
    fn set_floats(&mut self, name: String, values: [f32; 4]) -> Result<(), String> {
        if !self.floats.contains_key(&name) && self.floats.len() >= MAX_SHADER_FLOAT_UNIFORMS {
            return Err(format!(
                "shader already stores the maximum of {MAX_SHADER_FLOAT_UNIFORMS} float/vector uniforms"
            ));
        }
        self.floats.insert(name, values);
        Ok(())
    }

    fn set_texture(
        &mut self,
        name: String,
        image: crate::assets::ImageHandle,
    ) -> Result<(), String> {
        if !self.textures.contains_key(&name) && self.textures.len() >= MAX_SHADER_TEXTURE_UNIFORMS
        {
            return Err(format!(
                "shader already stores the maximum of {MAX_SHADER_TEXTURE_UNIFORMS} extra texture uniforms"
            ));
        }
        self.textures.insert(name, image);
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub(crate) struct ShaderHandle {
    #[allow(dead_code)]
    vertex_source: Arc<str>,
    #[cfg(target_os = "emscripten")]
    pub(crate) web_half_resolution: bool,
    program: Arc<ShaderProgram>,
    pub(crate) uniforms: Arc<Mutex<ShaderUniforms>>,
}

#[derive(Debug)]
struct ShaderProgram {
    source: Arc<str>,
    portable: OnceLock<Result<PortableFragment, String>>,
    software: OnceLock<Result<software::Program, String>>,
    #[cfg(target_os = "emscripten")]
    web: OnceLock<WebShaderProgram>,
    #[cfg(all(not(target_os = "emscripten"), feature = "vulkan"))]
    vulkan: OnceLock<(u64, Arc<str>)>,
}

impl ShaderProgram {
    fn new(source: Arc<str>) -> Self {
        Self {
            source,
            portable: OnceLock::new(),
            software: OnceLock::new(),
            #[cfg(target_os = "emscripten")]
            web: OnceLock::new(),
            #[cfg(all(not(target_os = "emscripten"), feature = "vulkan"))]
            vulkan: OnceLock::new(),
        }
    }

    fn portable(&self) -> Result<&PortableFragment, String> {
        self.portable
            .get_or_init(|| PortableFragment::parse(&self.source))
            .as_ref()
            .map_err(Clone::clone)
    }
}

pub(crate) const MAX_SHADER_FLOAT_UNIFORMS: usize = 16;
pub(crate) const MAX_SHADER_TEXTURE_UNIFORMS: usize = 4;

#[cfg(target_os = "emscripten")]
#[derive(Debug)]
pub(crate) struct WebShaderProgram {
    pub(crate) id: u32,
    pub(crate) source: std::ffi::CString,
    pub(crate) bindings: std::ffi::CString,
    queued_modes: std::sync::atomic::AtomicU8,
}

#[cfg(target_os = "emscripten")]
pub(crate) struct WebShaderSnapshot<'a> {
    pub(crate) program: &'a WebShaderProgram,
    pub(crate) surface: bool,
    pub(crate) uniform_slots: [[f32; 4]; MAX_SHADER_FLOAT_UNIFORMS],
    pub(crate) textures: [Option<crate::assets::ImageHandle>; MAX_SHADER_TEXTURE_UNIFORMS],
}

#[cfg(all(not(target_os = "emscripten"), feature = "vulkan"))]
#[derive(Clone, Debug)]
pub(crate) struct ShaderRuntimeSnapshot {
    pub(crate) pipeline_key: u64,
    pub(crate) fragment_source: Arc<str>,
    pub(crate) uses_uniform_buffer: bool,
    /// The shader reads the surface it is on, which its vertices have to carry.
    pub(crate) uses_surface: bool,
    pub(crate) uniform_slots: [[f32; 4]; MAX_SHADER_FLOAT_UNIFORMS],
    pub(crate) texture_bindings: Vec<(u32, Option<crate::assets::ImageHandle>)>,
}

pub(crate) const DEFAULT_VERTEX_SHADER: &str = r#"#version 450
layout(location = 0) in vec2 position;
layout(location = 1) in vec4 color;
layout(location = 2) in vec2 uv;

layout(location = 0) out vec4 out_color;
layout(location = 1) out vec2 out_uv;

void main() {
    gl_Position = vec4(position, 0.0, 1.0);
    out_color = color;
    out_uv = uv;
}"#;

pub(crate) fn resolve_path(root: &Path, input: &str) -> PathBuf {
    let path = PathBuf::from(input);
    if path.is_absolute() {
        path
    } else {
        root.join(path)
    }
}

#[derive(Default)]
struct ShaderProgramCache {
    programs: HashMap<Arc<str>, Arc<ShaderProgram>>,
    order: VecDeque<Arc<ShaderProgram>>,
}

impl ShaderProgramCache {
    fn get_or_create(&mut self, source: &str) -> Arc<ShaderProgram> {
        if let Some(program) = self.order.back()
            && program.source.as_ref() == source
        {
            return Arc::clone(program);
        }
        if let Some(program) = self.programs.get(source) {
            return Arc::clone(program);
        }
        let source: Arc<str> = source.into();
        let program = Arc::new(ShaderProgram::new(Arc::clone(&source)));
        // Keep recent programs warm even when their Lua handles are collected.
        const MAX_PROGRAMS: usize = 128;
        if self.order.len() >= MAX_PROGRAMS
            && let Some(oldest) = self.order.pop_front()
        {
            self.programs.remove(&oldest.source);
        }
        self.order.push_back(Arc::clone(&program));
        self.programs.insert(source, Arc::clone(&program));
        program
    }
}

impl ShaderHandle {
    fn new(vertex_source: &str, program: Arc<ShaderProgram>) -> Self {
        Self {
            vertex_source: vertex_source.into(),
            #[cfg(target_os = "emscripten")]
            web_half_resolution: false,
            program,
            uniforms: Arc::new(Mutex::new(ShaderUniforms::default())),
        }
    }
}

#[cfg(all(test, feature = "shader-compiler"))]
fn load_shader_from_sources(vertex_source: &str, fragment_source: &str) -> ShaderHandle {
    ShaderHandle::new(
        vertex_source,
        Arc::new(ShaderProgram::new(fragment_source.into())),
    )
}

/// Convert NeoLOVE's portable fragment dialect to WebGL 1 GLSL. Shader assets
/// created by the editor use `#version 450` so the Vulkan path can parse them;
/// WebGL 1 instead needs no version directive and explicit matching varyings.
/// Keeping this normalization here also makes one shader asset usable for 2D
/// drawables and MeshRenderer3D on both GPU backends.
#[cfg(any(target_os = "emscripten", all(test, feature = "shader-compiler")))]
fn build_web_fragment_source(layout: &PortableFragment) -> String {
    let mut out = String::from(
        "#ifdef GL_FRAGMENT_PRECISION_HIGH\n\
precision highp float;\n\
#else\n\
precision mediump float;\n\
#endif\n\
varying mediump vec2 uv;\n\
varying mediump vec4 color;\n\
uniform sampler2D Texture;\n\
uniform vec2 neolove_InvFragScale;\n\
#define neolove_FragCoord (vec4(gl_FragCoord.xy * neolove_InvFragScale, gl_FragCoord.zw))\n\
#define texture texture2D\n",
    );
    if layout.surface {
        for (ty, name) in SURFACE_VARYINGS {
            out.push_str(&format!("varying {ty} {name};\n"));
        }
    }
    for (name, arity) in &layout.floats {
        let ty = ["", "float", "vec2", "vec3", "vec4"][*arity];
        out.push_str(&format!("uniform {ty} {name};\n"));
    }
    for name in &layout.textures {
        out.push_str(&format!("uniform sampler2D {name};\n"));
    }
    // High antialiasing may double the WebGL drawing surface. Keep screen
    // coordinates in logical framebuffer pixels in every AA mode.
    let is_word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    let wrapped = layout.surface.then(|| {
        format!("{SURFACE_GLOBALS}#define main neolove_surface_main\n{}\n#undef main\nvoid main() {{\n{SURFACE_SETUP}neolove_surface_main();\n}}\n", layout.body)
    });
    let body = wrapped.as_ref().unwrap_or(&layout.body);
    let mut written = 0;
    for (at, identifier) in body.match_indices("gl_FragCoord") {
        let end = at + identifier.len();
        let bytes = body.as_bytes();
        if (at == 0 || !is_word(bytes[at - 1])) && (end == bytes.len() || !is_word(bytes[end])) {
            out.push_str(&body[written..at]);
            out.push_str("neolove_FragCoord");
            written = end;
        }
    }
    out.push_str(&body[written..]);
    out
}

pub(crate) fn without_comments(source: &str) -> Vec<u8> {
    let mut text = source.as_bytes().to_vec();
    let mut i = 0;
    while i + 1 < text.len() {
        match &text[i..i + 2] {
            b"//" => {
                let end = text[i..]
                    .iter()
                    .position(|byte| *byte == b'\n')
                    .map_or(text.len(), |end| i + end);
                text[i..end].fill(b' ');
                i = end;
            }
            b"/*" => {
                let end = text[i + 2..]
                    .windows(2)
                    .position(|pair| pair == b"*/")
                    .map_or(text.len(), |end| i + 4 + end);
                blank(&mut text[i..end]);
                i = end;
            }
            _ => i += 1,
        }
    }
    text
}

pub(crate) fn blank(bytes: &mut [u8]) {
    for byte in bytes
        .iter_mut()
        .filter(|byte| **byte != b'\n' && **byte != b'\r')
    {
        *byte = b' ';
    }
}

fn uniform_arity(ty: &str) -> Option<usize> {
    match ty {
        "float" => Some(1),
        "vec2" => Some(2),
        "vec3" => Some(3),
        "vec4" => Some(4),
        _ => None,
    }
}

fn uniform_swizzle(arity: usize) -> &'static str {
    match arity {
        1 => ".x",
        2 => ".xy",
        3 => ".xyz",
        _ => "",
    }
}

/// What a shader can read about the surface it is on. In 2D it faces the viewer,
/// and `base_color` is `color`.
const SURFACE_INPUTS: [&str; 4] = [
    "world_position",
    "world_normal",
    "view_direction",
    "base_color",
];
const SURFACE_VARYINGS: [(&str, &str); 4] = [
    ("vec3", "neolove_position"),
    ("vec3", "neolove_normal"),
    ("vec3", "neolove_view"),
    ("vec4", "neolove_base"),
];
const SURFACE_GLOBALS: &str =
    "vec3 world_position;\nvec3 world_normal;\nvec3 view_direction;\nvec4 base_color;\n";
// Interpolating between vertices shortens directions, and the back of a
// double-sided mesh has the normal of its front.
const SURFACE_SETUP: &str = "world_position = neolove_position;\n\
world_normal = neolove_normal / max(length(neolove_normal), 1e-6);\n\
view_direction = neolove_view / max(length(neolove_view), 1e-6);\n\
if (dot(world_normal, view_direction) < 0.0) { world_normal = -world_normal; }\n\
base_color = neolove_base;\n";

/// The surface under a fragment or vertex, in the order of `SURFACE_VARYINGS`.
/// The line before the author's part of a generated shader.
pub(crate) const BODY_MARK: &str = "// NeoLOVE: the shader file starts here\n";

/// The place of a mistake in the author's file, and the line itself.
#[cfg(feature = "shader-compiler")]
pub(crate) fn locate_mistake(source: &str, at: Option<usize>, message: &str) -> String {
    let body = source.find(BODY_MARK).map(|mark| mark + BODY_MARK.len());
    let Some((body, at)) = body
        .zip(at)
        .filter(|(body, at)| at >= body && *at <= source.len())
    else {
        return message.to_owned();
    };
    let start = source[..at].rfind('\n').map_or(0, |newline| newline + 1);
    let line = source[start..].lines().next().unwrap_or("").trim();
    let number = source.as_bytes()[body..start]
        .iter()
        .filter(|byte| **byte == b'\n')
        .count()
        + 1;
    format!("line {number}: {message}\n    {line}")
}

/// What is wrong with a shader that Naga can't read.
#[cfg(feature = "shader-compiler")]
pub(crate) fn describe_parse_errors(
    source: &str,
    errors: &naga::front::glsl::ParseErrors,
) -> String {
    errors
        .errors
        .iter()
        .take(5)
        .map(|error| {
            let at = error.meta.to_range().map(|range| range.start);
            locate_mistake(source, at, &error.kind.to_string())
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// What is wrong with a shader that Naga can read but not run.
#[cfg(feature = "shader-compiler")]
pub(crate) fn describe_validation_error(
    source: &str,
    error: &naga::WithSpan<naga::valid::ValidationError>,
) -> String {
    let mut message = error.as_inner().to_string();
    let mut cause = std::error::Error::source(error.as_inner());
    while let Some(inner) = cause {
        message.push_str(": ");
        message.push_str(&inner.to_string());
        cause = inner.source();
    }
    let at = error.spans().filter_map(|(span, _)| span.to_range()).last();
    locate_mistake(source, at.map(|range| range.start), &message)
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Surface {
    pub(crate) position: [f32; 3],
    pub(crate) normal: [f32; 3],
    /// Towards the camera, of any length.
    pub(crate) view: [f32; 3],
    pub(crate) base_color: [f32; 4],
}

impl Surface {
    pub(crate) fn flat(color: [f32; 4]) -> Self {
        Self {
            position: [0.0; 3],
            normal: [0.0, 0.0, 1.0],
            view: [0.0, 0.0, 1.0],
            base_color: color,
        }
    }
}

static TIME: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Seconds the game has run, for shaders that read `time`.
fn time() -> f32 {
    f32::from_bits(TIME.load(std::sync::atomic::Ordering::Relaxed))
}

pub(crate) fn set_time(seconds: f64) {
    // A phone's 32-bit numbers would step visibly after some hours.
    let seconds = (seconds % 3600.0) as f32;
    TIME.store(seconds.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

/// The value of `0.5` or `vec3(1.0, 0.5, 0.0)`, which has no spaces.
fn constant(text: &str, arity: usize) -> Option<[f32; 4]> {
    let number = |text: &str| text.trim_end_matches(['f', 'F']).parse::<f32>().ok();
    let values = match text.strip_prefix(&format!("vec{arity}(")) {
        Some(arguments) => arguments
            .strip_suffix(')')?
            .split(',')
            .map(number)
            .collect::<Option<Vec<_>>>()?,
        None if arity == 1 => vec![number(text)?],
        None => return None,
    };
    let mut result = [0.0; 4];
    match values[..] {
        [value] => result[..arity].fill(value),
        _ if values.len() == arity => result[..arity].copy_from_slice(&values),
        _ => return None,
    }
    Some(result)
}

/// A uniform as its shader's file describes it, for the Inspector.
#[cfg(not(neolove_packaged))]
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Parameter {
    pub(crate) name: String,
    pub(crate) kind: ParameterKind,
    /// `// 0 to 5` after the uniform.
    pub(crate) range: Option<[f32; 2]>,
}

#[cfg(not(neolove_packaged))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ParameterKind {
    /// How many numbers, and their values in the file.
    Numbers(usize, [f32; 4]),
    /// A `vec3` or `vec4` with color or tint in its name.
    Color([f32; 4]),
    Texture,
}

#[cfg(not(neolove_packaged))]
pub(crate) fn parameters(source: &str) -> Result<Vec<Parameter>, String> {
    let layout = PortableFragment::parse(source)?;
    let range = |name: &str| {
        let line = source.lines().find(|line| {
            line.trim_start().starts_with("uniform")
                && line
                    .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    .any(|word| word == name)
        })?;
        let words: Vec<_> = line.split_once("//")?.1.split_whitespace().collect();
        let at = words.iter().position(|word| *word == "to")?;
        let number = |at: usize| {
            words
                .get(at)?
                .trim_end_matches(['.', ','])
                .parse::<f32>()
                .ok()
        };
        let [low, high] = [number(at.checked_sub(1)?)?, number(at + 1)?];
        (low < high).then_some([low, high])
    };
    let mut parameters: Vec<_> = layout
        .floats
        .iter()
        .zip(&layout.defaults)
        .filter(|((name, _), _)| !(layout.engine_time && name == "time"))
        .map(|((name, arity), value)| {
            let lower = name.to_lowercase();
            let color = *arity >= 3
                && ["color", "colour", "tint"]
                    .iter()
                    .any(|word| lower.contains(word));
            let kind = if color {
                let mut value = *value;
                if *arity == 3 {
                    value[3] = 1.0;
                }
                ParameterKind::Color(value)
            } else {
                ParameterKind::Numbers(*arity, *value)
            };
            Parameter {
                name: name.clone(),
                kind,
                range: range(name),
            }
        })
        .collect();
    parameters.extend(layout.textures.iter().map(|name| Parameter {
        name: name.clone(),
        kind: ParameterKind::Texture,
        range: None,
    }));
    Ok(parameters)
}

/// Sets uniforms to what a scene or prefab stores for them, in a table by name.
pub(crate) fn set_values(shader: &AnyUserData, values: &Table) -> mlua::Result<()> {
    use mlua::Value;
    let shader = shader.borrow::<ShaderHandle>()?;
    let mut uniforms = shader
        .uniforms
        .lock()
        .map_err(|_| mlua::Error::external("shader uniform lock poisoned"))?;
    for pair in values.pairs::<String, Value>() {
        let (name, value) = pair?;
        let result = match value {
            Value::Number(value) => uniforms.set_floats(name, [value as f32, 0.0, 0.0, 0.0]),
            Value::Integer(value) => uniforms.set_floats(name, [value as f32, 0.0, 0.0, 0.0]),
            Value::Table(value) if value.contains_key("r")? => {
                let channel = |name| Ok::<_, mlua::Error>(value.get::<f32>(name)? / 255.0);
                uniforms.set_floats(
                    name,
                    [channel("r")?, channel("g")?, channel("b")?, channel("a")?],
                )
            }
            Value::Table(value) => {
                let mut numbers = [0.0; 4];
                for (index, number) in numbers.iter_mut().enumerate() {
                    *number = value.get::<Option<f32>>(index + 1)?.unwrap_or(0.0);
                }
                uniforms.set_floats(name, numbers)
            }
            Value::UserData(image) => {
                uniforms.set_texture(name, image.borrow::<crate::assets::ImageHandle>()?.clone())
            }
            _ => Ok(()),
        };
        result.map_err(mlua::Error::external)?;
    }
    Ok(())
}

/// Whether GLSL without comments uses `name`, and has no global or macro with it.
fn uses_without_declaring(source: &str, name: &str) -> bool {
    let is_word = |byte: Option<&u8>| byte.is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_');
    let bytes = source.as_bytes();
    let mut used = false;
    for (at, _) in source.match_indices(name) {
        let before = at.checked_sub(1).and_then(|at| bytes.get(at));
        if is_word(before) || before == Some(&b'.') || is_word(bytes.get(at + name.len())) {
            continue;
        }
        let head = &source[..at];
        if head[head.rfind('\n').map_or(0, |at| at + 1)..]
            .trim_start()
            .starts_with("#define ")
            && head.trim_end().ends_with("define")
        {
            return false;
        }
        let depth = |open, close| {
            head.matches(open)
                .count()
                .saturating_sub(head.matches(close).count())
        };
        if depth('{', '}') == 0 && depth('(', ')') == 0 {
            return false;
        }
        used = true;
    }
    used
}

#[derive(Debug)]
struct PortableFragment {
    body: String,
    /// The names and sizes of the uniforms, `time` included if the engine sets it.
    floats: Vec<(String, usize)>,
    /// What the shader's file says the uniforms are until a game sets them.
    defaults: Vec<[f32; 4]>,
    engine_time: bool,
    /// Whether it uses any of `SURFACE_INPUTS`.
    surface: bool,
    textures: Vec<String>,
}

impl PortableFragment {
    fn parse(source: &str) -> Result<Self, String> {
        let mut body = source.as_bytes().to_vec();
        let scanned = without_comments(source);
        let scanned = std::str::from_utf8(&scanned).expect("masked GLSL is UTF-8");
        let mut floats = Vec::new();
        let mut defaults = Vec::new();
        let mut textures = Vec::new();
        let mut depth = 0usize;
        let mut start = None;
        let mut i = 0;
        let bytes = scanned.as_bytes();
        while i < bytes.len() {
            let byte = bytes[i];
            if byte == b'#' {
                let mut end = i;
                loop {
                    end = bytes[end..]
                        .iter()
                        .position(|byte| *byte == b'\n')
                        .map_or(bytes.len(), |pos| end + pos + 1);
                    if end == bytes.len() || !scanned[..end].trim_end().ends_with('\\') {
                        break;
                    }
                }
                let directive = scanned[i + 1..end].split_whitespace().next();
                if directive == Some("version") {
                    blank(&mut body[i..end]);
                }
                i = end;
                continue;
            }
            if depth == 0 && !byte.is_ascii_whitespace() && start.is_none() {
                start = Some(i);
            }
            match byte {
                b'{' => depth += 1,
                b'}' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        start = None;
                    }
                }
                b';' if depth == 0 => {
                    let begin = start.take().unwrap_or(i);
                    let mut words = scanned[begin..i].split_whitespace();
                    let keyword = words.next();
                    if matches!(keyword, Some("uniform" | "varying" | "precision")) {
                        let mut ty = words.next().unwrap_or("");
                        if matches!(ty, "lowp" | "mediump" | "highp") {
                            ty = words.next().unwrap_or("");
                        }
                        let mut value = None;
                        let mut name = words.next();
                        let rest = words.collect::<String>();
                        if keyword == Some("uniform") {
                            if let Some((left, right)) = name.and_then(|name| name.split_once('='))
                            {
                                value = Some(format!("{right}{rest}"));
                                name = Some(left);
                            } else if let Some(right) = rest.strip_prefix('=') {
                                value = Some(right.to_owned());
                            }
                        }
                        if let Some(name) = name
                            && (rest.is_empty() || value.is_some())
                            && name.bytes().enumerate().all(|(i, b)| {
                                b == b'_'
                                    || b.is_ascii_alphabetic()
                                    || (i > 0 && b.is_ascii_digit())
                            })
                        {
                            let remove = match keyword {
                                Some("uniform") if ty == "sampler2D" => {
                                    if name != "Texture" {
                                        textures.push(name.to_owned());
                                    }
                                    true
                                }
                                Some("uniform") if uniform_arity(ty).is_some() => {
                                    let arity = uniform_arity(ty).unwrap_or(4);
                                    defaults.push(match value {
                                        Some(value) => constant(&value, arity).ok_or_else(|| {
                                            format!("the value of the uniform {name} must be written in numbers, such as {}", if arity == 1 { "0.5" } else { "vec3(1.0, 0.5, 0.0)" })
                                        })?,
                                        None => [0.0; 4],
                                    });
                                    floats.extend(
                                        uniform_arity(ty).map(|arity| (name.to_owned(), arity)),
                                    );
                                    true
                                }
                                Some("varying") => matches!(name, "uv" | "color"),
                                _ => false,
                            };
                            if remove {
                                blank(&mut body[begin..=i]);
                            }
                        }
                        if keyword == Some("precision") {
                            blank(&mut body[begin..=i]);
                        }
                    }
                }
                _ => {}
            }
            i += 1;
        }
        let body = String::from_utf8(body).expect("normalized GLSL is UTF-8");
        let engine = |name: &str| {
            !floats.iter().any(|(float, _)| float == name)
                && !textures.iter().any(|texture| texture == name)
                && uses_without_declaring(scanned, name)
        };
        let surface = SURFACE_INPUTS.iter().any(|name| engine(name));
        let engine_time = engine("time");
        if engine_time {
            floats.push(("time".to_owned(), 1));
            defaults.push([0.0; 4]);
        }
        if floats.len() > MAX_SHADER_FLOAT_UNIFORMS || textures.len() > MAX_SHADER_TEXTURE_UNIFORMS
        {
            return Err(format!(
                "fragment shaders support up to {MAX_SHADER_FLOAT_UNIFORMS} float/vector uniforms and {MAX_SHADER_TEXTURE_UNIFORMS} extra texture samplers"
            ));
        }
        Ok(Self {
            body,
            floats,
            defaults,
            engine_time,
            surface,
            textures,
        })
    }

    fn desktop_source(&self, linear_output: bool) -> String {
        let mut source = String::from(
            "#version 450\n\
layout(location = 0) in vec4 color;\n\
layout(location = 1) in vec2 uv;\n\
layout(location = 0) out vec4 f_color;\n\
layout(binding = 0) uniform texture2D __neolove_Texture_image;\n\
layout(binding = 1) uniform sampler __neolove_Texture_sampler;\n\
#define Texture sampler2D(__neolove_Texture_image, __neolove_Texture_sampler)\n",
        );
        if !self.floats.is_empty() {
            source.push_str(&format!(
                "layout(binding = 2) uniform NeoLoveUniforms {{ vec4 __neolove_uniforms[{MAX_SHADER_FLOAT_UNIFORMS}]; }};\n"
            ));
            for (index, (name, arity)) in self.floats.iter().enumerate() {
                if self.engine_time && name == "time" {
                    // Not a macro, so that a shader can have a variable of this name.
                    source.push_str("float time;\n");
                    continue;
                }
                let swizzle = uniform_swizzle(*arity);
                source.push_str(&format!(
                    "#define {name} (__neolove_uniforms[{index}]{swizzle})\n"
                ));
            }
        }
        for (index, name) in self.textures.iter().enumerate() {
            let binding = 3 + index * 2;
            source.push_str(&format!(
                "layout(binding = {binding}) uniform texture2D __neolove_{name}_image;\n\
layout(binding = {}) uniform sampler __neolove_{name}_sampler;\n\
#define {name} sampler2D(__neolove_{name}_image, __neolove_{name}_sampler)\n",
                binding + 1
            ));
        }

        source.push_str("#define texture2D texture\n#define gl_FragColor f_color\n");
        if self.surface {
            for (index, (ty, name)) in SURFACE_VARYINGS.iter().enumerate() {
                source.push_str(&format!(
                    "layout(location = {}) in {ty} {name};\n",
                    index + 2
                ));
            }
            source.push_str(SURFACE_GLOBALS);
        }
        let wrapped = linear_output || self.surface || self.engine_time;
        if wrapped {
            source.push_str("#define main __neolove_display_main\n");
        }
        source.push_str(BODY_MARK);
        source.push_str(&self.body);
        if wrapped {
            source.push_str("\n#undef main\nvoid main() {\n");
            if self.engine_time {
                source.push_str(&format!(
                    "time = __neolove_uniforms[{}].x;\n",
                    self.floats.len() - 1
                ));
            }
            if self.surface {
                source.push_str(SURFACE_SETUP);
            }
            source.push_str("__neolove_display_main();\n");
            if linear_output {
                // Vulkan blends in a linear HDR target. User shaders return display-space color.
                source.push_str("f_color.rgb = pow(max(f_color.rgb, vec3(0.0)), vec3(2.2));\n");
            }
            source.push_str("}\n");
        }
        source
    }

    fn float_slots(&self, uniforms: &ShaderUniforms) -> [[f32; 4]; MAX_SHADER_FLOAT_UNIFORMS] {
        let mut slots = [[0.0; 4]; MAX_SHADER_FLOAT_UNIFORMS];
        for ((slot, (name, arity)), default) in
            slots.iter_mut().zip(&self.floats).zip(&self.defaults)
        {
            *slot = *default;
            if self.engine_time && name == "time" {
                slot[0] = time();
                continue;
            }
            if let Some(values) = uniforms.floats.get(name) {
                slot[..*arity].copy_from_slice(&values[..*arity]);
            }
        }
        slots
    }
}

impl ShaderHandle {
    pub(crate) fn prepare_software<'a>(
        &'a self,
        registers: &'a mut Vec<u32>,
        base: Option<(&crate::assets::ImageHandle, crate::renderer::TextureFilter)>,
    ) -> Result<SoftwareShader<'a>, String> {
        let layout = self.program.portable()?;
        let program = self
            .program
            .software
            .get_or_init(|| software::Program::compile(&layout.desktop_source(false)))
            .as_ref()
            .map_err(Clone::clone)?;
        let uniforms = self
            .uniforms
            .lock()
            .map_err(|_| "shader uniform lock poisoned")?;
        let slots = layout.float_slots(&uniforms);
        let extra = layout
            .textures
            .iter()
            .map(|name| uniforms.textures.get(name));
        SoftwareShader::new(program, registers, &slots, base, extra)
    }

    #[cfg(all(not(target_os = "emscripten"), feature = "vulkan"))]
    pub(crate) fn snapshot_for_runtime(&self) -> Result<ShaderRuntimeSnapshot, String> {
        let layout = self.program.portable()?;
        let (pipeline_key, fragment_source) = self.program.vulkan.get_or_init(|| {
            let source: Arc<str> = layout.desktop_source(true).into();
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            source.hash(&mut hasher);
            (hasher.finish(), source)
        });
        let uniforms = self
            .uniforms
            .lock()
            .map_err(|_| "shader uniform lock poisoned")?;
        let texture_bindings = layout
            .textures
            .iter()
            .enumerate()
            .map(|(index, name)| (3 + index as u32 * 2, uniforms.textures.get(name).cloned()))
            .collect();

        Ok(ShaderRuntimeSnapshot {
            pipeline_key: *pipeline_key,
            fragment_source: Arc::clone(fragment_source),
            uses_uniform_buffer: !layout.floats.is_empty(),
            uses_surface: layout.surface,
            uniform_slots: layout.float_slots(&uniforms),
            texture_bindings,
        })
    }
}

#[allow(dead_code)]
pub(crate) fn bind_shader_from_userdata(_shader_ud: &AnyUserData) -> mlua::Result<()> {
    Ok(())
}

#[allow(dead_code)]
pub(crate) fn unbind_shader() {}

#[cfg(target_os = "emscripten")]
impl ShaderProgram {
    fn web(&self, layout: &PortableFragment) -> &WebShaderProgram {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT_PROGRAM_ID: AtomicU32 = AtomicU32::new(1);

        self.web.get_or_init(|| WebShaderProgram {
            id: NEXT_PROGRAM_ID.fetch_add(1, Ordering::Relaxed),
            source: {
                let mut bytes = build_web_fragment_source(layout).into_bytes();
                for byte in &mut bytes {
                    if *byte == 0 {
                        *byte = b' ';
                    }
                }
                std::ffi::CString::new(bytes).expect("shader source contains no NUL bytes")
            },
            bindings: std::ffi::CString::new(
                serde_json::json!({ "floats": layout.floats, "textures": layout.textures })
                    .to_string(),
            )
            .expect("JSON has no NUL bytes"),
            queued_modes: Default::default(),
        })
    }
}

#[cfg(target_os = "emscripten")]
impl ShaderHandle {
    pub(crate) fn queue_web_program(
        &self,
        aa: i32,
        depth_test: bool,
        visible: impl FnOnce() -> bool,
    ) -> Option<&WebShaderProgram> {
        use std::sync::atomic::Ordering;
        let half_resolution = !depth_test && self.web_half_resolution;
        let mode = if half_resolution {
            6
        } else {
            aa * 2 + i32::from(depth_test)
        };
        let bit = 1 << mode;
        if let Some(program) = self.program.web.get()
            && program.queued_modes.load(Ordering::Relaxed) & bit != 0
        {
            return None;
        }
        if !visible() {
            return None;
        }
        let program = self.program.web(self.program.portable().ok()?);
        (program.queued_modes.fetch_or(bit, Ordering::Relaxed) & bit == 0).then_some(program)
    }

    pub(crate) fn snapshot_for_web(&self) -> Result<WebShaderSnapshot<'_>, String> {
        let layout = self.program.portable()?;
        let program = self.program.web(layout);
        let uniforms = self
            .uniforms
            .lock()
            .map_err(|_| "shader uniform lock poisoned")?;
        let textures = std::array::from_fn(|slot| {
            let name = layout.textures.get(slot)?;
            uniforms.textures.get(name).cloned()
        });
        Ok(WebShaderSnapshot {
            program,
            surface: layout.surface,
            uniform_slots: layout.float_slots(&uniforms),
            textures,
        })
    }
}

impl UserData for ShaderHandle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // For the code that scenes become.
        methods.add_function(
            "__set_values",
            |_, (shader, values): (AnyUserData, Table)| set_values(&shader, &values),
        );
        methods.add_method("setUniform1f", |_lua, this, (name, x): (String, f32)| {
            let mut uniforms = this
                .uniforms
                .lock()
                .map_err(|_| mlua::Error::external("shader uniform lock poisoned"))?;
            uniforms
                .set_floats(name, [x, 0.0, 0.0, 0.0])
                .map_err(mlua::Error::external)
        });
        methods.add_method(
            "setUniform2f",
            |_lua, this, (name, x, y): (String, f32, f32)| {
                let mut uniforms = this
                    .uniforms
                    .lock()
                    .map_err(|_| mlua::Error::external("shader uniform lock poisoned"))?;
                uniforms
                    .set_floats(name, [x, y, 0.0, 0.0])
                    .map_err(mlua::Error::external)
            },
        );
        methods.add_method(
            "setUniform3f",
            |_lua, this, (name, x, y, z): (String, f32, f32, f32)| {
                let mut uniforms = this
                    .uniforms
                    .lock()
                    .map_err(|_| mlua::Error::external("shader uniform lock poisoned"))?;
                uniforms
                    .set_floats(name, [x, y, z, 0.0])
                    .map_err(mlua::Error::external)
            },
        );
        methods.add_method(
            "setUniform4f",
            |_lua, this, (name, x, y, z, w): (String, f32, f32, f32, f32)| {
                let mut uniforms = this
                    .uniforms
                    .lock()
                    .map_err(|_| mlua::Error::external("shader uniform lock poisoned"))?;
                uniforms
                    .set_floats(name, [x, y, z, w])
                    .map_err(mlua::Error::external)
            },
        );
        methods.add_method(
            "setUniformColor",
            |_lua, this, (name, color): (String, Table)| {
                let mut uniforms = this
                    .uniforms
                    .lock()
                    .map_err(|_| mlua::Error::external("shader uniform lock poisoned"))?;
                uniforms
                    .set_floats(
                        name,
                        [
                            color.get::<f32>("r")? / 255.0,
                            color.get::<f32>("g")? / 255.0,
                            color.get::<f32>("b")? / 255.0,
                            color.get::<f32>("a")? / 255.0,
                        ],
                    )
                    .map_err(mlua::Error::external)
            },
        );
        methods.add_method(
            "setTexture",
            |_lua, this, (name, image_ud): (String, AnyUserData)| {
                let image = image_ud.borrow::<crate::assets::ImageHandle>()?;
                image.ensure_uploaded()?;
                let mut uniforms = this
                    .uniforms
                    .lock()
                    .map_err(|_| mlua::Error::external("shader uniform lock poisoned"))?;
                uniforms
                    .set_texture(name, image.clone())
                    .map_err(mlua::Error::external)
            },
        );
    }
}

fn shader_userdata(
    lua: &Lua,
    vertex: &str,
    program: Arc<ShaderProgram>,
    _options: Option<Table>,
) -> mlua::Result<AnyUserData> {
    // Browsers compile WebGL shaders themselves.
    if cfg!(not(any(
        feature = "shader-compiler",
        target_os = "emscripten"
    ))) {
        return Err(mlua::Error::external(NO_COMPILER));
    }
    let shader = ShaderHandle::new(vertex, program);
    #[cfg(target_os = "emscripten")]
    let shader = {
        let mut shader = shader;
        if let Some(options) = _options {
            shader.web_half_resolution = options
                .get::<Option<bool>>("webHalfResolution")?
                .unwrap_or(false);
        }
        shader
    };
    lua.create_userdata(shader)
}

pub(crate) fn add_shader_module(lua: &Lua, env_root: PathBuf) -> mlua::Result<()> {
    let shaders = lua.create_table()?;
    shaders.set("DEFAULT_VERTEX_SHADER", DEFAULT_VERTEX_SHADER)?;

    let programs = Rc::new(RefCell::new(ShaderProgramCache::default()));
    let load_root = env_root.clone();
    let load_programs = Rc::clone(&programs);
    shaders.set(
        "load",
        lua.create_function(
            move |lua, (vertex_path, fragment_path, options): (String, String, Option<Table>)| {
                let vertex_source = fs::read_to_string(resolve_path(&load_root, &vertex_path))
                    .map_err(mlua::Error::external)?;
                let fragment_source = fs::read_to_string(resolve_path(&load_root, &fragment_path))
                    .map_err(mlua::Error::external)?;
                let program = load_programs.borrow_mut().get_or_create(&fragment_source);
                shader_userdata(lua, &vertex_source, program, options)
            },
        )?,
    )?;

    let fragment_programs = Rc::clone(&programs);
    let load_fragment = lua.create_function(
        move |lua, (fragment_path, options): (String, Option<Table>)| {
            let fragment_source = fs::read_to_string(resolve_path(&env_root, &fragment_path))
                .map_err(mlua::Error::external)?;
            let program = fragment_programs
                .borrow_mut()
                .get_or_create(&fragment_source);
            shader_userdata(lua, DEFAULT_VERTEX_SHADER, program, options)
        },
    )?;
    shaders.set("loadFragment", load_fragment.clone())?;
    // MeshRenderer3D consumes the same programmable fragment stage as the 2D
    // drawables. The explicit alias makes that contract discoverable without
    // introducing a second shader representation or cache.
    shaders.set("load3DFragment", load_fragment)?;

    let source_programs = Rc::clone(&programs);
    shaders.set(
        "fromSource",
        lua.create_function(
            move |lua, (vertex_source, fragment_source, options): (String, String, Option<Table>)| {
                let program = source_programs.borrow_mut().get_or_create(&fragment_source);
                shader_userdata(lua, &vertex_source, program, options)
            },
        )?,
    )?;

    let from_fragment_source = lua.create_function(
        move |lua, (fragment_source, options): (String, Option<Table>)| {
            let program = programs.borrow_mut().get_or_create(&fragment_source);
            shader_userdata(lua, DEFAULT_VERTEX_SHADER, program, options)
        },
    )?;
    shaders.set("fromFragmentSource", from_fragment_source.clone())?;
    shaders.set("from3DFragmentSource", from_fragment_source)?;

    let supports_3d = lua.create_function(|_lua, ()| Ok(true))?;
    shaders.set("supports3D", supports_3d.clone())?;
    shaders.set("supports3DShaders", supports_3d)?;

    lua.globals().set("shaders", shaders)?;
    Ok(())
}

#[cfg(all(test, not(feature = "shader-compiler")))]
#[test]
fn custom_shaders_name_the_missing_compiler() {
    let lua = Lua::new();
    add_shader_module(&lua, PathBuf::from(".")).expect("shader module");
    let error = lua
        .load("return shaders.fromFragmentSource('void main() { gl_FragColor = color; }')")
        .eval::<AnyUserData>()
        .expect_err("no shader compiler");
    assert!(error.to_string().contains(NO_COMPILER));
}

#[cfg(all(test, feature = "shader-compiler"))]
mod tests {
    use super::*;

    #[test]
    fn three_d_fragment_aliases_share_the_fragment_shader_contract() {
        let lua = Lua::new();
        add_shader_module(&lua, PathBuf::from(".")).expect("shader module");
        let shaders: Table = lua.globals().get("shaders").expect("shaders global");

        let create: mlua::Function = shaders
            .get("from3DFragmentSource")
            .expect("3D source constructor");
        let shader: AnyUserData = create
            .call((
                "#version 450\nvoid main() { gl_FragColor = color; }",
                mlua::Value::Nil,
            ))
            .expect("3D fragment handle");
        lua.globals()
            .set("materialShader", shader.clone())
            .expect("shader test global");
        lua.load("materialShader:setUniformColor('Tint', { r = 255, g = 128, b = 0, a = 64 })")
            .exec()
            .expect("color uniform");
        let shader = shader.borrow::<ShaderHandle>().expect("shader userdata");
        assert_eq!(&*shader.vertex_source, DEFAULT_VERTEX_SHADER);
        assert!(shader.program.source.contains("gl_FragColor"));
        let uniforms = shader.uniforms.lock().expect("uniforms");
        let tint = uniforms.floats.get("Tint").expect("Tint uniform");
        assert_eq!(tint[0], 1.0);
        assert!((tint[1] - 128.0 / 255.0).abs() < 1e-6);
        assert_eq!(tint[2], 0.0);
        assert!((tint[3] - 64.0 / 255.0).abs() < 1e-6);
        drop(uniforms);
        drop(shader);

        let supports: bool = shaders
            .get::<mlua::Function>("supports3DShaders")
            .expect("capability query")
            .call(())
            .expect("capability result");
        assert!(supports);
        assert!(shaders.contains_key("load3DFragment").expect("load alias"));
    }

    #[test]
    fn shader_loads_share_programs_and_keep_uniforms_and_file_content_independent()
    -> mlua::Result<()> {
        let root = std::env::temp_dir().join(format!(
            "neolove-shader-cache-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system time")
                .as_nanos(),
        ));
        fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        let path = root.join("test.frag");
        let source = "uniform float Gain; void main() { gl_FragColor = vec4(Gain); }";
        fs::write(&path, source).map_err(mlua::Error::external)?;
        let lua = Lua::new();
        add_shader_module(&lua, root)?;
        let from_source = lua
            .globals()
            .get::<Table>("shaders")?
            .get::<mlua::Function>("fromFragmentSource")?;
        let (first, second): (AnyUserData, AnyUserData) = lua
            .load(
                "local a = shaders.loadFragment('test.frag')
             local b = shaders.load3DFragment('test.frag')
             a:setUniform1f('Gain', 0.25)
             b:setUniform1f('Gain', 0.75)
             return a, b",
            )
            .eval()?;
        let inline: AnyUserData = from_source.call(source)?;
        let first = first.borrow::<ShaderHandle>()?;
        let second = second.borrow::<ShaderHandle>()?;
        let inline = inline.borrow::<ShaderHandle>()?;
        assert!(Arc::ptr_eq(&first.program, &second.program));
        assert!(Arc::ptr_eq(&first.program, &inline.program));
        assert_eq!(
            first.uniforms.lock().unwrap().floats["Gain"],
            [0.25, 0.0, 0.0, 0.0]
        );
        assert_eq!(
            second.uniforms.lock().unwrap().floats["Gain"],
            [0.75, 0.0, 0.0, 0.0]
        );

        let edited_source = source.replace("vec4(Gain)", "vec4(0.5)");
        fs::write(&path, &edited_source).map_err(mlua::Error::external)?;
        let edited: AnyUserData = lua
            .load("return shaders.loadFragment('test.frag')")
            .eval()?;
        let edited = edited.borrow::<ShaderHandle>()?;
        assert_eq!(&*edited.program.source, &edited_source);
        assert_eq!(&*first.program.source, source);
        fs::remove_file(&path).map_err(mlua::Error::external)?;
        fs::remove_dir(path.parent().unwrap()).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn portable_fragment_source_is_normalized_for_webgl_one() {
        let layout = PortableFragment::parse(
            "#version 450\nprecision highp float;\nuniform sampler2D Texture;\n\
             void main() { gl_FragColor = texture(Texture, uv) * color; }",
        )
        .unwrap();
        let source = build_web_fragment_source(&layout);
        assert!(!source.contains("#version"));
        assert_eq!(source.matches("uniform sampler2D Texture;").count(), 1);
        assert!(source.contains("varying mediump vec2 uv;"));
        assert!(source.contains("varying mediump vec4 color;"));
        assert!(source.contains("#define texture texture2D"));
    }

    /// Checks game shaders the way the Vulkan renderer compiles them. Lists the files in
    /// NEOLOVE_CHECK_SHADERS, separated by `:`; does nothing when it is unset.
    #[cfg(all(not(target_os = "emscripten"), feature = "vulkan"))]
    #[test]
    fn vulkan_compiles_shader_files_from_env() {
        let Ok(paths) = std::env::var("NEOLOVE_CHECK_SHADERS") else {
            return;
        };
        let mut failures = Vec::new();
        for path in paths.split(':').filter(|path| !path.is_empty()) {
            let text = std::fs::read_to_string(path).expect("shader file");
            let result = PortableFragment::parse(&text).and_then(|layout| {
                let source = layout.desktop_source(true);
                let module = naga::front::glsl::Frontend::default()
                    .parse(
                        &naga::front::glsl::Options::from(naga::ShaderStage::Fragment),
                        &source,
                    )
                    .map_err(|e| format!("parse: {e}"))?;
                naga::valid::Validator::new(
                    naga::valid::ValidationFlags::all(),
                    naga::valid::Capabilities::all(),
                )
                .validate(&module)
                .map(|_| ())
                .map_err(|e| format!("validate: {e:?}"))
            });
            match result {
                Ok(()) => println!("ok {path}"),
                Err(error) => failures.push(format!("{path}: {error}")),
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[cfg(all(not(target_os = "emscripten"), feature = "vulkan"))]
    #[test]
    fn native_custom_fragment_preserves_display_space_contract_in_hdr_scene() {
        let layout = PortableFragment::parse(
            "#version 450\nuniform float Gain;\n\
             void main() { gl_FragColor = texture2D(Texture, uv) * color * Gain; }",
        )
        .expect("runtime fragment source");
        let source = layout.desktop_source(true);
        assert!(source.contains("#define main __neolove_display_main"));
        assert!(source.contains("__neolove_display_main();"));
        assert!(source.contains("f_color.rgb = pow(max(f_color.rgb"));
        assert_eq!(layout.floats, vec![("Gain".to_string(), 1)]);
        assert!(layout.textures.is_empty());
    }

    #[test]
    fn mistakes_name_the_line_in_the_authors_file() {
        let mistake = |source: &str| {
            let shader = load_shader_from_sources(DEFAULT_VERTEX_SHADER, source);
            let mut registers = Vec::new();
            shader
                .prepare_software(&mut registers, None)
                .err()
                .expect(source)
        };
        let missing = mistake(
            "uniform float Gain = 1.0;\n\nvoid main() {\n    gl_FragColor = vec4(world_normal * Gian, time);\n}",
        );
        assert!(
            missing.contains("line 4: ") && missing.contains("Gian, time);"),
            "{missing}"
        );
        let types = mistake("void main() {\n    vec3 a = vec3(1.0);\n    gl_FragColor = a;\n}");
        assert!(types.contains("line 3: "), "{types}");
    }

    /// Every complete shader of the tutorial, and every starting point.
    #[test]
    fn shaders_of_the_tutorial_and_the_editor_run() {
        let manual = concat!(env!("CARGO_MANIFEST_DIR"), "/docs/manual/recipe-shaders.md");
        let manual = std::fs::read_to_string(manual).unwrap();
        let mut sources: Vec<String> = manual
            .split("```glsl\n")
            .skip(1)
            .map(|part| part.split("```").next().unwrap().to_owned())
            .filter(|source| source.contains("void main"))
            .collect();
        assert!(sources.len() >= 7);
        for file in
            std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src/editor/shaders")).unwrap()
        {
            sources.push(std::fs::read_to_string(file.unwrap().path()).unwrap());
        }
        for source in sources {
            parameters(&source).expect(&source);
            let shader = load_shader_from_sources(DEFAULT_VERTEX_SHADER, &source);
            let mut registers = Vec::new();
            let mut bound = shader
                .prepare_software(&mut registers, None)
                .expect(&source);
            bound.set_color([0.5; 4]);
            bound
                .run(FragmentInput {
                    uv: [0.3; 2],
                    coord: [5.0; 2],
                    front_facing: true,
                    surface: None,
                })
                .expect(&source);
            #[cfg(feature = "vulkan")]
            crate::gpu_renderer::check_fragment_shader(
                &PortableFragment::parse(&source)
                    .unwrap()
                    .desktop_source(true),
            )
            .expect(&source);
        }
    }

    #[test]
    fn shaders_read_their_surface_and_uniforms_have_defaults() {
        let run = |source: &str, surface: Option<Surface>| {
            let shader = load_shader_from_sources(DEFAULT_VERTEX_SHADER, source);
            let mut registers = Vec::new();
            let mut bound = shader.prepare_software(&mut registers, None).expect(source);
            bound.set_color([0.1, 0.2, 0.3, 0.4]);
            bound
                .run(FragmentInput {
                    uv: [0.0; 2],
                    coord: [0.0; 2],
                    front_facing: true,
                    surface,
                })
                .unwrap()
                .unwrap()
        };
        let surface = Some(Surface {
            position: [1.0, 2.0, 3.0],
            normal: [0.0, 0.0, -2.0],
            view: [0.0, 0.0, 5.0],
            base_color: [0.5, 0.6, 0.7, 0.8],
        });
        assert_eq!(
            run(
                "void main() { gl_FragColor = vec4(world_position, 1.0); }",
                surface
            ),
            [1.0, 2.0, 3.0, 1.0]
        );
        // A unit long, and on the camera's side.
        assert_eq!(
            run(
                "void main() { gl_FragColor = vec4(world_normal, view_direction.z); }",
                surface
            ),
            [0.0, 0.0, 1.0, 1.0]
        );
        assert_eq!(
            run("void main() { gl_FragColor = base_color; }", surface),
            [0.5, 0.6, 0.7, 0.8]
        );
        assert_eq!(
            run(
                "void main() { gl_FragColor = base_color + vec4(world_normal, 0.0); }",
                None
            ),
            [0.1, 0.2, 1.3, 0.4]
        );
        assert_eq!(
            run(
                "uniform vec3 Tint = vec3(1.0, 0.5, 0.25);\nuniform float Gain=2.0;\nvoid main() { gl_FragColor = vec4(Tint, Gain); }",
                None
            ),
            [1.0, 0.5, 0.25, 2.0]
        );
        // Also the first time it runs, when no register holds anything yet.
        assert_eq!(
            run(
                "void main() { vec3 local = vec3(0.5, 0.25, 0.125); gl_FragColor = vec4(local, 1.0); }",
                None
            ),
            [0.5, 0.25, 0.125, 1.0]
        );
        // A shader's own names win over the engine's.
        assert_eq!(
            run(
                "uniform float time; void main() { gl_FragColor = vec4(time); }",
                None
            ),
            [0.0; 4]
        );
        assert_eq!(
            run(
                "void main() { float time = 3.0; gl_FragColor = vec4(time); }",
                None
            ),
            [3.0; 4]
        );
        assert_eq!(
            run(
                "vec4 base_color() { return vec4(2.0); } void main() { gl_FragColor = base_color(); }",
                surface
            ),
            [2.0; 4]
        );
        assert_eq!(
            run(
                "#define time 4.0\nvoid main() { gl_FragColor = vec4(time); }",
                None
            ),
            [4.0; 4]
        );

        let layout =
            PortableFragment::parse("void main() { gl_FragColor = vec4(world_normal, time); }")
                .unwrap();
        assert!(layout.surface && layout.engine_time);
        assert!(build_web_fragment_source(&layout).contains("varying vec3 neolove_normal;"));
        assert!(build_web_fragment_source(&layout).contains("uniform float time;"));
        let plain =
            PortableFragment::parse("// time\nvoid main() { gl_FragColor = color; }").unwrap();
        assert!(!plain.surface && !plain.engine_time);
        assert!(
            PortableFragment::parse("uniform float Gain = other; void main() {}")
                .unwrap_err()
                .contains("Gain")
        );
        let uniforms = parameters("uniform vec4 Glow; // -1 to 1\nuniform float Speed = 2.0; // 0 to 5, in metres\nuniform vec3 RimTint;\nvoid main() { gl_FragColor = vec4(time); }").unwrap();
        assert_eq!(uniforms.len(), 3);
        assert_eq!(
            (uniforms[0].kind, uniforms[0].range),
            (ParameterKind::Numbers(4, [0.0; 4]), Some([-1.0, 1.0]))
        );
        assert_eq!(
            (uniforms[1].kind, uniforms[1].range),
            (
                ParameterKind::Numbers(1, [2.0, 0.0, 0.0, 0.0]),
                Some([0.0, 5.0])
            )
        );
        assert_eq!(uniforms[2].kind, ParameterKind::Color([0.0, 0.0, 0.0, 1.0]));
    }

    #[test]
    fn software_shader_draws_sampled_textures_and_tracks_uniform_changes() {
        use crate::{assets::ImageHandle, renderer::TextureFilter};
        use image::{Rgba, RgbaImage};
        let shader = load_shader_from_sources(
            DEFAULT_VERTEX_SHADER,
            r#"
            uniform sampler2D Overlay; // optional named texture
            uniform vec2 Gains;

            vec4 accumulate(vec2 p) {
                vec4 value = vec4(0.0);
                for (int i = 0; i < 3; ++i) {
                    if (i == 1) continue;
                    value += texture2D(Texture, p) * Gains.x;
                }
                return value * 0.5;
            }

            void main() {
                if (uv.x > 0.6) discard;
                vec2 p = mat2(0.0, 1.0, 1.0, 0.0) * uv;
                gl_FragColor = accumulate(p) * color + texture(Overlay, p) * Gains.y;
            }
        "#,
        );
        let mut pixels = RgbaImage::new(2, 1);
        pixels.put_pixel(0, 0, Rgba([255, 0, 0, 255]));
        pixels.put_pixel(1, 0, Rgba([0, 0, 255, 255]));
        let base = ImageHandle::from_rgba_image(pixels);
        let overlay =
            ImageHandle::from_rgba_image(RgbaImage::from_pixel(1, 1, Rgba([0, 255, 0, 255])));
        {
            let mut values = shader.uniforms.lock().unwrap();
            values.set_texture("Overlay".into(), overlay).unwrap();
            values
                .set_floats("Gains".into(), [0.5, 0.25, 0.0, 0.0])
                .unwrap();
        }

        let input = FragmentInput {
            uv: [0.2, 0.75],
            coord: [10.5, 6.5],
            front_facing: true,
            surface: None,
        };
        let mut registers = Vec::new();
        let mut bound = shader
            .prepare_software(&mut registers, Some((&base, TextureFilter::Nearest)))
            .unwrap();
        assert!(bound.varies_across_primitive());
        bound.set_color([1.0; 4]);
        assert_eq!(bound.run(input).unwrap(), Some([0.0, 0.25, 0.5, 0.75]));
        assert_eq!(
            bound
                .run(FragmentInput {
                    uv: [0.7, 0.1],
                    ..input
                })
                .unwrap(),
            None
        );

        shader
            .uniforms
            .lock()
            .unwrap()
            .set_floats("Gains".into(), [1.0, 0.0, 0.0, 0.0])
            .unwrap();
        let mut bound = shader
            .prepare_software(&mut registers, Some((&base, TextureFilter::Nearest)))
            .unwrap();
        bound.set_color([1.0; 4]);
        assert_eq!(bound.run(input).unwrap(), Some([0.0, 0.0, 1.0, 1.0]));
        assert_eq!(
            bound
                .run(FragmentInput {
                    uv: [0.1, 0.2],
                    ..input
                })
                .unwrap(),
            Some([1.0, 0.0, 0.0, 1.0])
        );
    }

    #[test]
    fn software_shader_uses_fixed_fragment_inputs_and_checks_loop_budget() {
        let shader = load_shader_from_sources(
            DEFAULT_VERTEX_SHADER,
            r#"
            void main() {
                gl_FragColor = vec4(gl_FragCoord.xy / 10.0, gl_FrontFacing ? 1.0 : 0.0, color.a);
            }
        "#,
        );
        let mut registers = Vec::new();
        let mut bound = shader.prepare_software(&mut registers, None).unwrap();
        bound.set_color([1.0, 1.0, 1.0, 0.5]);
        assert_eq!(
            bound
                .run(FragmentInput {
                    uv: [0.0; 2],
                    coord: [5.0, 3.0],
                    front_facing: true,
                    surface: None,
                })
                .unwrap(),
            Some([0.5, 0.3, 1.0, 0.5])
        );

        let shader = load_shader_from_sources(
            DEFAULT_VERTEX_SHADER,
            r#"
            uniform float Value;
            void main() {
                float x = Value;
                while (x < 1.0) { x += Value; }
                gl_FragColor = vec4(x);
            }
        "#,
        );
        let mut bound = shader.prepare_software(&mut registers, None).unwrap();
        assert!(!bound.varies_across_primitive());
        assert!(
            bound
                .run(FragmentInput {
                    uv: [0.0; 2],
                    coord: [0.0; 2],
                    front_facing: true,
                    surface: None,
                })
                .unwrap_err()
                .contains("loop limit")
        );
    }

    #[test]
    fn uniform_storage_has_backend_portable_limits() {
        let mut uniforms = ShaderUniforms::default();
        for index in 0..MAX_SHADER_FLOAT_UNIFORMS {
            uniforms
                .set_floats(format!("Value{index}"), [index as f32, 0.0, 0.0, 0.0])
                .expect("uniform within limit");
        }
        assert!(
            uniforms
                .set_floats("Overflow".to_string(), [0.0; 4])
                .expect_err("uniform overflow")
                .contains("maximum")
        );
        uniforms
            .set_floats("Value0".to_string(), [42.0, 0.0, 0.0, 0.0])
            .expect("replacing a uniform does not consume a slot");
    }
}

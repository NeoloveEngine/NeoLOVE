//! The engine's own shaders, compiled ahead of time.
//!
//! `builtin_shaders.bin` holds the SPIR-V of every shader listed below, so that
//! starting a game compiles none of them, and a game without shaders of its own
//! can be exported without the shader compiler (the `shader-compiler` feature).
//!
//! After changing a shader here, write the file again:
//!
//! ```sh
//! NEOLOVE_UPDATE_SHADERS=1 cargo test --bin neolove builtin_shaders
//! ```
//!
//! Until then a build with the compiler compiles the changed shader at startup,
//! a build without it doesn't compile, and the test below fails.
use super::*;

/// The error for a game's own shader in a build that cannot compile it.
#[cfg(not(feature = "shader-compiler"))]
pub(super) use crate::shader::NO_COMPILER;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum ShaderSource {
    Builtin(BuiltinShader),
    /// A fragment shader of the game, in the GLSL the engine generated from it.
    #[cfg_attr(not(feature = "shader-compiler"), allow(dead_code))]
    Custom(Arc<str>),
}

impl From<BuiltinShader> for ShaderSource {
    fn from(shader: BuiltinShader) -> Self {
        Self::Builtin(shader)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Stage {
    Vertex,
    Fragment,
}

macro_rules! builtin_shaders {
    ($($name:ident: $stage:ident = $source:expr,)+) => {
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
        pub(super) enum BuiltinShader { $($name),+ }

        impl BuiltinShader {
            const ALL: &'static [Self] = &[$(Self::$name),+];

            #[cfg(feature = "shader-compiler")]
            fn stage_and_source(self) -> (Stage, &'static str) {
                match self { $(Self::$name => (Stage::$stage, $source)),+ }
            }

            /// Known at compile time, so a build that never compiles shaders
            /// doesn't contain their source either.
            const fn fingerprint(self) -> u64 {
                match self { $(Self::$name => const { fingerprint(Stage::$stage, $source) }),+ }
            }
        }
    };
}

// `builtin_shaders.bin` has them in this order.
builtin_shaders! {
    PlainVertex: Vertex = BUILTIN_VERTEX_SHADER,
    SurfaceVertex: Vertex = SURFACE_VERTEX_SHADER,
    SpriteVertex: Vertex = SPRITE_VERTEX_SHADER,
    SpriteFragment: Fragment = BUILTIN_FRAGMENT_SHADER,
    LightComposite: Fragment = LIGHT_COMPOSITE_FRAGMENT_SHADER,
    Tonemap: Fragment = TONEMAP_FRAGMENT_SHADER,
    PerfOverlay: Fragment = PERF_OVERLAY_FRAGMENT_SHADER,
    BloomExtract: Fragment = BLOOM_EXTRACT_FRAGMENT_SHADER,
    BloomBlur: Fragment = BLOOM_BLUR_FRAGMENT_SHADER,
    MeshVertex: Vertex = NATIVE_MESH_VERTEX_SHADER,
    MeshFragment: Fragment = NATIVE_MESH_FRAGMENT_SHADER,
    ShadowVertex: Vertex = NATIVE_SHADOW_VERTEX_SHADER,
    ShadowFragment: Fragment = NATIVE_SHADOW_FRAGMENT_SHADER,
    EquirectangularSky: Fragment = EQUIRECTANGULAR_ENVIRONMENT_FRAGMENT_SHADER,
    CubemapSky: Fragment = CUBEMAP_ENVIRONMENT_FRAGMENT_SHADER,
    CanvasVertex: Vertex = canvas::VERTEX,
    CanvasFragment: Fragment = canvas::FRAGMENT,
    ScreenEffect: Fragment = screen_effects::SCREEN_EFFECT_FRAGMENT_SHADER,
    DepthCopy: Fragment = screen_effects::DEPTH_COPY_FRAGMENT_SHADER,
    DepthCopyMultisampled: Fragment = screen_effects::DEPTH_COPY_MULTISAMPLED_FRAGMENT_SHADER,
    SpriteDisplayFragment: Fragment = DISPLAY_FRAGMENT_SHADER,
}

/// One entry per shader (its fingerprint and its length in words, both as
/// little-endian `u64`), then the SPIR-V words of all of them.
const COMPILED: &[u8] = include_bytes!("builtin_shaders.bin");
const ENTRY: usize = 16;

/// FNV-1a over the stage and the GLSL source.
const fn fingerprint(stage: Stage, source: &str) -> u64 {
    let bytes = source.as_bytes();
    let mut hash = 0xcbf2_9ce4_8422_2325_u64 ^ stage as u64;
    let mut index = 0;
    while index < bytes.len() {
        hash = (hash ^ bytes[index] as u64).wrapping_mul(0x0100_0000_01b3);
        index += 1;
    }
    hash
}

/// Reads a number of the table, or 0 past its end.
const fn table(at: usize) -> u64 {
    let mut value = 0;
    let mut index = 0;
    while index < 8 && at + index < COMPILED.len() {
        value |= (COMPILED[at + index] as u64) << (8 * index);
        index += 1;
    }
    value
}

const fn is_current(shader: BuiltinShader) -> bool {
    table(shader as usize * ENTRY) == shader.fingerprint()
}

#[cfg(not(feature = "shader-compiler"))]
const _: () = {
    let mut index = 0;
    while index < BuiltinShader::ALL.len() {
        assert!(
            is_current(BuiltinShader::ALL[index]),
            "builtin_shaders.bin is out of date; run \
             `NEOLOVE_UPDATE_SHADERS=1 cargo test --bin neolove builtin_shaders`"
        );
        index += 1;
    }
};

impl BuiltinShader {
    fn compiled(self) -> Option<Vec<u32>> {
        if !is_current(self) {
            return None;
        }
        let length = |index: usize| table(index * ENTRY + 8) as usize * 4;
        let start = Self::ALL.len() * ENTRY + (0..self as usize).map(length).sum::<usize>();
        let bytes = COMPILED.get(start..start + length(self as usize))?;
        Some(
            bytes
                .chunks_exact(4)
                .map(|word| u32::from_le_bytes([word[0], word[1], word[2], word[3]]))
                .collect(),
        )
    }
}

/// SPIR-V for a shader. `label` names it in errors.
pub(super) fn spirv(source: &ShaderSource, label: &str) -> Result<Vec<u32>, String> {
    match source {
        ShaderSource::Builtin(shader) => {
            if let Some(words) = shader.compiled() {
                return Ok(words);
            }
            #[cfg(feature = "shader-compiler")]
            {
                let (stage, source) = shader.stage_and_source();
                compile(stage, source, label)
            }
            #[cfg(not(feature = "shader-compiler"))]
            Err(format!("built-in shader {shader:?} ({label}) is missing"))
        }
        #[cfg(feature = "shader-compiler")]
        ShaderSource::Custom(source) => compile(Stage::Fragment, source, label),
        #[cfg(not(feature = "shader-compiler"))]
        ShaderSource::Custom(_) => Err(NO_COMPILER.to_string()),
    }
}

#[cfg(feature = "shader-compiler")]
fn compile(stage: Stage, source: &str, label: &str) -> Result<Vec<u32>, String> {
    use naga::back::spv;
    let stage = match stage {
        Stage::Vertex => naga::ShaderStage::Vertex,
        Stage::Fragment => naga::ShaderStage::Fragment,
    };
    let module = naga::front::glsl::Frontend::default()
        .parse(&naga::front::glsl::Options::from(stage), source)
        .map_err(|e| {
            format!("failed to parse {label}: {}", crate::shader::describe_parse_errors(source, &e))
        })?;
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .map_err(|e| {
        let error = crate::shader::describe_validation_error(source, &e);
        format!("failed to validate {label}: {error}")
    })?;
    // Naga adds debug names in debug builds only. Without them every build
    // gives the same words.
    let mut options = spv::Options::default();
    options.flags.remove(spv::WriterFlags::DEBUG);
    let pipeline = spv::PipelineOptions { shader_stage: stage, entry_point: "main".to_string() };
    spv::write_vec(&module, &info, &options, Some(&pipeline))
        .map_err(|e| format!("failed to generate SPIR-V for {label}: {e}"))
}

#[cfg(all(test, feature = "shader-compiler"))]
pub(crate) fn check_fragment(source: &str) -> Result<(), String> {
    compile(Stage::Fragment, source, "shader").map(|_| ())
}

#[cfg(all(test, feature = "shader-compiler"))]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn builtin_shaders_file_is_current() {
        let mut entries = Vec::new();
        let mut code = Vec::new();
        for shader in BuiltinShader::ALL {
            let (stage, source) = shader.stage_and_source();
            let words = compile(stage, source, &format!("{shader:?}")).expect("built-in shader");
            entries.extend_from_slice(&shader.fingerprint().to_le_bytes());
            entries.extend_from_slice(&(words.len() as u64).to_le_bytes());
            code.extend(words.iter().flat_map(|word| word.to_le_bytes()));
        }
        entries.extend(code);
        if std::env::var_os("NEOLOVE_UPDATE_SHADERS").is_some() {
            let file = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("src/gpu_renderer/builtin_shaders.bin");
            std::fs::write(file, entries).expect("write builtin_shaders.bin");
            return;
        }
        assert!(
            entries == COMPILED,
            "builtin_shaders.bin is out of date; run \
             `NEOLOVE_UPDATE_SHADERS=1 cargo test --bin neolove builtin_shaders`"
        );
        for shader in BuiltinShader::ALL {
            let (stage, source) = shader.stage_and_source();
            let words = shader.compiled().expect("current shader");
            assert_eq!(words, compile(stage, source, "again").expect("built-in shader"));
        }
    }

    /// A build without the compiler fails when a built-in shader isn't in the
    /// list, so every shader in the renderer's source has to be.
    #[test]
    fn builtin_shaders_list_is_complete() {
        fn count(path: &Path) -> usize {
            if path.is_dir() {
                let entries = std::fs::read_dir(path).expect("renderer source folder");
                return entries.map(|entry| count(&entry.expect("entry").path())).sum();
            }
            if path.extension().is_none_or(|extension| extension != "rs") {
                return 0;
            }
            let text = std::fs::read_to_string(path).expect("renderer source");
            text.matches(concat!("r#\"#", "version 450")).count()
        }
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let found = count(&source.join("gpu_renderer.rs")) + count(&source.join("gpu_renderer"));
        // `sprite_fragment_shader!` makes two shaders of one source.
        assert_eq!(
            found + 1,
            BuiltinShader::ALL.len(),
            "add the new shader to builtin_shaders! in gpu_renderer/builtin_shaders.rs"
        );
    }
}

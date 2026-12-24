//! From the author's GLSL to SPIR-V: fills in the version, the group size and the
//! places of buffers and uniforms, so that nobody has to count bindings.

use crate::shader::{
    BODY_MARK, blank, describe_parse_errors, describe_validation_error, without_comments,
};

pub(super) const MAX_UNIFORMS: usize = 32;
/// Vulkan promises at least four, and every desktop card has many more.
pub(super) const MAX_BUFFERS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Scalar {
    Float,
    Int,
    Uint,
    Bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Uniform {
    pub(super) name: String,
    pub(super) scalar: Scalar,
    pub(super) len: usize,
}

/// A program as written, taken apart.
#[derive(Debug, PartialEq)]
pub(super) struct Source {
    body: String,
    /// In the order of their bindings, which start at 1.
    pub(super) buffers: Vec<String>,
    pub(super) uniforms: Vec<Uniform>,
    has_group_size: bool,
    has_barrier: bool,
}

pub(super) struct Compiled {
    pub(super) words: Vec<u32>,
    pub(super) group_size: [u32; 3],
}

fn is_name(name: &str) -> bool {
    name.bytes()
        .enumerate()
        .all(|(i, b)| b == b'_' || b.is_ascii_alphabetic() || (i > 0 && b.is_ascii_digit()))
        && !name.is_empty()
}

fn uniform_type(name: &str) -> Option<(Scalar, usize)> {
    Some(match name {
        "float" => (Scalar::Float, 1),
        "vec2" => (Scalar::Float, 2),
        "vec3" => (Scalar::Float, 3),
        "vec4" => (Scalar::Float, 4),
        "int" => (Scalar::Int, 1),
        "ivec2" => (Scalar::Int, 2),
        "ivec3" => (Scalar::Int, 3),
        "ivec4" => (Scalar::Int, 4),
        "uint" => (Scalar::Uint, 1),
        "uvec2" => (Scalar::Uint, 2),
        "uvec3" => (Scalar::Uint, 3),
        "uvec4" => (Scalar::Uint, 4),
        "bool" => (Scalar::Bool, 1),
        _ => return None,
    })
}

impl Source {
    pub(super) fn parse(source: &str) -> Result<Self, String> {
        let mut body = source.as_bytes().to_vec();
        let scanned = without_comments(source);
        let scanned = std::str::from_utf8(&scanned).map_err(|error| error.to_string())?;
        let bytes = scanned.as_bytes();
        let mut buffers: Vec<String> = Vec::new();
        let mut uniforms: Vec<Uniform> = Vec::new();
        // Where to insert the layout of each buffer.
        let mut layouts = Vec::new();
        let mut has_group_size = false;
        let (mut depth, mut start, mut i) = (0usize, None, 0);
        while i < bytes.len() {
            match bytes[i] {
                b'#' => {
                    let end = scanned[i..]
                        .find('\n')
                        .map_or(bytes.len(), |end| i + end + 1);
                    if scanned[i + 1..end].split_whitespace().next() == Some("version") {
                        blank(&mut body[i..end]);
                    }
                    i = end;
                    continue;
                }
                b'{' => {
                    let begin = start.unwrap_or(i);
                    if depth == 0
                        && let Some((at, name)) = buffer_block(&scanned[begin..i])?
                    {
                        // An author's own layout would clash with the engine's.
                        blank(&mut body[begin..begin + at]);
                        if buffers.iter().any(|other| *other == name) {
                            return Err(format!("two buffers are called '{name}'"));
                        }
                        buffers.push(name);
                        layouts.push(begin + at);
                    }
                    depth += 1;
                }
                b'}' => {
                    depth = depth.saturating_sub(1);
                    // `buffer A { ... };` ends at the semicolon, a function here.
                    if depth == 0 {
                        start = None;
                    }
                }
                b';' if depth == 0 => {
                    let begin = start.take().unwrap_or(i);
                    let statement = &scanned[begin..i];
                    if statement.starts_with("uniform") {
                        let words: Vec<&str> = statement.split_whitespace().skip(1).collect();
                        let kind = words.first().and_then(|kind| uniform_type(kind));
                        let (Some((scalar, len)), [_, name]) = (kind, &words[..]) else {
                            return Err(format!(
                                "'{}' is not supported: a uniform is one float, int, uint, bool or vector in a statement of its own, and larger data goes in a buffer",
                                statement.trim()
                            ));
                        };
                        if !is_name(name) {
                            return Err(format!("'{name}' can't be the name of a uniform"));
                        }
                        uniforms.push(Uniform {
                            name: (*name).to_owned(),
                            scalar,
                            len,
                        });
                        blank(&mut body[begin..=i]);
                    } else if statement.contains("local_size_") {
                        has_group_size = true;
                    }
                }
                byte if depth == 0 && !byte.is_ascii_whitespace() && start.is_none() => {
                    start = Some(i);
                }
                _ => {}
            }
            i += 1;
        }
        if buffers.is_empty() {
            return Err(
                "a gpu program needs a buffer to put its results in, such as `buffer Values { float values[]; };`"
                    .into(),
            );
        }
        if buffers.len() > MAX_BUFFERS || uniforms.len() > MAX_UNIFORMS {
            return Err(format!(
                "a gpu program can have {MAX_BUFFERS} buffers and {MAX_UNIFORMS} uniforms"
            ));
        }
        let mut body = String::from_utf8(body).map_err(|error| error.to_string())?;
        for (index, at) in layouts.iter().enumerate().rev() {
            body.insert_str(
                *at,
                &format!("layout(std430, set = 0, binding = {}) ", index + 1),
            );
        }
        Ok(Self {
            body,
            buffers,
            uniforms,
            has_group_size,
            has_barrier: scanned.contains("barrier"),
        })
    }

    /// The full GLSL for work counted in 1, 2 or 3 directions.
    fn glsl(&self, dimensions: usize) -> String {
        let mut source = String::from("#version 450\n");
        if !self.has_group_size {
            source.push_str(match dimensions {
                1 => "layout(local_size_x = 64) in;\n",
                2 => "layout(local_size_x = 8, local_size_y = 8) in;\n",
                _ => "layout(local_size_x = 4, local_size_y = 4, local_size_z = 4) in;\n",
            });
        }
        // Whole numbers would not all survive a trip through floats.
        source.push_str(&format!(
            "layout(std140, set = 0, binding = 0) uniform NeoLoveInputs {{ uvec4 neolove_count; uvec4 neolove_inputs[{MAX_UNIFORMS}]; }};\n"
        ));
        for (index, uniform) in self.uniforms.iter().enumerate() {
            let parts = &"xyzw"[..uniform.len];
            let value = format!("neolove_inputs[{index}].{parts}");
            let value = match (uniform.scalar, uniform.len) {
                (Scalar::Float, _) => format!("uintBitsToFloat({value})"),
                (Scalar::Int, 1) => format!("int({value})"),
                (Scalar::Int, len) => format!("ivec{len}({value})"),
                (Scalar::Uint, _) => value,
                (Scalar::Bool, _) => format!("({value} != 0u)"),
            };
            source.push_str(&format!("#define {} ({value})\n", uniform.name));
        }
        // Work comes in whole groups. Those past the end do nothing, except where
        // the others would wait for them.
        if !self.has_barrier {
            source.push_str("#define main neolove_program\n");
        }
        source.push_str(BODY_MARK);
        source.push_str(&self.body);
        if !self.has_barrier {
            source.push_str(
                "\n#undef main\nvoid main() {\nuvec3 neolove_id = gl_GlobalInvocationID;\nif (neolove_id.x < neolove_count.x && neolove_id.y < neolove_count.y && neolove_id.z < neolove_count.z) neolove_program();\n}\n",
            );
        }
        source
    }

    pub(super) fn compile(&self, dimensions: usize) -> Result<Compiled, String> {
        use naga::back::spv;
        use naga::proc::{BoundsCheckPolicies, BoundsCheckPolicy};
        let source = self.glsl(dimensions);
        let mut module = naga::front::glsl::Frontend::default()
            .parse(
                &naga::front::glsl::Options::from(naga::ShaderStage::Compute),
                &source,
            )
            .map_err(|error| describe_parse_errors(&source, &error))?;
        for (_, function) in module.functions.iter_mut() {
            widen_barriers(&mut function.body);
        }
        for entry in &mut module.entry_points {
            widen_barriers(&mut entry.function.body);
        }
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .map_err(|error| describe_validation_error(&source, &error))?;
        // An index past the end of a buffer reads 0 and writes nothing. On its own
        // a card may do anything, up to resetting itself.
        let mut options = spv::Options {
            bounds_check_policies: BoundsCheckPolicies {
                index: BoundsCheckPolicy::Restrict,
                buffer: BoundsCheckPolicy::ReadZeroSkipWrite,
                image_load: BoundsCheckPolicy::ReadZeroSkipWrite,
                binding_array: BoundsCheckPolicy::Unchecked,
            },
            ..Default::default()
        };
        options.flags.remove(spv::WriterFlags::DEBUG);
        let stage = spv::PipelineOptions {
            shader_stage: naga::ShaderStage::Compute,
            entry_point: "main".into(),
        };
        let words = spv::write_vec(&module, &info, &options, Some(&stage))
            .map_err(|error| error.to_string())?;
        let group_size = module
            .entry_points
            .first()
            .ok_or("the program has no main function")?
            .workgroup_size
            .map(|size| size.max(1));
        Ok(Compiled { words, group_size })
    }
}

/// GLSL's `barrier()` waits for the whole group. Naga reads it as a barrier for a
/// subgroup, which is smaller and an optional feature of graphics cards.
fn widen_barriers(block: &mut naga::Block) {
    use naga::{Barrier, Statement};
    for statement in block.iter_mut() {
        match statement {
            Statement::ControlBarrier(barrier) => {
                *barrier = Barrier::STORAGE | Barrier::WORK_GROUP;
            }
            Statement::Block(block) => widen_barriers(block),
            Statement::If { accept, reject, .. } => {
                widen_barriers(accept);
                widen_barriers(reject);
            }
            Statement::Switch { cases, .. } => {
                for case in cases {
                    widen_barriers(&mut case.body);
                }
            }
            Statement::Loop {
                body, continuing, ..
            } => {
                widen_barriers(body);
                widen_barriers(continuing);
            }
            _ => {}
        }
    }
}

/// Whether a block is a buffer: where its declaration starts after any layout,
/// and its name.
fn buffer_block(header: &str) -> Result<Option<(usize, String)>, String> {
    let mut at = 0;
    if header.starts_with("layout") {
        let Some(close) = header.find(')') else {
            return Ok(None);
        };
        at = close + 1;
    }
    let mut words = header[at..].split_whitespace();
    let is_buffer = words
        .by_ref()
        .take_while(|word| {
            matches!(
                *word,
                "readonly" | "writeonly" | "coherent" | "restrict" | "volatile" | "buffer"
            )
        })
        .any(|word| word == "buffer");
    if !is_buffer {
        return Ok(None);
    }
    match words.next() {
        Some(name) if is_name(name) => Ok(Some((at, name.to_owned()))),
        _ => Err("a buffer needs a name, as in `buffer Values { float values[]; };`".into()),
    }
}

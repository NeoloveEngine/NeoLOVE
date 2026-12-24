// The GLSL front end runs once per shader. Lower its IR to a small register
// program so a fragment needs only reusable storage and no parsing or allocation.
mod compile;
mod ops;

use crate::assets::ImageHandle;
use crate::renderer::TextureFilter;
use image::RgbaImage;
use naga::{BinaryOperator, MathFunction, RelationalFunction, ScalarKind, UnaryOperator};
use std::sync::Arc;

use super::{MAX_SHADER_FLOAT_UNIFORMS, MAX_SHADER_TEXTURE_UNIFORMS};

const TEXTURE_COUNT: usize = MAX_SHADER_TEXTURE_UNIFORMS + 1;
const MAX_LOOP_ITERATIONS: u32 = 4096;
const MAX_FUNCTION_CALLS: u32 = 8192;
const MAX_CALL_DEPTH: u8 = 64;

#[derive(Clone, Copy, Debug)]
struct Slot {
    at: usize,
    len: usize,
}

#[derive(Clone, Copy, Debug)]
enum Address {
    Fixed(usize),
    Indirect(usize),
}

impl Address {
    #[inline]
    fn read(self, registers: &[u32]) -> usize {
        match self {
            Self::Fixed(at) => at,
            Self::Indirect(at) => registers[at] as usize,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Numeric {
    kind: ScalarKind,
    columns: usize,
    rows: usize,
}

#[derive(Debug)]
enum Instruction {
    Copy {
        dst: Slot,
        src: usize,
    },
    Load {
        dst: Slot,
        src: Address,
    },
    Store {
        dst: Address,
        src: Slot,
    },
    Index {
        dst: Slot,
        base: Address,
        index: usize,
        count: usize,
        stride: usize,
        pointer: bool,
    },
    Splat {
        dst: Slot,
        src: usize,
    },
    Swizzle {
        dst: Slot,
        src: usize,
        order: [usize; 4],
    },
    Sample {
        dst: usize,
        image: usize,
        uv: usize,
    },
    TextureSize {
        dst: usize,
        image: usize,
    },
    Texel {
        dst: usize,
        image: usize,
        point: usize,
    },
    Unary {
        dst: Slot,
        src: usize,
        op: UnaryOperator,
        kind: ScalarKind,
    },
    Binary {
        dst: Slot,
        left: Slot,
        right: Slot,
        op: BinaryOperator,
        lhs: Numeric,
        rhs: Numeric,
    },
    Math {
        dst: Slot,
        op: MathFunction,
        args: [Slot; 3],
        ty: Numeric,
        factor: ScalarKind,
    },
    Relational {
        dst: Slot,
        src: Slot,
        op: RelationalFunction,
    },
    Cast {
        dst: Slot,
        src: usize,
        from: ScalarKind,
        to: ScalarKind,
    },
    Select {
        dst: Slot,
        condition: Slot,
        accept: usize,
        reject: usize,
    },
    Jump(usize),
    JumpIf {
        condition: usize,
        when: bool,
        target: usize,
    },
    Switch {
        selector: usize,
        cases: Box<[(u32, usize)]>,
        default: usize,
    },
    Loop,
    Call {
        function: usize,
        args: Box<[Slot]>,
        result: Option<Slot>,
    },
    Return(Option<Slot>),
    Discard,
}

#[derive(Debug)]
struct Function {
    args: Vec<Slot>,
    locals: Vec<(Slot, usize)>,
    code: Vec<Instruction>,
}

#[derive(Debug)]
pub(super) struct Program {
    initial: Vec<u32>,
    reset_globals: Vec<(Slot, usize)>,
    functions: Vec<Function>,
    main: usize,
    uv: Option<usize>,
    coord: Option<usize>,
    color: usize,
    front_facing: Option<usize>,
    surface: [Option<usize>; 4],
    output: usize,
    uniforms: Option<usize>,
}

#[derive(Clone, Copy)]
pub(crate) struct FragmentInput {
    pub(crate) uv: [f32; 2],
    pub(crate) coord: [f32; 2],
    pub(crate) front_facing: bool,
    /// Without it the shader is on a flat shape with this colour.
    pub(crate) surface: Option<super::Surface>,
}

struct Texture {
    pixels: Arc<RgbaImage>,
    filter: TextureFilter,
}

impl Texture {
    fn from_image(image: &ImageHandle, filter: TextureFilter) -> Result<Self, String> {
        let snapshot = image.snapshot().map_err(|err| err.to_string())?;
        Ok(Self {
            pixels: snapshot.into_parts().2,
            filter,
        })
    }

    fn texel(&self, x: i32, y: i32) -> [f32; 4] {
        if x < 0 || y < 0 {
            return [0.0; 4];
        }
        self.pixels
            .get_pixel_checked(x as u32, y as u32)
            .map_or([0.0; 4], |pixel| {
                pixel.0.map(|channel| channel as f32 * (1.0 / 255.0))
            })
    }

    fn sample(&self, uv: [f32; 2]) -> [f32; 4] {
        let (width, height) = self.pixels.dimensions();
        if width == 0 || height == 0 {
            return [1.0; 4];
        }
        let x = uv[0].clamp(0.0, 1.0) * width as f32;
        let y = uv[1].clamp(0.0, 1.0) * height as f32;
        let max_x = width as i32 - 1;
        let max_y = height as i32 - 1;
        if matches!(self.filter, TextureFilter::Nearest) {
            return self.texel((x as i32).min(max_x), (y as i32).min(max_y));
        }
        let x = x - 0.5;
        let y = y - 0.5;
        let x0 = x.floor();
        let y0 = y.floor();
        let tx = x - x0;
        let ty = y - y0;
        let x1 = (x0 as i32 + 1).clamp(0, max_x);
        let y1 = (y0 as i32 + 1).clamp(0, max_y);
        let x0 = (x0 as i32).clamp(0, max_x);
        let y0 = (y0 as i32).clamp(0, max_y);
        let tl = self.texel(x0, y0);
        let tr = self.texel(x1, y0);
        let bl = self.texel(x0, y1);
        let br = self.texel(x1, y1);
        std::array::from_fn(|i| {
            let top = tl[i] + (tr[i] - tl[i]) * tx;
            let bottom = bl[i] + (br[i] - bl[i]) * tx;
            top + (bottom - top) * ty
        })
    }
}

pub(crate) struct SoftwareShader<'a> {
    program: &'a Program,
    registers: &'a mut Vec<u32>,
    textures: [Option<Texture>; TEXTURE_COUNT],
}

#[derive(Default)]
struct Budget {
    iterations: u32,
    calls: u32,
}

type Evaluation = Result<Option<Slot>, &'static str>;

impl<'a> SoftwareShader<'a> {
    pub(super) fn new<'images>(
        program: &'a Program,
        registers: &'a mut Vec<u32>,
        uniforms: &[[f32; 4]; MAX_SHADER_FLOAT_UNIFORMS],
        base: Option<(&ImageHandle, TextureFilter)>,
        extra: impl Iterator<Item = Option<&'images ImageHandle>>,
    ) -> Result<Self, String> {
        let mut textures = std::array::from_fn(|_| None);
        textures[0] = base
            .map(|(image, filter)| Texture::from_image(image, filter))
            .transpose()?;
        for (slot, image) in textures[1..].iter_mut().zip(extra) {
            *slot = image
                .map(|image| Texture::from_image(image, TextureFilter::Linear))
                .transpose()?;
        }
        registers.clear();
        registers.extend_from_slice(&program.initial);
        if let Some(at) = program.uniforms {
            for (dst, src) in registers[at..].iter_mut().zip(uniforms.as_flattened()) {
                *dst = src.to_bits();
            }
        }
        Ok(Self {
            program,
            registers,
            textures,
        })
    }

    pub(crate) fn varies_across_primitive(&self) -> bool {
        self.program.uv.is_some() || self.program.coord.is_some()
    }

    /// Whether `FragmentInput::surface` makes a difference.
    pub(crate) fn reads_surface(&self) -> bool {
        self.program.surface.iter().any(Option::is_some)
    }

    pub(crate) fn set_color(&mut self, color: [f32; 4]) {
        self.registers[self.program.color..][..4].copy_from_slice(&color.map(f32::to_bits));
    }

    #[inline]
    pub(crate) fn run(&mut self, input: FragmentInput) -> Result<Option<[f32; 4]>, &'static str> {
        let program = self.program;
        let r = &mut *self.registers;
        for &(slot, src) in &program.reset_globals {
            copy(r, slot, src);
        }
        if let Some(at) = program.uv {
            r[at..][..2].copy_from_slice(&input.uv.map(f32::to_bits));
        }
        if let Some(at) = program.coord {
            r[at..][..2].copy_from_slice(&input.coord.map(f32::to_bits));
        }
        if let Some(at) = program.front_facing {
            r[at] = u32::from(input.front_facing);
        }
        if self.program.surface.iter().any(Option::is_some) {
            let surface = input.surface.unwrap_or_else(|| {
                super::Surface::flat(std::array::from_fn(|i| {
                    f32::from_bits(r[program.color + i])
                }))
            });
            let values: [&[f32]; 4] = [
                &surface.position,
                &surface.normal,
                &surface.view,
                &surface.base_color,
            ];
            for (at, values) in program.surface.iter().zip(values) {
                if let Some(at) = *at {
                    for (register, value) in r[at..].iter_mut().zip(values) {
                        *register = value.to_bits();
                    }
                }
            }
        }

        match self.execute(program.main, &mut Budget::default(), 0) {
            Err("discard") => Ok(None),
            Err(err) => Err(err),
            Ok(_) => Ok(Some(std::array::from_fn(|i| {
                f32::from_bits(self.registers[program.output + i])
            }))),
        }
    }

    fn execute(&mut self, function: usize, budget: &mut Budget, depth: u8) -> Evaluation {
        use Instruction::*;
        let f = &self.program.functions[function];
        let r = &mut *self.registers;
        for &(slot, src) in &f.locals {
            copy(r, slot, src);
        }
        let mut pc = 0;
        while let Some(op) = f.code.get(pc) {
            pc += 1;
            let r = &mut *self.registers;
            match *op {
                Copy { dst, src } => copy(r, dst, src),
                Load { dst, src } => {
                    let src = src.read(r);
                    if src != 0 {
                        copy(r, dst, src);
                    } else {
                        r[dst.at..][..dst.len].fill(0);
                    }
                }
                Store { dst, src } => {
                    let dst = dst.read(r);
                    if dst != 0 {
                        copy(
                            r,
                            Slot {
                                at: dst,
                                len: src.len,
                            },
                            src.at,
                        );
                    }
                }
                Index {
                    dst,
                    base,
                    index,
                    count,
                    stride,
                    pointer,
                } => {
                    let index = r[index] as usize;
                    let base = base.read(r);
                    let src = if base != 0 && index < count {
                        base + index * stride
                    } else {
                        0
                    };
                    if pointer {
                        r[dst.at] = src as u32;
                    } else if src != 0 {
                        copy(r, dst, src);
                    } else {
                        r[dst.at..][..dst.len].fill(0);
                    }
                }
                Splat { dst, src } => {
                    let value = r[src];
                    r[dst.at..][..dst.len].fill(value);
                }
                Swizzle { dst, src, order } => {
                    for i in 0..dst.len {
                        r[dst.at + i] = r[src + order[i]];
                    }
                }
                Sample { dst, image, uv } => {
                    let color = self.textures[r[image] as usize]
                        .as_ref()
                        .map_or([1.0; 4], |tex| {
                            tex.sample([f32::from_bits(r[uv]), f32::from_bits(r[uv + 1])])
                        });
                    r[dst..][..4].copy_from_slice(&color.map(f32::to_bits));
                }
                TextureSize { dst, image } => {
                    let [width, height] = self.textures[r[image] as usize]
                        .as_ref()
                        .map_or([1, 1], |tex| [tex.pixels.width(), tex.pixels.height()]);
                    r[dst..][..2].copy_from_slice(&[width, height]);
                }
                Texel { dst, image, point } => {
                    let color = self.textures[r[image] as usize]
                        .as_ref()
                        .map_or([1.0; 4], |tex| {
                            tex.texel(r[point] as i32, r[point + 1] as i32)
                        });
                    r[dst..][..4].copy_from_slice(&color.map(f32::to_bits));
                }
                Unary { dst, src, op, kind } => {
                    for i in 0..dst.len {
                        r[dst.at + i] = ops::unary(op, kind, r[src + i]);
                    }
                }
                Binary {
                    dst,
                    left,
                    right,
                    op,
                    lhs,
                    rhs,
                } => ops::binary(r, dst, op, left, right, lhs, rhs),
                Math {
                    dst,
                    op,
                    args,
                    ty,
                    factor,
                } => ops::math(r, dst, op, args, ty, factor),
                Relational { dst, src, op } => {
                    use RelationalFunction::*;
                    let values = &r[src.at..][..src.len];
                    match op {
                        All => r[dst.at] = u32::from(values.iter().all(|x| *x != 0)),
                        Any => r[dst.at] = u32::from(values.iter().any(|x| *x != 0)),
                        IsNan | IsInf => {
                            for i in 0..dst.len {
                                let value = f32::from_bits(r[src.at + i]);
                                r[dst.at + i] = u32::from(if op == IsNan {
                                    value.is_nan()
                                } else {
                                    value.is_infinite()
                                });
                            }
                        }
                    }
                }
                Cast { dst, src, from, to } => {
                    for i in 0..dst.len {
                        r[dst.at + i] = ops::cast(r[src + i], from, to);
                    }
                }
                Select {
                    dst,
                    condition,
                    accept,
                    reject,
                } => {
                    if condition.len == 1 {
                        let src = if r[condition.at] != 0 { accept } else { reject };
                        copy(r, dst, src);
                    } else {
                        for i in 0..dst.len {
                            let src = if r[condition.at + i] != 0 {
                                accept
                            } else {
                                reject
                            };
                            r[dst.at + i] = r[src + i];
                        }
                    }
                }
                Jump(target) => pc = target,
                JumpIf {
                    condition,
                    when,
                    target,
                } => {
                    if (r[condition] != 0) == when {
                        pc = target;
                    }
                }
                Switch {
                    selector,
                    ref cases,
                    default,
                } => {
                    pc = cases
                        .iter()
                        .find(|(value, _)| *value == r[selector])
                        .map_or(default, |&(_, target)| target);
                }
                Loop => {
                    budget.iterations += 1;
                    if budget.iterations > MAX_LOOP_ITERATIONS {
                        return Err("fragment shader exceeded the software loop limit");
                    }
                }
                Call {
                    function,
                    ref args,
                    result,
                } => {
                    budget.calls += 1;
                    if depth >= MAX_CALL_DEPTH || budget.calls > MAX_FUNCTION_CALLS {
                        return Err("fragment shader exceeded the software function call limit");
                    }
                    for (&dst, src) in self.program.functions[function]
                        .args
                        .iter()
                        .zip(args.iter())
                    {
                        copy(r, dst, src.at);
                    }
                    let returned = self.execute(function, budget, depth + 1)?;
                    let registers = &mut *self.registers;
                    if let (Some(dst), Some(src)) = (result, returned) {
                        copy(registers, dst, src.at);
                    }
                }
                Return(value) => return Ok(value),
                Discard => return Err("discard"),
            }
        }
        Ok(None)
    }
}

#[inline]
fn copy(registers: &mut [u32], dst: Slot, src: usize) {
    match dst.len {
        1 => registers[dst.at] = registers[src],
        2 => {
            let pair = [registers[src], registers[src + 1]];
            registers[dst.at..][..2].copy_from_slice(&pair);
        }
        4 => {
            let quad = [
                registers[src],
                registers[src + 1],
                registers[src + 2],
                registers[src + 3],
            ];
            registers[dst.at..][..4].copy_from_slice(&quad);
        }
        len => registers.copy_within(src..src + len, dst.at),
    }
}

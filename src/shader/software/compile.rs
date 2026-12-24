use super::*;
use naga::{
    AddressSpace, Arena, ArraySize, Block, Expression, Handle, ImageClass, ImageDimension, Literal,
    Module, SampleLevel, Statement, SwitchValue, TypeInner,
    valid::{FunctionInfo, GlobalUse},
};

const MAX_REGISTERS: usize = 65_536;

impl Program {
    pub(in crate::shader) fn compile(source: &str) -> Result<Self, String> {
        let result = (|| {
            let module = naga::front::glsl::Frontend::default()
                .parse(
                    &naga::front::glsl::Options::from(naga::ShaderStage::Fragment),
                    source,
                )
                .map_err(|err| crate::shader::describe_parse_errors(source, &err))?;
            let info = naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::empty(),
            )
            .validate(&module)
            .map_err(|err| crate::shader::describe_validation_error(source, &err))?;
            let (main, _) = module
                .functions
                .iter()
                .find(|(_, func)| func.name.as_deref() == Some("main"))
                .ok_or("missing fragment main function")?;
            let mut compiler = Compiler {
                module: &module,
                registers: vec![0],
                globals: Vec::new(),
                constants: Default::default(),
                words: Default::default(),
            };
            let mut program = Program {
                initial: Vec::new(),
                reset_globals: Vec::new(),
                functions: Vec::new(),
                main: main.index(),
                uv: None,
                coord: None,
                color: 0,
                front_facing: None,
                surface: [None; 4],
                output: 0,
                uniforms: None,
            };
            for (handle, global) in module.global_variables.iter() {
                let slot = compiler.allocate(size(&module, &module.types[global.ty].inner)?)?;
                let read = info[main][handle].contains(GlobalUse::READ);
                let name = global.name.as_deref().unwrap_or("");
                let readonly = match (global.space, global.binding, name) {
                    (AddressSpace::Handle, Some(binding), _) => {
                        compiler.registers[slot.at] = match binding.binding {
                            0 | 1 => 0,
                            index @ 3..=10 => 1 + (index - 3) / 2,
                            _ => return Err("unsupported texture resource binding".into()),
                        };
                        compiler.globals.push(Operand::Value(slot));
                        continue;
                    }
                    (AddressSpace::Uniform, Some(binding), _) if binding.binding == 2 => {
                        program.uniforms = Some(slot.at);
                        true
                    }
                    (AddressSpace::Private, _, "uv") => {
                        program.uv = read.then_some(slot.at);
                        true
                    }
                    (AddressSpace::Private, _, "color") => {
                        program.color = slot.at;
                        true
                    }
                    (AddressSpace::Private, _, "gl_FragCoord") => {
                        program.coord = read.then_some(slot.at);
                        compiler.registers[slot.at + 3] = 1.0f32.to_bits();
                        true
                    }
                    (AddressSpace::Private, _, "gl_FrontFacing") => {
                        program.front_facing = read.then_some(slot.at);
                        true
                    }
                    (AddressSpace::Private, _, _)
                        if super::super::SURFACE_VARYINGS
                            .iter()
                            .any(|(_, input)| *input == name) =>
                    {
                        let input = super::super::SURFACE_VARYINGS
                            .iter()
                            .position(|(_, input)| *input == name)
                            .unwrap_or_default();
                        program.surface[input] = Some(slot.at);
                        true
                    }
                    (AddressSpace::Private, _, _) => {
                        if name == "f_color" {
                            program.output = slot.at;
                        }
                        let initial = match global.init {
                            Some(expr) => compiler.constant(expr)?,
                            None => compiler.zero(slot.len)?,
                        };
                        program.reset_globals.push((slot, initial.at));
                        false
                    }
                    _ => return Err(format!("unsupported storage for fragment variable {name}")),
                };
                compiler
                    .globals
                    .push(Operand::Pointer(Address::Fixed(slot.at), readonly));
            }
            if program.output == 0 {
                return Err("fragment shader must write gl_FragColor".into());
            }
            for (handle, function) in module.functions.iter() {
                program
                    .functions
                    .push(compiler.function(function, &info[handle])?);
            }
            program.initial = compiler.registers;
            Ok(program)
        })();
        result.map_err(|err: String| format!("2D software fragment shader: {err}"))
    }
}

#[derive(Clone, Copy)]
enum Operand {
    Value(Slot),
    Pointer(Address, bool),
}

impl Operand {
    fn value(self) -> Result<Slot, String> {
        match self {
            Self::Value(value) => Ok(value),
            Self::Pointer(..) => Err("expected a shader value".into()),
        }
    }

    fn pointer(self) -> Result<Address, String> {
        match self {
            Self::Pointer(address, _) => Ok(address),
            Self::Value(..) => Err("expected a shader pointer".into()),
        }
    }
}

struct Compiler<'a> {
    module: &'a Module,
    registers: Vec<u32>,
    globals: Vec<Operand>,
    constants: std::collections::HashMap<Handle<Expression>, Slot>,
    words: std::collections::HashMap<u32, Slot>,
}

impl Compiler<'_> {
    fn allocate(&mut self, len: usize) -> Result<Slot, String> {
        let at = self.registers.len();
        if len > MAX_REGISTERS - at {
            return Err("fragment shader needs too much register storage".into());
        }
        self.registers.resize(at + len, 0);
        Ok(Slot { at, len })
    }

    fn word(&mut self, value: u32) -> Result<Slot, String> {
        if let Some(&slot) = self.words.get(&value) {
            return Ok(slot);
        }
        let slot = self.allocate(1)?;
        self.registers[slot.at] = value;
        self.words.insert(value, slot);
        Ok(slot)
    }

    fn zero(&mut self, len: usize) -> Result<Slot, String> {
        if len == 1 {
            self.word(0)
        } else {
            self.allocate(len)
        }
    }

    fn constant(&mut self, handle: Handle<Expression>) -> Result<Slot, String> {
        if let Some(&slot) = self.constants.get(&handle) {
            return Ok(slot);
        }
        let slot = match self.module.global_expressions[handle] {
            Expression::Literal(value) => self.word(literal(value)?)?,
            Expression::Constant(constant) => {
                self.constant(self.module.constants[constant].init)?
            }
            Expression::ZeroValue(ty) => {
                self.zero(size(self.module, &self.module.types[ty].inner)?)?
            }
            Expression::Splat { size, value } => {
                let value = self.constant(value)?;
                let word = self.registers[value.at];
                let dst = self.allocate(size as usize)?;
                self.registers[dst.at..][..dst.len].fill(word);
                dst
            }
            Expression::Compose { ty, ref components } => {
                let dst = self.allocate(size(self.module, &self.module.types[ty].inner)?)?;
                let mut at = dst.at;
                for &component in components {
                    let src = self.constant(component)?;
                    copy(&mut self.registers, Slot { at, len: src.len }, src.at);
                    at += src.len;
                }
                dst
            }
            ref unsupported => {
                return Err(format!("unsupported constant expression {unsupported:?}"));
            }
        };
        self.constants.insert(handle, slot);
        Ok(slot)
    }

    fn function(
        &mut self,
        source: &naga::Function,
        info: &FunctionInfo,
    ) -> Result<Function, String> {
        let args = source
            .arguments
            .iter()
            .map(|arg| self.allocate(size(self.module, &self.module.types[arg.ty].inner)?))
            .collect::<Result<Vec<_>, _>>()?;
        let vars = source
            .local_variables
            .iter()
            .map(|(_, var)| self.allocate(size(self.module, &self.module.types[var.ty].inner)?))
            .collect::<Result<Vec<_>, _>>()?;
        let mut builder = FunctionCompiler {
            compiler: self,
            expressions: &source.expressions,
            info,
            function: Function {
                args,
                locals: Vec::new(),
                code: Vec::new(),
            },
            vars,
            operands: vec![None; source.expressions.len()],
            control: Vec::new(),
        };
        for (handle, var) in source.local_variables.iter() {
            let slot = builder.vars[handle.index()];
            let init = match var.init {
                Some(expr) => {
                    let start = builder.function.code.len();
                    let value = builder.value(expr)?;
                    if builder.function.code.len() > start {
                        // Locals are set before any code runs, which is too early
                        // for a value that code builds, such as a vector.
                        builder.emit(Instruction::Copy {
                            dst: slot,
                            src: value.at,
                        });
                        continue;
                    }
                    value
                }
                None => builder.compiler.zero(slot.len)?,
            };
            builder.function.locals.push((slot, init.at));
        }
        builder.block(&source.body)?;
        Ok(builder.function)
    }
}

#[derive(Default)]
struct Control {
    breaks: Vec<usize>,
    continues: Option<Vec<usize>>,
}

struct FunctionCompiler<'a, 'b> {
    compiler: &'a mut Compiler<'b>,
    expressions: &'a Arena<Expression>,
    info: &'a FunctionInfo,
    function: Function,
    vars: Vec<Slot>,
    operands: Vec<Option<Operand>>,
    control: Vec<Control>,
}

impl FunctionCompiler<'_, '_> {
    fn ty(&self, handle: Handle<Expression>) -> &TypeInner {
        self.info[handle].ty.inner_with(&self.compiler.module.types)
    }

    fn allocate(&mut self, handle: Handle<Expression>) -> Result<Slot, String> {
        let len = size(self.compiler.module, self.ty(handle))?;
        self.compiler.allocate(len)
    }

    fn value(&mut self, handle: Handle<Expression>) -> Result<Slot, String> {
        self.operand(handle)?.value()
    }

    fn operand(&mut self, handle: Handle<Expression>) -> Result<Operand, String> {
        if let Some(operand) = self.operands[handle.index()] {
            return Ok(operand);
        }
        let operand = self.expression(handle)?;
        self.operands[handle.index()] = Some(operand);
        Ok(operand)
    }

    fn emit(&mut self, instruction: Instruction) -> usize {
        let at = self.function.code.len();
        self.function.code.push(instruction);
        at
    }

    fn expression(&mut self, handle: Handle<Expression>) -> Result<Operand, String> {
        use Expression::*;
        let slot = match self.expressions[handle] {
            Literal(value) => self.compiler.word(literal(value)?)?,
            Constant(constant) => self
                .compiler
                .constant(self.compiler.module.constants[constant].init)?,
            ZeroValue(_) => self
                .compiler
                .zero(size(self.compiler.module, self.ty(handle))?)?,
            FunctionArgument(index) => {
                let slot = self.function.args[index as usize];
                if is_pointer(self.ty(handle)) {
                    return Ok(Operand::Pointer(Address::Indirect(slot.at), false));
                }
                slot
            }
            GlobalVariable(global) => return Ok(self.compiler.globals[global.index()]),
            LocalVariable(local) => {
                return Ok(Operand::Pointer(
                    Address::Fixed(self.vars[local.index()].at),
                    false,
                ));
            }
            CallResult(_) => self.allocate(handle)?,
            AccessIndex { base, index } => {
                let (offset, count, stride) =
                    element(self.compiler.module, self.ty(base), Some(index as usize))?;
                let operand = self.operand(base)?;
                match operand {
                    Operand::Value(slot) => Slot {
                        at: slot.at + offset,
                        len: stride,
                    },
                    Operand::Pointer(Address::Fixed(at), readonly) => {
                        return Ok(Operand::Pointer(Address::Fixed(at + offset), readonly));
                    }
                    Operand::Pointer(address, readonly) => {
                        let dst = self.allocate(handle)?;
                        let index_slot = self.compiler.word(index)?;
                        let stride = if index == 0 {
                            stride
                        } else {
                            offset / index as usize
                        };
                        self.emit(Instruction::Index {
                            dst,
                            base: address,
                            index: index_slot.at,
                            count,
                            stride,
                            pointer: true,
                        });
                        return Ok(Operand::Pointer(Address::Indirect(dst.at), readonly));
                    }
                }
            }
            Access { base, index } => {
                let (_, count, stride) = element(self.compiler.module, self.ty(base), None)?;
                let index = self.value(index)?.at;
                let dst = self.allocate(handle)?;
                let operand = self.operand(base)?;
                let (base, pointer) = match operand {
                    Operand::Value(val) => (Address::Fixed(val.at), false),
                    Operand::Pointer(address, _) => (address, true),
                };
                self.emit(Instruction::Index {
                    dst,
                    base,
                    index,
                    count,
                    stride,
                    pointer,
                });
                if let Operand::Pointer(_, readonly) = operand {
                    return Ok(Operand::Pointer(Address::Indirect(dst.at), readonly));
                }
                dst
            }
            Load { pointer } => {
                let ptr = self.operand(pointer)?;
                let len = size(self.compiler.module, self.ty(handle))?;
                match ptr {
                    Operand::Pointer(Address::Fixed(at), true) => Slot { at, len },
                    Operand::Pointer(Address::Fixed(at), false) => {
                        let dst = self.allocate(handle)?;
                        self.emit(Instruction::Copy { dst, src: at });
                        dst
                    }
                    _ => {
                        let dst = self.allocate(handle)?;
                        self.emit(Instruction::Load {
                            dst,
                            src: ptr.pointer()?,
                        });
                        dst
                    }
                }
            }
            Compose { ref components, .. } => {
                let dst = self.allocate(handle)?;
                let mut at = dst.at;
                for &component in components {
                    let src = self.value(component)?;
                    self.emit(Instruction::Copy {
                        dst: Slot { at, len: src.len },
                        src: src.at,
                    });
                    at += src.len;
                }
                dst
            }
            Splat { value, .. } => {
                let src = self.value(value)?.at;
                let dst = self.allocate(handle)?;
                self.emit(Instruction::Splat { dst, src });
                dst
            }
            Swizzle {
                vector, pattern, ..
            } => {
                let src = self.value(vector)?.at;
                let dst = self.allocate(handle)?;
                let order = pattern.map(|part| part as usize);
                self.emit(Instruction::Swizzle { dst, src, order });
                dst
            }
            Unary { op, expr } => {
                let kind = numeric(self.ty(expr))?.kind;
                let src = self.value(expr)?.at;
                let dst = self.allocate(handle)?;
                self.emit(Instruction::Unary { dst, src, op, kind });
                dst
            }
            Binary { op, left, right } => {
                let lhs = numeric(self.ty(left))?;
                let rhs = numeric(self.ty(right))?;
                let left = self.value(left)?;
                let right = self.value(right)?;
                let dst = self.allocate(handle)?;
                self.emit(Instruction::Binary {
                    dst,
                    left,
                    right,
                    op,
                    lhs,
                    rhs,
                });
                dst
            }
            Math {
                fun,
                arg,
                arg1,
                arg2,
                arg3: None,
            } if ops::supports_math(fun) => {
                let ty = numeric(self.ty(arg))?;
                let factor = arg2
                    .map(|handle| numeric(self.ty(handle)))
                    .transpose()?
                    .map_or(ty.kind, |ty| ty.kind);
                let first = self.value(arg)?;
                let second = arg1
                    .map(|arg| self.value(arg))
                    .transpose()?
                    .unwrap_or(first);
                let third = arg2
                    .map(|arg| self.value(arg))
                    .transpose()?
                    .unwrap_or(first);
                let dst = self.allocate(handle)?;
                self.emit(Instruction::Math {
                    dst,
                    op: fun,
                    args: [first, second, third],
                    ty,
                    factor,
                });
                dst
            }
            Relational { fun, argument } => {
                let src = self.value(argument)?;
                let dst = self.allocate(handle)?;
                self.emit(Instruction::Relational { dst, src, op: fun });
                dst
            }
            As {
                expr,
                kind,
                convert,
            } => {
                let src = self.value(expr)?;
                if convert.is_none() {
                    src
                } else {
                    let from = numeric(self.ty(expr))?.kind;
                    let dst = self.allocate(handle)?;
                    self.emit(Instruction::Cast {
                        dst,
                        src: src.at,
                        from,
                        to: kind,
                    });
                    dst
                }
            }
            Select {
                condition,
                accept,
                reject,
            } => {
                let condition = self.value(condition)?;
                let accept = self.value(accept)?.at;
                let reject = self.value(reject)?.at;
                let dst = self.allocate(handle)?;
                self.emit(Instruction::Select {
                    dst,
                    condition,
                    accept,
                    reject,
                });
                dst
            }
            ImageSample {
                image,
                coordinate,
                gather: None,
                array_index: None,
                offset: None,
                level:
                    SampleLevel::Auto | SampleLevel::Zero | SampleLevel::Exact(_) | SampleLevel::Bias(_),
                depth_ref: None,
                ..
            } if is_texture_2d(self.ty(image)) => {
                let image = self.value(image)?.at;
                let uv = self.value(coordinate)?.at;
                let dst = self.allocate(handle)?;
                self.emit(Instruction::Sample {
                    dst: dst.at,
                    image,
                    uv,
                });
                dst
            }
            ImageQuery {
                image,
                query: naga::ImageQuery::Size { .. },
            } if is_texture_2d(self.ty(image)) => {
                let image = self.value(image)?.at;
                let dst = self.allocate(handle)?;
                self.emit(Instruction::TextureSize { dst: dst.at, image });
                dst
            }
            ImageLoad {
                image,
                coordinate,
                array_index: None,
                sample: None,
                ..
            } if is_texture_2d(self.ty(image)) => {
                let image = self.value(image)?.at;
                let point = self.value(coordinate)?.at;
                let dst = self.allocate(handle)?;
                self.emit(Instruction::Texel {
                    dst: dst.at,
                    image,
                    point,
                });
                dst
            }
            ref other => return Err(format!("unsupported fragment expression {other:?}")),
        };
        Ok(Operand::Value(slot))
    }

    fn patch_jump(&mut self, at: usize, target: usize) {
        match &mut self.function.code[at] {
            Instruction::Jump(to) | Instruction::JumpIf { target: to, .. } => *to = target,
            _ => unreachable!(),
        }
    }

    fn block(&mut self, block: &Block) -> Result<(), String> {
        for statement in block {
            match statement {
                Statement::Emit(range) => {
                    for expr in range.clone() {
                        self.operand(expr)?;
                    }
                }
                Statement::Block(block) => self.block(block)?,
                Statement::Store { pointer, value } => {
                    let dst = self.operand(*pointer)?.pointer()?;
                    let src = self.value(*value)?;
                    match dst {
                        Address::Fixed(at) => {
                            self.emit(Instruction::Copy {
                                dst: Slot { at, len: src.len },
                                src: src.at,
                            });
                        }
                        _ => {
                            self.emit(Instruction::Store { dst, src });
                        }
                    }
                }
                Statement::If {
                    condition,
                    accept,
                    reject,
                } => {
                    let condition = self.value(*condition)?.at;
                    let branch = self.emit(Instruction::JumpIf {
                        condition,
                        when: false,
                        target: 0,
                    });
                    self.block(accept)?;
                    if reject.is_empty() {
                        self.patch_jump(branch, self.function.code.len());
                    } else {
                        let join = self.emit(Instruction::Jump(0));
                        self.patch_jump(branch, self.function.code.len());
                        self.block(reject)?;
                        self.patch_jump(join, self.function.code.len());
                    }
                }
                Statement::Loop {
                    body,
                    continuing,
                    break_if,
                } => {
                    self.control.push(Control {
                        breaks: Vec::new(),
                        continues: Some(Vec::new()),
                    });
                    let loop_start = self.emit(Instruction::Loop);
                    self.block(body)?;
                    let continuing_start = self.function.code.len();
                    for jump in self.innermost().continues.take().unwrap_or_default() {
                        self.patch_jump(jump, continuing_start);
                    }
                    self.block(continuing)?;
                    if let Some(condition) = break_if {
                        let condition = self.value(*condition)?.at;
                        self.emit(Instruction::JumpIf {
                            condition,
                            when: false,
                            target: loop_start,
                        });
                    } else {
                        self.emit(Instruction::Jump(loop_start));
                    }
                    self.end_control();
                }
                Statement::Switch { selector, cases } => {
                    let selector = self.value(*selector)?.at;
                    let branch = self.emit(Instruction::Jump(0));
                    self.control.push(Control::default());
                    let mut choices = Vec::new();
                    let mut default = 0;
                    for case in cases {
                        let target = self.function.code.len();
                        match case.value {
                            SwitchValue::I32(value) => choices.push((value as u32, target)),
                            SwitchValue::U32(value) => choices.push((value, target)),
                            SwitchValue::Default => default = target,
                        }
                        self.block(&case.body)?;
                        if !case.fall_through {
                            let jump = self.emit(Instruction::Jump(0));
                            self.innermost().breaks.push(jump);
                        }
                    }
                    self.function.code[branch] = Instruction::Switch {
                        selector,
                        cases: choices.into_boxed_slice(),
                        default,
                    };
                    self.end_control();
                }
                Statement::Break => {
                    let jump = self.emit(Instruction::Jump(0));
                    self.control
                        .last_mut()
                        .ok_or("unexpected break")?
                        .breaks
                        .push(jump);
                }
                Statement::Continue => {
                    let jump = self.emit(Instruction::Jump(0));
                    self.control
                        .iter_mut()
                        .rev()
                        .find_map(|control| control.continues.as_mut())
                        .ok_or("unexpected continue")?
                        .push(jump);
                }
                Statement::Return { value } => {
                    let value = value.map(|value| self.value(value)).transpose()?;
                    self.emit(Instruction::Return(value));
                }
                Statement::Kill => {
                    self.emit(Instruction::Discard);
                }
                Statement::Call {
                    function,
                    arguments,
                    result,
                } => {
                    let args = arguments
                        .iter()
                        .map(|&arg| match self.operand(arg)? {
                            Operand::Value(slot) => Ok(slot),
                            Operand::Pointer(Address::Fixed(at), _) => {
                                self.compiler.word(at as u32)
                            }
                            Operand::Pointer(Address::Indirect(at), _) => Ok(Slot { at, len: 1 }),
                        })
                        .collect::<Result<Box<[_]>, String>>()?;
                    let result = result.map(|result| self.value(result)).transpose()?;
                    self.emit(Instruction::Call {
                        function: function.index(),
                        args,
                        result,
                    });
                }
                other => return Err(format!("unsupported fragment statement {other:?}")),
            }
        }
        Ok(())
    }

    /// The loop or switch being compiled.
    fn innermost(&mut self) -> &mut Control {
        self.control.last_mut().expect("only used inside one")
    }

    fn end_control(&mut self) {
        let end = self.function.code.len();
        for jump in self.control.pop().expect("begun and ended in pairs").breaks {
            self.patch_jump(jump, end);
        }
    }
}

fn literal(value: Literal) -> Result<u32, String> {
    match value {
        Literal::F32(value) => Ok(value.to_bits()),
        Literal::I32(value) => Ok(value as u32),
        Literal::U32(value) => Ok(value),
        Literal::Bool(value) => Ok(u32::from(value)),
        _ => Err("only 32-bit shader numbers are supported in software".into()),
    }
}

fn size(module: &Module, ty: &TypeInner) -> Result<usize, String> {
    match *ty {
        TypeInner::Array {
            size: ArraySize::Constant(count),
            base,
            ..
        } => size(module, &module.types[base].inner)?
            .checked_mul(count.get() as usize)
            .ok_or_else(|| "shader array is too large".to_owned()),
        TypeInner::Struct { ref members, .. } => {
            members.iter().try_fold(0usize, |total, member| {
                total
                    .checked_add(size(module, &module.types[member.ty].inner)?)
                    .ok_or_else(|| "shader struct is too large".to_owned())
            })
        }
        TypeInner::Pointer { .. }
        | TypeInner::ValuePointer { .. }
        | TypeInner::Image { .. }
        | TypeInner::Sampler { .. } => Ok(1),
        _ => numeric(ty).map(|numeric| numeric.rows * numeric.columns),
    }
}

fn is_pointer(ty: &TypeInner) -> bool {
    matches!(
        ty,
        TypeInner::Pointer { .. } | TypeInner::ValuePointer { .. }
    )
}

fn is_texture_2d(ty: &TypeInner) -> bool {
    matches!(
        ty,
        TypeInner::Image {
            dim: ImageDimension::D2,
            arrayed: false,
            class: ImageClass::Sampled {
                kind: ScalarKind::Float,
                multi: false
            },
        }
    )
}

fn numeric(ty: &TypeInner) -> Result<Numeric, String> {
    let (scalar, columns, rows) = match *ty {
        TypeInner::Scalar(scalar) => (scalar, 1, 1),
        TypeInner::Vector { scalar, size } => (scalar, 1, size as usize),
        TypeInner::Matrix {
            scalar,
            columns,
            rows,
        } => (scalar, columns as usize, rows as usize),
        _ => return Err(format!("unsupported shader numerical type {ty:?}")),
    };
    if scalar.width != 4 && scalar.kind != ScalarKind::Bool {
        return Err("only 32-bit shader numbers are supported in software".into());
    }
    Ok(Numeric {
        kind: scalar.kind,
        columns,
        rows,
    })
}

// For vectors, matrices and arrays, the offset is index * stride. A struct
// member can have a different size than its siblings and needs a fixed offset.
fn element(
    module: &Module,
    ty: &TypeInner,
    index: Option<usize>,
) -> Result<(usize, usize, usize), String> {
    let (count, stride) = match *ty {
        TypeInner::Pointer { base, .. } => {
            return element(module, &module.types[base].inner, index);
        }
        TypeInner::ValuePointer {
            size: Some(size), ..
        }
        | TypeInner::Vector { size, .. } => (size as usize, 1),
        TypeInner::Matrix { columns, rows, .. } => (columns as usize, rows as usize),
        TypeInner::Array {
            base,
            size: ArraySize::Constant(count),
            ..
        } => (
            count.get() as usize,
            size(module, &module.types[base].inner)?,
        ),
        TypeInner::Struct { ref members, .. } => {
            let index = index.ok_or("shader structs require a fixed member index")?;
            let offset = members[..index].iter().try_fold(0, |n, member| {
                size(module, &module.types[member.ty].inner).map(|len| n + len)
            })?;
            let len = size(module, &module.types[members[index].ty].inner)?;
            return Ok((offset, members.len(), len));
        }
        _ => return Err(format!("unsupported shader indexed type {ty:?}")),
    };
    Ok((index.unwrap_or(0) * stride, count, stride))
}

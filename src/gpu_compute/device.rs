use super::program::{MAX_UNIFORMS, Scalar, Source};
use crate::assets::ImageHandle;
use mlua::{AnyUserData, IntoLua, Lua, Table, UserData, UserDataMethods, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use vulkano::buffer::{Buffer, BufferCreateInfo, BufferUsage, Subbuffer};
use vulkano::command_buffer::allocator::StandardCommandBufferAllocator;
use vulkano::command_buffer::{
    AutoCommandBufferBuilder, CommandBufferUsage, CopyBufferInfo, PrimaryAutoCommandBuffer,
};
use vulkano::descriptor_set::allocator::StandardDescriptorSetAllocator;
use vulkano::descriptor_set::{PersistentDescriptorSet, WriteDescriptorSet};
use vulkano::device::physical::{PhysicalDevice, PhysicalDeviceType};
use vulkano::device::{Device, DeviceCreateInfo, Queue, QueueCreateInfo, QueueFlags};
use vulkano::memory::allocator::{AllocationCreateInfo, MemoryTypeFilter, StandardMemoryAllocator};
use vulkano::pipeline::compute::ComputePipelineCreateInfo;
use vulkano::pipeline::layout::PipelineDescriptorSetLayoutCreateInfo;
use vulkano::pipeline::{
    ComputePipeline, Pipeline, PipelineBindPoint, PipelineLayout, PipelineShaderStageCreateInfo,
};
use vulkano::shader::{ShaderModule, ShaderModuleCreateInfo};
use vulkano::sync::GpuFuture;
use vulkano::sync::future::FenceSignalFuture;

type Recording = AutoCommandBufferBuilder<PrimaryAutoCommandBuffer>;
type Submission = FenceSignalFuture<Box<dyn GpuFuture>>;

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// The device, and work on its way to it.
struct Gpu {
    device: Arc<Device>,
    queue: Arc<Queue>,
    memory: Arc<StandardMemoryAllocator>,
    commands: StandardCommandBufferAllocator,
    descriptors: StandardDescriptorSetAllocator,
    /// Commands not submitted yet, and the number they will have.
    recording: Option<Recording>,
    next: u64,
    /// Submitted commands. There is only ever one submission at a time: waiting for
    /// its fence is also what makes its results visible to the next.
    running: Option<(u64, Submission)>,
    finished: u64,
}

/// The graphics card for GPU scripts, and which of its queues they use. Every game in
/// the process shares it, and with it one Vulkan instance: the Vulkan loader can crash
/// when instances come and go on several threads at once.
fn graphics_card() -> Result<(Arc<PhysicalDevice>, u32), String> {
    static CARD: Mutex<Option<(Arc<PhysicalDevice>, u32)>> = Mutex::new(None);
    let mut card = CARD.lock().map_err(text)?;
    if let Some(card) = &*card {
        return Ok(card.clone());
    }
    let instance = vulkano::instance::Instance::new(
        crate::gpu_renderer::vulkan_library()?,
        vulkano::instance::InstanceCreateInfo {
            flags: crate::gpu_renderer::VULKAN_INSTANCE_FLAGS,
            max_api_version: Some(vulkano::Version::V1_1),
            ..Default::default()
        },
    )
    .map_err(text)?;
    let found = instance
        .enumerate_physical_devices()
        .map_err(text)?
        .filter_map(|physical| {
            let family = physical
                .queue_family_properties()
                .iter()
                .position(|family| family.queue_flags.intersects(QueueFlags::COMPUTE))?;
            Some((physical, family as u32))
        })
        .min_by_key(|(physical, _)| match physical.properties().device_type {
            PhysicalDeviceType::DiscreteGpu => 0,
            PhysicalDeviceType::IntegratedGpu => 1,
            PhysicalDeviceType::VirtualGpu => 2,
            PhysicalDeviceType::Cpu => 3,
            _ => 4,
        })
        .ok_or("no graphics card with Vulkan was found")?;
    *card = Some(found.clone());
    Ok(found)
}

impl Gpu {
    fn new() -> Result<Self, String> {
        let (physical, queue_family_index) = graphics_card()?;
        let (device, mut queues) = Device::new(
            physical,
            DeviceCreateInfo {
                queue_create_infos: vec![QueueCreateInfo {
                    queue_family_index,
                    ..Default::default()
                }],
                ..Default::default()
            },
        )
        .map_err(text)?;
        let queue = queues.next().ok_or("the graphics card gave no queue")?;
        Ok(Self {
            memory: Arc::new(StandardMemoryAllocator::new_default(device.clone())),
            commands: StandardCommandBufferAllocator::new(device.clone(), Default::default()),
            descriptors: StandardDescriptorSetAllocator::new(device.clone(), Default::default()),
            device,
            queue,
            recording: None,
            next: 1,
            running: None,
            finished: 0,
        })
    }

    fn allocate(
        &self,
        words: usize,
        usage: BufferUsage,
        memory_type_filter: MemoryTypeFilter,
    ) -> Result<Subbuffer<[u32]>, String> {
        Buffer::new_slice(
            self.memory.clone(),
            BufferCreateInfo {
                usage,
                ..Default::default()
            },
            AllocationCreateInfo {
                memory_type_filter,
                ..Default::default()
            },
            words as u64,
        )
        .map_err(|error| {
            format!(
                "no room for {} bytes on the graphics card: {error}",
                words * 4
            )
        })
    }

    /// Adds commands, and returns the number of the submission they are part of.
    fn record(
        &mut self,
        commands: impl FnOnce(&mut Recording) -> Result<(), String>,
    ) -> Result<u64, String> {
        let mut recording = match self.recording.take() {
            Some(recording) => recording,
            None => AutoCommandBufferBuilder::primary(
                &self.commands,
                self.queue.queue_family_index(),
                CommandBufferUsage::OneTimeSubmit,
            )
            .map_err(text)?,
        };
        let result = commands(&mut recording);
        self.recording = Some(recording);
        result.map(|()| self.next)
    }

    /// Submits what is recorded if the device is free to take it.
    fn advance(&mut self, wait: bool) -> Result<(), String> {
        if let Some((number, submission)) = &self.running {
            if wait {
                submission.wait(None).map_err(text)?;
            } else if !submission.is_signaled().map_err(text)? {
                return Ok(());
            }
            self.finished = *number;
            self.running = None;
        }
        let Some(recording) = self.recording.take() else {
            return Ok(());
        };
        let number = self.next;
        self.next += 1;
        let submission = vulkano::sync::now(self.device.clone())
            .then_execute(self.queue.clone(), recording.build().map_err(text)?)
            .map_err(text)?
            .boxed()
            .then_signal_fence_and_flush()
            .map_err(text)?;
        self.running = Some((number, submission));
        Ok(())
    }

    fn wait_for(&mut self, number: u64) -> Result<(), String> {
        while self.finished < number {
            self.advance(true)?;
        }
        Ok(())
    }
}

type SharedGpu = Rc<RefCell<Gpu>>;

/// The device is only started when a game first asks for it.
type LazyGpu = Rc<RefCell<Option<Result<SharedGpu, String>>>>;

fn start(gpu: &LazyGpu) -> Result<SharedGpu, String> {
    gpu.borrow_mut()
        .get_or_insert_with(|| Gpu::new().map(|gpu| Rc::new(RefCell::new(gpu))))
        .clone()
}

struct GpuBuffer {
    gpu: SharedGpu,
    kind: Scalar,
    words: usize,
    /// `None` after `unload`.
    data: RefCell<Option<Subbuffer<[u32]>>>,
    /// The last submission that uses it.
    used: RefCell<u64>,
}

impl GpuBuffer {
    fn data(&self) -> Result<Subbuffer<[u32]>, String> {
        self.data
            .borrow()
            .clone()
            .ok_or_else(|| "the gpu buffer was unloaded".to_owned())
    }

    /// Checks a 1-based range, and returns it 0-based.
    fn range(&self, first: Option<i64>, count: Option<i64>) -> Result<(usize, usize), String> {
        let first = first.unwrap_or(1);
        let count = count.unwrap_or(self.words as i64 - first + 1);
        let inside = first >= 1
            && count >= 0
            && (first - 1)
                .checked_add(count)
                .is_some_and(|end| end <= self.words as i64);
        if !inside {
            return Err(format!(
                "{count} values from {first} on don't fit in a gpu buffer of {}",
                self.words
            ));
        }
        Ok((first as usize - 1, count as usize))
    }

    fn write(&self, at: usize, words: Vec<u32>) -> Result<(), String> {
        if words.is_empty() {
            return Ok(());
        }
        let data = self.data()?;
        let target = data.slice(at as u64..(at + words.len()) as u64);
        let mut gpu = self.gpu.borrow_mut();
        let upload = gpu.allocate(
            words.len(),
            BufferUsage::TRANSFER_SRC,
            MemoryTypeFilter::PREFER_HOST | MemoryTypeFilter::HOST_SEQUENTIAL_WRITE,
        )?;
        upload.write().map_err(text)?.copy_from_slice(&words);
        let number = gpu.record(|recording| {
            recording
                .copy_buffer(CopyBufferInfo::buffers(upload, target))
                .map(|_| ())
                .map_err(text)
        })?;
        *self.used.borrow_mut() = number;
        gpu.advance(false)
    }

    fn read(&self, at: usize, count: usize) -> Result<Vec<u32>, String> {
        if count == 0 {
            return Ok(Vec::new());
        }
        let source = self.data()?.slice(at as u64..(at + count) as u64);
        let mut gpu = self.gpu.borrow_mut();
        let download = gpu.allocate(
            count,
            BufferUsage::TRANSFER_DST,
            MemoryTypeFilter::PREFER_HOST | MemoryTypeFilter::HOST_RANDOM_ACCESS,
        )?;
        let number = gpu.record(|recording| {
            recording
                .copy_buffer(CopyBufferInfo::buffers(source, download.clone()))
                .map(|_| ())
                .map_err(text)
        })?;
        gpu.wait_for(number)?;
        let words = download.read().map_err(text)?.to_vec();
        Ok(words)
    }

    fn encode(&self, value: &Value, position: usize) -> mlua::Result<u32> {
        encode(self.kind, value).ok_or_else(|| {
            mlua::Error::external(format!(
                "value {position} of a gpu buffer is {}; it needs {}",
                describe(value),
                wanted(self.kind)
            ))
        })
    }

    fn encode_all(&self, values: &Table) -> mlua::Result<Vec<u32>> {
        values
            .sequence_values::<Value>()
            .enumerate()
            .map(|(index, value)| self.encode(&value?, index + 1))
            .collect()
    }
}

fn describe(value: &Value) -> String {
    match value {
        Value::Integer(number) => number.to_string(),
        Value::Number(number) => number.to_string(),
        other => format!("a {}", other.type_name()),
    }
}

fn wanted(scalar: Scalar) -> &'static str {
    match scalar {
        Scalar::Float => "a number",
        Scalar::Int => "a whole number from -2147483648 to 2147483647",
        Scalar::Uint => "a whole number from 0 to 4294967295",
        Scalar::Bool => "true or false",
    }
}

fn encode(scalar: Scalar, value: &Value) -> Option<u32> {
    if let (Scalar::Bool, Value::Boolean(value)) = (scalar, value) {
        return Some(u32::from(*value));
    }
    let number = match value {
        Value::Integer(number) => *number as f64,
        Value::Number(number) => *number,
        _ => return None,
    };
    let whole = |low: f64, high: f64| {
        (number.fract() == 0.0 && (low..=high).contains(&number)).then_some(number)
    };
    match scalar {
        Scalar::Float => Some((number as f32).to_bits()),
        Scalar::Int => whole(f64::from(i32::MIN), f64::from(i32::MAX)).map(|n| n as i32 as u32),
        Scalar::Uint => whole(0.0, f64::from(u32::MAX)).map(|n| n as u32),
        Scalar::Bool => None,
    }
}

fn decode(scalar: Scalar, word: u32) -> f64 {
    match scalar {
        Scalar::Float => f64::from(f32::from_bits(word)),
        Scalar::Int => f64::from(word as i32),
        Scalar::Uint | Scalar::Bool => f64::from(word),
    }
}

impl UserData for GpuBuffer {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("count", |_, this, ()| Ok(this.words));
        methods.add_method("write", |_, this, (values, first): (Table, Option<i64>)| {
            let words = this.encode_all(&values)?;
            let (at, _) = this
                .range(first, Some(words.len() as i64))
                .map_err(mlua::Error::external)?;
            this.write(at, words).map_err(mlua::Error::external)
        });
        methods.add_method(
            "read",
            |lua, this, (first, count): (Option<i64>, Option<i64>)| {
                let (at, count) = this.range(first, count).map_err(mlua::Error::external)?;
                let words = this.read(at, count).map_err(mlua::Error::external)?;
                let values = lua.create_table_with_capacity(words.len(), 0)?;
                for (index, word) in words.into_iter().enumerate() {
                    values.raw_seti(index + 1, decode(this.kind, word))?;
                }
                Ok(values)
            },
        );
        // Whether `read` would return without waiting for the graphics card.
        methods.add_method("isReady", |_, this, ()| {
            let mut gpu = this.gpu.borrow_mut();
            gpu.advance(false).map_err(mlua::Error::external)?;
            Ok(gpu.finished >= *this.used.borrow())
        });
        methods.add_method("copyToImage", |_, this, image: AnyUserData| {
            let image = image.borrow::<ImageHandle>()?;
            let (width, height) = image.dimensions()?;
            let pixels = width as usize * height as usize;
            if this.kind != Scalar::Uint || this.words < pixels {
                return Err(mlua::Error::external(format!(
                    "an image of {width} by {height} needs a gpu buffer of kind \"uint\" with {pixels} values"
                )));
            }
            let words = this.read(0, pixels).map_err(mlua::Error::external)?;
            let bytes: Vec<u8> = words.into_iter().flat_map(u32::to_le_bytes).collect();
            image.set_rgba(&bytes)
        });
        methods.add_method("unload", |_, this, ()| {
            this.data.borrow_mut().take();
            Ok(())
        });
    }
}

struct GpuProgram {
    gpu: SharedGpu,
    label: String,
    source: Source,
    /// By how many directions the work is counted in.
    pipelines: RefCell<HashMap<usize, (Arc<ComputePipeline>, [u32; 3])>>,
}

impl GpuProgram {
    fn new(gpu: SharedGpu, label: String, text: &str) -> Result<Self, String> {
        let source = Source::parse(text).map_err(|error| format!("{label}: {error}"))?;
        let program = Self {
            gpu,
            label,
            source,
            pipelines: RefCell::default(),
        };
        // Mistakes show when the program is loaded, not on its first run.
        program.pipeline(1)?;
        Ok(program)
    }

    fn pipeline(&self, dimensions: usize) -> Result<(Arc<ComputePipeline>, [u32; 3]), String> {
        if let Some(pipeline) = self.pipelines.borrow().get(&dimensions) {
            return Ok(pipeline.clone());
        }
        let compiled = self
            .source
            .compile(dimensions)
            .map_err(|error| format!("{}: {error}", self.label))?;
        let device = self.gpu.borrow().device.clone();
        // SAFETY: the words come from Naga, which validated the program.
        let module = unsafe {
            ShaderModule::new(device.clone(), ShaderModuleCreateInfo::new(&compiled.words))
        }
        .map_err(text)?;
        let entry = module
            .entry_point("main")
            .ok_or("the program has no main function")?;
        let stage = PipelineShaderStageCreateInfo::new(entry);
        let layout = PipelineLayout::new(
            device.clone(),
            PipelineDescriptorSetLayoutCreateInfo::from_stages([&stage])
                .into_pipeline_layout_create_info(device.clone())
                .map_err(text)?,
        )
        .map_err(text)?;
        let pipeline = ComputePipeline::new(
            device,
            None,
            ComputePipelineCreateInfo::stage_layout(stage, layout),
        )
        .map_err(|error| format!("{}: {error}", self.label))?;
        let built = (pipeline, compiled.group_size);
        self.pipelines
            .borrow_mut()
            .insert(dimensions, built.clone());
        Ok(built)
    }

    fn run(&self, inputs: &Table, (x, y, z): (u32, Option<u32>, Option<u32>)) -> mlua::Result<()> {
        let fail = |error: String| mlua::Error::external(format!("{}: {error}", self.label));
        let dimensions = if z.is_some() {
            3
        } else {
            1 + usize::from(y.is_some())
        };
        let count = [x, y.unwrap_or(1), z.unwrap_or(1)];
        let mut buffers = Vec::with_capacity(self.source.buffers.len());
        for name in &self.source.buffers {
            let buffer = match inputs.get::<Value>(name.as_str())? {
                Value::UserData(buffer) if buffer.is::<Self>() => None,
                Value::UserData(buffer) => buffer.borrow::<GpuBuffer>().ok(),
                _ => None,
            }
            .ok_or_else(|| fail(format!("'{name}' needs a buffer from gpu.newBuffer()")))?;
            if !Rc::ptr_eq(&buffer.gpu, &self.gpu) {
                return Err(fail(format!("'{name}' belongs to another game")));
            }
            buffers.push((buffer.data().map_err(fail)?, buffer));
        }
        let mut words = vec![0u32; 4 * (1 + MAX_UNIFORMS)];
        words[..3].copy_from_slice(&count);
        for (index, uniform) in self.source.uniforms.iter().enumerate() {
            let name = &uniform.name;
            let slot = &mut words[4 * (index + 1)..][..uniform.len];
            let value: Value = inputs.get(name.as_str())?;
            let wrong = || {
                let vector = if uniform.len > 1 {
                    format!("a list of {}: ", uniform.len)
                } else {
                    String::new()
                };
                fail(format!("'{name}' needs {vector}{}", wanted(uniform.scalar)))
            };
            if uniform.len == 1 {
                slot[0] = encode(uniform.scalar, &value).ok_or_else(wrong)?;
            } else {
                let Value::Table(values) = value else {
                    return Err(wrong());
                };
                for (index, word) in slot.iter_mut().enumerate() {
                    *word = encode(uniform.scalar, &values.get(index + 1)?).ok_or_else(wrong)?;
                }
            }
        }
        for pair in inputs.pairs::<Value, Value>() {
            let (name, value) = pair?;
            // An object from C# brings its methods along.
            if value.is_function() {
                continue;
            }
            let name = name.to_string()?;
            if !self.source.buffers.contains(&name)
                && !self
                    .source
                    .uniforms
                    .iter()
                    .any(|uniform| uniform.name == name)
            {
                return Err(fail(format!(
                    "the program has no buffer or uniform '{name}'"
                )));
            }
        }
        if count.contains(&0) {
            return Ok(());
        }
        let (pipeline, group) = self.pipeline(dimensions).map_err(mlua::Error::external)?;
        let mut gpu = self.gpu.borrow_mut();
        let groups = [0, 1, 2].map(|axis| count[axis].div_ceil(group[axis]));
        let most = gpu
            .device
            .physical_device()
            .properties()
            .max_compute_work_group_count;
        if let Some(axis) = (0..3).find(|axis| groups[*axis] > most[*axis]) {
            return Err(fail(format!(
                "{} is too much for one run; this graphics card takes up to {} with groups of {}. Split the work, count it in two directions, or set a larger local_size",
                count[axis],
                u64::from(most[axis]) * u64::from(group[axis]),
                group[axis]
            )));
        }
        let mut submit = || -> Result<u64, String> {
            let settings = gpu.allocate(
                words.len(),
                BufferUsage::UNIFORM_BUFFER,
                MemoryTypeFilter::PREFER_DEVICE | MemoryTypeFilter::HOST_SEQUENTIAL_WRITE,
            )?;
            settings.write().map_err(text)?.copy_from_slice(&words);
            let layout = pipeline
                .layout()
                .set_layouts()
                .first()
                .ok_or("the program uses no buffers")?;
            // What the program declares but never touches is not in the layout.
            let writes = std::iter::once((0, settings))
                .chain((1..).zip(buffers.iter().map(|(data, _)| data.clone())))
                .filter(|(binding, _)| layout.bindings().contains_key(binding))
                .map(|(binding, data)| WriteDescriptorSet::buffer(binding, data));
            let set = PersistentDescriptorSet::new(&gpu.descriptors, layout.clone(), writes, [])
                .map_err(text)?;
            let number = gpu.record(|recording| {
                recording
                    .bind_pipeline_compute(pipeline.clone())
                    .map_err(text)?
                    .bind_descriptor_sets(
                        PipelineBindPoint::Compute,
                        pipeline.layout().clone(),
                        0,
                        set,
                    )
                    .map_err(text)?
                    .dispatch(groups)
                    .map(|_| ())
                    .map_err(text)
            })?;
            gpu.advance(false)?;
            Ok(number)
        };
        let number = submit().map_err(fail)?;
        for (_, buffer) in &buffers {
            *buffer.used.borrow_mut() = number;
        }
        Ok(())
    }
}

impl UserData for GpuProgram {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method(
            "run",
            |_, this, (inputs, x, y, z): (Table, u32, Option<u32>, Option<u32>)| {
                this.run(&inputs, (x, y, z))
            },
        );
    }
}

pub(super) fn add_gpu_module(lua: &Lua, env_root: PathBuf) -> mlua::Result<()> {
    let gpu = LazyGpu::default();
    let module = lua.create_table()?;
    let shared = gpu.clone();
    module.set(
        "isAvailable",
        lua.create_function(move |_, ()| Ok(start(&shared).is_ok()))?,
    )?;
    let shared = gpu.clone();
    module.set(
        "deviceName",
        lua.create_function(move |_, ()| {
            Ok(start(&shared).ok().map(|gpu| {
                gpu.borrow()
                    .device
                    .physical_device()
                    .properties()
                    .device_name
                    .clone()
            }))
        })?,
    )?;
    let load = |gpu: &LazyGpu, label: String, source: &str| {
        start(gpu)
            .and_then(|gpu| GpuProgram::new(gpu, label, source))
            .map_err(mlua::Error::external)
    };
    let shared = gpu.clone();
    module.set(
        "load",
        lua.create_function(move |_, path: String| {
            let source = std::fs::read_to_string(crate::shader::resolve_path(&env_root, &path))
                .map_err(|error| mlua::Error::external(format!("{path}: {error}")))?;
            load(&shared, path, &source)
        })?,
    )?;
    let shared = gpu.clone();
    module.set(
        "fromSource",
        lua.create_function(move |_, source: String| load(&shared, "gpu program".into(), &source))?,
    )?;
    module.set(
        "newBuffer",
        lua.create_function(move |lua, (values, kind): (Value, Option<String>)| {
            let kind = match kind.as_deref() {
                None | Some("float") => Scalar::Float,
                Some("int") => Scalar::Int,
                Some("uint") => Scalar::Uint,
                Some(other) => {
                    return Err(mlua::Error::external(format!(
                        "\"{other}\" is not a kind of gpu buffer; use \"float\", \"int\" or \"uint\""
                    )));
                }
            };
            let words = match &values {
                Value::Table(values) => values.raw_len(),
                Value::Integer(count) if *count > 0 => *count as usize,
                Value::Number(count) if *count > 0.0 && count.fract() == 0.0 => *count as usize,
                _ => 0,
            };
            let shared = start(&gpu).map_err(mlua::Error::external)?;
            let data = {
                let gpu = shared.borrow();
                let most = gpu.device.physical_device().properties().max_storage_buffer_range;
                if words == 0 || words > most as usize / 4 {
                    return Err(mlua::Error::external(format!(
                        "gpu.newBuffer needs a list of numbers or how many it should hold, from 1 to {}",
                        most / 4
                    )));
                }
                gpu.allocate(
                    words,
                    BufferUsage::STORAGE_BUFFER
                        | BufferUsage::TRANSFER_SRC
                        | BufferUsage::TRANSFER_DST,
                    MemoryTypeFilter::PREFER_DEVICE,
                )
                .map_err(mlua::Error::external)?
            };
            let buffer = GpuBuffer {
                gpu: shared,
                kind,
                words,
                data: RefCell::new(Some(data.clone())),
                used: RefCell::new(0),
            };
            if let Value::Table(values) = &values {
                buffer.write(0, buffer.encode_all(values)?).map_err(mlua::Error::external)?;
            } else {
                let mut gpu = buffer.gpu.borrow_mut();
                let number = gpu
                    .record(|recording| recording.fill_buffer(data, 0).map(|_| ()).map_err(text))
                    .map_err(mlua::Error::external)?;
                *buffer.used.borrow_mut() = number;
            }
            buffer.into_lua(lua)
        })?,
    )?;
    lua.globals().set("gpu", module)
}

//! `Gpu`: the GPU's side of one render.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;

use revontulet_api::Frame;
use revontulet_api::FrameShape;
use revontulet_api::GpuPass;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::Result;
use revontulet_api::internals;
use revontulet_api::internals::GpuSamples;
use revontulet_api::internals::MemoryUse;
use revontulet_api::internals::PicturePlace;
use revontulet_vulkan::ComputeQueue;
use revontulet_vulkan::ComputeShader;
use revontulet_vulkan::GpuCommand;
use revontulet_vulkan::MAX_BINDINGS;
use revontulet_vulkan::PlanarMemory;
use revontulet_vulkan::ShaderRun;

use crate::gpu::failure::failed;
use crate::gpu::failure::wrong;
use crate::gpu::picture;
use crate::gpu::picture::SampleKind;
use crate::gpu::pictures::Pictures;
use crate::gpu::scratch::Scratch;
use crate::gpu::shader_text;
use crate::gpu::transfer;

/// Compiled shaders kept for one render. Only a filter that writes a new text
/// for every frame gets here.
const MAX_SHADERS: usize = 1000;

/// How many samples passes may write in one submission. Drivers reset a GPU
/// that works on one submission for seconds, and other programs wait for its
/// end. This is some milliseconds of work for a fast GPU.
const SUBMITTED_SAMPLES: usize = 32_000_000;

const ANOTHER_FAILED: &str = "the work of another thread panicked";

/// The GPU's side of one render.
pub(crate) struct Gpu {
    queue: Arc<ComputeQueue>,
    shaders: Mutex<HashMap<ShaderKey, Arc<ComputeShader>>>,
    /// Memory for the pictures between passes. One frame's worth is enough: the
    /// GPU works on one after the other. Whoever submits work that uses it
    /// holds the lock.
    scratch: Mutex<Scratch>,
    /// Counts the frames on the GPU, which may outlive the render, and
    /// `scratch`.
    memory: Arc<MemoryUse>,
}

/// What a compiled shader depends on.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct ShaderKey {
    shader: GpuShader,
    target: SampleKind,
    sources: Vec<SampleKind>,
}

/// A run and how many samples it makes.
struct SizedRun {
    run: ShaderRun,
    size: usize,
}

impl std::fmt::Debug for Gpu {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Gpu")
            .field("name", &self.queue.device().name())
            .finish_non_exhaustive()
    }
}

impl Gpu {
    pub(crate) fn open() -> Result<Self> {
        Ok(Self {
            queue: ComputeQueue::shared().map_err(|error| failed(&error))?,
            shaders: Mutex::new(HashMap::new()),
            scratch: Mutex::default(),
            memory: Arc::default(),
        })
    }

    /// Counts the bytes of frames and scratch memory on the GPU.
    pub(crate) fn memory(&self) -> &Arc<MemoryUse> {
        &self.memory
    }

    /// Starts making a frame of `shape`. It can be used at once: whatever reads
    /// it runs later.
    pub(crate) fn run(&self, shape: FrameShape, work: GpuWork) -> Result<Frame> {
        let work = internals::work_parts(work);
        if let Some(frame) = work.same {
            return if work.passes.is_empty() {
                Ok(frame.with_properties(work.properties))
            } else {
                Err(wrong("work that passes a frame on has passes"))
            };
        }
        for place in work.passes.iter().flat_map(internals::sources) {
            if let PicturePlace::Input { frame, .. } = place
                && internals::gpu_samples(frame).is_none()
            {
                self.upload(frame)?;
            }
        }
        let samples = self.new_samples(shape)?;
        let memory = transfer::planes(&samples)?;
        let mut scratch = self.scratch.lock().map_err(|_| wrong(ANOTHER_FAILED))?;
        let mut pictures = Pictures::try_new(
            &self.queue,
            shape,
            memory,
            &work.scratch,
            &work.passes,
            &mut scratch,
        )?;
        let runs = self.shader_runs(&work.passes, &mut pictures);
        let used = pictures.into_memory();
        let submitted = runs.and_then(|runs| self.submit(runs));
        // The next frame overwrites it, which the GPU does after this one.
        scratch.give_back(used, &self.memory);
        submitted?;
        Ok(internals::new_gpu_frame(shape, work.properties, samples))
    }

    fn shader_runs(
        &self,
        passes: &[GpuPass],
        pictures: &mut Pictures<'_>,
    ) -> Result<Vec<SizedRun>> {
        let mut runs = Vec::with_capacity(passes.len());
        for (number, pass) in passes.iter().enumerate() {
            runs.push(self.shader_run(pass, pictures)?);
            pictures.finish_pass(number);
        }
        match pictures.missing_plane() {
            Some(plane) => Err(wrong(format!("no pass writes plane {plane} of the output"))),
            None => Ok(runs),
        }
    }

    /// Submits runs in several parts if there are many.
    fn submit(&self, runs: Vec<SizedRun>) -> Result<()> {
        let mut commands = Vec::new();
        let mut samples = 0;
        for SizedRun { run, size } in runs {
            if samples > 0 && samples + size > SUBMITTED_SAMPLES {
                self.submit_part(std::mem::take(&mut commands))?;
                samples = 0;
            }
            samples += size;
            commands.push(GpuCommand::Run(run));
        }
        self.submit_part(commands)
    }

    fn submit_part(&self, commands: Vec<GpuCommand>) -> Result<()> {
        self.queue.submit(commands).map_err(|error| failed(&error))
    }

    /// Memory for a frame, with leftovers in it.
    fn new_samples(&self, shape: FrameShape) -> Result<GpuSamples> {
        let sizes = picture::plane_bytes(shape);
        let planes = PlanarMemory::allocate(&self.queue, &sizes).map_err(|error| failed(&error))?;
        let size = planes.size();
        Ok(GpuSamples::new(Arc::new(planes), size, &self.memory))
    }

    /// Adds a copy on the GPU to `frame`.
    fn upload(&self, frame: &Frame) -> Result<()> {
        let samples = self.new_samples(frame.shape())?;
        let command = transfer::upload(frame, transfer::planes(&samples)?)?;
        // Submitted first: once the frame has the samples, any thread may
        // submit work that reads them.
        self.submit_part(vec![command])?;
        internals::add_gpu_samples(frame, samples);
        Ok(())
    }

    fn shader_run(&self, pass: &GpuPass, pictures: &mut Pictures<'_>) -> Result<SizedRun> {
        let shader = internals::shader(pass);
        let declared = internals::declared(shader);
        let mut sources = Vec::new();
        for place in internals::sources(pass) {
            sources.push(pictures.source(place)?);
        }
        // The target and the numbers take two.
        if sources.len() + 2 > MAX_BINDINGS {
            let most = MAX_BINDINGS - 2;
            return Err(wrong(format!("a shader can have {most} sources at most")));
        }
        let target = pictures.target(internals::target(pass))?;
        let (numbers, tables) = (internals::numbers(pass), internals::tables(pass));
        for (what, given, wanted) in [
            ("sources", sources.len(), declared.sources.len()),
            ("numbers", numbers.len(), declared.numbers.len()),
            ("tables", tables.len(), declared.tables.len()),
        ] {
            if given != wanted {
                return Err(wrong(format!(
                    "a pass gives {given} {what}, but its shader declares {wanted}"
                )));
            }
        }
        for (source, declared) in sources.iter().zip(&declared.sources) {
            if source.is_same_place(&target) {
                return Err(wrong("a pass reads the picture that it writes"));
            }
            if declared.is_vector != (source.kind == SampleKind::Vector) {
                let name = &declared.name;
                return Err(wrong(format!(
                    "the picture for {name} has the wrong number of floats"
                )));
            }
        }
        let parameters = shader_text::parameters(&target, &sources, numbers, tables)?;
        let compiled = self.shader(ShaderKey {
            shader: shader.clone(),
            target: target.kind,
            sources: sources.iter().map(|source| source.kind.as_read()).collect(),
        })?;
        let groups = target.groups()?;
        let size = target.width * target.height;
        let mut memory = vec![target.range];
        memory.extend(sources.into_iter().map(|source| source.range));
        Ok(SizedRun {
            run: ShaderRun {
                shader: compiled,
                memory,
                parameters,
                groups,
            },
            size,
        })
    }

    /// Compiles a shader the first time.
    fn shader(&self, key: ShaderKey) -> Result<Arc<ComputeShader>> {
        // Held while compiling: whoever wants the same shader has to wait
        // anyway.
        let mut shaders = self.shaders.lock().map_err(|_| wrong(ANOTHER_FAILED))?;
        if let Some(shader) = shaders.get(&key) {
            return Ok(Arc::clone(shader));
        }
        let text =
            shader_text::complete(internals::declared(&key.shader), key.target, &key.sources);
        let shader =
            ComputeShader::compile(self.queue.device(), &text).map_err(|error| failed(&error))?;
        let shader = Arc::new(shader);
        if shaders.len() >= MAX_SHADERS {
            shaders.clear();
        }
        shaders.insert(key, Arc::clone(&shader));
        Ok(shader)
    }
}

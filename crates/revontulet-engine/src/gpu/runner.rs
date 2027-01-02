//! `Gpu`: the GPU's side of one render.

use std::sync::Arc;
use std::sync::Mutex;

use revontulet_api::Frame;
use revontulet_api::FrameShape;
use revontulet_api::GpuPass;
use revontulet_api::GpuWork;
use revontulet_api::Result;
use revontulet_api::internals;
use revontulet_api::internals::GpuSamples;
use revontulet_api::internals::MemoryUse;
use revontulet_api::internals::PicturePlace;
use revontulet_vulkan::ComputeQueue;
use revontulet_vulkan::ComputeShader;
use revontulet_vulkan::GpuCommand;
use revontulet_vulkan::GpuError;
use revontulet_vulkan::PlanarMemory;
use revontulet_vulkan::ShaderRun;

use crate::gpu::failure::failed;
use crate::gpu::failure::wrong;
use crate::gpu::picture;
use crate::gpu::pictures::Pictures;
use crate::gpu::scratch::Scratch;
use crate::gpu::shader_text;
use crate::gpu::shader_text::MATRIX_COLUMNS;
use crate::gpu::shaders::Shaders;
use crate::gpu::transfer;
use crate::gpu::work;

const ANOTHER_FAILED: &str = "the work of another thread panicked";

/// The GPU's side of one render.
pub(crate) struct Gpu {
    queue: Arc<ComputeQueue>,
    shaders: Shaders,
    /// Memory for the pictures between passes. One frame's worth is enough: the
    /// GPU works on one after the other. Whoever submits work that uses it
    /// holds the lock.
    scratch: Mutex<Scratch>,
    /// Counts the frames on the GPU, which may outlive the render, and
    /// `scratch`.
    memory: Arc<MemoryUse>,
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
    pub(crate) fn open() -> std::result::Result<Self, GpuError> {
        let queue = ComputeQueue::shared()?;
        Ok(Self {
            shaders: Shaders::new(queue.device()),
            queue,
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
        // All that can take long comes before the lock of the scratch memory, which every frame
        // needs.
        let shaders = self.shaders.of_passes(shape, &work.scratch, &work.passes)?;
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
        let runs = shader_runs(&work.passes, shaders, &mut pictures);
        let used = pictures.into_memory();
        let submitted = runs.and_then(|runs| self.submit(runs));
        // The next frame overwrites it, which the GPU does after this one.
        scratch.give_back(used, &self.memory);
        submitted?;
        Ok(internals::new_gpu_frame(shape, work.properties, samples))
    }

    fn submit(&self, commands: Vec<GpuCommand>) -> Result<()> {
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
        self.submit(vec![command])?;
        internals::add_gpu_samples(frame, samples);
        Ok(())
    }
}

/// What to run for each pass. `shaders` has one for each.
fn shader_runs(
    passes: &[GpuPass],
    shaders: Vec<Arc<ComputeShader>>,
    pictures: &mut Pictures<'_>,
) -> Result<Vec<GpuCommand>> {
    let mut runs = Vec::with_capacity(passes.len());
    for (pass, shader) in passes.iter().zip(shaders) {
        add_runs(pass, &shader, pictures, &mut runs)?;
    }
    match pictures.missing_plane() {
        Some(plane) => Err(wrong(format!("no pass writes plane {plane} of the output"))),
        None => Ok(runs),
    }
}

/// Adds one run, or several if the pass takes long.
fn add_runs(
    pass: &GpuPass,
    shader: &Arc<ComputeShader>,
    pictures: &mut Pictures<'_>,
    runs: &mut Vec<GpuCommand>,
) -> Result<()> {
    let mut sources = Vec::new();
    for place in internals::sources(pass) {
        sources.push(pictures.source(place)?);
    }
    let target = pictures.target(internals::target(pass))?;
    if sources.iter().any(|source| source.is_same_place(&target)) {
        return Err(wrong("a pass reads the picture that it writes"));
    }
    let (numbers, tables) = (internals::numbers(pass), internals::tables(pass));
    let ranges = std::iter::once(&target).chain(&sources);
    let memory: Vec<_> = ranges.map(|picture| picture.range.clone()).collect();
    let row_work = work::of_row(target.width, internals::reads_per_sample(pass));
    let declared = internals::declared(internals::shader(pass));
    for (source, declared) in sources.iter().zip(&declared.sources) {
        if declared.is_matrix && !source.width.is_multiple_of(MATRIX_COLUMNS) {
            return Err(wrong(format!(
                "{} is read as matrices, but has {} samples in a row",
                declared.name, source.width
            )));
        }
    }
    let group = shader_text::group_samples(declared);
    for rows in work::parts(target.height, row_work, group[1]) {
        runs.push(GpuCommand::Run(ShaderRun {
            shader: Arc::clone(shader),
            memory: memory.clone(),
            parameters: shader_text::parameters(&target, &sources, numbers, tables, rows.start)?,
            groups: target.groups(rows.len(), group)?,
            work: row_work.saturating_mul(rows.len()),
        }));
    }
    Ok(())
}

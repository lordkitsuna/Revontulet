//! `ComputeQueue`: runs shaders and copies memory to and from the GPU.

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::Weak;

use vulkanalia::vk;

use crate::gpu_error::GpuError;
use crate::shader_code::MAX_BINDINGS;
use crate::vulkan::compute_shader::ComputeShader;
use crate::vulkan::descriptor_sets::BoundRange;
use crate::vulkan::descriptor_sets::DescriptorSets;
use crate::vulkan::gpu_buffer::GpuBuffer;
use crate::vulkan::hazards::Hazards;
use crate::vulkan::memory_block::MemoryBlock;
use crate::vulkan::memory_pool::MemoryPool;
use crate::vulkan::shared_memory::Download;
use crate::vulkan::shared_memory::GpuMemory;
use crate::vulkan::shared_memory::Upload;
use crate::vulkan::submission_ring::SubmissionRing;
use crate::vulkan::submission_ring::WaitFor;
use crate::vulkan::video_device::VideoDevice;

/// Where a [`MemoryRange`] may start: at multiples of this. No device asks for
/// more.
pub const RANGE_ALIGNMENT: usize = 256;

/// Every device can run this many groups in each direction.
pub const MAX_GROUPS: u32 = 65_535;

/// How many bytes are kept for reuse, on the GPU and in main memory.
const KEPT_ON_GPU: usize = 512 << 20;
const KEPT_ON_HOST: usize = 128 << 20;

/// How many submissions may be waiting or running.
const QUEUED: usize = 8;
/// How many bytes they may write in all, with what is not submitted yet. They hold that memory
/// until they are done.
const QUEUED_BYTES: usize = 512 << 20;

/// With so many submissions ahead, the GPU has enough to do, and more work waits to be submitted
/// together: a submission takes the host about a millisecond, and many frames take the GPU less.
const ENOUGH_IN_FLIGHT: u64 = 2;

/// What one submission may hold. Drivers reset a GPU that works on one submission for seconds, and
/// other programs wait for its end. This much work is at most some hundredths of a second for a fast
/// GPU.
const MOST_WORK: usize = 256_000_000;
const MOST_COMMANDS: usize = 256;
const MOST_WRITTEN: usize = QUEUED_BYTES / 4;

const LOCK: &str = "nothing panics while the queue is locked";

/// Runs work on the GPU's general queue. Every submission sees the results of
/// all earlier ones, whichever thread made them.
pub struct ComputeQueue {
    device: Arc<VideoDevice>,
    /// The most bytes that one binding may cover.
    max_range: usize,
    /// The most bytes in one piece.
    max_buffer: usize,
    gpu_pool: Arc<MemoryPool<MemoryBlock>>,
    upload_pool: Arc<MemoryPool<GpuBuffer>>,
    download_pool: Arc<MemoryPool<GpuBuffer>>,
    state: Mutex<State>,
}

struct State {
    /// First: dropping it waits for the work that uses the rest.
    ring: SubmissionRing,
    /// One for each entry of `ring`.
    slots: Vec<Slot>,
    /// Not submitted yet.
    waiting: Batch,
    /// Once a submission has failed, nobody can tell which frames lack its results. So all that
    /// comes later fails as well.
    failed: Option<GpuError>,
}

/// Commands for one submission.
#[derive(Default)]
struct Batch {
    commands: Vec<GpuCommand>,
    work: usize,
    /// How many bytes they write.
    written: usize,
}

/// What a submission uses until the GPU is done with it.
#[derive(Default)]
struct Slot {
    commands: Vec<GpuCommand>,
    /// The memory a download reads.
    source: Option<Arc<GpuMemory>>,
    parameters: Option<GpuBuffer>,
    sets: Option<DescriptorSets>,
    /// How many bytes `commands` write.
    written: usize,
    /// What the ring's semaphore reaches when `commands` are done.
    done_at: u64,
}

/// One step of a submission. Steps that need each other's results run one after
/// the other, in order. Others may overlap.
pub enum GpuCommand {
    /// Copies bytes to the start of `to`.
    Upload { from: Upload, to: Arc<GpuMemory> },
    /// Runs a shader.
    Run(ShaderRun),
}

impl GpuCommand {
    fn written_bytes(&self) -> usize {
        match self {
            Self::Upload { from, .. } => from.size(),
            Self::Run(run) => run.memory.first().map_or(0, |range| range.size),
        }
    }

    fn work(&self) -> usize {
        match self {
            // Copies are fast.
            Self::Upload { .. } => 0,
            Self::Run(run) => run.work,
        }
    }
}

/// One run of a shader.
pub struct ShaderRun {
    pub shader: Arc<ComputeShader>,
    /// The memory for all bindings but the last. The first one is written, and
    /// must not overlap the others.
    pub memory: Vec<MemoryRange>,
    /// What the last binding holds.
    pub parameters: Vec<u32>,
    /// How many workgroups run, across and down.
    pub groups: [u32; 2],
    /// About how long it takes, as the number of samples that a simple shader makes in that time.
    pub work: usize,
}

/// A part of some memory.
#[derive(Clone)]
pub struct MemoryRange {
    // Shared by every frame and command that uses the memory.
    pub memory: Arc<GpuMemory>,
    /// A multiple of [`RANGE_ALIGNMENT`].
    pub offset: usize,
    /// In bytes, a multiple of 4.
    pub size: usize,
}

impl MemoryRange {
    fn overlaps(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.memory, &other.memory)
            && self.offset < other.offset + other.size
            && other.offset < self.offset + self.size
    }
}

/// What [`ComputeQueue::shared`] hands out while somebody uses it.
static SHARED: Mutex<Weak<ComputeQueue>> = Mutex::new(Weak::new());

impl Batch {
    fn add(&mut self, command: GpuCommand) {
        self.work = self.work.saturating_add(command.work());
        self.written = self.written.saturating_add(command.written_bytes());
        self.commands.push(command);
    }

    /// Whether `command` has to go into the next one. An empty one takes everything.
    fn is_full_for(&self, command: &GpuCommand) -> bool {
        let is_over = |total: usize, more: usize, most| total.saturating_add(more) > most;
        !self.commands.is_empty()
            && (self.commands.len() >= MOST_COMMANDS
                || is_over(self.work, command.work(), MOST_WORK)
                || is_over(self.written, command.written_bytes(), MOST_WRITTEN))
    }
}

impl State {
    /// Waits until `written` more bytes and the next batch are within [`QUEUED_BYTES`], or nothing
    /// else is left, and lets go of what was waited for.
    fn make_room(&mut self, written: usize) -> Result<(), GpuError> {
        let mut total: usize = self.slots.iter().map(|slot| slot.written).sum();
        while total.saturating_add(written) > QUEUED_BYTES - MOST_WRITTEN {
            let writing = self.slots.iter_mut().filter(|slot| slot.written > 0);
            let Some(oldest) = writing.min_by_key(|slot| slot.done_at) else {
                break;
            };
            self.ring.done().wait(oldest.done_at)?;
            total -= oldest.written;
            oldest.written = 0;
            oldest.commands.clear();
        }
        Ok(())
    }
}

impl ComputeQueue {
    /// The one that the whole program shares, on [`VideoDevice::shared`], so that
    /// memory that one user gives back serves the others. Opens it unless it is
    /// open. After a reset, that is a new one.
    ///
    /// # Errors
    /// There is no GPU, or it cannot do the work.
    ///
    /// # Panics
    /// If an earlier call panicked, which is a bug.
    pub fn shared() -> Result<Arc<Self>, GpuError> {
        let device = VideoDevice::shared()?;
        let mut shared = SHARED.lock().expect("nothing panics while opening it");
        if let Some(queue) = shared.upgrade()
            && Arc::ptr_eq(&queue.device, &device)
        {
            return Ok(queue);
        }
        let queue = Arc::new(Self::new(&device)?);
        *shared = Arc::downgrade(&queue);
        Ok(queue)
    }

    /// Gets ready to run work on `device`.
    ///
    /// # Errors
    /// The device lacks something, or a Vulkan call failed.
    pub fn new(device: &Arc<VideoDevice>) -> Result<Self, GpuError> {
        use vulkanalia::vk::HasBuilder;
        use vulkanalia::vk::InstanceV1_1;

        let mut maintenance = vk::PhysicalDeviceMaintenance4Properties::default();
        let mut properties = vk::PhysicalDeviceProperties2::builder().push_next(&mut maintenance);
        // SAFETY: the physical device belongs to the instance, and has Vulkan
        // 1.3, which knows both structures. They live for the call.
        unsafe {
            device
                .instance()
                .get_physical_device_properties2(device.physical(), &mut properties);
        }
        let limits = properties.properties.limits;
        let bindings = limits
            .max_per_stage_descriptor_storage_buffers
            .min(limits.max_descriptor_set_storage_buffers)
            .min(limits.max_per_stage_resources);
        if usize::try_from(bindings).is_ok_and(|bindings| bindings < MAX_BINDINGS) {
            return Err(GpuError::NotSupported(format!(
                "shaders with {MAX_BINDINGS} pieces of memory"
            )));
        }
        Ok(Self {
            device: Arc::clone(device),
            max_range: usize::try_from(limits.max_storage_buffer_range).unwrap_or(usize::MAX),
            max_buffer: usize::try_from(maintenance.max_buffer_size).unwrap_or(usize::MAX),
            gpu_pool: Arc::new(MemoryPool::new(KEPT_ON_GPU)),
            upload_pool: Arc::new(MemoryPool::new(KEPT_ON_HOST)),
            download_pool: Arc::new(MemoryPool::new(KEPT_ON_HOST)),
            state: Mutex::new(State {
                ring: SubmissionRing::new(device, device.general_queue(), QUEUED)?,
                slots: std::iter::repeat_with(Slot::default).take(QUEUED).collect(),
                waiting: Batch::default(),
                failed: None,
            }),
        })
    }

    /// The device that the work runs on.
    #[must_use]
    pub fn device(&self) -> &Arc<VideoDevice> {
        &self.device
    }

    /// At least `size` bytes on the GPU, with leftovers in them.
    ///
    /// # Errors
    /// The GPU has no memory left, or cannot have so much in one piece.
    pub fn allocate(&self, size: usize) -> Result<GpuMemory, GpuError> {
        let size = size
            .max(4)
            .checked_next_multiple_of(4)
            .filter(|&size| size <= self.max_buffer)
            .ok_or_else(|| {
                let most = self.max_buffer;
                GpuError::NotSupported(format!("{size} bytes in one piece, only {most}"))
            })?;
        let block = match self.gpu_pool.take(size) {
            Some(block) => block,
            None => MemoryBlock::new(&self.device, size)?,
        };
        Ok(GpuMemory::new(block, &self.gpu_pool))
    }

    /// `size` bytes of main memory to fill for the GPU.
    ///
    /// # Errors
    /// There is no memory left.
    pub fn new_upload(&self, size: usize) -> Result<Upload, GpuError> {
        let buffer = match self.upload_pool.take(size) {
            Some(buffer) => buffer,
            None => self.host_buffer(size, vk::BufferUsageFlags::TRANSFER_SRC)?,
        };
        Ok(Upload::new(buffer, &self.upload_pool, size))
    }

    fn host_buffer(&self, size: usize, usage: vk::BufferUsageFlags) -> Result<GpuBuffer, GpuError> {
        GpuBuffer::new_mapped(&self.device, size.max(4), usage, None)
    }

    /// Runs `commands` after everything submitted before. They may wait for more to come, so that
    /// small ones share a submission. They start at the latest with the next [`download`], which
    /// is the only way to see their results. Waits if the GPU is far behind.
    ///
    /// [`download`]: Self::download
    ///
    /// # Errors
    /// A command does not fit its memory or shader, or the GPU failed, maybe at earlier commands.
    ///
    /// # Panics
    /// If an earlier call panicked, which is a bug.
    pub fn submit(&self, commands: Vec<GpuCommand>) -> Result<(), GpuError> {
        for command in &commands {
            self.check(command)?;
        }
        let mut state = self.state.lock().expect(LOCK);
        for command in commands {
            if state.waiting.is_full_for(&command) {
                self.start(&mut state, None)?;
            }
            state.waiting.add(command);
        }
        let is_waiting = !state.waiting.commands.is_empty();
        if is_waiting && !state.ring.done().has_in_flight(ENOUGH_IN_FLIGHT)? {
            self.start(&mut state, None)?;
        }
        state.failed.clone().map_or(Ok(()), Err)
    }

    /// Starts copying a range to main memory, after everything submitted
    /// before.
    ///
    /// # Errors
    /// The range is outside its memory, or the GPU failed, maybe at earlier commands.
    ///
    /// # Panics
    /// If an earlier call panicked, which is a bug.
    pub fn download(&self, range: &MemoryRange) -> Result<Download, GpuError> {
        self.check_range(range)?;
        let target = match self.download_pool.take(range.size) {
            Some(buffer) => buffer,
            None => self.host_buffer(range.size, vk::BufferUsageFlags::TRANSFER_DST)?,
        };
        let mut state = self.state.lock().expect(LOCK);
        let arrived = self.start(&mut state, Some((range, &target)))?;
        Ok(Download::new(
            target,
            &self.download_pool,
            range.size,
            state.ring.done(),
            arrived,
        ))
    }

    /// Submits what is waiting, and then a copy to main memory. Returns what the ring's semaphore
    /// reaches when all of it is done.
    fn start(
        &self,
        state: &mut State,
        copy: Option<(&MemoryRange, &GpuBuffer)>,
    ) -> Result<u64, GpuError> {
        if let Some(error) = &state.failed {
            return Err(error.clone());
        }
        let batch = std::mem::take(&mut state.waiting);
        let started = self.try_start(state, batch, copy);
        if let Err(error) = &started {
            state.failed = Some(error.clone());
        }
        started
    }

    fn try_start(
        &self,
        state: &mut State,
        batch: Batch,
        copy: Option<(&MemoryRange, &GpuBuffer)>,
    ) -> Result<u64, GpuError> {
        state.make_room(batch.written)?;
        let State { ring, slots, .. } = state;
        let command_buffer = ring.begin()?;
        let slot = &mut slots[ring.wait_for_entry()?];
        // The entry's last work is done, so this lets go of its memory.
        slot.source = copy.map(|(range, _)| Arc::clone(&range.memory));
        slot.commands = batch.commands;
        slot.written = batch.written;
        self.record_barrier(command_buffer);
        self.record(command_buffer, slot)?;
        if let Some((range, target)) = copy {
            if !slot.commands.is_empty() {
                self.record_barrier(command_buffer);
            }
            self.record_download(command_buffer, range, target);
        }
        slot.done_at = self.finish(ring)?;
        Ok(slot.done_at)
    }

    fn finish(&self, ring: &mut SubmissionRing) -> Result<u64, GpuError> {
        let done = Arc::clone(ring.done());
        ring.submit(WaitFor {
            semaphore: &done,
            value: 0,
        })
    }

    /// Everything that Vulkan leaves undefined if it is wrong.
    fn check(&self, command: &GpuCommand) -> Result<(), GpuError> {
        let wrong = |reason: &str| Err(GpuError::InvalidCommand(reason.to_owned()));
        match command {
            GpuCommand::Upload { from, to } => {
                if from.size() > to.block().size() || from.size() == 0 {
                    return wrong("an upload does not fit its target");
                }
                self.check_device(from.buffer().device())?;
                self.check_device(to.device())
            }
            GpuCommand::Run(run) => {
                if run.memory.is_empty() || run.memory.len() + 1 != run.shader.binding_count() {
                    return wrong("a shader gets the wrong number of ranges");
                }
                self.check_device(run.shader.device())?;
                if run.groups.iter().any(|&count| count > MAX_GROUPS) {
                    return wrong("a shader runs too many workgroups");
                }
                let sizes = run.memory.iter().map(|range| range.size);
                let sizes = sizes.chain([size_of_val(run.parameters.as_slice())]);
                for (size, &least) in sizes.zip(run.shader.element_sizes()) {
                    let most = self.max_range;
                    if size > most {
                        return Err(GpuError::NotSupported(format!(
                            "a picture or table of {size} bytes, only {most}"
                        )));
                    }
                    if size < least {
                        return wrong("a range is smaller than one element of its binding");
                    }
                }
                for range in &run.memory {
                    self.check_range(range)?;
                }
                let (target, sources) = run.memory.split_at(1);
                if sources.iter().any(|source| target[0].overlaps(source)) {
                    return wrong("a shader reads the memory that it writes");
                }
                Ok(())
            }
        }
    }

    /// Fails if something was made for `other` and that is not this queue's
    /// device.
    pub(crate) fn check_device(&self, other: &Arc<VideoDevice>) -> Result<(), GpuError> {
        if Arc::ptr_eq(other, &self.device) {
            Ok(())
        } else if other.is_lost() || self.device.is_lost() {
            // One was opened after a reset, the other before it.
            Err(GpuError::DeviceLost {
                call: "using something from before a reset",
            })
        } else {
            let reason = "it uses something from another device";
            Err(GpuError::InvalidCommand(reason.to_owned()))
        }
    }

    fn check_range(&self, range: &MemoryRange) -> Result<(), GpuError> {
        self.check_device(range.memory.device())?;
        let end = range.offset.checked_add(range.size);
        let is_inside = end.is_some_and(|end| end <= range.memory.block().size());
        let is_aligned =
            range.offset.is_multiple_of(RANGE_ALIGNMENT) && range.size.is_multiple_of(4);
        if is_inside && is_aligned && range.size > 0 {
            Ok(())
        } else {
            Err(GpuError::InvalidCommand(format!(
                "a range of {} bytes at {} is not possible",
                range.size, range.offset
            )))
        }
    }

    /// Records the commands of `slot`, which `check` has approved and the GPU
    /// does not use.
    fn record(&self, command_buffer: vk::CommandBuffer, slot: &mut Slot) -> Result<(), GpuError> {
        let mut parameters = Vec::new();
        let mut run_count = 0;
        for command in &slot.commands {
            if let GpuCommand::Run(run) = command {
                run_count += 1;
                parameters.extend(run.parameters.iter().flat_map(|word| word.to_ne_bytes()));
                parameters.resize(parameters.len().next_multiple_of(RANGE_ALIGNMENT), 0);
            }
        }
        if run_count > 0 {
            self.prepare(slot, &parameters, run_count)?;
        }
        let mut hazards = Hazards::default();
        let mut offset = 0;
        for command in &slot.commands {
            match command {
                GpuCommand::Upload { from, to } => {
                    let target = BoundRange {
                        buffer: to.block().buffer(),
                        offset: 0,
                        size: from.size(),
                    };
                    if hazards.add(target, &[]) {
                        self.record_barrier(command_buffer);
                    }
                    self.record_upload(command_buffer, from, to);
                }
                GpuCommand::Run(run) => {
                    let size = size_of_val(run.parameters.as_slice());
                    let buffer = slot.parameters.as_ref().expect("`prepare` made it");
                    let own = BoundRange {
                        buffer: buffer.buffer(),
                        offset,
                        size,
                    };
                    offset += size.next_multiple_of(RANGE_ALIGNMENT);
                    let mut ranges = Vec::with_capacity(run.memory.len() + 1);
                    for range in &run.memory {
                        ranges.push(BoundRange {
                            buffer: range.memory.block().buffer(),
                            offset: range.offset,
                            size: range.size,
                        });
                    }
                    ranges.push(own);
                    if hazards.add(ranges[0], &ranges[1..]) {
                        self.record_barrier(command_buffer);
                    }
                    let sets = slot.sets.as_mut().expect("`prepare` made them");
                    self.record_run(command_buffer, run, sets, &ranges)?;
                }
            }
        }
        Ok(())
    }

    /// Makes room in `slot` for the parameters and sets of `run_count` runs.
    fn prepare(
        &self,
        slot: &mut Slot,
        parameters: &[u8],
        run_count: usize,
    ) -> Result<(), GpuError> {
        let buffer = match slot.parameters.take() {
            Some(buffer) if buffer.size() >= parameters.len() => slot.parameters.insert(buffer),
            _ => {
                let size = parameters.len().next_power_of_two();
                let usage = vk::BufferUsageFlags::STORAGE_BUFFER;
                slot.parameters.insert(self.host_buffer(size, usage)?)
            }
        };
        // SAFETY: only the work of this slot reads the buffer, and the last
        // one is done.
        let bytes = unsafe { buffer.bytes_mut() };
        bytes[..parameters.len()].copy_from_slice(parameters);
        let sets = match slot.sets.take() {
            Some(sets) if sets.capacity() >= run_count => slot.sets.insert(sets),
            _ => {
                let capacity = run_count.next_power_of_two();
                slot.sets
                    .insert(DescriptorSets::new(&self.device, capacity)?)
            }
        };
        // SAFETY: only the work of this slot uses the sets, and the last one is
        // done.
        unsafe { sets.clear() }
    }

    fn record_run(
        &self,
        command_buffer: vk::CommandBuffer,
        run: &ShaderRun,
        sets: &mut DescriptorSets,
        ranges: &[BoundRange],
    ) -> Result<(), GpuError> {
        use vulkanalia::vk::DeviceV1_0;

        // SAFETY: `check` made sure that the ranges lie inside their buffers;
        // the slot holds buffers and shader until the GPU is done.
        let set = unsafe { sets.add(&run.shader, ranges) }?;
        let raw = self.device.device();
        let compute = vk::PipelineBindPoint::COMPUTE;
        // SAFETY: the buffer is recording on a queue with compute; the set fits
        // the pipeline's layout, and shaders stay inside its ranges; the group
        // counts are within what every device offers.
        unsafe {
            raw.cmd_bind_pipeline(command_buffer, compute, run.shader.pipeline());
            raw.cmd_bind_descriptor_sets(
                command_buffer,
                compute,
                run.shader.pipeline_layout(),
                0,
                &[set],
                &[],
            );
            raw.cmd_dispatch(command_buffer, run.groups[0], run.groups[1], 1);
        }
        Ok(())
    }

    fn record_upload(&self, command_buffer: vk::CommandBuffer, from: &Upload, to: &GpuMemory) {
        use vulkanalia::vk::DeviceV1_0;

        let region = vk::BufferCopy {
            src_offset: 0,
            dst_offset: 0,
            size: from.size() as vk::DeviceSize,
        };
        let (from, to) = (from.buffer().buffer(), to.block().buffer());
        // SAFETY: the buffer is recording; `check` made sure that the region
        // lies inside both buffers, which the slot holds.
        unsafe {
            self.device
                .device()
                .cmd_copy_buffer(command_buffer, from, to, &[region]);
        }
    }

    fn record_download(
        &self,
        command_buffer: vk::CommandBuffer,
        from: &MemoryRange,
        to: &GpuBuffer,
    ) {
        use vulkanalia::vk::DeviceV1_0;
        use vulkanalia::vk::DeviceV1_3;
        use vulkanalia::vk::HasBuilder;

        let region = vk::BufferCopy {
            src_offset: from.offset as vk::DeviceSize,
            dst_offset: 0,
            size: from.size as vk::DeviceSize,
        };
        let to_host = [vk::MemoryBarrier2::builder()
            .src_stage_mask(vk::PipelineStageFlags2::COPY)
            .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
            .dst_stage_mask(vk::PipelineStageFlags2::HOST)
            .dst_access_mask(vk::AccessFlags2::HOST_READ)];
        let raw = self.device.device();
        // SAFETY: the buffer is recording; `check_range` made sure that the
        // region lies inside the memory, which the slot holds; `to` has its
        // size, and `Download` holds it until the copy is done.
        unsafe {
            let buffer = from.memory.block().buffer();
            raw.cmd_copy_buffer(command_buffer, buffer, to.buffer(), &[region]);
            raw.cmd_pipeline_barrier2(
                command_buffer,
                &vk::DependencyInfo::builder().memory_barriers(&to_host),
            );
        }
    }

    /// Everything after this sees the results of everything before it on the
    /// queue, earlier submissions included.
    fn record_barrier(&self, command_buffer: vk::CommandBuffer) {
        use vulkanalia::vk::DeviceV1_3;
        use vulkanalia::vk::HasBuilder;

        let stages = vk::PipelineStageFlags2::COMPUTE_SHADER | vk::PipelineStageFlags2::COPY;
        let written = vk::AccessFlags2::MEMORY_WRITE;
        let barrier = [vk::MemoryBarrier2::builder()
            .src_stage_mask(stages)
            .src_access_mask(written)
            .dst_stage_mask(stages)
            .dst_access_mask(written | vk::AccessFlags2::MEMORY_READ)];
        // SAFETY: the buffer is recording on a queue with compute and transfer.
        unsafe {
            self.device.device().cmd_pipeline_barrier2(
                command_buffer,
                &vk::DependencyInfo::builder().memory_barriers(&barrier),
            );
        }
    }
}

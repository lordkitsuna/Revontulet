//! `FrameReadback`: copies decoded two-plane 4:2:0 images (NV12 or P010) out of
//! the decoder on the general queue, to host memory or to where shaders read
//! them.

use std::sync::Arc;

use vulkanalia::vk;

use crate::decoded_frame::DecodedFrame;
use crate::gpu_error::GpuError;
use crate::nv12_frame::Nv12Frame;
use crate::p010_frame::P010Frame;
use crate::vulkan::compute_queue::ComputeQueue;
use crate::vulkan::compute_queue::MemoryRange;
use crate::vulkan::compute_queue::RANGE_ALIGNMENT;
use crate::vulkan::gpu_buffer::GpuBuffer;
use crate::vulkan::picture_format::PictureFormat;
use crate::vulkan::shared_memory::GpuMemory;
use crate::vulkan::submission_ring::RING_SIZE;
use crate::vulkan::submission_ring::SubmissionRing;
use crate::vulkan::submission_ring::WaitFor;
use crate::vulkan::timeline_semaphore::TimelineSemaphore;
use crate::vulkan::video_device::VideoDevice;
use crate::vulkan::vulkan_barrier;
use crate::vulkan::vulkan_barrier::LayoutChange;
use crate::vulkan::vulkan_barrier::Scope;

/// A decoded picture on its way to host memory. Dropping it lets its buffer be
/// used again.
pub struct PendingFrame {
    /// Shared with the pool, which writes it again only once this is dropped.
    buffer: Arc<GpuBuffer>,
    extent: vk::Extent2D,
    format: PictureFormat,
    copies: Arc<TimelineSemaphore>,
    /// What `copies` reaches when the picture has arrived.
    arrived: u64,
}

/// A decoded picture in the GPU's memory, where shaders can read it. Work
/// submitted to a [`ComputeQueue`] from now on sees it.
pub struct GpuPicture {
    /// The coded width in samples. More than what is shown, if it was cropped.
    pub width: usize,
    /// The coded height in samples.
    pub height: usize,
    /// 1, or 2 for 10-bit samples: little-endian, in the upper bits.
    pub sample_bytes: usize,
    /// `width * height` samples. Rows have no padding.
    pub luma: MemoryRange,
    /// Half as many: Cb and Cr alternate. The range may be a little longer.
    pub chroma: MemoryRange,
}

/// A picture in host memory: a luma plane, and a chroma plane in which Cb and
/// Cr alternate. Rows have no padding.
#[derive(Clone, Copy, Debug)]
pub struct FrameView<'frame> {
    /// The coded width in samples. More than what is shown, if it was cropped.
    pub width: usize,
    /// The coded height in samples.
    pub height: usize,
    /// 1, or 2 for 10-bit samples: little-endian, in the upper bits.
    pub sample_bytes: usize,
    /// `width * height` samples.
    pub luma: &'frame [u8],
    /// Half as many.
    pub chroma: &'frame [u8],
}

impl PendingFrame {
    /// Waits until the picture has arrived.
    ///
    /// # Errors
    /// The GPU was lost.
    pub fn wait(&self) -> Result<FrameView<'_>, GpuError> {
        self.copies.wait(self.arrived)?;
        let sample_bytes = self.format.sample_bytes();
        let (width, height) = (self.extent.width as usize, self.extent.height as usize);
        let luma_size = width * height * sample_bytes;
        // SAFETY: the copy into the buffer was waited for, and the pool
        // starts no other one into it while `self` holds it.
        let bytes = unsafe { self.buffer.bytes() };
        let (luma, rest) = bytes.split_at(luma_size);
        Ok(FrameView {
            width,
            height,
            sample_bytes,
            luma,
            chroma: &rest[..luma_size / 2],
        })
    }

    /// Waits for the picture and copies it.
    ///
    /// # Errors
    /// The same as for [`wait`](Self::wait).
    pub(crate) fn to_decoded(&self) -> Result<DecodedFrame, GpuError> {
        let view = self.wait()?;
        let (width, height) = (self.extent.width, self.extent.height);
        Ok(match self.format {
            PictureFormat::Nv12 => DecodedFrame::Nv12(Nv12Frame {
                width,
                height,
                luma: view.luma.to_vec(),
                chroma: view.chroma.to_vec(),
            }),
            PictureFormat::P010 => {
                DecodedFrame::P010(P010Frame::from_bytes(width, height, view.luma, view.chroma))
            }
        })
    }
}

/// The picture to copy.
pub(crate) struct PictureSource {
    pub(crate) image: vk::Image,
    /// The layout it is in, and left in.
    pub(crate) layout: vk::ImageLayout,
    pub(crate) extent: vk::Extent2D,
    pub(crate) format: PictureFormat,
}

pub(crate) struct FrameReadback {
    device: Arc<VideoDevice>,
    /// Before `buffers`: dropping it waits for the copies into them.
    copies: SubmissionRing,
    buffers: Vec<PooledBuffer>,
    /// What the last copy of each entry of `copies` writes, if it stays on the
    /// GPU. Also after `copies`.
    targets: [Option<Arc<GpuMemory>>; RING_SIZE],
}

struct PooledBuffer {
    buffer: Arc<GpuBuffer>,
    /// The last copy into it, as `copies` counts them.
    written: u64,
}

impl FrameReadback {
    pub(crate) fn new(device: &Arc<VideoDevice>) -> Result<Self, GpuError> {
        Ok(Self {
            device: Arc::clone(device),
            copies: SubmissionRing::new(device, device.general_queue(), RING_SIZE)?,
            buffers: Vec::new(),
            targets: Default::default(),
        })
    }

    /// Signalled by every copy.
    pub(crate) fn done(&self) -> &TimelineSemaphore {
        self.copies.done()
    }

    /// Waits until every copy is finished.
    pub(crate) fn wait_for_all(&self) -> Result<(), GpuError> {
        self.copies.wait_for_all()
    }

    /// Starts copying `source` to the host once `decoded` is done.
    pub(crate) fn start(
        &mut self,
        source: &PictureSource,
        decoded: WaitFor<'_>,
    ) -> Result<PendingFrame, GpuError> {
        let extent = source.extent;
        let samples = extent.width as usize * extent.height as usize;
        let luma_size = samples * source.format.sample_bytes();
        let index = self.free_buffer(luma_size + luma_size / 2)?;
        let command_buffer = self.copies.begin()?;
        let buffer = Arc::clone(&self.buffers[index].buffer);
        record_copy(
            &self.device,
            command_buffer,
            source,
            luma_size as vk::DeviceSize,
            buffer.buffer(),
        );
        let arrived = self.copies.submit(decoded)?;
        self.buffers[index].written = arrived;
        Ok(PendingFrame {
            buffer,
            extent,
            format: source.format,
            copies: Arc::clone(self.copies.done()),
            arrived,
        })
    }

    /// Starts copying `source` to memory from `queue` once `decoded` is done.
    pub(crate) fn start_on_gpu(
        &mut self,
        source: &PictureSource,
        decoded: WaitFor<'_>,
        queue: &ComputeQueue,
    ) -> Result<GpuPicture, GpuError> {
        queue.check_device(&self.device)?;
        let (width, height) = (source.extent.width as usize, source.extent.height as usize);
        let sample_bytes = source.format.sample_bytes();
        let luma_size = width * height * sample_bytes;
        let chroma_offset = luma_size.next_multiple_of(RANGE_ALIGNMENT);
        let chroma_size = (luma_size / 2).next_multiple_of(4);
        let memory = Arc::new(queue.allocate(chroma_offset + chroma_size)?);
        let command_buffer = self.copies.begin()?;
        let entry = self.copies.wait_for_entry()?;
        record_copy(
            &self.device,
            command_buffer,
            source,
            chroma_offset as vk::DeviceSize,
            memory.block().buffer(),
        );
        // The entry's last copy is done, so this lets go of its target.
        self.targets[entry] = Some(Arc::clone(&memory));
        self.copies.submit(decoded)?;
        Ok(GpuPicture {
            width,
            height,
            sample_bytes,
            luma: MemoryRange {
                memory: Arc::clone(&memory),
                offset: 0,
                size: luma_size,
            },
            chroma: MemoryRange {
                memory,
                offset: chroma_offset,
                size: chroma_size,
            },
        })
    }

    /// The number of a buffer of at least `size` bytes that nobody holds and
    /// no copy writes.
    fn free_buffer(&mut self, size: usize) -> Result<usize, GpuError> {
        // `get_mut` makes sure that another thread's last look is over.
        let free = self.buffers.iter_mut().position(|pooled| {
            Arc::get_mut(&mut pooled.buffer).is_some_and(|buffer| buffer.size() >= size)
        });
        if let Some(index) = free {
            // Whoever held it may not have waited for it.
            self.copies.done().wait(self.buffers[index].written)?;
            return Ok(index);
        }
        let usage = vk::BufferUsageFlags::TRANSFER_DST;
        self.buffers.push(PooledBuffer {
            buffer: Arc::new(GpuBuffer::new_mapped(&self.device, size, usage, None)?),
            written: 0,
        });
        Ok(self.buffers.len() - 1)
    }
}

/// Layout to transfer, both planes into `buffer` (luma, then the
/// interleaved chroma at `chroma_offset`), layout back, and the copy made
/// visible to the host.
fn record_copy(
    device: &VideoDevice,
    command_buffer: vk::CommandBuffer,
    source: &PictureSource,
    chroma_offset: vk::DeviceSize,
    buffer: vk::Buffer,
) {
    use vulkanalia::vk::DeviceV1_0;
    use vulkanalia::vk::DeviceV1_3;
    use vulkanalia::vk::HasBuilder;

    let PictureSource {
        image,
        layout,
        extent,
        ..
    } = *source;
    let copy_read = Scope {
        stage: vk::PipelineStageFlags2::COPY,
        access: vk::AccessFlags2::TRANSFER_READ,
    };
    let anything = Scope {
        stage: vk::PipelineStageFlags2::ALL_COMMANDS,
        access: vk::AccessFlags2::empty(),
    };
    let transfer = vk::ImageLayout::TRANSFER_SRC_OPTIMAL;
    let there = LayoutChange {
        old: layout,
        new: transfer,
    };
    let back = LayoutChange {
        old: transfer,
        new: layout,
    };
    let to_transfer = [vulkan_barrier::layout(image, there, anything, copy_read)];
    let back = [vulkan_barrier::layout(image, back, copy_read, anything)];
    let to_host = [vk::MemoryBarrier2::builder()
        .src_stage_mask(vk::PipelineStageFlags2::COPY)
        .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
        .dst_stage_mask(vk::PipelineStageFlags2::HOST)
        .dst_access_mask(vk::AccessFlags2::HOST_READ)];
    let regions = [
        plane_copy(
            vk::ImageAspectFlags::PLANE_0,
            0,
            extent.width,
            extent.height,
        ),
        plane_copy(
            vk::ImageAspectFlags::PLANE_1,
            chroma_offset,
            extent.width / 2,
            extent.height / 2,
        ),
    ];
    let raw = device.device();
    // SAFETY: the buffer is recording on the general queue, which shares
    // the image; the submission waits for the work that wrote the image;
    // the regions lie inside image and buffer.
    unsafe {
        raw.cmd_pipeline_barrier2(
            command_buffer,
            &vk::DependencyInfo::builder().image_memory_barriers(&to_transfer),
        );
        raw.cmd_copy_image_to_buffer(command_buffer, image, transfer, buffer, &regions);
        raw.cmd_pipeline_barrier2(
            command_buffer,
            &vk::DependencyInfo::builder()
                .image_memory_barriers(&back)
                .memory_barriers(&to_host),
        );
    }
}

/// One plane of the image into the buffer at `offset`, rows packed.
fn plane_copy(
    aspect: vk::ImageAspectFlags,
    offset: vk::DeviceSize,
    width: u32,
    height: u32,
) -> vk::BufferImageCopy {
    vk::BufferImageCopy {
        buffer_offset: offset,
        buffer_row_length: 0,
        buffer_image_height: 0,
        image_subresource: vk::ImageSubresourceLayers {
            aspect_mask: aspect,
            mip_level: 0,
            base_array_layer: 0,
            layer_count: 1,
        },
        image_offset: vk::Offset3D::default(),
        image_extent: vk::Extent3D {
            width,
            height,
            depth: 1,
        },
    }
}

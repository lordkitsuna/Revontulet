//! `DecodeSession`: what a decoder needs besides its codec: the video
//! session, the DPB and output images, the bitstream buffer, submission
//! and readback.

use std::sync::Arc;

use vulkanalia::vk;

use crate::dpb_slot::DpbSlot;
use crate::gpu_error::GpuError;
use crate::vulkan::compute_queue::ComputeQueue;
use crate::vulkan::decode_images::DecodeImages;
use crate::vulkan::decode_limits::DecodeLimits;
use crate::vulkan::frame_readback::FrameReadback;
use crate::vulkan::frame_readback::GpuPicture;
use crate::vulkan::frame_readback::PendingFrame;
use crate::vulkan::frame_readback::PictureSource;
use crate::vulkan::gpu_buffer::GpuBuffer;
use crate::vulkan::picture_format::PictureFormat;
use crate::vulkan::submission_ring::RING_SIZE;
use crate::vulkan::submission_ring::SubmissionRing;
use crate::vulkan::submission_ring::WaitFor;
use crate::vulkan::video_device::VideoDevice;
use crate::vulkan::video_profile::VideoProfile;
use crate::vulkan::video_session::VideoSession;
use crate::vulkan::vulkan_barrier;
use crate::vulkan::vulkan_barrier::LayoutChange;
use crate::vulkan::vulkan_barrier::Scope;

/// The first size of a bitstream buffer; it grows to the largest picture.
const FIRST_BITSTREAM_SIZE: usize = 1 << 20;

/// What a decode does to its images.
const DECODING: Scope = Scope {
    stage: vk::PipelineStageFlags2::VIDEO_DECODE_KHR,
    access: vk::AccessFlags2::from_bits_truncate(
        vk::AccessFlags2::VIDEO_DECODE_WRITE_KHR.bits()
            | vk::AccessFlags2::VIDEO_DECODE_READ_KHR.bits(),
    ),
};

/// What a decode session is made for.
pub(crate) struct SessionShape {
    pub(crate) format: PictureFormat,
    /// The coded size.
    pub(crate) extent: vk::Extent2D,
    pub(crate) slot_count: usize,
}

/// One picture's decode as the codec describes it; the structures the
/// pointers lead to live while it does.
pub(crate) struct DecodeCommand<'info> {
    /// `VK_NULL_HANDLE` when the codec needs no parameters object.
    pub(crate) parameters: vk::VideoSessionParametersKHR,
    /// The references, then the picture's own slot (index -1).
    pub(crate) begin_slots: &'info [vk::VideoReferenceSlotInfoKHR],
    /// Everything but the source buffer, which the session fills in.
    pub(crate) decode: vk::VideoDecodeInfoKHR,
    /// The slot the picture is decoded into.
    pub(crate) slot: DpbSlot,
}

/// A video decode session with its images and buffers, for the profile
/// chain `C`. Decodes and copies run on the GPU while the host goes on.
pub(crate) struct DecodeSession<C> {
    device: Arc<VideoDevice>,
    shape: SessionShape,
    limits: DecodeLimits,
    decodes: SubmissionRing,
    copies: FrameReadback,
    /// The last copy out of each slot, as `copies` counts them.
    copied_from: Vec<u64>,
    session: VideoSession,
    images: DecodeImages,
    /// One for each decode that may be running, by its entry in `decodes`.
    bitstreams: Vec<GpuBuffer>,
    /// Which of `bitstreams` was filled last.
    uploaded: usize,
    /// The session was reset and the DPB images laid out.
    started: bool,
    /// Last: images and buffers were created pointing into it.
    profile: VideoProfile<C>,
}

impl<C> DecodeSession<C> {
    /// A session of `shape` for `profile`, whose limits are `limits`.
    pub(crate) fn new(
        device: &Arc<VideoDevice>,
        profile: VideoProfile<C>,
        limits: DecodeLimits,
        shape: SessionShape,
    ) -> Result<Self, GpuError> {
        limits.check_extent(shape.extent)?;
        let session = new_session(device, &profile, &limits, &shape)?;
        let images = DecodeImages::new(
            device,
            shape.format,
            shape.extent,
            shape.slot_count,
            limits.output,
            profile.list(),
        )?;
        let mut bitstreams = Vec::with_capacity(RING_SIZE);
        for _ in 0..RING_SIZE {
            bitstreams.push(GpuBuffer::new_mapped(
                device,
                FIRST_BITSTREAM_SIZE,
                vk::BufferUsageFlags::VIDEO_DECODE_SRC_KHR,
                Some(profile.list()),
            )?);
        }
        Ok(Self {
            device: Arc::clone(device),
            copied_from: vec![0; shape.slot_count],
            shape,
            limits,
            session,
            images,
            bitstreams,
            uploaded: 0,
            decodes: SubmissionRing::new(device, device.decode_queue()?, RING_SIZE)?,
            copies: FrameReadback::new(device)?,
            started: false,
            profile,
        })
    }

    pub(crate) fn device(&self) -> &Arc<VideoDevice> {
        &self.device
    }

    pub(crate) fn session(&self) -> &VideoSession {
        &self.session
    }

    pub(crate) fn shape(&self) -> &SessionShape {
        &self.shape
    }

    pub(crate) fn images(&self) -> &DecodeImages {
        &self.images
    }

    /// How many references a picture may use.
    pub(crate) fn max_active_references(&self) -> u32 {
        self.limits.capabilities.max_active_reference_pictures
    }

    pub(crate) fn check_slot(&self, slot: DpbSlot) -> Result<(), GpuError> {
        if usize::from(slot.0) < self.shape.slot_count {
            Ok(())
        } else {
            Err(GpuError::InvalidPicture(format!(
                "DPB slot {} of {}",
                slot.0, self.shape.slot_count
            )))
        }
    }

    /// Copies the slices into a bitstream buffer that no decode uses
    /// (growing it when needed) and returns the range to decode, padded to the device's
    /// size alignment.
    pub(crate) fn upload(&mut self, data: &[u8]) -> Result<vk::DeviceSize, GpuError> {
        let alignment = self.limits.capabilities.min_bitstream_buffer_size_alignment;
        let alignment = usize::try_from(alignment).unwrap_or(1).max(1);
        let range = data.len().div_ceil(alignment) * alignment;
        self.uploaded = self.decodes.wait_for_entry()?;
        let bitstream = &mut self.bitstreams[self.uploaded];
        if range > bitstream.size() {
            *bitstream = GpuBuffer::new_mapped(
                &self.device,
                range.next_power_of_two(),
                vk::BufferUsageFlags::VIDEO_DECODE_SRC_KHR,
                Some(self.profile.list()),
            )?;
        }
        // SAFETY: only decodes of this ring entry read the buffer, and the
        // last one was waited for above.
        let bytes = unsafe { bitstream.bytes_mut() };
        bytes[..data.len()].copy_from_slice(data);
        bytes[data.len()..range].fill(0);
        Ok(range as vk::DeviceSize)
    }

    /// Starts decoding the uploaded bitstream (`range` bytes) as `command`
    /// says.
    pub(crate) fn decode(
        &mut self,
        command: &DecodeCommand<'_>,
        range: vk::DeviceSize,
    ) -> Result<(), GpuError> {
        let command_buffer = self.decodes.begin()?;
        self.record_decode(command_buffer, command, range);
        let copies = WaitFor {
            semaphore: self.copies.done(),
            value: self.copies_to_wait_for(command),
        };
        self.decodes.submit(copies)?;
        self.started = true;
        Ok(())
    }

    /// The last copy that has to be done before `command` may run: those out
    /// of the slot it writes, and out of its references when they are the
    /// output pictures, because a copy changes their layout for a while.
    fn copies_to_wait_for(&self, command: &DecodeCommand<'_>) -> u64 {
        let mut last = self.copied_from[usize::from(command.slot.0)];
        if !self.images.has_separate_outputs() {
            for slot in command.begin_slots {
                // The picture's own slot is listed as -1.
                if let Ok(index) = usize::try_from(slot.slot_index) {
                    last = last.max(self.copied_from[index]);
                }
            }
        }
        last
    }

    /// Waits until no decode is running, so that what they use can be
    /// destroyed.
    pub(crate) fn wait_for_decodes(&self) -> Result<(), GpuError> {
        self.decodes.wait_for_all()
    }

    /// Starts copying the picture decoded into `slot` to the host.
    pub(crate) fn start_readback(&mut self, slot: DpbSlot) -> Result<PendingFrame, GpuError> {
        self.start_copy(slot, FrameReadback::start)
    }

    /// Starts copying the picture decoded into `slot` to memory from `queue`.
    pub(crate) fn copy_on_gpu(
        &mut self,
        slot: DpbSlot,
        queue: &ComputeQueue,
    ) -> Result<GpuPicture, GpuError> {
        self.start_copy(slot, |copies, source, decodes| {
            copies.start_on_gpu(source, decodes, queue)
        })
    }

    fn start_copy<P>(
        &mut self,
        slot: DpbSlot,
        start: impl FnOnce(&mut FrameReadback, &PictureSource, WaitFor<'_>) -> Result<P, GpuError>,
    ) -> Result<P, GpuError> {
        self.check_slot(slot)?;
        let (image, layout) = self.images.output(slot);
        let source = PictureSource {
            image: image.image(),
            layout,
            extent: self.shape.extent,
            format: self.shape.format,
        };
        // All decodes so far, not only the picture's own: a later one may use
        // it as a reference, and the copy changes its layout.
        let decodes = WaitFor {
            semaphore: self.decodes.done(),
            value: self.decodes.done().promised(),
        };
        let frame = start(&mut self.copies, &source, decodes)?;
        self.copied_from[usize::from(slot.0)] = self.copies.done().promised();
        Ok(frame)
    }

    fn record_decode(
        &self,
        command_buffer: vk::CommandBuffer,
        command: &DecodeCommand<'_>,
        range: vk::DeviceSize,
    ) {
        use vulkanalia::vk::DeviceV1_3;
        use vulkanalia::vk::HasBuilder;
        use vulkanalia::vk::KhrVideoDecodeQueueExtensionDeviceCommands;
        use vulkanalia::vk::KhrVideoQueueExtensionDeviceCommands;

        let barriers = self.decode_barriers(command.slot);
        let earlier_decodes = [vk::MemoryBarrier2 {
            src_stage_mask: DECODING.stage,
            src_access_mask: DECODING.access,
            dst_stage_mask: DECODING.stage,
            dst_access_mask: DECODING.access,
            ..Default::default()
        }];
        let begin = vk::VideoBeginCodingInfoKHR {
            video_session: self.session.session(),
            video_session_parameters: command.parameters,
            reference_slot_count: u32::try_from(command.begin_slots.len())
                .expect("at most 17 slots"),
            reference_slots: command.begin_slots.as_ptr(),
            ..Default::default()
        };
        let reset =
            vk::VideoCodingControlInfoKHR::builder().flags(vk::VideoCodingControlFlagsKHR::RESET);
        let decode = vk::VideoDecodeInfoKHR {
            src_buffer: self.bitstreams[self.uploaded].buffer(),
            src_buffer_offset: 0,
            src_buffer_range: range,
            ..command.decode
        };
        let raw = self.device.device();
        // SAFETY: the buffer is recording on the decode queue; the
        // structures `command` points to outlive these calls; slot indexes
        // are below the session's slot count; the barriers lay the images
        // out for video decode and finish writing the references first.
        unsafe {
            raw.cmd_pipeline_barrier2(
                command_buffer,
                &vk::DependencyInfo::builder()
                    .memory_barriers(&earlier_decodes)
                    .image_memory_barriers(&barriers),
            );
            raw.cmd_begin_video_coding_khr(command_buffer, &begin);
            if !self.started {
                raw.cmd_control_video_coding_khr(command_buffer, &reset);
            }
            raw.cmd_decode_video_khr(command_buffer, &decode);
            raw.cmd_end_video_coding_khr(command_buffer, &vk::VideoEndCodingInfoKHR::default());
        }
    }

    /// The DPB images laid out on first use, and the output image of
    /// `slot` (whose old contents were copied or are not wanted).
    fn decode_barriers(&self, slot: DpbSlot) -> Vec<vk::ImageMemoryBarrier2> {
        let mut barriers = Vec::new();
        if !self.started {
            let change = LayoutChange {
                old: vk::ImageLayout::UNDEFINED,
                new: vk::ImageLayout::VIDEO_DECODE_DPB_KHR,
            };
            for image in self.images.all_dpb() {
                barriers.push(vulkan_barrier::layout(
                    image.image(),
                    change,
                    Scope::NONE,
                    DECODING,
                ));
            }
        }
        if self.images.has_separate_outputs() {
            let (output, layout) = self.images.output(slot);
            let change = LayoutChange {
                old: vk::ImageLayout::UNDEFINED,
                new: layout,
            };
            barriers.push(vulkan_barrier::layout(
                output.image(),
                change,
                // After the decode that last wrote it. The submission waits
                // for the copy out of it.
                DECODING,
                DECODING,
            ));
        }
        barriers
    }
}

impl<C> Drop for DecodeSession<C> {
    fn drop(&mut self) {
        // Decodes and copies wait for each other's semaphores, so both have to
        // finish before either goes. If a wait fails the device is lost and
        // runs nothing.
        let _ = self.decodes.wait_for_all();
        let _ = self.copies.wait_for_all();
    }
}

/// `extent`, unless it is odd: Vulkan's 4:2:0 images have even sizes
/// (VUID-VkImageCreateInfo-format-04712), and AV1 and VP9 allow odd ones.
/// Other decoders handle such video.
pub(crate) fn even_extent(extent: vk::Extent2D, codec: &str) -> Result<vk::Extent2D, GpuError> {
    if extent.width % 2 == 1 || extent.height % 2 == 1 {
        return Err(GpuError::NotSupported(format!(
            "{codec} at the odd size {}x{}",
            extent.width, extent.height
        )));
    }
    Ok(extent)
}

/// Fails unless there are slices and each offset lies inside
/// `bitstream`.
pub(crate) fn check_slices(bitstream: &[u8], offsets: &[u32]) -> Result<(), GpuError> {
    if offsets.is_empty() {
        return Err(GpuError::InvalidPicture("no slices".to_owned()));
    }
    for offset in offsets {
        if usize::try_from(*offset).map_or(true, |offset| offset >= bitstream.len()) {
            return Err(GpuError::InvalidPicture(format!(
                "slice offset {offset} past the {} bitstream bytes",
                bitstream.len()
            )));
        }
    }
    Ok(())
}

/// A session of `shape`, if the profile allows.
fn new_session<C>(
    device: &Arc<VideoDevice>,
    profile: &VideoProfile<C>,
    limits: &DecodeLimits,
    shape: &SessionShape,
) -> Result<VideoSession, GpuError> {
    use vulkanalia::vk::HasBuilder;

    let capabilities = &limits.capabilities;
    let slots = u32::try_from(shape.slot_count).unwrap_or(u32::MAX);
    if slots > capabilities.max_dpb_slots {
        return Err(GpuError::NotSupported(format!(
            "{} DPB slots (the device has {})",
            shape.slot_count, capabilities.max_dpb_slots
        )));
    }
    let separate = vk::VideoCapabilityFlagsKHR::SEPARATE_REFERENCE_IMAGES;
    if !capabilities.flags.contains(separate) {
        return Err(GpuError::NotSupported(
            "a DPB in one image array (no separate reference images)".to_owned(),
        ));
    }
    let active_references = slots
        .saturating_sub(1)
        .min(capabilities.max_active_reference_pictures);
    let format = shape.format.format();
    let info = vk::VideoSessionCreateInfoKHR::builder()
        .queue_family_index(device.decode_queue()?.family)
        .video_profile(profile.profile())
        .picture_format(format)
        .max_coded_extent(shape.extent)
        .reference_picture_format(format)
        .max_dpb_slots(slots)
        .max_active_reference_pictures(active_references)
        .std_header_version(&capabilities.std_header_version);
    VideoSession::new(device, &info)
}

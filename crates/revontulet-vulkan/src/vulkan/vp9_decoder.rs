//! `Vp9Decoder`: decodes the frames `Vp9Stream` hands out on the GPU's
//! video decode queue and reads output frames back.

use std::sync::Arc;

use vulkanalia::vk;

use crate::codec_profile::CodecProfile;
use crate::decoded_frame::DecodedFrame;
use crate::dpb_slot::DpbSlot;
use crate::gpu_error::GpuError;
use crate::vp9::FrameHeader;
use crate::vp9::FrameKind;
use crate::vp9::Vp9Picture;
use crate::vulkan::compute_queue::ComputeQueue;
use crate::vulkan::decode_limits::DecodeLimits;
use crate::vulkan::decode_session;
use crate::vulkan::decode_session::DecodeCommand;
use crate::vulkan::decode_session::DecodeSession;
use crate::vulkan::decode_session::SessionShape;
use crate::vulkan::driver_quirks;
use crate::vulkan::frame_readback::GpuPicture;
use crate::vulkan::frame_readback::PendingFrame;
use crate::vulkan::picture_format::PictureFormat;
use crate::vulkan::video_device::VideoDevice;
use crate::vulkan::video_profile::VideoProfile;
use crate::vulkan::vp9_decode_info::Vp9DecodeInfo;

/// VP9 frames of one size and bit depth (from a key frame on) decoding
/// on a `VideoDevice`. Decoding runs on the GPU while the host
/// goes on. The session
/// keeps the probability contexts, segment map and motion vectors frames
/// pass on, so frames go through one decoder in decode order.
pub struct Vp9Decoder {
    session: DecodeSession<vk::VideoDecodeVP9ProfileInfoKHR>,
}

impl Vp9Decoder {
    /// A decoder for frames of the key frame `picture`'s size and depth, with
    /// `slot_count` DPB slots (`Vp9Stream::slot_count`).
    ///
    /// # Errors
    /// The device cannot decode this profile, size, depth or DPB (or its
    /// driver is known to decode it wrong), or a Vulkan call fails.
    pub fn new(
        device: &Arc<VideoDevice>,
        picture: &Vp9Picture,
        slot_count: usize,
    ) -> Result<Self, GpuError> {
        if picture.header.kind != FrameKind::Key {
            // A new decoder holds no references; a frame of a new size
            // after a key frame predicts from scaled ones.
            return Err(GpuError::NotSupported(
                "a VP9 decoder starting at a frame other than a key frame".to_owned(),
            ));
        }
        let format = format(&picture.header)?;
        let codec_profile = match format {
            PictureFormat::Nv12 => CodecProfile::Vp9Profile0,
            PictureFormat::P010 => CodecProfile::Vp9Profile2,
        };
        driver_quirks::check(device, codec_profile)?;
        device.check_codec(vk::VideoCodecOperationFlagsKHR::DECODE_VP9)?;
        let profile = VideoProfile::vp9_decode(format);
        let mut codec = vk::VideoDecodeVP9CapabilitiesKHR::default();
        let limits = DecodeLimits::query(device, &profile, &mut codec, format)?;
        let shape = SessionShape {
            format,
            extent: decode_session::even_extent(extent(&picture.header), "VP9")?,
            slot_count,
        };
        Ok(Self {
            session: DecodeSession::new(device, profile, limits, shape)?,
        })
    }

    /// Whether `picture` (with the stream's `slot_count`) can be decoded
    /// by this decoder, or needs a new one (made at a key frame).
    #[must_use]
    pub fn fits(&self, picture: &Vp9Picture, slot_count: usize) -> bool {
        let shape = self.session.shape();
        extent(&picture.header) == shape.extent
            && slot_count == shape.slot_count
            && format(&picture.header).is_ok_and(|format| format == shape.format)
    }

    /// Starts decoding `picture` into its DPB slot (and output image).
    ///
    /// # Errors
    /// The frame does not fit this decoder (slots, references, headers,
    /// size), or a Vulkan call fails.
    pub fn decode(&mut self, picture: &Vp9Picture) -> Result<(), GpuError> {
        use vulkanalia::vk::Handle;

        self.check(picture)?;
        let range = self.session.upload(&picture.bitstream)?;
        let info = Vp9DecodeInfo::new(picture, self.session.images(), self.session.shape().extent);
        let command = DecodeCommand {
            // VP9 has no parameters object.
            parameters: vk::VideoSessionParametersKHR::null(),
            begin_slots: info.begin_slots(),
            decode: info.decode_info(),
            slot: picture.slot,
        };
        self.session.decode(&command, range)
    }

    /// Starts copying the picture decoded into `slot` to the host. The slot may
    /// be decoded into again at once.
    ///
    /// # Errors
    /// The slot does not exist, or a Vulkan call fails.
    pub fn start_readback(&mut self, slot: DpbSlot) -> Result<PendingFrame, GpuError> {
        self.session.start_readback(slot)
    }

    /// Starts copying the picture decoded into `slot` to memory from `queue`,
    /// for shaders. The slot may be decoded into again at once.
    ///
    /// # Errors
    /// The slot does not exist, `queue` is of another device, or a Vulkan call
    /// fails.
    pub fn copy_on_gpu(
        &mut self,
        slot: DpbSlot,
        queue: &ComputeQueue,
    ) -> Result<GpuPicture, GpuError> {
        self.session.copy_on_gpu(slot, queue)
    }

    /// Copies the picture decoded into `slot` to the host and waits: NV12 for
    /// an 8-bit stream, P010 for a 10-bit one.
    ///
    /// # Errors
    /// The same as for [`start_readback`](Self::start_readback).
    pub fn read_output(&mut self, slot: DpbSlot) -> Result<DecodedFrame, GpuError> {
        self.start_readback(slot)?.to_decoded()
    }

    /// What `Vp9Stream` guarantees, checked because a frame's fields are
    /// public and go to the driver unchecked otherwise, and what this
    /// decoder does not do yet.
    fn check(&self, picture: &Vp9Picture) -> Result<(), GpuError> {
        let invalid = |message: String| Err(GpuError::InvalidPicture(message));
        self.session.check_slot(picture.slot)?;
        for slot in &picture.references {
            self.session.check_slot(*slot)?;
            if *slot == picture.slot {
                return invalid("a reference in the frame's own slot".to_owned());
            }
        }
        let most = self.session.max_active_references();
        if u32::try_from(picture.references.len()).map_or(true, |count| count > most) {
            return invalid(format!(
                "{} references (at most {most})",
                picture.references.len()
            ));
        }
        for slot in picture.reference_slots.iter().flatten() {
            if !picture.references.contains(slot) {
                return invalid(format!("slot {} named but not a reference", slot.0));
            }
        }
        let header = &picture.header;
        let headers =
            u64::from(header.uncompressed_header_size) + u64::from(header.compressed_header_size);
        if headers >= u64::try_from(picture.bitstream.len()).unwrap_or(u64::MAX) {
            return invalid(format!("headers of {headers} bytes leave no tiles"));
        }
        if extent(header) != self.session.shape().extent {
            // Inter frames of another size predict from scaled references.
            return Err(GpuError::NotSupported(format!(
                "a VP9 frame of {}x{} in a {}x{} decoder",
                header.width,
                header.height,
                self.session.shape().extent.width,
                self.session.shape().extent.height
            )));
        }
        Ok(())
    }
}

/// The picture format of a 4:2:0 frame.
fn format(header: &FrameHeader) -> Result<PictureFormat, GpuError> {
    let colour = &header.colour;
    if !(colour.subsampling_x && colour.subsampling_y) {
        return Err(GpuError::NotSupported(
            "VP9 chroma other than 4:2:0".to_owned(),
        ));
    }
    PictureFormat::from_bit_depth(colour.bit_depth)
        .ok_or_else(|| GpuError::NotSupported(format!("VP9 at {} bits", colour.bit_depth)))
}

/// The frame's size.
fn extent(header: &FrameHeader) -> vk::Extent2D {
    vk::Extent2D {
        width: header.width,
        height: header.height,
    }
}

//! `Av1Decoder`: decodes the frames `Av1Stream` hands out on the GPU's
//! video decode queue and reads output frames back.

use std::rc::Rc;
use std::sync::Arc;

use cros_codecs::codec::av1::parser::SequenceHeaderObu;
use vulkanalia::vk;

use crate::av1::Av1Picture;
use crate::codec_profile::CodecProfile;
use crate::decoded_frame::DecodedFrame;
use crate::dpb_slot::DpbSlot;
use crate::gpu_error::GpuError;
use crate::vulkan::av1_decode_info::Av1DecodeInfo;
use crate::vulkan::av1_session_parameters::Av1SessionParameters;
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
use crate::vulkan::std_av1_sequence;
use crate::vulkan::std_av1_sequence::StdAv1Sequence;
use crate::vulkan::video_device::VideoDevice;
use crate::vulkan::video_profile::VideoProfile;

/// One AV1 sequence (a maximum frame size and bit depth) decoding on a
/// `VideoDevice`. Decoding runs on the GPU while the host
/// goes on.
pub struct Av1Decoder {
    /// Before `session`: parameters are destroyed first.
    parameters: Option<Av1SessionParameters>,
    session: DecodeSession<vk::VideoDecodeAV1ProfileInfoKHR>,
    /// The sequence header `parameters` holds.
    sequence: Option<Rc<SequenceHeaderObu>>,
}

impl Av1Decoder {
    /// A decoder for the sequence of `picture`, with `slot_count` DPB
    /// slots (`Av1Stream::slot_count`).
    ///
    /// # Errors
    /// The device cannot decode this size, depth or DPB, or a Vulkan call
    /// fails.
    pub fn new(
        device: &Arc<VideoDevice>,
        picture: &Av1Picture,
        slot_count: usize,
    ) -> Result<Self, GpuError> {
        let sequence = picture.sequence();
        let format = format(sequence)?;
        let profile = VideoProfile::av1_decode(format);
        let codec_profile = match format {
            PictureFormat::Nv12 => CodecProfile::Av1Main,
            PictureFormat::P010 => CodecProfile::Av1Main10,
        };
        driver_quirks::check(device, codec_profile)?;
        device.check_codec(vk::VideoCodecOperationFlagsKHR::DECODE_AV1)?;
        let mut codec = vk::VideoDecodeAV1CapabilitiesKHR::default();
        let limits = DecodeLimits::query(device, &profile, &mut codec, format)?;
        let shape = SessionShape {
            format,
            extent: decode_session::even_extent(maximum_extent(sequence), "AV1")?,
            slot_count,
        };
        Ok(Self {
            parameters: None,
            session: DecodeSession::new(device, profile, limits, shape)?,
            sequence: None,
        })
    }

    /// Whether `picture` (with the stream's `slot_count`) can be decoded
    /// by this decoder, or needs a new one.
    #[must_use]
    pub fn fits(&self, picture: &Av1Picture, slot_count: usize) -> bool {
        let sequence = picture.sequence();
        let shape = self.session.shape();
        maximum_extent(sequence) == shape.extent
            && slot_count == shape.slot_count
            && format(sequence).is_ok_and(|format| format == shape.format)
    }

    /// Starts decoding `picture` into its DPB slot (and output image).
    ///
    /// # Errors
    /// The frame does not fit this decoder (slots, references, tiles,
    /// size), or a Vulkan call fails.
    pub fn decode(&mut self, picture: &Av1Picture) -> Result<(), GpuError> {
        self.check(picture)?;
        let parameters = self.update_parameters(picture)?;
        let range = self.session.upload(&picture.bitstream)?;
        let info = Av1DecodeInfo::new(picture, self.session.images(), self.session.shape().extent);
        let command = DecodeCommand {
            parameters,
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

    /// What `Av1Stream` guarantees, checked because a frame's fields are
    /// public and go to the driver unchecked otherwise, and what this
    /// decoder does not do yet.
    fn check(&self, picture: &Av1Picture) -> Result<(), GpuError> {
        let invalid = |message: String| Err(GpuError::InvalidPicture(message));
        self.session.check_slot(picture.slot)?;
        for reference in &picture.references {
            self.session.check_slot(reference.slot)?;
            if reference.slot == picture.slot {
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
            if !picture
                .references
                .iter()
                .any(|reference| reference.slot == *slot)
            {
                return invalid(format!("slot {} named but not a reference", slot.0));
            }
        }
        if picture.tiles.is_empty() {
            return invalid("a frame without tiles".to_owned());
        }
        let length = u64::try_from(picture.bitstream.len()).unwrap_or(u64::MAX);
        for tile in &picture.tiles {
            if u64::from(tile.offset) + u64::from(tile.size) > length {
                return invalid(format!("a tile at {} past the data", tile.offset));
            }
        }
        if picture.sequence().frame_id_numbers_present_flag {
            // `expectedFrameId` is not followed.
            return Err(GpuError::NotSupported("AV1 frame id numbers".to_owned()));
        }
        let header = picture.header();
        if header.use_superres {
            return Err(GpuError::NotSupported("AV1 superres".to_owned()));
        }
        let extent = self.session.shape().extent;
        if (header.frame_width, header.frame_height) != (extent.width, extent.height) {
            return Err(GpuError::NotSupported(format!(
                "an AV1 frame of {}x{} in a {}x{} sequence",
                header.frame_width, header.frame_height, extent.width, extent.height
            )));
        }
        Ok(())
    }

    /// Makes sure the parameters object holds the frame's sequence header;
    /// a new header means a new object. Returns the object's handle.
    fn update_parameters(
        &mut self,
        picture: &Av1Picture,
    ) -> Result<vk::VideoSessionParametersKHR, GpuError> {
        let known = self
            .sequence
            .as_ref()
            .is_some_and(|known| **known == *picture.sequence);
        if known && let Some(parameters) = &self.parameters {
            return Ok(parameters.handle());
        }
        // The old object goes first, once no decode uses it.
        self.session.wait_for_decodes()?;
        self.parameters = None;
        let parameters = Av1SessionParameters::new(
            self.session.device(),
            self.session.session(),
            &StdAv1Sequence::new(&picture.sequence),
        )?;
        self.sequence = Some(Rc::clone(&picture.sequence));
        Ok(self.parameters.insert(parameters).handle())
    }
}

impl Drop for Av1Decoder {
    fn drop(&mut self) {
        // Running decodes use `parameters`, which goes before the session. If
        // the wait fails the device is lost and runs nothing.
        let _ = self.session.wait_for_decodes();
    }
}

/// The picture format of a Main profile sequence.
fn format(sequence: &SequenceHeaderObu) -> Result<PictureFormat, GpuError> {
    let depth = std_av1_sequence::bit_depth(sequence);
    PictureFormat::from_bit_depth(depth)
        .ok_or_else(|| GpuError::NotSupported(format!("AV1 at {depth} bits")))
}

/// The sequence's largest frame size, which the session is made for.
fn maximum_extent(sequence: &SequenceHeaderObu) -> vk::Extent2D {
    vk::Extent2D {
        width: u32::from(sequence.max_frame_width_minus_1) + 1,
        height: u32::from(sequence.max_frame_height_minus_1) + 1,
    }
}

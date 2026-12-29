//! `FrameDecoder`: packets in, frames in display order out, for every codec.

use std::rc::Rc;
use std::sync::Arc;

use crate::av1;
use crate::av1::Av1Stream;
use crate::decode_error::DecodeError;
use crate::dpb_slot::DpbSlot;
use crate::gpu_error::GpuError;
use crate::h264;
use crate::h264::H264Stream;
use crate::hevc;
use crate::hevc::HevcStream;
use crate::picture_info::PictureInfo;
use crate::video_error::VideoError;
use crate::vp9;
use crate::vp9::Vp9Stream;
use crate::vulkan::Av1Decoder;
use crate::vulkan::ComputeQueue;
use crate::vulkan::GpuPicture;
use crate::vulkan::H264Decoder;
use crate::vulkan::HevcDecoder;
use crate::vulkan::PendingFrame;
use crate::vulkan::VideoDevice;
use crate::vulkan::Vp9Decoder;

/// A codec this crate decodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    H264,
    Hevc,
    Av1,
    Vp9,
}

/// A frame that comes next in display order.
pub struct OutputFrame {
    /// The timestamp of the packet that shows it.
    pub timestamp: u64,
    pub info: Rc<PictureInfo>,
    /// The video wants film grain added to it. It has none.
    pub has_film_grain: bool,
    /// `None` if it was not wanted.
    pub picture: Option<DecodedPicture>,
}

/// A decoded picture, which may still be in work.
pub enum DecodedPicture {
    /// On its way there.
    InMainMemory(PendingFrame),
    /// From a decoder made with [`FrameDecoder::on_gpu`].
    OnGpu(GpuPicture),
}

/// Decodes one video on the GPU. Several pictures are in work at a time, so
/// feeding packets rarely waits.
pub struct FrameDecoder {
    steps: Box<dyn DecodeSteps>,
}

impl FrameDecoder {
    /// A decoder that waits for its first packet. It copies the frames to main
    /// memory.
    #[must_use]
    pub fn new(device: &Arc<VideoDevice>, codec: Codec) -> Self {
        Self::with_target(Target::MainMemory(Arc::clone(device)), codec)
    }

    /// The same, but the frames stay on the GPU, for shaders that `queue` or
    /// any other queue of its device runs.
    #[must_use]
    pub fn on_gpu(queue: &Arc<ComputeQueue>, codec: Codec) -> Self {
        Self::with_target(Target::Gpu(Arc::clone(queue)), codec)
    }

    fn with_target(target: Target, codec: Codec) -> Self {
        Self {
            steps: match codec {
                Codec::H264 => Box::new(CodecSteps::<H264Stream>::new(target)),
                Codec::Hevc => Box::new(CodecSteps::<HevcStream>::new(target)),
                Codec::Av1 => Box::new(CodecSteps::<Av1Stream>::new(target)),
                Codec::Vp9 => Box::new(CodecSteps::<Vp9Stream>::new(target)),
            },
        }
    }

    /// Feeds a whole packet: Annex B for H.264 and HEVC, OBUs for AV1, a frame
    /// or superframe for VP9. Data without a picture, such as parameter sets,
    /// may come alone. `timestamp` comes back with the frame.
    ///
    /// # Errors
    /// The data is broken or not supported. Only [`restart`](Self::restart)
    /// helps then.
    pub fn push(&mut self, timestamp: u64, data: &[u8]) -> Result<(), VideoError> {
        self.steps.push(timestamp, data)
    }

    /// Ends the video, so that the last frames come out.
    ///
    /// # Errors
    /// The same as for [`push`](Self::push).
    pub fn finish(&mut self) -> Result<(), VideoError> {
        self.steps.finish()
    }

    /// Decodes until the next frame comes out; `None` if that takes another
    /// packet. Frames that `is_wanted` turns down by their timestamp are
    /// decoded but not copied out of the decoder.
    ///
    /// # Errors
    /// The GPU cannot decode the video, or failed.
    pub fn next_frame(
        &mut self,
        is_wanted: &dyn Fn(u64) -> bool,
    ) -> Result<Option<OutputFrame>, VideoError> {
        self.steps.next_frame(is_wanted)
    }

    /// Forgets the video so far. The next packet has to be one that decoding
    /// can start at, after the parameter sets. Memory on the GPU is kept.
    pub fn restart(&mut self) {
        self.steps.restart();
    }
}

/// Where a decoder leaves its frames.
enum Target {
    MainMemory(Arc<VideoDevice>),
    /// In memory of this queue.
    Gpu(Arc<ComputeQueue>),
}

impl Target {
    fn device(&self) -> &Arc<VideoDevice> {
        match self {
            Self::MainMemory(device) => device,
            Self::Gpu(queue) => queue.device(),
        }
    }
}

/// [`FrameDecoder`] for one codec.
trait DecodeSteps {
    fn push(&mut self, timestamp: u64, data: &[u8]) -> Result<(), VideoError>;
    fn finish(&mut self) -> Result<(), VideoError>;
    fn next_frame(
        &mut self,
        is_wanted: &dyn Fn(u64) -> bool,
    ) -> Result<Option<OutputFrame>, VideoError>;
    fn restart(&mut self);
}

/// What a stream asks for next, in the same terms for every codec.
enum Step<P> {
    Decode(P),
    Output {
        slot: DpbSlot,
        timestamp: u64,
        has_film_grain: bool,
    },
}

/// The slots a picture needs.
struct SlotUse {
    /// It is decoded into this one.
    target: DpbSlot,
    /// It may predict from these.
    references: Vec<DpbSlot>,
    /// How many its sequence needs in all.
    count: usize,
}

/// A picture that `decoder` has decoded into a slot.
#[derive(Clone)]
struct DecodedSlot {
    info: Rc<PictureInfo>,
    wants_film_grain: bool,
}

/// The stream state of a codec, and the decoder that goes with it.
trait CodecStream: Default {
    type Picture;
    type Decoder;

    fn push(&mut self, timestamp: u64, data: &[u8]) -> Result<(), DecodeError>;
    fn finish(&mut self) -> Result<(), DecodeError>;
    fn next_step(&mut self) -> Option<Step<Self::Picture>>;

    fn slots(&self, picture: &Self::Picture) -> SlotUse;
    fn wants_film_grain(_picture: &Self::Picture) -> bool {
        false
    }
    fn describe(picture: &Self::Picture) -> PictureInfo;

    fn new_decoder(
        device: &Arc<VideoDevice>,
        picture: &Self::Picture,
        slot_count: usize,
    ) -> Result<Self::Decoder, GpuError>;
    fn fits(decoder: &Self::Decoder, picture: &Self::Picture, slot_count: usize) -> bool;
    fn decode(decoder: &mut Self::Decoder, picture: &Self::Picture) -> Result<(), GpuError>;
    fn start_readback(decoder: &mut Self::Decoder, slot: DpbSlot)
    -> Result<PendingFrame, GpuError>;
    fn copy_on_gpu(
        decoder: &mut Self::Decoder,
        slot: DpbSlot,
        queue: &ComputeQueue,
    ) -> Result<GpuPicture, GpuError>;
}

struct CodecSteps<S: CodecStream> {
    target: Target,
    stream: S,
    decoder: Option<S::Decoder>,
    /// What `decoder` holds in each slot. Only these may be used.
    slots: Vec<Option<DecodedSlot>>,
}

impl<S: CodecStream> CodecSteps<S> {
    fn new(target: Target) -> Self {
        Self {
            target,
            stream: S::default(),
            decoder: None,
            slots: Vec::new(),
        }
    }
}

impl<S: CodecStream> DecodeSteps for CodecSteps<S> {
    fn push(&mut self, timestamp: u64, data: &[u8]) -> Result<(), VideoError> {
        Ok(self.stream.push(timestamp, data)?)
    }

    fn finish(&mut self) -> Result<(), VideoError> {
        Ok(self.stream.finish()?)
    }

    fn next_frame(
        &mut self,
        is_wanted: &dyn Fn(u64) -> bool,
    ) -> Result<Option<OutputFrame>, VideoError> {
        while let Some(step) = self.stream.next_step() {
            match step {
                Step::Decode(picture) => self.decode(&picture)?,
                Step::Output {
                    slot,
                    timestamp,
                    has_film_grain,
                } => return self.output(slot, timestamp, has_film_grain, is_wanted),
            }
        }
        Ok(None)
    }

    fn restart(&mut self) {
        self.stream = S::default();
        self.slots.clear();
    }
}

impl<S: CodecStream> CodecSteps<S> {
    fn decode(&mut self, picture: &S::Picture) -> Result<(), VideoError> {
        let SlotUse {
            target,
            references,
            count,
        } = self.stream.slots(picture);
        let decoder = match self.decoder.take() {
            Some(decoder) if S::fits(&decoder, picture, count) => decoder,
            // The old decoder goes before the new one takes memory, and its
            // pictures with it. A sound video has no more use for them.
            old => {
                drop(old);
                self.slots.clear();
                S::new_decoder(self.target.device(), picture, count)?
            }
        };
        let is_empty = |slot: &DpbSlot| {
            let slot = self.slots.get(usize::from(slot.0));
            slot.is_none_or(Option::is_none)
        };
        if references.iter().any(is_empty) {
            let reason = "a picture predicts from one of another sequence";
            return Err(DecodeError::InvalidStream(reason.to_owned()).into());
        }
        S::decode(self.decoder.insert(decoder), picture)?;
        let index = usize::from(target.0);
        if index >= self.slots.len() {
            self.slots.resize(index + 1, None);
        }
        self.slots[index] = Some(DecodedSlot {
            info: Rc::new(S::describe(picture)),
            wants_film_grain: S::wants_film_grain(picture),
        });
        Ok(())
    }

    fn output(
        &mut self,
        slot: DpbSlot,
        timestamp: u64,
        has_film_grain: bool,
        is_wanted: &dyn Fn(u64) -> bool,
    ) -> Result<Option<OutputFrame>, VideoError> {
        let decoded = self.slots.get(usize::from(slot.0)).cloned().flatten();
        let (Some(decoded), Some(decoder)) = (decoded, &mut self.decoder) else {
            return Err(DecodeError::InvalidStream("an empty slot is shown".to_owned()).into());
        };
        let picture = if is_wanted(timestamp) {
            Some(match &self.target {
                Target::MainMemory(_) => {
                    DecodedPicture::InMainMemory(S::start_readback(decoder, slot)?)
                }
                Target::Gpu(queue) => DecodedPicture::OnGpu(S::copy_on_gpu(decoder, slot, queue)?),
            })
        } else {
            None
        };
        Ok(Some(OutputFrame {
            timestamp,
            info: decoded.info,
            has_film_grain: has_film_grain || decoded.wants_film_grain,
            picture,
        }))
    }
}

impl CodecStream for H264Stream {
    type Picture = h264::H264Picture;
    type Decoder = H264Decoder;

    fn push(&mut self, timestamp: u64, data: &[u8]) -> Result<(), DecodeError> {
        self.push(timestamp, data)
    }

    fn finish(&mut self) -> Result<(), DecodeError> {
        self.finish()
    }

    fn next_step(&mut self) -> Option<Step<Self::Picture>> {
        Some(match self.next_event()? {
            h264::StreamEvent::Decode(picture) => Step::Decode(picture),
            h264::StreamEvent::Output {
                slot, timestamp, ..
            } => Step::Output {
                slot,
                timestamp,
                has_film_grain: false,
            },
        })
    }

    fn slots(&self, picture: &Self::Picture) -> SlotUse {
        let references = picture.references.iter();
        SlotUse {
            target: picture.slot,
            references: references.map(|reference| reference.slot).collect(),
            count: picture.slot_count,
        }
    }

    fn wants_film_grain(picture: &Self::Picture) -> bool {
        picture.wants_film_grain
    }

    fn describe(picture: &Self::Picture) -> PictureInfo {
        PictureInfo::from_h264(picture.sps(), picture.hdr)
    }

    fn new_decoder(
        device: &Arc<VideoDevice>,
        picture: &Self::Picture,
        slot_count: usize,
    ) -> Result<H264Decoder, GpuError> {
        H264Decoder::new(device, picture, slot_count)
    }

    fn fits(decoder: &H264Decoder, picture: &Self::Picture, slot_count: usize) -> bool {
        decoder.fits(picture, slot_count)
    }

    fn decode(decoder: &mut H264Decoder, picture: &Self::Picture) -> Result<(), GpuError> {
        decoder.decode(picture)
    }

    fn start_readback(decoder: &mut H264Decoder, slot: DpbSlot) -> Result<PendingFrame, GpuError> {
        decoder.start_readback(slot)
    }

    fn copy_on_gpu(
        decoder: &mut H264Decoder,
        slot: DpbSlot,
        queue: &ComputeQueue,
    ) -> Result<GpuPicture, GpuError> {
        decoder.copy_on_gpu(slot, queue)
    }
}

impl CodecStream for HevcStream {
    type Picture = Box<hevc::HevcPicture>;
    type Decoder = HevcDecoder;

    fn push(&mut self, timestamp: u64, data: &[u8]) -> Result<(), DecodeError> {
        self.push(timestamp, data)
    }

    fn finish(&mut self) -> Result<(), DecodeError> {
        self.finish()
    }

    fn next_step(&mut self) -> Option<Step<Self::Picture>> {
        Some(match self.next_event()? {
            hevc::StreamEvent::Decode(picture) => Step::Decode(picture),
            hevc::StreamEvent::Output {
                slot, timestamp, ..
            } => Step::Output {
                slot,
                timestamp,
                has_film_grain: false,
            },
        })
    }

    fn slots(&self, picture: &Self::Picture) -> SlotUse {
        let references = picture.references.iter();
        SlotUse {
            target: picture.slot,
            references: references.map(|reference| reference.slot).collect(),
            count: picture.slot_count,
        }
    }

    fn wants_film_grain(picture: &Self::Picture) -> bool {
        picture.wants_film_grain
    }

    fn describe(picture: &Self::Picture) -> PictureInfo {
        PictureInfo::from_hevc(picture.sps(), picture.hdr)
    }

    fn new_decoder(
        device: &Arc<VideoDevice>,
        picture: &Self::Picture,
        slot_count: usize,
    ) -> Result<HevcDecoder, GpuError> {
        HevcDecoder::new(device, picture, slot_count)
    }

    fn fits(decoder: &HevcDecoder, picture: &Self::Picture, slot_count: usize) -> bool {
        decoder.fits(picture, slot_count)
    }

    fn decode(decoder: &mut HevcDecoder, picture: &Self::Picture) -> Result<(), GpuError> {
        decoder.decode(picture)
    }

    fn start_readback(decoder: &mut HevcDecoder, slot: DpbSlot) -> Result<PendingFrame, GpuError> {
        decoder.start_readback(slot)
    }

    fn copy_on_gpu(
        decoder: &mut HevcDecoder,
        slot: DpbSlot,
        queue: &ComputeQueue,
    ) -> Result<GpuPicture, GpuError> {
        decoder.copy_on_gpu(slot, queue)
    }
}

impl CodecStream for Av1Stream {
    type Picture = Box<av1::Av1Picture>;
    type Decoder = Av1Decoder;

    fn push(&mut self, timestamp: u64, data: &[u8]) -> Result<(), DecodeError> {
        self.push(timestamp, data)
    }

    fn finish(&mut self) -> Result<(), DecodeError> {
        self.finish()
    }

    fn next_step(&mut self) -> Option<Step<Self::Picture>> {
        Some(match self.next_event()? {
            av1::StreamEvent::Decode(picture) => Step::Decode(picture),
            av1::StreamEvent::Output {
                slot,
                timestamp,
                has_film_grain,
                ..
            } => Step::Output {
                slot,
                timestamp,
                has_film_grain,
            },
        })
    }

    fn slots(&self, picture: &Self::Picture) -> SlotUse {
        let references = picture.references.iter();
        SlotUse {
            target: picture.slot,
            references: references.map(|reference| reference.slot).collect(),
            count: self.slot_count().unwrap_or(1),
        }
    }

    fn describe(picture: &Self::Picture) -> PictureInfo {
        PictureInfo::from_av1(picture.sequence(), picture.hdr)
    }

    fn new_decoder(
        device: &Arc<VideoDevice>,
        picture: &Self::Picture,
        slot_count: usize,
    ) -> Result<Av1Decoder, GpuError> {
        Av1Decoder::new(device, picture, slot_count)
    }

    fn fits(decoder: &Av1Decoder, picture: &Self::Picture, slot_count: usize) -> bool {
        decoder.fits(picture, slot_count)
    }

    fn decode(decoder: &mut Av1Decoder, picture: &Self::Picture) -> Result<(), GpuError> {
        decoder.decode(picture)
    }

    fn start_readback(decoder: &mut Av1Decoder, slot: DpbSlot) -> Result<PendingFrame, GpuError> {
        decoder.start_readback(slot)
    }

    fn copy_on_gpu(
        decoder: &mut Av1Decoder,
        slot: DpbSlot,
        queue: &ComputeQueue,
    ) -> Result<GpuPicture, GpuError> {
        decoder.copy_on_gpu(slot, queue)
    }
}

impl CodecStream for Vp9Stream {
    type Picture = Box<vp9::Vp9Picture>;
    type Decoder = Vp9Decoder;

    fn push(&mut self, timestamp: u64, data: &[u8]) -> Result<(), DecodeError> {
        self.push(timestamp, data)
    }

    fn finish(&mut self) -> Result<(), DecodeError> {
        self.finish()
    }

    fn next_step(&mut self) -> Option<Step<Self::Picture>> {
        Some(match self.next_event()? {
            vp9::StreamEvent::Decode(picture) => Step::Decode(picture),
            vp9::StreamEvent::Output {
                slot, timestamp, ..
            } => Step::Output {
                slot,
                timestamp,
                has_film_grain: false,
            },
        })
    }

    fn slots(&self, picture: &Self::Picture) -> SlotUse {
        SlotUse {
            target: picture.slot,
            references: picture.references.clone(),
            count: self.slot_count().unwrap_or(1),
        }
    }

    fn describe(picture: &Self::Picture) -> PictureInfo {
        PictureInfo::from_vp9(&picture.header)
    }

    fn new_decoder(
        device: &Arc<VideoDevice>,
        picture: &Self::Picture,
        slot_count: usize,
    ) -> Result<Vp9Decoder, GpuError> {
        Vp9Decoder::new(device, picture, slot_count)
    }

    fn fits(decoder: &Vp9Decoder, picture: &Self::Picture, slot_count: usize) -> bool {
        decoder.fits(picture, slot_count)
    }

    fn decode(decoder: &mut Vp9Decoder, picture: &Self::Picture) -> Result<(), GpuError> {
        decoder.decode(picture)
    }

    fn start_readback(decoder: &mut Vp9Decoder, slot: DpbSlot) -> Result<PendingFrame, GpuError> {
        decoder.start_readback(slot)
    }

    fn copy_on_gpu(
        decoder: &mut Vp9Decoder,
        slot: DpbSlot,
        queue: &ComputeQueue,
    ) -> Result<GpuPicture, GpuError> {
        decoder.copy_on_gpu(slot, queue)
    }
}

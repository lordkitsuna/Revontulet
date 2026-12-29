//! `CpuDecoder`: what the decoders of all codecs have in common.

use revontulet_api::FieldOrder;
use revontulet_demux::Codec;

use super::av1_decoder::Av1Decoder;
use super::cpu_picture::CpuPicture;
use super::ffv1_decoder::Ffv1Decoder;
use super::h264_decoder::H264Decoder;
use super::hevc_decoder::HevcDecoder;
use super::vp8_decoder::Vp8Decoder;
use super::vp9_decoder::Vp9Decoder;
use crate::FilmGrain;
use crate::video_packets::VideoPackets;

/// Decodes one video from a point where decoding can start.
///
/// Errors are reasons, in words. After one, only a new decoder helps.
pub(crate) trait CpuDecoder {
    /// Decodes a packet. Its number has to come back with the picture, so that
    /// a missing one never shifts the others.
    fn decode(
        &mut self,
        packet: CodedPacket<'_>,
        ready: &mut Vec<ReadyPicture>,
    ) -> Result<(), String>;

    /// Ends the video, so that the last pictures come out.
    fn finish(&mut self, _ready: &mut Vec<ReadyPicture>) -> Result<(), String> {
        Ok(())
    }

    /// How many more packets it may take until a picture comes out.
    fn delay(&self) -> usize {
        0
    }

    /// The frames did not come out in the order of their numbers, so none can
    /// be trusted.
    fn is_out_of_order(&self) -> bool {
        false
    }

    /// The field order of the picture decoded last.
    fn field_order(&self) -> FieldOrder {
        FieldOrder::Progressive
    }
}

/// A packet in the form that [`PacketFormat`] gives.
///
/// [`PacketFormat`]: crate::packet_format::PacketFormat
#[derive(Clone, Copy, Debug)]
pub(crate) struct CodedPacket<'data> {
    /// The frame it shows, if it shows one.
    pub(crate) number: Option<usize>,
    pub(crate) data: &'data [u8],
    /// The picture order count of its picture. H.264 only.
    pub(crate) picture_order: Option<i32>,
}

/// A picture, and the number of the frame it is.
#[derive(Debug)]
pub(crate) struct ReadyPicture {
    pub(crate) number: usize,
    pub(crate) picture: CpuPicture,
}

/// The name of the crate that decodes this codec, for messages.
pub(crate) fn name(codec: Codec) -> &'static str {
    match codec {
        Codec::H264 => "rust_h264",
        Codec::Hevc => "heifer-hevc-dec",
        Codec::Av1 => "heifer-av1-dec",
        Codec::Vp9 => "rusty_vp9",
        Codec::Vp8 => "vp8-decoder",
        Codec::Ffv1 => "oxideav-ffv1",
    }
}

/// A new decoder that has read the video's setup record.
pub(crate) fn open(
    source: &VideoPackets,
    film_grain: FilmGrain,
    threads: usize,
) -> Result<Box<dyn CpuDecoder>, String> {
    let header = source.format.header().unwrap_or_default();
    Ok(match source.track.codec {
        Codec::H264 => Box::new(H264Decoder::try_new(header, threads)?),
        Codec::Hevc => Box::new(HevcDecoder::try_new(header, threads)?),
        Codec::Av1 => Box::new(Av1Decoder::try_new(header, film_grain, threads)?),
        Codec::Vp9 => Box::new(Vp9Decoder::new()),
        Codec::Vp8 => Box::new(Vp8Decoder::new()),
        Codec::Ffv1 => Box::new(Ffv1Decoder::try_new(&source.track, threads)?),
    })
}

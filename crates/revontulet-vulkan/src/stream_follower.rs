//! `StreamFollower`: what a video says about its pictures, for decoders that
//! only return samples.

use std::io::Cursor;

use cros_codecs::codec::av1::parser::ObuAction;
use cros_codecs::codec::av1::parser::ParsedObu;
use cros_codecs::codec::av1::parser::Parser as Av1Parser;
use cros_codecs::codec::h265::parser as h265;

use crate::av1::metadata_obu;
use crate::av1::obu_framing::ObuFraming;
use crate::decode_error::DecodeError;
use crate::frame_decoder::Codec;
use crate::h264::H264Picture;
use crate::h264::H264Stream;
use crate::h264::StreamEvent;
use crate::hdr_metadata::HdrMetadata;
use crate::picture_info::PictureInfo;
use crate::sei_messages;
use crate::sei_messages::SeiMessages;
use crate::vp9::header_parser::HeaderParser;
use crate::vp9::superframe::Superframe;

const START_CODE: [u8; 3] = [0, 0, 1];
/// The most pixels a picture may have: 16384 by 8192. Some decoders set no
/// limit, and a damaged header can ask for all memory.
pub const MAX_PIXELS: u64 = 1 << 27;
/// `OBU_SEQUENCE_HEADER`.
const SEQUENCE_HEADER_TYPE: u8 = 1;
/// `OBU_METADATA`.
const METADATA_TYPE: u8 = 5;
/// `OBU_FRAME_HEADER`.
const FRAME_HEADER_TYPE: u8 = 3;
/// `OBU_FRAME`.
const FRAME_TYPE: u8 = 6;
/// A temporal delimiter OBU.
const TEMPORAL_DELIMITER: [u8; 2] = [0x12, 0x00];

/// Reads the headers of a video from any point where decoding can start.
pub struct StreamFollower {
    headers: Headers,
    info: Option<PictureInfo>,
    sei: SeiMessages,
    wants_film_grain: bool,
    may_hide_pictures: bool,
    picture_order: Option<i32>,
}

/// The parameter sets, in each codec's own terms.
enum Headers {
    H264(Box<H264Stream>),
    Hevc {
        parser: h265::Parser,
        /// No picture came yet since the start or the end of a sequence.
        starts_sequence: bool,
    },
    Av1 {
        parser: Box<Av1Parser>,
        hdr: HdrMetadata,
        /// A frame came: later sequence headers are not about the first.
        has_frame: bool,
    },
    Vp9(HeaderParser),
}

impl StreamFollower {
    /// A follower that waits for the first parameter sets.
    #[must_use]
    pub fn new(codec: Codec) -> Self {
        let headers = match codec {
            Codec::H264 => Headers::H264(Box::new(H264Stream::new_for_any_format())),
            Codec::Hevc => Headers::Hevc {
                parser: h265::Parser::default(),
                starts_sequence: true,
            },
            Codec::Av1 => {
                let mut parser = Box::new(Av1Parser::default());
                // As in `Av1Stream`: this rules out Annex B.
                if let Ok(ObuAction::Process(obu)) = parser.read_obu(&TEMPORAL_DELIMITER) {
                    let _delimiter = parser.parse_obu(obu);
                }
                Headers::Av1 {
                    parser,
                    hdr: HdrMetadata::default(),
                    has_frame: false,
                }
            }
            Codec::Vp9 => Headers::Vp9(HeaderParser::default()),
        };
        Self {
            headers,
            info: None,
            sei: SeiMessages::default(),
            wants_film_grain: false,
            may_hide_pictures: false,
            picture_order: None,
        }
    }

    /// Reads a whole packet, or the parameter sets alone, in the form that
    /// [`FrameDecoder::push`](crate::FrameDecoder::push) takes.
    ///
    /// # Errors
    /// The headers are broken or ask for enormous pictures, the packet shows
    /// several VP9 frames, or it is H.264 that is interlaced or lacks a frame.
    pub fn push(&mut self, data: &[u8]) -> Result<(), DecodeError> {
        match &self.headers {
            Headers::H264(_) => self.h264_packet(data),
            Headers::Hevc { .. } => self.hevc_units(data),
            Headers::Av1 { .. } => self.obus(data),
            Headers::Vp9(_) => self.vp9_frames(data),
        }
    }

    /// What the first picture says. `None` before it came.
    #[must_use]
    pub fn info(&self) -> Option<&PictureInfo> {
        self.info.as_ref()
    }

    /// The last picture wants film grain that is described in SEI messages,
    /// so in H.264 and HEVC only.
    #[must_use]
    pub fn wants_film_grain(&self) -> bool {
        self.wants_film_grain
    }

    /// Single pictures may say that they are not shown, which is not followed.
    /// Only HEVC has this.
    #[must_use]
    pub fn may_hide_pictures(&self) -> bool {
        self.may_hide_pictures
    }

    /// The picture order count of the last picture. H.264 only.
    #[must_use]
    pub fn picture_order(&self) -> Option<i32> {
        self.picture_order
    }

    fn hevc_units(&mut self, data: &[u8]) -> Result<(), DecodeError> {
        let mut rest = data;
        while let Some(found) = find_start_code(rest) {
            let after = &rest[found + START_CODE.len()..];
            let length = find_start_code(after).unwrap_or(after.len());
            let unit = &rest[found..found + START_CODE.len() + length];
            if let Some(&first) = after[..length].first() {
                self.hevc_unit((first >> 1) & 0x3F, unit)?;
            }
            rest = &after[length..];
        }
        Ok(())
    }

    /// Follows all of the decoding process but the samples.
    fn h264_packet(&mut self, data: &[u8]) -> Result<(), DecodeError> {
        let Headers::H264(stream) = &mut self.headers else {
            unreachable!("only called for H.264");
        };
        stream.push(0, data)?;
        let mut finished = None;
        while let Some(event) = stream.next_event() {
            if let StreamEvent::Decode(picture) = event {
                finished = Some(picture);
            }
        }
        // The packet's own picture is the last one that started.
        let picture: Option<&H264Picture> = stream.current_picture().or(finished.as_ref());
        if let Some(picture) = picture {
            let sps = picture.sps();
            check_size(sps.width(), sps.height())?;
            self.wants_film_grain = picture.wants_film_grain;
            self.picture_order = Some(picture.output_order);
            self.info
                .get_or_insert_with(|| PictureInfo::from_h264(sps, picture.hdr));
        }
        Ok(())
    }

    /// `unit` starts with its start code.
    fn hevc_unit(&mut self, kind: u8, unit: &[u8]) -> Result<(), DecodeError> {
        let Headers::Hevc {
            parser,
            starts_sequence,
        } = &mut self.headers
        else {
            unreachable!("only called for HEVC");
        };
        // `nuh_layer_id`: other layers are not decoded.
        let (Some(first), Some(second)) = (unit.get(3), unit.get(4)) else {
            return Ok(());
        };
        if first & 1 != 0 || second >> 3 != 0 {
            return Ok(());
        }
        let next = || h265::Nalu::next(&mut Cursor::new(unit)).map_err(DecodeError::InvalidStream);
        match kind {
            0..=9 | 16..=21 => {
                // `first_slice_segment_in_pic_flag` is not set.
                if unit.get(5).is_none_or(|byte| byte & 0x80 == 0) {
                    return Ok(());
                }
                // A clean random access picture (21) only starts a sequence
                // where decoding starts.
                let is_start = matches!(kind, 16..=20) || *starts_sequence;
                *starts_sequence = false;
                self.wants_film_grain = self.sei.start_picture(is_start);
                if self.info.is_none() {
                    let slice = parser.parse_slice_header(next()?);
                    let id = slice
                        .map_err(DecodeError::InvalidStream)?
                        .header
                        .pic_parameter_set_id;
                    let sps = &parser.get_pps(id).ok_or_else(missing_parameter_set)?.sps;
                    self.info = Some(PictureInfo::from_hevc(sps, self.sei.hdr));
                }
            }
            32 => {
                parser
                    .parse_vps(&next()?)
                    .map_err(DecodeError::InvalidStream)?;
            }
            33 => {
                let sps = parser.parse_sps(&next()?);
                let sps = sps.map_err(DecodeError::InvalidStream)?;
                check_size(sps.width().into(), sps.height().into())?;
            }
            34 => {
                let pps = parser.parse_pps(&next()?);
                let pps = pps.map_err(DecodeError::InvalidStream)?;
                self.may_hide_pictures |= pps.output_flag_present_flag;
            }
            36 | 37 => *starts_sequence = true,
            39 => sei_messages::read(unit.get(5..).unwrap_or_default(), &mut self.sei),
            _ => {}
        }
        Ok(())
    }

    fn obus(&mut self, data: &[u8]) -> Result<(), DecodeError> {
        let Headers::Av1 {
            parser,
            hdr,
            has_frame,
        } = &mut self.headers
        else {
            unreachable!("only called for AV1");
        };
        let mut rest = data;
        while !rest.is_empty() {
            let framing = ObuFraming::read(rest)?;
            let obu = framing.with_size_field(rest);
            rest = &rest[framing.length..];
            let sized = ObuFraming::read(&obu)?;
            match sized.kind {
                METADATA_TYPE => {
                    metadata_obu::read(&obu[sized.payload_start..sized.length], hdr);
                }
                SEQUENCE_HEADER_TYPE => {
                    let action = parser.read_obu(&obu).map_err(DecodeError::InvalidStream)?;
                    let ObuAction::Process(obu) = action else {
                        continue;
                    };
                    let parsed = parser.parse_obu(obu).map_err(DecodeError::InvalidStream)?;
                    let ParsedObu::SequenceHeader(sequence) = parsed else {
                        continue;
                    };
                    let picture = PictureInfo::from_av1(&sequence, *hdr);
                    check_size(picture.visible.width, picture.visible.height)?;
                    if !*has_frame {
                        self.info = Some(picture);
                    }
                }
                FRAME_HEADER_TYPE | FRAME_TYPE => *has_frame = true,
                _ => {}
            }
        }
        // The metadata of the first picture comes after its sequence header.
        if let Some(info) = &mut self.info {
            info.hdr = HdrMetadata {
                mastering_display: info.hdr.mastering_display.or(hdr.mastering_display),
                content_light: info.hdr.content_light.or(hdr.content_light),
            };
        }
        Ok(())
    }

    fn vp9_frames(&mut self, packet: &[u8]) -> Result<(), DecodeError> {
        let Headers::Vp9(parser) = &mut self.headers else {
            unreachable!("only called for VP9");
        };
        let mut shown = 0;
        for frame in Superframe::try_new(packet)?.frames {
            let header = parser.parse(frame)?;
            shown += usize::from(header.show_existing_frame || header.show_frame);
            if shown > 1 {
                return Err(DecodeError::Unsupported("several frames shown by a packet"));
            }
            if header.show_existing_frame {
                continue;
            }
            check_size(header.width, header.height)?;
            self.info
                .get_or_insert_with(|| PictureInfo::from_vp9(&header));
        }
        Ok(())
    }
}

fn find_start_code(data: &[u8]) -> Option<usize> {
    data.windows(START_CODE.len())
        .position(|window| window == START_CODE)
}

fn missing_parameter_set() -> DecodeError {
    DecodeError::InvalidStream("a picture parameter set is missing".to_owned())
}

fn check_size(width: u32, height: u32) -> Result<(), DecodeError> {
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(DecodeError::InvalidStream(format!(
            "pictures of {width}x{height}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(name: &str) -> Vec<u8> {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/streams");
        std::fs::read(format!("{folder}/{name}")).expect("a test stream")
    }

    #[test]
    fn interlacing_is_noticed_after_the_start() {
        let mut follower = StreamFollower::new(Codec::H264);
        let progressive = follower.push(&stream("h264_high_bframes.h264"));
        assert_eq!(progressive, Ok(()));
        assert_eq!(
            follower.push(&stream("h264_interlaced.h264")),
            Err(DecodeError::Unsupported("interlaced coding"))
        );
    }

    #[test]
    fn a_packet_shows_one_vp9_frame() {
        let file = stream("vp9_error_resilient.ivf");
        // The file's header, then the first frame's: its size and time.
        let size = u32::from_le_bytes(file[32..36].try_into().expect("four bytes"));
        let frame = &file[44..44 + usize::try_from(size).expect("small")];
        assert_eq!(StreamFollower::new(Codec::Vp9).push(frame), Ok(()));
        // Both in one packet, with an index of two four-byte sizes.
        let marker = 0b1101_1001;
        let index = [
            &[marker][..],
            &size.to_le_bytes(),
            &size.to_le_bytes(),
            &[marker],
        ];
        let packet = [frame, frame, &index.concat()].concat();
        assert_eq!(
            StreamFollower::new(Codec::Vp9).push(&packet),
            Err(DecodeError::Unsupported("several frames shown by a packet"))
        );
    }
}

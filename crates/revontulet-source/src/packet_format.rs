//! `PacketFormat`: turns a container's packets into what decoders read, and
//! looks into keyframes.
//!
//! Containers store H.264 and HEVC as NAL units with a length in front, and
//! keep the parameter sets in a setup record. Decoders want start codes, and
//! the parameter sets first.

use revontulet_demux::Codec;

const START_CODE: [u8; 4] = [0, 0, 0, 1];
/// `payloadType` of `film_grain_characteristics`.
const FILM_GRAIN_MESSAGE: usize = 19;

#[derive(Debug)]
pub(crate) struct PacketFormat {
    codec: Codec,
    /// The parameter sets, as the decoder reads them.
    header: Vec<u8>,
    /// Bytes of each NAL unit's length. The other codecs have none.
    length_bytes: usize,
}

/// What the start of a keyframe says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct KeyframeDetails {
    /// Our decoders can start here.
    pub(crate) is_start: bool,
    /// It asks for film grain on this and later frames.
    pub(crate) has_film_grain: bool,
}

impl PacketFormat {
    /// `setup` is the container's setup record. Fails with a reason.
    pub(crate) fn from_setup(codec: Codec, setup: &[u8]) -> Result<Self, &'static str> {
        let record = match codec {
            Codec::H264 => read_avcc(setup).ok_or("its H.264 setup record is unusual")?,
            Codec::Hevc => read_hvcc(setup).ok_or("its HEVC setup record is unusual")?,
            // Four bytes, then OBUs.
            Codec::Av1 => SetupRecord {
                header: setup.get(4..).unwrap_or_default().to_vec(),
                length_bytes: 0,
            },
            Codec::Vp9 | Codec::Vp8 | Codec::Ffv1 => SetupRecord {
                header: Vec::new(),
                length_bytes: 0,
            },
        };
        Ok(Self {
            codec,
            header: record.header,
            length_bytes: record.length_bytes,
        })
    }

    /// What the decoder has to read before the first packet, if anything.
    pub(crate) fn header(&self) -> Option<&[u8]> {
        (!self.header.is_empty()).then_some(&self.header)
    }

    /// Puts a packet into `converted` as the decoder reads it, replacing what
    /// that held. Fails if the packet is damaged.
    pub(crate) fn convert(
        &self,
        packet: &[u8],
        converted: &mut Vec<u8>,
    ) -> Result<(), &'static str> {
        converted.clear();
        if self.length_bytes == 0 {
            converted.extend_from_slice(packet);
            return Ok(());
        }
        let mut rest = packet;
        while !rest.is_empty() {
            let unit =
                take_unit(&mut rest, self.length_bytes).ok_or("a packet ends inside a NAL unit")?;
            push_unit(converted, unit);
        }
        Ok(())
    }

    /// Whether some packets may show no frame. Other codecs keep hidden
    /// frames in the packets of shown ones.
    pub(crate) fn may_hide_packets(&self) -> bool {
        self.codec == Codec::Vp8
    }

    /// Whether a packet that starts like this shows no frame.
    pub(crate) fn is_hidden(&self, start: &[u8]) -> bool {
        // `show_frame` in the frame tag (RFC 6386, 9.1).
        self.may_hide_packets() && start.first().is_some_and(|byte| byte & 0x10 == 0)
    }

    /// Looks at the first part of a packet that the container calls a
    /// keyframe.
    pub(crate) fn keyframe_details(&self, mut start: &[u8]) -> KeyframeDetails {
        let mut details = KeyframeDetails {
            // The containers' marks are right for the others.
            is_start: !matches!(self.codec, Codec::H264 | Codec::Hevc),
            has_film_grain: false,
        };
        if self.length_bytes == 0 {
            return details;
        }
        // The setup record may hold messages for the whole video.
        let mut header = self.header.as_slice();
        while let Some(unit) = take_annex_b_unit(&mut header) {
            self.look_at(unit, &mut details);
        }
        while !start.is_empty() {
            let unit = take_unit_start(&mut start, self.length_bytes);
            if self.look_at(unit, &mut details) {
                break;
            }
        }
        details
    }

    /// Returns whether the unit holds picture data. What matters comes before.
    fn look_at(&self, unit: &[u8], details: &mut KeyframeDetails) -> bool {
        let Some(&first) = unit.first() else {
            return false;
        };
        let is_hevc = self.codec == Codec::Hevc;
        let kind = if is_hevc {
            (first >> 1) & 0x3F
        } else {
            first & 0x1F
        };
        match (is_hevc, kind) {
            (false, 6) => details.has_film_grain |= has_film_grain(&unit[1..]),
            (true, 39) => {
                details.has_film_grain |= has_film_grain(unit.get(2..).unwrap_or_default());
            }
            // An instantaneous refresh. After other H.264 keyframes, reference
            // numbers would not start from 0.
            (false, 5) => details.is_start = true,
            // Any IRAP picture.
            (true, 16..=21) => details.is_start = true,
            _ => {}
        }
        if is_hevc {
            kind < 32
        } else {
            matches!(kind, 1..=5)
        }
    }
}

/// What a setup record holds, as in [`PacketFormat`].
struct SetupRecord {
    header: Vec<u8>,
    length_bytes: usize,
}

/// `AVCDecoderConfigurationRecord`: the parameter sets and the length size.
fn read_avcc(record: &[u8]) -> Option<SetupRecord> {
    let [1, _, _, _, lengths, sequence_sets, rest @ ..] = record else {
        return None;
    };
    let mut rest = rest;
    let mut header = Vec::new();
    for _ in 0..sequence_sets & 0x1F {
        push_unit(&mut header, take_unit(&mut rest, 2)?);
    }
    let (picture_sets, mut rest) = rest.split_first()?;
    for _ in 0..*picture_sets {
        push_unit(&mut header, take_unit(&mut rest, 2)?);
    }
    Some(SetupRecord {
        header,
        length_bytes: length_size(*lengths)?,
    })
}

/// `HEVCDecoderConfigurationRecord`: the same.
fn read_hvcc(record: &[u8]) -> Option<SetupRecord> {
    let (fixed, rest) = record.split_at_checked(23)?;
    if fixed[0] != 1 {
        return None;
    }
    let mut rest = rest;
    let mut header = Vec::new();
    for _ in 0..fixed[22] {
        let [_, high, low, units @ ..] = rest else {
            return None;
        };
        rest = units;
        for _ in 0..u16::from_be_bytes([*high, *low]) {
            push_unit(&mut header, take_unit(&mut rest, 2)?);
        }
    }
    Some(SetupRecord {
        header,
        length_bytes: length_size(fixed[21])?,
    })
}

/// The last two bits hold the size less one. 3 bytes are not allowed.
fn length_size(byte: u8) -> Option<usize> {
    match byte & 3 {
        2 => None,
        size => Some(usize::from(size) + 1),
    }
}

fn push_unit(annex_b: &mut Vec<u8>, unit: &[u8]) {
    annex_b.extend_from_slice(&START_CODE);
    annex_b.extend_from_slice(unit);
}

/// Takes a length and that many bytes from the front of `rest`.
fn take_unit<'data>(rest: &mut &'data [u8], length_bytes: usize) -> Option<&'data [u8]> {
    let (length, after) = rest.split_at_checked(length_bytes)?;
    let (unit, after) = after.split_at_checked(big_endian(length))?;
    *rest = after;
    Some(unit)
}

/// The same for data that may be cut short, which then ends the unit.
fn take_unit_start<'data>(rest: &mut &'data [u8], length_bytes: usize) -> &'data [u8] {
    take_unit(rest, length_bytes)
        .unwrap_or_else(|| std::mem::take(rest).get(length_bytes..).unwrap_or_default())
}

fn big_endian(bytes: &[u8]) -> usize {
    bytes
        .iter()
        .fold(0, |value, byte| (value << 8) | usize::from(*byte))
}

/// Takes one unit that [`push_unit`] added from the front of `rest`.
fn take_annex_b_unit<'data>(rest: &mut &'data [u8]) -> Option<&'data [u8]> {
    let after = rest.strip_prefix(&START_CODE)?;
    let end = after
        .windows(START_CODE.len())
        .position(|window| window == START_CODE)
        .unwrap_or(after.len());
    let (unit, after) = after.split_at(end);
    *rest = after;
    Some(unit)
}

/// Whether the messages of an SEI unit (without its header) ask for film grain.
fn has_film_grain(messages: &[u8]) -> bool {
    let messages = without_emulation_prevention(messages);
    let mut rest = messages.as_slice();
    // At least a type and a size.
    while rest.len() >= 2 {
        let (Some(kind), Some(size)) = (take_sum(&mut rest), take_sum(&mut rest)) else {
            return false;
        };
        let (payload, after) = rest.split_at(size.min(rest.len()));
        // The first bit cancels the grain of earlier messages.
        if kind == FILM_GRAIN_MESSAGE && payload.first().is_some_and(|byte| byte & 0x80 == 0) {
            return true;
        }
        rest = after;
    }
    false
}

/// Reads a number stored as a sum of bytes, which goes on after each 255.
fn take_sum(rest: &mut &[u8]) -> Option<usize> {
    let mut sum = 0;
    loop {
        let (&byte, after) = rest.split_first()?;
        *rest = after;
        sum += usize::from(byte);
        if byte != 255 {
            return Some(sum);
        }
    }
}

/// Drops the 3 of each `0 0 3`, which only keeps start codes from appearing.
fn without_emulation_prevention(data: &[u8]) -> Vec<u8> {
    let mut plain = Vec::with_capacity(data.len());
    let mut zeros = 0;
    for &byte in data {
        if zeros >= 2 && byte == 3 {
            zeros = 0;
            continue;
        }
        zeros = if byte == 0 { zeros + 1 } else { 0 };
        plain.push(byte);
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One SPS (7), one PPS (8), lengths of four bytes.
    const AVCC: [u8; 15] = [
        1, 100, 0, 40, 0xFF, 0xE1, 0, 2, 0x67, 9, 1, 0, 1, 0x68, 0xFF,
    ];

    fn format() -> PacketFormat {
        PacketFormat::from_setup(Codec::H264, &AVCC[..14]).expect("a sound record")
    }

    #[test]
    fn h264_gets_start_codes() {
        let format = format();
        let header = [0, 0, 0, 1, 0x67, 9, 0, 0, 0, 1, 0x68];
        assert_eq!(format.header(), Some(header.as_slice()));
        let mut converted = vec![42];
        let packet = [0, 0, 0, 2, 0x65, 1, 0, 0, 0, 1, 0x41];
        assert_eq!(format.convert(&packet, &mut converted), Ok(()));
        assert_eq!(converted, [0, 0, 0, 1, 0x65, 1, 0, 0, 0, 1, 0x41]);
        for length in [1, 3, 5, 8, 10] {
            let cut = format.convert(&packet[..length], &mut converted);
            assert!(cut.is_err(), "cut at {length}");
        }
    }

    #[test]
    fn damaged_setup_records_are_refused() {
        for length in 0..14 {
            let cut = PacketFormat::from_setup(Codec::H264, &AVCC[..length]);
            assert!(cut.is_err(), "cut at {length}");
        }
        let hevc = PacketFormat::from_setup(Codec::Hevc, &AVCC);
        assert!(hevc.is_err(), "too short for HEVC");
    }

    #[test]
    fn vp8_packets_can_be_hidden() {
        let vp8 = PacketFormat::from_setup(Codec::Vp8, &[]).expect("nothing to read");
        assert!(vp8.is_hidden(&[0x81, 1]), "a hidden frame");
        assert!(!vp8.is_hidden(&[0x91, 1]), "a shown frame");
        assert!(!format().is_hidden(&[0x81]), "another codec");
    }

    #[test]
    fn only_refreshes_are_h264_starts() {
        let details = |unit: u8| format().keyframe_details(&[0, 0, 0, 9, unit, 1]);
        assert!(details(0x65).is_start, "an IDR picture, cut short");
        assert!(!details(0x41).is_start, "a recovery point");
    }

    #[test]
    fn film_grain_messages_are_found() {
        let grain = |payload: u8| {
            // Another message with emulation prevention in it, then grain.
            let sei = [6, 5, 3, 0, 0, 3, 1, 19, 1, payload, 0x80];
            let mut packet = vec![0, 0, 0, 11];
            packet.extend(sei);
            packet.extend([0, 0, 0, 1, 0x65]);
            format().keyframe_details(&packet)
        };
        assert!(grain(0).has_film_grain, "it asks for grain");
        assert!(!grain(0x80).has_film_grain, "it cancels grain");
        assert!(grain(0).is_start, "the picture follows");
    }
}

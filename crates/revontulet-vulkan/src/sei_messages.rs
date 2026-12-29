//! `SeiMessages`: what the SEI messages of H.264 and HEVC say about the
//! pictures after them.

use crate::hdr_metadata::Chromaticity;
use crate::hdr_metadata::ContentLight;
use crate::hdr_metadata::HdrMetadata;
use crate::hdr_metadata::MasteringDisplay;

/// `payloadType` of a mastering display colour volume message.
const MASTERING_DISPLAY: u32 = 137;
/// `payloadType` of a content light level message.
const CONTENT_LIGHT: u32 = 144;
/// `payloadType` of a film grain characteristics message.
const FILM_GRAIN: u32 = 19;

/// What the SEI messages so far say.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct SeiMessages {
    pub(crate) hdr: HdrMetadata,
    wants_film_grain: bool,
    /// The film grain message came after the last picture started.
    is_grain_new: bool,
}

impl SeiMessages {
    /// Whether the picture that starts now wants film grain. The messages
    /// before it are its own; older ones end with their sequence, or when they
    /// are cancelled. Some hold for one picture only; that is not looked at.
    pub(crate) fn start_picture(&mut self, starts_sequence: bool) -> bool {
        if starts_sequence && !self.is_grain_new {
            self.wants_film_grain = false;
        }
        self.is_grain_new = false;
        self.wants_film_grain
    }
}

/// Updates `messages` with an SEI NAL unit, given without its header. Other
/// messages and malformed ones are skipped.
pub(crate) fn read(unit: &[u8], messages: &mut SeiMessages) {
    let payload = without_emulation_prevention(unit);
    let mut rest = payload.as_slice();
    // A message needs at least a type and a size byte; the last byte is
    // the trailing bits.
    while rest.len() > 2 {
        let Some((kind, after_kind)) = coded_number(rest) else {
            return;
        };
        let Some((size, after_size)) = coded_number(after_kind) else {
            return;
        };
        let Some((message, after)) = after_size.split_at_checked(size as usize) else {
            return;
        };
        match kind {
            MASTERING_DISPLAY => {
                if let Some(display) = mastering_display(message) {
                    messages.hdr.mastering_display = Some(display);
                }
            }
            CONTENT_LIGHT => {
                if let Some(light) = content_light(message) {
                    messages.hdr.content_light = Some(light);
                }
            }
            FILM_GRAIN => {
                // The first bit cancels earlier messages.
                if let Some(first) = message.first() {
                    messages.wants_film_grain = first & 0x80 == 0;
                    messages.is_grain_new = true;
                }
            }
            _ => {}
        }
        rest = after;
    }
}

/// A `payloadType` or `payloadSize`: 0xFF bytes adding 255 each, then
/// the last byte.
fn coded_number(bytes: &[u8]) -> Option<(u32, &[u8])> {
    let mut value = 0_u32;
    for (index, byte) in bytes.iter().enumerate() {
        value = value.checked_add(u32::from(*byte))?;
        if *byte != 0xFF {
            return Some((value, &bytes[index + 1..]));
        }
    }
    None
}

/// The RBSP: each 0x03 that follows two zero bytes removed.
fn without_emulation_prevention(bytes: &[u8]) -> Vec<u8> {
    let mut payload = Vec::with_capacity(bytes.len());
    let mut zeros = 0;
    for byte in bytes {
        if zeros >= 2 && *byte == 3 {
            zeros = 0;
            continue;
        }
        zeros = if *byte == 0 { zeros + 1 } else { 0 };
        payload.push(*byte);
    }
    payload
}

fn mastering_display(message: &[u8]) -> Option<MasteringDisplay> {
    let point = |at: usize| {
        Some(Chromaticity {
            x: be_u16(message, at)?,
            y: be_u16(message, at + 2)?,
        })
    };
    // Primaries come green, blue, red.
    Some(MasteringDisplay {
        green: point(0)?,
        blue: point(4)?,
        red: point(8)?,
        white: point(12)?,
        max_luminance: be_u32(message, 16)?,
        min_luminance: be_u32(message, 20)?,
    })
}

fn content_light(message: &[u8]) -> Option<ContentLight> {
    Some(ContentLight {
        max_content: be_u16(message, 0)?,
        max_frame_average: be_u16(message, 2)?,
    })
}

/// The big-endian 16-bit number at `at`, if `bytes` holds it.
fn be_u16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

/// The big-endian 32-bit number at `at`, if `bytes` holds it.
fn be_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::SeiMessages;
    use super::read;

    #[test]
    fn hdr10_messages_are_read() {
        // Mastering display (137, 24 bytes) and content light (144, 4 bytes),
        // then trailing bits.
        let mut nal = vec![137, 24];
        for word in [13250_u16, 34500, 7500, 3000, 34000, 16000, 15635, 16450] {
            nal.extend(word.to_be_bytes());
        }
        nal.extend(10_000_000_u32.to_be_bytes());
        nal.extend(1_u32.to_be_bytes());
        nal.extend([144, 4, 0x03, 0xE8, 0x01, 0x90, 0x80]);
        let mut messages = SeiMessages::default();
        read(&nal, &mut messages);
        let metadata = messages.hdr;
        let display = metadata.mastering_display.expect("a mastering display");
        assert_eq!(
            (display.green.x, display.green.y),
            (13250, 34500),
            "green first"
        );
        assert_eq!((display.red.x, display.red.y), (34000, 16000), "red last");
        assert_eq!(
            (display.white.x, display.white.y),
            (15635, 16450),
            "white point"
        );
        assert_eq!(
            (display.max_luminance, display.min_luminance),
            (10_000_000, 1),
            "luminance"
        );
        let light = metadata.content_light.expect("content light levels");
        assert_eq!(
            (light.max_content, light.max_frame_average),
            (1000, 400),
            "MaxCLL and MaxFALL"
        );
    }

    #[test]
    fn emulation_prevention_bytes_are_removed() {
        // MaxCLL 0x0000, MaxFALL 0x0300 coded with a prevention byte.
        let nal = [144, 4, 0, 0, 3, 3, 0, 0x80];
        let mut messages = SeiMessages::default();
        read(&nal, &mut messages);
        let metadata = messages.hdr;
        let light = metadata.content_light.expect("content light levels");
        assert_eq!(
            (light.max_content, light.max_frame_average),
            (0, 0x0300),
            "the prevention byte after 00 00 is dropped"
        );
    }

    #[test]
    fn film_grain_lasts_until_cancelled_or_a_new_sequence() {
        let mut messages = SeiMessages::default();
        read(&[19, 1, 0x08, 0x80], &mut messages);
        assert!(messages.start_picture(true), "asked for");
        read(&[144, 4, 0, 1, 0, 1, 0x80], &mut messages);
        assert!(messages.start_picture(false), "another message");
        read(&[19, 1, 0x80, 0x80], &mut messages);
        assert!(!messages.start_picture(false), "cancelled");
        read(&[19, 1, 0x08, 0x80], &mut messages);
        assert!(messages.start_picture(false), "asked for again");
        assert!(!messages.start_picture(true), "another sequence");
    }
}

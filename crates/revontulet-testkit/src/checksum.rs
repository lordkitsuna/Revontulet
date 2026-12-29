//! Checksums that FFmpeg can make too.

use revontulet_api::Frame;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_api::SampleFormat;

/// The CRC-32 of a frame's samples, the same as `ffmpeg -f framehash -hash
/// CRC32` gives: plane after plane, little-endian, RGB in the order green,
/// blue, red.
///
/// # Errors
/// Never for a frame that this project made.
pub fn checksum(frame: &Frame) -> Result<u32> {
    let shape = frame.shape();
    let planes: &[usize] = match shape.layout {
        PlaneLayout::Grey => &[0],
        PlaneLayout::Rgb => &[1, 2, 0],
        _ => &[0, 1, 2],
    };
    let mut bytes = Vec::new();
    for &plane in planes {
        match shape.sample {
            SampleFormat::U8 => {
                for row in frame.rows::<u8>(plane)? {
                    bytes.extend_from_slice(row);
                }
            }
            SampleFormat::F32 => {
                for row in frame.rows::<f32>(plane)? {
                    bytes.extend(row.iter().flat_map(|sample| sample.to_le_bytes()));
                }
            }
            _ => {
                for row in frame.rows::<u16>(plane)? {
                    bytes.extend(row.iter().flat_map(|sample| sample.to_le_bytes()));
                }
            }
        }
    }
    Ok(crc_32(&bytes))
}

/// The CRC-32 of some bytes, as FFmpeg's `framehash` makes it.
#[must_use]
pub fn crc_32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let is_odd = crc & 1 == 1;
            crc >>= 1;
            if is_odd {
                crc ^= 0xedb8_8320;
            }
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_published_check_value() {
        assert_eq!(crc_32(b"123456789"), 0xcbf4_3926);
    }
}

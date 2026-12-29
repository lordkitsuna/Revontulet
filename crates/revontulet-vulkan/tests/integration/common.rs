//! Helpers shared by the revontulet-vulkan integration tests.

use std::path::PathBuf;
use std::sync::Arc;

use revontulet_vulkan::GpuError;
use revontulet_vulkan::VideoDevice;
use revontulet_vulkan::VisibleRect;
use revontulet_vulkan::h264::H264Picture;

/// A file of the test streams. Cargo sets the variable when it runs a test;
/// whoever runs the test program alone, on another machine, sets it too.
pub fn fixture(name: &str, extension: &str) -> PathBuf {
    let mut path = match std::env::var_os("CARGO_MANIFEST_DIR") {
        Some(folder) => PathBuf::from(folder),
        None => PathBuf::from(env!("CARGO_MANIFEST_DIR")),
    };
    path.push("../../testdata/streams");
    path.push(format!("{name}.{extension}"));
    path
}

/// The device, or `None` (after saying why) when this machine has no
/// Vulkan Video device and `REVONTULET_REQUIRE_GPU` is not set.
pub fn video_device() -> Option<Arc<VideoDevice>> {
    available(VideoDevice::shared().and_then(|device| {
        device.check_decodes_video()?;
        Ok(device)
    }))
}

/// The same, but it need not decode video.
pub fn compute_device() -> Option<Arc<VideoDevice>> {
    available(VideoDevice::shared())
}

fn available(opened: Result<Arc<VideoDevice>, GpuError>) -> Option<Arc<VideoDevice>> {
    match opened {
        Ok(device) => Some(device),
        Err(
            error @ (GpuError::NoLoader(_)
            | GpuError::NoDevice
            | GpuError::NoVideoDevice
            | GpuError::VideoSwitchedOff { .. }),
        ) => {
            assert!(
                std::env::var_os("REVONTULET_REQUIRE_GPU").is_none(),
                "REVONTULET_REQUIRE_GPU is set, but: {error}"
            );
            eprintln!("skipped: {error}");
            None
        }
        Err(error) => panic!("opening the device failed: {error}"),
    }
}

/// The part of `picture` its SPS shows.
pub fn visible_rect(picture: &H264Picture) -> VisibleRect {
    let rectangle = picture.sps().visible_rectangle();
    VisibleRect {
        left: rectangle.min.x,
        top: rectangle.min.y,
        // `max` holds the size.
        width: rectangle.max.x,
        height: rectangle.max.y,
    }
}

/// The checksums of FFmpeg's output frames, in output order.
pub fn frame_checksums(name: &str, extension: &str) -> Vec<u32> {
    let text = std::fs::read_to_string(fixture(name, &format!("{extension}.crc")))
        .expect("fixture checksums");
    text.lines()
        .map(|line| u32::from_str_radix(line, 16).expect("a checksum"))
        .collect()
}

/// A NAL unit of an Annex B stream.
#[derive(Debug, Clone, Copy)]
pub struct NalUnit {
    /// Where it starts, after its start code.
    pub start: usize,
    /// `nal_unit_type`.
    pub kind: u8,
}

/// Each NAL unit of `data`.
pub fn nal_units(data: &[u8]) -> Vec<NalUnit> {
    let mut units = Vec::new();
    let mut index = 0;
    while index + 4 <= data.len() {
        if data[index..index + 3] == [0, 0, 1] {
            units.push(NalUnit {
                start: index + 3,
                kind: (data[index + 3] >> 1) & 0x3F,
            });
            index += 3;
        } else {
            index += 1;
        }
    }
    units
}

/// An HEVC stream's parameter sets, then the stream from its second
/// CRA picture on (each picture one slice segment), as a segment cut at
/// a keyframe would start.
pub fn cut_at_second_cra(data: &[u8]) -> Vec<u8> {
    /// `nal_unit_type` of a CRA picture.
    const CRA: u8 = 21;
    let units = nal_units(data);
    let first_slice = units
        .iter()
        .find(|unit| unit.kind < 32)
        .expect("a slice")
        .start;
    let cra = units
        .iter()
        .filter(|unit| unit.kind == CRA)
        .nth(1)
        .expect("a CRA picture after the first")
        .start;
    let mut cut = data[..first_slice - 3].to_vec();
    cut.extend_from_slice(&data[cra - 3..]);
    cut
}

/// One OBU of an AV1 stream with size fields.
pub struct Obu {
    pub start: usize,
    pub end: usize,
    /// `obu_type`.
    pub kind: u8,
}

/// Each OBU of `data`, an AV1 stream in the low overhead format whose
/// OBUs all have size fields.
pub fn obus(data: &[u8]) -> Vec<Obu> {
    let mut obus = Vec::new();
    let mut index = 0;
    while index < data.len() {
        let header = data[index];
        let mut position = index + 1 + usize::from(header & 0x04 != 0);
        let mut size = 0;
        let mut shift = 0;
        loop {
            let byte = data[position];
            position += 1;
            size |= usize::from(byte & 0x7F) << shift;
            shift += 7;
            if byte & 0x80 == 0 {
                break;
            }
        }
        obus.push(Obu {
            start: index,
            end: position + size,
            kind: (header >> 3) & 0x0F,
        });
        index = position + size;
    }
    obus
}

/// An AV1 stream cut into its temporal units, each starting at its
/// temporal delimiter.
pub fn temporal_units(data: &[u8]) -> Vec<&[u8]> {
    /// `OBU_TEMPORAL_DELIMITER`.
    const TEMPORAL_DELIMITER: u8 = 2;
    let starts: Vec<usize> = obus(data)
        .into_iter()
        .filter(|obu| obu.kind == TEMPORAL_DELIMITER)
        .map(|obu| obu.start)
        .collect();
    let mut units = Vec::with_capacity(starts.len());
    for (index, start) in starts.iter().enumerate() {
        let end = starts.get(index + 1).copied().unwrap_or(data.len());
        units.push(&data[*start..end]);
    }
    units
}

/// The fixture's packet timestamps, in decode order.
pub fn packet_timestamps(name: &str) -> Vec<i64> {
    let text = std::fs::read_to_string(fixture(name, "pts.txt")).expect("fixture pts");
    let mut timestamps = Vec::new();
    for line in text.lines() {
        let value: i64 = line.trim().parse().expect("a pts");
        timestamps.push(value);
    }
    timestamps
}

/// One packet of an IVF file.
pub struct IvfPacket {
    pub timestamp: u64,
    pub data: Vec<u8>,
}

/// The packets of the fixture `name.ivf` (a 32-byte file header, then
/// each packet's size and timestamp, little-endian, before its data).
pub fn ivf_packets(name: &str) -> Vec<IvfPacket> {
    let data = std::fs::read(fixture(name, "ivf")).expect("fixture stream");
    assert_eq!(&data[..4], b"DKIF", "{name}: an IVF file");
    let mut packets = Vec::new();
    let mut position = 32;
    while position < data.len() {
        let size = u32::from_le_bytes(data[position..position + 4].try_into().expect("4 bytes"));
        let timestamp = u64::from_le_bytes(
            data[position + 4..position + 12]
                .try_into()
                .expect("8 bytes"),
        );
        let start = position + 12;
        let end = start + usize::try_from(size).expect("a size");
        packets.push(IvfPacket {
            timestamp,
            data: data[start..end].to_vec(),
        });
        position = end;
    }
    packets
}

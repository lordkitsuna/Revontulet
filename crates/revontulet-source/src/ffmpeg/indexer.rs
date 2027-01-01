//! Lists the frames of a file with ffprobe or ffmpeg.

use std::path::Path;
use std::process::Command;

use super::arguments;
use super::arguments::FRAME_MARK;
use super::arguments::FrameOutput;
use super::description;
use super::description::Description;
use super::process;
use super::process::ProcessError;
use crate::Indexing;
use crate::SourceSettings;
use crate::frame_index::FrameIndex;
use crate::frame_index::Packet;

/// More than a week at 120 frames per second.
const MAX_FRAMES: usize = 100_000_000;

/// The time of a decoded frame and the bytes it takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FrameMark {
    /// In units of the track's time base.
    pub(crate) time: Option<i64>,
    pub(crate) bytes: usize,
}

/// Which program failed, and how.
#[derive(Debug)]
pub(crate) struct IndexError {
    pub(crate) program: &'static str,
    pub(crate) error: ProcessError,
}

/// The first line that ffprobe prints about itself.
pub(crate) fn version(settings: &SourceSettings) -> Result<String, IndexError> {
    let mut version = String::new();
    let mut command = Command::new(&settings.ffprobe);
    process::run(command.arg("-version"), |line| {
        if version.is_empty() {
            line.clone_into(&mut version);
        }
        Ok(())
    })
    .map_err(|error| IndexError {
        program: "ffprobe",
        error,
    })?;
    Ok(version)
}

/// Lists the frames of the first video track.
pub(crate) fn build(
    file: &Path,
    settings: &SourceSettings,
    description: &Description,
) -> Result<FrameIndex, IndexError> {
    let packets = read_packets(file, settings).map_err(|error| IndexError {
        program: "ffprobe",
        error,
    })?;
    // VP8 has packets without a visible frame, and does not mark them.
    if settings.indexing == Indexing::Auto
        && description.codec != "vp8"
        && let Some(index) = FrameIndex::from_packets(&packets)
    {
        return Ok(index);
    }
    let decoded = decode_times(file, settings, description).map_err(|error| IndexError {
        program: "ffmpeg",
        error,
    })?;
    Ok(FrameIndex::from_decoded(&decoded, &packets))
}

fn read_packets(file: &Path, settings: &SourceSettings) -> Result<Vec<Packet>, ProcessError> {
    let entries = [
        "-show_entries",
        "packet=pts,duration,flags",
        "-of",
        "csv=p=0",
    ];
    let mut packets = Vec::new();
    process::run(&mut arguments::probe(file, settings, &entries), |line| {
        // Side data, which cannot be left out, adds empty lines.
        if let Some(packet) = parse_packet(line) {
            packets.push(packet);
        }
        check_count(packets.len())
    })?;
    Ok(packets)
}

/// Lists the frames that FFmpeg puts out, with the command that will also
/// decode them later.
fn decode_times(
    file: &Path,
    settings: &SourceSettings,
    description: &Description,
) -> Result<Vec<Option<i64>>, ProcessError> {
    let mut command = arguments::decode(file, settings, description, None, FrameOutput::TimesOnly);
    let mut times = Vec::new();
    process::run(&mut command, |line| {
        if let Some(mark) = parse_mark(line, description)? {
            times.push(mark.time);
        }
        check_count(times.len())
    })?;
    Ok(times)
}

fn check_count(count: usize) -> Result<(), String> {
    if count > MAX_FRAMES {
        return Err(format!("it has more than {MAX_FRAMES} frames"));
    }
    Ok(())
}

/// Reads `125,41,K__`.
fn parse_packet(line: &str) -> Option<Packet> {
    let mut fields = line.split(',');
    let time = fields.next()?.parse().ok();
    let duration = fields.next()?.parse().ok();
    let flags = fields.next()?;
    Some(Packet {
        time,
        duration,
        is_keyframe: flags.contains('K'),
        is_discarded: flags.contains('D'),
    })
}

/// Reads `revontulet-frame 125 1/1000 9216`. `Ok(None)` if the line is
/// something else.
pub(crate) fn parse_mark(
    line: &str,
    description: &Description,
) -> Result<Option<FrameMark>, String> {
    // FFmpeg writes a message in pieces, and this may come between two.
    let Some((_, fields)) = line.split_once(FRAME_MARK) else {
        return Ok(None);
    };
    let fields: Vec<&str> = fields.split_whitespace().collect();
    let &[time, time_base, bytes] = fields.as_slice() else {
        return Err(format!("FFmpeg wrote a strange line: {line}"));
    };
    // FFmpeg prints one of the extremes for a frame without a time.
    let time = time
        .parse()
        .ok()
        .filter(|&time| time != i64::MIN && time != i64::MAX);
    if time.is_some() && description::rational(time_base) != Some(description.time_base) {
        return Err(format!("FFmpeg changed the time base to {time_base}"));
    }
    let bytes = bytes
        .parse()
        .map_err(|_| format!("FFmpeg wrote a strange line: {line}"))?;
    Ok(Some(FrameMark { time, bytes }))
}

#[cfg(test)]
mod tests {
    use revontulet_api::FrameProperties;
    use revontulet_api::Rational;

    use super::*;
    use crate::ffmpeg::pixel_format::PixelFormat;

    #[test]
    fn finds_marks_inside_messages() {
        let format = PixelFormat::from_name("yuv420p").expect("a known format");
        let description = Description {
            codec: "h264".to_owned(),
            may_be_series: false,
            width: 96,
            height: 64,
            pixel_format: "yuv420p".to_owned(),
            detour: None,
            format,
            time_base: Rational::new(1, 1000),
            frame_rates: Vec::new(),
            properties: FrameProperties::default(),
        };
        let mark = |time| Some(FrameMark { time, bytes: 9216 });
        for (line, expected) in [
            ("revontulet-frame 125 1/1000 9216", Ok(mark(Some(125)))),
            (
                "[h264 @ 0x55] revontulet-frame 125 1/1000 9216",
                Ok(mark(Some(125))),
            ),
            (
                "revontulet-frame -9223372036854775808 1/24 9216",
                Ok(mark(None)),
            ),
            ("[h264 @ 0x55] mmco: unref short failure", Ok(None)),
        ] {
            assert_eq!(parse_mark(line, &description), expected, "{line}");
        }
        for line in ["revontulet-frame 125 1/24 9216", "revontulet-frame 125"] {
            assert!(parse_mark(line, &description).is_err(), "{line}");
        }
    }

    #[test]
    fn reads_packet_lines() {
        let packet = parse_packet("125,41,K__").expect("a packet");
        assert_eq!(
            (packet.time, packet.duration),
            (Some(125), Some(41)),
            "times"
        );
        assert!(packet.is_keyframe, "K marks a keyframe");
        let packet = parse_packet("N/A,N/A,_D_,").expect("a packet");
        assert_eq!((packet.time, packet.duration), (None, None), "no times");
        assert!(packet.is_discarded, "D marks a discarded packet");
        assert_eq!(parse_packet(""), None, "an empty line");
    }
}

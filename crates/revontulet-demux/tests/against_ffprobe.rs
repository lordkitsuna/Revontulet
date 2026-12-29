//! Every packet this crate lists in the test clips is the one ffprobe finds:
//! the same time, duration, size, keyframe mark and data. Needs `ffprobe`.

#![forbid(unsafe_code)]

use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;

use revontulet_demux::DemuxError;
use revontulet_demux::VideoFile;
use revontulet_testkit::crc_32;

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/video")
}

#[derive(Debug, PartialEq)]
struct Found {
    time: i64,
    duration: Option<i64>,
    size: u32,
    is_keyframe: bool,
    checksum: u32,
}

/// The packets that ffprobe finds.
fn expected(file: &Path) -> Vec<Found> {
    let output = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_packets"])
        .args(["-show_data_hash", "CRC32", "-of", "default"])
        .arg(file)
        .output()
        .expect("ffprobe runs");
    assert!(output.status.success(), "ffprobe fails: {output:?}");
    let text = String::from_utf8(output.stdout).expect("plain text");
    let mut packets = Vec::new();
    for packet in text.split("[PACKET]").skip(1) {
        let get = |key: &str| {
            packet
                .lines()
                .find_map(|line| line.strip_prefix(key))
                .unwrap_or_else(|| panic!("no {key} in {packet}"))
        };
        packets.push(Found {
            time: get("pts=").parse().expect("a time"),
            duration: get("duration=").parse().ok(),
            size: get("size=").parse().expect("a size"),
            is_keyframe: get("flags=").starts_with('K'),
            checksum: u32::from_str_radix(get("data_hash=CRC32:"), 16).expect("a checksum"),
        });
    }
    packets
}

#[test]
fn packets_are_the_ones_ffprobe_finds() {
    let mut read = Vec::new();
    for entry in fs::read_dir(folder()).expect("the test clips are there") {
        let file = entry.expect("a readable folder").path();
        let name = file
            .file_name()
            .expect("a name")
            .to_string_lossy()
            .into_owned();
        if name.ends_with(".crc") {
            continue;
        }
        let mut video = match VideoFile::open(&file) {
            Ok(video) => video,
            Err(DemuxError::NotSupported(what)) => {
                println!("{name}: {what} is not supported");
                continue;
            }
            Err(error) => panic!("{name}: {error}"),
        };
        let packets = video.list_packets().expect("a sound file");
        let mut data = Vec::new();
        let mut found = Vec::new();
        for packet in &packets {
            video.read_packet(packet, &mut data).expect("readable");
            let size = u32::try_from(data.len()).expect("small");
            found.push(Found {
                time: packet.time,
                duration: packet.duration,
                size,
                is_keyframe: packet.is_keyframe,
                checksum: crc_32(&data),
            });
        }
        let mut expected = expected(&file);
        assert_eq!(found.len(), expected.len(), "{name}");
        for (found, expected) in found.iter().zip(&mut expected) {
            // FFmpeg 9 rounds durations in Matroska files, older ones cut them
            // off. We round.
            if !name.ends_with(".mp4")
                && let (Some(ours), Some(theirs)) = (found.duration, &mut expected.duration)
                && ours - *theirs == 1
            {
                *theirs = ours;
            }
        }
        assert_eq!(found, expected, "{name}");
        read.push(name);
    }
    read.sort();
    println!("read: {read:?}");
    // The others use codecs or containers that only FFmpeg handles.
    assert!(read.len() >= 18, "only {read:?} were read");
}

/// Damaged files give errors, never a panic or endless work.
#[test]
fn damaged_files_are_errors() {
    for name in ["h264_bframes.mkv", "h264_cropped.mp4", "vp9_altref.webm"] {
        let sound = fs::read(folder().join(name)).expect("a test clip");
        let mut state = 0x9e37_79b9_u32;
        let mut random = move |limit: usize| {
            // Xorshift: the same damage in every run.
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as usize % limit
        };
        for _ in 0..3000 {
            let mut damaged = sound.clone();
            // Most of a file is picture data. The structure is near both ends.
            let length = damaged.len();
            for _ in 0..=random(4) {
                let place = random(4096.min(length));
                let place = if random(2) == 0 {
                    place
                } else {
                    length - 1 - place
                };
                damaged[place] = u8::try_from(random(256)).expect("a byte");
            }
            if random(4) == 0 {
                damaged.truncate(random(length));
            }
            // Any answer is fine as long as there is one.
            if let Ok(mut video) = VideoFile::read(std::io::Cursor::new(damaged))
                && let Ok(packets) = video.list_packets()
            {
                let mut data = Vec::new();
                for packet in &packets {
                    let _ = video.read_packet(packet, &mut data);
                }
            }
        }
    }
}

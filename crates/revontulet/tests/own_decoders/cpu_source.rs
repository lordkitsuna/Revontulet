//! The decoders on the CPU. Comparing properties needs FFmpeg.

use std::env;
use std::fs;
use std::process;

use revontulet::Error;
use revontulet::RenderSettings;
use revontulet::source;
use revontulet::source::Decoder;
use revontulet::source::FilmGrain;
use revontulet_engine::Output;

use crate::common;

/// What the CPU decoders have to decode.
const DECODED: [&str; 32] = [
    "av1_container_colour.mkv",
    "av1_grain.mkv",
    "av1_plain.mkv",
    "ffv1_10bit.mkv",
    "ffv1_interlaced.mkv",
    "h264_422.mkv",
    "h264_bframes.mkv",
    "h264_container_colour.mkv",
    "h264_container_pixels.mkv",
    "h264_container_pixels.mp4",
    "h264_cropped.mp4",
    "h264_full_range.mp4",
    "h264_gray.mkv",
    "h264_hdr10.mkv",
    "h264_high10.mkv",
    "h264_intra_refresh.mkv",
    "h264_left_crop.mkv",
    "h264_odd_rate.mp4",
    "h264_open_gop.mkv",
    "h264_unspecified_colour.mkv",
    "h264_wide_pixels.mkv",
    "hevc_422_10bit.mkv",
    "hevc_container_colour.mkv",
    "hevc_hdr10.mp4",
    "hevc_left_crop.mkv",
    "hevc_open_gop.mkv",
    "hevc_wide_pixels.mkv",
    "variable_rate.mkv",
    "vp8_altref.webm",
    "vp9_10bit.webm",
    "vp9_altref.webm",
    "vp9_container_colour.webm",
];

/// What they have to turn down, and a part of the reason.
const REFUSED: [(&str, &str); 9] = [
    ("h264_444.mkv", "4:4:4"),
    ("h264_grain.mkv", "film grain"),
    ("h264_interlaced.mkv", "interlaced"),
    ("h264_open_gop.ts", "container"),
    ("h264_rgb.mkv", "RGB"),
    ("h264_slices.mkv", "several slices"),
    ("hevc_grain.mkv", "film grain"),
    ("mpeg2.ts", "container"),
    ("mpeg4_bframes.avi", "container"),
];

#[test]
fn clips_decode_exactly() {
    for name in DECODED {
        let settings = common::settings(Decoder::Cpu);
        common::check(name, &format!("{name}.crc"), &settings);
    }
}

#[test]
fn clips_without_their_film_grain_decode_exactly() {
    let mut settings = common::settings(Decoder::Cpu);
    settings.film_grain = FilmGrain::Remove;
    for name in [
        "av1_grain.mkv",
        "h264_grain.mkv",
        "hevc_grain.mkv",
        common::LATE_GRAIN,
    ] {
        common::check(name, &format!("{name}.nograin.crc"), &settings);
    }
}

#[test]
fn a_later_failure_spares_the_frames_before_it() {
    common::check_late_grain(Decoder::Cpu);
}

#[test]
fn other_clips_are_turned_down_with_a_reason() {
    for (name, part) in REFUSED {
        let clip = common::clip_file(name);
        match source::open_with(clip, &common::settings(Decoder::Cpu)) {
            Err(Error::Open { reason, .. }) => {
                assert!(reason.contains(part), "{name}: {reason}");
            }
            other => panic!("{name}: {other:?}"),
        }
    }
}

#[test]
fn every_clip_is_in_one_of_the_lists() {
    let folder = common::clip_file("");
    for entry in fs::read_dir(folder).expect("the test clips are there") {
        let name = entry.expect("a readable folder").file_name();
        let name = name.into_string().expect("plain names");
        let is_listed = DECODED.contains(&name.as_str())
            || name == common::LATE_GRAIN
            || REFUSED.iter().any(|(refused, _)| *refused == name);
        assert!(is_listed || name.ends_with(".crc"), "{name}");
    }
}

#[test]
fn ffmpeg_describes_the_clips_alike() {
    common::compare_descriptions(DECODED, &common::settings(Decoder::Cpu));
}

/// VP8 never reaches the GPU, so this holds on every machine.
#[test]
fn auto_uses_the_cpu_and_says_so() {
    if common::open_as_message_child() {
        return;
    }
    let messages = common::messages("auto_uses_the_cpu", "vp8_altref.webm", "stderr");
    let expected = "revontulet: vp8_altref.webm: decoding with vp8-decoder on the CPU, \
                    not Vulkan: GPUs do not decode VP8";
    assert!(messages.contains(expected), "{messages}");
}

/// Damaged copies of a clip for each codec.
const COPIES: u32 = 24;
/// Damage starts here, behind the containers' headers.
const HEADERS: usize = 2000;

/// Damaged packets give errors or pictures, never a panic or endless work.
#[test]
fn damaged_clips_never_panic() {
    let copy = env::temp_dir().join(format!("revontulet-damaged-{}.mkv", process::id()));
    // Xorshift: the same damage in every run.
    let mut state = 0x9E37_79B9_u32;
    let mut below = |limit: usize| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        usize::try_from(state).expect("at least 32 bits") % limit
    };
    let mut decoded = 0;
    for name in [
        "av1_grain.mkv",
        "ffv1_10bit.mkv",
        "h264_bframes.mkv",
        "hevc_open_gop.mkv",
        "vp8_altref.webm",
        "vp9_altref.webm",
    ] {
        let clip = fs::read(common::clip_file(name)).expect("the clip is there");
        for number in 0..COPIES {
            let mut data = clip.clone();
            for _ in 0..=below(6) {
                let position = HEADERS + below(data.len() - HEADERS);
                data[position] ^= 1 << below(8);
            }
            fs::write(&copy, &data).expect("the temporary folder is writable");
            let Ok(clip) = source::open_with(&copy, &common::settings(Decoder::Cpu)) else {
                continue;
            };
            let frames = (0..clip.info().frame_count).collect::<Vec<_>>();
            let settings = RenderSettings::default();
            let output = Output::start(&clip, frames, &settings).expect("a valid graph");
            for frame in output {
                match frame {
                    Ok(_) => decoded += 1,
                    Err(error) => {
                        let text = error.to_string();
                        assert!(!text.contains("panicked"), "{name}, copy {number}: {text}");
                    }
                }
            }
        }
    }
    // A file left behind in the temporary folder does no harm.
    let _ = fs::remove_file(&copy);
    assert!(decoded > 1000, "only {decoded} frames came out");
}

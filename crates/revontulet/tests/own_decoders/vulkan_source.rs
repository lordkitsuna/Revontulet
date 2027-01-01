//! Milestone 4: the GPU decodes the test clips exactly as FFmpeg does, in order
//! and out of order. Skipped without a Vulkan Video device, unless
//! `REVONTULET_REQUIRE_GPU` is set. Comparing properties needs FFmpeg.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use revontulet::Clip;
use revontulet::ClipInfo;
use revontulet::ColourDescription;
use revontulet::Error;
use revontulet::Filter;
use revontulet::FiltersExt;
use revontulet::Frame;
use revontulet::GpuFilter;
use revontulet::GpuInputs;
use revontulet::GpuWork;
use revontulet::Inputs;
use revontulet::RenderContext;
use revontulet::RenderSettings;
use revontulet::Requests;
use revontulet::Result;
use revontulet::source;
use revontulet::source::Decoder;
use revontulet::source::FilmGrain;
use revontulet::source::IndexCache;
use revontulet_engine::Output;
use revontulet_vulkan::GpuError;
use revontulet_vulkan::VideoDevice;

use crate::common;

/// What Vulkan has to decode.
const DECODED: [&str; 22] = [
    "av1_container_colour.mkv",
    "av1_plain.mkv",
    "h264_bframes.mkv",
    "h264_container_colour.mkv",
    "h264_container_pixels.mkv",
    "h264_container_pixels.mp4",
    "h264_cropped.mp4",
    "h264_full_range.mp4",
    "h264_hdr10.mkv",
    "h264_intra_refresh.mkv",
    "h264_left_crop.mkv",
    "h264_odd_rate.mp4",
    "h264_open_gop.mkv",
    "h264_slices.mkv",
    "h264_unspecified_colour.mkv",
    "h264_wide_pixels.mkv",
    "hevc_container_colour.mkv",
    "hevc_hdr10.mp4",
    "hevc_left_crop.mkv",
    "hevc_open_gop.mkv",
    "hevc_wide_pixels.mkv",
    "variable_rate.mkv",
];

/// What it has to turn down, and a part of the reason.
const REFUSED: [(&str, &str); 16] = [
    ("av1_grain.mkv", "film grain"),
    ("ffv1_10bit.mkv", "FFV1"),
    ("ffv1_interlaced.mkv", "FFV1"),
    ("h264_422.mkv", "4:2:0"),
    ("h264_444.mkv", "4:2:0"),
    ("h264_grain.mkv", "film grain"),
    ("h264_gray.mkv", "4:2:0"),
    ("h264_high10.mkv", "bit depths"),
    ("h264_interlaced.mkv", "interlaced"),
    ("h264_open_gop.ts", "container"),
    ("h264_rgb.mkv", "4:2:0"),
    ("hevc_422_10bit.mkv", "4:2:0"),
    ("hevc_grain.mkv", "film grain"),
    ("mpeg2.ts", "container"),
    ("mpeg4_bframes.avi", "container"),
    ("vp8_altref.webm", "VP8"),
];

/// What drivers that decode it wrong turn down, and how the reason begins for them.
const REFUSED_BY_SOME: [(&str, &[&str]); 3] = [
    ("vp9_10bit.webm", &["RADV decodes", "Mesa's Intel driver"]),
    ("vp9_altref.webm", &["Mesa's Intel driver"]),
    ("vp9_container_colour.webm", &["Mesa's Intel driver"]),
];

/// All that the driver of this GPU has to decode.
fn decoded_here() -> Vec<&'static str> {
    let mut names = DECODED.to_vec();
    for (name, drivers) in REFUSED_BY_SOME {
        match source::open_with(common::clip_file(name), &common::settings(Decoder::Vulkan)) {
            Ok(_) => names.push(name),
            Err(error) => {
                let error = error.to_string();
                let is_known = drivers.iter().any(|driver| error.contains(driver));
                assert!(is_known, "{name}: {error}");
            }
        }
    }
    names
}

/// Whether there is a GPU to test. Says why if not.
fn has_gpu() -> bool {
    match VideoDevice::shared().and_then(|device| device.check_decodes_video()) {
        Ok(()) => true,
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
            false
        }
        Err(error) => panic!("opening the device failed: {error}"),
    }
}

#[test]
fn clips_decode_exactly() {
    if !has_gpu() {
        return;
    }
    for name in decoded_here() {
        common::check(
            name,
            &format!("{name}.crc"),
            &common::settings(Decoder::Vulkan),
        );
    }
}

/// Hands on the frames of a clip, on the GPU if there is one.
struct Unchanged {
    output: ClipInfo,
}

impl Filter for Unchanged {
    fn name(&self) -> &'static str {
        "test.unchanged"
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
    }

    fn render(&self, _n: usize, _inputs: &Inputs, _context: &RenderContext<'_>) -> Result<Frame> {
        unreachable!("this test needs the GPU")
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Unchanged {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let frame = inputs.get(0, n)?;
        Ok(GpuWork::same(&frame, frame.properties().clone()))
    }
}

/// Behind a GPU filter, pictures do not pass through main memory on their way
/// out of the decoder.
#[test]
fn clips_decode_exactly_for_filters_on_the_gpu() {
    if !has_gpu() {
        return;
    }
    let settings = common::settings(Decoder::Vulkan);
    for name in decoded_here() {
        let clip = common::open(name, &settings);
        // It is not in the way.
        let clip = clip.set_colour(ColourDescription::default());
        let filter = Unchanged {
            output: clip.info().clone(),
        };
        let clip = Clip::from_filter(vec![clip], filter);
        let mut output =
            Output::start(&clip, vec![0], &RenderSettings::default()).expect("the graph is valid");
        output.next().expect("one frame").expect("it decodes");
        // The filter makes nothing there, so the decoder did.
        let memory = output.gpu_memory().expect("there is a GPU filter");
        assert!(memory.peak() > 0, "{name} came from main memory");
        common::check_clip(name, &format!("{name}.crc"), &clip);
    }
}

/// Every thread has its own decoder on the one device that they share.
#[test]
fn videos_decode_at_the_same_time() {
    if !has_gpu() {
        return;
    }
    let first = VideoDevice::shared().expect("there is a GPU");
    std::thread::scope(|scope| {
        for name in [
            "av1_plain.mkv",
            "h264_bframes.mkv",
            "av1_plain.mkv",
            "h264_bframes.mkv",
        ] {
            scope.spawn(move || {
                common::check(
                    name,
                    &format!("{name}.crc"),
                    &common::settings(Decoder::Vulkan),
                );
            });
        }
    });
    let second = VideoDevice::shared().expect("there is a GPU");
    assert!(Arc::ptr_eq(&first, &second), "one device serves all");
}

/// Reading ahead comes upon a frame that needs film grain. Those before it are
/// still good, and the error names the right one.
#[test]
fn a_later_failure_spares_the_frames_before_it() {
    if !has_gpu() {
        return;
    }
    common::check_late_grain(Decoder::Vulkan);
}

#[test]
fn clips_without_their_film_grain_decode_exactly() {
    if !has_gpu() {
        return;
    }
    let mut settings = common::settings(Decoder::Vulkan);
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
fn other_clips_are_turned_down_with_a_reason() {
    if !has_gpu() {
        return;
    }
    for (name, part) in REFUSED {
        let result = source::open_with(common::clip_file(name), &common::settings(Decoder::Vulkan));
        match result {
            Err(Error::Open { reason, .. }) => {
                assert!(reason.contains(part), "{name}: {reason}");
            }
            other => panic!("{name}: {other:?}"),
        }
        // Without the demand for Vulkan, they open all the same.
        common::open(name, &common::settings(Decoder::Auto));
    }
}

#[test]
fn every_clip_is_in_one_of_the_lists() {
    let folder = common::clip_file("");
    for entry in fs::read_dir(folder).expect("the test clips are there") {
        let name = entry.expect("a readable folder").file_name();
        let name = name.into_string().expect("plain names");
        let is_listed = DECODED.contains(&name.as_str())
            || REFUSED_BY_SOME.iter().any(|(some, _)| *some == name)
            || name == common::LATE_GRAIN
            || REFUSED.iter().any(|(refused, _)| *refused == name);
        assert!(is_listed || name.ends_with(".crc"), "{name}");
    }
}

#[test]
fn both_decoders_describe_a_clip_alike() {
    if !has_gpu() {
        return;
    }
    let mut without_grain = common::settings(Decoder::Vulkan);
    without_grain.film_grain = FilmGrain::Remove;
    let clips = decoded_here().into_iter().chain(["av1_grain.mkv"]);
    common::compare_descriptions(clips, &without_grain);
}

/// A kept index has to give the same frames as a new one.
#[test]
fn a_kept_index_works() {
    if !has_gpu() {
        return;
    }
    let folder = std::env::temp_dir().join(format!("revontulet-kept-{}", std::process::id()));
    let mut settings = common::settings(Decoder::Vulkan);
    settings.index_cache = IndexCache::Folder(folder.clone());
    let kept = || {
        let entries = fs::read_dir(&folder).expect("the folder was made");
        let mut files = Vec::new();
        for entry in entries {
            let entry = entry.expect("a readable folder");
            let changed = entry.metadata().and_then(|metadata| metadata.modified());
            files.push((entry.file_name(), changed.expect("a time")));
        }
        files
    };
    common::check("hevc_open_gop.mkv", "hevc_open_gop.mkv.crc", &settings);
    let first = kept();
    common::check("hevc_open_gop.mkv", "hevc_open_gop.mkv.crc", &settings);
    let second = kept();
    // A folder left behind in the temporary folder does no harm.
    let _ = fs::remove_dir_all(&folder);
    assert_eq!(first.len(), 1, "one file, one index");
    assert_eq!(first, second, "the index was used, not written again");
}

#[test]
fn the_chosen_decoder_is_named_on_standard_error() {
    if common::open_as_message_child() {
        return;
    }
    let test = "the_chosen_decoder_is_named";
    let expected = "revontulet: mpeg2.ts: decoding with FFmpeg, not Vulkan or the CPU: \
                    this container is not supported";
    assert!(
        common::messages(test, "mpeg2.ts", "stderr").contains(expected),
        "one line"
    );
    let quiet = common::messages(test, "mpeg2.ts", "off");
    assert!(!quiet.contains("revontulet:"), "none");
}

#[test]
fn a_missing_file_is_an_error() {
    let missing = Path::new("revontulet-no-such-file.mkv");
    for decoder in [Decoder::Auto, Decoder::Vulkan] {
        let result = source::open_with(missing, &common::settings(decoder));
        assert!(matches!(result, Err(Error::Open { .. })), "{result:?}");
    }
}

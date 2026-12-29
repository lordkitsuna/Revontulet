//! Milestone 4: the GPU decodes the test clips exactly as FFmpeg does, in order
//! and out of order. Skipped without a Vulkan Video device, unless
//! `REVONTULET_REQUIRE_GPU` is set. Comparing properties needs FFmpeg.

#![forbid(unsafe_code)]

use std::fs;
use std::num::NonZeroUsize;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;

use revontulet::CacheMode;
use revontulet::Clip;
use revontulet::Error;
use revontulet::Frame;
use revontulet::Rational;
use revontulet::RenderSettings;
use revontulet::source;
use revontulet::source::Decoder;
use revontulet::source::FilmGrain;
use revontulet::source::IndexCache;
use revontulet::source::Messages;
use revontulet::source::SourceSettings;
use revontulet_engine::Output;
use revontulet_testkit::checksum;
use revontulet_vulkan::GpuError;
use revontulet_vulkan::VideoDevice;

const FRAMES: usize = 48;

/// What Vulkan has to decode.
const DECODED: [&str; 19] = [
    "av1_container_colour.mkv",
    "av1_plain.mkv",
    "h264_bframes.mkv",
    "h264_container_colour.mkv",
    "h264_cropped.mp4",
    "h264_full_range.mp4",
    "h264_hdr10.mkv",
    "h264_intra_refresh.mkv",
    "h264_left_crop.mkv",
    "h264_odd_rate.mp4",
    "h264_open_gop.mkv",
    "h264_unspecified_colour.mkv",
    "hevc_container_colour.mkv",
    "hevc_hdr10.mp4",
    "hevc_left_crop.mkv",
    "hevc_open_gop.mkv",
    "variable_rate.mkv",
    "vp9_altref.webm",
    "vp9_container_colour.webm",
];

/// What it has to turn down, and a part of the reason.
const REFUSED: [(&str, &str); 13] = [
    ("av1_grain.mkv", "film grain"),
    ("ffv1_10bit.mkv", "V_FFV1"),
    ("h264_422.mkv", "4:2:0"),
    ("h264_444.mkv", "4:2:0"),
    ("h264_grain.mkv", "film grain"),
    ("h264_high10.mkv", "bit depths"),
    ("h264_interlaced.mkv", "interlaced"),
    ("h264_open_gop.ts", "container"),
    ("h264_rgb.mkv", "4:2:0"),
    ("hevc_grain.mkv", "film grain"),
    ("mpeg2.ts", "container"),
    ("mpeg4_bframes.avi", "container"),
    ("vp8_altref.webm", "V_VP8"),
];

/// Drivers that decode this wrong turn it down.
const REFUSED_BY_SOME: &str = "vp9_10bit.webm";
/// Asks for film grain in frames 18 to 23, none of which is a keyframe.
const LATE_GRAIN: &str = "h264_late_grain.mkv";
const LATE_GRAIN_START: usize = 18;

/// A file of the test clips. Cargo sets the variable when it runs a test;
/// whoever runs the test program alone, on another machine, sets it too.
fn clip_file(name: &str) -> PathBuf {
    let package = std::env::var_os("CARGO_MANIFEST_DIR")
        .map_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")), PathBuf::from);
    package.join("../../testdata/video").join(name)
}

fn settings(decoder: Decoder) -> SourceSettings {
    let mut settings = SourceSettings::default();
    settings.decoder = decoder;
    settings.index_cache = IndexCache::Off;
    settings.messages = Messages::Off;
    settings
}

/// Whether there is a GPU to test. Says why if not.
fn has_gpu() -> bool {
    match VideoDevice::open() {
        Ok(_) => true,
        Err(
            error @ (GpuError::NoLoader(_)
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

fn open(name: &str, settings: &SourceSettings) -> Clip {
    source::open_with(clip_file(name), settings).unwrap_or_else(|error| panic!("{name}: {error}"))
}

/// FFmpeg's checksums, one for each frame.
fn expected(name: &str) -> Vec<u32> {
    let text = fs::read_to_string(clip_file(name)).expect("every clip has checksums");
    text.lines()
        .map(|line| u32::from_str_radix(line, 16).expect("a checksum"))
        .collect()
}

fn frames(clip: &Clip, order: Vec<usize>, settings: &RenderSettings) -> Vec<Frame> {
    let output = Output::start(clip, order, settings).expect("a valid graph");
    output
        .collect::<Result<_, _>>()
        .expect("every frame decodes")
}

fn checksums(clip: &Clip, order: Vec<usize>, settings: &RenderSettings) -> Vec<u32> {
    let frames = frames(clip, order, settings);
    let sums = frames.iter().map(checksum).collect::<Result<_, _>>();
    sums.expect("checksums of our own frames")
}

/// One frame at a time and no cache, so that every step is a real seek.
fn one_by_one() -> RenderSettings {
    let mut settings = RenderSettings::default();
    settings.threads = NonZeroUsize::new(1);
    settings.memory_budget = 0;
    settings.cache = CacheMode::Off;
    settings
}

/// Checks a clip in order, then with jumps over all frames, then reading on
/// and skipping.
fn check(name: &str, checksum_file: &str, settings: &SourceSettings) {
    let clip = open(name, settings);
    let sums = expected(checksum_file);
    assert_eq!(clip.info().frame_count, FRAMES, "{name}: number of frames");
    let in_order = checksums(&clip, (0..FRAMES).collect(), &RenderSettings::default());
    assert_eq!(in_order, sums, "{name} in order");
    let mut order: Vec<usize> = (0..FRAMES).map(|n| (n * 29 + 47) % FRAMES).collect();
    order.extend([10, 11, 12, 13, 15, 40, 41, 0, 1]);
    let jumps: Vec<u32> = order.iter().map(|&n| sums[n]).collect();
    let found = checksums(&clip, order, &one_by_one());
    assert_eq!(found, jumps, "{name} out of order");
}

#[test]
fn clips_decode_exactly() {
    if !has_gpu() {
        return;
    }
    for name in DECODED {
        check(name, &format!("{name}.crc"), &settings(Decoder::Vulkan));
    }
    let name = REFUSED_BY_SOME;
    match source::open_with(clip_file(name), &settings(Decoder::Vulkan)) {
        Ok(_) => check(name, &format!("{name}.crc"), &settings(Decoder::Vulkan)),
        Err(error) => assert!(
            error.to_string().contains("not supported by the GPU"),
            "{error}"
        ),
    }
}

/// Reading ahead comes upon a frame that needs film grain. Those before it are
/// still good, and the error names the right one.
#[test]
fn a_later_failure_spares_the_frames_before_it() {
    if !has_gpu() {
        return;
    }
    let clip = open(LATE_GRAIN, &settings(Decoder::Vulkan));
    let good = checksums(&clip, (0..LATE_GRAIN_START).collect(), &one_by_one());
    let expected = expected(&format!("{LATE_GRAIN}.crc"));
    assert_eq!(
        good,
        expected[..LATE_GRAIN_START],
        "the frames without grain"
    );

    let later = checksums(&clip, vec![30, 24, 47], &one_by_one());
    let jumps = [30, 24, 47].map(|n: usize| expected[n]);
    assert_eq!(later, jumps, "frames after those with grain");

    let order = (0..FRAMES).collect::<Vec<_>>();
    let output = Output::start(&clip, order, &one_by_one()).expect("a valid graph");
    let results: Vec<_> = output.collect();
    assert_eq!(results.len(), LATE_GRAIN_START + 1, "it ends at the error");
    let Some(Err(Error::InFilter { source, .. })) = results.last() else {
        panic!("{:?}", results.last());
    };
    let Error::Decode { frame, reason, .. } = source.as_ref() else {
        panic!("{source:?}");
    };
    assert_eq!(*frame, LATE_GRAIN_START, "{reason}");
    assert!(reason.contains("film grain"), "{reason}");
}

#[test]
fn clips_without_their_film_grain_decode_exactly() {
    if !has_gpu() {
        return;
    }
    let mut settings = settings(Decoder::Vulkan);
    settings.film_grain = FilmGrain::Remove;
    for name in [
        "av1_grain.mkv",
        "h264_grain.mkv",
        "hevc_grain.mkv",
        LATE_GRAIN,
    ] {
        check(name, &format!("{name}.nograin.crc"), &settings);
    }
}

#[test]
fn other_clips_are_turned_down_with_a_reason() {
    if !has_gpu() {
        return;
    }
    for (name, part) in REFUSED {
        let result = source::open_with(clip_file(name), &settings(Decoder::Vulkan));
        match result {
            Err(Error::Open { reason, .. }) => {
                assert!(reason.contains(part), "{name}: {reason}");
            }
            other => panic!("{name}: {other:?}"),
        }
        // Without the demand for Vulkan, they open all the same.
        open(name, &settings(Decoder::Auto));
    }
}

#[test]
fn every_clip_is_in_one_of_the_lists() {
    let folder = clip_file("");
    for entry in fs::read_dir(folder).expect("the test clips are there") {
        let name = entry.expect("a readable folder").file_name();
        let name = name.into_string().expect("plain names");
        let is_listed = DECODED.contains(&name.as_str())
            || [REFUSED_BY_SOME, LATE_GRAIN].contains(&name.as_str())
            || REFUSED.iter().any(|(refused, _)| *refused == name);
        assert!(is_listed || name.ends_with(".crc"), "{name}");
    }
}

/// Whether two durations are at most a millisecond apart. FFmpeg 9 rounds those
/// in Matroska files, older ones cut them off.
fn is_rounded_alike(ours: Option<Rational>, theirs: Option<Rational>) -> bool {
    let thousandths =
        |time: Option<Rational>| time.map(|time| time.numerator * 1000 / time.denominator);
    match (thousandths(ours), thousandths(theirs)) {
        (Some(ours), Some(theirs)) => (ours - theirs).abs() <= 1,
        _ => false,
    }
}

#[test]
fn both_decoders_describe_a_clip_alike() {
    if !has_gpu() {
        return;
    }
    let mut without_grain = settings(Decoder::Vulkan);
    without_grain.film_grain = FilmGrain::Remove;
    let mut differences = Vec::new();
    for name in DECODED.into_iter().chain(["av1_grain.mkv"]) {
        let ours = open(name, &without_grain);
        let theirs = open(name, &settings(Decoder::Ffmpeg));
        if ours.info() != theirs.info() {
            differences.push(format!("{name}: {:?}, {:?}", ours.info(), theirs.info()));
        }
        let order = vec![0, 1, FRAMES - 1];
        let ours = frames(&ours, order.clone(), &RenderSettings::default());
        let theirs = frames(&theirs, order, &RenderSettings::default());
        for (ours, theirs) in ours.iter().zip(&theirs) {
            let mut expected = theirs.properties().clone();
            if is_rounded_alike(ours.properties().duration, expected.duration) {
                expected.duration = ours.properties().duration;
            }
            if *ours.properties() != expected {
                differences.push(format!(
                    "{name}:\n{:?}\n{:?}",
                    ours.properties(),
                    theirs.properties()
                ));
            }
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

/// A kept index has to give the same frames as a new one.
#[test]
fn a_kept_index_works() {
    if !has_gpu() {
        return;
    }
    let folder = std::env::temp_dir().join(format!("revontulet-kept-{}", std::process::id()));
    let mut settings = settings(Decoder::Vulkan);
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
    check("hevc_open_gop.mkv", "hevc_open_gop.mkv.crc", &settings);
    let first = kept();
    check("hevc_open_gop.mkv", "hevc_open_gop.mkv.crc", &settings);
    let second = kept();
    // A folder left behind in the temporary folder does no harm.
    let _ = fs::remove_dir_all(&folder);
    assert_eq!(first.len(), 1, "one file, one index");
    assert_eq!(first, second, "the index was used, not written again");
}

/// The part of the message test that runs in a process of its own, because
/// only its standard error can be read.
const MESSAGE_CHILD: &str = "REVONTULET_MESSAGE_CHILD";

#[test]
fn the_chosen_decoder_is_named_on_standard_error() {
    let mut settings = settings(Decoder::Auto);
    if let Some(mode) = std::env::var_os(MESSAGE_CHILD) {
        if mode == "stderr" {
            settings.messages = Messages::Stderr;
        }
        open("mpeg2.ts", &settings);
        return;
    }
    let messages = |mode: &str| {
        let program = std::env::current_exe().expect("this test has a path");
        let output = Command::new(program)
            .args(["the_chosen_decoder", "--nocapture"])
            .env(MESSAGE_CHILD, mode)
            .output()
            .expect("it runs again");
        assert!(output.status.success(), "{output:?}");
        String::from_utf8_lossy(&output.stderr).into_owned()
    };
    let expected = "revontulet: mpeg2.ts: decoding with FFmpeg, not Vulkan: \
                    this container is not supported";
    assert!(messages("stderr").contains(expected), "one line");
    assert!(!messages("off").contains("revontulet:"), "none");
}

#[test]
fn a_missing_file_is_an_error() {
    let missing = Path::new("revontulet-no-such-file.mkv");
    for decoder in [Decoder::Auto, Decoder::Vulkan] {
        let result = source::open_with(missing, &settings(decoder));
        assert!(matches!(result, Err(Error::Open { .. })), "{result:?}");
    }
}

//! What the tests of our own decoders share.

use std::fs;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::process::Command;

use revontulet::CacheMode;
use revontulet::Clip;
use revontulet::ColourPrimaries;
use revontulet::Error;
use revontulet::Frame;
use revontulet::MatrixCoefficients;
use revontulet::Rational;
use revontulet::RenderSettings;
use revontulet::TransferFunction;
use revontulet::source;
use revontulet::source::Decoder;
use revontulet::source::IndexCache;
use revontulet::source::Messages;
use revontulet::source::SourceSettings;
use revontulet_engine::Output;
use revontulet_testkit::checksum;

pub(crate) const FRAMES: usize = 48;

/// Asks for film grain in frames 18 to 23, none of which is a keyframe.
pub(crate) const LATE_GRAIN: &str = "h264_late_grain.mkv";
const LATE_GRAIN_START: usize = 18;

/// A file of the test clips. Cargo sets the variable when it runs a test;
/// whoever runs the test program alone, on another machine, sets it too.
pub(crate) fn clip_file(name: &str) -> PathBuf {
    let package = std::env::var_os("CARGO_MANIFEST_DIR")
        .map_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")), PathBuf::from);
    package.join("../../testdata/video").join(name)
}

pub(crate) fn settings(decoder: Decoder) -> SourceSettings {
    let mut settings = SourceSettings::default();
    settings.decoder = decoder;
    settings.index_cache = IndexCache::Off;
    settings.messages = Messages::Off;
    settings
}

pub(crate) fn open(name: &str, settings: &SourceSettings) -> Clip {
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
pub(crate) fn one_by_one() -> RenderSettings {
    let mut settings = RenderSettings::default();
    settings.threads = NonZeroUsize::new(1);
    settings.memory_budget = 0;
    settings.cache = CacheMode::Off;
    settings
}

pub(crate) fn check(name: &str, checksum_file: &str, settings: &SourceSettings) {
    check_clip(name, checksum_file, &open(name, settings));
}

/// Checks a clip in order, then with jumps over all frames, then reading on
/// and skipping.
pub(crate) fn check_clip(name: &str, checksum_file: &str, clip: &Clip) {
    let sums = expected(checksum_file);
    assert_eq!(clip.info().frame_count, FRAMES, "{name}: number of frames");
    let in_order = checksums(clip, (0..FRAMES).collect(), &RenderSettings::default());
    assert_eq!(in_order, sums, "{name} in order");
    let mut order: Vec<usize> = (0..FRAMES).map(|n| (n * 29 + 47) % FRAMES).collect();
    order.extend([10, 11, 12, 13, 15, 40, 41, 0, 1]);
    let jumps: Vec<u32> = order.iter().map(|&n| sums[n]).collect();
    let found = checksums(clip, order, &one_by_one());
    assert_eq!(found, jumps, "{name} out of order");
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

/// Compares the clips' properties with those that FFmpeg finds.
pub(crate) fn compare_descriptions<'clip>(
    clips: impl IntoIterator<Item = &'clip str>,
    ours_settings: &SourceSettings,
) {
    let mut differences = Vec::new();
    for name in clips {
        let ours = open(name, ours_settings);
        let theirs = open(name, &settings(Decoder::Ffmpeg));
        if ours.info() != theirs.info() {
            differences.push(format!("{name}: {:?}, {:?}", ours.info(), theirs.info()));
        }
        let order = vec![0, 1, FRAMES - 1];
        let ours = frames(&ours, order.clone(), &RenderSettings::default());
        let theirs = frames(&theirs, order, &RenderSettings::default());
        for (ours, theirs) in ours.iter().zip(&theirs) {
            let mut expected = theirs.properties().clone();
            if name == "av1_container_colour.mkv"
                && expected.colour.primaries == ColourPrimaries::Unspecified
            {
                // FFmpeg before version 8 leaves out what the container says.
                expected.colour.primaries = ColourPrimaries::Bt2020;
                expected.colour.transfer = TransferFunction::Pq;
                expected.colour.matrix = MatrixCoefficients::Bt2020NonConstant;
            }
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

/// Those before the grain are still good, and the error names the right one.
pub(crate) fn check_late_grain(decoder: Decoder) {
    let clip = open(LATE_GRAIN, &settings(decoder));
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

/// The parts of the message tests that run in a process of their own, because
/// only its standard error can be read.
const CHILD_MODE: &str = "REVONTULET_MESSAGE_CHILD";
const CHILD_CLIP: &str = "REVONTULET_MESSAGE_CLIP";

/// Opens the clip and returns true if this is such a process.
pub(crate) fn open_as_message_child() -> bool {
    let (Some(mode), Ok(clip)) = (std::env::var_os(CHILD_MODE), std::env::var(CHILD_CLIP)) else {
        return false;
    };
    let mut settings = settings(Decoder::Auto);
    if mode == "stderr" {
        settings.messages = Messages::Stderr;
    }
    open(&clip, &settings);
    true
}

/// Runs a message test again, in a process of its own, and returns what it
/// prints.
pub(crate) fn messages(test: &str, clip: &str, mode: &str) -> String {
    let program = std::env::current_exe().expect("this test has a path");
    let output = Command::new(program)
        .args([test, "--nocapture"])
        .env(CHILD_MODE, mode)
        .env(CHILD_CLIP, clip)
        .output()
        .expect("it runs again");
    assert!(output.status.success(), "{output:?}");
    String::from_utf8_lossy(&output.stderr).into_owned()
}

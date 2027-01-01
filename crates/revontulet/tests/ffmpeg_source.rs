//! Milestone 3: every test clip decodes exactly, in order and out of order.
//! Needs `ffmpeg` and `ffprobe`. `scripts/gen-test-clips.py` made the clips.

#![forbid(unsafe_code)]

use std::fs;
use std::net::TcpListener;
use std::num::NonZeroUsize;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Mutex;
use std::thread;

use revontulet::CacheMode;
use revontulet::ChromaLocation;
use revontulet::Clip;
use revontulet::ColourPrimaries;
use revontulet::ColourRange;
use revontulet::Error;
use revontulet::FieldOrder;
use revontulet::Frame;
use revontulet::Rational;
use revontulet::RenderSettings;
use revontulet::TransferFunction;
use revontulet::WriteY4mExt;
use revontulet::source;
use revontulet::source::Decoder;
use revontulet::source::FilmGrain;
use revontulet::source::IndexCache;
use revontulet::source::Indexing;
use revontulet::source::SourceSettings;
use revontulet_engine::Output;
use revontulet_testkit::checksum;

const FRAMES: usize = 48;
const FILM: Rational = Rational::new(24_000, 1001);

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/video")
}

/// FFmpeg, whatever else could decode, and the user's cache folder left alone.
fn settings() -> SourceSettings {
    let mut settings = SourceSettings::default();
    settings.decoder = Decoder::Ffmpeg;
    settings.index_cache = IndexCache::Off;
    settings
}

fn open(name: &str) -> Clip {
    source::open_with(folder().join(name), &settings()).expect("a test clip opens")
}

fn clips() -> Vec<String> {
    let mut names = Vec::new();
    for entry in fs::read_dir(folder()).expect("the test clips are there") {
        let name = entry.expect("a readable folder").file_name();
        let name = name.into_string().expect("plain names");
        if !name.ends_with(".crc") {
            names.push(name);
        }
    }
    assert!(names.len() >= 23, "only {} clips found", names.len());
    names
}

/// FFmpeg's checksums, one for each frame.
fn expected(name: &str) -> Vec<u32> {
    let text = fs::read_to_string(folder().join(name)).expect("every clip has checksums");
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

/// Runs `check` for every clip, several at a time.
fn for_every_clip(check: impl Fn(&str) + Sync) {
    let names = Mutex::new(clips());
    let threads = thread::available_parallelism().map_or(4, NonZeroUsize::get);
    thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let Some(name) = names.lock().expect("no panic in between").pop() else {
                        return;
                    };
                    check(&name);
                }
            });
        }
    });
}

#[test]
fn every_clip_decodes_exactly_in_order() {
    for_every_clip(|name| {
        let clip = open(name);
        assert_eq!(clip.info().frame_count, FRAMES, "{name}: number of frames");
        let order = (0..FRAMES).collect();
        let found = checksums(&clip, order, &RenderSettings::default());
        assert_eq!(found, expected(&format!("{name}.crc")), "{name}");
    });
}

#[test]
fn every_clip_decodes_exactly_out_of_order() {
    // One frame at a time and no cache, so that every step is a real seek.
    let mut one_by_one = RenderSettings::default();
    one_by_one.threads = NonZeroUsize::new(1);
    one_by_one.memory_budget = 0;
    one_by_one.cache = CacheMode::Off;
    // Jumps back and forth over all frames, then reads on and skips.
    let mut order: Vec<usize> = (0..FRAMES).map(|n| (n * 29 + 47) % FRAMES).collect();
    order.extend([10, 11, 12, 13, 15, 40, 41, 0, 1]);
    for_every_clip(|name| {
        let sums = expected(&format!("{name}.crc"));
        let expected: Vec<u32> = order.iter().map(|&n| sums[n]).collect();
        let found = checksums(&open(name), order.clone(), &one_by_one);
        assert_eq!(found, expected, "{name}");
    });
}

#[test]
fn decoding_the_index_lists_the_same_frames() {
    let mut settings = settings();
    settings.indexing = Indexing::Decode;
    for_every_clip(|name| {
        let decoded = source::open_with(folder().join(name), &settings).expect("it opens");
        let listed = open(name);
        assert_eq!(decoded.info(), listed.info(), "{name}");
        let order = vec![0, 20, FRAMES - 1];
        let left = frames(&decoded, order.clone(), &RenderSettings::default());
        let right = frames(&listed, order, &RenderSettings::default());
        for (left, right) in left.iter().zip(&right) {
            assert_eq!(left.properties(), right.properties(), "{name}");
        }
    });
}

#[test]
fn film_grain_can_be_removed() {
    let mut settings = settings();
    settings.film_grain = FilmGrain::Remove;
    for name in ["av1_grain.mkv", "h264_grain.mkv", "hevc_grain.mkv"] {
        let clip = source::open_with(folder().join(name), &settings).expect("it opens");
        let order = (0..FRAMES).collect();
        let found = checksums(&clip, order, &RenderSettings::default());
        assert_eq!(found, expected(&format!("{name}.nograin.crc")), "{name}");
        assert_ne!(found, expected(&format!("{name}.crc")), "{name} has grain");
    }
}

fn first(clip: &Clip) -> Frame {
    frames(clip, vec![0], &RenderSettings::default()).remove(0)
}

#[test]
fn properties_come_from_the_file() {
    let hdr = open("hevc_hdr10.mp4");
    let frame = first(&hdr);
    let properties = frame.properties();
    assert_eq!(properties.colour.primaries, ColourPrimaries::Bt2020);
    assert_eq!(properties.colour.transfer, TransferFunction::Pq);
    assert_eq!(properties.colour.range, ColourRange::Limited);
    let light = properties.hdr.content_light.expect("it has light levels");
    assert_eq!((light.max_content, light.max_frame_average), (1000, 400));
    let display = properties
        .hdr
        .mastering_display
        .expect("it names the display");
    let brightest = display.max_luminance.and_then(Rational::reduced);
    assert_eq!(brightest, Some(Rational::new(1000, 1)));
    let red = display.red.and_then(|red| red.x.reduced());
    assert_eq!(red, Rational::new(34_000, 50_000).reduced());

    let full = first(&open("h264_full_range.mp4"));
    assert_eq!(full.properties().colour.range, ColourRange::Full);
    let interlaced = first(&open("h264_interlaced.mkv"));
    assert_eq!(interlaced.properties().field_order, FieldOrder::TopFirst);
    let progressive = first(&open("h264_bframes.mkv"));
    let properties = progressive.properties();
    assert_eq!(properties.field_order, FieldOrder::Progressive);
    assert_eq!(properties.colour.chroma_location, ChromaLocation::Left);
    assert_eq!(properties.colour.primaries, ColourPrimaries::Unspecified);
}

#[test]
fn times_are_exact() {
    // MP4 keeps the exact rate, Matroska rounds to milliseconds.
    let clip = open("h264_cropped.mp4");
    assert_eq!(clip.info().frame_rate, Some(FILM));
    let decoded = frames(&clip, vec![0, 1, 47], &RenderSettings::default());
    let time = |frame: &Frame| frame.properties().timestamp.expect("it has a time");
    assert_eq!(time(&decoded[0]), Rational::new(0, 1));
    assert_eq!(time(&decoded[1]), Rational::new(1001, 24_000));
    assert_eq!(time(&decoded[2]), Rational::new(47 * 1001, 24_000));
    let duration = decoded[2].properties().duration;
    assert_eq!(
        duration,
        Some(Rational::new(1001, 24_000)),
        "the last frame"
    );

    let clip = open("h264_bframes.mkv");
    assert_eq!(clip.info().frame_rate, Some(FILM), "despite rounded times");
    let decoded = frames(&clip, vec![1], &RenderSettings::default());
    assert_eq!(time(&decoded[0]), Rational::new(21, 500), "42 ms");
}

#[test]
fn a_variable_rate_is_not_called_constant() {
    let clip = open("variable_rate.mkv");
    assert_eq!(clip.info().frame_rate, None);
    let result = clip.write_y4m(Vec::new());
    assert!(
        matches!(result, Err(Error::InvalidArgument { .. })),
        "Y4M cannot hold it: {result:?}"
    );
}

#[test]
fn frames_without_times_are_counted() {
    let clip = open("mpeg4_bframes.avi");
    assert_eq!(clip.info().frame_rate, Some(FILM), "AVI has one rate");
    assert_eq!(first(&clip).properties().timestamp, None, "no guessing");
}

/// The tests of the other decoders compare with these.
#[test]
fn wide_pixels_are_found() {
    for (name, expected) in [
        ("h264_wide_pixels.mkv", [40, 33]),
        ("hevc_wide_pixels.mkv", [32, 27]),
        ("h264_container_pixels.mkv", [32, 27]),
        ("h264_container_pixels.mp4", [32, 27]),
        ("h264_bframes.mkv", [1, 1]),
    ] {
        let clip = source::open_with(folder().join(name), &settings()).expect("it opens");
        let [width, height] = expected;
        let found = first(&clip).properties().pixel_aspect;
        assert_eq!(found, Some(Rational::new(width, height)), "{name}");
    }
}

#[test]
fn a_missing_file_is_no_matter_of_decoders() {
    for decoder in [
        Decoder::Auto,
        Decoder::Cpu,
        Decoder::Vulkan,
        Decoder::Ffmpeg,
    ] {
        let mut settings = settings();
        settings.decoder = decoder;
        let error = source::open_with("no such file.mkv", &settings).expect_err("no file");
        let error = error.to_string();
        assert!(
            error.starts_with("cannot open no such file.mkv: "),
            "{error}"
        );
        assert!(!error.contains("decode"), "{error}");
    }
}

#[test]
fn a_missing_program_is_named() {
    let file = folder().join("h264_bframes.mkv");
    let mut settings = settings();
    settings.ffprobe = "revontulet-no-such-program".into();
    let error = source::open_with(&file, &settings).expect_err("ffprobe is missing");
    assert!(
        matches!(
            &error,
            Error::MissingFfmpeg { program, .. } if program == "ffprobe"
        ),
        "{error:?}"
    );
    settings.ffprobe = "ffprobe".into();
    settings.ffmpeg = "revontulet-no-such-program".into();
    let error = source::open_with(&file, &settings).expect_err("ffmpeg is missing");
    assert_eq!(
        error.to_string(),
        "decoding h264 needs ffmpeg, which was not found: install FFmpeg"
    );
}

/// A new folder that is deleted at the end.
struct TemporaryFolder(PathBuf);

impl TemporaryFolder {
    fn new(name: &str) -> Self {
        let name = format!("revontulet-{name}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::create_dir(&path).expect("a new folder");
        Self(path)
    }

    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, bytes).expect("a writable folder");
        path
    }
}

impl Drop for TemporaryFolder {
    fn drop(&mut self) {
        // A folder left behind in the temporary folder does no harm.
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn files_that_are_no_video_are_errors() {
    let temporary = TemporaryFolder::new("novideo");
    let clip = fs::read(folder().join("h264_cropped.mp4")).expect("a test clip");
    for file in [
        temporary.0.join("missing.mkv"),
        temporary.0.clone(),
        temporary.write("empty.mkv", b""),
        temporary.write("text.mkv", b"This is not a video."),
        temporary.write("cut.mp4", &clip[..clip.len() / 2]),
    ] {
        let result = source::open_with(&file, &settings());
        match result {
            Err(Error::Open { file: named, .. }) => assert_eq!(named, file),
            other => panic!("{}: {other:?}", file.display()),
        }
    }
}

#[test]
fn a_file_cannot_make_ffmpeg_use_the_network() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
    listener.set_nonblocking(true).expect("a working socket");
    let address = listener.local_addr().expect("it has an address");
    let playlist = format!(
        "#EXTM3U\n#EXT-X-TARGETDURATION:9\n#EXTINF:9,\nhttp://{address}/a.ts\n#EXT-X-ENDLIST\n"
    );
    let temporary = TemporaryFolder::new("playlist");
    let file = temporary.write("video.m3u8", playlist.as_bytes());
    let result = source::open_with(&file, &settings());
    assert!(matches!(result, Err(Error::Open { .. })), "{result:?}");
    assert!(listener.accept().is_err(), "FFmpeg connected");
}

#[test]
fn odd_file_names_work() {
    let temporary = TemporaryFolder::new("names");
    let bytes = fs::read(folder().join("h264_bframes.mkv")).expect("a test clip");
    let file = temporary.write("-i 100%d 'a' [b]:c,d|e\\é.mkv", &bytes);
    let clip = source::open_with(file, &settings()).expect("it opens");
    assert_eq!(
        checksum(&first(&clip)).ok(),
        Some(expected("h264_bframes.mkv.crc")[0])
    );
}

#[test]
fn the_index_is_kept_and_a_damaged_one_replaced() {
    let temporary = TemporaryFolder::new("cache");
    let cache = temporary.0.join("cache");
    let mut settings = settings();
    settings.index_cache = IndexCache::Folder(cache.clone());
    let file = folder().join("h264_open_gop.mkv");
    let fresh = source::open_with(&file, &settings).expect("it opens");
    let kept: Vec<_> = fs::read_dir(&cache).expect("a cache folder").collect();
    assert_eq!(kept.len(), 1, "one index is kept: {kept:?}");
    let kept = kept[0].as_ref().expect("a readable folder").path();
    let text = fs::read(&kept).expect("a readable index");
    let again = source::open_with(&file, &settings).expect("it opens");
    assert_eq!(again.info(), fresh.info());
    fs::write(&kept, &text[..text.len() / 2]).expect("a writable index");
    let repaired = source::open_with(&file, &settings).expect("it opens");
    assert_eq!(repaired.info(), fresh.info());
    assert_eq!(
        fs::read(&kept).expect("a readable index"),
        text,
        "rewritten"
    );
}

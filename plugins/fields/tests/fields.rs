//! The filters on generated clips, against FFmpeg's and on the GPU.

use std::io::Write;
use std::process::Command;
use std::process::Stdio;
use std::thread;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourPrimaries;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::Inputs;
use revontulet_api::PlaneLayout;
use revontulet_api::Rational;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::SampleFormat;
use revontulet_fields::DeinterlaceSettings;
use revontulet_fields::FieldChoice;
use revontulet_fields::FieldsExt;
use revontulet_testkit::Position;

const SIZE: (usize, usize) = (70, 36);
const FRAMES: usize = 5;

/// A pattern that moves with each field, with noise in one half and a part that stands
/// still.
fn pattern(at: Position) -> f32 {
    let field = 2 * at.frame + at.y % 2;
    let shift = if at.x + at.y < 30 { 0 } else { 3 * field };
    let (x, y) = ((at.x + shift) as f32, at.y as f32);
    let wave = (x * 0.35 + y * 0.6 + at.plane as f32).sin() * (y * 0.23).cos();
    let mixed = (at.x * 7919 + at.y * 104_729 + field * 1_299_709 + at.plane * 15_485_863) % 1009;
    let noise = if at.y > 18 {
        mixed as f32 / 1009.0 - 0.5
    } else {
        0.0
    };
    (0.5 + 0.4 * wave + 0.3 * noise).clamp(0.0, 1.0)
}

fn stated(order: FieldOrder) -> FrameProperties {
    let mut properties = FrameProperties::default();
    properties.field_order = order;
    properties.timestamp = Some(Rational::new(3, 1));
    properties.duration = Some(Rational::new(1001, 30_000));
    properties
}

fn scene(sample: SampleFormat, layout: PlaneLayout, order: FieldOrder) -> Clip {
    let shape = FrameShape::new(sample, layout, SIZE.0, SIZE.1);
    let mut info = ClipInfo::try_new(shape, FRAMES).expect("a valid clip");
    info.frame_rate = Some(Rational::new(30_000, 1001));
    let most = f32::from(sample.max_value().unwrap_or(1));
    revontulet_testkit::painted_clip(info, stated(order), move |at| (pattern(at) * most).floor())
}

/// The same with rows and frames as numbers: frame 2, row 5 is 25.
fn numbered(frames: usize, height: usize, order: FieldOrder) -> Clip {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 3, height);
    let mut info = ClipInfo::try_new(shape, frames).expect("a valid clip");
    info.frame_rate = Some(Rational::new(30_000, 1001));
    revontulet_testkit::painted_clip(info, stated(order), |at| (at.frame * 10 + at.y) as f32)
}

fn rendered(clip: &Clip, n: usize) -> Frame {
    revontulet_testkit::render_frame(clip, n).expect("the frame renders")
}

/// The first sample of each row.
fn rows(clip: &Clip, n: usize) -> Vec<u8> {
    let frame = rendered(clip, n);
    let rows = frame.rows::<u8>(0).expect("bytes");
    rows.map(|row| row[0]).collect()
}

/// All samples of all frames, as FFmpeg stores raw video.
fn raw(clip: &Clip) -> Vec<u8> {
    let mut bytes = Vec::new();
    for n in 0..clip.info().frame_count {
        let frame = rendered(clip, n);
        for plane in 0..clip.info().plane_count() {
            if clip.info().sample == SampleFormat::U8 {
                for row in frame.rows::<u8>(plane).expect("bytes") {
                    bytes.extend_from_slice(row);
                }
            } else {
                for row in frame.rows::<u16>(plane).expect("two bytes") {
                    bytes.extend(row.iter().flat_map(|sample| sample.to_le_bytes()));
                }
            }
        }
    }
    bytes
}

/// What FFmpeg makes of raw video.
fn filtered(input: Vec<u8>, pixels: &str, filter: &str) -> Vec<u8> {
    let size = format!("{}x{}", SIZE.0, SIZE.1);
    let mut child = Command::new("ffmpeg")
        .args([
            "-v", "error", "-f", "rawvideo", "-pix_fmt", pixels, "-s", &size,
        ])
        .args([
            "-r",
            "25",
            "-i",
            "-",
            "-vf",
            filter,
            "-fps_mode",
            "passthrough",
        ])
        .args(["-f", "rawvideo", "-pix_fmt", pixels, "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("the tests need ffmpeg");
    let mut to = child.stdin.take().expect("it is a pipe");
    let writer = thread::spawn(move || to.write_all(&input));
    let output = child.wait_with_output().expect("ffmpeg runs");
    writer
        .join()
        .expect("no panic")
        .expect("ffmpeg reads it all");
    assert!(output.status.success(), "ffmpeg failed on {filter}");
    output.stdout
}

/// Whether FFmpeg's bwdif makes this byte differently from VapourSynth's, which the
/// filter follows:
/// - It makes the first and last frame from one field, where the other repeats a frame.
/// - Above 8 bits, FFmpeg 8 (not 7) treats the second row and the last but one as the
///   outermost. `bwdif_gives_the_numbers_of_the_original` covers those.
fn differs_in_ffmpeg(info: &ClipInfo, place: usize, all: usize) -> bool {
    let frame = all / info.frame_count;
    if place < frame || place >= all - frame {
        return true;
    }
    if info.sample == SampleFormat::U8 {
        return false;
    }
    let mut place = place % frame;
    for plane in 0..info.plane_count() {
        let size = info.plane_size(plane).expect("the plane exists");
        let row = place / (2 * size.width);
        if row < size.height {
            return row == 1 || row + 2 == size.height;
        }
        place -= 2 * size.width * size.height;
    }
    false
}

#[test]
fn deinterlacing_equals_ffmpeg() {
    for (sample, layout, pixels) in [
        (SampleFormat::U8, PlaneLayout::Yuv420, "yuv420p"),
        (SampleFormat::U10, PlaneLayout::Yuv422, "yuv422p10le"),
        (SampleFormat::U16, PlaneLayout::Yuv444, "yuv444p16le"),
    ] {
        for (order, letter) in [
            (FieldOrder::TopFirst, "tff"),
            (FieldOrder::BottomFirst, "bff"),
        ] {
            let clip = scene(sample, layout, order);
            let input = raw(&clip);
            for both_fields in [false, true] {
                let mut settings = DeinterlaceSettings::default();
                settings.both_fields = both_fields;
                let rate = if both_fields { "field" } else { "frame" };
                let mut without = settings.clone();
                without.checks_rows = false;
                for (made, name) in [
                    (clip.clone().bwdif(&settings), format!("bwdif=send_{rate}")),
                    (clip.clone().yadif(&settings), format!("yadif=send_{rate}")),
                    (
                        clip.clone().yadif(&without),
                        format!("yadif=send_{rate}_nospatial"),
                    ),
                ] {
                    let made = made.expect("valid");
                    let expected = filtered(input.clone(), pixels, &format!("{name}:{letter}"));
                    let found = raw(&made);
                    assert_eq!(found.len(), expected.len(), "{name} {pixels}");
                    for place in 0..found.len() {
                        let is_skipped = name.starts_with("bwdif")
                            && differs_in_ffmpeg(made.info(), place, found.len());
                        assert!(
                            is_skipped || found[place] == expected[place],
                            "{name}:{letter} {pixels}, byte {place}"
                        );
                    }
                    revontulet_testkit::check_gpu(&made, 0.0);
                }
            }
        }
    }
}

#[test]
fn floats_and_guides_are_the_same_on_the_gpu() {
    let order = FieldOrder::TopFirst;
    let settings = DeinterlaceSettings::default();
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Rgb, SIZE.0, SIZE.1);
    let info = ClipInfo::try_new(shape, FRAMES).expect("a valid clip");
    let floats = revontulet_testkit::painted_clip(info, stated(order), pattern);
    let bytes = scene(SampleFormat::U8, PlaneLayout::Yuv420, order);
    for (clip, tolerance) in [(floats, 1e-5), (bytes, 0.0)] {
        let guide = clip.clone().yadif(&settings).expect("valid");
        let mut guided = settings.clone();
        guided.guide = Some(guide.clone());
        for made in [
            clip.clone().bwdif(&settings),
            clip.clone().bwdif(&guided),
            clip.yadif(&guided),
        ] {
            revontulet_testkit::check_gpu(&made.expect("valid"), tolerance);
        }
        revontulet_testkit::check_gpu(&guide, tolerance);
    }
}

/// Frame 1 in 10 bits, from the formulas of `Bwdif.cpp`.
const BWDIF: [[u16; 9]; 12] = [
    [0, 37, 148, 333, 923, 232, 639, 96, 651],
    [422, 513, 226, 337, 959, 299, 738, 226, 813],
    [844, 944, 94, 342, 995, 367, 837, 357, 975],
    [738, 712, 305, 346, 519, 434, 596, 660, 797],
    [664, 827, 40, 351, 43, 502, 356, 963, 620],
    [273, 791, 525, 314, 166, 775, 485, 521, 361],
    [484, 710, 1010, 360, 460, 982, 554, 200, 265],
    [394, 553, 745, 537, 537, 530, 136, 522, 427],
    [304, 593, 956, 714, 532, 93, 73, 806, 589],
    [425, 534, 902, 718, 568, 333, 172, 597, 411],
    [124, 476, 902, 723, 604, 573, 271, 388, 234],
    [273, 476, 707, 723, 604, 573, 271, 388, 234],
];

#[test]
fn bwdif_gives_the_numbers_of_the_original() {
    let shape = FrameShape::new(SampleFormat::U10, PlaneLayout::Grey, 9, 12);
    let info = ClipInfo::try_new(shape, 3).expect("a valid clip");
    let paint = |at: Position| {
        let moved = if at.x > 3 { at.frame * 331 } else { 0 };
        let rows = at.y * 211 * (1 + at.frame % 2);
        ((at.x * at.x * 37 + rows + moved + (at.x * at.y * 53) % 97 * 7) % 1024) as f32
    };
    let clip = revontulet_testkit::painted_clip(info, stated(FieldOrder::TopFirst), paint);
    let mut settings = DeinterlaceSettings::default();
    settings.both_fields = false;
    let frame = rendered(&clip.bwdif(&settings).expect("valid"), 1);
    for (y, (row, expected)) in frame
        .rows::<u16>(0)
        .expect("10 bits")
        .zip(BWDIF)
        .enumerate()
    {
        assert_eq!(row, expected, "row {y}");
    }
}

/// Floats follow the same formulas as whole numbers, so they are close.
#[test]
fn floats_agree_with_16_bits() {
    let order = FieldOrder::BottomFirst;
    let whole = scene(SampleFormat::U16, PlaneLayout::Grey, order);
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, SIZE.0, SIZE.1);
    let info = ClipInfo::try_new(shape, FRAMES).expect("a valid clip");
    let paint = |at: Position| (pattern(at) * 65_535.0).floor() / 65_535.0;
    let floats = revontulet_testkit::painted_clip(info, stated(order), paint);
    let settings = DeinterlaceSettings::default();
    let (whole, floats) = (whole.bwdif(&settings), floats.bwdif(&settings));
    let (whole, floats) = (
        rendered(&whole.expect("valid"), 5),
        rendered(&floats.expect("valid"), 5),
    );
    for (whole, floats) in whole
        .rows::<u16>(0)
        .expect("16 bits")
        .zip(floats.rows::<f32>(0).expect("floats"))
    {
        for (&whole, float) in whole.iter().zip(floats) {
            let float = (float * 65_535.0).clamp(0.0, 65_535.0);
            assert!((f32::from(whole) - float).abs() < 3.0, "{whole} {float}");
        }
    }
}

/// Row 5 of frame 1 lies between 5 and 15 of the fields around, and may be 10 away from
/// their mean, as much as its neighbours change. Row 4 of the second frame made of it
/// lies between 14 and 24.
#[test]
fn a_guide_gives_the_guesses() {
    let clip = numbered(3, 12, FieldOrder::TopFirst);
    let mut settings = DeinterlaceSettings::default();
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 3, 12);
    for (first, second, expected) in [(0, 255, [0, 29]), (255, 0, [20, 9]), (17, 18, [17, 18])] {
        let info = ClipInfo::try_new(shape, 6).expect("a valid clip");
        let paint = move |at: Position| if at.frame == 2 { first } else { second } as f32;
        let guide = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
        settings.guide = Some(guide);
        for made in [clip.clone().yadif(&settings), clip.clone().bwdif(&settings)] {
            let made = made.expect("valid");
            assert_eq!(rows(&made, 2)[4..6], [14, expected[0]]);
            assert_eq!(rows(&made, 3)[4..6], [expected[1], 15]);
        }
    }
}

/// A frame of other colours does not help to fill in rows.
#[test]
fn neighbours_of_other_colours_are_left_out() {
    let clip = coloured();
    let mut settings = DeinterlaceSettings::default();
    settings.checks_rows = false;
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 3, 8);
    let info = ClipInfo::try_new(shape, 6).expect("a valid clip");
    let white = |_| 255.0;
    let white = revontulet_testkit::painted_clip(info, FrameProperties::default(), white);
    settings.guide = Some(white);
    let made = clip.yadif(&settings).expect("valid");
    revontulet_testkit::check_gpu(&made, 0.0);
    // Even rows may be 10 above their own, as much as frame 0 differs. With frame 2 they
    // would be 15 above.
    assert_eq!(rows(&made, 3), [20, 11, 22, 13, 24, 15, 26, 17]);
}

/// Frames 0 to 1, then one with other colours.
fn coloured() -> Clip {
    let usual = stated(FieldOrder::TopFirst);
    let mut other = usual.clone();
    other.colour.primaries = ColourPrimaries::Bt2020;
    let clip = numbered(3, 8, FieldOrder::TopFirst);
    let filter = Stated {
        info: clip.info().clone(),
        properties: vec![usual.clone(), usual, other],
    };
    Clip::from_filter(vec![clip], filter)
}

/// Gives frames these properties.
struct Stated {
    info: ClipInfo,
    properties: Vec<FrameProperties>,
}

impl Filter for Stated {
    fn name(&self) -> &'static str {
        "stated"
    }

    fn output(&self) -> &ClipInfo {
        &self.info
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
    }

    fn render(&self, n: usize, inputs: &Inputs, _: &RenderContext<'_>) -> Result<Frame, Error> {
        Ok(inputs
            .get(0, n)?
            .with_properties(self.properties[n].clone()))
    }
}

#[test]
fn deinterlaced_frames_have_new_times() {
    let clip = numbered(3, 8, FieldOrder::TopFirst);
    let mut settings = DeinterlaceSettings::default();
    let made = clip.clone().bwdif(&settings).expect("valid");
    assert_eq!(made.info().frame_count, 6);
    assert_eq!(made.info().frame_rate, Some(Rational::new(60_000, 1001)));
    for (n, timestamp) in [
        (2, Rational::new(3, 1)),
        (3, Rational::new(181_001, 60_000)),
    ] {
        let properties = rendered(&made, n).properties().clone();
        assert_eq!(properties.timestamp, Some(timestamp), "{n}");
        assert_eq!(properties.duration, Some(Rational::new(1001, 60_000)));
        assert_eq!(properties.field_order, FieldOrder::Progressive);
    }
    settings.both_fields = false;
    let made = clip.bwdif(&settings).expect("valid");
    assert_eq!(made.info().frame_count, 3);
    assert_eq!(
        rendered(&made, 1).properties().duration,
        Some(Rational::new(1001, 30_000))
    );
}

#[test]
fn progressive_frames_stay_unless_an_order_is_given() {
    let clip = numbered(3, 8, FieldOrder::Progressive);
    let mut settings = DeinterlaceSettings::default();
    let made = clip.clone().bwdif(&settings).expect("valid");
    revontulet_testkit::check_gpu(&made, 0.0);
    assert_eq!(rows(&made, 3), rows(&clip, 1));
    settings.order = FieldOrder::TopFirst;
    let made = clip.clone().bwdif(&settings).expect("valid");
    assert_ne!(rows(&made, 3), rows(&clip, 1));
}

/// Every height works, though the originals need 4 rows.
#[test]
fn small_frames_work() {
    for (width, height) in [(1, 1), (2, 2), (5, 3), (7, 5), (9, 10)] {
        let is_even = width % 2 == 0 && height % 2 == 0;
        let layout = if is_even {
            PlaneLayout::Yuv420
        } else {
            PlaneLayout::Grey
        };
        let shape = FrameShape::new(SampleFormat::U8, layout, width, height);
        let info = ClipInfo::try_new(shape, 2).expect("a valid clip");
        let paint = |at| pattern(at) * 255.0;
        let clip = revontulet_testkit::painted_clip(info, stated(FieldOrder::BottomFirst), paint);
        let settings = DeinterlaceSettings::default();
        for made in [clip.clone().bwdif(&settings), clip.yadif(&settings)] {
            let made = made.expect("valid");
            for n in 0..4 {
                assert_eq!(rows(&made, n).len(), height);
            }
            revontulet_testkit::check_gpu(&made, 0.0);
        }
    }
}

#[test]
fn separating_and_weaving_give_the_same_back() {
    for (order, first) in [(FieldOrder::TopFirst, 10), (FieldOrder::BottomFirst, 11)] {
        let clip = numbered(3, 8, order);
        let fields = clip
            .clone()
            .separate_fields(FieldOrder::Unspecified)
            .expect("valid");
        assert_eq!(fields.info().height, 4);
        assert_eq!(rows(&fields, 2), [first, first + 2, first + 4, first + 6]);
        let properties = rendered(&fields, 3).properties().clone();
        assert_eq!(properties.timestamp, Some(Rational::new(181_001, 60_000)));
        let woven = fields.clone().weave_fields(order).expect("valid");
        assert_eq!(woven.info(), clip.info());
        for n in 0..3 {
            assert_eq!(rows(&woven, n), rows(&clip, n));
            assert_eq!(
                rendered(&woven, n).properties(),
                rendered(&clip, n).properties()
            );
        }
        revontulet_testkit::check_gpu(&fields, 0.0);
        revontulet_testkit::check_gpu(&woven, 0.0);
    }
    let clip = scene(SampleFormat::U10, PlaneLayout::Yuv420, FieldOrder::TopFirst);
    let fields = clip
        .separate_fields(FieldOrder::BottomFirst)
        .expect("valid");
    revontulet_testkit::check_gpu(&fields, 0.0);
    revontulet_testkit::check_gpu(
        &fields.weave_fields(FieldOrder::TopFirst).expect("valid"),
        0.0,
    );
}

#[test]
fn choose_fields_takes_rows_of_two_frames() {
    let clip = numbered(4, 5, FieldOrder::TopFirst);
    let choice = |top, bottom| FieldChoice::new(top, bottom, FieldOrder::Progressive);
    let made = clip
        .clone()
        .choose_fields(vec![choice(1, 3), choice(2, 2)], None)
        .expect("valid");
    assert_eq!(made.info().frame_count, 2);
    assert_eq!(rows(&made, 0), [10, 31, 12, 33, 14]);
    assert_eq!(rows(&made, 1), [20, 21, 22, 23, 24]);
    assert_eq!(
        rendered(&made, 0).properties().field_order,
        FieldOrder::Progressive
    );
    revontulet_testkit::check_gpu(&made, 0.0);
    assert_eq!(
        wrong_argument(clip.clone().choose_fields(vec![choice(0, 4)], None)),
        "choices"
    );
    assert!(clip.choose_fields(Vec::new(), None).is_err());
}

#[test]
fn choose_fields_has_new_times_if_given_a_rate() {
    let clip = numbered(5, 4, FieldOrder::TopFirst);
    let choices: Vec<_> = [(0, 0), (1, 2), (2, 3), (4, 4)]
        .map(|(top, bottom)| FieldChoice::new(top, bottom, FieldOrder::Progressive))
        .to_vec();
    let kept = clip
        .clone()
        .choose_fields(choices.clone(), None)
        .expect("valid");
    assert_eq!(kept.info().frame_rate, None);
    assert_eq!(
        rendered(&kept, 3).properties().timestamp,
        Some(Rational::new(3, 1))
    );
    let rate = Rational::new(24_000, 1001);
    let made = clip
        .clone()
        .choose_fields(choices.clone(), Some(rate))
        .expect("valid");
    assert_eq!(made.info().frame_rate, Some(rate));
    let properties = rendered(&made, 3).properties().clone();
    assert_eq!(properties.timestamp, Some(Rational::new(1001, 8000)));
    assert_eq!(properties.duration, Some(Rational::new(1001, 24_000)));
    assert!(
        clip.choose_fields(choices, Some(Rational::new(0, 1)))
            .is_err()
    );
}

#[test]
fn fields_of_different_colours_are_not_mixed() {
    let choice = FieldChoice::new(1, 2, FieldOrder::Progressive);
    let mixed = coloured().choose_fields(vec![choice], None).expect("valid");
    let error = revontulet_testkit::render_frame(&mixed, 0).expect_err("two colours");
    assert!(error.to_string().contains("different colours"), "{error}");
}

fn wrong_argument(result: Result<Clip, Error>) -> &'static str {
    match result {
        Err(Error::InvalidArgument { argument, .. }) => argument,
        other => panic!("expected an invalid argument, not {other:?}"),
    }
}

#[test]
fn wrong_settings_are_refused() {
    let clip = numbered(3, 6, FieldOrder::Unspecified);
    let mut settings = DeinterlaceSettings::default();
    let made = clip.clone().bwdif(&settings).expect("valid");
    let error = revontulet_testkit::render_frame(&made, 0).expect_err("no order");
    assert!(error.to_string().contains("field_order"), "{error}");
    let fields = clip
        .clone()
        .separate_fields(FieldOrder::Unspecified)
        .expect("valid");
    assert!(revontulet_testkit::render_frame(&fields, 0).is_err());
    settings.order = FieldOrder::Progressive;
    assert_eq!(wrong_argument(clip.clone().yadif(&settings)), "order");
    settings.order = FieldOrder::TopFirst;
    // The result has twice as many frames.
    settings.guide = Some(clip.clone());
    assert_eq!(wrong_argument(clip.clone().bwdif(&settings)), "guide");
    assert_eq!(
        wrong_argument(clip.clone().weave_fields(FieldOrder::TopFirst)),
        "clip"
    );
    assert_eq!(
        wrong_argument(clip.clone().weave_fields(FieldOrder::Unspecified)),
        "order"
    );
    assert_eq!(
        wrong_argument(clip.separate_fields(FieldOrder::Progressive)),
        "order"
    );
    for (height, is_separated) in [(6, true), (3, false)] {
        let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Yuv420, 4, height);
        let info = ClipInfo::try_new(shape, 2);
        let Ok(info) = info else { continue };
        let clip = revontulet_testkit::painted_clip(info, stated(FieldOrder::TopFirst), pattern);
        let made = if is_separated {
            clip.separate_fields(FieldOrder::TopFirst)
        } else {
            clip.weave_fields(FieldOrder::TopFirst)
        };
        assert_eq!(wrong_argument(made), "clip", "{height}");
    }
    let odd = numbered(2, 5, FieldOrder::TopFirst);
    assert_eq!(
        wrong_argument(odd.separate_fields(FieldOrder::TopFirst)),
        "clip"
    );
}

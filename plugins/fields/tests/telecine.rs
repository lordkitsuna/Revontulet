//! Undoing telecine, against FFmpeg's `fieldmatch` and `decimate` and on the GPU.

mod common;
mod ffmpeg;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourPrimaries;
use revontulet_api::ContentLight;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::Inputs;
use revontulet_api::MasteringDisplay;
use revontulet_api::PlaneLayout;
use revontulet_api::Rational;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_fields::CombCheck;
use revontulet_fields::DecimateSettings;
use revontulet_fields::FieldMatchSettings;
use revontulet_fields::FieldsExt;
use revontulet_testkit::Position;

const SIZE: (usize, usize) = (96, 64);
const FRAMES: usize = 20;

/// The film frame that a field shows: 4 frames in 10 fields.
fn film_frame(frame: usize, row: usize, order: FieldOrder) -> usize {
    let is_second = (row % 2 == 1) == (order == FieldOrder::TopFirst);
    let field = 2 * frame + usize::from(is_second);
    field / 10 * 4 + [0, 0, 1, 1, 1, 2, 2, 3, 3, 3][field % 10]
}

/// A film of moving shapes with some noise, whose picture changes at its frame 9.
fn film(frame: usize, (plane, x, y): (usize, usize, usize)) -> f32 {
    let mixed = (x * 7919 + y * 104_729 + frame * 1_299_709 + plane * 15_485_863) % 1009;
    let (x, y) = ((x + 5 * frame) as f32, (y + 2 * frame) as f32);
    let scale = if plane > 0 { 2.0 } else { 1.0 };
    let wave = (x * scale * 0.21).sin() * (y * scale * 0.17).cos();
    let noise = (mixed as f32 / 1009.0 - 0.5) * 0.02;
    let light = if wave > 0.0 { 0.35 } else { -0.2 } + 0.1 * wave;
    let shown = 0.5 + light * if plane > 0 { 0.4 } else { 1.0 } + noise;
    if frame < 9 { shown } else { 1.0 - shown * 0.8 }
}

fn place(at: Position) -> (usize, usize, usize) {
    (at.plane, at.x, at.y)
}

fn stated(order: FieldOrder) -> FrameProperties {
    let mut properties = FrameProperties::default();
    properties.field_order = order;
    properties
}

/// The film after telecine.
fn telecined(sample: SampleFormat, layout: PlaneLayout, order: FieldOrder) -> Clip {
    let shape = FrameShape::new(sample, layout, SIZE.0, SIZE.1);
    let mut info = ClipInfo::try_new(shape, FRAMES).expect("a valid clip");
    info.frame_rate = Some(Rational::new(30_000, 1001));
    let most = sample.max_value().map_or(1.0, f32::from);
    let is_float = sample == SampleFormat::F32;
    revontulet_testkit::painted_clip(info, stated(order), move |at| {
        let shown = film(film_frame(at.frame, at.y, order), place(at)) * most;
        if is_float { shown } else { shown.floor() }
    })
}

fn assert_equals_ffmpeg(made: &Clip, input: Vec<u8>, pixels: &str, filter: &str) {
    let expected = ffmpeg::filtered(input, SIZE, pixels, filter);
    let found = common::raw(made);
    assert_eq!(found.len(), expected.len(), "{filter} {pixels}");
    let frame = found.len() / made.info().frame_count;
    let pairs = found.chunks(frame).zip(expected.chunks(frame));
    let wrong: Vec<usize> = pairs
        .enumerate()
        .filter(|(_, (one, other))| one != other)
        .map(|(n, _)| n)
        .collect();
    assert_eq!(wrong, [0; 0], "{filter} {pixels}");
}

/// Fields that match badly.
fn noisy(sample: SampleFormat, layout: PlaneLayout) -> Clip {
    let shape = FrameShape::new(sample, layout, SIZE.0, SIZE.1);
    let info = ClipInfo::try_new(shape, 10).expect("a valid clip");
    let step = sample
        .max_value()
        .map_or(1.0 / 255.0, |most| (f32::from(most) + 1.0) / 256.0);
    let paint = move |at| restless(at) * step;
    revontulet_testkit::painted_clip(info, stated(FieldOrder::TopFirst), paint)
}

#[test]
fn matching_equals_ffmpeg() {
    let modes = ["pc", "pc_n", "pc_u", "pc_n_ub", "pcn", "pcn_ub"];
    let checks = [
        (CombCheck::Never, "none"),
        (CombCheck::SceneChanges, "sc"),
        (CombCheck::Always, "full"),
    ];
    for (layout, pixels) in [
        (PlaneLayout::Yuv420, "yuv420p"),
        (PlaneLayout::Yuv422, "yuv422p"),
        (PlaneLayout::Yuv444, "yuv444p"),
    ] {
        for (order, letter) in [
            (FieldOrder::TopFirst, "tff"),
            (FieldOrder::BottomFirst, "bff"),
        ] {
            let clip = telecined(SampleFormat::U8, layout, order);
            let input = common::raw(&clip);
            for (mode, name) in modes.iter().enumerate() {
                for (comb_check, check) in checks {
                    let mut settings = FieldMatchSettings::default();
                    settings.mode = mode as u8;
                    settings.comb_check = comb_check;
                    let made = clip.clone().match_fields(&settings).expect("valid");
                    let filter =
                        format!("fieldmatch=order={letter}:mode={name}:combmatch={check}:chroma=1");
                    assert_equals_ffmpeg(&made, input.clone(), pixels, &filter);
                }
            }
        }
    }
}

/// A number from 0 to 1008 that looks random.
fn scrambled(a: usize, b: usize) -> usize {
    (a * 7919 + b * 104_729 + 12_345) * (a + b * 31 + 17) % 1009
}

/// A sample of 8 bits in a picture whose two parts and colours change separately, by
/// different amounts, so that every setting of the matching makes a difference.
fn restless(at: Position) -> f32 {
    const SEED: usize = 4;
    let (scale, part) = match at.plane {
        0 => (1, usize::from(at.y >= 40)),
        _ => (2, 2),
    };
    let field = 2 * at.frame + at.y % 2;
    let moment = if scrambled(field, SEED + 50) % 3 == 0 {
        field
    } else {
        field / 2
    };
    let phase = scrambled(moment, SEED + part * 7) % 5 * 4;
    let amount = [2, 5, 12, 30][scrambled(field / 4, SEED + 90 + part) % 4];
    let wave = ((at.x + phase) * scale + at.y * scale / 4) % 24;
    let noise = scrambled(at.x + at.y * 96 + field * 6151, SEED + 3) % 7;
    let noise = if amount > 4 { noise as i32 - 3 } else { 0 };
    let slope = if at.x < 40 { 6 } else { 12 };
    let shown = 128 + (amount * (wave as i32 - 12)).div_euclid(slope) + noise;
    shown.clamp(0, 255) as f32
}

/// What the original makes of [`restless`], from its own C++ code: the candidate for each
/// frame. FFmpeg's `fieldmatch` decides otherwise in noise.
#[test]
fn settings_of_matching_give_the_choices_of_the_original() {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Yuv420, SIZE.0, SIZE.1);
    let info = ClipInfo::try_new(shape, 24).expect("a valid clip");
    let clip = revontulet_testkit::painted_clip(info, stated(FieldOrder::TopFirst), restless);
    let cases: [Case<FieldMatchSettings>; 13] = [
        (|_| (), "cbpcpupncpccuccccccccpuc"),
        (
            |with| with.finds_chroma_combs = false,
            "cbpcpupncuccuccccccccpcc",
        ),
        (
            |with| with.compares_chroma = false,
            "cbpcpupncnccucccccccnpuc",
        ),
        (
            |with| with.matches_first_field = true,
            "cpuccnbpcncnnccccccccpnc",
        ),
        (|with| with.comb_threshold = 3.0, "cbpcpnpncpccpccccccccpcc"),
        (|with| with.comb_limit = 30, "cbpcpnpncpccpccccccccpcc"),
        (
            |with| (with.block_width, with.block_height) = (8, 32),
            "cbpcpnpncpccpccccccccpuc",
        ),
        (
            |with| with.ignored_rows = 11..40,
            "cbpccupncpccucccccpccpuc",
        ),
        (|with| with.mode = 0, "cppcppppcpccpccccccccpcc"),
        (|with| with.mode = 1, "cpncppppcpccpccccccccpcc"),
        (|with| with.mode = 2, "cppcpuppcpccuccccccccpuc"),
        (|with| with.mode = 3, "cbncpuppcpccuccccccccpuc"),
        (|with| with.mode = 4, "cppcpnpncpccpccccccccpcc"),
    ];
    for (change, expected) in cases {
        let mut settings = FieldMatchSettings::default();
        settings.mode = 5;
        settings.comb_check = CombCheck::Always;
        change(&mut settings);
        let made = clip.clone().match_fields(&settings).expect("valid");
        revontulet_testkit::check_gpu(&made, 0.0);
        let field = usize::from(!settings.matches_first_field);
        for (n, letter) in expected.chars().enumerate() {
            let frame = common::rendered(&made, n);
            for plane in 0..3 {
                for (y, row) in frame.rows::<u8>(plane).expect("bytes").enumerate() {
                    let from = match (letter, y % 2 == field) {
                        ('p', true) | ('b', false) => n - 1,
                        ('n', true) | ('u', false) => n + 1,
                        _ => n,
                    };
                    let is_right = row.iter().enumerate().all(|(x, &sample)| {
                        let at = Position {
                            frame: from,
                            plane,
                            x,
                            y,
                        };
                        f32::from(sample) == restless(at)
                    });
                    assert!(is_right, "{settings:?}: frame {n} is not {letter}");
                }
            }
        }
    }
}

#[test]
fn matching_is_the_same_on_the_gpu() {
    for (sample, layout) in [
        (SampleFormat::U8, PlaneLayout::Grey),
        (SampleFormat::U10, PlaneLayout::Yuv422),
        (SampleFormat::U16, PlaneLayout::Yuv444),
        (SampleFormat::F32, PlaneLayout::Yuv420),
    ] {
        for clip in [
            telecined(sample, layout, FieldOrder::BottomFirst),
            noisy(sample, layout),
        ] {
            for mode in [0, 3, 5] {
                let mut settings = FieldMatchSettings::default();
                settings.mode = mode;
                let usual = clip.clone().match_fields(&settings).expect("valid");
                revontulet_testkit::check_gpu(&usual, 0.0);
                let black = |_| 0.0;
                let black = revontulet_testkit::painted_clip(
                    clip.info().clone(),
                    stated(FieldOrder::Progressive),
                    black,
                );
                settings.fallback = Some(black);
                settings.comb_check = CombCheck::Always;
                let checked = clip.clone().match_fields(&settings).expect("valid");
                revontulet_testkit::check_gpu(&checked, 0.0);
            }
        }
    }
}

/// Both filters together give the film back.
#[test]
fn telecine_is_undone() {
    for order in [FieldOrder::TopFirst, FieldOrder::BottomFirst] {
        let clip = telecined(SampleFormat::U8, PlaneLayout::Yuv420, order);
        let matched = clip
            .match_fields(&FieldMatchSettings::default())
            .expect("valid");
        let made = matched
            .decimate(&DecimateSettings::default())
            .expect("valid");
        assert_eq!(made.info().frame_count, 16);
        assert_eq!(made.info().frame_rate, Some(Rational::new(24_000, 1001)));
        for n in 0..16 {
            let frame = common::rendered(&made, n);
            assert_eq!(frame.properties().field_order, FieldOrder::Progressive);
            for (y, row) in frame.rows::<u8>(0).expect("bytes").enumerate() {
                for (x, &sample) in row.iter().enumerate() {
                    assert_eq!(
                        sample,
                        (film(n, (0, x, y)) * 255.0) as u8,
                        "{order:?} {n} {x} {y}"
                    );
                }
            }
        }
        revontulet_testkit::check_gpu(&made, 0.0);
    }
}

#[test]
fn decimating_equals_ffmpeg() {
    let usual = DecimateSettings::default();
    let mut fine = usual.clone();
    (fine.block_width, fine.block_height) = (8, 16);
    fine.uses_chroma = false;
    let mut short = usual.clone();
    short.cycle = 3;
    let mut strict = usual.clone();
    strict.duplicate_threshold = 0.0;
    strict.scene_threshold = 5.0;
    for (layout, pixels) in [
        (PlaneLayout::Yuv420, "yuv420p"),
        (PlaneLayout::Yuv444, "yuv444p"),
    ] {
        let telecined = telecined(SampleFormat::U8, layout, FieldOrder::TopFirst);
        for clip in [telecined, noisy(SampleFormat::U8, layout)] {
            let input = common::raw(&clip);
            for (settings, options) in [
                (&usual, ""),
                (&fine, "=blockx=8:blocky=16:chroma=0"),
                (&short, "=cycle=3"),
                (&strict, "=dupthresh=0:scthresh=5"),
            ] {
                let made = clip.clone().decimate(settings).expect("valid");
                revontulet_testkit::check_gpu(&made, 0.0);
                // At the end of a cycle that is not complete, FFmpeg also drops a frame.
                let cycles = clip.info().frame_count / settings.cycle;
                if clip.info().frame_count % settings.cycle == 0 {
                    let filter = format!("decimate{options}");
                    assert_equals_ffmpeg(&made, input.clone(), pixels, &filter);
                }
                assert_eq!(made.info().frame_count, clip.info().frame_count - cycles);
            }
        }
    }
}

#[test]
fn decimating_is_the_same_on_the_gpu() {
    for (sample, layout) in [
        (SampleFormat::U10, PlaneLayout::Yuv422),
        (SampleFormat::U16, PlaneLayout::Rgb),
        (SampleFormat::F32, PlaneLayout::Grey),
    ] {
        for (cycle, block) in [(2, (4, 4)), (5, (512, 512)), (17, (32, 32))] {
            let mut settings = DecimateSettings::default();
            settings.cycle = cycle;
            (settings.block_width, settings.block_height) = block;
            let clip = telecined(sample, PlaneLayout::Grey, FieldOrder::TopFirst);
            let made = clip.decimate(&settings).expect("valid");
            revontulet_testkit::check_gpu(&made, 0.0);
            assert_eq!(made.info().frame_count, FRAMES - FRAMES / cycle);
            let shape = FrameShape::new(sample, layout, SIZE.0, SIZE.1);
            let info = ClipInfo::try_new(shape, FRAMES).expect("a valid clip");
            let most = sample.max_value().map_or(1.0, f32::from);
            let is_float = sample == SampleFormat::F32;
            let paint = move |at: Position| {
                let shown = film(at.frame * 3 / 4, place(at)) * most;
                if is_float { shown } else { shown.floor() }
            };
            let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
            revontulet_testkit::check_gpu(&clip.decimate(&settings).expect("valid"), 0.0);
        }
    }
}

/// Numbered frames, each shown for 1 second, of which those listed repeat the one before.
fn numbered(count: usize, repeated: &'static [usize]) -> Clip {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 8, 8);
    let info = ClipInfo::try_new(shape, count).expect("a valid clip");
    let mut properties = FrameProperties::default();
    properties.timestamp = Some(Rational::new(7, 1));
    properties.duration = Some(Rational::new(1, 1));
    revontulet_testkit::painted_clip(info, properties, move |at| {
        (at.frame - usize::from(repeated.contains(&at.frame))) as f32 * 10.0
    })
}

fn first_samples(clip: &Clip) -> Vec<u8> {
    let first = |n| {
        common::rendered(clip, n)
            .rows::<u8>(0)
            .expect("bytes")
            .next()
            .expect("a row")[0]
    };
    (0..clip.info().frame_count).map(first).collect()
}

#[test]
fn decimated_frames_share_the_time() {
    let clip = numbered(12, &[3, 6]);
    let made = clip.decimate(&DecimateSettings::default()).expect("valid");
    // The last two frames are no complete cycle.
    assert_eq!(
        first_samples(&made),
        [0, 10, 20, 40, 50, 70, 80, 90, 100, 110]
    );
    for (n, timestamp, duration) in [
        (0, Rational::new(7, 1), Rational::new(5, 4)),
        (3, Rational::new(43, 4), Rational::new(5, 4)),
        (6, Rational::new(19, 2), Rational::new(5, 4)),
        (9, Rational::new(7, 1), Rational::new(1, 1)),
    ] {
        let properties = common::rendered(&made, n).properties().clone();
        assert_eq!(properties.timestamp, Some(timestamp), "{n}");
        assert_eq!(properties.duration, Some(duration), "{n}");
    }
    revontulet_testkit::check_gpu(&made, 0.0);
    // Too short for one cycle.
    let short = numbered(4, &[2])
        .decimate(&DecimateSettings::default())
        .expect("valid");
    assert_eq!(first_samples(&short), [0, 10, 10, 30]);
}

/// States one screen for all frames, and another greatest brightness from frame 3 on.
struct Brighter(ClipInfo);

impl Filter for Brighter {
    fn name(&self) -> &str {
        "brighter"
    }

    fn output(&self) -> &ClipInfo {
        &self.0
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
    }

    fn render(&self, n: usize, inputs: &Inputs, _: &RenderContext<'_>) -> Result<Frame> {
        let frame = inputs.get(0, n)?;
        let mut properties = frame.properties().clone();
        let brightest = if n < 3 { 1000 } else { 4000 };
        properties.hdr.content_light = Some(ContentLight::new(brightest, 400));
        let mut display = MasteringDisplay::default();
        display.max_luminance = Some(Rational::new(4000, 1));
        properties.hdr.mastering_display = Some(display);
        Ok(frame.with_properties(properties))
    }
}

#[test]
fn hdr_data_stays_where_both_frames_agree() {
    let clip = numbered(5, &[4]);
    let clip = Clip::from_filter(vec![clip.clone()], Brighter(clip.info().clone()));
    let made = clip.decimate(&DecimateSettings::default()).expect("valid");
    // Frame 2 of the result is frame 2 or 3 of the clip, as far as the filter knows.
    for (n, brightest) in [(0, Some(1000)), (1, Some(1000)), (2, None), (3, Some(4000))] {
        let hdr = common::rendered(&made, n).properties().hdr.clone();
        assert_eq!(
            hdr.content_light.map(|light| light.max_content),
            brightest,
            "{n}"
        );
        assert!(hdr.mastering_display.is_some(), "{n}: all name one screen");
    }
}

#[test]
fn another_clip_can_give_the_result() {
    let shape = FrameShape::new(SampleFormat::U16, PlaneLayout::Rgb, 6, 4);
    let info = ClipInfo::try_new(shape, 10).expect("a valid clip");
    let paint = |at: Position| (at.frame * 100 + at.y) as f32;
    let mut properties = FrameProperties::default();
    properties.timestamp = Some(Rational::new(100, 1));
    let other = revontulet_testkit::painted_clip(info, properties, paint);
    let mut settings = DecimateSettings::default();
    settings.output = Some(other);
    let made = numbered(10, &[3, 6]).decimate(&settings).expect("valid");
    // Its times count too. Without durations only the start of a cycle is known.
    let times = [0, 1].map(|n| common::rendered(&made, n).properties().timestamp);
    assert_eq!(times, [Some(Rational::new(100, 1)), None]);
    revontulet_testkit::check_gpu(&made, 0.0);
    let frame = common::rendered(&made, 4);
    assert_eq!(
        frame
            .rows::<u16>(2)
            .expect("16 bits")
            .next()
            .expect("a row")[0],
        500
    );

    let clip = telecined(SampleFormat::U8, PlaneLayout::Yuv420, FieldOrder::TopFirst);
    let other = telecined(SampleFormat::F32, PlaneLayout::Yuv444, FieldOrder::TopFirst);
    let mut settings = FieldMatchSettings::default();
    settings.output = Some(other.clone());
    let made = clip.match_fields(&settings).expect("valid");
    revontulet_testkit::check_gpu(&made, 0.0);
    // Frame 2 shows film frame 1 in its first field and 2 in its second.
    let (found, own) = (common::rendered(&made, 2), common::rendered(&other, 2));
    let row = |frame: &revontulet_api::Frame, y| -> Vec<f32> {
        frame
            .rows::<f32>(0)
            .expect("floats")
            .nth(y)
            .expect("a row")
            .to_vec()
    };
    assert_eq!(row(&found, 10), row(&own, 10));
    assert_ne!(row(&found, 11), row(&own, 11));
}

/// Frames that stay combed come from `fallback`.
#[test]
fn combed_frames_are_replaced() {
    let clip = noisy(SampleFormat::U8, PlaneLayout::Grey);
    let white = |clip: &Clip, properties| {
        revontulet_testkit::painted_clip(clip.info().clone(), properties, |_| 255.0)
    };
    let mut settings = FieldMatchSettings::default();
    settings.fallback = Some(white(&clip, FrameProperties::default()));
    let is_white = |clip: &Clip| -> Vec<bool> {
        first_samples(clip)
            .into_iter()
            .map(|sample| sample == 255)
            .collect()
    };
    settings.comb_limit = 0;
    let made = clip.clone().match_fields(&settings).expect("valid");
    assert_eq!(is_white(&made), [true; 10]);
    revontulet_testkit::check_gpu(&made, 0.0);
    settings.comb_limit = 256;
    let made = clip.match_fields(&settings).expect("valid");
    assert_eq!(is_white(&made), [false; 10]);

    // Only frame 2 of a clip that stands still is combed.
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 32, 32);
    let info = ClipInfo::try_new(shape, 5).expect("a valid clip");
    let paint = |at: Position| {
        if at.frame == 2 && at.y % 2 == 0 {
            90.0
        } else {
            20.0
        }
    };
    let still = revontulet_testkit::painted_clip(info, stated(FieldOrder::TopFirst), paint);
    settings.fallback = Some(white(&still, FrameProperties::default()));
    settings.comb_limit = 80;
    let made = still.clone().match_fields(&settings).expect("valid");
    assert_eq!(is_white(&made), [false, false, true, false, false]);
    revontulet_testkit::check_gpu(&made, 0.0);
    let mut other = FrameProperties::default();
    other.colour.primaries = ColourPrimaries::Bt2020;
    settings.fallback = Some(white(&still, other));
    let made = still.match_fields(&settings).expect("valid");
    let error = revontulet_testkit::render_frame(&made, 0).expect_err("other colours");
    assert!(error.to_string().contains("colours"), "{error}");

    let film = numbered(5, &[]);
    settings.fallback = None;
    let error = film.match_fields(&settings).expect("valid");
    let error = revontulet_testkit::render_frame(&error, 0).expect_err("no order");
    assert!(error.to_string().contains("field_order"), "{error}");
}

/// Frames that state to be progressive stay as they are, unless an order is given.
#[test]
fn progressive_frames_stay() {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Yuv420, SIZE.0, SIZE.1);
    let info = ClipInfo::try_new(shape, 5).expect("a valid clip");
    let progressive = stated(FieldOrder::Progressive);
    let clip = revontulet_testkit::painted_clip(info, progressive, restless);
    let mut settings = FieldMatchSettings::default();
    let made = clip.clone().match_fields(&settings).expect("valid");
    revontulet_testkit::check_gpu(&made, 0.0);
    assert!(common::raw(&made) == common::raw(&clip), "a frame changed");
    settings.order = FieldOrder::TopFirst;
    let made = clip.clone().match_fields(&settings).expect("valid");
    revontulet_testkit::check_gpu(&made, 0.0);
    assert!(common::raw(&made) != common::raw(&clip), "no frame changed");
}

/// The choices do not depend on the number of bits.
#[test]
fn more_bits_give_the_same_choices() {
    let mut settings = FieldMatchSettings::default();
    settings.mode = 5;
    settings.comb_check = CombCheck::Always;
    let made = |sample| {
        let clip = noisy(sample, PlaneLayout::Yuv420);
        let matched = clip.match_fields(&settings).expect("valid");
        matched
            .decimate(&DecimateSettings::default())
            .expect("valid")
    };
    let (bytes, words) = (made(SampleFormat::U8), made(SampleFormat::U16));
    for n in 0..bytes.info().frame_count {
        let (bytes, words) = (common::rendered(&bytes, n), common::rendered(&words, n));
        let words = words.rows::<u16>(0).expect("16 bits");
        for (bytes, words) in bytes.rows::<u8>(0).expect("bytes").zip(words) {
            for (&byte, &word) in bytes.iter().zip(words) {
                assert_eq!(u16::from(byte) * 256, word, "frame {n}");
            }
        }
    }
}

/// In a frame of 3 rows, the middle one looks for combs 2 rows further down, where the
/// last row repeats. That is a row of the first field, so it is the current frame's. With
/// the one of the frame before, `p` would count as combed.
#[test]
fn the_last_row_repeats_with_its_field() {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 40, 3);
    let info = ClipInfo::try_new(shape, 2).expect("a valid clip");
    let rows = [[0.0, 12.0, 20.0], [0.0, 200.0, 0.0]];
    let paint = move |at: Position| rows[at.frame][at.y];
    let clip = revontulet_testkit::painted_clip(info, stated(FieldOrder::TopFirst), paint);
    let mut settings = FieldMatchSettings::default();
    settings.mode = 0;
    settings.comb_check = CombCheck::Always;
    settings.block_width = 128;
    let made = clip.match_fields(&settings).expect("valid");
    revontulet_testkit::check_gpu(&made, 0.0);
    let frame = common::rendered(&made, 1);
    let found: Vec<u8> = frame
        .rows::<u8>(0)
        .expect("bytes")
        .map(|row| row[0])
        .collect();
    assert_eq!(found, [0, 12, 0]);
}

/// Strong noise: every field differs from every other.
fn rough(at: Position) -> f32 {
    let place = at.x + at.y * 101 + at.plane * 10_007;
    (scrambled(place, at.frame * 7 + 1) % 256) as f32
}

/// Also with odd numbers of rows, in the chroma alone too.
#[test]
fn small_frames_work() {
    let sizes = [
        (1, 1),
        (2, 2),
        (3, 5),
        (17, 3),
        (40, 7),
        (40, 9),
        (40, 14),
        (96, 33),
    ];
    for (width, height) in sizes {
        let is_even = width % 2 == 0 && height % 2 == 0;
        let layout = if is_even {
            PlaneLayout::Yuv420
        } else {
            PlaneLayout::Grey
        };
        let shape = FrameShape::new(SampleFormat::U8, layout, width, height);
        let info = ClipInfo::try_new(shape, 40).expect("a valid clip");
        for order in [FieldOrder::TopFirst, FieldOrder::BottomFirst] {
            let clip = revontulet_testkit::painted_clip(info.clone(), stated(order), rough);
            let mut settings = FieldMatchSettings::default();
            settings.comb_check = CombCheck::Always;
            settings.mode = 5;
            // A block that small shows any difference.
            (settings.block_width, settings.block_height) = (4, 4);
            settings.comb_limit = 3;
            settings.fallback = Some(numbered_like(&clip));
            // Everything from there on, which is more than there is.
            settings.ignored_rows = 30..usize::MAX;
            let matched = clip.match_fields(&settings).expect("valid");
            let made = matched
                .decimate(&DecimateSettings::default())
                .expect("valid");
            assert_eq!(first_samples(&made).len(), 32);
            revontulet_testkit::check_gpu(&made, 0.0);
        }
    }
}

fn numbered_like(clip: &Clip) -> Clip {
    let paint = |at: Position| at.frame as f32;
    revontulet_testkit::painted_clip(clip.info().clone(), FrameProperties::default(), paint)
}

/// A wrong setting, and the name of the argument in the error.
type Case<Settings> = (fn(&mut Settings), &'static str);

#[test]
fn wrong_settings_are_refused() {
    let clip = numbered(5, &[]);
    let short = numbered(4, &[]);
    let matching: [Case<FieldMatchSettings>; 7] = [
        (|with| with.order = FieldOrder::Progressive, "order"),
        (|with| with.mode = 6, "mode"),
        (|with| with.comb_threshold = f32::NAN, "comb_threshold"),
        (|with| with.comb_limit = 257, "comb_limit"),
        (|with| with.block_height = 24, "block_height"),
        (|with| with.scene_threshold = -1.0, "scene_threshold"),
        (|with| with.fallback = Some(numbered(4, &[])), "fallback"),
    ];
    for (change, expected) in matching {
        let mut settings = FieldMatchSettings::default();
        change(&mut settings);
        assert_eq!(
            wrong_argument(clip.clone().match_fields(&settings)),
            expected
        );
    }
    let decimating: [Case<DecimateSettings>; 5] = [
        (|with| with.cycle = 1, "cycle"),
        (|with| with.cycle = 26, "cycle"),
        (
            |with| with.duplicate_threshold = 101.0,
            "duplicate_threshold",
        ),
        (|with| with.scene_threshold = f64::NAN, "scene_threshold"),
        (|with| with.block_width = 2, "block_width"),
    ];
    for (change, expected) in decimating {
        let mut settings = DecimateSettings::default();
        change(&mut settings);
        assert_eq!(wrong_argument(clip.clone().decimate(&settings)), expected);
    }
    let mut settings = FieldMatchSettings::default();
    settings.output = Some(short.clone());
    assert_eq!(
        wrong_argument(clip.clone().match_fields(&settings)),
        "output"
    );
    let mut settings = DecimateSettings::default();
    settings.output = Some(short);
    assert_eq!(wrong_argument(clip.decimate(&settings)), "output");
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Rgb, 8, 8);
    let info = ClipInfo::try_new(shape, 5).expect("a valid clip");
    let rgb = revontulet_testkit::painted_clip(info, FrameProperties::default(), |_| 0.0);
    assert_eq!(
        wrong_argument(rgb.match_fields(&FieldMatchSettings::default())),
        "clip"
    );
}

fn wrong_argument(result: Result<Clip>) -> String {
    match result {
        Err(Error::InvalidArgument { argument, .. }) => argument.into_owned(),
        other => panic!("expected an invalid argument, not {other:?}"),
    }
}

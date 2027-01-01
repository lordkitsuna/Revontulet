//! The filters as scripts see them.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourRange;
use revontulet_api::ContentLight;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_api::TransferFunction;
use revontulet_colour::ColourExt;
use revontulet_colour::RetinexRgbSettings;
use revontulet_colour::RetinexSettings;
use revontulet_colour::ToneCurve;
use revontulet_colour::TweakSettings;
use revontulet_testkit::Position;

fn stated(range: ColourRange) -> FrameProperties {
    let mut properties = FrameProperties::default();
    properties.colour.range = range;
    properties
}

fn painted(
    (sample, layout): (SampleFormat, PlaneLayout),
    size: (usize, usize),
    properties: FrameProperties,
    paint: impl Fn(Position) -> f32 + Send + Sync + 'static,
) -> Clip {
    let shape = FrameShape::new(sample, layout, size.0, size.1);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    revontulet_testkit::painted_clip(info, properties, paint)
}

fn rendered(clip: &Clip) -> Frame {
    revontulet_testkit::render_frame(clip, 0).expect("the frame renders")
}

/// Shapes with noise, from 0 to 1, dark on the left.
fn pattern(at: Position) -> f32 {
    let mut state = (at.x * 7919 + at.y * 104_729 + at.plane * 31) as u32;
    for shift in [15, 13] {
        state = (state ^ (state >> shift)).wrapping_mul(0x2c1b_3c6d);
    }
    let shape = if (at.x / 9 + at.y / 7 + at.plane) % 2 == 0 {
        0.7
    } else {
        0.2
    };
    let light = (at.x as f32 / 90.0).min(1.0);
    (shape + (state >> 24) as f32 / 1024.0) * light
}

const SIZE: (usize, usize) = (101, 67);

/// The pattern in the numbers of a format, with U and V around their middle.
fn scene(sample: SampleFormat, layout: PlaneLayout, range: ColourRange) -> Clip {
    let most = sample.max_value().map_or(1.0, f32::from);
    let is_centred = layout != PlaneLayout::Rgb && sample == SampleFormat::F32;
    painted((sample, layout), SIZE, stated(range), move |at| {
        let value = pattern(at);
        let value = if is_centred && at.plane > 0 {
            value - 0.5
        } else {
            value
        };
        value * most
    })
}

const YUV: PlaneLayout = PlaneLayout::Yuv444;

fn in_rgb(settings: &RetinexSettings, restore: f32) -> RetinexRgbSettings {
    let mut in_rgb = RetinexRgbSettings::default();
    in_rgb.sizes.clone_from(&settings.sizes);
    (in_rgb.cut_dark, in_rgb.cut_bright) = (settings.cut_dark, settings.cut_bright);
    in_rgb.restore = restore;
    in_rgb
}

#[test]
fn tweak_does_what_the_original_does() {
    let paint = |at: Position| [100.0, 90.0, 200.0][at.plane];
    let limited = stated(ColourRange::Limited);
    let clip = painted((SampleFormat::U8, YUV), (2, 2), limited, paint);
    let samples = |settings: &TweakSettings| {
        let frame = rendered(&clip.clone().tweak(settings).expect("valid"));
        [0, 1, 2].map(|plane| {
            frame
                .rows::<u8>(plane)
                .expect("bytes")
                .next()
                .expect("a row")[0]
        })
    };
    let mut settings = TweakSettings::default();
    assert_eq!(samples(&settings), [100, 90, 200]);
    settings.contrast = 1.5;
    settings.brightness = -10.0;
    // 84 * 1.5 + 16 - 10.
    assert_eq!(samples(&settings), [132, 90, 200]);
    settings = TweakSettings::default();
    settings.hue = 90.0;
    // U takes V's place, and V that of -U.
    assert_eq!(samples(&settings), [100, 200, 166]);
    settings.hue = 0.0;
    settings.saturation = 3.0;
    assert_eq!(samples(&settings), [100, 16, 240]);
    settings.holds_range = false;
    assert_eq!(samples(&settings), [100, 14, 255]);
}

#[test]
fn tweak_reaches_the_ends_of_the_format() {
    let mut settings = TweakSettings::default();
    settings.saturation = 100.0;
    settings.contrast = 100.0;
    settings.holds_range = false;
    let paint = |at: Position| if at.x == 0 { 1.0 } else { 1022.0 };
    for (range, held, free) in [
        // Of full range, 0 is black: 1 becomes 100.
        (ColourRange::Limited, [64, 940, 64, 960], [0, 1023, 0, 1023]),
        (
            ColourRange::Full,
            [100, 1023, 0, 1023],
            [100, 1023, 0, 1023],
        ),
    ] {
        for (holds_range, expected) in [(true, held), (false, free)] {
            settings.holds_range = holds_range;
            let clip = painted((SampleFormat::U10, YUV), (2, 1), stated(range), paint);
            let clip = clip.tweak(&settings).expect("valid");
            revontulet_testkit::check_gpu(&clip, 0.0);
            let frame = rendered(&clip);
            let row = |plane| {
                frame
                    .rows::<u16>(plane)
                    .expect("10 bits")
                    .next()
                    .expect("a row")
            };
            assert_eq!(
                [row(0), row(1)].concat(),
                expected,
                "{range:?} {holds_range}"
            );
        }
    }
}

#[test]
fn tweak_is_the_same_on_the_gpu() {
    let mut settings = TweakSettings::default();
    settings.hue = 33.0;
    settings.saturation = 1.4;
    settings.brightness = 7.5;
    settings.contrast = 0.8;
    for (sample, layout, range) in [
        (SampleFormat::U8, PlaneLayout::Yuv420, ColourRange::Limited),
        (SampleFormat::U10, YUV, ColourRange::Full),
        (SampleFormat::U16, PlaneLayout::Grey, ColourRange::Limited),
        (SampleFormat::F32, YUV, ColourRange::Unspecified),
    ] {
        let tweaked = scene(sample, layout, range)
            .tweak(&settings)
            .expect("valid");
        let tolerance = if sample == SampleFormat::F32 {
            1e-5
        } else {
            1.0
        };
        revontulet_testkit::check_gpu(&tweaked, tolerance);
    }
}

/// PQ of 0, 203 and 1000 candela per square metre, from its formula in double
/// precision.
#[test]
fn tone_map_reads_pq() {
    let samples = [0.0, 0.580689, 0.751827, f32::INFINITY];
    let mut properties = FrameProperties::default();
    properties.colour.transfer = TransferFunction::Pq;
    properties.hdr.content_light = Some(ContentLight::new(1000, 400));
    let clip = painted(RGB_FLOATS, (4, 1), properties, move |at| samples[at.x]);
    let mapped = clip
        .tone_map(ToneCurve::reinhard(1000.0 / 203.0, 0.5), 1.0)
        .expect("valid");
    revontulet_testkit::check_gpu(&mapped, 1e-3);
    let frame = rendered(&mapped);
    assert_eq!(frame.properties().colour.transfer, TransferFunction::Linear);
    assert_eq!(frame.properties().hdr.content_light, None);
    let row = frame.rows::<f32>(0).expect("floats").next().expect("a row");
    // Light of 1 becomes 1 / 2 * (1 + 203 / 1000).
    for (sample, expected) in row.iter().zip([0.0, 0.6015, 1.0, 1.0]) {
        assert!((sample - expected).abs() < 1e-3, "{sample} {expected}");
    }
}

const RGB_FLOATS: (SampleFormat, PlaneLayout) = (SampleFormat::F32, PlaneLayout::Rgb);

/// Numbers from the original's formulas in double precision.
#[test]
fn tone_curves_are_those_of_the_originals() {
    let lights = [-1.0, 0.0, 0.1, 0.5, 2.0, 8.0];
    let paint = move |at: Position| lights[at.x];
    let mut linear = FrameProperties::default();
    linear.colour.transfer = TransferFunction::Linear;
    let clip = painted(RGB_FLOATS, (6, 1), linear, paint);
    for (curve, exposure, expected) in [
        (ToneCurve::hable(11.2), 2.0, HABLE),
        (ToneCurve::mobius(8.0, 0.3), 1.0, MOBIUS),
        (
            ToneCurve::mobius(1.0, 0.3),
            1.0,
            [0.0, 0.0, 0.1, 0.5, 1.0, 1.0],
        ),
        (ToneCurve::reinhard(8.0, 0.5), 1.0, REINHARD),
    ] {
        let mapped = clip.clone().tone_map(curve, exposure).expect("valid");
        revontulet_testkit::check_gpu(&mapped, 1e-6);
        let frame = rendered(&mapped);
        for plane in 0..3 {
            let row = frame.rows::<f32>(plane).expect("floats").next();
            for (sample, expected) in row.expect("a row").iter().zip(expected) {
                assert!(
                    (sample - expected).abs() < 1e-5,
                    "{curve:?}: {sample} {expected}"
                );
            }
        }
    }
}

const HABLE: [f32; 6] = [0.0, 0.0, 0.0742147, 0.3043006, 0.713238, 1.0];
const MOBIUS: [f32; 6] = [0.0, 0.0, 0.1, 0.4587629, 0.8299595, 1.0];
const REINHARD: [f32; 6] = [0.0, 0.0, 0.1022727, 0.375, 0.75, 1.0];

#[test]
fn retinex_is_the_same_on_the_gpu() {
    let mut settings = RetinexSettings::default();
    settings.sizes = vec![1.0, 7.0, 30.0];
    let mut uncut = settings.clone();
    (uncut.cut_dark, uncut.cut_bright) = (0.0, 0.0);
    uncut.chroma_protect = 1.0;
    for (sample, layout, range) in [
        (SampleFormat::U8, YUV, ColourRange::Limited),
        (SampleFormat::U10, YUV, ColourRange::Full),
        (SampleFormat::U16, PlaneLayout::Grey, ColourRange::Limited),
        (SampleFormat::U8, PlaneLayout::Rgb, ColourRange::Full),
        (
            SampleFormat::F32,
            PlaneLayout::Rgb,
            ColourRange::Unspecified,
        ),
    ] {
        // A cut can fall into the next of 4096 bins.
        let tolerance = match sample {
            SampleFormat::F32 => 0.001,
            SampleFormat::U16 => 64.0,
            _ => 1.0,
        };
        for settings in [&settings, &uncut] {
            let clip = scene(sample, layout, range)
                .retinex(settings)
                .expect("valid");
            revontulet_testkit::check_gpu(&clip, tolerance);
        }
        if layout == PlaneLayout::Rgb {
            let clip = scene(sample, layout, range).retinex_rgb(&in_rgb(&settings, 125.0));
            revontulet_testkit::check_gpu(&clip.expect("valid"), tolerance);
        }
    }
}

/// Row 1 of each plane, from the formulas of the originals in double precision with an
/// exact Gaussian.
const FOLLOWED_RGB: [[f32; 6]; 3] = [
    [1.0, 0.620183, 0.161619, 0.355725, 0.308848, 0.988001],
    [0.364888, 1.0, 0.513778, 0.049037, 0.654424, 0.284193],
    [0.72117, 0.322936, 0.865937, 0.221081, 1.0, 0.679012],
];
const FOLLOWED_YUV: [[f32; 6]; 3] = [
    [1.0, 0.711247, 0.190252, 0.850061, 0.343086, 0.783452],
    [-0.184284, 0.459895, -0.035203, -0.5, 0.129032, -0.259344],
    [0.168927, -0.294333, 0.369627, -0.103448, 0.5, 0.054599],
];
const APART: [[f32; 6]; 3] = [
    [1.0, 0.654736, 0.137892, 0.898063, 0.271064, 0.809807],
    [0.366016, 0.945216, 0.581758, 0.066827, 0.808983, 0.325612],
    [0.675631, 0.245517, 0.916766, 0.475093, 1.0, 0.607468],
];

#[test]
fn retinex_gives_the_numbers_of_the_originals() {
    let mut settings = RetinexSettings::default();
    settings.sizes = vec![1.0, 2.5];
    (settings.cut_dark, settings.cut_bright) = (0.0, 0.0);
    let scene = |layout| {
        let paint = move |at: Position| {
            let value = ((at.x * 37 + at.y * 61 + at.plane * 23) % 64) as f32 / 64.0 * 0.9 + 0.05;
            if layout == YUV && at.plane > 0 {
                value - 0.5
            } else {
                value
            }
        };
        painted(
            (SampleFormat::F32, layout),
            (6, 4),
            FrameProperties::default(),
            paint,
        )
    };
    for (clip, expected) in [
        (scene(PlaneLayout::Rgb).retinex(&settings), FOLLOWED_RGB),
        (scene(YUV).retinex(&settings), FOLLOWED_YUV),
        (
            scene(PlaneLayout::Rgb).retinex_rgb(&in_rgb(&settings, 125.0)),
            APART,
        ),
    ] {
        let clip = clip.expect("valid");
        revontulet_testkit::check_gpu(&clip, 1e-4);
        let frame = rendered(&clip);
        for (plane, expected) in expected.iter().enumerate() {
            let row = frame.rows::<f32>(plane).expect("floats").nth(1);
            for (sample, expected) in row.expect("a row").iter().zip(expected) {
                assert!(
                    (sample - expected).abs() < 1e-4,
                    "{plane}: {sample} {expected}"
                );
            }
        }
    }
}

/// One bright sample on black is far brighter than all its surroundings.
#[test]
fn many_wide_surroundings_do_not_overflow() {
    let mut settings = RetinexSettings::default();
    settings.sizes = vec![1000.0; 8];
    (settings.cut_dark, settings.cut_bright) = (0.0, 0.0);
    let paint = |at: Position| if (at.x, at.y) == (500, 9) { 1.0 } else { 0.0 };
    let format = (SampleFormat::F32, PlaneLayout::Grey);
    let clip = painted(format, (1001, 21), FrameProperties::default(), paint);
    let clip = clip.retinex(&settings).expect("valid");
    revontulet_testkit::check_gpu(&clip, 1e-4);
    let frame = rendered(&clip);
    let row = frame.rows::<f32>(0).expect("floats").nth(9).expect("a row");
    assert_eq!(row[498..503], [0.0, 0.0, 1.0, 0.0, 0.0]);
}

#[test]
fn frames_of_any_size_work() {
    let usual = RetinexSettings::default();
    for size in [(1, 1), (1, 9), (9, 1), (17, 3)] {
        for (layout, range) in [
            (YUV, ColourRange::Limited),
            (PlaneLayout::Rgb, ColourRange::Full),
        ] {
            let clip = painted((SampleFormat::U8, layout), size, stated(range), |at| {
                pattern(at) * 255.0
            });
            revontulet_testkit::check_gpu(&clip.retinex(&usual).expect("valid"), 1.0);
        }
    }
}

/// The part of the samples of a plane that are at most this.
fn part_up_to(frame: &Frame, limit: u16) -> f32 {
    let rows = frame.rows::<u16>(0).expect("16 bits");
    let count: usize = rows
        .map(|row| row.iter().filter(|&&s| s <= limit).count())
        .sum();
    count as f32 / (SIZE.0 * SIZE.1) as f32
}

#[test]
fn retinex_cuts_off_the_parts_it_was_told() {
    let mut settings = RetinexSettings::default();
    (settings.cut_dark, settings.cut_bright) = (0.1, 0.25);
    let scene = || scene(SampleFormat::U16, PlaneLayout::Grey, ColourRange::Full);
    let frame = rendered(&scene().retinex(&settings).expect("valid"));
    let dark = part_up_to(&frame, 0);
    let bright = 1.0 - part_up_to(&frame, u16::MAX - 1);
    assert!((dark - 0.1).abs() < 0.005, "{dark} is black");
    assert!((bright - 0.25).abs() < 0.005, "{bright} is white");
}

#[test]
fn retinex_brings_out_the_dark() {
    let mut settings = RetinexSettings::default();
    settings.sizes = vec![15.0];
    let clip = scene(SampleFormat::U8, PlaneLayout::Grey, ColourRange::Full);
    let left = |clip: &Clip| -> u32 {
        let frame = rendered(clip);
        let rows = frame.rows::<u8>(0).expect("bytes");
        rows.map(|row| {
            row[..20]
                .iter()
                .map(|&sample| u32::from(sample))
                .sum::<u32>()
        })
        .sum()
    };
    let brought_out = clip.clone().retinex(&settings).expect("valid");
    assert!(
        left(&brought_out) > 3 * left(&clip),
        "the left side is dark before"
    );
}

/// Rounding must not be taken for a picture. It depends on the value and on the place.
#[test]
fn a_picture_of_one_colour_stays() {
    let format = (SampleFormat::U8, PlaneLayout::Grey);
    for range in [ColourRange::Limited, ColourRange::Full] {
        let shape = FrameShape::new(format.0, format.1, 70, 33);
        let info = ClipInfo::try_new(shape, 256).expect("a valid clip");
        let clip = revontulet_testkit::painted_clip(info, stated(range), |at| at.frame as f32);
        let clip = clip.retinex(&RetinexSettings::default()).expect("valid");
        revontulet_testkit::check_gpu(&clip, 0.0);
        for value in 0..=255 {
            let frame = revontulet_testkit::render_frame(&clip, value.into()).expect("it renders");
            // Black and white of limited range are the ends.
            let expected = match range {
                ColourRange::Limited => value.max(16),
                _ => value,
            };
            for row in frame.rows::<u8>(0).expect("bytes") {
                assert!(
                    row.iter().all(|&sample| sample == expected),
                    "{range:?} {value}: {row:?}"
                );
            }
        }
    }
    let paint = |at: Position| [90.0, 60.0, 180.0][at.plane];
    let rgb = (SampleFormat::U8, PlaneLayout::Rgb);
    let clip = painted(rgb, (33, 20), stated(ColourRange::Full), paint);
    let usual = RetinexSettings::default();
    for same in [
        clip.clone().retinex(&usual),
        clip.retinex_rgb(&in_rgb(&usual, 125.0)),
    ] {
        let same = same.expect("valid");
        revontulet_testkit::check_gpu(&same, 0.0);
        let frame = rendered(&same);
        for (plane, expected) in [90, 60, 180].into_iter().enumerate() {
            let mut rows = frame.rows::<u8>(plane).expect("bytes");
            assert!(
                rows.all(|row| row.iter().all(|&sample| sample == expected)),
                "{plane}"
            );
        }
    }
}

/// A black frame with a tiny title: both cuts fall on black.
#[test]
fn a_nearly_empty_picture_stays() {
    let format = (SampleFormat::U8, PlaneLayout::Grey);
    let paint = |at: Position| if (at.x, at.y) == (50, 40) { 200.0 } else { 0.0 };
    let clip = painted(format, SIZE, stated(ColourRange::Full), paint);
    let mut settings = RetinexSettings::default();
    settings.sizes = vec![3.0];
    let clip = clip.retinex(&settings).expect("valid");
    revontulet_testkit::check_gpu(&clip, 0.0);
    let frame = rendered(&clip);
    let row = frame.rows::<u8>(0).expect("bytes").nth(40).expect("a row");
    assert_eq!(row[49..52], [0, 200, 0]);
}

fn wrong_argument(result: revontulet_api::Result<Clip>) -> String {
    match result.map(|_| ()) {
        Err(Error::InvalidArgument { argument, .. }) => argument.into_owned(),
        other => panic!("{other:?} is not about an argument"),
    }
}

#[test]
fn settings_out_of_range_are_refused() {
    let yuv = || scene(SampleFormat::U8, YUV, ColourRange::Limited);
    let rgb = || {
        scene(
            SampleFormat::F32,
            PlaneLayout::Rgb,
            ColourRange::Unspecified,
        )
    };
    for (wrong, change) in [
        ("hue", (|s| s.hue = f32::NAN) as fn(&mut TweakSettings)),
        ("saturation", |s| s.saturation = -0.1),
        ("brightness", |s| s.brightness = 256.0),
        ("contrast", |s| s.contrast = 101.0),
    ] {
        let mut settings = TweakSettings::default();
        change(&mut settings);
        assert_eq!(wrong_argument(yuv().tweak(&settings)), wrong);
    }
    assert_eq!(
        wrong_argument(rgb().tweak(&TweakSettings::default())),
        "clip"
    );
    for (wrong, curve, exposure) in [
        ("peak", ToneCurve::hable(0.5), 1.0),
        ("linear_until", ToneCurve::mobius(2.0, 1.0), 1.0),
        ("contrast", ToneCurve::reinhard(2.0, 0.0), 1.0),
        ("exposure", ToneCurve::hable(2.0), 0.0),
    ] {
        assert_eq!(wrong_argument(rgb().tone_map(curve, exposure)), wrong);
    }
    assert_eq!(
        wrong_argument(yuv().tone_map(ToneCurve::hable(2.0), 1.0)),
        "clip"
    );
    for (wrong, change) in [
        ("sizes", (|s| s.sizes.clear()) as fn(&mut RetinexSettings)),
        ("sizes", |s| s.sizes = vec![1.0; 9]),
        ("sizes", |s| s.sizes = vec![0.0]),
        ("cut_dark", |s| s.cut_dark = 0.5),
        ("cut_bright", |s| s.cut_bright = -0.1),
        ("chroma_protect", |s| s.chroma_protect = 0.9),
    ] {
        let mut settings = RetinexSettings::default();
        change(&mut settings);
        assert_eq!(wrong_argument(yuv().retinex(&settings)), wrong);
    }
    let usual = RetinexSettings::default();
    assert_eq!(
        wrong_argument(yuv().retinex_rgb(&in_rgb(&usual, 125.0))),
        "clip"
    );
    assert_eq!(
        wrong_argument(rgb().retinex_rgb(&in_rgb(&usual, 0.0))),
        "restore"
    );
    let small = scene(SampleFormat::U8, PlaneLayout::Yuv420, ColourRange::Limited);
    assert_eq!(wrong_argument(small.retinex(&usual)), "clip");
}

#[test]
fn frames_that_do_not_fit_are_refused() {
    let failure = |clip: revontulet_api::Result<Clip>| {
        let result = revontulet_testkit::render_frame(&clip.expect("valid"), 0);
        result.expect_err("the frame must fail").to_string()
    };
    let unstated = |layout| scene(SampleFormat::U8, layout, ColourRange::Unspecified);
    let mut tweak = TweakSettings::default();
    tweak.contrast = 1.1;
    let usual = RetinexSettings::default();
    for clip in [unstated(YUV).tweak(&tweak), unstated(YUV).retinex(&usual)] {
        let error = failure(clip);
        assert!(error.contains("colour range"), "{error}");
    }
    let limited = scene(SampleFormat::U8, PlaneLayout::Rgb, ColourRange::Limited);
    let error = failure(limited.retinex(&usual));
    assert!(error.contains("limited range"), "{error}");

    let mut curved = FrameProperties::default();
    curved.colour.transfer = TransferFunction::Hlg;
    let clip = painted(RGB_FLOATS, (4, 4), curved, |_| 0.5);
    let error = failure(clip.tone_map(ToneCurve::hable(2.0), 1.0));
    assert!(error.contains("not Linear or Pq"), "{error}");

    let mut interlaced = stated(ColourRange::Full);
    interlaced.field_order = FieldOrder::TopFirst;
    let clip = painted((SampleFormat::U8, YUV), (4, 4), interlaced, |_| 100.0);
    let error = failure(clip.clone().retinex(&usual));
    assert!(error.contains("interlaced"), "{error}");
    // This does not mix rows.
    rendered(&clip.tweak(&tweak).expect("valid"));
}

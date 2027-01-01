//! `ringing_mask` and `bright_text_mask` against results of vs-jetpack in 16 bits, which are in
//! `data` in steps of 8-bit video.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_scripts::RingingMaskSettings;
use revontulet_scripts::ScriptsExt;

type Change = fn(&mut RingingMaskSettings);

const WIDTH: usize = 128;
const HEIGHT: usize = 96;

/// How far from an edge of the picture samples are compared: the original mirrors it there.
const MARGIN: usize = 14;

/// Lines, texture, a disc and bright strokes, in 8 bits.
const SOURCE: &[u8] = include_bytes!("data/masks2_src.u8");

/// What one step of 8-bit video is. Where numbers stand for a part of white, as in most masks,
/// white is the largest number, and else 255 steps.
fn step(sample: SampleFormat, is_part: bool) -> f32 {
    match sample.max_value().map(f32::from) {
        None => 1.0 / 255.0,
        Some(most) if is_part => most / 255.0,
        Some(most) => (most + 1.0) / 256.0,
    }
}

fn clip(sample: SampleFormat, layout: PlaneLayout, field_order: FieldOrder) -> Clip {
    let info = ClipInfo::try_new(FrameShape::new(sample, layout, WIDTH, HEIGHT), 1);
    let mut properties = FrameProperties::default();
    properties.field_order = field_order;
    revontulet_testkit::painted_clip(info.expect("a valid clip"), properties, move |at| {
        f32::from(SOURCE[at.y * WIDTH + at.x]) * step(sample, false)
    })
}

fn grey(sample: SampleFormat) -> Clip {
    clip(sample, PlaneLayout::Grey, FieldOrder::Progressive)
}

/// The only plane of a mask, in steps of 8-bit video.
fn samples(mask: &Clip, is_part: bool) -> Vec<f32> {
    assert_eq!(mask.info().layout, PlaneLayout::Grey, "masks are grey");
    let frame = revontulet_testkit::render_frame(mask, 0).expect("it renders");
    let numbers: Vec<f32> = match mask.info().sample {
        SampleFormat::U8 => {
            let rows = frame.rows::<u8>(0).expect("8 bits");
            rows.flatten().map(|at| f32::from(*at)).collect()
        }
        SampleFormat::F32 => {
            let rows = frame.rows::<f32>(0).expect("floats");
            rows.flatten().copied().collect()
        }
        _ => {
            let rows = frame.rows::<u16>(0).expect("16 bits");
            rows.flatten().map(|at| f32::from(*at)).collect()
        }
    };
    let step = step(mask.info().sample, is_part);
    numbers.into_iter().map(|number| number / step).collect()
}

fn check(mask: Result<Clip>, is_part: bool, expected: &[u8], tolerance: f32) {
    let mask = mask.expect("valid settings");
    let (expected, _) = expected.as_chunks::<4>();
    for (n, (found, expected)) in samples(&mask, is_part).iter().zip(expected).enumerate() {
        let (x, y) = (n % WIDTH, n / WIDTH);
        let is_inside = (MARGIN..WIDTH - MARGIN).contains(&x);
        if is_inside && (MARGIN..HEIGHT - MARGIN).contains(&y) {
            let expected = f32::from_le_bytes(*expected);
            let is_close = (found - expected).abs() < tolerance;
            assert!(
                is_close,
                "{:?}, {x}, {y}: {found}, {expected}",
                mask.info().sample
            );
        }
    }
    let is_float = mask.info().sample == SampleFormat::F32;
    revontulet_testkit::check_gpu(&mask, if is_float { 0.0001 } else { 1.0 });
}

fn wide() -> RingingMaskSettings {
    let mut settings = RingingMaskSettings::default();
    settings.radius = 4;
    // `brz` 0.2 of the original.
    settings.kept_edges = (0.195 + 0.2 * 0.185) * 255.0;
    settings
}

/// 8-bit masks are rounded once.
#[test]
fn ringing_mask_equals_the_original() {
    for (sample, tolerance) in [
        (SampleFormat::F32, 0.1),
        (SampleFormat::U16, 0.1),
        (SampleFormat::U10, 0.6),
        (SampleFormat::U8, 0.6),
    ] {
        let expected = include_bytes!("data/masks2_ringing.f32");
        let settings = RingingMaskSettings::default();
        check(
            grey(sample).ringing_mask(&settings),
            true,
            expected,
            tolerance,
        );
        let expected = include_bytes!("data/masks2_ringing_wide.f32");
        check(
            grey(sample).ringing_mask(&wide()),
            true,
            expected,
            tolerance,
        );
    }
}

#[test]
fn bright_text_mask_equals_the_original() {
    let expected = include_bytes!("data/masks2_credit.f32");
    for (sample, tolerance) in [
        (SampleFormat::F32, 0.01),
        (SampleFormat::U16, 0.02),
        (SampleFormat::U8, 1.1),
    ] {
        // The original compares with white as the largest number.
        let threshold = 229.5;
        check(
            grey(sample).bright_text_mask(threshold),
            false,
            expected,
            tolerance,
        );
    }
}

/// Upright lines, 2 samples wide, on 40.
#[test]
fn text_has_to_be_brighter_than_the_threshold() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let properties = FrameProperties::default();
    let lines = revontulet_testkit::painted_clip(info, properties, |at| {
        let steps = match at.x / 2 {
            10 => 211.0,
            30 => 215.0,
            // Brighter than white.
            50 => 600.0,
            _ => 40.0,
        };
        steps / 255.0
    });
    let mask = lines.bright_text_mask(213.0).expect("valid");
    let found = samples(&mask, false);
    let row = &found[HEIGHT / 2 * WIDTH..][..WIDTH];
    for (x, expected) in [(20, 0.0), (60, 215.0), (100, 255.0)] {
        assert!((row[x] - expected).abs() < 0.01, "{x}: {}", row[x]);
    }
}

/// The numbers of the original.
#[test]
fn the_defaults_are_those_of_the_original() {
    let (thmi, thma, thlimi, thlima, brz) = (0.315, 0.5, 0.195, 0.392, 0.35);
    let settings = RingingMaskSettings::default();
    let strong = [thmi, thmi + thlima - thlimi].map(|part: f32| part * 255.0);
    let found = [settings.strong_edges.start, settings.strong_edges.end];
    for (found, expected) in found.into_iter().zip(strong) {
        assert!((found - expected).abs() < 0.01, "{found}, {expected}");
    }
    let kept = (thlimi + brz * (thma - thmi)) * 255.0;
    assert!((settings.kept_edges - kept).abs() < 0.01, "{kept}");
}

#[test]
fn only_the_brightness_counts() {
    let order = FieldOrder::Progressive;
    let clips = [PlaneLayout::Grey, PlaneLayout::Yuv420]
        .map(|layout| clip(SampleFormat::U8, layout, order));
    let settings = RingingMaskSettings::default();
    let masks = clips.clone().map(|clip| clip.ringing_mask(&settings));
    let [grey, colour] = masks.map(|mask| samples(&mask.expect("valid"), true));
    assert_eq!(grey, colour, "ringing");
    let masks = clips.map(|clip| clip.bright_text_mask(200.0));
    let [grey, colour] = masks.map(|mask| samples(&mask.expect("valid"), false));
    assert_eq!(grey, colour, "text");
}

#[test]
fn what_cannot_be_done_is_refused() {
    let changes: [(Change, &str); 6] = [
        (|settings| settings.radius = 0, "invalid radius"),
        (|settings| settings.radius = 17, "invalid radius"),
        (
            |settings| settings.strong_edges = -1.0..9.0,
            "invalid strong_edges",
        ),
        (
            |settings| settings.strong_edges = 9.0..9.0,
            "invalid strong_edges",
        ),
        (
            |settings| settings.kept_edges = f32::NAN,
            "invalid kept_edges",
        ),
        (|settings| settings.kept_edges = 256.0, "invalid kept_edges"),
    ];
    let sample = SampleFormat::U8;
    for (change, part) in changes {
        let mut settings = RingingMaskSettings::default();
        change(&mut settings);
        let error = grey(sample)
            .ringing_mask(&settings)
            .expect_err("out of range");
        assert!(error.to_string().contains(part), "{error}");
    }
    let error = grey(sample)
        .bright_text_mask(256.0)
        .expect_err("out of range");
    assert!(error.to_string().contains("invalid threshold"), "{error}");
    let masks: [fn(Clip) -> Result<Clip>; 2] = [
        |clip| clip.ringing_mask(&RingingMaskSettings::default()),
        |clip| clip.bright_text_mask(213.0),
    ];
    for mask in masks {
        let rgb = mask(clip(sample, PlaneLayout::Rgb, FieldOrder::Progressive));
        let error = rgb.expect_err("no brightness").to_string();
        assert!(error.contains("_mask"), "{error}");
        let interlaced = clip(sample, PlaneLayout::Grey, FieldOrder::TopFirst);
        let made = mask(interlaced).expect("valid settings");
        let error = revontulet_testkit::render_frame(&made, 0).expect_err("two moments");
        assert!(error.to_string().contains("interlaced"), "{error}");
    }
}

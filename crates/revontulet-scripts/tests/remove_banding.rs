//! `remove_banding`, compared with how much the originals removed from the same picture.

use revontulet_api::ChromaLocation;
use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_scripts::BandingMethod;
use revontulet_scripts::RemoveBandingSettings;
use revontulet_scripts::ScriptsExt;
use revontulet_testkit::Position;

const WIDTH: usize = 480;
const HEIGHT: usize = 270;

/// Side of the square for the mean that shows banding.
const SQUARE: usize = 9;

type Change = fn(&mut RemoveBandingSettings);

/// A gradient, in steps of 8-bit video.
fn gradient(at: Position) -> f32 {
    60.0 + at.x as f32 / 24.0 + at.y as f32 / 40.0
}

/// Thin lines at the bottom.
fn lines(at: Position) -> f32 {
    if at.x % 60 < 2 && at.y > 200 {
        50.0
    } else {
        0.0
    }
}

fn grain(at: Position) -> f32 {
    let Position { x, y, .. } = at;
    (((x * 7919 + y * 104_729 + x * y * 13) % 7) as f32 - 3.0) * 0.8
}

fn banded(at: Position) -> f32 {
    (gradient(at) + 0.5).floor() + lines(at)
}

fn banded_with_grain(at: Position) -> f32 {
    banded(at) + grain(at)
}

fn clip(sample: SampleFormat, layout: PlaneLayout, paint: fn(Position) -> f32) -> Clip {
    let info = ClipInfo::try_new(FrameShape::new(sample, layout, WIDTH, HEIGHT), 1);
    let step = sample
        .max_value()
        .map_or(1.0 / 255.0, |most| (f32::from(most) + 1.0) / 256.0);
    let mut properties = FrameProperties::default();
    properties.colour.chroma_location = ChromaLocation::Left;
    let info = info.expect("a valid clip");
    revontulet_testkit::painted_clip(info, properties, move |at| paint(at) * step)
}

/// How a 16-bit result differs from the picture without banding, in steps of 8-bit video.
struct Errors {
    /// The root of the mean square of the difference.
    all: f32,
    /// The same for means over squares, which leaves out grain and dither.
    banding: f32,
    /// How much a sample of or next to a line changed at most.
    lines: f32,
}

fn errors(made: &Clip, source: fn(Position) -> f32, truth: fn(Position) -> f32) -> Errors {
    let frame = revontulet_testkit::render_frame(made, 0).expect("it renders");
    let rows = frame.rows::<u16>(0).expect("16 bits");
    let rows: Vec<Vec<f32>> = rows
        .map(|row| row.iter().map(|&at| f32::from(at) / 256.0).collect())
        .collect();
    let at = |x, y| Position {
        frame: 0,
        plane: 0,
        x,
        y,
    };
    let error = |x: usize, y: usize| rows[y][x] - truth(at(x, y));
    let (mut all, mut banding, mut count) = (0.0, 0.0, 0.0);
    for y in 30..190 {
        for x in 30..WIDTH - 30 {
            all += error(x, y).powi(2);
            let mut sum = 0.0;
            for near_y in y - SQUARE / 2..=y + SQUARE / 2 {
                for near_x in x - SQUARE / 2..=x + SQUARE / 2 {
                    sum += error(near_x, near_y);
                }
            }
            banding += (sum / (SQUARE * SQUARE) as f32).powi(2);
            count += 1.0;
        }
    }
    let mut lines = 0.0_f32;
    for (y, row) in rows.iter().enumerate().skip(210) {
        for (x, found) in row.iter().enumerate() {
            lines = lines.max((found - source(at(x, y))).abs());
        }
    }
    Errors {
        all: f32::sqrt(all / count),
        banding: f32::sqrt(banding / count),
        lines,
    }
}

fn grey(paint: fn(Position) -> f32) -> Clip {
    clip(SampleFormat::U16, PlaneLayout::Grey, paint)
}

/// The numbers are what the originals left of the same picture, with `DebandF3K` of vszip. Other
/// random numbers move them by some thousandths.
fn check(made: &Errors, all: f32, banding: f32, lines: f32) {
    let found = [made.all, made.banding, made.lines];
    let close = [0.01, 0.01, 0.1];
    for ((found, expected), close) in found.into_iter().zip([all, banding, lines]).zip(close) {
        assert!((found - expected).abs() < close, "{found}, {expected}");
    }
}

fn below_grain(threshold: f32, change: f32) -> RemoveBandingSettings {
    let mut settings = RemoveBandingSettings::below_grain();
    settings.luma_threshold = threshold;
    settings.darker = change;
    settings.brighter = change;
    settings
}

#[test]
fn it_removes_as_much_as_the_originals() {
    let made = |settings: &RemoveBandingSettings| {
        let made = grey(banded).remove_banding(settings);
        errors(&made.expect("valid settings"), banded, gradient)
    };
    check(&errors(&grey(banded), banded, gradient), 0.289, 0.165, 0.0);
    check(&made(&RemoveBandingSettings::default()), 0.040, 0.010, 0.69);
    check(
        &made(&RemoveBandingSettings::below_grain()),
        0.228,
        0.101,
        0.31,
    );
    check(&made(&below_grain(260.0 / 257.0, 0.6)), 0.145, 0.016, 0.62);
}

#[test]
fn it_leaves_as_much_grain_as_the_originals() {
    let made = |settings: &RemoveBandingSettings| {
        let made = grey(banded_with_grain).remove_banding(settings);
        let truth = |at| gradient(at) + grain(at);
        errors(&made.expect("valid settings"), banded_with_grain, truth)
    };
    check(&made(&RemoveBandingSettings::default()), 0.313, 0.116, 1.10);
    check(
        &made(&RemoveBandingSettings::below_grain()),
        0.303,
        0.162,
        0.31,
    );
    check(&made(&below_grain(260.0 / 257.0, 0.6)), 0.431, 0.149, 0.63);
}

#[test]
fn it_is_the_same_on_the_gpu() {
    for settings in [
        RemoveBandingSettings::three_passes(),
        RemoveBandingSettings::below_grain(),
    ] {
        for (sample, tolerance) in [
            (SampleFormat::U8, 0.0),
            (SampleFormat::U16, 1.0),
            (SampleFormat::F32, 1e-5),
        ] {
            let source = clip(sample, PlaneLayout::Yuv420, banded_with_grain);
            let made = source.remove_banding(&settings).expect("valid settings");
            revontulet_testkit::check_gpu(&made, tolerance);
        }
    }
}

/// The samples of a plane.
fn samples(clip: &Clip, plane: usize) -> Vec<u16> {
    let frame = revontulet_testkit::render_frame(clip, 0).expect("it renders");
    let rows = frame.rows::<u16>(plane).expect("16 bits");
    rows.flatten().copied().collect()
}

#[test]
fn a_threshold_of_none_leaves_its_planes_alone() {
    let source = || clip(SampleFormat::U16, PlaneLayout::Yuv420, banded);
    for method in [BandingMethod::ThreePasses, BandingMethod::BelowGrain(0.5)] {
        for is_luma in [true, false] {
            let mut settings = RemoveBandingSettings::default();
            settings.method = method;
            if is_luma {
                settings.luma_threshold = 0.0;
            } else {
                settings.chroma_threshold = 0.0;
            }
            let made = source().remove_banding(&settings).expect("valid settings");
            let changed = [0, 1, 2].map(|plane| samples(&made, plane) != samples(&source(), plane));
            assert_eq!(changed, [!is_luma, is_luma, is_luma], "{method:?}");
        }
    }
}

#[test]
fn another_seed_and_other_limits_give_other_pictures() {
    let changes: [Change; 5] = [
        |settings| settings.seed = 1,
        |settings| settings.radius = 8,
        |settings| settings.darker = 0.1,
        |settings| settings.brighter = 0.1,
        |settings| settings.softness = 1.0,
    ];
    let made = |settings: &RemoveBandingSettings| {
        let made = grey(banded_with_grain).remove_banding(settings);
        samples(&made.expect("valid settings"), 0)
    };
    for first in [
        RemoveBandingSettings::three_passes(),
        RemoveBandingSettings::below_grain(),
    ] {
        let expected = made(&first);
        for (number, change) in changes.into_iter().enumerate() {
            let mut settings = first.clone();
            change(&mut settings);
            assert!(made(&settings) != expected, "change {number} does nothing");
        }
    }
    let mut blurred = RemoveBandingSettings::below_grain();
    let expected = made(&blurred);
    blurred.method = BandingMethod::BelowGrain(2.0);
    assert!(made(&blurred) != expected, "the blur does nothing");
}

#[test]
fn settings_out_of_range_are_refused() {
    let changes: [(&str, Change); 7] = [
        ("radius", |settings| settings.radius = 0),
        ("radius", |settings| settings.radius = 192),
        ("luma_threshold: it is 300", |settings| {
            settings.luma_threshold = 300.0;
        }),
        ("chroma_threshold", |settings| {
            settings.chroma_threshold = f32::NAN
        }),
        ("darker", |settings| settings.darker = -1.0),
        ("softness", |settings| settings.softness = 0.5),
        ("method", |settings| {
            settings.method = BandingMethod::BelowGrain(65.0);
        }),
    ];
    for (name, change) in changes {
        let mut settings = RemoveBandingSettings::default();
        change(&mut settings);
        let error = grey(banded).remove_banding(&settings);
        let error = error.expect_err("it is out of range").to_string();
        assert!(error.contains(name), "{name}: {error}");
    }
    let mut widest = RemoveBandingSettings::default();
    widest.radius = 191;
    assert!(
        grey(banded).remove_banding(&widest).is_ok(),
        "191 is the most"
    );
}

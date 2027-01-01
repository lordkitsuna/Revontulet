//! The smoothing filters, seen from outside.

use std::ops::RangeInclusive;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourRange;
use revontulet_api::FieldOrder;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_smooth::BilateralSettings;
use revontulet_smooth::ClenseFrames;
use revontulet_smooth::FluxSmoothSettings;
use revontulet_smooth::SmoothExt;
use revontulet_smooth::TemporalSmoothSettings;
use revontulet_testkit::Position;

const EACH_FORMAT: [(SampleFormat, PlaneLayout); 4] = [
    (SampleFormat::U8, PlaneLayout::Yuv420),
    (SampleFormat::U10, PlaneLayout::Yuv422),
    (SampleFormat::U16, PlaneLayout::Rgb),
    (SampleFormat::F32, PlaneLayout::Yuv444),
];

fn painted(
    sample: SampleFormat,
    layout: PlaneLayout,
    properties: FrameProperties,
    paint: impl Fn(Position) -> f32 + Send + Sync + 'static,
) -> Clip {
    let info = ClipInfo::try_new(FrameShape::new(sample, layout, 37, 22), 5);
    revontulet_testkit::painted_clip(info.expect("a valid clip"), properties, paint)
}

/// A slope with noise of up to `noise` steps of 8-bit video, and little noise in
/// every other frame, where many samples are equal.
fn noisy(sample: SampleFormat, layout: PlaneLayout, noise: u32) -> Clip {
    let step = f32::from(sample.max_value().unwrap_or(1)) / 255.0;
    painted(sample, layout, FrameProperties::default(), move |at| {
        let mut state = (at.frame * 7919 + at.plane * 104_729 + at.y * 1_299_709 + at.x) as u32;
        for shift in [15, 13] {
            state = (state ^ state >> shift).wrapping_mul(0x2c1b_3c6d);
        }
        let noise = if at.frame % 2 == 0 { noise } else { 4 };
        let value = (2 * at.x + at.y) as f32 + ((state >> 16) % noise) as f32;
        match step < 1.0 {
            true => value * step,
            false => (value.min(255.0) * step).floor(),
        }
    })
}

fn render(clip: &Clip, n: usize) -> Frame {
    revontulet_testkit::render_frame(clip, n).expect("the frame renders")
}

/// The first plane of an 8-bit frame.
fn rows(frame: &Frame) -> Vec<Vec<u8>> {
    let rows = frame.rows::<u8>(0).expect("the plane is in 8 bits");
    rows.map(<[u8]>::to_vec).collect()
}

/// Checks a filter on the GPU in every format.
/// `rounding` is how far integers may be off, in their own steps.
fn check(rounding: f32, filter: impl Fn(Clip) -> Result<Clip>) {
    for (sample, layout) in EACH_FORMAT {
        let clip = filter(noisy(sample, layout, 170)).expect("the settings are valid");
        let tolerance = match sample {
            SampleFormat::F32 => 1e-5,
            _ => rounding,
        };
        revontulet_testkit::check_gpu(&clip, tolerance);
    }
}

fn check_remove_grain(modes: RangeInclusive<u8>) {
    for mode in modes {
        check(0.0, |clip| clip.remove_grain(&[mode]));
    }
}

fn check_repair(modes: RangeInclusive<u8>) {
    for mode in modes {
        check(0.0, |clip| {
            // Not made by a filter: in floats, the last bit of a mean may differ
            // on a GPU, and decides between lines that cost the same.
            let reference = noisy(clip.info().sample, clip.info().layout, 40);
            clip.repair(reference, &[mode])
        });
    }
}

fn flux(temporal: f32, spatial: Option<f32>) -> FluxSmoothSettings {
    let mut settings = FluxSmoothSettings::default();
    (settings.temporal, settings.spatial) = (temporal, spatial);
    settings
}

fn bilateral(spatial: f32, contrast: f32, guide: Option<Clip>) -> BilateralSettings {
    let mut settings = BilateralSettings::default();
    settings.spatial = spatial;
    settings.contrast = contrast;
    settings.guide = guide;
    settings
}

// Several tests, so that they run at the same time.

#[test]
fn blurs_have_the_documented_defaults() {
    let usual = BilateralSettings::default();
    assert_eq!((usual.spatial, usual.contrast), (1.5, 8.0), "both");
    assert!(usual.guide.is_none(), "no guide");
}

#[test]
fn remove_grain_1_to_8_is_exact_on_the_gpu() {
    check_remove_grain(1..=8);
}

#[test]
fn remove_grain_9_to_16_is_exact_on_the_gpu() {
    check_remove_grain(9..=16);
}

#[test]
fn remove_grain_17_to_24_is_exact_on_the_gpu() {
    check_remove_grain(17..=24);
}

#[test]
fn repair_1_to_8_is_exact_on_the_gpu() {
    check_repair(1..=8);
}

#[test]
fn repair_9_to_16_is_exact_on_the_gpu() {
    check_repair(9..=16);
}

#[test]
fn repair_17_to_24_is_exact_on_the_gpu() {
    check_repair(17..=24);
}

#[test]
fn limits_by_two_samples_are_exact_on_the_gpu() {
    for mode in 1..=2 {
        check(0.0, |clip| clip.vertical_cleaner(&[mode]));
    }
    for frames in [
        ClenseFrames::Around,
        ClenseFrames::Later,
        ClenseFrames::Earlier,
    ] {
        check(0.0, |clip| clip.clense(frames));
    }
}

#[test]
fn temporal_median_is_exact_on_the_gpu() {
    for radius in [1, 2, 6] {
        check(0.0, |clip| clip.temporal_median(radius));
    }
}

#[test]
fn median_is_exact_on_the_gpu() {
    for radius in [1, 3, 7] {
        check(0.0, |clip| clip.median(radius));
    }
}

#[test]
fn means_are_the_same_on_the_gpu() {
    check(1.0, |clip| clip.flux_smooth(&flux(7.0, None)));
    check(1.0, |clip| clip.flux_smooth(&flux(20.0, Some(9.0))));
    check(1.0, |clip| clip.average_frames(&[1.0, 2.0, 5.0, 2.0, -1.0]));
    check(1.0, |clip| clip.bilateral(&bilateral(1.5, 12.0, None)));
    check(1.0, |clip| {
        let reference = clip.clone().median(2)?;
        clip.bilateral(&bilateral(1.5, 12.0, Some(reference)))
    });
}

#[test]
fn temporal_smooth_is_the_same_on_the_gpu() {
    let mut settings = TemporalSmoothSettings::default();
    check(1.0, |clip| clip.temporal_smooth(&settings));
    settings.frames = 6;
    settings.threshold = 90;
    settings.free = 100;
    settings.chroma_threshold = 0;
    check(1.0, |clip| clip.temporal_smooth(&settings));
}

/// One bright sample in a dark picture.
fn spot(in_frame: impl Fn(usize) -> bool + Send + Sync + 'static) -> Clip {
    let paint = move |at: Position| match (at.x, at.y) {
        (9, 9) if in_frame(at.frame) => 200.0,
        _ => 50.0,
    };
    let (sample, layout) = (SampleFormat::U8, PlaneLayout::Grey);
    painted(sample, layout, FrameProperties::default(), paint)
}

#[test]
fn spots_go_away() {
    let always = |clip: Clip| rows(&render(&clip, 2))[9][9];
    let remove = |mode| spot(|_| true).remove_grain(&[mode]).expect("it exists");
    for mode in [1, 4, 17, 19] {
        assert_eq!(always(remove(mode)), 50, "mode {mode}");
    }
    assert_eq!(always(remove(20)), 67, "the mean of nine");
    assert_eq!(always(spot(|_| true).median(1).expect("it is valid")), 50);
    let short = || spot(|frame| frame == 2);
    for clip in [
        short().temporal_median(1),
        short().clense(ClenseFrames::Around),
        short().clense(ClenseFrames::Later),
        short().clense(ClenseFrames::Earlier),
        short().average_frames(&[1.0, 0.0, 1.0]),
    ] {
        assert_eq!(always(clip.expect("the settings are valid")), 50);
    }
}

#[test]
fn thresholds_decide_what_is_mixed() {
    let short = || spot(|frame| frame == 2);
    let middle = |clip: Result<Clip>| rows(&render(&clip.expect("valid"), 2))[9][9];
    assert_eq!(middle(short().flux_smooth(&flux(149.0, None))), 200);
    assert_eq!(middle(short().flux_smooth(&flux(150.0, None))), 100);
    let mut settings = TemporalSmoothSettings::default();
    settings.frames = 1;
    settings.threshold = 150;
    settings.free = 150;
    assert_eq!(middle(short().temporal_smooth(&settings)), 200);
    settings.threshold = 151;
    assert_eq!(middle(short().temporal_smooth(&settings)), 100);
}

/// The frame before the first one does not exist, so the first one is taken
/// twice.
#[test]
fn the_ends_of_a_clip_use_the_current_frame() {
    let first = spot(|frame| frame == 0);
    let mean = first.average_frames(&[1.0, 1.0, 1.0]).expect("valid");
    assert_eq!(rows(&render(&mean, 0))[9][9], 150);
}

#[test]
fn each_plane_has_its_mode() {
    let clip = noisy(SampleFormat::U8, PlaneLayout::Yuv420, 60);
    let source = render(&clip, 0);
    let cleaned = render(&clip.remove_grain(&[20, 0]).expect("valid"), 0);
    assert_ne!(rows(&source), rows(&cleaned), "the first plane changes");
    for plane in [1, 2] {
        let [before, after] = [&source, &cleaned].map(|frame| {
            let rows = frame.rows::<u8>(plane).expect("the plane is in 8 bits");
            rows.map(<[u8]>::to_vec).collect::<Vec<_>>()
        });
        assert_eq!(before, after, "plane {plane}");
    }
}

/// Modes 13 and 14 make up one field, and keep the other.
#[test]
fn field_modes_keep_the_other_rows() {
    let clip = noisy(SampleFormat::U8, PlaneLayout::Grey, 60);
    let source = rows(&render(&clip, 0));
    for (mode, kept) in [(13, 1), (14, 0), (15, 1), (16, 0)] {
        let made = rows(&render(
            &clip.clone().remove_grain(&[mode]).expect("valid"),
            0,
        ));
        for y in 1..source.len() - 1 {
            let is_same = source[y] == made[y];
            assert_eq!(is_same, y % 2 == kept, "mode {mode}, row {y}");
        }
    }
}

#[test]
fn large_weights_keep_a_still_picture() {
    let (sample, layout) = (SampleFormat::U16, PlaneLayout::Grey);
    let paint = |at: Position| (at.x * 1771 + at.y) as f32;
    let still = painted(sample, layout, FrameProperties::default(), paint);
    let mean = still.clone().average_frames(&[1000.0, -1999.0, 1000.0]);
    let mean = mean.expect("the weights add up to 1");
    revontulet_testkit::check_gpu(&mean, 0.0);
    let [before, after] = [&still, &mean].map(|clip| render(clip, 2));
    assert_eq!(revontulet_testkit::first_difference(&before, &after), None);
}

/// The margins and squares are larger than these pictures, and there are no
/// other frames.
#[test]
fn tiny_clips_work() {
    for (width, height) in [(1, 1), (2, 3), (3, 1)] {
        let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, width, height);
        let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
        let paint = |at: Position| (90 * at.x + 40 * at.y) as f32;
        let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
        for filtered in [
            clip.clone().remove_grain(&[20]),
            clip.clone().vertical_cleaner(&[2]),
            clip.clone().median(7),
            clip.temporal_median(6),
        ] {
            revontulet_testkit::check_gpu(&filtered.expect("valid"), 0.0);
        }
    }
}

#[test]
fn invalid_settings_are_refused() {
    let clip = || noisy(SampleFormat::U8, PlaneLayout::Grey, 4);
    let other = noisy(SampleFormat::U10, PlaneLayout::Grey, 4);
    let mut settings = TemporalSmoothSettings::default();
    settings.full_weight_frames = 0;
    for (name, result) in [
        ("an unknown mode", clip().remove_grain(&[25])),
        ("no mode", clip().remove_grain(&[])),
        ("too many modes", clip().vertical_cleaner(&[1, 1])),
        ("another format", clip().repair(other, &[1])),
        ("a threshold", clip().flux_smooth(&flux(f32::NAN, None))),
        ("a radius", clip().temporal_median(7)),
        ("another radius", clip().median(0)),
        ("an even number", clip().average_frames(&[1.0, 1.0])),
        ("a sum of 0", clip().average_frames(&[1.0, 0.0, -1.0])),
        ("nearly 0", clip().average_frames(&[0.4, 0.3, -0.7])),
        ("infinity", clip().average_frames(&[f32::INFINITY])),
        ("a strength", clip().temporal_smooth(&settings)),
        ("a blur", clip().bilateral(&bilateral(6.5, 5.0, None))),
    ] {
        assert!(result.is_err(), "{name}");
    }
}

#[test]
fn interlaced_frames_are_not_mixed() {
    let mut properties = FrameProperties::default();
    properties.field_order = FieldOrder::TopFirst;
    let clip = painted(SampleFormat::U8, PlaneLayout::Grey, properties, |_| 9.0);
    let is_refused =
        |clip: Result<Clip>| revontulet_testkit::render_frame(&clip.expect("valid"), 0).is_err();
    assert!(is_refused(clip.clone().remove_grain(&[1])), "a mean");
    assert!(is_refused(clip.clone().median(1)), "a median");
    let progressive = painted(
        SampleFormat::U8,
        PlaneLayout::Grey,
        FrameProperties::default(),
        |_| 9.0,
    );
    let repaired = progressive.repair(clip.clone(), &[1]);
    assert!(is_refused(repaired), "an interlaced reference");
    assert!(!is_refused(clip.clone().remove_grain(&[13])), "for fields");
    assert!(!is_refused(clip.temporal_median(1)), "rows stay apart");
}

#[test]
fn clips_with_other_colours_are_not_compared() {
    let mut properties = FrameProperties::default();
    properties.colour.range = ColourRange::Full;
    let full = painted(SampleFormat::U8, PlaneLayout::Grey, properties, |_| 9.0);
    let plain = painted(
        SampleFormat::U8,
        PlaneLayout::Grey,
        FrameProperties::default(),
        |_| 9.0,
    );
    let repaired = full.repair(plain, &[1]).expect("the format is the same");
    let error = revontulet_testkit::render_frame(&repaired, 0).expect_err("they differ");
    assert!(error.to_string().contains("colours"), "{error}");
}

/// What is alike in the reference is smoothed, and its edges stay, whatever the clip shows there.
#[test]
fn a_reference_says_where_edges_are() {
    let picture = |paint: fn(Position) -> f32| {
        let properties = FrameProperties::default();
        painted(SampleFormat::U8, PlaneLayout::Grey, properties, paint)
    };
    let dots = |at: Position| if (at.x + at.y) % 2 == 0 { 120.0 } else { 100.0 };
    let edge = |at: Position| if at.x < 18 { 50.0 } else { 200.0 };
    let both = |at: Position| {
        let dot = if (at.x + at.y) % 2 == 0 { 20.0 } else { 0.0 };
        dot + if at.x < 18 { 100.0 } else { 130.0 }
    };
    // On its own the dots differ too much to count as alike.
    let made = |clip: Clip, reference: Clip| {
        let made = clip.bilateral(&bilateral(2.0, 1.0, Some(reference)));
        rows(&render(&made.expect("the settings are valid"), 0))
    };
    let alone = made(picture(dots), picture(dots));
    assert_eq!(alone, rows(&render(&picture(dots), 0)), "it is bilateral");
    // Away from the edges of the picture, where samples repeat.
    let inside = |rows: Vec<Vec<u8>>| -> Vec<Vec<u8>> {
        let rows = rows[4..18].iter();
        rows.map(|row| row[4..33].to_vec()).collect()
    };
    for row in inside(made(picture(both), picture(edge))) {
        for (x, sample) in row.into_iter().enumerate() {
            let mean: u8 = if x + 4 < 18 { 110 } else { 140 };
            assert!(sample.abs_diff(mean) <= 1, "column {x}: {sample}");
        }
    }
}

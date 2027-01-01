//! Grain and debanding, seen from outside.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_grain::DebandDetail;
use revontulet_grain::DebandSamples;
use revontulet_grain::DebandSettings;
use revontulet_grain::DebandSlopes;
use revontulet_grain::GrainExt;
use revontulet_grain::GrainSettings;
use revontulet_testkit::Position;

fn painted(
    sample: SampleFormat,
    layout: PlaneLayout,
    size: (usize, usize),
    paint: impl Fn(Position) -> f32 + Send + Sync + 'static,
) -> Clip {
    let shape = FrameShape::new(sample, layout, size.0, size.1);
    let info = ClipInfo::try_new(shape, 2).expect("a valid clip");
    revontulet_testkit::painted_clip(info, FrameProperties::default(), paint)
}

/// A gradient with steps, brighter in the second frame.
fn gradient(sample: SampleFormat, layout: PlaneLayout) -> Clip {
    let most = f32::from(sample.max_value().unwrap_or(1));
    painted(sample, layout, (78, 42), move |at| {
        let level = (at.x / 9 + at.y / 7 + 3 * at.plane) as f32 / 200.0;
        let value = (0.2 + 0.5 * at.frame as f32 + level) * most;
        if most > 1.0 { value.floor() } else { value }
    })
}

fn flat(layout: PlaneLayout) -> Clip {
    painted(SampleFormat::F32, layout, (200, 160), |_| 0.5)
}

/// Samples of a float clip.
fn floats(clip: &Clip, n: usize, plane: usize) -> Vec<Vec<f32>> {
    let frame: Frame = revontulet_testkit::render_frame(clip, n).expect("the frame renders");
    let rows = frame.rows::<f32>(plane).expect("the plane has floats");
    rows.map(<[f32]>::to_vec).collect()
}

/// Grain of a clip that was 0.5 everywhere, in steps of 8-bit video.
fn grain(clip: &Clip, n: usize, plane: usize) -> Vec<Vec<f32>> {
    let mut rows = floats(clip, n, plane);
    for sample in rows.iter_mut().flatten() {
        *sample = (*sample - 0.5) * 255.0;
    }
    rows
}

/// The mean of the products of samples and those that far right and down.
fn product(rows: &[Vec<f32>], right: usize, down: usize) -> f32 {
    let (mut sum, mut count) = (0.0, 0.0);
    for (row, other) in rows.iter().zip(&rows[down..]) {
        for (one, other) in row.iter().zip(&other[right..]) {
            sum += one * other;
            count += 1.0;
        }
    }
    sum / count
}

const EACH_FORMAT: [(SampleFormat, PlaneLayout); 5] = [
    (SampleFormat::U8, PlaneLayout::Yuv420),
    (SampleFormat::U10, PlaneLayout::Yuv422),
    (SampleFormat::U16, PlaneLayout::Yuv444),
    (SampleFormat::F32, PlaneLayout::Yuv420),
    (SampleFormat::U8, PlaneLayout::Rgb),
];

#[test]
fn plain_grain_is_the_same_on_the_gpu() {
    let mut settings = GrainSettings::default();
    settings.strength = 3.0;
    settings.chroma_strength = 1.5;
    settings.seed = 0xdead_beef;
    for (sample, layout) in EACH_FORMAT {
        let grainy = gradient(sample, layout).add_grain(&settings);
        // Not even a rounding step apart.
        revontulet_testkit::check_gpu(&grainy.expect("valid"), 0.0);
    }
}

fn tolerance(sample: SampleFormat) -> f32 {
    match sample {
        SampleFormat::F32 => 1e-5,
        SampleFormat::U16 => 3.0,
        _ => 1.0,
    }
}

#[test]
fn coarse_grain_that_depends_on_luma_is_the_same_on_the_gpu() {
    let mut settings = GrainSettings::default();
    settings.strength = 4.0;
    settings.chroma_strength = 2.0;
    settings.horizontal_correlation = 0.5;
    settings.vertical_correlation = 0.3;
    for (sample, layout) in EACH_FORMAT {
        settings.luma_scaling = (layout != PlaneLayout::Rgb).then_some(8.0);
        let grainy = gradient(sample, layout).add_grain(&settings);
        revontulet_testkit::check_gpu(&grainy.expect("valid"), tolerance(sample));
    }
    settings.horizontal_correlation = 0.0;
    settings.vertical_correlation = 0.0;
    settings.luma_scaling = Some(20.0);
    let grainy = gradient(SampleFormat::U8, PlaneLayout::Yuv420).add_grain(&settings);
    revontulet_testkit::check_gpu(&grainy.expect("valid"), 1.0);
}

#[test]
fn the_grain_mask_is_the_same_on_the_gpu() {
    for (sample, layout) in EACH_FORMAT {
        if layout != PlaneLayout::Rgb {
            let mask = gradient(sample, layout).grain_mask(10.0);
            revontulet_testkit::check_gpu(&mask.expect("valid"), tolerance(sample));
        }
    }
}

#[test]
fn deband_is_the_same_on_the_gpu() {
    let mut settings = DebandSettings::default();
    for samples in [
        DebandSamples::Square,
        DebandSamples::Cross,
        DebandSamples::Column,
        DebandSamples::Row,
    ] {
        for compares_mean in [true, false] {
            settings.samples = samples;
            settings.compares_mean = compares_mean;
            settings.threshold = if compares_mean { 1.3 } else { 2.0 };
            settings.seed = 0xffff_fff0;
            for (sample, layout) in [
                (SampleFormat::U8, PlaneLayout::Yuv420),
                (SampleFormat::U10, PlaneLayout::Yuv422),
                (SampleFormat::F32, PlaneLayout::Yuv444),
            ] {
                let smooth = gradient(sample, layout).deband(&settings);
                let tolerance = if sample == SampleFormat::F32 {
                    1e-6
                } else {
                    0.0
                };
                revontulet_testkit::check_gpu(&smooth.expect("valid"), tolerance);
            }
        }
    }
}

#[test]
fn grain_has_the_strength_asked_for() {
    for correlation in [0.0, 0.6] {
        let mut settings = GrainSettings::default();
        settings.strength = 2.0;
        settings.chroma_strength = 5.0;
        settings.horizontal_correlation = correlation;
        settings.vertical_correlation = correlation;
        let grainy = flat(PlaneLayout::Yuv444).add_grain(&settings);
        let grainy = grainy.expect("the settings are valid");
        for (plane, strength) in [(0, 2.0), (1, 5.0), (2, 5.0)] {
            let grain = grain(&grainy, 0, plane);
            let deviation = product(&grain, 0, 0).sqrt() / strength;
            assert!((deviation - 1.0).abs() < 0.05, "{plane}: {deviation}");
            for (right, down) in [(1, 0), (0, 1), (2, 0), (1, 1)] {
                let steps = i32::try_from(right + down).expect("a small number");
                let common = product(&grain, right, down) / (strength * strength);
                let expected = correlation.powi(steps);
                assert!(
                    (common - expected).abs() < 0.05,
                    "{plane}, {right} right, {down} down: {common}, not {expected}"
                );
            }
        }
    }
}

#[test]
fn seeds_frames_and_planes_give_other_grain() {
    let grainy = |layout, change: fn(&mut GrainSettings)| {
        let mut settings = GrainSettings::default();
        settings.chroma_strength = 1.0;
        change(&mut settings);
        flat(layout).add_grain(&settings).expect("valid")
    };
    let yuv = PlaneLayout::Yuv444;
    let usual = grainy(yuv, |_| {});
    let first = grain(&usual, 0, 0);
    assert_eq!(first, grain(&grainy(yuv, |_| {}), 0, 0));
    assert_ne!(first, grain(&usual, 1, 0));
    assert_ne!(first, grain(&usual, 0, 1));
    assert_ne!(grain(&usual, 0, 1), grain(&usual, 0, 2));
    assert_ne!(
        first,
        grain(&grainy(yuv, |settings| settings.seed = 1), 0, 0)
    );
    let still = grainy(yuv, |settings| settings.is_static = true);
    assert_eq!(grain(&still, 0, 0), grain(&still, 1, 0));
    // Grey grain in RGB.
    let rgb = grainy(PlaneLayout::Rgb, |_| {});
    assert_eq!(grain(&rgb, 0, 0), grain(&rgb, 0, 2));
}

#[test]
fn bright_frames_get_less_grain() {
    let mut settings = GrainSettings::default();
    settings.luma_scaling = Some(10.0);
    let strength = |level: f32| {
        let size = (100, 100);
        let clip = painted(SampleFormat::F32, PlaneLayout::Grey, size, move |_| level);
        let rows = floats(&clip.add_grain(&settings).expect("valid"), 0, 0);
        let squares = rows.iter().flatten().map(|sample| (sample - level).powi(2));
        (squares.sum::<f32>() / 10_000.0).sqrt() * 255.0
    };
    assert!((strength(0.0) - 1.0).abs() < 0.05);
    assert!(strength(0.8) < 0.1);
    // The original's curve is 0.496 there, to the power of 2.5.
    assert!((strength(0.5) - 0.173).abs() < 0.02, "{}", strength(0.5));
}

/// Made by the plain C++ code of neo_f3kdb, given the distances that this crate
/// picks.
#[test]
fn deband_does_what_the_original_does() {
    let clip = painted(SampleFormat::U8, PlaneLayout::Grey, (40, 24), |at| {
        (60 + at.x / 9 + at.y / 7 + at.x * at.y % 2) as f32
    });
    let mut settings = DebandSettings::default();
    settings.seed = 5;
    let smooth = clip.deband(&settings).expect("valid");
    let frame = revontulet_testkit::render_frame(&smooth, 0).expect("the frame renders");
    let rows: Vec<&[u8]> = frame.rows::<u8>(0).expect("8 bits").collect();
    let expected: [(usize, [u8; 40]); 2] = [
        (
            3,
            [
                60, 61, 61, 61, 61, 61, 60, 60, 60, 62, 61, 62, 61, 62, 62, 62, 62, 61, 62, 63, 63,
                63, 63, 63, 63, 63, 62, 64, 63, 64, 63, 64, 64, 64, 64, 63, 65, 65, 64, 65,
            ],
        ),
        (
            12,
            [
                61, 62, 61, 61, 61, 61, 61, 62, 61, 62, 62, 63, 62, 62, 62, 62, 62, 62, 63, 64, 63,
                63, 63, 64, 63, 63, 63, 65, 64, 64, 64, 65, 64, 64, 64, 64, 65, 66, 65, 65,
            ],
        ),
    ];
    for (y, row) in expected {
        assert_eq!(rows[y], row, "row {y}");
    }
}

type Change = fn(&mut DebandDetail);

fn with_detail(change: Change) -> DebandSettings {
    let mut detail = DebandDetail::default();
    change(&mut detail);
    let mut settings = DebandSettings::default();
    settings.samples = DebandSamples::Cross;
    settings.threshold = 2.0;
    settings.detail = Some(detail);
    settings
}

/// Its modes 5, 6 and 7, with the limits 2, 3 and 1.5.
#[test]
fn deband_keeps_detail_as_the_original_does() {
    let clip = painted(SampleFormat::U10, PlaneLayout::Grey, (48, 40), |at| {
        let texture = if at.x > 36 { at.x * at.y % 3 * 8 } else { 0 };
        let spots = if (at.x * at.y).is_multiple_of(7) {
            3
        } else {
            0
        };
        (240 + at.x * 4 / 5 + at.y * 4 / 9 + spots + texture) as f32
    });
    let abrupt: Change = |detail| {
        detail.most_difference = 1.5;
        detail.most_bend = 0.75;
        detail.is_gradual = false;
    };
    let gradual: Change = |detail| {
        detail.most_difference = 1.5;
        detail.most_bend = 0.75;
    };
    let sloped: Change = |detail| {
        detail.most_difference = 1.5;
        detail.most_bend = 0.75;
        detail.slopes = Some(DebandSlopes::default());
    };
    // The shortcut that the original takes for the curve makes no difference in this row.
    let expected: [(Change, [u16; 48]); 3] = [
        (
            abrupt,
            [
                259, 257, 257, 258, 260, 261, 261, 264, 263, 264, 264, 264, 265, 267, 270, 268,
                269, 269, 271, 272, 273, 274, 274, 274, 276, 276, 278, 278, 281, 280, 280, 280,
                282, 283, 283, 287, 284, 293, 302, 287, 298, 304, 292, 299, 307, 292, 301, 309,
            ],
        ),
        (
            gradual,
            [
                259, 257, 257, 258, 260, 261, 261, 264, 263, 264, 264, 264, 265, 267, 270, 268,
                269, 269, 271, 272, 273, 274, 274, 274, 276, 276, 278, 278, 281, 280, 280, 280,
                282, 283, 283, 287, 284, 293, 302, 287, 297, 304, 292, 299, 307, 292, 301, 309,
            ],
        ),
        (
            sloped,
            [
                259, 257, 257, 258, 260, 261, 261, 264, 263, 264, 264, 264, 265, 267, 269, 268,
                269, 269, 271, 272, 273, 274, 274, 274, 276, 276, 278, 278, 280, 280, 280, 280,
                282, 283, 283, 287, 284, 293, 302, 287, 298, 304, 292, 299, 307, 292, 301, 309,
            ],
        ),
    ];
    for (number, (change, row)) in expected.into_iter().enumerate() {
        let mut settings = with_detail(change);
        settings.seed = 5;
        let smooth = clip.clone().deband(&settings).expect("valid");
        let frame = revontulet_testkit::render_frame(&smooth, 0).expect("the frame renders");
        let found = frame.rows::<u16>(0).expect("10 bits").nth(37);
        assert_eq!(found.expect("the row exists"), row, "{number}");
    }
}

#[test]
fn deband_with_detail_is_the_same_on_the_gpu() {
    let changes: [Change; 4] = [
        |detail| detail.is_gradual = false,
        |detail| detail.most_bend = 0.7,
        |detail| detail.slopes = Some(DebandSlopes::default()),
        |detail| {
            let mut slopes = DebandSlopes::default();
            slopes.boost = 0.0;
            slopes.most_angle = 90.0;
            detail.slopes = Some(slopes);
        },
    ];
    for samples in [
        DebandSamples::Square,
        DebandSamples::Cross,
        DebandSamples::Column,
        DebandSamples::Row,
    ] {
        for change in changes {
            let mut settings = with_detail(change);
            settings.samples = samples;
            let detail = settings.detail.as_ref();
            let is_gradual = detail.is_some_and(|detail| detail.is_gradual);
            // The curve of the fade is not equal to the last bit.
            let steps = if is_gradual { 1.0 } else { 0.0 };
            settings.threshold = 2.3;
            settings.chroma_threshold = 2.3;
            for (sample, layout, tolerance) in [
                (SampleFormat::U8, PlaneLayout::Yuv420, steps),
                (SampleFormat::U10, PlaneLayout::Yuv422, steps),
                (SampleFormat::F32, PlaneLayout::Yuv444, 1e-5),
            ] {
                let smooth = gradient(sample, layout).deband(&settings);
                revontulet_testkit::check_gpu(&smooth.expect("valid"), tolerance);
            }
        }
    }
}

/// The share of samples that change in the middle of a picture, so far from its edges that they
/// do not matter.
fn changed(settings: &DebandSettings, paint: fn(usize, usize) -> f32) -> f32 {
    let clip = painted(
        SampleFormat::F32,
        PlaneLayout::Grey,
        (120, 100),
        move |at| paint(at.x, at.y) / 255.0,
    );
    let before = floats(&clip, 0, 0);
    let after = floats(&clip.deband(settings).expect("valid"), 0, 0);
    let (mut count, mut all) = (0.0, 0.0);
    for (before, after) in before[40..60].iter().zip(&after[40..60]) {
        for (before, after) in before[40..80].iter().zip(&after[40..80]) {
            count += f32::from(u8::from((before - after).abs() > 0.01 / 255.0));
            all += 1.0;
        }
    }
    count / all
}

#[test]
fn each_limit_keeps_something_else() {
    // Steps of 1 on a slope. The sample to one side can differ by 2, and to the other by 0.
    let steps = |x: usize, _: usize| 50.0 + (x / 8) as f32;
    let open: Change = |detail| {
        detail.most_difference = 100.0;
        detail.most_bend = 100.0;
    };
    assert!(changed(&with_detail(open), steps) > 0.3, "steps go");
    let difference: Change = |detail| {
        detail.most_difference = 0.4;
        detail.most_bend = 100.0;
    };
    let kept = changed(&with_detail(difference), steps);
    assert!(kept == 0.0, "all steps are above 0.8: {kept}");
    let bend: Change = |detail| {
        detail.most_difference = 100.0;
        detail.most_bend = 0.4;
    };
    let kept = changed(&with_detail(bend), steps);
    assert!(kept == 0.0, "all bends are above 0.8: {kept}");
}

/// What becomes of a column that is darker by `depth`, in all rows where the samples to the left and
/// right are not from the column itself.
fn filled(settings: &DebandSettings, depth: f32) -> f32 {
    let clip = painted(
        SampleFormat::F32,
        PlaneLayout::Grey,
        (120, 100),
        move |at| (if at.x == 60 { 50.0 - depth } else { 50.0 }) / 255.0,
    );
    let rows = floats(&clip.deband(settings).expect("valid"), 0, 0);
    let changes = rows.iter().map(|row| row[60] * 255.0 - 50.0 + depth);
    changes.fold(0.0, f32::max)
}

#[test]
fn smoothing_fades_out_on_a_curve() {
    let check = |change: Change, depth: f32, expected: f32| {
        let mut settings = with_detail(change);
        settings.samples = DebandSamples::Row;
        let found = filled(&settings, depth);
        assert!(
            (found - expected).abs() < 1e-3,
            "{depth} deep: {found}, not {expected}"
        );
    };
    // The limits are 2. The bend is twice the depth: 1.8 is 0.3 of the way back over the last third.
    check(|_| (), 0.9, 0.9 * 0.3_f32.powf(0.1));
    check(|_| (), 0.6, 0.6);
    check(|_| (), 1.1, 0.0);
    check(|detail| detail.is_gradual = false, 0.9, 0.9);
    check(|detail| detail.is_gradual = false, 1.1, 0.0);
    // Only the limit for the mean is left.
    let mean_only: Change = |detail| {
        detail.most_difference = 100.0;
        detail.most_bend = 100.0;
    };
    check(mean_only, 1.9, 1.9 * 0.15_f32.powf(0.1));
    check(mean_only, 2.1, 0.0);
    // The place and those around are flat, so the limit is 3.
    let boosted: Change = |detail| {
        detail.most_difference = 100.0;
        detail.most_bend = 100.0;
        detail.is_gradual = false;
        detail.slopes = Some(DebandSlopes::default());
    };
    check(boosted, 2.9, 2.9);
    check(boosted, 3.1, 0.0);
}

/// Slopes are flat below 1/256 of a step, counted as the sum of eight differences.
#[test]
fn very_weak_slopes_are_flat() {
    let mut settings = with_detail(|detail| {
        let mut slopes = DebandSlopes::default();
        slopes.boost = 0.0;
        slopes.most_angle = 0.0;
        detail.slopes = Some(slopes);
    });
    settings.samples = DebandSamples::Row;
    let changed = |height: f32| {
        let clip = painted(
            SampleFormat::F32,
            PlaneLayout::Grey,
            (160, 100),
            move |at| {
                let hill = (at.x as f32 * 0.05).sin() * (at.y as f32 * 0.07).cos();
                (hill * height + if at.x == 80 { 0.5 } else { 0.0 }) / 255.0
            },
        );
        let smooth = clip.deband(&settings).expect("valid");
        revontulet_testkit::check_gpu(&smooth, 1e-5);
        let rows = floats(&smooth, 0, 0);
        let rows = rows.iter().filter(|row| row[80] * 255.0 < 0.25);
        rows.count()
    };
    assert_eq!(changed(0.0002), 0, "flat everywhere");
    assert!(changed(0.05) > 20, "it rises in all directions");
}

/// Chroma of 4:2:0 looks half as many of its samples away.
#[test]
fn detail_looks_as_far_in_chroma() {
    let clip = painted(SampleFormat::F32, PlaneLayout::Yuv420, (120, 120), |at| {
        let is_dark = at.plane > 0 && (at.x == 30 || at.y == 30);
        if is_dark { -1.0 / 255.0 } else { 0.0 }
    });
    for samples in [DebandSamples::Square, DebandSamples::Cross] {
        let mut settings = with_detail(|_| ());
        settings.samples = samples;
        settings.chroma_threshold = 4.0;
        let smooth = clip.clone().deband(&settings).expect("valid");
        let rows = floats(&smooth, 0, 1);
        let mut reach = [0, 0];
        for (y, row) in rows.iter().enumerate() {
            for (x, sample) in row.iter().enumerate() {
                let is_near = [x.abs_diff(30), y.abs_diff(30)];
                if is_near[0].min(is_near[1]) > 7 {
                    assert!(*sample == 0.0, "{x}, {y} is out of reach: {sample}");
                } else if *sample < 0.0 && x < 15 {
                    reach[0] = reach[0].max(is_near[1]);
                } else if *sample < 0.0 && y < 15 {
                    reach[1] = reach[1].max(is_near[0]);
                }
            }
        }
        assert!(reach[0].min(reach[1]) >= 5, "{samples:?}: {reach:?}");
    }
}

/// Next to a slope, a flat place is no even slope.
#[test]
fn flat_places_count_only_among_themselves() {
    let mut settings = with_detail(|detail| {
        detail.most_bend = 100.0;
        let mut slopes = DebandSlopes::default();
        slopes.boost = 0.0;
        detail.slopes = Some(slopes);
    });
    settings.samples = DebandSamples::Row;
    // How many samples change in a dark column. Its own slope is measured 20 columns away, where
    // all is flat.
    let changed = |dark: usize| {
        let clip = painted(
            SampleFormat::F32,
            PlaneLayout::Grey,
            (120, 100),
            move |at| {
                let slope = at.x.saturating_sub(60) as f32;
                (50.0 + slope - f32::from(u8::from(at.x == dark))) / 255.0
            },
        );
        let rows = floats(&clip.deband(&settings).expect("valid"), 0, 0);
        let rows = rows
            .iter()
            .filter(|row| (row[dark] * 255.0 - 49.0).abs() > 0.01);
        rows.count()
    };
    assert!(changed(35) > 20, "the slope is in reach: {}", changed(35));
    assert_eq!(changed(24), 0, "all in reach is flat");
}

#[test]
fn only_even_slopes_are_boosted() {
    let sloped: Change = |detail| {
        detail.most_difference = 100.0;
        detail.most_bend = 100.0;
        let mut slopes = DebandSlopes::default();
        // Nothing is smoothed where it counts.
        slopes.boost = 0.0;
        detail.slopes = Some(slopes);
    };
    let diagonal = |x: usize, y: usize| 50.0 + ((x + y) / 8) as f32;
    let settings = with_detail(sloped);
    let boosted = changed(&settings, diagonal);
    assert!(boosted == 0.0, "one direction all over: {boosted}");
    let flat = |x: usize, y: usize| 50.0 + ((x * 7 + y * 13) % 20 / 19) as f32;
    // It repeats every 20 columns and rows, so what is 20 or 40 samples apart is equal.
    let boosted = changed(&settings, flat);
    assert!(boosted == 0.0, "flat all over: {boosted}");
    let rings = |x: usize, y: usize| {
        let (x, y) = (x as f32 - 60.0, y as f32 - 50.0);
        (50.0 + (x * x + y * y).sqrt() / 6.0).floor()
    };
    let turning = changed(&settings, rings);
    assert!(turning > 0.03, "the direction changes: {turning}");
    let mut settings = settings;
    let slopes = settings
        .detail
        .as_mut()
        .and_then(|detail| detail.slopes.as_mut());
    slopes.expect("it has them").most_angle = 90.0;
    let any = changed(&settings, rings);
    // Only the middle of the rings is flat, so not all are alike.
    assert!(
        any < 0.1 * turning,
        "every direction will do: {any}, {turning}"
    );
}

#[test]
fn banding_goes_and_edges_stay() {
    // Steps of 1 every 20 columns, and an edge.
    let clip = painted(SampleFormat::U8, PlaneLayout::Grey, (120, 60), |at| {
        (at.x / 20 + if at.y < 30 { 50 } else { 150 }) as f32
    });
    let smooth = clip.deband(&DebandSettings::default()).expect("valid");
    let frame = revontulet_testkit::render_frame(&smooth, 0).expect("the frame renders");
    let rows: Vec<&[u8]> = frame.rows::<u8>(0).expect("8 bits").collect();
    // Next to a step both levels are mixed now.
    let count = (0..30).filter(|&y| rows[y][38] == 52).count();
    assert!((3..27).contains(&count), "{count}");
    for (y, row) in rows.iter().enumerate() {
        let levels = if y < 30 { 50..=55 } else { 150..=155 };
        assert!(row.iter().all(|sample| levels.contains(sample)), "row {y}");
    }
}

/// The last sample of chroma covers fewer of luma there.
#[test]
fn chroma_of_odd_sizes_belongs_to_the_right_luma() {
    let mut settings = GrainSettings::default();
    settings.strength = 0.0;
    settings.chroma_strength = 4.0;
    settings.luma_scaling = Some(30.0);
    for layout in [PlaneLayout::Yuv420, PlaneLayout::Yuv422] {
        // Dark on the left, and white on the right, where no grain goes.
        let clip = painted(SampleFormat::F32, layout, (101, 51), |at| {
            if at.plane > 0 {
                0.5
            } else if at.x < 60 {
                0.0
            } else {
                1.0
            }
        });
        let grainy = clip.add_grain(&settings).expect("valid");
        revontulet_testkit::check_gpu(&grainy, 1e-5);
        for row in grain(&grainy, 0, 1) {
            assert!(row[..30].iter().any(|grain| grain.abs() > 1.0));
            assert!(row[30..].iter().all(|grain| *grain == 0.0));
        }
        // Without clear steps in reach, chroma at the right end stays.
        let clip = painted(SampleFormat::F32, layout, (101, 51), |at| {
            if at.plane > 0 && at.x == 50 { 0.6 } else { 0.5 }
        });
        let mut settings = DebandSettings::default();
        settings.chroma_threshold = 100.0;
        settings.samples = DebandSamples::Row;
        let smooth = clip.deband(&settings).expect("valid");
        revontulet_testkit::check_gpu(&smooth, 1e-6);
        for row in floats(&smooth, 0, 1) {
            assert!((row[50] - 0.6).abs() < 1e-6, "it has no room: {}", row[50]);
        }
    }
}

#[test]
fn the_default_seed_is_nothing_special() {
    let grainy = flat(PlaneLayout::Grey).add_grain(&GrainSettings::default());
    let first = grain(&grainy.expect("valid"), 0, 0)[0][0];
    assert!(first.abs() < 3.0, "{first}");
}

#[test]
fn nothing_to_do_changes_nothing() {
    let mut no_grain = GrainSettings::default();
    no_grain.strength = 0.0;
    let mut no_deband = DebandSettings::default();
    no_deband.threshold = 0.0;
    no_deband.chroma_threshold = 0.0;
    let clip = gradient(SampleFormat::U8, PlaneLayout::Yuv420);
    let same = clip.clone().add_grain(&no_grain).expect("valid");
    let same = same.deband(&no_deband).expect("valid");
    for plane in 0..3 {
        let rows = |clip: &Clip| {
            let frame = revontulet_testkit::render_frame(clip, 0).expect("the frame renders");
            let rows = frame.rows::<u8>(plane).expect("8 bits");
            rows.map(<[u8]>::to_vec).collect::<Vec<_>>()
        };
        assert_eq!(rows(&same), rows(&clip), "plane {plane}");
    }
}

#[test]
fn tiny_pictures_work() {
    let mut settings = GrainSettings::default();
    settings.luma_scaling = Some(5.0);
    settings.horizontal_correlation = 0.9;
    settings.vertical_correlation = 0.9;
    for size in [(1, 1), (9, 1), (1, 65)] {
        let clip = painted(SampleFormat::U8, PlaneLayout::Grey, size, |at| {
            (40 + at.x + at.y) as f32
        });
        let clip = clip.add_grain(&settings).expect("valid");
        let clip = clip.deband(&DebandSettings::default()).expect("valid");
        revontulet_testkit::check_gpu(&clip.grain_mask(3.0).expect("valid"), 1.0);
    }
}

#[test]
fn settings_out_of_range_are_refused() {
    let clip = gradient(SampleFormat::U8, PlaneLayout::Yuv420);
    let changes: [fn(&mut GrainSettings); 5] = [
        |settings| settings.strength = -1.0,
        |settings| settings.chroma_strength = f32::NAN,
        |settings| settings.horizontal_correlation = 0.95,
        |settings| settings.vertical_correlation = -0.1,
        |settings| settings.luma_scaling = Some(-1.0),
    ];
    for (number, change) in changes.iter().enumerate() {
        let mut settings = GrainSettings::default();
        change(&mut settings);
        assert!(clip.clone().add_grain(&settings).is_err(), "{number}");
    }
    let changes: [fn(&mut DebandSettings); 5] = [
        |settings| settings.radius = 0,
        |settings| settings.radius = 256,
        |settings| settings.radius = usize::MAX,
        |settings| settings.threshold = 129.0,
        |settings| settings.chroma_threshold = f32::INFINITY,
    ];
    for (number, change) in changes.iter().enumerate() {
        let mut settings = DebandSettings::default();
        change(&mut settings);
        assert!(clip.clone().deband(&settings).is_err(), "{number}");
    }
    let changes: [(&str, Change); 5] = [
        ("most_difference", |detail| detail.most_difference = 0.0),
        ("most_bend", |detail| detail.most_bend = f32::NAN),
        ("most_bend", |detail| detail.most_bend = 101.0),
        ("boost", |detail| {
            let mut slopes = DebandSlopes::default();
            slopes.boost = -1.0;
            detail.slopes = Some(slopes);
        }),
        ("most_angle", |detail| {
            let mut slopes = DebandSlopes::default();
            slopes.most_angle = 91.0;
            detail.slopes = Some(slopes);
        }),
    ];
    for (name, change) in changes {
        let error = clip.clone().deband(&with_detail(change));
        let error = error.expect_err(name).to_string();
        assert!(error.contains(name), "{error}");
    }
    let rgb = gradient(SampleFormat::U8, PlaneLayout::Rgb);
    assert!(rgb.grain_mask(10.0).is_err());
}

#[test]
fn only_deband_refuses_interlaced_frames() {
    let info = gradient(SampleFormat::U8, PlaneLayout::Yuv420)
        .info()
        .clone();
    let mut properties = FrameProperties::default();
    properties.field_order = FieldOrder::TopFirst;
    let clip = revontulet_testkit::painted_clip(info, properties, |_| 100.0);
    let smooth = clip.clone().deband(&DebandSettings::default());
    let error = revontulet_testkit::render_frame(&smooth.expect("valid"), 0);
    let error = error.expect_err("the frame must fail").to_string();
    assert!(error.contains("interlaced"), "{error}");
    let grainy = clip.add_grain(&GrainSettings::default()).expect("valid");
    revontulet_testkit::render_frame(&grainy, 0).expect("grain does not mind");
}

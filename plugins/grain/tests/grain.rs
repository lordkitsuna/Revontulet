//! Grain and debanding, seen from outside.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_grain::DebandSamples;
use revontulet_grain::DebandSettings;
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
    settings.luma_strength = 3.0;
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
    settings.luma_strength = 4.0;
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
            settings.luma_threshold = if compares_mean { 1.3 } else { 2.0 };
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
        settings.luma_strength = 2.0;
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
    settings.luma_strength = 0.0;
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
    no_grain.luma_strength = 0.0;
    let mut no_deband = DebandSettings::default();
    no_deband.luma_threshold = 0.0;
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
        |settings| settings.luma_strength = -1.0,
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
    let changes: [fn(&mut DebandSettings); 3] = [
        |settings| settings.range = 0,
        |settings| settings.luma_threshold = 129.0,
        |settings| settings.chroma_threshold = f32::INFINITY,
    ];
    for (number, change) in changes.iter().enumerate() {
        let mut settings = DebandSettings::default();
        change(&mut settings);
        assert!(clip.clone().deband(&settings).is_err(), "{number}");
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

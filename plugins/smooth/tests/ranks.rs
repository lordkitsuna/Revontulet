//! `interquartile_mean` and `smart_median` against what InterQuartileMean and SmartMedian of zsmooth
//! make.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_smooth::SmartMedianSettings;
use revontulet_smooth::SmoothExt;

const WIDTH: usize = 48;
const HEIGHT: usize = 32;

/// Squares with noise and a few white samples, in 8 bits.
const SOURCE: &[u8] = include_bytes!("data/rank_src.u8");

fn clip(sample: SampleFormat) -> Clip {
    let shape = FrameShape::new(sample, PlaneLayout::Grey, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    revontulet_testkit::painted_clip(info, FrameProperties::default(), move |at| {
        let number = f32::from(SOURCE[at.y * WIDTH + at.x]);
        match sample {
            SampleFormat::U8 => number,
            SampleFormat::F32 => number / 255.0,
            // With samples between the steps of 8-bit video.
            _ => number * 4.0 + number % 4.0,
        }
    })
}

/// The samples in numbers of the format.
fn samples(clip: &Clip) -> Vec<f32> {
    let frame = revontulet_testkit::render_frame(clip, 0).expect("it renders");
    match clip.info().sample {
        SampleFormat::U8 => {
            let rows = frame.rows::<u8>(0).expect("8 bits");
            rows.flatten().map(|&at| f32::from(at)).collect()
        }
        SampleFormat::F32 => {
            let rows = frame.rows::<f32>(0).expect("floats");
            rows.flatten().copied().collect()
        }
        _ => {
            let rows = frame.rows::<u16>(0).expect("10 bits");
            rows.flatten().map(|&at| f32::from(at)).collect()
        }
    }
}

fn stored(bytes: &[u8], sample: SampleFormat) -> Vec<f32> {
    match sample {
        SampleFormat::U8 => bytes.iter().map(|&at| f32::from(at)).collect(),
        SampleFormat::F32 => {
            let numbers = bytes.as_chunks::<4>().0.iter();
            numbers.map(|&at| f32::from_le_bytes(at)).collect()
        }
        _ => {
            let numbers = bytes.as_chunks::<2>().0.iter();
            numbers
                .map(|&at| f32::from(u16::from_le_bytes(at)))
                .collect()
        }
    }
}

/// Compares what is not at the edges, where the original mirrors the picture. `most` is the
/// largest difference.
fn check(made: &Clip, bytes: &[u8], radius: usize, most: f32) {
    let (found, expected) = (samples(made), stored(bytes, made.info().sample));
    assert_eq!(found.len(), expected.len(), "the size");
    for y in radius..HEIGHT - radius {
        for x in radius..WIDTH - radius {
            let (found, expected) = (found[y * WIDTH + x], expected[y * WIDTH + x]);
            let is_close = (found - expected).abs() <= most;
            assert!(
                is_close,
                "{found}, not {expected}, at {x}, {y}, radius {radius}"
            );
        }
    }
    revontulet_testkit::check_gpu(made, most);
}

struct Case {
    radius: usize,
    threshold: f32,
    /// In 8 bits, 10 bits and floats.
    means: [&'static [u8]; 3],
    medians: [&'static [u8]; 3],
}

const CASES: [Case; 3] = [
    Case {
        radius: 1,
        threshold: 50.0,
        means: [
            include_bytes!("data/rank_mean1.u8"),
            include_bytes!("data/rank_mean1.u10"),
            include_bytes!("data/rank_mean1.f32"),
        ],
        medians: [
            include_bytes!("data/rank_smart1.u8"),
            include_bytes!("data/rank_smart1.u10"),
            include_bytes!("data/rank_smart1.f32"),
        ],
    },
    Case {
        radius: 2,
        threshold: 128.0,
        means: [
            include_bytes!("data/rank_mean2.u8"),
            include_bytes!("data/rank_mean2.u10"),
            include_bytes!("data/rank_mean2.f32"),
        ],
        medians: [
            include_bytes!("data/rank_smart2.u8"),
            include_bytes!("data/rank_smart2.u10"),
            include_bytes!("data/rank_smart2.f32"),
        ],
    },
    Case {
        radius: 3,
        threshold: 128.0,
        means: [
            include_bytes!("data/rank_mean3.u8"),
            include_bytes!("data/rank_mean3.u10"),
            include_bytes!("data/rank_mean3.f32"),
        ],
        medians: [
            include_bytes!("data/rank_smart3.u8"),
            include_bytes!("data/rank_smart3.u10"),
            include_bytes!("data/rank_smart3.f32"),
        ],
    },
];

const FORMATS: [SampleFormat; 3] = [SampleFormat::U8, SampleFormat::U10, SampleFormat::F32];

fn smart(radius: usize, threshold: f32) -> SmartMedianSettings {
    let mut settings = SmartMedianSettings::default();
    (settings.radius, settings.threshold) = (radius, threshold);
    settings
}

#[test]
fn interquartile_mean_equals_the_original() {
    for case in &CASES {
        for (sample, expected) in FORMATS.into_iter().zip(case.means) {
            let made = clip(sample).interquartile_mean(case.radius);
            // In whole numbers, the original rounds a part of the sum before the whole.
            let most = if sample == SampleFormat::F32 {
                1e-6
            } else {
                1.0
            };
            let made = made.expect("a valid radius");
            check(&made, expected, case.radius, most);
            if sample == SampleFormat::F32 {
                continue;
            }
            // So here it is held to what floats give, rounded once.
            let most = f32::from(sample.max_value().expect("whole numbers"));
            let source = clip(sample);
            let numbers = samples(&source);
            let info = ClipInfo::try_new(
                FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, WIDTH, HEIGHT),
                1,
            );
            let exact = revontulet_testkit::painted_clip(
                info.expect("a valid clip"),
                FrameProperties::default(),
                move |at| numbers[at.y * WIDTH + at.x] / most,
            );
            let exact = exact
                .interquartile_mean(case.radius)
                .expect("a valid radius");
            let found = samples(&made);
            let mut pairs = found.iter().zip(samples(&exact));
            let is_same = pairs.all(|(found, exact)| (found - exact * most).abs() < 0.501);
            assert!(is_same, "{sample:?}, radius {}", case.radius);
            revontulet_testkit::check_gpu(&made, 0.0);
        }
    }
}

#[test]
fn smart_median_equals_the_original() {
    for case in &CASES {
        for (sample, expected) in FORMATS.into_iter().zip(case.medians) {
            let made = clip(sample).smart_median(&smart(case.radius, case.threshold));
            check(&made.expect("valid settings"), expected, case.radius, 0.0);
        }
    }
}

/// Nine samples: 0 to 8 times 10, but for the largest. The middle half is 20 to 60, with three
/// quarters of both ends.
#[test]
fn extremes_do_not_count() {
    for largest in [80.0, 250.0] {
        let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 3, 3);
        let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
        let source =
            revontulet_testkit::painted_clip(info, FrameProperties::default(), move |at| {
                let number = [30.0, 0.0, 70.0, 10.0, 60.0, 20.0, largest, 40.0, 50.0];
                number[at.y * 3 + at.x] / 255.0
            });
        let mean = source
            .clone()
            .interquartile_mean(1)
            .expect("a valid radius");
        let found = samples(&mean)[4] * 255.0;
        let expected = (30.0 + 40.0 + 50.0 + 0.75 * (20.0 + 60.0)) / 4.5;
        assert!((found - expected).abs() < 1e-4, "{found}, not {expected}");
        // Without the 60 in the middle place, 30 and 40 are in the middle of the others. The mean is
        // near them only without the 250.
        let median = source
            .smart_median(&smart(1, 255.0))
            .expect("valid settings");
        let expected = if largest > 100.0 { 60.0 } else { 40.0 };
        let found = samples(&median)[4] * 255.0;
        assert!((found - expected).abs() < 1e-4, "{found}, not {expected}");
    }
}

#[test]
fn what_cannot_be_done_is_refused() {
    let clip = || clip(SampleFormat::U8);
    for (part, made) in [
        ("invalid radius", clip().interquartile_mean(0)),
        ("invalid radius", clip().interquartile_mean(4)),
        ("invalid radius", clip().smart_median(&smart(4, 50.0))),
        ("invalid threshold", clip().smart_median(&smart(1, -1.0))),
        ("invalid threshold", clip().smart_median(&smart(1, 256.0))),
        (
            "invalid threshold",
            clip().smart_median(&smart(1, f32::NAN)),
        ),
    ] {
        let error = made.expect_err("out of range").to_string();
        assert!(error.contains(part), "{error}");
    }
    let interlaced = |made: revontulet_api::Result<Clip>| {
        let error = revontulet_testkit::render_frame(&made.expect("valid settings"), 0);
        let error = error.expect_err("two moments").to_string();
        assert!(error.contains("interlaced"), "{error}");
    };
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 16, 16);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let mut properties = FrameProperties::default();
    properties.field_order = FieldOrder::TopFirst;
    let source = revontulet_testkit::painted_clip(info, properties, |_| 9.0);
    interlaced(source.clone().interquartile_mean(1));
    interlaced(source.smart_median(&smart(1, 50.0)));
}

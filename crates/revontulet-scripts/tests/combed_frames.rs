//! `combed_frames` against what the C++ code of `IsCombed` in TDeintMod counts on the same pictures.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_fields::CombMetric;
use revontulet_scripts::CombedFramesSettings;
use revontulet_scripts::ScriptsExt;

type Change = fn(&mut CombedFramesSettings);

/// No multiple of any block.
const WIDTH: usize = 150;
const HEIGHT: usize = 100;
const FRAMES: usize = 8;

/// A disc in soft noise that moves farther between the fields in each frame, from not at all, and
/// three pictures with combs in the last corner, the first one and the last rows alone. In 8 bits.
const SOURCE: &[u8] = include_bytes!("data/combed_src.u8");

fn clip(sample: SampleFormat, layout: PlaneLayout) -> Clip {
    let info = ClipInfo::try_new(FrameShape::new(sample, layout, WIDTH, HEIGHT), FRAMES);
    let mut properties = FrameProperties::default();
    properties.field_order = FieldOrder::TopFirst;
    let step = sample
        .max_value()
        .map_or(1.0 / 255.0, |most| (f32::from(most) + 1.0) / 256.0);
    revontulet_testkit::painted_clip(info.expect("a valid clip"), properties, move |at| {
        let sample = match at.plane {
            0 => f32::from(SOURCE[(at.frame * HEIGHT + at.y) * WIDTH + at.x]),
            // Combs in the colours do not count.
            _ => (at.y % 2 * 100) as f32,
        };
        sample * step
    })
}

/// Whether each frame is white. All its samples have to be the same.
fn marked(clip: &Clip) -> Vec<bool> {
    let white = clip.info().sample.max_value().map_or(1.0, f32::from);
    let mark = |n| {
        let frame = revontulet_testkit::render_frame(clip, n).expect("it renders");
        assert_eq!(frame.properties().field_order, FieldOrder::TopFirst, "kept");
        let mut samples = Vec::new();
        for plane in 0..clip.info().plane_count() {
            match clip.info().sample {
                SampleFormat::U8 => {
                    let rows = frame.rows::<u8>(plane).expect("8 bits");
                    samples.extend(rows.flatten().map(|at| f32::from(*at)));
                }
                SampleFormat::F32 => {
                    // White of U and V in floats is 127/255, and black -128/255.
                    let black = if plane == 0 { 0.0 } else { 128.0 / 255.0 };
                    let rows = frame.rows::<f32>(plane).expect("floats");
                    samples.extend(rows.flatten().map(|at| at + black));
                }
                _ => {
                    let rows = frame.rows::<u16>(plane).expect("16 bits");
                    samples.extend(rows.flatten().map(|at| f32::from(*at)));
                }
            }
        }
        let is_marked = samples[0] > white / 2.0;
        let expected = if is_marked { white } else { 0.0 };
        assert!(
            samples.iter().all(|at| (at - expected).abs() < 1e-6),
            "frame {n} is uneven"
        );
        is_marked
    };
    (0..FRAMES).map(mark).collect()
}

struct Counted {
    change: Change,
    /// The most combed samples in a block of each frame.
    most: [usize; FRAMES],
}

/// The numbers come from the original's `checkCombed`.
const COUNTED: [Counted; 5] = [
    Counted {
        change: |_| (),
        most: [0, 103, 158, 188, 220, 49, 42, 48],
    },
    Counted {
        change: |settings| {
            settings.block_width = 8;
            settings.block_height = 32;
        },
        most: [0, 118, 194, 223, 238, 42, 42, 24],
    },
    Counted {
        change: |settings| settings.metric = CombMetric::Product,
        most: [0, 122, 165, 200, 225, 49, 42, 48],
    },
    Counted {
        change: |settings| settings.threshold = 12.0,
        most: [0, 26, 118, 153, 193, 49, 42, 48],
    },
    Counted {
        change: |settings| {
            settings.block_width = 4;
            settings.block_height = 4;
        },
        most: [0, 16, 16, 16, 16, 16, 16, 12],
    },
];

#[test]
fn it_decides_as_the_original() {
    let source = clip(SampleFormat::U8, PlaneLayout::Yuv420);
    for (number, counted) in COUNTED.iter().enumerate() {
        let mut settings = CombedFramesSettings::default();
        (counted.change)(&mut settings);
        let samples = settings.block_width * settings.block_height;
        let mut limits: Vec<usize> = counted.most.to_vec();
        limits.extend(counted.most.iter().filter_map(|most| most.checked_sub(1)));
        limits.sort_unstable();
        limits.dedup();
        for allowed in limits.into_iter().filter(|&allowed| allowed < samples) {
            settings.most_combed = allowed;
            let made = source.clone().combed_frames(&settings);
            let found = marked(&made.expect("valid settings"));
            let expected = counted.most.map(|most| most > allowed);
            assert_eq!(found, expected, "settings {number}, {allowed} allowed");
        }
    }
}

#[test]
fn every_format_gives_the_same() {
    let mut settings = CombedFramesSettings::default();
    for allowed in [102, 103] {
        settings.most_combed = allowed;
        for (sample, layout) in [
            (SampleFormat::U8, PlaneLayout::Yuv420),
            (SampleFormat::U10, PlaneLayout::Yuv422),
            (SampleFormat::U16, PlaneLayout::Grey),
            (SampleFormat::F32, PlaneLayout::Yuv444),
        ] {
            let made = clip(sample, layout).combed_frames(&settings);
            let made = made.expect("valid settings");
            let expected = [false, allowed == 102, true, true, true, false, false, false];
            assert_eq!(marked(&made), expected, "{sample:?}, {allowed} allowed");
            revontulet_testkit::check_gpu(&made, 0.0);
        }
    }
}

/// Frames in which all rows are of one brightness, in steps of 8-bit video.
fn striped(sample: SampleFormat, size: [usize; 2], rows: Vec<Vec<u8>>) -> Clip {
    let shape = FrameShape::new(sample, PlaneLayout::Grey, size[0], size[1]);
    let info = ClipInfo::try_new(shape, rows.len()).expect("a valid clip");
    let step = sample
        .max_value()
        .map_or(1.0 / 255.0, |most| (f32::from(most) + 1.0) / 256.0);
    revontulet_testkit::painted_clip(info, FrameProperties::default(), move |at| {
        let rows = &rows[at.frame];
        f32::from(rows[at.y % rows.len()]) * step
    })
}

fn white_frames(clip: &Clip) -> usize {
    let frames = 0..clip.info().frame_count;
    let first = |n| {
        let frame = revontulet_testkit::render_frame(clip, n).expect("it renders");
        match clip.info().sample {
            SampleFormat::U8 => frame
                .rows::<u8>(0)
                .expect("8 bits")
                .flatten()
                .any(|at| *at > 0),
            SampleFormat::F32 => {
                let mut samples = frame.rows::<f32>(0).expect("floats").flatten();
                samples.any(|at| *at > 0.0)
            }
            _ => frame
                .rows::<u16>(0)
                .expect("16 bits")
                .flatten()
                .any(|at| *at > 0),
        }
    };
    frames.filter(|&n| first(n)).count()
}

#[test]
fn samples_exactly_at_the_threshold_are_not_combed() {
    const BRIGHTNESSES: usize = 204;
    let rows: Vec<Vec<u8>> = (16..220).map(|dark| vec![dark, dark + 6]).collect();
    for sample in [
        SampleFormat::U8,
        SampleFormat::U10,
        SampleFormat::U16,
        SampleFormat::F32,
    ] {
        for metric in [CombMetric::Shape, CombMetric::Product] {
            let source = striped(sample, [32, 32], rows.clone());
            let mut settings = CombedFramesSettings::default();
            settings.metric = metric;
            let made = source.clone().combed_frames(&settings).expect("valid");
            assert_eq!(white_frames(&made), 0, "{sample:?}, {metric:?}");
            revontulet_testkit::check_gpu(&made, 0.0);

            settings.threshold = 5.99;
            let made = source.combed_frames(&settings).expect("valid");
            assert_eq!(white_frames(&made), BRIGHTNESSES, "{sample:?}, {metric:?}");
        }
    }
}

/// The third row of each six stands out from its neighbours, but not in the shape of a comb.
#[test]
fn the_shape_counts() {
    let rows = vec![vec![120, 107, 100, 107, 100, 107]];
    let source = striped(SampleFormat::U8, [32, 48], rows);
    let mut settings = CombedFramesSettings::default();
    // The original's `checkCombed` counts 16 in the fullest block.
    for (allowed, expected) in [(15, 1), (16, 0)] {
        settings.most_combed = allowed;
        let made = source.clone().combed_frames(&settings).expect("valid");
        assert_eq!(white_frames(&made), expected, "{allowed} allowed");
    }
}

#[test]
fn large_blocks_are_counted_exactly() {
    let source = striped(SampleFormat::U8, [1024, 1100], vec![vec![100, 150]]);
    let mut settings = CombedFramesSettings::default();
    settings.block_width = 1024;
    settings.block_height = 1024;
    // All samples but those of the first row, or of the last one.
    let combed = 1024 * 1023;
    for (allowed, expected) in [(combed - 1, 1), (combed, 0)] {
        settings.most_combed = allowed;
        let made = source.clone().combed_frames(&settings).expect("valid");
        assert_eq!(white_frames(&made), expected, "{allowed} allowed");
        revontulet_testkit::check_gpu(&made, 0.0);
    }
}

#[test]
fn what_cannot_be_done_is_refused() {
    let changes: [(Change, &str); 6] = [
        (|settings| settings.threshold = -1.0, "invalid threshold"),
        (
            |settings| settings.threshold = f32::NAN,
            "invalid threshold",
        ),
        (|settings| settings.block_width = 12, "invalid block_width"),
        (|settings| settings.block_height = 2, "invalid block_height"),
        (
            |settings| settings.block_width = 4096,
            "invalid block_width",
        ),
        (|settings| settings.most_combed = 256, "invalid most_combed"),
    ];
    for (change, part) in changes {
        let mut settings = CombedFramesSettings::default();
        change(&mut settings);
        let made = clip(SampleFormat::U8, PlaneLayout::Yuv420).combed_frames(&settings);
        let error = made.expect_err("out of range").to_string();
        assert!(error.contains(part), "{error}");
    }
    let rgb = clip(SampleFormat::U8, PlaneLayout::Rgb);
    let error = rgb.combed_frames(&CombedFramesSettings::default());
    let error = error.expect_err("no brightness").to_string();
    assert!(error.contains("combed_frames"), "{error}");
}

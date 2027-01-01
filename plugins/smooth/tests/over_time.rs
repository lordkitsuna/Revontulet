//! `degrain_median` and `temporal_repair` against what DegrainMedian and TemporalRepair of zsmooth
//! make of the middle one of three frames.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_smooth::DegrainMedianSettings;
use revontulet_smooth::SmoothExt;
use revontulet_smooth::TemporalRepairMode;

type Change = fn(&mut DegrainMedianSettings);

const WIDTH: usize = 48;
const HEIGHT: usize = 32;
const SIZE: usize = WIDTH * HEIGHT;
const FRAMES: usize = 3;

/// A picture in noise whose left part stands still, in 8 bits.
const SOURCE: &[u8] = include_bytes!("data/over_src.u8");
/// The same with other, weaker noise.
const REFERENCE: &[u8] = include_bytes!("data/over_ref.u8");

const FORMATS: [SampleFormat; 3] = [SampleFormat::U8, SampleFormat::U10, SampleFormat::F32];

/// One picture for each case, in the order of `CASES`, for each of `FORMATS`.
const MEDIANS: [&[u8]; 3] = [
    include_bytes!("data/over_median.u8"),
    include_bytes!("data/over_median.u10"),
    include_bytes!("data/over_median.f32"),
];

/// The same in the order of `MODES`.
const REPAIRED: [&[u8]; 3] = [
    include_bytes!("data/over_repair.u8"),
    include_bytes!("data/over_repair.u10"),
    include_bytes!("data/over_repair.f32"),
];

const CASES: [Change; 8] = [
    |settings| settings.mode = 0,
    |settings| settings.mode = 1,
    |settings| settings.mode = 2,
    |settings| settings.mode = 3,
    |settings| settings.mode = 4,
    |settings| settings.mode = 5,
    |settings| {
        settings.mode = 0;
        settings.most_change = 255.0;
        settings.same_row = false;
    },
    |settings| {
        settings.mode = 2;
        settings.is_interlaced = true;
    },
];

const MODES: [TemporalRepairMode; 5] = [
    TemporalRepairMode::LargestChange,
    TemporalRepairMode::AreaRange,
    TemporalRepairMode::Range,
    TemporalRepairMode::SmallerChange,
    TemporalRepairMode::Near,
];

fn clip_with(data: &'static [u8], sample: SampleFormat, order: FieldOrder) -> Clip {
    let shape = FrameShape::new(sample, PlaneLayout::Grey, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, FRAMES).expect("a valid clip");
    let mut properties = FrameProperties::default();
    properties.field_order = order;
    revontulet_testkit::painted_clip(info, properties, move |at| {
        let number = f32::from(data[(at.frame * HEIGHT + at.y) * WIDTH + at.x]);
        match sample {
            SampleFormat::U8 => number,
            SampleFormat::F32 => number / 255.0,
            // With samples between the steps of 8-bit video.
            _ => number * 4.0 + number % 4.0,
        }
    })
}

fn clip(data: &'static [u8], sample: SampleFormat) -> Clip {
    clip_with(data, sample, FieldOrder::Progressive)
}

/// The samples in numbers of the format.
fn samples(clip: &Clip, frame: usize) -> Vec<f32> {
    let frame = revontulet_testkit::render_frame(clip, frame).expect("it renders");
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

/// Compares the middle frame but for `margin` samples at the edges, and all frames on the GPU.
fn check(made: &Clip, expected: &[f32], margin: usize, name: &str) {
    let found = samples(made, 1);
    let most = if made.info().sample == SampleFormat::F32 {
        1e-6
    } else {
        0.0
    };
    for y in margin..HEIGHT - margin {
        for x in margin..WIDTH - margin {
            let (found, expected) = (found[y * WIDTH + x], expected[y * WIDTH + x]);
            let is_close = (found - expected).abs() <= most;
            assert!(is_close, "{name}: {found}, not {expected}, at {x}, {y}");
        }
    }
    revontulet_testkit::check_gpu(made, most);
}

#[test]
fn degrain_median_equals_the_original() {
    for (sample, expected) in FORMATS.into_iter().zip(MEDIANS) {
        let expected = stored(expected, sample);
        assert_eq!(expected.len(), CASES.len() * SIZE, "all cases");
        for (number, expected) in expected.as_chunks::<SIZE>().0.iter().enumerate() {
            let mut settings = DegrainMedianSettings::default();
            settings.most_change = 12.0;
            CASES[number](&mut settings);
            let made = clip(SOURCE, sample).degrain_median(&settings);
            let name = format!("{sample:?} case {number}");
            // The original leaves the edges alone too.
            check(&made.expect("valid settings"), expected, 0, &name);
        }
    }
}

#[test]
fn temporal_repair_equals_the_original() {
    for (sample, expected) in FORMATS.into_iter().zip(REPAIRED) {
        let expected = stored(expected, sample);
        assert_eq!(expected.len(), MODES.len() * SIZE, "all modes");
        for (mode, expected) in MODES.into_iter().zip(expected.as_chunks::<SIZE>().0) {
            let made = clip(SOURCE, sample).temporal_repair(clip(REFERENCE, sample), mode);
            let name = format!("{sample:?} {mode:?}");
            // The original mirrors the picture at its edges.
            check(&made.expect("the clips fit"), expected, 1, &name);
        }
    }
}

/// All planes, of which the last two are centred on 0 in floats.
#[test]
fn colours_are_the_same_on_the_gpu() {
    for sample in [SampleFormat::U8, SampleFormat::U16, SampleFormat::F32] {
        let paint = move |seed: usize| {
            let shape = FrameShape::new(sample, PlaneLayout::Yuv420, 40, 24);
            let info = ClipInfo::try_new(shape, FRAMES).expect("a valid clip");
            let step = sample
                .max_value()
                .map_or(1.0 / 255.0, |most| f32::from(most) / 255.0);
            revontulet_testkit::painted_clip(info, FrameProperties::default(), move |at| {
                let number = (at.x * 37 + at.y * 91 + at.frame * 53 + at.plane * 29 + seed) % 101;
                let zero = if sample == SampleFormat::F32 && at.plane > 0 {
                    50.0
                } else {
                    0.0
                };
                (number as f32 - zero) * step
            })
        };
        for mode in 0..=5 {
            let mut settings = DegrainMedianSettings::default();
            settings.mode = mode;
            settings.chroma_most_change = 20.0;
            let made = paint(0).degrain_median(&settings).expect("valid settings");
            revontulet_testkit::check_gpu(&made, 1e-6);
        }
        for mode in MODES {
            let made = paint(0).temporal_repair(paint(17), mode);
            revontulet_testkit::check_gpu(&made.expect("the clips fit"), 1e-6);
        }
    }
}

/// With a frame missing, the modes would bring back all of the reference, noise included.
#[test]
fn the_ends_are_not_repaired() {
    let source = clip(SOURCE, SampleFormat::U8);
    for mode in MODES {
        let made = source
            .clone()
            .temporal_repair(clip(REFERENCE, SampleFormat::U8), mode);
        let made = made.expect("the clips fit");
        for (frame, is_same) in [(0, true), (1, false), (2, true)] {
            let found = samples(&made, frame) == samples(&source, frame);
            assert_eq!(found, is_same, "{mode:?}, frame {frame}");
        }
    }
}

/// A white sample in black, with every whole limit.
#[test]
fn limits_are_exact_in_every_format() {
    for sample in [
        SampleFormat::U8,
        SampleFormat::U10,
        SampleFormat::U12,
        SampleFormat::U16,
    ] {
        let most = sample.max_value().expect("whole numbers");
        let shape = FrameShape::new(sample, PlaneLayout::Grey, 9, 9);
        let info = ClipInfo::try_new(shape, FRAMES).expect("a valid clip");
        let source =
            revontulet_testkit::painted_clip(info, FrameProperties::default(), move |at| {
                if [at.x, at.y, at.frame] == [4, 4, 1] {
                    f32::from(most)
                } else {
                    0.0
                }
            });
        for limit in 1..=255u8 {
            let mut settings = DegrainMedianSettings::default();
            settings.most_change = f32::from(limit);
            let made = source
                .clone()
                .degrain_median(&settings)
                .expect("valid settings");
            let expected = u32::from(most) - u32::from(limit) * u32::from(most) / 255;
            assert_eq!(
                samples(&made, 1)[40],
                expected as f32,
                "{sample:?}, {limit}"
            );
        }
    }
}

/// Next to an infinite sample, mode 5 takes the pair that changes least, whatever the difference of
/// the pair is.
#[test]
fn differences_that_do_not_count_may_be_infinite() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 3, 3);
    let info = ClipInfo::try_new(shape, FRAMES).expect("a valid clip");
    let source = revontulet_testkit::painted_clip(info, FrameProperties::default(), |at| {
        match [at.x, at.y, at.frame] {
            [0, 1, 1] => 0.3,
            [1, 1, 1] => 0.5,
            [2, 1, 1] => f32::INFINITY,
            // All other pairs would make it 0.9.
            _ => 0.9,
        }
    });
    let mut settings = DegrainMedianSettings::default();
    (settings.mode, settings.most_change) = (5, 255.0);
    let made = source.degrain_median(&settings).expect("valid settings");
    assert_eq!(samples(&made, 1)[4], 0.5, "between 0.3 and infinity");
    revontulet_testkit::check_gpu(&made, 0.0);
}

#[test]
fn a_limit_of_0_leaves_a_plane_alone() {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Yuv444, 16, 16);
    let info = ClipInfo::try_new(shape, FRAMES).expect("a valid clip");
    let source = revontulet_testkit::painted_clip(info, FrameProperties::default(), |at| {
        ((at.x * 31 + at.y * 17 + at.frame * 41) % 97) as f32
    });
    let mut settings = DegrainMedianSettings::default();
    settings.chroma_most_change = 0.0;
    let made = source
        .clone()
        .degrain_median(&settings)
        .expect("valid settings");
    let [made, source] =
        [&made, &source].map(|clip| revontulet_testkit::render_frame(clip, 1).expect("it renders"));
    let is_same = |plane: usize| {
        let rows = |frame: &revontulet_api::Frame| -> Vec<u8> {
            frame
                .rows::<u8>(plane)
                .expect("8 bits")
                .flatten()
                .copied()
                .collect()
        };
        rows(&made) == rows(&source)
    };
    assert_eq!([is_same(0), is_same(1), is_same(2)], [false, true, true]);
}

#[test]
fn what_cannot_be_done_is_refused() {
    let changes: [(Change, &str); 4] = [
        (|settings| settings.mode = 6, "invalid mode"),
        (
            |settings| settings.most_change = -1.0,
            "invalid most_change",
        ),
        (
            |settings| settings.most_change = f32::NAN,
            "invalid most_change",
        ),
        (
            |settings| settings.chroma_most_change = 256.0,
            "invalid chroma_most_change",
        ),
    ];
    for (change, part) in changes {
        let mut settings = DegrainMedianSettings::default();
        change(&mut settings);
        let error = clip(SOURCE, SampleFormat::U8).degrain_median(&settings);
        let error = error.expect_err("out of range").to_string();
        assert!(error.contains(part), "{error}");
    }
    let other = clip(REFERENCE, SampleFormat::U10);
    let made = clip(SOURCE, SampleFormat::U8).temporal_repair(other, TemporalRepairMode::Range);
    let error = made.expect_err("another format").to_string();
    assert!(error.contains("invalid original"), "{error}");
}

#[test]
fn interlaced_frames_are_refused_where_rows_would_mix() {
    let source = |data| clip_with(data, SampleFormat::U8, FieldOrder::TopFirst);
    let is_refused = |made: revontulet_api::Result<Clip>| {
        revontulet_testkit::render_frame(&made.expect("valid settings"), 1).is_err()
    };
    for interlaced in [false, true] {
        let mut settings = DegrainMedianSettings::default();
        settings.is_interlaced = interlaced;
        let made = source(SOURCE).degrain_median(&settings);
        assert_eq!(is_refused(made), !interlaced, "interlaced: {interlaced}");
    }
    for (mode, expected) in MODES.into_iter().zip([true, true, false, true, false]) {
        let made = source(SOURCE).temporal_repair(source(REFERENCE), mode);
        assert_eq!(is_refused(made), expected, "{mode:?}");
    }
}

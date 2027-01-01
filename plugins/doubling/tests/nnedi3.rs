//! `nnedi3`, against numbers that the original's own C++ code gives, and on the GPU.
//!
//! The original can round weights and use a faster exponential function. Here it did neither.

mod common;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;
use revontulet_doubling::DoublingExt;
use revontulet_doubling::FilledRows;
use revontulet_doubling::KeptField;
use revontulet_doubling::Nnedi3Neurons;
use revontulet_doubling::Nnedi3Prescreen;
use revontulet_doubling::Nnedi3Settings;
use revontulet_doubling::Nnedi3TrainedFor;
use revontulet_doubling::Nnedi3Window;
use revontulet_testkit::Position;

/// The field that stays, a change to the settings, some of the samples that the original makes,
/// and the sum of all it makes.
type Case = (KeptField, fn(&mut Nnedi3Settings), [u16; 8], u64);

/// Where those samples are, if the top field stays. If not, each is one row further up. Most
/// are on the edge in the picture, where the network is needed.
const PLACES: [(usize, usize); 8] = [
    (0, 1),
    (39, 3),
    (22, 5),
    (23, 5),
    (27, 11),
    (31, 17),
    (12, 13),
    (33, 23),
];

/// Keeps one field in all planes, and makes the other one.
fn replaced(kept: KeptField) -> FilledRows {
    FilledRows::replaced(kept, [true; 3])
}

fn clip(sample: SampleFormat, layout: PlaneLayout, size: (usize, usize)) -> Clip {
    common::clip(sample, layout, size, FrameProperties::default())
}

fn render(clip: &Clip) -> Frame {
    revontulet_testkit::render_frame(clip, 0).expect("it renders")
}

#[test]
fn all_settings_equal_the_original() {
    let clip = clip(SampleFormat::U16, PlaneLayout::Grey, (40, 24));
    let cases: [Case; 16] = [
        (
            KeptField::Top,
            |_| (),
            [11296, 41504, 9424, 26400, 21297, 19047, 11808, 8848],
            9718330,
        ),
        (
            KeptField::Bottom,
            |_| (),
            [10968, 39888, 10693, 25742, 25933, 26698, 13344, 12573],
            9877889,
        ),
        (
            KeptField::Top,
            |with| {
                with.window = Nnedi3Window::W32H6;
                with.neurons = Nnedi3Neurons::N64;
                with.prescreen = Nnedi3Prescreen::Older;
                with.both_networks = true;
            },
            [11296, 41504, 10672, 18318, 19161, 16887, 11808, 10123],
            9727849,
        ),
        (
            KeptField::Bottom,
            |with| {
                with.window = Nnedi3Window::W48H6;
                with.neurons = Nnedi3Neurons::N128;
                with.prescreen = Nnedi3Prescreen::Older;
                with.both_networks = true;
                with.trained_for = Nnedi3TrainedFor::SquaredError;
            },
            [10968, 39888, 10452, 26531, 26357, 27789, 13344, 13163],
            9883562,
        ),
        (
            KeptField::Top,
            |with| {
                with.window = Nnedi3Window::W8H4;
                with.neurons = Nnedi3Neurons::N256;
                with.prescreen = Nnedi3Prescreen::Level0;
                with.trained_for = Nnedi3TrainedFor::SquaredError;
            },
            [11296, 41504, 9424, 26400, 19728, 17180, 11808, 10603],
            9719432,
        ),
        (
            KeptField::Bottom,
            |with| {
                with.window = Nnedi3Window::W16H4;
                with.neurons = Nnedi3Neurons::N16;
                with.prescreen = Nnedi3Prescreen::Level0;
                with.trained_for = Nnedi3TrainedFor::SquaredError;
            },
            [10968, 39888, 10553, 26114, 26425, 27146, 13344, 12105],
            9872312,
        ),
        (
            KeptField::Top,
            |with| {
                with.window = Nnedi3Window::W32H4;
                with.neurons = Nnedi3Neurons::N32;
                with.prescreen = Nnedi3Prescreen::Level1;
                with.both_networks = true;
            },
            [11296, 41504, 10102, 18970, 20267, 18075, 11808, 8940],
            9724055,
        ),
        (
            KeptField::Bottom,
            |with| {
                with.window = Nnedi3Window::W8H6;
                with.neurons = Nnedi3Neurons::N64;
                with.prescreen = Nnedi3Prescreen::Level1;
                with.both_networks = true;
            },
            [10968, 40185, 10688, 26321, 26628, 27590, 13344, 12330],
            9897460,
        ),
        (
            KeptField::Top,
            |with| {
                with.window = Nnedi3Window::W16H6;
                with.neurons = Nnedi3Neurons::N128;
                with.prescreen = Nnedi3Prescreen::Level2;
            },
            [11292, 41504, 11153, 18144, 18909, 17148, 11808, 10707],
            9722687,
        ),
        (
            KeptField::Bottom,
            |with| {
                with.window = Nnedi3Window::W32H6;
                with.neurons = Nnedi3Neurons::N256;
                with.prescreen = Nnedi3Prescreen::Level2;
                with.trained_for = Nnedi3TrainedFor::SquaredError;
            },
            [11403, 39859, 9469, 27293, 26764, 27275, 13344, 12627],
            9892188,
        ),
        (
            KeptField::Top,
            |with| {
                with.window = Nnedi3Window::W48H6;
                with.neurons = Nnedi3Neurons::N16;
                with.prescreen = Nnedi3Prescreen::Off;
                with.both_networks = true;
                with.trained_for = Nnedi3TrainedFor::SquaredError;
            },
            [11223, 41574, 9419, 20136, 20647, 19952, 11856, 10520],
            9690468,
        ),
        (
            KeptField::Bottom,
            |with| {
                with.window = Nnedi3Window::W8H4;
                with.neurons = Nnedi3Neurons::N32;
                with.prescreen = Nnedi3Prescreen::Off;
                with.both_networks = true;
                with.trained_for = Nnedi3TrainedFor::SquaredError;
            },
            [11313, 40095, 9642, 26859, 26893, 27660, 13346, 11966],
            9886066,
        ),
        (
            KeptField::Top,
            |with| {
                with.window = Nnedi3Window::W16H4;
                with.neurons = Nnedi3Neurons::N64;
                with.prescreen = Nnedi3Prescreen::Older;
            },
            [11296, 41504, 11050, 18097, 19140, 16884, 11808, 10272],
            9730327,
        ),
        (
            KeptField::Bottom,
            |with| {
                with.window = Nnedi3Window::W32H4;
                with.neurons = Nnedi3Neurons::N128;
                with.prescreen = Nnedi3Prescreen::Older;
            },
            [10968, 39888, 10717, 26859, 26762, 27399, 13344, 12376],
            9878164,
        ),
        (
            KeptField::Top,
            |with| {
                with.window = Nnedi3Window::W8H6;
                with.neurons = Nnedi3Neurons::N256;
                with.prescreen = Nnedi3Prescreen::Level0;
                with.both_networks = true;
            },
            [11296, 41504, 9424, 26400, 16825, 14817, 11808, 11412],
            9732565,
        ),
        (
            KeptField::Bottom,
            |with| {
                with.window = Nnedi3Window::W16H6;
                with.neurons = Nnedi3Neurons::N16;
                with.prescreen = Nnedi3Prescreen::Level0;
                with.both_networks = true;
                with.trained_for = Nnedi3TrainedFor::SquaredError;
            },
            [10968, 39888, 9968, 26633, 26282, 27278, 13344, 12978],
            9877993,
        ),
    ];
    // At the same time, as each takes a while without optimisation.
    std::thread::scope(|scope| {
        for (kept, change, samples, sum) in cases {
            let clip = clip.clone();
            scope.spawn(move || {
                let mut settings = Nnedi3Settings::default();
                change(&mut settings);
                let made = clip.nnedi3(replaced(kept), &settings).expect("valid");
                let frame = render(&made);
                let rows: Vec<&[u16]> = frame.rows(0).expect("the right type").collect();
                let up = usize::from(kept == KeptField::Bottom);
                let found = PLACES.map(|(x, y)| rows[y - up][x]);
                for (found, expected) in found.iter().zip(samples) {
                    let distance = found.abs_diff(expected);
                    assert!(distance <= 1, "{settings:?}: {found} is not {expected}");
                }
                let missing = rows.iter().skip(1 - up).step_by(2);
                let found: u64 = missing.flat_map(|row| *row).copied().map(u64::from).sum();
                assert!(
                    found.abs_diff(sum) <= 16,
                    "{settings:?}: {found} is not {sum}"
                );
                // The last of 16 bits.
                revontulet_testkit::check_gpu(&made, 1.0);
            });
        }
    });
}

/// The samples of a plane, in steps of the format, or of 8-bit video for floats.
fn numbers(frame: &Frame) -> Vec<Vec<f32>> {
    match frame.shape().sample {
        SampleFormat::U8 => converted::<u8>(frame, 1.0),
        SampleFormat::F32 => converted::<f32>(frame, 255.0),
        _ => converted::<u16>(frame, 1.0),
    }
}

fn converted<T: Sample + Into<f32>>(frame: &Frame, scale: f32) -> Vec<Vec<f32>> {
    let rows = frame.rows::<T>(0).expect("the right type");
    rows.map(|row| row.iter().map(|&sample| sample.into() * scale).collect())
        .collect()
}

#[test]
fn other_formats_equal_the_original() {
    let cases: [(SampleFormat, Nnedi3Prescreen, [f32; 8], f32); 4] = [
        (
            SampleFormat::U8,
            Nnedi3Prescreen::Level0,
            [44.0, 162.0, 37.0, 103.0, 83.0, 74.0, 46.0, 35.0],
            37990.0,
        ),
        (
            SampleFormat::U10,
            Nnedi3Prescreen::Level1,
            [177.0, 649.0, 159.0, 307.0, 333.0, 298.0, 185.0, 138.0],
            151942.0,
        ),
        (
            SampleFormat::U10,
            Nnedi3Prescreen::Older,
            [177.0, 649.0, 159.0, 307.0, 333.0, 298.0, 185.0, 138.0],
            151798.0,
        ),
        (
            SampleFormat::F32,
            Nnedi3Prescreen::Older,
            [
                44.125, 162.125, 39.655, 76.86, 83.193, 74.403, 46.125, 34.562,
            ],
            37933.71,
        ),
    ];
    for (sample, prescreen, samples, sum) in cases {
        let mut settings = Nnedi3Settings::default();
        settings.prescreen = prescreen;
        let made =
            clip(sample, PlaneLayout::Grey, (40, 24)).nnedi3(replaced(KeptField::Top), &settings);
        let rows = numbers(&render(&made.expect("valid")));
        for ((x, y), expected) in PLACES.into_iter().zip(samples) {
            let found = rows[y][x];
            assert!((found - expected).abs() < 0.01, "{found} is not {expected}");
        }
        let found: f32 = rows.iter().skip(1).step_by(2).flatten().sum();
        assert!(
            (found - sum).abs() < 2.0,
            "{sample:?}: {found} is not {sum}"
        );
    }
}

#[test]
fn all_formats_are_the_same_on_the_gpu() {
    std::thread::scope(|scope| {
        for (sample, layout) in [
            (SampleFormat::U8, PlaneLayout::Yuv420),
            (SampleFormat::U10, PlaneLayout::Rgb),
            (SampleFormat::U12, PlaneLayout::Yuv422),
            (SampleFormat::F32, PlaneLayout::Yuv444),
        ] {
            scope.spawn(move || {
                let rows = FilledRows::Doubled(KeptField::Bottom);
                let made = clip(sample, layout, (38, 24))
                    .nnedi3(rows, &Nnedi3Settings::default())
                    .expect("valid");
                let is_float = sample == SampleFormat::F32;
                revontulet_testkit::check_gpu(&made, if is_float { 1e-5 } else { 1.0 });
            });
        }
    });
}

/// Black beside white goes beyond the range, in 10 bits as well.
#[test]
fn whole_numbers_stay_in_their_range() {
    let shape = FrameShape::new(SampleFormat::U10, PlaneLayout::Grey, 40, 24);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let paint = |at: Position| {
        if (at.x + at.y) % 16 < 8 { 1023.0 } else { 0.0 }
    };
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    let made = clip
        .nnedi3(replaced(KeptField::Top), &Nnedi3Settings::default())
        .expect("valid");
    let frame = render(&made);
    let samples = frame.rows::<u16>(0).expect("the right type").flatten();
    assert_eq!(samples.copied().max(), Some(1023));
    revontulet_testkit::check_gpu(&made, 1.0);
}

/// Without any contrast there is nothing to divide by.
#[test]
fn flat_pictures_stay_as_they_are() {
    for (sample, level) in [(SampleFormat::U16, 65_535.0), (SampleFormat::F32, 0.3)] {
        let shape = FrameShape::new(sample, PlaneLayout::Grey, 20, 12);
        let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
        let mut properties = FrameProperties::default();
        properties.field_order = FieldOrder::Progressive;
        let clip = revontulet_testkit::painted_clip(info, properties, move |_| level);
        let mut settings = Nnedi3Settings::default();
        settings.prescreen = Nnedi3Prescreen::Off;
        let made = clip
            .clone()
            .nnedi3(replaced(KeptField::Top), &settings)
            .expect("valid");
        let difference = revontulet_testkit::first_difference(&render(&made), &render(&clip));
        assert_eq!(difference, None);
        revontulet_testkit::check_gpu(&made, 0.0);
    }
}

/// So little contrast counts as none, and the mean of the window is taken.
#[test]
fn the_faintest_noise_is_smoothed() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 64, 12);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let paint = |at: Position| if at.x % 2 == 0 { 0.5 } else { 0.5005 };
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    let mut settings = Nnedi3Settings::default();
    settings.prescreen = Nnedi3Prescreen::Off;
    let made = clip
        .nnedi3(replaced(KeptField::Top), &settings)
        .expect("valid");
    let rows = numbers(&render(&made));
    // Away from the edges, where the mirror changes the mean.
    for sample in &rows[5][16..48] {
        assert!((sample / 255.0 - 0.500_25).abs() < 1e-6, "{sample}");
    }
    revontulet_testkit::check_gpu(&made, 1e-6);
}

/// Smaller than any window.
#[test]
fn small_planes_work() {
    for size in [(1, 1), (2, 1), (1, 3), (5, 2)] {
        for prescreen in [
            Nnedi3Prescreen::Off,
            Nnedi3Prescreen::Older,
            Nnedi3Prescreen::Level0,
        ] {
            let mut settings = Nnedi3Settings::default();
            let rows = FilledRows::Doubled(KeptField::Top);
            settings.window = Nnedi3Window::W48H6;
            settings.prescreen = prescreen;
            let clip = clip(SampleFormat::U8, PlaneLayout::Grey, size);
            let made = clip.nnedi3(rows, &settings).expect("valid");
            revontulet_testkit::check_gpu(&made, 1.0);
        }
    }
}

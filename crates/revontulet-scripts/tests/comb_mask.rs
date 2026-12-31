//! `comb_mask` against what `CombMask` and `CombMaskMT` of vapoursynth-zip make of the same
//! pictures.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_fields::CombMetric;
use revontulet_scripts::CombMaskSettings;
use revontulet_scripts::ScriptsExt;

type Change = fn(&mut CombMaskSettings);

const WIDTH: usize = 150;
const HEIGHT: usize = 100;
const FRAMES: usize = 8;

/// The pictures of `combed_frames`: something moves farther between the fields in each frame, and
/// the last ones have combs in the corners. In 8 bits.
const SOURCE: &[u8] = include_bytes!("data/combed_src.u8");

/// U and V are a part of the same pictures, from the middle.
fn clip(sample: SampleFormat, layout: PlaneLayout) -> Clip {
    let info = ClipInfo::try_new(FrameShape::new(sample, layout, WIDTH, HEIGHT), FRAMES);
    let mut properties = FrameProperties::default();
    properties.field_order = FieldOrder::TopFirst;
    let step = sample
        .max_value()
        .map_or(1.0 / 255.0, |most| (f32::from(most) + 1.0) / 256.0);
    revontulet_testkit::painted_clip(info.expect("a valid clip"), properties, move |at| {
        let is_colour = at.plane > 0 && layout != PlaneLayout::Rgb;
        let start = if is_colour { 30 } else { 0 };
        let (x, y) = ((at.x + start) % WIDTH, (at.y + start) % HEIGHT);
        let middle = if is_colour && sample == SampleFormat::F32 {
            128.0
        } else {
            0.0
        };
        (f32::from(SOURCE[(at.frame * HEIGHT + y) * WIDTH + x]) - middle) * step
    })
}

/// The rows of a plane, with white as 255 and black as 0 in every format.
fn rows(clip: &Clip, frame: usize, plane: usize) -> Vec<Vec<f32>> {
    let frame = revontulet_testkit::render_frame(clip, frame).expect("it renders");
    assert_eq!(frame.properties().field_order, FieldOrder::TopFirst, "kept");
    let to_steps = match clip.info().sample.max_value() {
        Some(most) => 255.0 / f32::from(most),
        None => 255.0,
    };
    match clip.info().sample {
        SampleFormat::U8 => {
            let rows = frame.rows::<u8>(plane).expect("8 bits");
            rows.map(|row| row.iter().map(|&at| f32::from(at)).collect())
                .collect()
        }
        SampleFormat::F32 => {
            let is_colour = plane > 0 && clip.info().layout != PlaneLayout::Rgb;
            let black = if is_colour { 128.0 } else { 0.0 };
            let rows = frame.rows::<f32>(plane).expect("floats");
            rows.map(|row| {
                row.iter()
                    .map(|at| (at * to_steps + black).round())
                    .collect()
            })
            .collect()
        }
        _ => {
            let rows = frame.rows::<u16>(plane).expect("16 bits");
            rows.map(|row| row.iter().map(|&at| f32::from(at) * to_steps).collect())
                .collect()
        }
    }
}

/// All samples of a plane added up, and again with weights that depend on the place. The last
/// column is left out: the original does not widen combs into it.
fn sums(clip: &Clip, frame: usize, plane: usize) -> (u64, u64) {
    let (mut sum, mut weighed) = (0, 0);
    for (y, row) in rows(clip, frame, plane).iter().enumerate() {
        for (x, &sample) in row.iter().enumerate().take(row.len() - 1) {
            let sample = sample.round() as u64;
            sum += sample;
            weighed += sample * ((x * 7 + y * 13) % 31 + 1) as u64;
        }
    }
    (sum, weighed)
}

/// A number from 0 to 1008 that looks random.
fn scrambled(a: usize, b: usize) -> usize {
    (a * 7919 + b * 104_729 + 12_345) * (a + b * 31 + 17) % 1009
}

/// Rows next to the edges read others that are mirrored there.
#[test]
fn rows_at_the_edges_equal_the_original() {
    let expected = [
        "..###....##..##....###.##...##...#######",
        "..#.......#........###..#....#...##.##..",
        ".......#.........#.#.#..#.#...#.#.##.#..",
        "...##.........#...........#..##...#.....",
        "..#.#.......#.#.....#..........#..#....#",
        ".......#.#.#.....#.##.......#..#.##...#.",
        ".#.#.###...#....##..........#..#.##.....",
        ".#.####....#..#.#.....##.......#...#.#..",
        "##.####..#.#..###..##.##.#...#.#...#.#.#",
    ];
    for sample in [SampleFormat::U8, SampleFormat::F32] {
        let shape = FrameShape::new(sample, PlaneLayout::Grey, 40, 9);
        let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
        let step = if sample == SampleFormat::F32 {
            1.0 / 255.0
        } else {
            1.0
        };
        let mut properties = FrameProperties::default();
        properties.field_order = FieldOrder::TopFirst;
        let source = revontulet_testkit::painted_clip(info, properties, move |at| {
            (100 + scrambled(at.x, at.y) % 30) as f32 * step
        });
        let mask = made(source, |settings| {
            (settings.motion, settings.widens) = (None, false);
        });
        for (y, (row, expected)) in rows(&mask, 0, 0).iter().zip(expected).enumerate() {
            let marks: String = row
                .iter()
                .map(|&at| if at > 127.0 { '#' } else { '.' })
                .collect();
            assert_eq!(marks, expected, "{sample:?}, row {y}");
        }
        revontulet_testkit::check_gpu(&mask, 0.0);
    }
}

struct Expected {
    change: Change,
    sums: [(u64, u64); FRAMES],
}

const EXPECTED: [Expected; 4] = [
    Expected {
        change: |_| (),
        sums: [
            (0, 0),
            (93_075, 1_489_200),
            (118_830, 1_932_135),
            (115_770, 1_843_650),
            (115_770, 1_853_850),
            (16_065, 257_805),
            (16_320, 257_550),
            (40_800, 652_800),
        ],
    },
    Expected {
        change: |settings| (settings.motion, settings.widens) = (None, false),
        sums: [
            (0, 0),
            (76_500, 1_233_435),
            (151_215, 2_419_185),
            (203_235, 3_214_275),
            (242_250, 3_847_185),
            (13_770, 222_870),
            (14_280, 228_735),
            (38_250, 612_000),
        ],
    },
    Expected {
        change: |settings| {
            (settings.metric, settings.threshold) = (CombMetric::Product, 12.0);
            settings.motion = None;
        },
        sums: [
            (0, 0),
            (65_790, 1_044_225),
            (151_980, 2_456_925),
            (203_745, 3_273_435),
            (245_055, 3_923_430),
            (16_065, 257_805),
            (16_320, 257_550),
            (40_800, 652_800),
        ],
    },
    Expected {
        change: |settings| {
            (settings.threshold, settings.motion) = (3.0, Some(25.0));
            settings.widens = false;
        },
        sums: [
            (0, 0),
            (0, 0),
            (0, 0),
            (0, 0),
            (0, 0),
            (0, 0),
            (14_280, 228_735),
            (38_250, 612_000),
        ],
    },
];

fn made(source: Clip, change: Change) -> Clip {
    let mut settings = CombMaskSettings::default();
    change(&mut settings);
    source.comb_mask(&settings).expect("valid settings")
}

#[test]
fn it_marks_what_the_original_marks() {
    for (number, expected) in EXPECTED.iter().enumerate() {
        for (sample, layout) in [
            (SampleFormat::U8, PlaneLayout::Grey),
            (SampleFormat::U10, PlaneLayout::Rgb),
            (SampleFormat::U16, PlaneLayout::Yuv422),
            (SampleFormat::F32, PlaneLayout::Yuv444),
        ] {
            let mask = made(clip(sample, layout), expected.change);
            for (frame, &expected) in expected.sums.iter().enumerate() {
                let found = sums(&mask, frame, 0);
                assert_eq!(found, expected, "settings {number}, {sample:?}, {frame}");
            }
            revontulet_testkit::check_gpu(&mask, 0.0);
        }
    }
}

#[test]
fn colours_are_looked_at_on_their_own() {
    let expected: [Expected; 2] = [
        Expected {
            change: |_| (),
            sums: [
                (0, 0),
                (93_075, 1_485_120),
                (118_830, 1_889_805),
                (115_770, 1_874_505),
                (115_770, 1_853_085),
                (0, 0),
                (0, 0),
                (0, 0),
            ],
        },
        Expected {
            change: |settings| {
                (settings.metric, settings.threshold) = (CombMetric::Product, 12.0);
                settings.motion = None;
            },
            sums: [
                (0, 0),
                (66_555, 1_067_685),
                (151_980, 2_437_290),
                (205_020, 3_293_580),
                (247_095, 3_945_615),
                (0, 0),
                (0, 0),
                (0, 0),
            ],
        },
    ];
    for (number, expected) in expected.iter().enumerate() {
        for sample in [SampleFormat::U8, SampleFormat::F32] {
            let mask = made(clip(sample, PlaneLayout::Yuv420), expected.change);
            for (frame, &expected) in expected.sums.iter().enumerate() {
                let found = sums(&mask, frame, 2);
                assert_eq!(found, expected, "settings {number}, {sample:?}, {frame}");
            }
            revontulet_testkit::check_gpu(&mask, 0.0);
        }
    }
}

/// Column, row and grey of some samples in the fourth frame, as `CombMaskMT` makes them.
const GREY: [(usize, usize, f32); 16] = [
    (49, 9, 8.0),
    (56, 32, 219.0),
    (75, 33, 59.0),
    (59, 35, 16.0),
    (45, 38, 16.0),
    (44, 40, 174.0),
    (70, 42, 48.0),
    (43, 45, 235.0),
    (43, 48, 216.0),
    (43, 51, 97.0),
    (71, 53, 36.0),
    (44, 56, 46.0),
    (67, 58, 12.0),
    (78, 60, 219.0),
    (67, 62, 150.0),
    (55, 64, 195.0),
];

#[test]
fn faint_combs_can_be_grey() {
    for sample in [SampleFormat::U8, SampleFormat::U16, SampleFormat::F32] {
        let mask = made(clip(sample, PlaneLayout::Grey), |settings| {
            (settings.metric, settings.threshold) = (CombMetric::Product, 6.0);
            settings.white_from = Some(15.0);
            (settings.motion, settings.widens) = (None, false);
        });
        let rows = rows(&mask, 3, 0);
        for (x, y, expected) in GREY {
            let found = rows[y][x];
            assert!(
                (found - expected).abs() <= 1.0,
                "{sample:?}, {x}, {y}: {found} is not {expected}"
            );
        }
        let is_grey = rows.iter().flatten().all(|at| (0.0..=255.0).contains(at));
        assert!(is_grey, "{sample:?}: beyond black or white");
        let whites = rows[1..HEIGHT - 1].iter().flatten();
        let whites = whites.filter(|&&at| at > 254.6).count();
        assert_eq!(whites, 577, "{sample:?}");
        let tolerance = if sample == SampleFormat::F32 {
            1e-5
        } else {
            1.0
        };
        revontulet_testkit::check_gpu(&mask, tolerance);
    }
}

#[test]
fn combs_are_widened_to_both_edges() {
    let source = clip(SampleFormat::U8, PlaneLayout::Grey);
    let narrow = made(source.clone(), |settings| settings.widens = false);
    let wide = made(source, |_| ());
    for frame in 0..FRAMES {
        let (narrow, wide) = (rows(&narrow, frame, 0), rows(&wide, frame, 0));
        for (narrow, wide) in narrow.iter().zip(&wide) {
            for (x, &wide) in wide.iter().enumerate() {
                let near = &narrow[x.saturating_sub(1)..(x + 2).min(WIDTH)];
                let expected = near.iter().copied().fold(0.0, f32::max);
                assert_eq!(wide, expected, "frame {frame}, column {x}");
            }
        }
    }
}

/// Rows of two levels, which change by `change` from one frame to the next.
fn stripes(sample: SampleFormat, change: usize) -> Clip {
    let shape = FrameShape::new(sample, PlaneLayout::Grey, 16, 12);
    let info = ClipInfo::try_new(shape, 40).expect("a valid clip");
    let step = sample
        .max_value()
        .map_or(1.0 / 255.0, |most| (f32::from(most) + 1.0) / 256.0);
    let mut properties = FrameProperties::default();
    properties.field_order = FieldOrder::TopFirst;
    revontulet_testkit::painted_clip(info, properties, move |at| {
        (20 + at.y % 2 * 6 + at.frame % 2 * change + at.frame) as f32 * step
    })
}

#[test]
fn what_is_exactly_at_a_limit_does_not_count() {
    for sample in [SampleFormat::U8, SampleFormat::U16, SampleFormat::F32] {
        // Every second frame differs by 9 from the one before, and the others by 7.
        let source = stripes(sample, 8);
        for (threshold, motion, expected) in [(6.0, 8.0, 0.0), (5.9, 9.0, 0.0), (5.9, 8.9, 255.0)] {
            let mut settings = CombMaskSettings::default();
            (settings.threshold, settings.motion) = (threshold, Some(motion));
            let mask = source.clone().comb_mask(&settings).expect("valid settings");
            for frame in (1..40).step_by(2) {
                let rows = rows(&mask, frame, 0);
                let is_right = rows.iter().flatten().all(|&at| at == expected);
                assert!(is_right, "{sample:?}, {threshold}, {motion}, {frame}");
            }
            revontulet_testkit::check_gpu(&mask, 0.0);
        }
    }
}

#[test]
fn wrong_settings_are_refused() {
    let wrong: [(Change, &str); 6] = [
        (|settings| settings.threshold = -1.0, "threshold"),
        (|settings| settings.threshold = f32::NAN, "threshold"),
        (|settings| settings.motion = Some(256.0), "motion"),
        (|settings| settings.white_from = Some(300.0), "white_from"),
        (|settings| settings.white_from = Some(20.0), "white_from"),
        (
            |settings| {
                settings.metric = CombMetric::Product;
                settings.white_from = Some(6.0);
            },
            "white_from",
        ),
    ];
    for (change, argument) in wrong {
        let mut settings = CombMaskSettings::default();
        change(&mut settings);
        let made = clip(SampleFormat::U8, PlaneLayout::Grey).comb_mask(&settings);
        let error = made.expect_err("a wrong setting").to_string();
        assert!(error.contains(argument), "{error}");
    }
}

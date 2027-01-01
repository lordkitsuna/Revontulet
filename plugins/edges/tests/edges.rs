//! Edge masks and deblocking, seen from outside.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;
use revontulet_edges::CannySettings;
use revontulet_edges::DeblockSettings;
use revontulet_edges::EdgeMaskSettings;
use revontulet_edges::EdgeOperator;
use revontulet_edges::EdgesExt;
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

/// Blocks of 4x4 samples with small differences, some noise and a real edge. The
/// size has no whole number of blocks.
fn blocks(sample: SampleFormat, layout: PlaneLayout) -> Clip {
    let most = f32::from(sample.max_value().unwrap_or(1));
    painted(sample, layout, (61, 46), move |at| {
        let mixed = |a: usize, b: usize| {
            let mut state = (a * 7919 + b * 104_729 + at.plane * 31 + at.frame) as u32;
            for shift in [15, 13] {
                state = (state ^ (state >> shift)).wrapping_mul(0x2c1b_3c6d);
            }
            ((state >> 16) % 64) as f32 / 64.0
        };
        let block = mixed(at.x / 4, at.y / 4) * 12.0;
        let edge = if at.x + at.y > 60 { 90.0 } else { 0.0 };
        let value = (60.0 + block + edge + mixed(at.x, at.y + 100) * 3.0) / 255.0 * most;
        if most > 1.0 { value.floor() } else { value }
    })
}

/// The first plane of an 8-bit frame.
fn rows(clip: &Clip) -> Vec<Vec<u8>> {
    let frame = revontulet_testkit::render_frame(clip, 0).expect("the frame renders");
    let rows = frame.rows::<u8>(0).expect("8 bits");
    rows.map(<[u8]>::to_vec).collect()
}

const EACH_FORMAT: [(SampleFormat, PlaneLayout); 5] = [
    (SampleFormat::U8, PlaneLayout::Yuv420),
    (SampleFormat::U10, PlaneLayout::Yuv422),
    (SampleFormat::U16, PlaneLayout::Yuv444),
    (SampleFormat::F32, PlaneLayout::Yuv420),
    (SampleFormat::U8, PlaneLayout::Rgb),
];

fn canny(edges: &EdgeMaskSettings, high: f32, low: f32) -> CannySettings {
    let mut settings = CannySettings::default();
    settings.edges = edges.clone();
    (settings.high, settings.low) = (high, low);
    settings
}

#[test]
fn canny_has_the_documented_defaults() {
    let usual = CannySettings::default();
    assert_eq!((usual.high, usual.low), (8.0, 1.0), "the strengths");
}

#[test]
fn deblock_is_the_same_on_the_gpu() {
    let mut settings = DeblockSettings::default();
    for strength in [25, 40, 60] {
        settings.strength = strength;
        for (sample, layout) in EACH_FORMAT {
            let clean = blocks(sample, layout).deblock(&settings).expect("valid");
            let tolerance = if sample == SampleFormat::F32 {
                1e-6
            } else {
                0.0
            };
            revontulet_testkit::check_gpu(&clean, tolerance);
        }
    }
}

const OPERATORS: [EdgeOperator; 7] = [
    EdgeOperator::Simple,
    EdgeOperator::Prewitt,
    EdgeOperator::Sobel,
    EdgeOperator::Scharr,
    EdgeOperator::Kroon,
    EdgeOperator::Kirsch,
    EdgeOperator::Fdog,
];

#[test]
fn edge_masks_are_the_same_on_the_gpu() {
    let mut settings = EdgeMaskSettings::default();
    for operator in OPERATORS {
        settings.operator = operator;
        settings.scale = 0.3;
        for (sample, layout) in [
            (SampleFormat::U8, PlaneLayout::Yuv420),
            (SampleFormat::F32, PlaneLayout::Yuv422),
        ] {
            let mask = blocks(sample, layout).edge_mask(&settings).expect("valid");
            let tolerance = if sample == SampleFormat::F32 {
                1e-4
            } else {
                1.0
            };
            revontulet_testkit::check_gpu(&mask, tolerance);
        }
    }
    settings.blur = 0.0;
    let mask = blocks(SampleFormat::U16, PlaneLayout::Grey).edge_mask(&settings);
    revontulet_testkit::check_gpu(&mask.expect("valid"), 1.0);
}

/// Both sides of a sharp edge are equally steep, so both stay.
#[test]
fn canny_does_not_leave_ties_to_rounding() {
    let clip = painted(SampleFormat::U8, PlaneLayout::Grey, (40, 20), |at| {
        if at.x < 20 { 33.0 } else { 211.0 }
    });
    let edges = clip.canny(&canny(&EdgeMaskSettings::default(), 8.0, 4.0));
    let edges = edges.expect("valid");
    revontulet_testkit::check_gpu(&edges, 0.0);
    for row in rows(&edges) {
        let columns: Vec<usize> = (0..40).filter(|&x| row[x] == 255).collect();
        assert_eq!(columns, [19, 20]);
    }
}

#[test]
fn canny_is_the_same_on_the_gpu() {
    // No slope is near one of the limits.
    for operator in [EdgeOperator::Prewitt, EdgeOperator::Fdog] {
        let mut settings = EdgeMaskSettings::default();
        settings.operator = operator;
        for (sample, layout) in EACH_FORMAT {
            let most = f32::from(sample.max_value().unwrap_or(1));
            let clip = painted(sample, layout, (61, 46), move |at| {
                let apart = (at.x * at.x + at.y * at.y) as f32;
                let value = if apart > 900.0 { 0.8 } else { 0.2 } * most;
                if most > 1.0 { value.floor() } else { value }
            });
            let edges = clip.canny(&canny(&settings, 20.0, 10.0)).expect("valid");
            revontulet_testkit::check_gpu(&edges, 0.0);
            let frame = revontulet_testkit::render_frame(&edges, 0).expect("it renders");
            let has_edge = match sample {
                SampleFormat::U8 => has_other_than(&frame, 0_u8),
                SampleFormat::F32 => has_other_than(&frame, 0.0_f32),
                _ => has_other_than(&frame, 0_u16),
            };
            assert!(has_edge, "{sample:?}");
        }
    }
}

fn has_other_than<T: Sample + PartialEq>(frame: &Frame, value: T) -> bool {
    let mut rows = frame.rows::<T>(0).expect("the format is right");
    rows.any(|row| row.iter().any(|sample| *sample != value))
}

#[test]
fn float_masks_end_at_white() {
    let clip = painted(SampleFormat::F32, PlaneLayout::Grey, (12, 8), |at| {
        if at.x < 6 { 0.0 } else { 1.0 }
    });
    let mut settings = EdgeMaskSettings::default();
    // Too little to blur anything.
    settings.blur = 1e-25;
    let mask = clip.edge_mask(&settings).expect("valid");
    revontulet_testkit::check_gpu(&mask, 0.0);
    let frame = revontulet_testkit::render_frame(&mask, 0).expect("the frame renders");
    for row in frame.rows::<f32>(0).expect("floats") {
        assert_eq!(row[4..8], [0.0, 1.0, 1.0, 0.0]);
    }
}

/// Made by the plain C++ code of Deblock and TCanny.
#[test]
fn results_are_those_of_the_originals() {
    let clip = painted(SampleFormat::U8, PlaneLayout::Grey, (22, 14), |at| {
        let block = (at.x / 4 * 5 + at.y / 4 * 3) % 9;
        let edge = if at.x + at.y > 24 { 70 } else { 0 };
        (60 + block + at.x * at.y % 2 + edge) as f32
    });
    let mut settings = DeblockSettings::default();
    settings.strength = 37;
    let clean = rows(&clip.clone().deblock(&settings).expect("valid"));
    let expected: [(usize, [u8; 22]); 3] = [
        (
            3,
            [
                61, 62, 62, 62, 65, 65, 65, 65, 63, 63, 63, 63, 63, 63, 63, 63, 64, 64, 64, 64, 66,
                66,
            ],
        ),
        (
            8,
            [
                65, 65, 65, 65, 65, 64, 65, 65, 66, 66, 65, 65, 64, 64, 63, 63, 68, 138, 136, 136,
                134, 134,
            ],
        ),
        (
            13,
            [
                61, 62, 63, 63, 64, 64, 64, 64, 63, 63, 62, 63, 136, 137, 136, 135, 134, 134, 135,
                135, 136, 136,
            ],
        ),
    ];
    for (y, row) in expected {
        assert_eq!(clean[y], row, "deblock, row {y}");
    }
    let mask = rows(&clip.edge_mask(&EdgeMaskSettings::default()).expect("valid"));
    let expected: [(usize, [u8; 22]); 2] = [
        (
            0,
            [
                0, 1, 2, 4, 3, 2, 1, 2, 3, 1, 1, 3, 3, 1, 1, 2, 2, 1, 2, 4, 3, 0,
            ],
        ),
        (
            8,
            [
                2, 1, 1, 1, 2, 3, 3, 2, 1, 1, 2, 4, 8, 18, 31, 45, 53, 52, 42, 29, 18, 13,
            ],
        ),
    ];
    for (y, row) in expected {
        assert_eq!(mask[y], row, "edge_mask, row {y}");
    }
}

#[test]
fn blocks_vanish_and_edges_stay() {
    // Steps of 4 between blocks, and one of 100.
    let paint = |at: Position| {
        let step = if at.x / 4 % 2 == 0 { 0 } else { 4 };
        (50 + step + if at.x >= 32 { 100 } else { 0 }) as f32
    };
    let clip = painted(SampleFormat::U8, PlaneLayout::Grey, (64, 16), paint);
    let mut settings = DeblockSettings::default();
    settings.strength = 35;
    let clean = rows(&clip.clone().deblock(&settings).expect("valid"));
    let steepest = |row: &[u8]| {
        let steps = row.windows(2).map(|pair| pair[0].abs_diff(pair[1]));
        steps.max().expect("a row has neighbours")
    };
    for row in &clean {
        assert!(steepest(&row[..32]) <= 2, "{row:?}");
        assert!(row[31].abs_diff(row[32]) > 90, "{row:?}");
    }
    settings.strength = 15;
    assert_eq!(
        rows(&clip.clone().deblock(&settings).expect("valid")),
        rows(&clip)
    );
}

#[test]
fn chroma_stays_if_asked() {
    let clip = blocks(SampleFormat::U8, PlaneLayout::Yuv420);
    let mut settings = DeblockSettings::default();
    settings.strength = 45;
    let chroma = |clip: &Clip| {
        let frame = revontulet_testkit::render_frame(clip, 0).expect("the frame renders");
        let rows = frame.rows::<u8>(1).expect("8 bits");
        rows.map(<[u8]>::to_vec).collect::<Vec<_>>()
    };
    let before = chroma(&clip);
    assert_ne!(
        chroma(&clip.clone().deblock(&settings).expect("valid")),
        before
    );
    settings.filters_chroma = false;
    assert_eq!(chroma(&clip.deblock(&settings).expect("valid")), before);
}

/// A bright line that fades out to the right, and a weak line of its own.
#[test]
fn canny_follows_edges_into_weak_parts() {
    let clip = painted(SampleFormat::U8, PlaneLayout::Grey, (60, 40), |at| {
        let fading = if at.y >= 10 { 100.0 - at.x as f32 } else { 0.0 };
        if at.y >= 30 { fading + 45.0 } else { fading }
    });
    let mut settings = EdgeMaskSettings::default();
    settings.blur = 0.0;
    settings.operator = EdgeOperator::Simple;
    let edges = rows(&clip.canny(&canny(&settings, 80.0, 30.0)).expect("valid"));
    let is_edge = |rows: &[Vec<u8>], x: usize| rows.iter().any(|row| row[x] == 255);
    for x in 1..59 {
        assert!(is_edge(&edges[8..12], x), "column {x} of the fading line");
        assert!(!is_edge(&edges[20..], x), "column {x} of the weak line");
    }
    for sample in edges.iter().flatten() {
        assert!([0, 255].contains(sample));
    }
}

#[test]
fn flat_pictures_have_no_edges() {
    let clip = painted(SampleFormat::U8, PlaneLayout::Grey, (20, 20), |_| 200.0);
    let settings = EdgeMaskSettings::default();
    for mask in [
        clip.clone().edge_mask(&settings),
        clip.canny(&canny(&settings, 8.0, 1.0)),
    ] {
        let rows = rows(&mask.expect("valid"));
        assert!(rows.iter().flatten().all(|sample| *sample == 0));
    }
}

#[test]
fn tiny_pictures_work() {
    let mut settings = EdgeMaskSettings::default();
    settings.operator = EdgeOperator::Fdog;
    let mut strong = DeblockSettings::default();
    strong.strength = 60;
    for size in [(1, 1), (2, 5), (5, 2), (6, 1), (9, 9)] {
        let clip = painted(SampleFormat::U8, PlaneLayout::Yuv420, size, |at| {
            (80 + 5 * at.x + 3 * at.y) as f32
        });
        let mask = clip.clone().edge_mask(&settings).expect("valid");
        revontulet_testkit::check_gpu(&mask, 1.0);
        let clean = clip.clone().deblock(&strong).expect("valid");
        revontulet_testkit::check_gpu(&clean, 0.0);
        let edges = clip.canny(&canny(&settings, 8.0, 1.0)).expect("valid");
        revontulet_testkit::render_frame(&edges, 0).expect("the frame renders");
    }
}

#[test]
fn settings_out_of_range_are_refused() {
    let clip = blocks(SampleFormat::U8, PlaneLayout::Yuv420);
    let mut settings = DeblockSettings::default();
    settings.strength = 61;
    assert!(clip.clone().deblock(&settings).is_err());
    let changes: [fn(&mut EdgeMaskSettings); 4] = [
        |settings| settings.blur = -1.0,
        |settings| settings.blur = 21.0,
        |settings| settings.scale = 0.0,
        |settings| settings.scale = f32::NAN,
    ];
    for (number, change) in changes.iter().enumerate() {
        let mut settings = EdgeMaskSettings::default();
        change(&mut settings);
        assert!(clip.clone().edge_mask(&settings).is_err(), "{number}");
        assert!(
            clip.clone().canny(&canny(&settings, 8.0, 1.0)).is_err(),
            "{number}"
        );
    }
    let mut settings = EdgeMaskSettings::default();
    for (high, low) in [
        (1.0, 8.0),
        (8.0, 0.0),
        (f32::INFINITY, 1.0),
        (8.0, f32::NAN),
    ] {
        assert!(
            clip.clone().canny(&canny(&settings, high, low)).is_err(),
            "{high} {low}"
        );
    }
    settings.operator = EdgeOperator::Kirsch;
    assert!(clip.canny(&canny(&settings, 8.0, 1.0)).is_err());
}

#[test]
fn interlaced_frames_are_refused() {
    let info = blocks(SampleFormat::U8, PlaneLayout::Yuv420).info().clone();
    let mut properties = FrameProperties::default();
    properties.field_order = FieldOrder::TopFirst;
    let clip = revontulet_testkit::painted_clip(info, properties, |_| 100.0);
    let settings = EdgeMaskSettings::default();
    for made in [
        clip.clone().deblock(&DeblockSettings::default()),
        clip.clone().edge_mask(&settings),
        clip.canny(&canny(&settings, 8.0, 1.0)),
    ] {
        let error = revontulet_testkit::render_frame(&made.expect("valid"), 0);
        let error = error.expect_err("the frame must fail").to_string();
        assert!(error.contains("interlaced"), "{error}");
    }
}

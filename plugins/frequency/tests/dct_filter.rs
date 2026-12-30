//! `dct_filter`, against numbers that the original's own C++ code gives, and on the GPU.

mod common;

use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;
use revontulet_frequency::DctFilterSettings;
use revontulet_frequency::FrequencyExt;
use revontulet_testkit::Position;

fn settings(factors: [f64; 8]) -> DctFilterSettings {
    let mut settings = DctFilterSettings::default();
    settings.factors = factors;
    settings
}

const WEAKER: [f64; 8] = [1.0, 1.0, 0.8, 0.6, 0.4, 0.2, 0.1, 0.0];
const NO_MEAN: [f64; 8] = [0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0];
const FEW: [f64; 8] = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.5];

/// Factors, the size of the clip, and the samples that the original makes.
type Case = ([f64; 8], (usize, usize), [f32; 6]);

/// The second size has blocks that go beyond the plane.
#[test]
fn floats_equal_the_original() {
    let cases: [Case; 6] = [
        (
            WEAKER,
            (40, 24),
            [58.843, 69.414, 116.514, 66.891, 98.109, 83.191],
        ),
        (
            WEAKER,
            (37, 21),
            [58.843, 69.414, 116.514, 103.912, 85.132, 100.832],
        ),
        (
            NO_MEAN,
            (40, 24),
            [-2.469, -31.781, 3.203, -23.172, -1.703, 25.547],
        ),
        (
            NO_MEAN,
            (37, 21),
            [-2.469, -31.781, 3.203, 48.031, 6.0, -17.469],
        ),
        (
            FEW,
            (40, 24),
            [88.897, 109.294, 110.301, 101.647, 89.263, 103.165],
        ),
        (
            FEW,
            (37, 21),
            [88.897, 109.294, 110.301, 105.725, 86.23, 106.153],
        ),
    ];
    for (factors, size, expected) in cases {
        let clip = common::clip(SampleFormat::F32, PlaneLayout::Grey, size, 5);
        let made = clip.dct_filter(&settings(factors)).expect("valid");
        let found = common::some_samples::<f32>(&made).map(|sample| sample * 255.0);
        for (found, expected) in found.iter().zip(expected) {
            let distance = (found - expected).abs();
            assert!(distance < 0.0005, "{factors:?}: {found} is not {expected}");
        }
        revontulet_testkit::check_gpu(&made, 2e-6);
    }
}

#[test]
fn whole_numbers_equal_the_original() {
    let cases: [([f64; 8], [f32; 6], [f32; 6]); 3] = [
        (
            WEAKER,
            [59.0, 69.0, 117.0, 104.0, 85.0, 101.0],
            [235.0, 278.0, 466.0, 416.0, 341.0, 403.0],
        ),
        (
            NO_MEAN,
            [0.0, 0.0, 3.0, 48.0, 6.0, 0.0],
            [0.0, 0.0, 13.0, 192.0, 24.0, 0.0],
        ),
        (
            FEW,
            [89.0, 109.0, 110.0, 106.0, 86.0, 106.0],
            [356.0, 437.0, 441.0, 423.0, 345.0, 425.0],
        ),
    ];
    for (factors, bytes, words) in cases {
        let made = |sample| {
            let clip = common::clip(sample, PlaneLayout::Grey, (37, 21), 5);
            clip.dct_filter(&settings(factors)).expect("valid")
        };
        let (narrow, wide) = (made(SampleFormat::U8), made(SampleFormat::U10));
        assert_eq!(common::some_samples::<u8>(&narrow)[..6], bytes);
        assert_eq!(common::some_samples::<u16>(&wide)[..6], words);
    }
}

#[test]
fn deep_whole_numbers_equal_the_original() {
    let samples = |sample| {
        let clip = common::clip(sample, PlaneLayout::Grey, (22, 13), 5);
        let made = clip.dct_filter(&settings(WEAKER)).expect("valid");
        common::some_samples::<u16>(&made)
    };
    let twelve_bits = [941.0, 1111.0, 1862.0, 1842.0, 1422.0, 1949.0];
    assert_eq!(samples(SampleFormat::U12)[..6], twelve_bits);
    let sixteen_bits = [15064.0, 17770.0, 29785.0, 29475.0, 22752.0, 31188.0];
    assert_eq!(samples(SampleFormat::U16)[..6], sixteen_bits);
}

/// A plane much smaller than a block.
#[test]
fn small_planes_equal_the_original() {
    let clip = common::clip(SampleFormat::U16, PlaneLayout::Grey, (3, 2), 1);
    let made = clip.dct_filter(&settings(WEAKER)).expect("valid");
    let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
    let rows: Vec<&[u16]> = frame.rows(0).expect("the right type").collect();
    assert_eq!(rows, [[15_346, 16_580, 18_070], [16_579, 18_051, 19_340]]);
    revontulet_testkit::check_gpu(&made, 1.0);
}

fn is_same<T: Sample + PartialEq>(before: &Frame, after: &Frame, plane: usize) -> bool {
    let before = before.rows::<T>(plane).expect("the right type");
    before.eq(after.rows::<T>(plane).expect("the right type"))
}

#[test]
fn all_formats_are_the_same_on_the_gpu() {
    for sample in [
        SampleFormat::U8,
        SampleFormat::U10,
        SampleFormat::U12,
        SampleFormat::U16,
        SampleFormat::F32,
    ] {
        for layout in [PlaneLayout::Yuv420, PlaneLayout::Yuv422, PlaneLayout::Rgb] {
            let clip = common::clip(sample, layout, (54, 38), 2);
            let mut settings = settings(WEAKER);
            settings.planes = [true, false, true];
            let made = clip.clone().dct_filter(&settings).expect("valid");
            // Halves can be rounded to either side.
            let is_float = sample == SampleFormat::F32;
            revontulet_testkit::check_gpu(&made, if is_float { 2e-6 } else { 1.0 });
            let render = |clip| revontulet_testkit::render_frame(clip, 1).expect("it renders");
            let (before, after) = (render(&clip), render(&made));
            let is_same = [0, 1, 2].map(|plane| match sample {
                SampleFormat::U8 => is_same::<u8>(&before, &after, plane),
                SampleFormat::F32 => is_same::<f32>(&before, &after, plane),
                _ => is_same::<u16>(&before, &after, plane),
            });
            assert_eq!(is_same, [false, true, false]);
        }
    }
}

/// With all factors at 1 nothing changes, in the smallest planes as well.
#[test]
fn no_change_by_default() {
    for size in [(1, 1), (3, 2), (8, 8), (9, 17)] {
        let clip = common::clip(SampleFormat::U8, PlaneLayout::Grey, size, 1);
        let made = clip.clone().dct_filter(&DctFilterSettings::default());
        let made = made.expect("valid");
        let render = |clip| revontulet_testkit::render_frame(clip, 0).expect("it renders");
        let difference = revontulet_testkit::first_difference(&render(&made), &render(&clip));
        assert_eq!(difference, None, "{size:?}");
        revontulet_testkit::check_gpu(&made, 0.0);
    }
}

/// Sharp edges without their highest frequencies go beyond the range.
#[test]
fn whole_numbers_stay_in_their_range() {
    let shape = FrameShape::new(SampleFormat::U10, PlaneLayout::Grey, 40, 24);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let paint = |at: Position| {
        if (at.x + at.y / 5) % 8 < 3 {
            0.0
        } else {
            1023.0
        }
    };
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    let made = clip.dct_filter(&settings(WEAKER)).expect("valid");
    let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
    let rows = frame.rows::<u16>(0).expect("the right type");
    assert_eq!(rows.flatten().copied().max(), Some(1023));
    revontulet_testkit::check_gpu(&made, 1.0);
}

#[test]
fn wrong_factors_and_interlaced_frames_are_refused() {
    let clip = common::clip(SampleFormat::U8, PlaneLayout::Grey, (16, 16), 1);
    for wrong in [-0.1, 1.1, f64::NAN] {
        let mut factors = WEAKER;
        factors[7] = wrong;
        let made = clip.clone().dct_filter(&settings(factors));
        let error = made.expect_err("the factor is out of range");
        let is_right = matches!(
            error,
            Error::InvalidArgument {
                argument: "factors",
                ..
            }
        );
        assert!(is_right, "{error}");
    }
    let mut interlaced = FrameProperties::default();
    interlaced.field_order = FieldOrder::BottomFirst;
    let clip = revontulet_testkit::painted_clip(clip.info().clone(), interlaced, common::noisy);
    let made = clip.dct_filter(&settings(WEAKER)).expect("valid");
    let error = revontulet_testkit::render_frame(&made, 0).expect_err("it is interlaced");
    assert!(error.to_string().contains("interlaced"), "{error}");
    revontulet_testkit::check_gpu_refuses(&made, 0, "interlaced");
}

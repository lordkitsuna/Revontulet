//! `sangnom`, against pictures that the original's own C++ code makes, and on the GPU.

mod common;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;
use revontulet_doubling::DoublingExt;
use revontulet_doubling::FilledRows;
use revontulet_doubling::KeptField;
use revontulet_doubling::SangnomSettings;
use revontulet_testkit::Position;

/// The rows that the original makes in 8 bits, with the bottom field anew.
#[rustfmt::skip]
const BYTES: [[u16; 32]; 12] = [
    [42, 41, 42, 47, 51, 50, 46, 50, 49, 48, 45, 50, 47, 49, 46, 49, 51, 44, 47, 44, 39, 107, 169, 160, 160, 160, 161, 160, 157, 160, 159, 157],
    [44, 47, 42, 42, 44, 51, 51, 48, 53, 50, 46, 49, 46, 45, 47, 45, 46, 44, 48, 49, 45, 38, 104, 162, 158, 158, 153, 165, 163, 162, 164, 163],
    [46, 52, 49, 48, 44, 45, 50, 51, 50, 51, 49, 44, 42, 53, 41, 47, 41, 43, 46, 46, 54, 49, 47, 48, 154, 153, 156, 157, 159, 158, 159, 155],
    [41, 49, 50, 46, 47, 53, 52, 45, 50, 51, 45, 52, 53, 50, 42, 47, 44, 41, 46, 50, 48, 46, 51, 52, 44, 100, 159, 152, 157, 161, 159, 157],
    [41, 46, 49, 42, 54, 44, 45, 42, 51, 54, 52, 45, 47, 47, 49, 46, 44, 46, 44, 47, 54, 54, 49, 49, 52, 42, 100, 162, 153, 155, 161, 163],
    [44, 47, 51, 46, 44, 54, 41, 48, 41, 44, 46, 49, 43, 47, 49, 46, 45, 47, 44, 46, 48, 46, 51, 49, 45, 46, 38, 77, 133, 157, 157, 161],
    [50, 50, 49, 47, 43, 45, 49, 47, 45, 45, 48, 45, 49, 51, 46, 47, 51, 49, 45, 47, 48, 46, 44, 46, 45, 46, 43, 45, 44, 106, 166, 162],
    [43, 47, 49, 46, 45, 51, 49, 45, 48, 46, 46, 49, 51, 48, 46, 52, 49, 45, 51, 47, 51, 48, 44, 45, 44, 47, 49, 44, 44, 42, 101, 154],
    [49, 51, 46, 47, 51, 49, 46, 46, 48, 46, 49, 52, 46, 47, 50, 47, 50, 46, 46, 44, 41, 41, 41, 42, 44, 47, 46, 47, 49, 47, 49, 49],
    [47, 46, 46, 51, 49, 45, 48, 45, 46, 48, 49, 45, 44, 48, 45, 50, 50, 45, 52, 54, 51, 42, 45, 44, 42, 48, 47, 41, 43, 40, 45, 46],
    [44, 46, 49, 47, 43, 49, 50, 42, 46, 47, 47, 46, 44, 46, 43, 52, 55, 53, 46, 51, 51, 45, 50, 46, 47, 46, 50, 48, 42, 50, 47, 52],
    [42, 48, 48, 44, 51, 53, 50, 42, 46, 45, 55, 43, 43, 55, 45, 47, 43, 52, 55, 53, 46, 50, 50, 44, 50, 52, 47, 55, 41, 55, 48, 52],
];

/// The same in 16 bits, with the top field anew and a strength of 5.
#[rustfmt::skip]
const WORDS: [[u16; 32]; 12] = [
    [10752, 12288, 12544, 11520, 13568, 14080, 13568, 11520, 12544, 12288, 10752, 12288, 12288, 11264, 13056, 13568, 12800, 10496, 11520, 11008, 13568, 38912, 38912, 41728, 39168, 39424, 38656, 40704, 41472, 40960, 38912, 40192],
    [11376, 12848, 10496, 10624, 12928, 11776, 11648, 12064, 12368, 11488, 11232, 12192, 13248, 12224, 12800, 11648, 13440, 13824, 12288, 12416, 13440, 24960, 25344, 40576, 40576, 39168, 39472, 40144, 40800, 39248, 40208, 40192],
    [11520, 12416, 13824, 11776, 12800, 10368, 10880, 11664, 10240, 11584, 11008, 11440, 13056, 13440, 12160, 13952, 12592, 13056, 12800, 13824, 13440, 11520, 12672, 26624, 41600, 38912, 39040, 40320, 40064, 40432, 41152, 40800],
    [13824, 12672, 12800, 13824, 13504, 12736, 13184, 11520, 12416, 12032, 10368, 11648, 11648, 10368, 12032, 12112, 11952, 13184, 11776, 13440, 13824, 12800, 12544, 13312, 26880, 39040, 40064, 39936, 40448, 41984, 42112, 40960],
    [13184, 13184, 12032, 13952, 12288, 11392, 13568, 12672, 12288, 10496, 11520, 11392, 12544, 12256, 11552, 11136, 13184, 11648, 11136, 13568, 12544, 12416, 10880, 12416, 12672, 25600, 27520, 40064, 39296, 41600, 40448, 40064],
    [11904, 11264, 11776, 12672, 12624, 13952, 10624, 13952, 12288, 13440, 12096, 12032, 13568, 11776, 12448, 13408, 13568, 10752, 11008, 12160, 11904, 12544, 11904, 12032, 13056, 12800, 13312, 26624, 38656, 41728, 39296, 39680],
    [11520, 11264, 12176, 10992, 10992, 12112, 12400, 13264, 11504, 11904, 11520, 13184, 13440, 12416, 12288, 12448, 12288, 10368, 11392, 11136, 11776, 13184, 13312, 12160, 11776, 12416, 11520, 13696, 24448, 40320, 40832, 39808],
    [13568, 11776, 12992, 12928, 11312, 10832, 11040, 12496, 13440, 13056, 12416, 12672, 13824, 13568, 12032, 11392, 11520, 10368, 12288, 12800, 12160, 12160, 13056, 12800, 11136, 12416, 12416, 13312, 10752, 25216, 26624, 40448],
    [13264, 12160, 12032, 12928, 12288, 10624, 11648, 11392, 11824, 13696, 13824, 12672, 12416, 13056, 12288, 12544, 11056, 10752, 11248, 12928, 13008, 12528, 12352, 12528, 13056, 13056, 13824, 13440, 11648, 12800, 12928, 27648],
    [13568, 13440, 11776, 11136, 11568, 11392, 12560, 13120, 12416, 12672, 13568, 13312, 12464, 13056, 11008, 13408, 12464, 12096, 11056, 11136, 12304, 11504, 12160, 12096, 12272, 12160, 13696, 11904, 13056, 12928, 13824, 13184],
    [12160, 12800, 12288, 12416, 11056, 10816, 11376, 13120, 13328, 12160, 13824, 12288, 11520, 13696, 12800, 12416, 10624, 14208, 12032, 12800, 12288, 12432, 11184, 11072, 12080, 12416, 13264, 10880, 12800, 11392, 13056, 13184],
    [11776, 11776, 11376, 13200, 12336, 12176, 11136, 11104, 12416, 11920, 12928, 12160, 14208, 10752, 10368, 12928, 14208, 14208, 12800, 12288, 10496, 12416, 12096, 11984, 11040, 11392, 12816, 12544, 11824, 12544, 12544, 13472],
];

/// The same in 10 bits.
#[rustfmt::skip]
const TEN_BITS: [[u16; 32]; 12] = [
    [168, 192, 196, 180, 212, 220, 212, 180, 196, 192, 168, 192, 192, 176, 204, 212, 200, 164, 180, 172, 212, 608, 608, 652, 612, 616, 604, 636, 648, 640, 608, 628],
    [178, 201, 189, 166, 202, 184, 182, 189, 193, 179, 176, 191, 207, 191, 200, 182, 210, 216, 192, 194, 210, 390, 396, 634, 634, 612, 617, 627, 637, 613, 628, 628],
    [180, 194, 216, 184, 200, 162, 170, 182, 160, 181, 172, 179, 204, 210, 190, 218, 197, 204, 200, 216, 210, 180, 198, 416, 650, 608, 610, 630, 643, 632, 643, 638],
    [216, 220, 200, 216, 211, 199, 190, 180, 194, 188, 162, 182, 182, 162, 188, 189, 187, 189, 184, 210, 216, 200, 196, 208, 420, 610, 626, 624, 632, 656, 658, 640],
    [190, 206, 188, 218, 192, 178, 218, 198, 192, 164, 218, 195, 196, 191, 181, 178, 206, 182, 174, 212, 196, 194, 170, 194, 198, 400, 430, 626, 614, 650, 632, 626],
    [186, 176, 180, 198, 197, 218, 166, 202, 192, 214, 189, 188, 212, 184, 194, 210, 212, 168, 172, 190, 186, 196, 186, 188, 204, 200, 208, 416, 604, 652, 614, 620],
    [180, 176, 190, 172, 172, 189, 194, 207, 180, 186, 193, 206, 210, 194, 201, 194, 192, 162, 178, 174, 184, 206, 208, 190, 184, 194, 180, 214, 382, 630, 638, 622],
    [209, 197, 203, 202, 177, 169, 173, 195, 210, 204, 194, 198, 216, 212, 184, 178, 180, 162, 192, 201, 190, 190, 204, 200, 174, 194, 194, 208, 168, 394, 416, 632],
    [207, 190, 188, 202, 193, 166, 182, 188, 185, 214, 216, 198, 190, 204, 210, 195, 173, 168, 176, 202, 203, 196, 193, 196, 204, 204, 216, 210, 182, 200, 202, 432],
    [212, 210, 184, 174, 181, 178, 196, 205, 194, 198, 212, 208, 195, 187, 172, 210, 195, 189, 173, 174, 192, 180, 190, 189, 192, 190, 214, 186, 204, 202, 216, 206],
    [190, 200, 192, 194, 173, 169, 178, 205, 208, 202, 200, 192, 180, 214, 200, 194, 166, 222, 188, 200, 192, 194, 175, 173, 189, 194, 207, 170, 200, 178, 204, 206],
    [184, 184, 178, 206, 193, 190, 174, 173, 194, 186, 202, 190, 222, 168, 162, 202, 222, 222, 200, 192, 164, 194, 189, 187, 173, 178, 200, 196, 185, 196, 196, 211],
];

/// The same in floats, times 255.
#[rustfmt::skip]
const FLOATS: [[f32; 32]; 12] = [
    [42.0, 48.0, 49.0, 45.0, 53.0, 55.0, 53.0, 45.0, 49.0, 48.0, 42.0, 48.0, 48.0, 44.0, 51.0, 53.0, 50.0, 41.0, 45.0, 43.0, 53.0, 152.0, 152.0, 163.0, 153.0, 154.0, 151.0, 159.0, 162.0, 160.0, 152.0, 157.0],
    [44.44, 50.19, 41.0, 41.5, 50.5, 46.0, 45.5, 47.12, 48.31, 44.88, 43.88, 47.62, 51.75, 47.75, 50.0, 45.5, 52.5, 54.0, 48.0, 48.5, 52.5, 97.5, 99.0, 158.5, 158.5, 153.0, 154.19, 156.81, 159.38, 153.31, 157.06, 157.0],
    [45.0, 48.5, 54.0, 46.0, 50.0, 40.5, 42.5, 45.56, 40.0, 45.25, 43.0, 44.69, 51.0, 52.5, 47.5, 54.5, 49.19, 51.0, 50.0, 54.0, 52.5, 45.0, 49.5, 104.0, 162.5, 152.0, 152.5, 157.5, 156.5, 157.94, 160.75, 159.38],
    [54.0, 49.5, 50.0, 54.0, 52.75, 49.75, 51.5, 45.0, 48.5, 47.0, 40.5, 45.5, 45.5, 40.5, 47.0, 47.31, 46.69, 51.5, 46.0, 52.5, 54.0, 50.0, 49.0, 52.0, 105.0, 152.5, 156.5, 156.0, 158.0, 164.0, 164.5, 160.0],
    [51.5, 51.5, 47.0, 54.5, 48.0, 44.5, 53.0, 49.5, 48.0, 41.0, 45.0, 44.5, 49.0, 47.88, 45.12, 43.5, 51.5, 45.5, 43.5, 53.0, 49.0, 48.5, 42.5, 48.5, 49.5, 100.0, 107.5, 156.5, 153.5, 162.5, 158.0, 156.5],
    [46.5, 44.0, 46.0, 49.5, 49.31, 54.5, 41.5, 54.5, 48.0, 52.5, 47.25, 47.0, 53.0, 46.0, 48.62, 52.38, 53.0, 42.0, 43.0, 47.5, 46.5, 49.0, 46.5, 47.0, 51.0, 50.0, 52.0, 104.0, 151.0, 163.0, 153.5, 155.0],
    [45.0, 44.0, 47.56, 42.94, 42.94, 47.31, 48.44, 51.81, 44.94, 50.5, 45.0, 51.5, 52.5, 48.5, 48.0, 48.62, 48.0, 40.5, 44.5, 43.5, 46.0, 51.5, 52.0, 47.5, 46.0, 48.5, 45.0, 53.5, 95.5, 157.5, 159.5, 155.5],
    [53.0, 46.0, 50.75, 50.5, 44.19, 42.31, 43.12, 48.81, 52.5, 51.0, 48.5, 49.5, 54.0, 53.0, 47.0, 44.5, 45.0, 40.5, 48.0, 50.0, 47.5, 47.5, 51.0, 50.0, 43.5, 48.5, 48.5, 52.0, 42.0, 98.5, 104.0, 158.0],
    [51.81, 47.5, 47.0, 50.5, 48.0, 41.5, 45.5, 44.5, 46.19, 53.5, 54.0, 49.5, 48.5, 51.0, 48.0, 49.0, 43.19, 42.0, 43.94, 50.5, 50.81, 48.94, 48.25, 48.94, 51.0, 51.0, 54.0, 52.5, 45.5, 50.0, 50.5, 108.0],
    [53.0, 52.5, 46.0, 43.5, 45.19, 44.5, 49.06, 51.25, 48.5, 49.5, 53.0, 52.0, 48.69, 51.0, 43.0, 52.38, 48.69, 47.25, 43.19, 43.5, 48.06, 44.94, 47.5, 47.25, 47.94, 47.5, 53.5, 46.5, 51.0, 50.5, 54.0, 51.5],
    [47.5, 50.0, 48.0, 48.5, 43.19, 42.25, 44.44, 51.25, 52.06, 47.5, 54.0, 48.0, 45.0, 53.5, 50.0, 48.5, 41.5, 55.5, 47.0, 50.0, 48.0, 48.56, 43.69, 43.25, 47.19, 48.5, 51.81, 42.5, 50.0, 44.5, 51.0, 51.5],
    [46.0, 46.0, 44.44, 51.56, 48.19, 47.56, 43.5, 43.38, 48.5, 46.56, 50.5, 47.5, 55.5, 42.0, 40.5, 50.5, 55.5, 55.5, 50.0, 48.0, 41.0, 48.5, 47.25, 46.81, 43.12, 44.5, 50.06, 49.0, 46.19, 49.0, 49.0, 52.62],
];

/// Keeps one field in all planes, and makes the other one.
fn replaced(kept: KeptField) -> FilledRows {
    FilledRows::replaced(kept, [true; 3])
}

fn settings(threshold: [f32; 3]) -> SangnomSettings {
    let mut settings = SangnomSettings::default();
    settings.threshold = threshold;
    settings
}

/// How many of the samples that the filter makes equal the original's.
fn equal_samples<T: Sample + Into<u16>>(
    sample: SampleFormat,
    kept: KeptField,
    strength: f32,
    expected: &[[u16; 32]; 12],
) -> usize {
    let properties = FrameProperties::default();
    let clip = common::clip(sample, PlaneLayout::Grey, (32, 24), properties);
    let made = clip
        .sangnom(replaced(kept), &settings([strength; 3]))
        .expect("valid");
    let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
    let rows = frame.rows::<T>(0).expect("the right type");
    let missing = rows.skip(usize::from(kept == KeptField::Top)).step_by(2);
    let pairs = missing.flatten().zip(expected.as_flattened());
    pairs
        .filter(|&(&found, &expected)| found.into() == expected)
        .count()
}

/// Not all of the 384 samples are equal: differences are smoothed over fewer rows, and rounded
/// less often. Then another direction can be the best by a hair.
#[test]
fn nearly_all_samples_equal_the_original() {
    let bytes = equal_samples::<u8>(SampleFormat::U8, KeptField::Top, 48.0, &BYTES);
    assert!(bytes >= 355, "only {bytes}");
    let words = equal_samples::<u16>(SampleFormat::U16, KeptField::Bottom, 5.0, &WORDS);
    assert!(words >= 380, "only {words}");
    let ten_bits = equal_samples::<u16>(SampleFormat::U10, KeptField::Bottom, 5.0, &TEN_BITS);
    assert!(ten_bits >= 380, "only {ten_bits}");
}

#[test]
fn nearly_all_floats_equal_the_original() {
    let properties = FrameProperties::default();
    let clip = common::clip(SampleFormat::F32, PlaneLayout::Grey, (32, 24), properties);
    let made = clip
        .sangnom(replaced(KeptField::Bottom), &settings([5.0; 3]))
        .expect("valid");
    let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
    let missing = frame.rows::<f32>(0).expect("the right type").step_by(2);
    let pairs = missing.flatten().zip(FLOATS.as_flattened());
    let near = pairs.filter(|&(found, expected)| (found * 255.0 - expected).abs() < 0.01);
    let near = near.count();
    assert!(near >= 380, "only {near}");
}

/// The directions are chosen with whole numbers, so nothing may differ.
#[test]
fn all_formats_are_the_same_on_the_gpu() {
    // At the same time, as each waits for its shaders.
    std::thread::scope(|scope| {
        for (sample, layout) in [
            (SampleFormat::U8, PlaneLayout::Yuv420),
            (SampleFormat::U10, PlaneLayout::Yuv422),
            (SampleFormat::U12, PlaneLayout::Grey),
            (SampleFormat::U16, PlaneLayout::Rgb),
            (SampleFormat::F32, PlaneLayout::Yuv444),
        ] {
            scope.spawn(move || {
                let clip = common::clip(sample, layout, (46, 36), FrameProperties::default());
                for (kept, strength) in [
                    (KeptField::Top, [48.0, 5.0, 128.0]),
                    (KeptField::Bottom, [0.0; 3]),
                ] {
                    let made = clip
                        .clone()
                        .sangnom(replaced(kept), &settings(strength))
                        .expect("valid");
                    let is_float = sample == SampleFormat::F32;
                    revontulet_testkit::check_gpu(&made, if is_float { 1e-6 } else { 0.0 });
                }
            });
        }
    });
}

/// Black beside white. Points between samples would be below 0 there, which the original turns
/// into white.
#[test]
fn strong_contrast_stays_in_the_range() {
    let shape = FrameShape::new(SampleFormat::U10, PlaneLayout::Grey, 40, 32);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let paint = |at: Position| {
        if (at.x * 2 + at.y) % 14 < 3 {
            1023.0
        } else {
            0.0
        }
    };
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    let made = clip
        .sangnom(replaced(KeptField::Top), &settings([128.0; 3]))
        .expect("valid");
    let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
    let rows: Vec<&[u16]> = frame.rows(0).expect("the right type").collect();
    for near in rows.windows(3).step_by(2) {
        for (x, &made) in near[1].iter().enumerate() {
            // Directions reach three samples to each side.
            let around = x.saturating_sub(3)..(x + 4).min(40);
            let is_black = near[0][around.clone()].iter().chain(&near[2][around]);
            let is_white = is_black.clone().all(|&sample| sample == 1023);
            let is_black = is_black.copied().all(|sample| sample == 0);
            assert!(made <= 1023 && (!is_black || made == 0) && (!is_white || made == 1023));
        }
    }
    revontulet_testkit::check_gpu(&made, 0.0);
}

/// Each strength belongs to its plane.
#[test]
fn without_strength_edges_are_the_mean_of_two_rows() {
    let clip: Clip = common::clip(
        SampleFormat::U8,
        PlaneLayout::Rgb,
        (32, 24),
        FrameProperties::default(),
    );
    let settings = settings([48.0, 0.0, 48.0]);
    let made = clip
        .sangnom(replaced(KeptField::Top), &settings)
        .expect("valid");
    let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
    let plain = [0, 1, 2].map(|plane| {
        let rows: Vec<&[u8]> = frame.rows(plane).expect("the right type").collect();
        let is_mean = |rows: &[&[u8]]| {
            let mut near = rows[0].iter().zip(rows[2]);
            rows[1].iter().all(|&made| {
                let (&above, &below) = near.next().expect("rows are as long");
                u16::from(made) == (u16::from(above) + u16::from(below)).div_ceil(2)
            })
        };
        rows.windows(3)
            .step_by(2)
            .filter(|rows| is_mean(rows))
            .count()
    });
    // Where nothing differs in a direction, that one is still taken.
    assert!(plain[1] > 5 && plain[0] == 0 && plain[2] == 0, "{plain:?}");
}

#[test]
fn wrong_strengths_are_refused() {
    let properties = FrameProperties::default();
    let clip = common::clip(SampleFormat::U8, PlaneLayout::Grey, (8, 8), properties);
    for wrong in [-1.0, 128.5, f32::NAN] {
        let mut settings = SangnomSettings::default();
        settings.threshold[2] = wrong;
        let error = clip
            .clone()
            .sangnom(replaced(KeptField::Top), &settings)
            .expect_err("out of range");
        let is_right = matches!(
            &error,
            Error::InvalidArgument { argument, .. } if argument == "threshold"
        );
        assert!(is_right, "{error}");
    }
}

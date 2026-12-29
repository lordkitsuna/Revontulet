//! The sharpening filters, seen from outside.

use revontulet_api::ChromaLocation;
use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_sharpen::SharpenExt;
use revontulet_sharpen::WarpBlur;
use revontulet_sharpen::WarpChroma;
use revontulet_sharpen::WarpSharpSettings;
use revontulet_testkit::Position;

fn at_location(location: ChromaLocation) -> FrameProperties {
    let mut properties = FrameProperties::default();
    properties.colour.chroma_location = location;
    properties
}

fn painted(
    shape: FrameShape,
    properties: FrameProperties,
    paint: impl Fn(Position) -> f32 + Send + Sync + 'static,
) -> Clip {
    let info = ClipInfo::try_new(shape, 2).expect("a valid clip");
    revontulet_testkit::painted_clip(info, properties, paint)
}

/// Slanted stripes with noise.
fn stripes(sample: SampleFormat, layout: PlaneLayout, properties: FrameProperties) -> Clip {
    let most = f32::from(sample.max_value().unwrap_or(1));
    let shape = FrameShape::new(sample, layout, 45, 34);
    painted(shape, properties, move |at| {
        let mut state = (at.frame * 7919 + at.plane * 104_729 + at.y * 1_299_709 + at.x) as u32;
        for shift in [15, 13] {
            state = (state ^ state >> shift).wrapping_mul(0x2c1b_3c6d);
        }
        let is_bright = (at.x + at.y / 3 + 4 * at.plane) / 7 % 2 == 0;
        let level = if is_bright { 0.8 } else { 0.1 };
        let value = (level + ((state >> 16) % 64) as f32 / 400.0) * most;
        if most > 1.0 { value.floor() } else { value }
    })
}

/// The first plane of an 8-bit frame.
fn rows(clip: &Clip) -> Vec<Vec<u8>> {
    let frame: Frame = revontulet_testkit::render_frame(clip, 0).expect("the frame renders");
    let rows = frame.rows::<u8>(0).expect("the plane is in 8 bits");
    rows.map(<[u8]>::to_vec).collect()
}

const EACH_FORMAT: [(SampleFormat, PlaneLayout); 4] = [
    (SampleFormat::U8, PlaneLayout::Yuv420),
    (SampleFormat::U10, PlaneLayout::Yuv422),
    (SampleFormat::U16, PlaneLayout::Yuv444),
    (SampleFormat::F32, PlaneLayout::Yuv420),
];

fn check_warp(settings: &WarpSharpSettings, location: ChromaLocation) {
    for (sample, layout) in EACH_FORMAT {
        let clip = stripes(sample, layout, at_location(location));
        let warped = clip.warp_sharp(settings).expect("the settings are valid");
        // Integers are exact.
        let tolerance = if sample == SampleFormat::F32 {
            1e-4
        } else {
            0.0
        };
        revontulet_testkit::check_gpu(&warped, tolerance);
    }
}

#[test]
fn contrast_adaptive_does_the_same_on_the_gpu() {
    for (sample, tolerance) in [
        (SampleFormat::U8, 1.0),
        (SampleFormat::U10, 1.0),
        (SampleFormat::U16, 1.0),
        (SampleFormat::F32, 1e-5),
    ] {
        for layout in [PlaneLayout::Yuv420, PlaneLayout::Rgb] {
            let clip = stripes(sample, layout, FrameProperties::default());
            let sharp = clip.contrast_adaptive_sharpen(0.7);
            revontulet_testkit::check_gpu(&sharp.expect("a valid strength"), tolerance);
        }
    }
}

#[test]
fn warp_sharp_does_the_same_on_the_gpu() {
    check_warp(&WarpSharpSettings::default(), ChromaLocation::Left);
}

#[test]
fn warp_sharp_with_other_settings_does_the_same_on_the_gpu() {
    let mut settings = WarpSharpSettings::default();
    settings.blur = WarpBlur::Narrow;
    settings.blur_passes = 3;
    settings.chroma = WarpChroma::OwnEdges;
    settings.depth = -90;
    settings.chroma_depth = 127;
    check_warp(&settings, ChromaLocation::Unspecified);
    settings.blur_passes = 0;
    settings.depth = 127;
    settings.threshold = 255;
    check_warp(&settings, ChromaLocation::Unspecified);
}

#[test]
fn chroma_locations_do_the_same_on_the_gpu() {
    let mut settings = WarpSharpSettings::default();
    settings.depth = 0;
    settings.blur_passes = 1;
    for location in [
        ChromaLocation::Center,
        ChromaLocation::TopLeft,
        ChromaLocation::Top,
        ChromaLocation::BottomLeft,
        ChromaLocation::Bottom,
    ] {
        check_warp(&settings, location);
    }
}

/// Made by the plain C++ code of the originals.
#[test]
fn results_are_those_of_the_originals() {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 16, 14);
    let clip = painted(shape, FrameProperties::default(), |at| {
        ((at.x * at.x * 7 + at.y * 31 + at.x * at.y * 3) % 200) as f32
    });
    let mut settings = WarpSharpSettings::default();
    settings.depth = 100;
    let warped = rows(&clip.clone().warp_sharp(&settings).expect("valid"));
    let expected: [(usize, [u8; 16]); 3] = [
        (
            0,
            [
                0, 7, 42, 101, 161, 175, 52, 72, 127, 167, 100, 47, 8, 183, 172, 175,
            ],
        ),
        (
            6,
            [
                186, 11, 50, 103, 106, 51, 72, 55, 178, 115, 66, 31, 10, 3, 10, 31,
            ],
        ),
        (
            13,
            [
                4, 49, 109, 183, 71, 173, 89, 20, 163, 121, 93, 79, 78, 92, 120, 162,
            ],
        ),
    ];
    for (y, row) in expected {
        assert_eq!(warped[y], row, "warp_sharp, row {y}");
    }
    let sharp = rows(&clip.contrast_adaptive_sharpen(0.5).expect("valid"));
    let expected: [(usize, [u8; 16]); 3] = [
        (
            0,
            [
                0, 7, 25, 58, 106, 194, 36, 148, 31, 187, 93, 43, 0, 193, 186, 191,
            ],
        ),
        (
            6,
            [
                200, 0, 50, 102, 179, 47, 154, 52, 191, 114, 66, 26, 7, 0, 7, 27,
            ],
        ),
        (
            13,
            [
                0, 50, 112, 199, 65, 191, 92, 0, 174, 128, 98, 84, 84, 98, 128, 182,
            ],
        ),
    ];
    for (y, row) in expected {
        assert_eq!(sharp[y], row, "contrast_adaptive_sharpen, row {y}");
    }
}

/// A soft edge from 50 to 200 over 8 samples.
fn soft_edge() -> Clip {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 64, 32);
    painted(shape, FrameProperties::default(), |at| {
        50.0 + 150.0 * ((at.x as f32 - 28.0) / 8.0).clamp(0.0, 1.0)
    })
}

/// The most that two neighbours in a row differ.
fn steepest(row: &[u8]) -> u8 {
    let steps = row.windows(2).map(|pair| pair[0].abs_diff(pair[1]));
    steps.max().expect("a row has neighbours")
}

#[test]
fn edges_get_steeper_without_halos() {
    let clip = soft_edge();
    let before = rows(&clip);
    let mut settings = WarpSharpSettings::default();
    let after = rows(&clip.clone().warp_sharp(&settings).expect("valid"));
    assert!(steepest(&after[16]) > steepest(&before[16]), "{after:?}");
    for sample in after.iter().flatten() {
        assert!((50..=200).contains(sample), "a halo: {sample}");
    }
    settings.depth = 0;
    assert_eq!(rows(&clip.warp_sharp(&settings).expect("valid")), before);
}

#[test]
fn flat_and_black_pictures_stay() {
    for value in [0.0, 100.0, 255.0] {
        let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 9, 9);
        let clip = painted(shape, FrameProperties::default(), move |_| value);
        for sharp in [
            clip.clone().contrast_adaptive_sharpen(1.0),
            clip.clone().warp_sharp(&WarpSharpSettings::default()),
        ] {
            assert_eq!(rows(&sharp.expect("valid")), rows(&clip), "{value}");
        }
    }
}

/// All reaches are longer than these pictures.
#[test]
fn tiny_pictures_work() {
    for (layout, width, height) in [
        (PlaneLayout::Grey, 1, 1),
        (PlaneLayout::Grey, 2, 3),
        (PlaneLayout::Grey, 5, 1),
        (PlaneLayout::Grey, 1, 9),
        (PlaneLayout::Yuv420, 2, 2),
        (PlaneLayout::Yuv422, 2, 1),
    ] {
        let shape = FrameShape::new(SampleFormat::U8, layout, width, height);
        let paint = |at: Position| (40 * at.x + 25 * at.y) as f32;
        let clip = painted(shape, at_location(ChromaLocation::Left), paint);
        let warped = clip.clone().warp_sharp(&WarpSharpSettings::default());
        revontulet_testkit::check_gpu(&warped.expect("valid"), 0.0);
        let sharp = clip.contrast_adaptive_sharpen(1.0);
        revontulet_testkit::check_gpu(&sharp.expect("valid"), 1.0);
    }
}

#[test]
fn what_makes_no_sense_is_refused() {
    let clip = |layout| stripes(SampleFormat::U8, layout, FrameProperties::default());
    let mut settings = WarpSharpSettings::default();
    let is_refused = |clip: Result<Clip>| clip.is_err();
    assert!(is_refused(clip(PlaneLayout::Rgb).warp_sharp(&settings)));
    settings.blur_passes = 33;
    assert!(is_refused(clip(PlaneLayout::Grey).warp_sharp(&settings)));
    for sharpness in [-0.1, 1.1, f32::NAN] {
        let sharp = clip(PlaneLayout::Grey).contrast_adaptive_sharpen(sharpness);
        assert!(is_refused(sharp), "{sharpness}");
    }
}

#[test]
fn frames_that_say_too_little_or_are_interlaced_are_refused() {
    let settings = WarpSharpSettings::default();
    let reason = |clip: Result<Clip>| {
        let clip = clip.expect("the settings are valid");
        let error = revontulet_testkit::render_frame(&clip, 0).expect_err("the frame must fail");
        error.to_string()
    };
    let (sample, layout) = (SampleFormat::U8, PlaneLayout::Yuv420);
    let unknown = stripes(sample, layout, FrameProperties::default());
    assert!(reason(unknown.warp_sharp(&settings)).contains("chroma location"));
    let mut properties = at_location(ChromaLocation::Left);
    properties.field_order = FieldOrder::BottomFirst;
    let interlaced = stripes(sample, layout, properties);
    assert!(reason(interlaced.clone().warp_sharp(&settings)).contains("interlaced"));
    assert!(reason(interlaced.contrast_adaptive_sharpen(0.5)).contains("interlaced"));
}

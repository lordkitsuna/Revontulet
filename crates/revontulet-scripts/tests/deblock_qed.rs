//! `deblock_qed`, against vs-jetpack's results in `data`.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_filters::FiltersExt;
use revontulet_scripts::DeblockQedSettings;
use revontulet_scripts::DeblockedColours;
use revontulet_scripts::ScriptsExt;

const WIDTH: usize = 96;
const HEIGHT: usize = 64;

/// Where each plane starts in the data, in 4:2:0.
const STARTS: [usize; 4] = [
    0,
    WIDTH * HEIGHT,
    WIDTH * HEIGHT * 5 / 4,
    WIDTH * HEIGHT * 3 / 2,
];

/// A noisy picture with blocks of 8x8 samples, whose frequencies are stored in large steps.
const BLOCKY: &[u8] = include_bytes!("data/qed_src.u8");

/// The picture in 4:2:0, or its brightness in all planes.
fn blocky(sample: SampleFormat, layout: PlaneLayout) -> Clip {
    let scale = match sample {
        SampleFormat::F32 => 0.998 / 255.0,
        SampleFormat::U16 => 256.0,
        SampleFormat::U10 => 4.0,
        _ => 1.0,
    };
    let shape = FrameShape::new(sample, layout, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    revontulet_testkit::painted_clip(info, FrameProperties::default(), move |at| {
        let is_small = layout == PlaneLayout::Yuv420 && at.plane > 0;
        let (start, width) = if is_small {
            (STARTS[at.plane], WIDTH / 2)
        } else {
            (0, WIDTH)
        };
        // Floats have U and V around 0.
        let has_offset = sample == SampleFormat::F32 && is_small;
        let offset = if has_offset { 128.0 / 255.0 } else { 0.0 };
        f32::from(BLOCKY[start + at.y * width + at.x]) * scale - offset
    })
}

/// The samples of a plane in steps of 8-bit video.
fn steps(clip: &Clip, plane: usize) -> Vec<f32> {
    let frame = revontulet_testkit::render_frame(clip, 0).expect("it renders");
    match clip.info().sample {
        SampleFormat::F32 => {
            let rows = frame.rows::<f32>(plane).expect("floats");
            rows.flatten().map(|sample| sample * 255.0).collect()
        }
        sample @ (SampleFormat::U10 | SampleFormat::U16) => {
            let rows = frame.rows::<u16>(plane).expect("more than 8 bits");
            let scale = if sample == SampleFormat::U10 {
                4.0
            } else {
                256.0
            };
            let samples = rows.flatten();
            samples.map(|&sample| f32::from(sample) / scale).collect()
        }
        _ => {
            let rows = frame.rows::<u8>(plane).expect("8 bits");
            rows.flatten().map(|&sample| f32::from(sample)).collect()
        }
    }
}

/// How far samples are apart, at most and on average.
fn differences(found: &[f32], expected: &[f32]) -> [f32; 2] {
    assert_eq!(found.len(), expected.len(), "both have the same size");
    let all = found
        .iter()
        .zip(expected)
        .map(|(one, other)| (one - other).abs());
    let (mut most, mut sum) = (0.0_f32, 0.0);
    for difference in all {
        most = most.max(difference);
        sum += difference;
    }
    [most, sum / found.len() as f32]
}

fn strong() -> DeblockQedSettings {
    let mut settings = DeblockQedSettings::default();
    settings.borders.strength = 35;
    settings.borders.alpha_offset = 3;
    settings.borders.beta_offset = 0;
    settings.insides.strength = 45;
    settings.insides.alpha_offset = -2;
    settings.insides.beta_offset = 4;
    settings
}

fn with_colours(colours: DeblockedColours) -> DeblockQedSettings {
    let mut settings = DeblockQedSettings::default();
    settings.colours = colours;
    settings
}

#[test]
fn it_matches_the_original_in_16_bits() {
    let cases: [(DeblockQedSettings, &[u8]); 2] = [
        (
            DeblockQedSettings::default(),
            include_bytes!("data/qed_default.u16"),
        ),
        (strong(), include_bytes!("data/qed_strong.u16")),
    ];
    let clip = blocky(SampleFormat::U16, PlaneLayout::Yuv420);
    for (settings, expected) in cases {
        let made = clip.clone().deblock_qed(&settings).expect("valid settings");
        let (expected, _) = expected.as_chunks::<2>();
        let expected: Vec<f32> = expected
            .iter()
            .map(|&bytes| f32::from(u16::from_le_bytes(bytes)) / 256.0)
            .collect();
        for plane in 0..3 {
            let expected = &expected[STARTS[plane]..STARTS[plane + 1]];
            let off = differences(&steps(&made, plane), expected);
            assert!(
                off[0] < 0.02 && off[1] < 0.01,
                "{settings:?}, plane {plane}: {off:?}"
            );
        }
        revontulet_testkit::check_gpu(&made, 1.0);
    }
}

#[test]
fn it_matches_the_original_in_8_bits() {
    let cases: [(DeblockedColours, &[u8]); 3] = [
        (
            DeblockedColours::LikeBrightness,
            include_bytes!("data/qed_default.u8"),
        ),
        (
            DeblockedColours::LikeBorders,
            include_bytes!("data/qed_normal.u8"),
        ),
        (
            DeblockedColours::LikeInsides,
            include_bytes!("data/qed_hard.u8"),
        ),
    ];
    let clip = blocky(SampleFormat::U8, PlaneLayout::Yuv420);
    for (colours, expected) in cases {
        let made = clip.clone().deblock_qed(&with_colours(colours));
        let made = made.expect("valid settings");
        let expected: Vec<f32> = expected.iter().map(|&sample| f32::from(sample)).collect();
        for plane in 0..3 {
            let expected = &expected[STARTS[plane]..STARTS[plane + 1]];
            let is_same = steps(&made, plane) == expected;
            assert!(is_same, "{colours:?}, plane {plane}");
        }
        revontulet_testkit::check_gpu(&made, 1.0);
    }
}

/// The picture is a little darker, so that no difference is exactly at a limit, where rounding would
/// decide.
#[test]
fn it_matches_the_original_in_floats() {
    let made = blocky(SampleFormat::F32, PlaneLayout::Yuv420);
    let made = made.deblock_qed(&DeblockQedSettings::default());
    let made = made.expect("valid settings");
    let (expected, _) = include_bytes!("data/qed_default.f32").as_chunks::<4>();
    let expected: Vec<f32> = expected
        .iter()
        .map(|&bytes| f32::from_le_bytes(bytes) * 255.0)
        .collect();
    for plane in 0..3 {
        let expected = &expected[STARTS[plane]..STARTS[plane + 1]];
        let off = differences(&steps(&made, plane), expected);
        assert!(off[0] < 0.01, "plane {plane}: {off:?}");
    }
    revontulet_testkit::check_gpu(&made, 0.0002);
}

#[test]
fn colours_can_stay() {
    for sample in [SampleFormat::U8, SampleFormat::F32] {
        let clip = blocky(sample, PlaneLayout::Yuv420);
        let settings = with_colours(DeblockedColours::Untouched);
        let made = clip.clone().deblock_qed(&settings).expect("valid settings");
        assert!(steps(&made, 0) != steps(&clip, 0), "the brightness changes");
        for plane in [1, 2] {
            let is_same = steps(&made, plane) == steps(&clip, plane);
            assert!(is_same, "{sample:?}, plane {plane}");
        }
    }
}

#[test]
fn all_layouts_filter_each_plane_alike() {
    let made = |sample, layout| {
        let settings = DeblockQedSettings::default();
        let made = blocky(sample, layout).deblock_qed(&settings);
        made.expect("valid settings")
    };
    let expected = steps(&made(SampleFormat::U8, PlaneLayout::Grey), 0);
    for layout in [PlaneLayout::Yuv444, PlaneLayout::Rgb] {
        let made = made(SampleFormat::U8, layout);
        for plane in 0..3 {
            assert!(steps(&made, plane) == expected, "{layout:?}, plane {plane}");
        }
    }
}

#[test]
fn grey_and_rgb_have_no_colours_to_set() {
    for layout in [PlaneLayout::Grey, PlaneLayout::Rgb] {
        let clip = blocky(SampleFormat::U8, layout);
        let expected = clip.clone().deblock_qed(&DeblockQedSettings::default());
        let expected = expected.expect("valid settings");
        for colours in [DeblockedColours::LikeInsides, DeblockedColours::Untouched] {
            let made = clip.clone().deblock_qed(&with_colours(colours));
            let made = made.expect("valid settings");
            let last = if layout == PlaneLayout::Grey { 0 } else { 2 };
            assert!(
                steps(&made, last) == steps(&expected, last),
                "{layout:?}, {colours:?}"
            );
        }
    }
}

#[test]
fn only_colours_decides_about_the_colours() {
    let changes: [fn(&mut DeblockQedSettings); 2] = [
        |settings| settings.borders.filters_chroma = false,
        |settings| settings.insides.filters_chroma = false,
    ];
    for change in changes {
        let mut settings = DeblockQedSettings::default();
        change(&mut settings);
        let made = blocky(SampleFormat::U8, PlaneLayout::Yuv420).deblock_qed(&settings);
        let error = made.expect_err("it would do nothing").to_string();
        assert!(error.contains("filters_chroma"), "{error}");
    }
}

#[test]
fn ten_bits_and_wide_colours_work() {
    let made = |sample, layout| {
        let made = blocky(sample, layout).deblock_qed(&strong());
        made.expect("valid settings")
    };
    let expected = steps(&made(SampleFormat::U16, PlaneLayout::Grey), 0);
    let found = made(SampleFormat::U10, PlaneLayout::Yuv422);
    revontulet_testkit::check_gpu(&found, 1.0);
    let found = steps(&found, 0);
    let off = differences(&found, &expected);
    // The formula of the filter counts in steps of each format.
    assert!(off[1] < 0.2, "{off:?}");
}

/// The last block of each row and column is cut off.
#[test]
fn any_size_works() {
    for [width, height] in [[2, 2], [10, 6], [34, 50]] {
        let clip = blocky(SampleFormat::U8, PlaneLayout::Yuv420);
        let clip = clip.crop(0..width, 0..height).expect("a smaller picture");
        let made = clip.deblock_qed(&DeblockQedSettings::default());
        revontulet_testkit::check_gpu(&made.expect("valid settings"), 1.0);
    }
}

#[test]
fn what_cannot_be_done_is_refused() {
    let clip = blocky(SampleFormat::U8, PlaneLayout::Yuv420);
    let mut settings = DeblockQedSettings::default();
    settings.insides.strength = 61;
    let error = clip.clone().deblock_qed(&settings).expect_err("too strong");
    assert!(error.to_string().contains("strength"), "{error}");
    let woven = clip.set_field_order(FieldOrder::TopFirst);
    let made = woven.deblock_qed(&DeblockQedSettings::default());
    let made = made.expect("only the frames say so");
    let error = revontulet_testkit::render_frame(&made, 0).expect_err("two moments");
    assert!(error.to_string().contains("interlaced"), "{error}");
}

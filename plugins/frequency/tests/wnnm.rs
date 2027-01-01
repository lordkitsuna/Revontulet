//! `wnnm`, against numbers that the port of the original in vszip gives, and on the GPU.

mod common;
mod planes;
mod stated;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourPrimaries;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_frequency::FrequencyExt;
use revontulet_frequency::WnnmSettings;
use revontulet_testkit::Position;

/// A picture like that of the other tests, but its noise has more levels and does not repeat
/// close by. Else two blocks could be exactly as much alike a third one. The original then
/// picks one by how floats are rounded.
///
/// `quarters` is the strength of the noise in quarters of a step of 8-bit video.
fn picture(at: Position, quarters: usize) -> f32 {
    let across = at.x + 50 * at.plane;
    let level = (across * 5 + at.y * 3 + at.frame * 4) % 80;
    let scrambled = common::scrambled(across + at.frame * 57, at.y + at.frame * 31 + 7);
    level as f32 + (scrambled * quarters / 1009) as f32 / 4.0
}

fn noisy_clip(sample: SampleFormat, layout: PlaneLayout, size: (usize, usize)) -> Clip {
    let clip = common::clip(sample, layout, size, 9);
    let paint = move |at| (50.0 + picture(at, 80)) * common::step(sample);
    revontulet_testkit::painted_clip(clip.info().clone(), FrameProperties::default(), paint)
}

/// The same with half the noise.
fn clean_clip(info: &ClipInfo) -> Clip {
    let step = common::step(info.sample);
    let paint = move |at| (60.0 + picture(at, 40)) * step;
    revontulet_testkit::painted_clip(info.clone(), FrameProperties::default(), paint)
}

fn check_samples(made: &Clip, plane: usize, expected: [f32; 12], name: &str) {
    let found = common::some_samples::<f32>(made, plane).map(|sample| sample * 255.0);
    for (found, expected) in found.iter().zip(expected) {
        // In steps of 8-bit video.
        let distance = (found - expected).abs();
        assert!(distance < 0.004, "{name}: {found} is not {expected}");
    }
}

/// Something right at the limit could be kept on one side and removed on the other. These tests
/// have nothing so near to it.
fn check_gpu(made: &Clip) {
    revontulet_testkit::check_gpu(made, 2e-4);
}

/// A change to the settings, whether there is a basic clip, and the samples that the
/// original makes.
type Case = (fn(&mut WnnmSettings), bool, [f32; 12]);

#[test]
fn all_settings_equal_the_original() {
    let clip = noisy_clip(SampleFormat::F32, PlaneLayout::Grey, (61, 45));
    let cases: [Case; 14] = [
        (
            |_| (),
            false,
            [
                68.131, 68.671, 105.21, 134.067, 122.511, 89.484, 75.075, 87.568, 137.373, 60.845,
                68.78, 107.717,
            ],
        ),
        (
            |with| with.sigma = [10.0; 3],
            false,
            [
                65.828, 65.881, 109.877, 130.643, 121.616, 89.313, 69.553, 83.18, 132.891, 68.651,
                68.623, 107.314,
            ],
        ),
        (
            |with| with.sigma = [10.0; 3],
            true,
            [
                65.828, 65.881, 109.783, 130.643, 121.616, 89.313, 69.361, 83.187, 131.765, 68.78,
                68.623, 107.314,
            ],
        ),
        (
            |with| (with.sigma, with.block_step) = ([10.0; 3], 3),
            false,
            [
                65.828, 66.788, 109.53, 129.926, 121.526, 89.313, 69.553, 83.043, 132.868, 67.426,
                68.284, 107.278,
            ],
        ),
        (
            |with| (with.sigma, with.radius) = ([10.0; 3], 3),
            false,
            [
                65.828, 67.702, 107.785, 133.211, 121.468, 89.313, 69.361, 84.215, 135.473, 60.721,
                74.887, 107.241,
            ],
        ),
        (
            |with| (with.sigma, with.keeps_mean) = ([10.0; 3], true),
            false,
            [
                63.646, 66.412, 110.119, 130.943, 121.941, 89.45, 70.435, 83.346, 133.105, 68.836,
                68.01, 107.677,
            ],
        ),
        (
            |with| {
                with.sigma = [10.0; 3];
                (with.keeps_mean, with.weighs_groups) = (true, false);
            },
            false,
            [
                63.646, 67.031, 109.825, 131.682, 121.941, 89.45, 70.435, 83.597, 134.03, 68.786,
                69.215, 107.677,
            ],
        ),
        (
            |with| (with.sigma, with.weighs_groups) = ([10.0; 3], false),
            false,
            [
                65.828, 66.715, 109.514, 131.055, 121.616, 89.313, 69.553, 83.528, 133.959, 68.645,
                69.463, 107.314,
            ],
        ),
        (
            |with| (with.sigma, with.frames) = ([10.0; 3], 1),
            false,
            [
                67.108, 65.338, 108.921, 130.516, 123.269, 90.918, 74.562, 82.783, 129.408, 68.173,
                66.069, 110.373,
            ],
        ),
        (
            |with| {
                (with.sigma, with.frames) = ([10.0; 3], 2);
                (with.followed, with.followed_radius) = (4, 2);
            },
            false,
            [
                67.013, 65.39, 110.149, 133.289, 122.972, 91.414, 72.901, 81.721, 130.498, 68.383,
                62.636, 111.218,
            ],
        ),
        (
            |with| {
                (with.sigma, with.frames) = ([10.0; 3], 2);
                (with.keeps_mean, with.block_step) = (true, 5);
            },
            true,
            [
                67.545, 66.917, 108.856, 132.805, 123.181, 91.231, 74.337, 82.438, 130.512, 68.448,
                63.146, 112.434,
            ],
        ),
        (
            |with| {
                (with.sigma, with.frames) = ([6.0; 3], 3);
                (with.followed, with.followed_radius) = (1, 6);
            },
            false,
            [
                67.954, 68.506, 105.214, 134.07, 122.375, 89.541, 74.246, 86.843, 136.362, 61.963,
                67.684, 109.076,
            ],
        ),
        (
            |with| (with.sigma, with.keeps_mean) = ([60.0; 3], true),
            false,
            [
                69.219, 64.753, 110.434, 131.856, 122.25, 86.406, 80.438, 82.846, 129.833, 66.844,
                82.313, 107.781,
            ],
        ),
        (
            |with| with.sigma = [60.0; 3],
            false,
            [
                64.801, 64.435, 110.259, 131.093, 122.013, 79.874, 76.297, 82.804, 129.884, 66.709,
                82.909, 100.278,
            ],
        ),
    ];
    for (number, (change, has_basic, expected)) in cases.into_iter().enumerate() {
        let mut settings = WnnmSettings::default();
        change(&mut settings);
        settings.guide = has_basic.then(|| clean_clip(clip.info()));
        let made = clip.clone().wnnm(&settings).expect("valid");
        check_samples(&made, 0, expected, &format!("case {number}"));
        check_gpu(&made);
    }
}

fn rendered(clip: &Clip) -> Vec<f32> {
    let frame = revontulet_testkit::render_frame(clip, 0).expect("it renders");
    let rows = frame.rows::<f32>(0).expect("floats");
    rows.flatten().copied().collect()
}

/// `picture` for the brightness, and the same around 0 for the colours.
fn coloured_clip(sample: SampleFormat) -> Clip {
    let clip = common::clip(sample, PlaneLayout::Yuv444, (61, 45), 9);
    let step = common::step(sample);
    let paint = move |at: Position| {
        let middle = if sample == SampleFormat::F32 {
            0.0
        } else {
            128.0
        };
        let least = if at.plane == 0 { 50.0 } else { middle - 40.0 };
        (least + picture(at, 80)) * step
    };
    revontulet_testkit::painted_clip(clip.info().clone(), FrameProperties::default(), paint)
}

fn check_colours(settings: &WnnmSettings, expected: [[f32; 12]; 2]) {
    let made = |sample| coloured_clip(sample).wnnm(settings).expect("valid");
    let (floats, whole) = (made(SampleFormat::F32), made(SampleFormat::U16));
    for (plane, expected) in expected.into_iter().enumerate() {
        check_samples(&floats, plane + 1, expected, "floats");
        let samples = common::some_samples::<u16>(&whole, plane + 1);
        for (sample, expected) in samples.iter().zip(expected) {
            let sample = sample / 256.0 - 128.0;
            let distance = (sample - expected).abs();
            assert!(distance < 0.008, "16 bits: {sample} is not {expected}");
        }
    }
    check_gpu(&floats);
    revontulet_testkit::check_gpu(&whole, 8.0);
}

#[test]
fn colours_equal_the_original() {
    let mut settings = WnnmSettings::default();
    settings.sigma = [10.0; 3];
    check_colours(
        &settings,
        [
            [
                -16.103, -17.804, 32.962, -29.636, 45.511, 10.457, -2.541, 3.851, 48.554, -18.141,
                -22.221, 17.282,
            ],
            [
                -8.187, -2.625, 44.258, -18.983, -23.35, 17.398, 9.223, 13.891, -21.939, -2.492,
                -13.022, 35.553,
            ],
        ],
    );
    (settings.frames, settings.keeps_mean) = (1, true);
    check_colours(
        &settings,
        [
            [
                -16.952, -15.88, 32.083, -29.693, 45.726, 9.925, -6.927, 2.879, 49.474, -15.447,
                -21.53, 21.722,
            ],
            [
                -13.49, -4.184, 42.755, -18.33, -24.254, 18.13, 8.431, 14.624, -22.682, -6.178,
                -10.972, 38.944,
            ],
        ],
    );
}

/// In black no picture is stronger than the others, but one still counts as kept.
#[test]
fn black_beside_noise_is_the_same_on_the_gpu() {
    let clip = common::clip(SampleFormat::F32, PlaneLayout::Grey, (96, 64), 1);
    let paint = |at: Position| {
        let noise = common::scrambled(at.x, at.y);
        let is_black = at.x + 2 * at.y < 70 + noise % 8;
        if is_black {
            0.0
        } else {
            (4 + noise % 20) as f32 / 255.0
        }
    };
    let clip =
        revontulet_testkit::painted_clip(clip.info().clone(), FrameProperties::default(), paint);
    let mut settings = WnnmSettings::default();
    settings.block_step = 6;
    for sigma in [3.0, 10.0] {
        settings.sigma = [sigma; 3];
        let made = clip.clone().wnnm(&settings).expect("valid");
        revontulet_testkit::check_gpu(&made, 1e-5);
    }
}

/// Rounding must not make something of the mean that was set aside.
#[test]
fn huge_samples_keep_their_mean() {
    let clip = common::clip(SampleFormat::F32, PlaneLayout::Grey, (40, 32), 1);
    let paint = |at: Position| 160_000.0 + common::scrambled(at.x, at.y) as f32;
    let clip =
        revontulet_testkit::painted_clip(clip.info().clone(), FrameProperties::default(), paint);
    let mut settings = WnnmSettings::default();
    (settings.sigma, settings.keeps_mean) = ([0.05; 3], true);
    let made = clip.clone().wnnm(&settings).expect("valid");
    for (made, source) in rendered(&made).iter().zip(rendered(&clip)) {
        assert!((made - source).abs() < 1.0, "{made} is not near {source}");
    }
}

/// The places come from the first plane, so the others are filtered as if they had them.
#[test]
fn places_can_be_shared() {
    let clip = noisy_clip(SampleFormat::F32, PlaneLayout::Yuv444, (45, 34));
    let mut settings = WnnmSettings::default();
    settings.sigma = [0.0, 10.0, 6.0];
    settings.frames = 1;
    let alone = clip.clone().wnnm(&settings).expect("valid");
    settings.shares_places = true;
    let shared = clip.clone().wnnm(&settings).expect("valid");
    check_gpu(&alone);
    check_gpu(&shared);
    let render = |clip| revontulet_testkit::render_frame(clip, 4).expect("it renders");
    let (source, alone, shared) = (render(&clip), render(&alone), render(&shared));
    assert_eq!(
        planes::same(&source, &shared),
        [true, false, false],
        "0 keeps"
    );
    assert_eq!(
        planes::same(&alone, &shared),
        [true, false, false],
        "places"
    );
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
            let clip = common::clip(sample, layout, (54, 38), 3);
            let mut settings = WnnmSettings::default();
            settings.sigma = [6.0, 0.0, 9.0];
            settings.frames = 1;
            settings.guide = Some(clean_clip(clip.info()));
            let made = clip.clone().wnnm(&settings).expect("valid");
            // Halves can be rounded to either side, and 16 bits are more exact than the GPU.
            let tolerance = match sample {
                SampleFormat::F32 => 2e-4,
                SampleFormat::U16 => 8.0,
                _ => 1.0,
            };
            revontulet_testkit::check_gpu(&made, tolerance);
            let render = |clip| revontulet_testkit::render_frame(clip, 1).expect("it renders");
            let is_same = planes::same(&render(&clip), &render(&made));
            assert_eq!(is_same, [false, true, false], "{sample:?}, {layout:?}");
        }
    }
}

/// All blocks of a pattern that repeats are the same, so nothing is taken for noise.
#[test]
fn what_repeats_stays() {
    let clip = common::clip(SampleFormat::F32, PlaneLayout::Grey, (64, 48), 1);
    let paint = |at: Position| ((at.x * 5 + at.y * 3) % 4 * 60) as f32 / 255.0;
    let clip =
        revontulet_testkit::painted_clip(clip.info().clone(), FrameProperties::default(), paint);
    for keeps_mean in [false, true] {
        let mut settings = WnnmSettings::default();
        (settings.sigma, settings.keeps_mean) = ([50.0; 3], keeps_mean);
        let made = clip.clone().wnnm(&settings).expect("valid");
        revontulet_testkit::check_gpu(&made, 1e-5);
        for (made, source) in rendered(&made).iter().zip(rendered(&clip)) {
            assert!((made - source).abs() < 1e-5, "{made} is not {source}");
        }
    }
}

/// With `keeps_mean`, blocks become their mean if all differences between them are noise.
#[test]
fn the_strongest_noise_leaves_the_mean() {
    let clip = common::clip(SampleFormat::F32, PlaneLayout::Grey, (8, 9), 1);
    // There are two blocks. They are the same but for the last row, which is 0.5 in the lower one.
    let paint = |at: Position| if at.y < 8 { 0.1 } else { 0.5 };
    let clip =
        revontulet_testkit::painted_clip(clip.info().clone(), FrameProperties::default(), paint);
    let mut settings = WnnmSettings::default();
    (settings.sigma, settings.keeps_mean) = ([1000.0; 3], true);
    let made = clip.wnnm(&settings).expect("valid");
    revontulet_testkit::check_gpu(&made, 1e-6);
    // The group's own block stands for the six that are missing, so it is there seven times. The
    // last row of the mean is 0.15 in the group of the upper block, and 0.45 in the other.
    for (y, row) in rendered(&made).chunks(8).enumerate() {
        let expected = match y {
            0..7 => 0.1,
            // Of eight blocks the last row, and of eight others the last but one.
            7 => (7.0 * 0.15 + 0.45 + 8.0 * 0.1) / 16.0,
            _ => (0.15 + 7.0 * 0.45) / 8.0,
        };
        for sample in row {
            assert!(
                (sample - expected).abs() < 1e-6,
                "row {y}: {sample}, {expected}"
            );
        }
    }
}

/// Samples much further apart than what counts at most when blocks are compared.
#[test]
fn strong_contrast_is_the_same_on_the_gpu() {
    let clip = common::clip(SampleFormat::U8, PlaneLayout::Grey, (43, 29), 2);
    let paint = |at: Position| (common::scrambled(at.x + at.frame * 57, at.y) % 256) as f32;
    let info = clip.info().clone();
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    for keeps_mean in [false, true] {
        let mut settings = WnnmSettings::default();
        (settings.sigma, settings.frames) = ([60.0; 3], 1);
        settings.keeps_mean = keeps_mean;
        let made = clip.clone().wnnm(&settings).expect("valid");
        revontulet_testkit::check_gpu(&made, 1.0);
    }
}

/// Around 0, as U and V are, the mean of blocks need not be what they have most in common.
#[test]
fn blocks_may_have_no_mean_in_common() {
    let clip = common::clip(SampleFormat::F32, PlaneLayout::Grey, (43, 29), 1);
    let paint = |at: Position| (common::scrambled(at.x, at.y) as f32 - 504.0) / 2000.0;
    let info = clip.info().clone();
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    let mut settings = WnnmSettings::default();
    settings.sigma = [200.0; 3];
    let made = clip.wnnm(&settings).expect("valid");
    check_gpu(&made);
    let strongest = rendered(&made)
        .into_iter()
        .map(f32::abs)
        .fold(0.0, f32::max);
    assert!(strongest > 0.1, "something is left: {strongest}");
}

/// Hardly more than one block, so many places are missing.
#[test]
fn small_planes_work() {
    let mut settings = WnnmSettings::default();
    (settings.sigma, settings.frames, settings.followed) = ([10.0; 3], 1, 8);
    for size in [(8, 8), (9, 8), (8, 11), (17, 9)] {
        for step in [1, 3, 8] {
            settings.block_step = step;
            let clip = noisy_clip(SampleFormat::F32, PlaneLayout::Grey, size);
            check_gpu(&clip.wnnm(&settings).expect("valid"));
        }
    }
}

/// Frames of other colours do not help, and interlaced ones are refused.
#[test]
fn unlike_frames_are_left_out() {
    let clip = common::clip(SampleFormat::F32, PlaneLayout::Rgb, (24, 24), 3);
    let mut coloured = FrameProperties::default();
    coloured.colour.primaries = ColourPrimaries::Bt2020;
    let mut interlaced = FrameProperties::default();
    interlaced.field_order = FieldOrder::TopFirst;
    let mut settings = WnnmSettings::default();
    (settings.sigma, settings.frames) = ([10.0; 3], 1);
    let made = |clip: &Clip| clip.clone().wnnm(&settings).expect("valid");
    let unlike = vec![coloured, FrameProperties::default(), interlaced];
    let unlike = made(&stated::stated(clip.clone(), unlike));
    let render = |clip| revontulet_testkit::render_frame(clip, 1).expect("it renders");
    let is_same = planes::same(&render(&unlike), &render(&made(&clip)));
    assert_eq!(is_same, [false; 3], "the frames around it help otherwise");
    let error = revontulet_testkit::render_frame(&unlike, 2).expect_err("it is interlaced");
    let error = error.to_string();
    assert!(
        error.contains("wnnm") && error.contains("interlaced"),
        "{error}"
    );
    revontulet_testkit::check_gpu_refuses(&unlike, 2, "interlaced");
}

/// A wrong setting, and the name of the argument that the error gives.
type Wrong = (fn(&mut WnnmSettings), &'static str);

#[test]
fn wrong_settings_are_refused() {
    let clip = common::clip(SampleFormat::U8, PlaneLayout::Yuv420, (16, 16), 2);
    let wrong: [Wrong; 8] = [
        (|with| with.sigma[1] = f32::NAN, "sigma"),
        (|with| with.block_step = 9, "block_step"),
        (|with| with.radius = 1, "radius"),
        (|with| with.radius = 17, "radius"),
        (|with| with.frames = 5, "frames"),
        (|with| with.followed = 0, "followed"),
        (|with| with.followed_radius = 9, "followed_radius"),
        (|with| with.shares_places = true, "shares_places"),
    ];
    for (change, name) in wrong {
        let mut settings = WnnmSettings::default();
        change(&mut settings);
        let error = clip.clone().wnnm(&settings).expect_err(name);
        let Error::InvalidArgument {
            filter, argument, ..
        } = &error
        else {
            panic!("{name}: {error}");
        };
        assert_eq!((&**filter, &**argument), ("wnnm", name), "the right names");
    }
}

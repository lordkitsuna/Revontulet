//! `bm3d`, against numbers that the original's own C++ code gives, and on the GPU.
//!
//! In the original's code only one thing was changed: it divides exactly, where the
//! processor's fast division is off by up to 1/2700.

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
use revontulet_frequency::Bm3dSettings;
use revontulet_frequency::FrequencyExt;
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
        assert!(distance < 0.002, "{name}: {found} is not {expected}");
    }
}

/// Without a basic clip a frequency right at the limit can be kept on one side and removed on
/// the other. With the strengths of these tests that changes samples by a step or so.
fn check_gpu(made: &Clip, has_basic: bool) {
    revontulet_testkit::check_gpu(made, if has_basic { 1e-5 } else { 4e-3 });
}

/// A change to the settings, whether there is a basic clip, and the samples that the
/// original makes.
type Case = (fn(&mut Bm3dSettings), bool, [f32; 12]);

#[test]
fn all_settings_equal_the_original() {
    let clip = noisy_clip(SampleFormat::F32, PlaneLayout::Grey, (43, 29));
    let cases: [Case; 18] = [
        (
            |_| (),
            false,
            [
                68.549, 68.074, 106.888, 82.451, 117.357, 113.467, 73.903, 86.499, 135.899, 91.439,
                132.423, 125.66,
            ],
        ),
        (
            |_| (),
            true,
            [
                68.269, 67.826, 106.469, 82.807, 116.22, 115.343, 72.582, 86.65, 135.752, 91.414,
                131.134, 124.207,
            ],
        ),
        (
            |with| with.sigma = [10.0; 3],
            false,
            [
                65.525, 67.232, 111.291, 84.968, 111.969, 124.863, 63.577, 82.091, 129.374, 99.055,
                129.157, 125.174,
            ],
        ),
        (
            |with| with.sigma = [10.0; 3],
            true,
            [
                65.782, 65.988, 109.989, 84.476, 115.404, 115.726, 71.424, 83.959, 131.975, 96.155,
                130.093, 125.302,
            ],
        ),
        (
            |with| with.block_step = 3,
            false,
            [
                65.525, 65.913, 111.108, 85.219, 113.376, 124.863, 63.577, 81.649, 129.221, 98.452,
                129.353, 125.174,
            ],
        ),
        (
            |with| with.block_step = 3,
            true,
            [
                65.782, 66.379, 109.812, 83.629, 114.632, 115.726, 71.424, 83.841, 131.808, 96.208,
                130.278, 125.302,
            ],
        ),
        (
            |with| (with.block_step, with.radius) = (1, 2),
            false,
            [
                65.605, 65.872, 110.707, 84.459, 112.63, 109.444, 71.137, 82.584, 130.093, 97.769,
                130.37, 124.719,
            ],
        ),
        (
            |with| (with.block_step, with.radius) = (1, 2),
            true,
            [
                64.371, 66.676, 109.422, 83.239, 113.537, 113.649, 71.34, 84.29, 132.824, 95.29,
                131.336, 125.194,
            ],
        ),
        (
            |with| (with.block_step, with.radius) = (5, 16),
            false,
            [
                62.059, 66.792, 112.295, 84.169, 113.98, 117.239, 76.512, 82.024, 129.476, 98.929,
                129.486, 127.084,
            ],
        ),
        (
            |with| (with.block_step, with.radius) = (5, 16),
            true,
            [
                63.625, 67.432, 110.122, 84.151, 114.799, 114.344, 75.732, 83.443, 131.502, 96.266,
                130.714, 125.803,
            ],
        ),
        (
            |with| with.frames = 1,
            false,
            [
                64.368, 67.797, 112.239, 85.437, 114.63, 115.587, 74.535, 81.864, 128.708, 98.221,
                128.018, 126.786,
            ],
        ),
        (
            |with| with.frames = 1,
            true,
            [
                64.924, 66.915, 109.781, 84.157, 114.963, 116.015, 74.818, 83.599, 132.143, 97.343,
                129.345, 126.903,
            ],
        ),
        (
            |with| (with.frames, with.block_step) = (4, 6),
            false,
            [
                66.338, 66.716, 108.896, 82.333, 119.551, 117.946, 76.743, 81.394, 128.274, 98.956,
                125.651, 131.86,
            ],
        ),
        (
            |with| (with.frames, with.block_step) = (4, 6),
            true,
            [
                66.467, 66.873, 108.805, 81.788, 117.277, 116.028, 76.44, 83.895, 132.426, 95.503,
                129.071, 127.695,
            ],
        ),
        (
            |with| {
                (
                    with.frames,
                    with.followed,
                    with.followed_radius,
                    with.radius,
                ) = (2, 5, 2, 3)
            },
            false,
            [
                66.338, 69.049, 105.692, 83.335, 119.49, 117.256, 72.909, 87.437, 128.043, 98.565,
                125.188, 127.757,
            ],
        ),
        (
            |with| {
                (
                    with.frames,
                    with.followed,
                    with.followed_radius,
                    with.radius,
                ) = (2, 5, 2, 3)
            },
            true,
            [
                66.467, 68.183, 106.816, 81.85, 117.022, 116.009, 75.1, 85.487, 130.885, 94.837,
                128.404, 128.133,
            ],
        ),
        (
            |with| (with.frames, with.followed, with.followed_radius) = (1, 8, 8),
            false,
            [
                66.338, 67.979, 110.379, 83.35, 119.551, 115.583, 73.293, 82.658, 132.246, 98.918,
                129.459, 128.847,
            ],
        ),
        (
            |with| (with.frames, with.followed, with.followed_radius) = (1, 8, 8),
            true,
            [
                66.467, 68.144, 107.381, 82.304, 117.277, 115.258, 74.246, 84.424, 130.822, 97.281,
                126.184, 127.622,
            ],
        ),
    ];
    // At the same time, as each takes a while without optimisation.
    std::thread::scope(|scope| {
        for (number, (change, has_basic, expected)) in cases.into_iter().enumerate() {
            let clip = clip.clone();
            scope.spawn(move || {
                let mut settings = Bm3dSettings::default();
                // The first two cases are for the default.
                if number > 1 {
                    settings.sigma = [10.0; 3];
                }
                change(&mut settings);
                let name = format!("{settings:?} {has_basic}");
                settings.guide = has_basic.then(|| clean_clip(clip.info()));
                let made = clip.bm3d(&settings).expect("valid");
                check_samples(&made, 0, expected, &name);
                check_gpu(&made, has_basic);
            });
        }
    });
}

#[test]
fn shared_places_equal_the_original() {
    let clip = noisy_clip(SampleFormat::F32, PlaneLayout::Yuv444, (43, 29));
    let mut settings = Bm3dSettings::default();
    (settings.sigma, settings.frames, settings.block_step) = ([10.0; 3], 1, 5);
    settings.shares_places = true;
    let made = clip.clone().bm3d(&settings).expect("valid");
    check_samples(
        &made,
        2,
        [
            76.942, 85.423, 132.949, 102.124, 129.907, 132.841, 101.035, 102.48, 68.362, 117.366,
            71.562, 62.331,
        ],
        "noisy",
    );
    check_gpu(&made, false);
    settings.guide = Some(clean_clip(clip.info()));
    let made = clip.bm3d(&settings).expect("valid");
    check_samples(
        &made,
        2,
        [
            78.76, 86.73, 131.734, 105.148, 135.184, 134.727, 98.303, 103.293, 66.428, 116.438,
            71.293, 66.056,
        ],
        "guide",
    );
    check_gpu(&made, true);
}

/// The first plane finds the places even if it is not filtered, and each plane has its own
/// strength.
#[test]
fn shared_places_come_from_the_first_plane() {
    let clip = noisy_clip(SampleFormat::F32, PlaneLayout::Yuv444, (43, 29));
    let mut settings = Bm3dSettings::default();
    (settings.sigma, settings.frames, settings.block_step) = ([0.0, 10.0, 5.0], 1, 5);
    settings.shares_places = true;
    settings.guide = Some(clean_clip(clip.info()));
    let made = clip.bm3d(&settings).expect("valid");
    check_samples(
        &made,
        1,
        [
            71.089, 73.559, 121.454, 96.109, 125.269, 119.587, 85.587, 93.818, 134.572, 110.484,
            60.567, 80.832,
        ],
        "second plane",
    );
    check_samples(
        &made,
        2,
        [
            76.769, 87.369, 131.173, 107.386, 136.119, 136.178, 98.661, 103.942, 64.597, 115.34,
            71.403, 66.495,
        ],
        "third plane",
    );
    check_gpu(&made, true);
}

/// Samples much further apart than what counts at most when blocks are compared.
#[test]
fn strong_contrast_is_the_same_on_the_gpu() {
    let clip = common::clip(SampleFormat::U8, PlaneLayout::Grey, (43, 29), 2);
    let paint = |at: Position| (common::scrambled(at.x + at.frame * 57, at.y) % 256) as f32;
    let info = clip.info().clone();
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    let mut settings = Bm3dSettings::default();
    (settings.sigma, settings.frames) = ([60.0; 3], 1);
    settings.guide = Some(clip.clone());
    let made = clip.bm3d(&settings).expect("valid");
    revontulet_testkit::check_gpu(&made, 1.0);
}

/// Hardly more than one block, so many places are missing.
#[test]
fn small_planes_work() {
    let clip = noisy_clip(SampleFormat::F32, PlaneLayout::Grey, (24, 16));
    let mut settings = Bm3dSettings::default();
    (settings.sigma, settings.frames, settings.followed) = ([10.0; 3], 1, 1);
    let made = clip.bm3d(&settings).expect("valid");
    let expected = [
        63.538, 64.854, 112.027, 123.858, 99.533, 106.025, 75.924, 81.719, 136.136, 69.683,
        113.969, 74.649,
    ];
    check_samples(&made, 0, expected, "small");
    settings.followed = 8;
    for size in [(8, 8), (9, 8), (8, 11), (17, 9)] {
        for step in [1, 3, 8] {
            settings.block_step = step;
            let clip = noisy_clip(SampleFormat::F32, PlaneLayout::Grey, size);
            let made = clip.bm3d(&settings).expect("valid");
            check_gpu(&made, false);
        }
    }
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
            let mut settings = Bm3dSettings::default();
            settings.sigma = [6.0, 0.0, 9.0];
            settings.frames = 1;
            settings.guide = Some(clean_clip(clip.info()));
            let made = clip.clone().bm3d(&settings).expect("valid");
            // Halves can be rounded to either side.
            let is_float = sample == SampleFormat::F32;
            revontulet_testkit::check_gpu(&made, if is_float { 1e-5 } else { 1.0 });
            let render = |clip| revontulet_testkit::render_frame(clip, 1).expect("it renders");
            let is_same = planes::same(&render(&clip), &render(&made));
            assert_eq!(is_same, [false, true, false]);
        }
    }
}

/// Integers are the same as floats of the same steps, but rounded.
#[test]
fn whole_numbers_are_rounded_floats() {
    let made = |sample| {
        let clip = common::clip(sample, PlaneLayout::Grey, (43, 29), 5);
        let mut settings = Bm3dSettings::default();
        settings.sigma = [10.0; 3];
        clip.bm3d(&settings).expect("valid")
    };
    let floats = common::some_samples::<f32>(&made(SampleFormat::F32), 0);
    let bytes = common::some_samples::<u8>(&made(SampleFormat::U8), 0);
    let words = common::some_samples::<u16>(&made(SampleFormat::U12), 0);
    for ((float, byte), word) in floats.iter().zip(bytes).zip(words) {
        assert!((float * 255.0 - byte).abs() < 0.51, "{float} {byte}");
        assert!((float * 255.0 * 16.0 - word).abs() < 0.51, "{float} {word}");
    }
}

/// Sharp edges without their weak frequencies go beyond the range.
#[test]
fn whole_numbers_stay_in_their_range() {
    let clip = common::clip(SampleFormat::U10, PlaneLayout::Grey, (40, 24), 1);
    let paint = |at: Position| {
        if (at.x + at.y / 5) % 8 < 3 {
            0.0
        } else {
            1023.0
        }
    };
    let clip =
        revontulet_testkit::painted_clip(clip.info().clone(), FrameProperties::default(), paint);
    let mut settings = Bm3dSettings::default();
    settings.sigma = [300.0; 3];
    let made = clip.bm3d(&settings).expect("valid");
    let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
    let rows = frame.rows::<u16>(0).expect("the right type");
    assert_eq!(rows.flatten().copied().max(), Some(1023));
    revontulet_testkit::check_gpu(&made, 1.0);
}

/// Frames of other colours and interlaced ones do not help, and neither do the frames of the
/// basic clip at their places. An interlaced frame itself is an error.
#[test]
fn unlike_frames_are_left_out() {
    let clip = common::clip(SampleFormat::F32, PlaneLayout::Grey, (24, 24), 3);
    let plain = FrameProperties::default();
    let mut coloured = plain.clone();
    coloured.colour.primaries = ColourPrimaries::Bt2020;
    let mut interlaced = plain.clone();
    interlaced.field_order = FieldOrder::TopFirst;
    // The middle frame of the clip and of the basic one alone.
    let mut info = clip.info().clone();
    info.frame_count = 1;
    let step = common::step(SampleFormat::F32);
    let middle = move |mut at: Position| {
        at.frame = 1;
        common::noisy(at) * step
    };
    let alone = revontulet_testkit::painted_clip(info.clone(), plain.clone(), middle);
    let middle = move |mut at: Position| {
        at.frame = 1;
        (60.0 + picture(at, 40)) * step
    };
    let basic_alone = revontulet_testkit::painted_clip(info, plain.clone(), middle);
    for has_basic in [false, true] {
        let mut settings = Bm3dSettings::default();
        (settings.sigma, settings.frames) = ([10.0; 3], 1);
        settings.guide = has_basic.then(|| basic_alone.clone());
        let alone = alone.clone().bm3d(&settings).expect("valid");
        settings.guide = has_basic.then(|| clean_clip(clip.info()));
        let unlike = vec![coloured.clone(), plain.clone(), interlaced.clone()];
        let made = stated::stated(clip.clone(), unlike).bm3d(&settings);
        let made = made.expect("valid");
        let made_frame = revontulet_testkit::render_frame(&made, 1).expect("it renders");
        let alone_frame = revontulet_testkit::render_frame(&alone, 0).expect("it renders");
        // The second one adds the same numbers up three times.
        let rows = made_frame.rows::<f32>(0).expect("the right type");
        let alone_rows = alone_frame.rows::<f32>(0).expect("the right type");
        for (row, alone) in rows.zip(alone_rows) {
            for (sample, alone) in row.iter().zip(alone) {
                assert!((sample - alone).abs() < 1e-6, "{sample} is not {alone}");
            }
        }
        let error = revontulet_testkit::render_frame(&made, 2).expect_err("it is interlaced");
        assert!(error.to_string().contains("interlaced"), "{error}");
        revontulet_testkit::check_gpu_refuses(&made, 2, "interlaced");
        // All frames of this one can be made, so the GPU's can be compared.
        let unlike = vec![coloured.clone(), plain.clone(), coloured.clone()];
        let made = stated::stated(clip.clone(), unlike).bm3d(&settings);
        check_gpu(&made.expect("valid"), has_basic);
    }
}

/// A wrong setting, and the name of the argument that the error gives.
type Wrong = (fn(&mut Bm3dSettings), &'static str);

#[test]
fn wrong_settings_are_refused() {
    let clip = common::clip(SampleFormat::U8, PlaneLayout::Yuv420, (16, 16), 2);
    let wrong: [Wrong; 12] = [
        (|with| with.sigma[1] = -1.0, "sigma"),
        (|with| with.sigma[2] = f32::NAN, "sigma"),
        (|with| with.block_step = 0, "block_step"),
        (|with| with.block_step = 9, "block_step"),
        (|with| with.radius = 0, "radius"),
        (|with| with.radius = 17, "radius"),
        (|with| with.frames = 5, "frames"),
        (|with| with.followed = 0, "followed"),
        (|with| with.followed = 9, "followed"),
        (|with| with.followed_radius = 0, "followed_radius"),
        (|with| with.followed_radius = 9, "followed_radius"),
        (|with| with.shares_places = true, "shares_places"),
    ];
    let refused = |clip: Clip, settings: &Bm3dSettings, name: &str| {
        let error = clip.bm3d(settings).expect_err(name);
        let Error::InvalidArgument { argument, .. } = error else {
            panic!("{name}: {error}");
        };
        assert_eq!(argument, name);
    };
    for (change, name) in wrong {
        let mut settings = Bm3dSettings::default();
        change(&mut settings);
        refused(clip.clone(), &settings, name);
    }
    let mut settings = Bm3dSettings::default();
    let other = common::clip(SampleFormat::U8, PlaneLayout::Yuv420, (16, 16), 3);
    settings.guide = Some(other);
    refused(clip, &settings, "guide");
    // The first plane is large enough, but the others are not.
    let small = common::clip(SampleFormat::U8, PlaneLayout::Yuv420, (14, 16), 1);
    refused(small.clone(), &Bm3dSettings::default(), "clip");
    let mut settings = Bm3dSettings::default();
    settings.sigma = [3.0, 0.0, 0.0];
    assert!(small.bm3d(&settings).is_ok());
}

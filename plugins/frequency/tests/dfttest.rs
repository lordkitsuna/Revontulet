//! `dfttest`, against numbers that the original's own C++ code gives, and on the GPU.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourPrimaries;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::Inputs;
use revontulet_api::PlaneLayout;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;
use revontulet_frequency::DfttestSettings;
use revontulet_frequency::FrequencyExt;
use revontulet_frequency::Rule;
use revontulet_frequency::Sigma;
use revontulet_frequency::SigmaPoint;
use revontulet_frequency::Window;
use revontulet_testkit::Position;

/// A number from 0 to 1008 that looks random.
fn scrambled(a: usize, b: usize) -> usize {
    (a * 7919 + b * 104_729 + 12_345) * (a + b * 31 + 17) % 1009
}

/// A moving picture of 8 bits with noise.
fn noisy(at: Position) -> f32 {
    let (n, x, y) = (at.frame, at.x + 50 * at.plane, at.y);
    let noise = scrambled(x + y * 96 + n * 6151, 7) % 21;
    (50 + (x * 5 + y * 3 + n * 4) % 80 + noise) as f32
}

/// How many steps of the format one step of 8-bit video is.
fn step(sample: SampleFormat) -> f32 {
    sample
        .max_value()
        .map_or(1.0 / 255.0, |most| (f32::from(most) + 1.0) / 256.0)
}

fn clip(sample: SampleFormat, layout: PlaneLayout, size: (usize, usize), frames: usize) -> Clip {
    let shape = FrameShape::new(sample, layout, size.0, size.1);
    let info = ClipInfo::try_new(shape, frames).expect("a valid clip");
    let paint = move |at: Position| noisy(at) * step(sample);
    revontulet_testkit::painted_clip(info, FrameProperties::default(), paint)
}

/// Six samples of frame 0 and of frame 4, in steps of the format.
fn some_samples<T: Sample + Into<f32>>(made: &Clip) -> [f32; 12] {
    let (width, height) = (made.info().width, made.info().height);
    let places = [
        (0, 0),
        (13, 7),
        (20, 11),
        (5, height - 3),
        (width - 2, 3),
        (width - 1, height - 1),
    ];
    let frames = [0, 4].map(|n| revontulet_testkit::render_frame(made, n).expect("it renders"));
    std::array::from_fn(|at| {
        let (x, y) = places[at % 6];
        let mut rows = frames[at / 6].rows::<T>(0).expect("the right type");
        rows.nth(y).expect("the row exists")[x].into()
    })
}

const UNEVEN: [(f32, f32); 3] = [(0.0, 20.0), (0.4, 100.0), (1.0, 30.0)];

fn points(points: &[(f32, f32)]) -> Vec<SigmaPoint> {
    let points = points.iter();
    points
        .map(|&(frequency, sigma)| SigmaPoint::new(frequency, sigma))
        .collect()
}

fn by_axis(horizontal: &[(f32, f32)], vertical: &[(f32, f32)], temporal: &[(f32, f32)]) -> Sigma {
    Sigma::ByAxis {
        horizontal: points(horizontal),
        vertical: points(vertical),
        temporal: points(temporal),
    }
}

/// A change to the settings, and the samples that the original makes with it.
type Case = (fn(&mut DfttestSettings), [f32; 12]);

#[test]
fn all_settings_equal_the_original() {
    let clip = clip(SampleFormat::F32, PlaneLayout::Grey, (40, 24), 9);
    let cases: [Case; 31] = [
        (
            |_| (),
            [
                57.5093, 62.3855, 120.9813, 64.4043, 96.3903, 93.6683, 84.603, 88.2788, 138.7097,
                84.3273, 118.3599, 91.8401,
            ],
        ),
        (
            |with| with.sigma = Sigma::Same(60.0),
            [
                64.6438, 64.504, 118.2777, 65.1819, 98.9848, 92.539, 85.484, 88.0667, 136.7307,
                85.5166, 117.5297, 95.8736,
            ],
        ),
        (
            |with| (with.sigma, with.rule) = (Sigma::Same(60.0), Rule::Wiener { power: 0.5 }),
            [
                62.9049, 63.8903, 119.1208, 65.4115, 98.4744, 92.7287, 85.4534, 88.5164, 137.8914,
                85.1056, 117.571, 94.9913,
            ],
        ),
        (
            |with| (with.sigma, with.rule) = (Sigma::Same(60.0), Rule::Wiener { power: 1.7 }),
            [
                66.2325, 65.0129, 117.5139, 65.0134, 99.3358, 92.3242, 85.4866, 87.5031, 135.533,
                85.892, 117.4068, 96.4496,
            ],
        ),
        (
            |with| (with.sigma, with.rule) = (Sigma::Same(60.0), Rule::Threshold),
            [
                59.9029, 62.8133, 120.5386, 65.6527, 97.4861, 93.1482, 85.1621, 88.8741, 139.5043,
                84.578, 117.5161, 93.1029,
            ],
        ),
        (
            |with| (with.sigma, with.rule) = (Sigma::Same(0.4), Rule::Multiply),
            [
                73.9172, 82.2854, 111.5814, 83.4445, 94.0601, 93.4236, 92.8725, 91.593, 117.9348,
                87.931, 111.183, 87.1178,
            ],
        ),
        (
            |with| {
                with.sigma = Sigma::Same(0.3);
                with.rule = Rule::MultiplyRange {
                    least: 20.0,
                    most: 900.0,
                    outside: 0.9,
                };
            },
            [
                67.6788, 64.8751, 116.2775, 67.5083, 97.3995, 89.3319, 84.232, 85.6539, 130.7123,
                87.0053, 115.0301, 93.4288,
            ],
        ),
        (
            |with| {
                with.sigma = Sigma::Same(1.2);
                with.rule = Rule::Enhance {
                    least: 20.0,
                    most: 900.0,
                };
            },
            [
                64.7837, 84.604, 113.6539, 86.474, 91.7523, 100.2556, 92.3041, 96.3465, 118.3218,
                87.253, 112.202, 85.1696,
            ],
        ),
        (
            |with| (with.sigma, with.keeps_mean) = (Sigma::Same(60.0), false),
            [
                64.494, 64.4833, 118.3327, 65.1142, 98.9839, 92.4377, 85.3149, 88.0417, 136.7662,
                85.4629, 117.5593, 95.9131,
            ],
        ),
        (
            |with| (with.sigma, with.frames) = (Sigma::Same(60.0), 0),
            [
                64.0156, 65.543, 117.3714, 64.93, 96.3574, 92.5355, 85.7064, 87.0031, 136.6553,
                85.8545, 116.7958, 95.3991,
            ],
        ),
        (
            |with| {
                (with.sigma, with.frames, with.time_window) = (Sigma::Same(60.0), 2, Window::Hann)
            },
            [
                64.7559, 65.7423, 118.0951, 66.153, 98.0562, 92.2399, 85.7671, 86.7488, 135.2052,
                85.349, 117.1392, 95.8115,
            ],
        ),
        (
            |with| (with.sigma, with.frames) = (Sigma::Same(60.0), 3),
            [
                63.4794, 67.1021, 120.9771, 66.6801, 97.6397, 91.441, 87.1554, 86.8812, 135.6397,
                85.2575, 118.1652, 94.9917,
            ],
        ),
        (
            |with| (with.sigma, with.block_size, with.overlap) = (Sigma::Same(60.0), 12, 6),
            [
                64.749, 62.8345, 119.4969, 67.3798, 99.2693, 93.9143, 84.6502, 88.6401, 138.191,
                87.2438, 118.8474, 97.9935,
            ],
        ),
        (
            |with| (with.sigma, with.overlap) = (Sigma::Same(60.0), 4),
            [
                63.0645, 64.9612, 119.585, 67.7725, 100.0844, 89.3537, 86.7132, 89.9925, 137.9621,
                79.7536, 119.1943, 93.9234,
            ],
        ),
        (
            |with| (with.sigma, with.overlap) = (Sigma::Same(60.0), 0),
            [
                60.3242, 66.1555, 117.3586, 62.3359, 96.566, 92.4028, 85.409, 89.4014, 135.6774,
                81.7287, 118.5381, 95.6552,
            ],
        ),
        (
            |with| (with.sigma, with.block_size, with.overlap) = (Sigma::Same(60.0), 9, 6),
            [
                63.3593, 64.3549, 118.6217, 65.5579, 100.4049, 90.5911, 84.5636, 87.6168, 136.1562,
                85.7762, 118.2054, 96.0777,
            ],
        ),
        (
            |with| (with.sigma, with.block_size, with.overlap) = (Sigma::Same(60.0), 6, 5),
            [
                63.5668, 64.4142, 118.8329, 67.5492, 99.8538, 88.4437, 83.5101, 85.5407, 135.6343,
                85.6823, 117.2719, 94.0218,
            ],
        ),
        (
            |with| with.sigma = by_axis(&UNEVEN, &UNEVEN, &UNEVEN),
            [
                62.2075, 63.7888, 118.7865, 65.5255, 98.5761, 92.5013, 85.2302, 88.6066, 137.9142,
                84.8637, 117.7484, 95.7701,
            ],
        ),
        (
            |with| with.sigma = Sigma::Radial(points(&UNEVEN)),
            [
                65.986, 64.8581, 117.5584, 64.3926, 99.2965, 92.8649, 86.1915, 88.3156, 137.2035,
                85.4413, 117.77, 95.9197,
            ],
        ),
        (
            |with| {
                with.sigma = by_axis(
                    &[(0.0, 5.0), (1.0, 90.0)],
                    &[(0.0, 70.0), (0.5, 200.0), (1.0, 1.0)],
                    &UNEVEN,
                )
            },
            [
                60.7012, 62.9297, 119.0189, 65.1201, 99.0311, 92.216, 85.305, 88.0788, 137.9363,
                85.2396, 118.37, 96.2367,
            ],
        ),
        (
            |with| (with.sigma, with.window) = (Sigma::Same(60.0), Window::Hamming),
            [
                64.7665, 64.655, 118.2525, 65.0279, 98.7402, 92.0329, 85.5682, 88.0378, 136.7849,
                85.3577, 117.4364, 95.5213,
            ],
        ),
        (
            |with| (with.sigma, with.window) = (Sigma::Same(60.0), Window::Blackman),
            [
                64.0483, 64.186, 117.9664, 65.7019, 99.5297, 93.1672, 85.1634, 88.0458, 136.595,
                86.0316, 117.9124, 97.2481,
            ],
        ),
        (
            |with| (with.sigma, with.window) = (Sigma::Same(60.0), Window::BlackmanHarris),
            [
                63.8191, 64.3608, 118.1345, 65.9125, 99.911, 93.4376, 84.5715, 87.6091, 136.5195,
                86.5496, 118.3262, 97.8587,
            ],
        ),
        (
            |with| (with.sigma, with.window) = (Sigma::Same(60.0), Window::Kaiser { beta: 2.5 }),
            [
                64.1544, 64.2198, 117.9489, 65.5329, 99.3761, 92.9412, 85.2186, 87.9888, 136.5641,
                85.855, 117.7493, 96.8922,
            ],
        ),
        (
            |with| (with.sigma, with.window) = (Sigma::Same(60.0), Window::BlackmanHarris7),
            [
                63.2425, 64.7647, 118.4666, 65.9018, 99.9756, 90.351, 84.1978, 86.1871, 136.2585,
                86.0248, 118.8049, 98.2957,
            ],
        ),
        (
            |with| (with.sigma, with.window) = (Sigma::Same(60.0), Window::FlatTop),
            [
                62.9611, 64.2866, 118.9981, 66.0735, 99.7475, 91.4146, 83.7781, 86.9671, 136.6969,
                86.4708, 118.3292, 98.0628,
            ],
        ),
        (
            |with| (with.sigma, with.window) = (Sigma::Same(60.0), Window::Rectangular),
            [
                63.0221, 65.0101, 117.9895, 63.4667, 96.6427, 89.9541, 84.2071, 87.2332, 137.0166,
                82.0868, 117.0701, 94.8513,
            ],
        ),
        (
            |with| (with.sigma, with.window) = (Sigma::Same(60.0), Window::Bartlett),
            [
                64.3881, 65.0881, 119.1146, 65.1731, 98.3943, 92.0164, 85.1113, 88.1601, 136.4818,
                85.3774, 117.6438, 94.8917,
            ],
        ),
        (
            |with| (with.sigma, with.window) = (Sigma::Same(60.0), Window::BartlettHann),
            [
                63.4956, 64.7812, 118.6367, 63.8337, 97.7049, 92.0525, 84.8861, 87.4674, 136.1949,
                85.4894, 117.5779, 95.1993,
            ],
        ),
        (
            |with| (with.sigma, with.window) = (Sigma::Same(60.0), Window::Nuttall),
            [
                63.8009, 64.3781, 118.1358, 65.9152, 99.9151, 93.4025, 84.543, 87.5773, 136.507,
                86.5663, 118.3408, 97.8736,
            ],
        ),
        (
            |with| (with.sigma, with.window) = (Sigma::Same(60.0), Window::BlackmanNuttall),
            [
                63.8432, 64.3416, 118.1309, 65.9023, 99.903, 93.4672, 84.6188, 87.6624, 136.5344,
                86.5109, 118.308, 97.8294,
            ],
        ),
    ];
    for (change, expected) in cases {
        let mut settings = DfttestSettings::default();
        change(&mut settings);
        let made = clip.clone().dfttest(&settings).expect("valid");
        let found = some_samples::<f32>(&made).map(|sample| sample * 255.0);
        for (found, expected) in found.iter().zip(expected) {
            // In steps of 8-bit video. Both calculate with floats.
            let distance = (found - expected).abs();
            assert!(distance < 0.002, "{settings:?}: {found} is not {expected}");
        }
        // Shown if the check fails.
        println!("{settings:?}");
        // In 40ths of a step. A frequency right at the limit can be kept on one side and
        // removed on the other.
        let is_sharp = settings.rule == Rule::Threshold;
        revontulet_testkit::check_gpu(&made, if is_sharp { 1e-3 } else { 1e-4 });
    }
}

#[test]
fn whole_numbers_equal_the_original() {
    let mut settings = DfttestSettings::default();
    settings.sigma = Sigma::Same(60.0);
    let made = |sample| {
        let clip = clip(sample, PlaneLayout::Grey, (41, 23), 9);
        clip.dfttest(&settings).expect("valid")
    };
    assert_eq!(
        some_samples::<u8>(&made(SampleFormat::U8)),
        [
            65.0, 64.0, 118.0, 63.0, 103.0, 79.0, 85.0, 88.0, 137.0, 79.0, 127.0, 105.0
        ]
    );
    assert_eq!(
        some_samples::<u16>(&made(SampleFormat::U10)),
        [
            259.0, 257.0, 472.0, 251.0, 411.0, 318.0, 342.0, 353.0, 547.0, 316.0, 508.0, 419.0
        ]
    );
}

#[test]
fn all_formats_are_the_same_on_the_gpu() {
    for sample in [
        SampleFormat::U8,
        SampleFormat::U10,
        SampleFormat::U16,
        SampleFormat::F32,
    ] {
        for layout in [PlaneLayout::Yuv420, PlaneLayout::Yuv422, PlaneLayout::Rgb] {
            let clip = clip(sample, layout, (54, 38), 3);
            let mut settings = DfttestSettings::default();
            settings.sigma = Sigma::Same(40.0);
            let made = clip.dfttest(&settings).expect("valid");
            // Halves can be rounded to either side.
            let is_float = sample == SampleFormat::F32;
            revontulet_testkit::check_gpu(&made, if is_float { 2e-5 } else { 1.0 });
        }
    }
}

/// With a strength of 0 nothing changes, up to every edge, whatever the blocks are.
#[test]
fn no_strength_changes_nothing() {
    for (width, height) in [(1, 1), (2, 3), (7, 15), (29, 23), (47, 16)] {
        for (block_size, overlap) in [(16, 12), (16, 4), (16, 0), (9, 6), (7, 3), (2, 1), (64, 32)]
        {
            let clip = clip(SampleFormat::U8, PlaneLayout::Grey, (width, height), 2);
            let mut settings = DfttestSettings::default();
            settings.sigma = Sigma::Same(0.0);
            (settings.block_size, settings.overlap) = (block_size, overlap);
            let made = clip.clone().dfttest(&settings).expect("valid");
            for n in 0..2 {
                let render = |clip| revontulet_testkit::render_frame(clip, n).expect("it renders");
                let difference =
                    revontulet_testkit::first_difference(&render(&made), &render(&clip));
                assert_eq!(
                    difference, None,
                    "{width}x{height}, {block_size}, {overlap}"
                );
            }
            revontulet_testkit::check_gpu(&made, 0.0);
        }
    }
}

#[test]
fn planes_can_be_left_out() {
    let clip = clip(SampleFormat::U8, PlaneLayout::Yuv420, (48, 32), 3);
    let mut settings = DfttestSettings::default();
    settings.planes = [true, false, true];
    let made = clip.clone().dfttest(&settings).expect("valid");
    let render = |clip| revontulet_testkit::render_frame(clip, 1).expect("it renders");
    let (before, after) = (render(&clip), render(&made));
    let is_same = [0, 1, 2].map(|plane| {
        let after = after.rows::<u8>(plane).expect("bytes");
        after.eq(before.rows::<u8>(plane).expect("bytes"))
    });
    assert_eq!(is_same, [false, true, false]);
    revontulet_testkit::check_gpu(&made, 1.0);
}

/// Gives each frame of a clip its own properties.
struct Stated {
    info: ClipInfo,
    properties: Vec<FrameProperties>,
}

impl Filter for Stated {
    fn name(&self) -> &'static str {
        "stated"
    }

    fn output(&self) -> &ClipInfo {
        &self.info
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
    }

    fn render(&self, n: usize, inputs: &Inputs, _: &RenderContext<'_>) -> Result<Frame> {
        let properties = self.properties[n].clone();
        Ok(inputs.get(0, n)?.with_properties(properties))
    }
}

/// Frames of other colours and interlaced ones do not help: the current one takes their
/// place. An interlaced frame itself is an error.
#[test]
fn unlike_frames_are_left_out() {
    let clip = clip(SampleFormat::F32, PlaneLayout::Grey, (24, 24), 3);
    let mut coloured = FrameProperties::default();
    coloured.colour.primaries = ColourPrimaries::Bt2020;
    let mut interlaced = FrameProperties::default();
    interlaced.field_order = FieldOrder::TopFirst;
    let filter = Stated {
        info: clip.info().clone(),
        properties: vec![coloured, FrameProperties::default(), interlaced],
    };
    let unlike = Clip::from_filter(vec![clip.clone()], filter);
    let mut settings = DfttestSettings::default();
    settings.sigma = Sigma::Same(60.0);
    let made = unlike.dfttest(&settings).expect("valid");
    // A clip that repeats the middle frame.
    let mut info = clip.info().clone();
    info.frame_count = 3;
    let still = revontulet_testkit::painted_clip(info, FrameProperties::default(), |at| {
        let mut at = at;
        at.frame = 1;
        noisy(at) * step(SampleFormat::F32)
    });
    let still = still.dfttest(&settings).expect("valid");
    let render = |clip| revontulet_testkit::render_frame(clip, 1).expect("it renders");
    let difference = revontulet_testkit::first_difference(&render(&made), &render(&still));
    assert_eq!(difference, None);
    let error = revontulet_testkit::render_frame(&made, 2).expect_err("it is interlaced");
    assert!(error.to_string().contains("interlaced"), "{error}");
    revontulet_testkit::check_gpu_refuses(&made, 2, "interlaced");
    // All frames of this one can be made, so the GPU's can be compared.
    let mut coloured = FrameProperties::default();
    coloured.colour.primaries = ColourPrimaries::Bt2020;
    let filter = Stated {
        info: clip.info().clone(),
        properties: vec![coloured.clone(), FrameProperties::default(), coloured],
    };
    let made = Clip::from_filter(vec![clip], filter).dfttest(&settings);
    revontulet_testkit::check_gpu(&made.expect("valid"), 1e-4);
}

/// Noise of nothing but the ends of the range makes numbers beyond them.
#[test]
fn whole_numbers_stay_in_their_range() {
    let shape = FrameShape::new(SampleFormat::U10, PlaneLayout::Grey, 40, 24);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let paint = |at: Position| {
        if scrambled(at.x, at.y) % 5 < 2 {
            0.0
        } else {
            1023.0
        }
    };
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    let mut settings = DfttestSettings::default();
    settings.sigma = Sigma::Same(5000.0);
    let made = clip.dfttest(&settings).expect("valid");
    let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
    let rows = frame.rows::<u16>(0).expect("the right type");
    let largest = rows.flatten().copied().max();
    assert_eq!(largest, Some(1023));
    revontulet_testkit::check_gpu(&made, 1.0);
}

/// A step between two points at one frequency: that frequency belongs to the upper one.
#[test]
fn steps_of_sigma_begin_at_their_frequency() {
    let clip = clip(SampleFormat::F32, PlaneLayout::Grey, (40, 24), 1);
    let made = |step: f32| {
        let mut settings = DfttestSettings::default();
        settings.block_size = 20;
        settings.overlap = 10;
        let horizontal = [(0.0, 1.0), (step, 1.0), (step, 1e6), (1.0, 1e6)];
        let flat = [(0.0, 1.0), (1.0, 1.0)];
        settings.sigma = by_axis(&horizontal, &flat, &flat);
        let made = clip.clone().dfttest(&settings).expect("valid");
        revontulet_testkit::render_frame(&made, 0).expect("it renders")
    };
    for tenths in 1_u8..10 {
        let at = f32::from(tenths) / 10.0;
        let difference = revontulet_testkit::first_difference(&made(at), &made(at - 0.05));
        assert_eq!(difference, None, "{at}");
    }
}

/// A wrong setting, and the name of the argument that the error gives.
type Wrong = (fn(&mut DfttestSettings), &'static str);

#[test]
fn wrong_settings_are_refused() {
    let clip = clip(SampleFormat::U8, PlaneLayout::Grey, (16, 16), 1);
    let wrong: [Wrong; 15] = [
        (
            |with| (with.window, with.overlap) = (Window::FlatTop, 0),
            "window",
        ),
        (|with| with.block_size = 1, "block_size"),
        (|with| with.block_size = 65, "block_size"),
        (|with| with.overlap = 16, "overlap"),
        (|with| with.overlap = 11, "overlap"),
        (|with| (with.block_size, with.overlap) = (32, 31), "overlap"),
        (|with| with.frames = 7, "frames"),
        (
            |with| with.window = Window::Kaiser { beta: f64::NAN },
            "window",
        ),
        (
            |with| with.time_window = Window::Kaiser { beta: -1.0 },
            "time_window",
        ),
        (|with| with.rule = Rule::Wiener { power: 0.0 }, "rule"),
        (
            |with| {
                with.rule = Rule::Enhance {
                    least: 2.0,
                    most: 1.0,
                };
            },
            "rule",
        ),
        (|with| with.sigma = Sigma::Same(-1.0), "sigma"),
        (|with| with.sigma = Sigma::Radial(Vec::new()), "sigma"),
        (
            |with| with.sigma = Sigma::Radial(points(&[(0.0, 1.0)])),
            "sigma",
        ),
        (
            |with| with.sigma = Sigma::Radial(points(&[(0.0, 1.0), (1.5, 1.0), (1.0, 1.0)])),
            "sigma",
        ),
    ];
    for (change, name) in wrong {
        let mut settings = DfttestSettings::default();
        change(&mut settings);
        let error = clip.clone().dfttest(&settings).expect_err(name);
        let Error::InvalidArgument { argument, .. } = error else {
            panic!("{name}: {error}");
        };
        assert_eq!(argument, name);
    }
}

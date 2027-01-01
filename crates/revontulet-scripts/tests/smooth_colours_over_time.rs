//! `smooth_colours_over_time` against what mode 0 of Cnr4 of zsmooth makes.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_filters::FiltersExt;
use revontulet_scripts::ColourDistanceWeight;
use revontulet_scripts::ColourFalloff;
use revontulet_scripts::ColoursOverTimeSettings;
use revontulet_scripts::ScriptsExt;

type Change = fn(&mut ColoursOverTimeSettings);

const WIDTH: usize = 64;
const HEIGHT: usize = 48;
const FRAMES: usize = 7;

/// A picture that stands still in noise, and from frame 4 on is 60 steps brighter, which is another
/// scene. Without that, no two frames differ by more than 34 steps in Y and 46 in U and V, as the
/// original counts samples again that differ by more than the limits. In 8 bits.
const SOURCE: &[u8] = include_bytes!("data/cnr_src.u8");
/// The same with a third of the noise.
const GUIDE: &[u8] = include_bytes!("data/cnr_guide.u8");

fn step(sample: SampleFormat) -> f32 {
    sample
        .max_value()
        .map_or(1.0 / 255.0, |most| (f32::from(most) + 1.0) / 256.0)
}

fn clip(data: &'static [u8], sample: SampleFormat, layout: PlaneLayout) -> Clip {
    let info = ClipInfo::try_new(FrameShape::new(sample, layout, WIDTH, HEIGHT), FRAMES);
    let info = info.expect("a valid clip");
    let size = info.plane_size(1);
    let shrinks = size.map_or([1, 1], |size| [WIDTH / size.width, HEIGHT / size.height]);
    revontulet_testkit::painted_clip(info, FrameProperties::default(), move |at| {
        let [across, down] = if at.plane == 0 { [1, 1] } else { shrinks };
        let row = (at.frame * 3 + at.plane) * HEIGHT + at.y * down;
        let number = f32::from(data[row * WIDTH + at.x * across]);
        let is_centred = at.plane > 0 && sample == SampleFormat::F32;
        (number - if is_centred { 128.0 } else { 0.0 }) * step(sample)
    })
}

/// Samples of a plane, in steps of 8-bit video.
fn samples(clip: &Clip, frame: usize, plane: usize) -> Vec<f32> {
    let frame = revontulet_testkit::render_frame(clip, frame).expect("it renders");
    match clip.info().sample {
        SampleFormat::U8 => {
            let rows = frame.rows::<u8>(plane).expect("8 bits");
            rows.flatten().map(|&at| f32::from(at)).collect()
        }
        SampleFormat::F32 => {
            let zero = if plane == 0 { 0.0 } else { 128.0 };
            let rows = frame.rows::<f32>(plane).expect("floats");
            rows.flatten().map(|at| at * 255.0 + zero).collect()
        }
        _ => {
            let rows = frame.rows::<u16>(plane).expect("16 bits");
            rows.flatten().map(|&at| f32::from(at) / 256.0).collect()
        }
    }
}

struct Case {
    name: &'static str,
    change: Change,
    /// U and V of frame 3 as the original makes them, of 4:4:4 in 8 and 16 bits and of 4:2:0 in 8.
    whole: &'static [u8],
    fine: &'static [u8],
    quarter: &'static [u8],
}

const CASES: [Case; 6] = [
    Case {
        name: "default",
        change: |_| (),
        whole: include_bytes!("data/cnr_default_444.u8"),
        fine: include_bytes!("data/cnr_default_444.u16"),
        quarter: include_bytes!("data/cnr_default_420.u8"),
    },
    Case {
        name: "root",
        change: |settings| {
            settings.frames = 3;
            settings.brightness.falloff = ColourFalloff::Even;
            settings.u.falloff = ColourFalloff::Late;
            settings.v.falloff = ColourFalloff::Late;
            settings.distance = ColourDistanceWeight::Root;
        },
        whole: include_bytes!("data/cnr_root_444.u8"),
        fine: include_bytes!("data/cnr_root_444.u16"),
        quarter: include_bytes!("data/cnr_root_420.u8"),
    },
    Case {
        name: "fraction",
        change: |settings| {
            settings.frames = 1;
            settings.distance = ColourDistanceWeight::Fraction;
            settings.brightness.most_difference = 40.0;
            settings.brightness.strength = 150.0 / 256.0;
            settings.u.most_difference = 60.0;
            settings.u.strength = 120.0 / 256.0;
        },
        whole: include_bytes!("data/cnr_fraction_444.u8"),
        fine: include_bytes!("data/cnr_fraction_444.u16"),
        quarter: include_bytes!("data/cnr_fraction_420.u8"),
    },
    Case {
        name: "guided",
        change: |_| (),
        whole: include_bytes!("data/cnr_guided_444.u8"),
        fine: include_bytes!("data/cnr_guided_444.u16"),
        quarter: include_bytes!("data/cnr_guided_420.u8"),
    },
    Case {
        name: "sine",
        change: |settings| {
            settings.frames = 3;
            settings.u.falloff = ColourFalloff::Late;
            settings.v.falloff = ColourFalloff::Late;
            settings.distance = ColourDistanceWeight::Sine;
        },
        whole: include_bytes!("data/cnr_sine_444.u8"),
        fine: include_bytes!("data/cnr_sine_444.u16"),
        quarter: include_bytes!("data/cnr_sine_420.u8"),
    },
    Case {
        name: "power",
        change: |settings| {
            settings.brightness.power = 2.0;
            settings.u.power = 0.5;
            settings.v.power = 1.5;
        },
        whole: include_bytes!("data/cnr_power_444.u8"),
        fine: include_bytes!("data/cnr_power_444.u16"),
        quarter: include_bytes!("data/cnr_power_420.u8"),
    },
];

#[test]
fn it_is_close_to_the_original() {
    for case in &CASES {
        for (expected, sample, layout) in [
            (case.whole, SampleFormat::U8, PlaneLayout::Yuv444),
            (case.fine, SampleFormat::U16, PlaneLayout::Yuv444),
            (case.quarter, SampleFormat::U8, PlaneLayout::Yuv420),
        ] {
            let mut settings = ColoursOverTimeSettings::default();
            (case.change)(&mut settings);
            // As floats, so that nothing is rounded here.
            let floats = SampleFormat::F32;
            if case.name == "guided" {
                settings.guide = Some(clip(GUIDE, floats, layout));
            }
            let expected: Vec<f32> = if sample == SampleFormat::U8 {
                expected.iter().map(|&at| f32::from(at)).collect()
            } else {
                let numbers = expected.as_chunks::<2>().0.iter();
                numbers
                    .map(|&number| f32::from(u16::from_le_bytes(number)) / 256.0)
                    .collect()
            };

            let made = clip(SOURCE, floats, layout);
            let made = made.smooth_colours_over_time(&settings).expect("valid");
            revontulet_testkit::check_gpu(&made, 1e-4);
            let found = [samples(&made, 3, 1), samples(&made, 3, 2)].concat();
            assert_eq!(found.len(), expected.len(), "both planes");
            let off = found.iter().zip(&expected).map(|(a, b)| (a - b).abs());
            let worst = off.fold(0.0, f32::max);
            // The original rounds each frame's share, and then the mean. In 16 bits it takes the
            // weights for whole steps of 8-bit video.
            let most = if sample == SampleFormat::U8 { 1.0 } else { 0.2 };
            assert!(worst < most, "{} {sample:?} {layout:?}: {worst}", case.name);
        }
    }
}

#[test]
fn every_format_gives_the_same() {
    for layout in [
        PlaneLayout::Yuv444,
        PlaneLayout::Yuv422,
        PlaneLayout::Yuv420,
    ] {
        // Without a guide two distances fit into a formula, and with one a single one.
        for (frames, guide) in [(3, None), (10, Some(GUIDE))] {
            let made = |sample| {
                let mut settings = ColoursOverTimeSettings::default();
                settings.frames = frames;
                settings.guide = guide.map(|guide| clip(guide, sample, layout));
                let made = clip(SOURCE, sample, layout).smooth_colours_over_time(&settings);
                made.expect("valid settings")
            };
            let exact = made(SampleFormat::F32);
            revontulet_testkit::check_gpu(&exact, 1e-4);
            for (sample, most) in [(SampleFormat::U8, 0.501), (SampleFormat::U16, 0.01)] {
                let made = made(sample);
                for plane in [1, 2] {
                    let found = samples(&made, 2, plane);
                    let mut pairs = found.iter().zip(samples(&exact, 2, plane));
                    let is_same = pairs.all(|(found, exact)| (found - exact).abs() <= most);
                    assert!(is_same, "{layout:?} {sample:?} plane {plane}");
                }
                let source = clip(SOURCE, sample, layout);
                assert_eq!(samples(&made, 2, 0), samples(&source, 2, 0), "brightness");
                revontulet_testkit::check_gpu(&made, 1.0);
            }
        }
    }
}

/// Flat frames of these colours.
fn flat(colours: &'static [[f32; 3]]) -> Clip {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Yuv444, 16, 16);
    let info = ClipInfo::try_new(shape, colours.len()).expect("a valid clip");
    revontulet_testkit::painted_clip(info, FrameProperties::default(), |at| {
        let zero = if at.plane == 0 { 0.0 } else { 128.0 };
        (colours[at.frame][at.plane] - zero) / 255.0
    })
}

/// U of the frames of a flat clip.
fn smoothed(colours: &'static [[f32; 3]], change: Change) -> Vec<f32> {
    let mut settings = ColoursOverTimeSettings::default();
    settings.brightness.strength = 1.0;
    settings.frames = 1;
    change(&mut settings);
    let made = flat(colours).smooth_colours_over_time(&settings);
    let made = made.expect("valid settings");
    (0..colours.len())
        .map(|frame| samples(&made, frame, 1)[0])
        .collect()
}

fn check(found: &[f32], expected: &[f32]) {
    assert_eq!(found.len(), expected.len(), "{found:?}");
    let mut pairs = found.iter().zip(expected);
    let is_same = pairs.all(|(found, expected)| (found - expected).abs() < 0.01);
    assert!(is_same, "found {found:?}, not {expected:?}");
}

/// The original mixes 75 % of a U that differs by 95 steps in again.
#[test]
fn what_differs_by_more_than_the_limit_does_not_count() {
    let jumps = &[
        [50.0, 50.0, 128.0],
        [50.0, 97.0, 128.0],
        [50.0, 192.0, 128.0],
    ];
    check(&smoothed(jumps, |_| ()), &[50.0, 97.0, 192.0]);
    // Only 20 steps of brightness too much.
    let brighter = &[
        [50.0, 100.0, 128.0],
        [70.0, 110.0, 128.0],
        [50.0, 100.0, 128.0],
    ];
    let narrow: Change = |settings| settings.brightness.most_difference = 20.0;
    check(&smoothed(brighter, narrow), &[100.0, 110.0, 100.0]);
}

/// Half the limit apart, U counts half with an even falloff and 85.36 % with a late one. Beyond the
/// ends there is no change, so one neighbour counts half.
#[test]
fn alike_colours_are_mixed_by_their_difference() {
    let colours = &[
        [50.0, 100.0, 128.0],
        [50.0, 120.0, 128.0],
        [50.0, 100.0, 128.0],
    ];
    let even: Change = |settings| settings.u.most_difference = 40.0;
    check(&smoothed(colours, even), &[105.0, 110.0, 105.0]);
    let late: Change = |settings| {
        settings.u.most_difference = 40.0;
        settings.u.falloff = ColourFalloff::Late;
    };
    check(&smoothed(colours, late), &[108.536, 102.929, 108.536]);
}

/// From one scene to the next the brightness changes by 30, which is within its limit.
#[test]
fn scenes_are_not_mixed() {
    let scenes = &[
        [50.0, 100.0, 128.0],
        [50.0, 100.0, 128.0],
        [80.0, 110.0, 128.0],
        [80.0, 110.0, 128.0],
    ];
    let wide: Change = |settings| {
        settings.frames = 3;
        settings.brightness.most_difference = 255.0;
    };
    check(&smoothed(scenes, wide), &[100.0, 100.0, 110.0, 110.0]);
    let one_scene: Change = |settings| {
        settings.frames = 3;
        settings.brightness.most_difference = 255.0;
        settings.scene_threshold = None;
    };
    let found = smoothed(scenes, one_scene);
    assert!(found[1] > 101.0 && found[2] < 109.0, "mixed: {found:?}");
    assert!(found[0] > 101.0 && found[3] < 109.0, "mixed: {found:?}");
}

/// U is 100, and 120 in all other frames. With a late falloff and a limit of 40 they count
/// 85.36 %, times their distance: a half, a third and a quarter on each side.
#[test]
fn frames_count_by_their_distance() {
    const OTHER: [f32; 3] = [50.0, 120.0, 128.0];
    const THIS: [f32; 3] = [50.0, 100.0, 128.0];
    let colours = &[OTHER, OTHER, OTHER, THIS, OTHER, OTHER, OTHER];
    let found = smoothed(colours, |settings| {
        settings.frames = 3;
        settings.u.most_difference = 40.0;
        settings.u.falloff = ColourFalloff::Late;
        settings.distance = ColourDistanceWeight::Fraction;
    });
    check(&found[3..4], &[106.165]);
}

/// Frames far apart count, and the first one is 10 frames before the last.
#[test]
fn ten_frames_are_mixed() {
    const FIRST: [f32; 3] = [50.0, 120.0, 128.0];
    const LATER: [f32; 3] = [50.0, 100.0, 128.0];
    let colours = &[
        FIRST, LATER, LATER, LATER, LATER, LATER, LATER, LATER, LATER, LATER, LATER, LATER,
    ];
    for guided in [false, true] {
        let mut settings = ColoursOverTimeSettings::default();
        settings.brightness.strength = 1.0;
        settings.frames = 10;
        settings.u.most_difference = 40.0;
        settings.guide = guided.then(|| flat(colours));
        let made = flat(colours).smooth_colours_over_time(&settings);
        let made = made.expect("valid settings");
        let found: Vec<f32> = (0..12).map(|frame| samples(&made, frame, 1)[0]).collect();
        // Half the limit apart, so each other frame counts half, of 20.
        let mut expected = [100.5; 12];
        (expected[0], expected[11]) = (115.0, 100.0);
        check(&found, &expected);
    }
}

/// The guide is one scene, and the clip two.
#[test]
fn scenes_are_those_of_the_clip() {
    let mut settings = ColoursOverTimeSettings::default();
    settings.guide = Some(flat(&[[50.0, 100.0, 128.0], [50.0, 100.0, 128.0]]));
    let source = flat(&[[50.0, 100.0, 128.0], [150.0, 110.0, 128.0]]);
    let made = source.smooth_colours_over_time(&settings);
    let made = made.expect("valid settings");
    let found = [samples(&made, 0, 1)[0], samples(&made, 1, 1)[0]];
    check(&found, &[100.0, 110.0]);
}

#[test]
fn a_sample_that_is_no_number_stays_in_its_frame() {
    let colours = &[
        [50.0, 100.0, 128.0],
        [50.0, f32::NAN, 128.0],
        [50.0, 110.0, 128.0],
    ];
    let found = smoothed(colours, |settings| settings.frames = 2);
    assert!(found[1].is_nan(), "{found:?}");
    assert!(found[0] > 100.0 && found[0] < 110.0, "{found:?}");
    assert!(found[2] > 100.0 && found[2] < 110.0, "{found:?}");
}

#[test]
fn interlaced_frames_are_refused_where_rows_would_mix() {
    for (layout, is_refused) in [(PlaneLayout::Yuv444, false), (PlaneLayout::Yuv420, true)] {
        let source = clip(SOURCE, SampleFormat::U8, layout);
        let source = source.set_field_order(FieldOrder::TopFirst);
        let made = source.smooth_colours_over_time(&ColoursOverTimeSettings::default());
        let made = revontulet_testkit::render_frame(&made.expect("valid settings"), 1);
        assert_eq!(made.is_err(), is_refused, "{layout:?}");
    }
}

#[test]
fn what_cannot_be_done_is_refused() {
    let changes: [(Change, &str); 12] = [
        (|settings| settings.u.power = 0.09, "invalid u"),
        (|settings| settings.v.power = 10.1, "invalid v"),
        (
            |settings| settings.brightness.power = f32::NAN,
            "invalid brightness",
        ),
        (|settings| settings.frames = 0, "invalid frames"),
        (|settings| settings.frames = 11, "invalid frames"),
        (
            |settings| settings.brightness.most_difference = 0.0,
            "invalid brightness",
        ),
        (
            |settings| settings.u.most_difference = f32::NAN,
            "invalid u",
        ),
        (|settings| settings.v.most_difference = 256.0, "invalid v"),
        (|settings| settings.v.strength = 1.1, "invalid v"),
        (|settings| settings.u.strength = -0.1, "invalid u"),
        (
            |settings| settings.scene_threshold = Some(-1.0),
            "invalid scene_threshold",
        ),
        (
            |settings| {
                settings.guide = Some(clip(GUIDE, SampleFormat::U8, PlaneLayout::Yuv444));
            },
            "invalid guide",
        ),
    ];
    for (change, part) in changes {
        let mut settings = ColoursOverTimeSettings::default();
        change(&mut settings);
        let source = clip(SOURCE, SampleFormat::U8, PlaneLayout::Yuv420);
        let error = source.smooth_colours_over_time(&settings);
        let error = error.expect_err("out of range").to_string();
        assert!(error.contains(part), "{error}");
    }
    let rgb = clip(SOURCE, SampleFormat::U8, PlaneLayout::Rgb);
    let grey = rgb.clone().plane(0).expect("a plane");
    for source in [rgb, grey] {
        let error = source.smooth_colours_over_time(&ColoursOverTimeSettings::default());
        let error = error.expect_err("no brightness and colours").to_string();
        assert!(error.contains("smooth_colours_over_time"), "{error}");
    }
}

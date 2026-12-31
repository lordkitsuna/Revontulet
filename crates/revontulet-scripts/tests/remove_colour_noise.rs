//! `remove_colour_noise` against what CCD of zsmooth makes.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_scripts::ColourNoiseSettings;
use revontulet_scripts::ScriptsExt;
use revontulet_testkit::Position;

const WIDTH: usize = 128;
const HEIGHT: usize = 96;
const FRAMES: usize = 3;

/// Noisy colours, and the same picture with a third of the noise. In 8 bits.
const SOURCE: &[u8] = include_bytes!("data/colour_noise_src.u8");
const GUIDE: &[u8] = include_bytes!("data/colour_noise_guide.u8");

/// The middle frame of `SOURCE`, taken for RGB, as the original cleans it.
const RGB: &[u8] = include_bytes!("data/ccd_rgb.u8");

fn clip(data: &'static [u8], sample: SampleFormat, layout: PlaneLayout) -> Clip {
    let info = ClipInfo::try_new(FrameShape::new(sample, layout, WIDTH, HEIGHT), FRAMES);
    let info = info.expect("a valid clip");
    let size = info.plane_size(1).expect("it has colours");
    let shrinks = [WIDTH / size.width, HEIGHT / size.height];
    let step = sample
        .max_value()
        .map_or(1.0 / 255.0, |most| (f32::from(most) + 1.0) / 256.0);
    revontulet_testkit::painted_clip(info, FrameProperties::default(), move |at| {
        let is_colour = at.plane > 0 && layout != PlaneLayout::Rgb;
        let [across, down] = if at.plane > 0 { shrinks } else { [1, 1] };
        let row = (at.frame * 3 + at.plane) * HEIGHT + at.y * down;
        let number = f32::from(data[row * WIDTH + at.x * across]);
        if is_colour && sample == SampleFormat::F32 {
            (number - 128.0) * step
        } else {
            number * step
        }
    })
}

/// Samples of one plane of the middle frame, in steps of 8-bit video.
fn samples(clip: &Clip, plane: usize) -> Vec<f32> {
    let frame = revontulet_testkit::render_frame(clip, 1).expect("it renders");
    match clip.info().sample {
        SampleFormat::U8 => {
            let rows = frame.rows::<u8>(plane).expect("8 bits");
            rows.flatten().map(|&at| f32::from(at)).collect()
        }
        _ => {
            let rows = frame.rows::<f32>(plane).expect("floats");
            let is_centred = plane > 0 && clip.info().layout != PlaneLayout::Rgb;
            let zero = if is_centred { 128.0 } else { 0.0 };
            rows.flatten().map(|at| at * 255.0 + zero).collect()
        }
    }
}

/// U and V in steps of 8-bit video.
fn numbers(bytes: &[u8], sample: SampleFormat) -> Vec<f32> {
    if sample == SampleFormat::U8 {
        return bytes.iter().map(|&at| f32::from(at)).collect();
    }
    let numbers = bytes.as_chunks::<4>().0.iter();
    numbers
        .map(|&number| f32::from_le_bytes(number) * 255.0 + 128.0)
        .collect()
}

type Change = fn(&mut ColourNoiseSettings);

struct Case {
    name: &'static str,
    /// The original cuts what it compares with in whole numbers, a third of the square of the
    /// threshold, to a whole number. This threshold is just below it.
    whole_threshold: f32,
    change: Change,
    /// The original mirrors the picture at its edges, so it differs this close to them.
    edge: usize,
    /// What the original makes of 4:4:4 in 8 bits, and of 4:4:4 and 4:2:0 in floats.
    whole: &'static [u8],
    full: &'static [u8],
    quarter: &'static [u8],
}

const CASES: [Case; 4] = [
    Case {
        name: "default",
        whole_threshold: 3.7,
        change: |_| (),
        edge: 8,
        whole: include_bytes!("data/ccd_default_444.u8"),
        full: include_bytes!("data/ccd_default_444.f32"),
        quarter: include_bytes!("data/ccd_default_420.f32"),
    },
    Case {
        name: "strong",
        whole_threshold: 24.95,
        change: |settings| {
            settings.threshold = 25.0;
            settings.scale = Some(1.5);
            settings.places.far = true;
        },
        edge: 18,
        whole: include_bytes!("data/ccd_strong_444.u8"),
        full: include_bytes!("data/ccd_strong_444.f32"),
        quarter: include_bytes!("data/ccd_strong_420.f32"),
    },
    Case {
        name: "time",
        whole_threshold: 24.95,
        change: |settings| {
            settings.threshold = 25.0;
            settings.frames = 1;
        },
        edge: 8,
        whole: include_bytes!("data/ccd_time_444.u8"),
        full: include_bytes!("data/ccd_time_444.f32"),
        quarter: include_bytes!("data/ccd_time_420.f32"),
    },
    Case {
        name: "guided",
        whole_threshold: 7.85,
        change: |settings| settings.threshold = 8.0,
        edge: 8,
        whole: include_bytes!("data/ccd_guided_444.u8"),
        full: include_bytes!("data/ccd_guided_444.f32"),
        quarter: include_bytes!("data/ccd_guided_420.f32"),
    },
];

/// How many samples away from the edges are more than `most` steps of 8-bit video off.
fn count_off(made: &Clip, planes: &[usize], expected: &[f32], edge: usize, most: f32) -> usize {
    let size = made.info().plane_size(1).expect("it has colours");
    let length = size.width * size.height;
    assert_eq!(
        expected.len(),
        planes.len() * length,
        "all planes are there"
    );
    let mut off = 0;
    for (&plane, expected) in planes.iter().zip(expected.chunks_exact(length)) {
        let found = samples(made, plane);
        for y in edge..size.height - edge {
            for x in edge..size.width - edge {
                let at = y * size.width + x;
                off += usize::from((found[at] - expected[at]).abs() > most);
            }
        }
    }
    off
}

/// The original rounds exact halves up or down as its fast division has it. So its whole numbers
/// are held to means that were not rounded, which is as strict.
const HALF: f32 = 0.501;

/// Whole numbers are cleaned as floats here, so that they are not rounded.
fn made(case: &Case, sample: SampleFormat, layout: PlaneLayout) -> Clip {
    let mut settings = ColourNoiseSettings::default();
    settings.scale = Some(1.0);
    (case.change)(&mut settings);
    if case.name == "guided" {
        settings.guide = Some(clip(GUIDE, sample, layout));
    }
    if sample == SampleFormat::U8 {
        settings.threshold = case.whole_threshold;
        let floats = SampleFormat::F32;
        settings.guide = settings.guide.map(|_| clip(GUIDE, floats, layout));
        let source = clip(SOURCE, floats, layout);
        return source.remove_colour_noise(&settings).expect("valid");
    }
    let source = clip(SOURCE, sample, layout);
    source
        .remove_colour_noise(&settings)
        .expect("valid settings")
}

#[test]
fn it_equals_the_original() {
    for case in &CASES {
        for (expected, sample, layout) in [
            (case.whole, SampleFormat::U8, PlaneLayout::Yuv444),
            (case.full, SampleFormat::F32, PlaneLayout::Yuv444),
            (case.quarter, SampleFormat::F32, PlaneLayout::Yuv420),
        ] {
            let made = made(case, sample, layout);
            let expected = numbers(expected, sample);
            let most = if sample == SampleFormat::U8 {
                HALF
            } else {
                1e-3
            };
            let off = count_off(&made, &[1, 2], &expected, case.edge, most);
            // The original rounds the mean over three frames to a whole number.
            let is_rounded = case.name == "time" && sample == SampleFormat::U8;
            let allowed = if is_rounded { 5 } else { 0 };
            assert!(
                off <= allowed,
                "{} {sample:?} {layout:?}: {off} differ",
                case.name
            );
            revontulet_testkit::check_gpu(&made, 1e-3);
        }
    }
}

/// Only here do places to the side and below differ.
#[test]
fn colours_of_half_the_width_equal_the_original() {
    let expected: [(&str, &[u8]); 2] = [
        ("strong", include_bytes!("data/ccd_strong_422.f32")),
        ("time", include_bytes!("data/ccd_time_422.f32")),
    ];
    for (name, expected) in expected {
        let case = CASES.iter().find(|case| case.name == name);
        let case = case.expect("there is such a case");
        let made = made(case, SampleFormat::F32, PlaneLayout::Yuv422);
        let expected = numbers(expected, SampleFormat::F32);
        let off = count_off(&made, &[1, 2], &expected, case.edge, 1e-3);
        assert_eq!(off, 0, "{name}");
    }
}

#[test]
fn rgb_is_cleaned_in_all_planes() {
    let mut settings = ColourNoiseSettings::default();
    settings.scale = Some(1.0);
    settings.threshold = 24.95;
    let made = |sample| {
        let source = clip(SOURCE, sample, PlaneLayout::Rgb);
        source
            .remove_colour_noise(&settings)
            .expect("valid settings")
    };
    let (whole, exact) = (made(SampleFormat::U8), made(SampleFormat::F32));
    let expected: Vec<f32> = RGB.iter().map(|&at| f32::from(at)).collect();
    let off = count_off(&exact, &[0, 1, 2], &expected, 8, HALF);
    assert_eq!(off, 0, "it equals the original");
    for plane in 0..3 {
        let whole = samples(&whole, plane);
        let mut pairs = whole.iter().zip(samples(&exact, plane));
        let is_close = pairs.all(|(whole, exact)| (whole - exact).abs() <= HALF);
        assert!(is_close, "plane {plane} in 8 bits is the same, rounded");
    }
    revontulet_testkit::check_gpu(&whole, 1.0);
}

#[test]
fn the_brightness_stays() {
    let source = clip(SOURCE, SampleFormat::U8, PlaneLayout::Yuv420);
    let mut settings = ColourNoiseSettings::default();
    settings.threshold = 25.0;
    let made = source.clone().remove_colour_noise(&settings);
    let made = made.expect("valid settings");
    assert_eq!(samples(&made, 0), samples(&source, 0), "the brightness");
    assert_ne!(samples(&made, 1), samples(&source, 1), "the colours");
}

/// One place in a flat picture is 5 steps brighter than all others, and 10 steps more in U and V.
/// Four times 5 squared and twice 10 squared make 300, which is a third of 30
/// squared. The same holds with `scale` times as much.
#[test]
fn colours_exactly_at_the_threshold_are_not_mixed() {
    for (sample, scale) in [
        (SampleFormat::U8, 1),
        (SampleFormat::U16, 1),
        (SampleFormat::F32, 1),
        (SampleFormat::F32, 4),
    ] {
        let layout = PlaneLayout::Yuv444;
        let exact = 30.0 * scale as f32;
        let info = ClipInfo::try_new(FrameShape::new(sample, layout, 64, 48), 40);
        let step = sample
            .max_value()
            .map_or(1.0 / 255.0, |most| (f32::from(most) + 1.0) / 256.0);
        let paint = move |at: Position| {
            let is_other = [at.x, at.y] == [32, 24];
            let more = match (is_other, at.plane) {
                (false, _) => 0,
                (true, 0) => 5 * scale,
                (true, _) => 10 * scale,
            };
            (at.frame + 20 + more) as f32 * step
        };
        let info = info.expect("a valid clip");
        let source = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
        for (threshold, is_mixed) in [(exact, false), (exact + 0.05, true)] {
            let mut settings = ColourNoiseSettings::default();
            settings.threshold = threshold;
            let made = source.clone().remove_colour_noise(&settings);
            let change = made.expect("valid settings").calculate(
                [source.clone()],
                &PlaneFormulas::all((Formula::clip(0) - Formula::clip(1)).abs()),
            );
            let change = change.expect("the clips fit").plane(1).expect("a plane");
            let most = change
                .plane_maximum()
                .crop(0..1, 0..1)
                .expect("it is large enough");
            for number in 0..40 {
                let frame = revontulet_testkit::render_frame(&most, number).expect("it renders");
                let is_changed = match sample {
                    SampleFormat::U8 => frame
                        .rows::<u8>(0)
                        .expect("8 bits")
                        .flatten()
                        .any(|at| *at > 0),
                    SampleFormat::F32 => frame
                        .rows::<f32>(0)
                        .expect("floats")
                        .flatten()
                        .any(|at| *at > 1e-4),
                    _ => frame
                        .rows::<u16>(0)
                        .expect("16 bits")
                        .flatten()
                        .any(|at| *at > 0),
                };
                assert_eq!(
                    is_changed, is_mixed,
                    "{sample:?}, {threshold}, frame {number}"
                );
            }
        }
    }
}

#[test]
fn everything_at_once_fits_into_one_formula() {
    let mut settings = ColourNoiseSettings::default();
    settings.places.far = true;
    settings.frames = 1;
    settings.threshold = 25.0;
    settings.guide = Some(clip(GUIDE, SampleFormat::U16, PlaneLayout::Yuv422));
    let source = clip(SOURCE, SampleFormat::U16, PlaneLayout::Yuv422);
    let made = source
        .remove_colour_noise(&settings)
        .expect("valid settings");
    revontulet_testkit::check_gpu(&made, 2.0);
}

#[test]
fn large_pictures_look_farther() {
    // The colours have 480, 480 and 24 rows, and the places were made for 240.
    for (layout, height, scale) in [
        (PlaneLayout::Yuv444, 480, 2.0),
        (PlaneLayout::Yuv420, 960, 2.0),
        (PlaneLayout::Yuv420, 48, 1.0),
    ] {
        let info = ClipInfo::try_new(FrameShape::new(SampleFormat::U8, layout, 64, height), 2);
        let source = revontulet_testkit::painted_clip(
            info.expect("a valid clip"),
            FrameProperties::default(),
            |at| ((at.x * 7 + at.y * 13 + at.plane * 31) % 97) as f32,
        );
        let mut settings = ColourNoiseSettings::default();
        settings.threshold = 60.0;
        let by_height = source.clone().remove_colour_noise(&settings);
        let by_height = by_height.expect("valid settings");
        settings.scale = Some(scale);
        let given = source.remove_colour_noise(&settings).expect("valid");
        for plane in [1, 2] {
            let found = samples(&by_height, plane);
            assert_eq!(found, samples(&given, plane), "{layout:?}, {height} rows");
        }
    }
}

/// The current frame stands in for the missing one.
#[test]
fn the_first_frame_counts_twice_if_there_is_none_before() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Yuv444, WIDTH, HEIGHT);
    let of_frames = |frames: &'static [usize]| {
        let info = ClipInfo::try_new(shape, frames.len()).expect("a valid clip");
        let made = revontulet_testkit::painted_clip(info, FrameProperties::default(), |at| {
            let row = (frames[at.frame] * 3 + at.plane) * HEIGHT + at.y;
            let zero = if at.plane == 0 { 0.0 } else { 128.0 };
            (f32::from(SOURCE[row * WIDTH + at.x]) - zero) / 255.0
        });
        let mut settings = ColourNoiseSettings::default();
        (settings.threshold, settings.frames) = (25.0, 1);
        made.remove_colour_noise(&settings).expect("valid settings")
    };
    let first = revontulet_testkit::render_frame(&of_frames(&[0, 1]), 0).expect("it renders");
    let second = revontulet_testkit::render_frame(&of_frames(&[0, 0, 1]), 1);
    let second = second.expect("it renders");
    for plane in [1, 2] {
        let of = |frame: &Frame| -> Vec<f32> {
            frame
                .rows::<f32>(plane)
                .expect("floats")
                .flatten()
                .copied()
                .collect()
        };
        assert_eq!(of(&first), of(&second), "plane {plane}");
    }
}

#[test]
fn interlaced_frames_are_refused() {
    for layout in [PlaneLayout::Yuv444, PlaneLayout::Yuv420] {
        let source = clip(SOURCE, SampleFormat::U8, layout);
        let source = source.set_field_order(FieldOrder::TopFirst);
        let made = source.remove_colour_noise(&ColourNoiseSettings::default());
        let made = made.expect("valid settings");
        let error = revontulet_testkit::render_frame(&made, 1).expect_err("two moments");
        assert!(error.to_string().contains("interlaced"), "{error}");
    }
}

#[test]
fn what_cannot_be_done_is_refused() {
    let source = || clip(SOURCE, SampleFormat::U8, PlaneLayout::Yuv420);
    let changes: [(Change, &str); 7] = [
        (|settings| settings.threshold = -1.0, "invalid threshold"),
        (
            |settings| settings.threshold = f32::NAN,
            "invalid threshold",
        ),
        (|settings| settings.scale = Some(0.5), "invalid scale"),
        (|settings| settings.scale = Some(f32::NAN), "invalid scale"),
        (|settings| settings.frames = 2, "invalid frames"),
        (
            |settings| (settings.places.near, settings.places.middle) = (false, false),
            "invalid places",
        ),
        (
            |settings| {
                settings.guide = Some(clip(GUIDE, SampleFormat::U8, PlaneLayout::Yuv444));
            },
            "invalid guide",
        ),
    ];
    for (change, part) in changes {
        let mut settings = ColourNoiseSettings::default();
        change(&mut settings);
        let error = source().remove_colour_noise(&settings);
        let error = error.expect_err("out of range").to_string();
        assert!(error.contains(part), "{error}");
    }
    let grey = source().plane(0).expect("a plane");
    let error = grey.remove_colour_noise(&ColourNoiseSettings::default());
    let error = error.expect_err("no colours").to_string();
    assert!(error.contains("remove_colour_noise"), "{error}");
}

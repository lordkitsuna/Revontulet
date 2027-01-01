//! `hdr_to_sdr` against what libplacebo 7.349 makes, and what else it has to do.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourPrimaries;
use revontulet_api::ContentLight;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::MasteringDisplay;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_api::TransferFunction;
use revontulet_colour::ColourExt;
use revontulet_colour::HdrBrightness;
use revontulet_colour::HdrDetail;
use revontulet_colour::HdrGamut;
use revontulet_colour::HdrGamutMapping;
use revontulet_colour::HdrToSdrSettings;
use revontulet_colour::HdrToneCurve;
use revontulet_testkit::Position;

const WIDTH: usize = 64;
const HEIGHT: usize = 48;
const COUNT: usize = 3 * WIDTH * HEIGHT;

/// All hues with four saturations, darker and brighter, as red, green and blue in 16 bits.
const SOURCE: &[u8] = include_bytes!("data/hdr.u16");
/// One picture for each of `CASES`, in 8 bits.
const MADE: &[u8] = include_bytes!("data/hdr_to_sdr.u8");

const CASES: [(TransferFunction, HdrBrightness, f32); 4] = [
    (TransferFunction::Pq, HdrBrightness::measured(0), 0.5),
    (TransferFunction::Pq, HdrBrightness::fixed(10_000.0), 0.5),
    (TransferFunction::Pq, HdrBrightness::measured(0), 1.2),
    (TransferFunction::Hlg, HdrBrightness::fixed(1000.0), 0.5),
];

/// Two pictures for each of `CURVES`, in PQ and then in HLG.
const CURVES_MADE: &[u8] = include_bytes!("data/hdr_curves.u8");

const CURVES: [HdrToneCurve; 12] = [
    HdrToneCurve::Clip,
    HdrToneCurve::St2094_10,
    HdrToneCurve::bt2390(1.0),
    HdrToneCurve::bt2390(1.8),
    HdrToneCurve::Bt2446a,
    HdrToneCurve::reinhard(0.5),
    HdrToneCurve::reinhard(0.7),
    HdrToneCurve::mobius(0.3),
    HdrToneCurve::Hable,
    HdrToneCurve::gamma(0.3),
    HdrToneCurve::linear(1.0),
    HdrToneCurve::linear(1.5),
];

fn stated(transfer: TransferFunction) -> FrameProperties {
    let mut properties = FrameProperties::default();
    properties.colour.primaries = ColourPrimaries::Bt2020;
    properties.colour.transfer = transfer;
    properties.hdr.content_light = Some(ContentLight::new(1000, 400));
    properties.hdr.mastering_display = Some(MasteringDisplay::default());
    properties
}

fn painted(
    [width, height]: [usize; 2],
    frames: usize,
    properties: FrameProperties,
    paint: impl Fn(Position) -> f32 + Send + Sync + 'static,
) -> Clip {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Rgb, width, height);
    let info = ClipInfo::try_new(shape, frames).expect("a valid clip");
    revontulet_testkit::painted_clip(info, properties, paint)
}

fn source_sample(at: Position) -> f32 {
    let place = 2 * ((at.plane * HEIGHT + at.y) * WIDTH + at.x);
    f32::from(u16::from_le_bytes([SOURCE[place], SOURCE[place + 1]])) / 65535.0
}

fn settings(brightness: HdrBrightness) -> HdrToSdrSettings {
    let mut settings = HdrToSdrSettings::default();
    settings.brightness = brightness;
    settings
}

/// All samples of a frame in steps of 8-bit video.
fn steps(clip: &Clip, n: usize) -> Vec<f32> {
    let frame = revontulet_testkit::render_frame(clip, n).expect("it renders");
    let mut samples = Vec::new();
    for plane in 0..3 {
        let rows = frame.rows::<f32>(plane).expect("floats");
        samples.extend(rows.flatten().map(|sample| sample * 255.0));
    }
    samples
}

/// How far pictures may be apart.
#[derive(Clone, Copy)]
struct Limits {
    /// The GPU from the CPU, in samples. In pure colours, the rounding of floats is much of what is
    /// left in the darkest plane.
    gpu: f32,
    /// A single sample from the original, in steps of 8-bit video.
    highest: f32,
}

/// Compares the picture of `SOURCE` with one of the original, and that of the GPU with ours.
fn check_picture(
    name: &str,
    transfer: TransferFunction,
    settings: &HdrToSdrSettings,
    expected: &[u8],
    limits: Limits,
) {
    let mut settings = settings.clone();
    settings.gamut = HdrGamut::Bt2020;
    let clip = painted([WIDTH, HEIGHT], 1, stated(transfer), source_sample);
    let made = clip.hdr_to_sdr(&settings).expect("valid settings");
    revontulet_testkit::check_gpu(&made, limits.gpu);
    let made = steps(&made, 0);
    let mut differences = Vec::with_capacity(COUNT);
    for (made, expected) in made.iter().zip(expected) {
        differences.push((made - f32::from(*expected)).abs());
    }
    differences.sort_by(f32::total_cmp);
    let mean = differences.iter().sum::<f32>() / COUNT as f32;
    let (most, highest) = (differences[COUNT * 99 / 100], differences[COUNT - 1]);
    // Rounding the original to 8 bits alone makes the mean 0.25.
    assert!(mean < 0.35, "{name}: {mean}");
    assert!(most < 1.5, "{name}: {most}");
    assert!(highest < limits.highest, "{name}: {highest}");
}

#[test]
fn pictures_are_those_of_the_original() {
    for (number, (transfer, brightness, contrast)) in CASES.into_iter().enumerate() {
        let mut settings = settings(brightness);
        settings.curve = HdrToneCurve::spline(contrast);
        let expected = &MADE[number * COUNT..][..COUNT];
        let limits = Limits {
            gpu: 0.005,
            highest: 5.0,
        };
        check_picture(&format!("{number}"), transfer, &settings, expected, limits);
    }
}

/// `part` is 0 for the pictures in PQ and 1 for those in HLG.
fn check_curves(part: usize, transfer: TransferFunction, brightness: HdrBrightness) {
    for (number, curve) in CURVES.into_iter().enumerate() {
        let mut settings = settings(brightness);
        settings.curve = curve;
        let expected = &CURVES_MADE[(2 * number + part) * COUNT..][..COUNT];
        let limits = Limits {
            gpu: 0.008,
            highest: 5.0,
        };
        check_picture(&format!("{curve:?}"), transfer, &settings, expected, limits);
    }
}

#[test]
fn other_curves_in_pq_are_those_of_the_original() {
    check_curves(0, TransferFunction::Pq, HdrBrightness::measured(0));
}

#[test]
fn other_curves_in_hlg_are_those_of_the_original() {
    check_curves(1, TransferFunction::Hlg, HdrBrightness::fixed(1000.0));
}

/// One picture for each of `MAPPINGS`.
const MAPPINGS_MADE: &[u8] = include_bytes!("data/hdr_gamuts.u8");

const MAPPINGS: [HdrGamutMapping; 7] = [
    HdrGamutMapping::Relative,
    HdrGamutMapping::Desaturate,
    HdrGamutMapping::Darken,
    HdrGamutMapping::Linear,
    HdrGamutMapping::Saturation,
    HdrGamutMapping::Clip,
    HdrGamutMapping::Highlight,
];

#[test]
fn other_mappings_are_those_of_the_original() {
    for (number, mapping) in MAPPINGS.into_iter().enumerate() {
        let mut settings = settings(HdrBrightness::measured(0));
        settings.mapping = mapping;
        let expected = &MAPPINGS_MADE[number * COUNT..][..COUNT];
        // Where the edge of the colours bends or colours jump, entries of the table lie far apart.
        let limits = Limits {
            gpu: 0.008,
            highest: 13.0,
        };
        let name = format!("{mapping:?}");
        check_picture(&name, TransferFunction::Pq, &settings, expected, limits);
    }
}

#[test]
fn frames_say_that_they_are_ordinary_video() {
    let clip = painted([8, 8], 1, stated(TransferFunction::Pq), |_| 0.4);
    let made = clip.hdr_to_sdr(&HdrToSdrSettings::default());
    let made = made.expect("valid settings");
    let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
    let properties = frame.properties();
    assert_eq!(properties.colour.transfer, TransferFunction::Bt709);
    assert_eq!(properties.colour.primaries, ColourPrimaries::Bt709);
    assert_eq!(
        properties.hdr.content_light, None,
        "it is not true any more"
    );
    assert_eq!(properties.hdr.mastering_display, None, "nor is this");
}

/// Black stays black, and more light never becomes less.
#[test]
fn every_mapping_keeps_grey() {
    for mapping in MAPPINGS.into_iter().chain([HdrGamutMapping::SoftClip]) {
        let mut settings = settings(HdrBrightness::fixed(1000.0));
        settings.mapping = mapping;
        let clip = painted([64, 1], 1, stated(TransferFunction::Pq), |at| {
            at.x as f32 / 63.0
        });
        let made = clip.hdr_to_sdr(&settings).expect("valid settings");
        let made = steps(&made, 0);
        let (red, others) = made.split_at(64);
        for (number, other) in others.iter().enumerate() {
            let red = red[number % 64];
            assert!(
                (other - red).abs() < 1.0,
                "{mapping:?}, {number}: {other}, {red}"
            );
        }
        assert!(red[0] < 0.1, "{mapping:?}: black is {}", red[0]);
        let is_growing = red.windows(2).all(|two| two[1] - two[0] > -0.01);
        assert!(is_growing, "{mapping:?}: {red:?}");
    }
}

#[test]
fn grey_stays_grey_and_grows_with_light() {
    // Black, more and more light, and what no video should have.
    let samples = [0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.58, 0.75, 1.0, 9.0, -1.0];
    for gamut in [HdrGamut::DisplayP3, HdrGamut::Bt2020] {
        for brightness in [HdrBrightness::measured(3), HdrBrightness::fixed(1000.0)] {
            let mut settings = settings(brightness);
            settings.gamut = gamut;
            let pq = stated(TransferFunction::Pq);
            let clip = painted([11, 1], 2, pq, move |at| samples[at.x]);
            let made = clip.hdr_to_sdr(&settings).expect("valid settings");
            revontulet_testkit::check_gpu(&made, 0.002);
            let made = steps(&made, 1);
            let (red, others) = made.split_at(11);
            for (number, other) in others.iter().enumerate() {
                let red = red[number % 11];
                assert!((other - red).abs() < 1.0, "{number}: {other}, {red}");
            }
            assert!(red[0] < 0.1 && red[10] < 0.1, "black: {red:?}");
            assert!(red[8] > 254.0 && red[9] > 254.0, "white: {red:?}");
            assert!(red[1..9].is_sorted(), "{red:?}");
        }
    }
}

#[test]
fn black_frames_stay_black() {
    let clip = painted([40, 20], 1, stated(TransferFunction::Pq), |_| 0.0);
    let made = clip.hdr_to_sdr(&HdrToSdrSettings::default());
    let made = made.expect("valid settings");
    revontulet_testkit::check_gpu(&made, 0.002);
    let made = steps(&made, 0);
    assert!(made.iter().all(|sample| *sample < 0.1), "{made:?}");
}

#[test]
fn each_square_counts_the_same_for_the_mean() {
    let made = |paint: fn(Position) -> f32| {
        // Three squares of 16x16, the last one cut off.
        let clip = painted([40, 16], 1, stated(TransferFunction::Pq), paint);
        let made = clip.hdr_to_sdr(&settings(HdrBrightness::measured(0)));
        let made = made.expect("valid settings");
        revontulet_testkit::check_gpu(&made, 0.002);
        steps(&made, 0)[39]
    };
    let whole = made(|at| if at.x < 16 { 0.6 } else { 0.3 });
    // Only a column of the first square is not black.
    let part = made(|at| match at.x {
        0 => 0.6,
        1..16 => 0.0,
        _ => 0.3,
    });
    assert!((whole - part).abs() < 0.01, "{whole}, {part}");
    let darker = made(|at| if at.x == 0 { 0.6 } else { 0.3 });
    assert!((whole - darker).abs() > 1.0, "{whole}, {darker}");
}

#[test]
fn black_bars_do_not_change_the_picture() {
    let made = |bar: Option<f32>| {
        let height = if bar.is_some() { 96 } else { 32 };
        let pq = stated(TransferFunction::Pq);
        let clip = painted([32, height], 1, pq, move |at| match (at.y / 32, bar) {
            (1.., Some(bar)) => bar,
            _ if at.x == 31 => 0.75,
            _ => 0.4,
        });
        let made = clip.hdr_to_sdr(&settings(HdrBrightness::measured(0)));
        let made = made.expect("valid settings");
        revontulet_testkit::check_gpu(&made, 0.002);
        steps(&made, 0)[0]
    };
    let without = made(None);
    // Black, and what nobody can tell from it.
    for bar in [0.0, 0.001] {
        let with = made(Some(bar));
        assert!((with - without).abs() < 0.01, "{bar}: {with}, {without}");
    }
}

#[test]
fn hlg_is_measured_too() {
    // More than 256 samples a side, so that squares of squares are added up more than once.
    let hlg = stated(TransferFunction::Hlg);
    let clip = painted([300, 40], 2, hlg, |at| {
        (at.x + 5 * at.y + 90 * at.plane) as f32 / 800.0
    });
    let made = clip.hdr_to_sdr(&settings(HdrBrightness::measured(1)));
    revontulet_testkit::check_gpu(&made.expect("valid settings"), 0.005);
}

/// Grey that a scene shares, left of a lamp that has another brightness in each frame.
fn lamp(grey: impl Fn(usize) -> f32 + Send + Sync + 'static, lamps: &'static [f32]) -> Clip {
    let pq = stated(TransferFunction::Pq);
    painted([32, 32], lamps.len(), pq, move |at| {
        if at.x == 31 {
            lamps[at.frame]
        } else {
            grey(at.frame)
        }
    })
}

#[test]
fn brightness_settles_over_the_frames_before() {
    let lamps = &[0.7, 0.8, 0.7, 0.8, 0.7, 0.8];
    let grey = |frames| {
        let clip = lamp(|_| 0.45, lamps);
        let made = clip.hdr_to_sdr(&settings(HdrBrightness::measured(frames)));
        let made = made.expect("valid settings");
        revontulet_testkit::check_gpu(&made, 0.002);
        [steps(&made, 4)[0], steps(&made, 5)[0]]
    };
    let ([own, own_after], [settled, settled_after]) = (grey(0), grey(5));
    let (flicker, less) = ((own - own_after).abs(), (settled - settled_after).abs());
    assert!(flicker > 1.0, "the lamp has an effect: {flicker}");
    assert!(less < 0.3 * flicker, "{less}, {flicker}");
    // The next to last frame counts 5 / 6, and so on: the peak is a mean.
    let weights = [1.0, 5.0 / 6.0, 4.0 / 6.0, 3.0 / 6.0, 2.0 / 6.0, 1.0 / 6.0];
    let of_lamp: f32 = weights.iter().step_by(2).sum();
    let peak = 0.7 + 0.1 * of_lamp / weights.iter().sum::<f32>();
    let same = painted([32, 32], 1, stated(TransferFunction::Pq), move |at| {
        if at.x == 31 { peak } else { 0.45 }
    });
    let same = same.hdr_to_sdr(&settings(HdrBrightness::measured(0)));
    let same = steps(&same.expect("valid settings"), 0)[0];
    assert!(
        (settled_after - same).abs() < 0.1,
        "{settled_after}, {same}"
    );
}

#[test]
fn a_new_scene_does_not_know_the_one_before() {
    let of = |frames| {
        let clip = lamp(
            |n| if n == 2 { 0.5 } else { 0.3 },
            &[0.8, 0.8, 0.6, 0.75, 0.7],
        );
        let made = clip.hdr_to_sdr(&settings(HdrBrightness::measured(frames)));
        let made = made.expect("valid settings");
        [2, 3, 4].map(|n| steps(&made, n))
    };
    let (with, without) = (of(4), of(0));
    assert_eq!(with[0], without[0], "the first frame of the second scene");
    // Frames 0 and 1 are as bright as the third scene, but another is in between.
    assert_eq!(with[1], without[1], "the first frame of the third scene");
    assert_ne!(with[2], without[2], "the scene goes on");
}

#[test]
fn colours_of_cinema_stay_stronger() {
    // Red of cinema at half the white, in BT.2020.
    let red = [0.5 * 0.7538, 0.5 * 0.0457, 0.0];
    let pq = |light: f32| {
        let power = (light * 203.0 / 10_000.0).powf(2610.0 / 16_384.0);
        let base = (3424.0 / 4096.0 + 2413.0 / 128.0 * power) / (1.0 + 2392.0 / 128.0 * power);
        base.powf(2523.0 / 32.0)
    };
    let made = |gamut| {
        let clip = painted([8, 8], 1, stated(TransferFunction::Pq), move |at| {
            pq(red[at.plane])
        });
        let mut settings = settings(HdrBrightness::fixed(1000.0));
        settings.gamut = gamut;
        let made = clip.hdr_to_sdr(&settings).expect("valid settings");
        let made = steps(&made, 0);
        [made[0], made[64], made[128]]
    };
    let (cinema, wide) = (made(HdrGamut::DisplayP3), made(HdrGamut::Bt2020));
    assert!(cinema[0] > wide[0] + 1.0, "{cinema:?}, {wide:?}");
}

#[test]
fn wrong_settings_and_clips_are_refused() {
    let clip = || painted([8, 8], 1, stated(TransferFunction::Pq), |_| 0.4);
    let with_curve = |curve| {
        let mut settings = HdrToSdrSettings::default();
        settings.curve = curve;
        settings
    };
    let keeping = |detail| {
        let mut settings = HdrToSdrSettings::default();
        settings.detail = Some(detail);
        settings
    };
    for (name, settings) in [
        ("frames_before", settings(HdrBrightness::measured(121))),
        ("peak", settings(HdrBrightness::fixed(99.0))),
        ("peak", settings(HdrBrightness::fixed(f32::NAN))),
        ("contrast", with_curve(HdrToneCurve::spline(1.6))),
        ("knee_offset", with_curve(HdrToneCurve::bt2390(0.4))),
        ("contrast", with_curve(HdrToneCurve::reinhard(1.0))),
        ("linear_until", with_curve(HdrToneCurve::mobius(0.0))),
        ("linear_until", with_curve(HdrToneCurve::gamma(1.0))),
        ("exposure", with_curve(HdrToneCurve::linear(f32::NAN))),
        ("detail.strength", keeping(with_detail(2.1, 3.5))),
        ("detail.size", keeping(with_detail(0.3, 0.9))),
    ] {
        let error = clip().hdr_to_sdr(&settings).expect_err(name).to_string();
        assert!(error.contains(name), "{error}");
    }
    let shape = FrameShape::new(SampleFormat::U10, PlaneLayout::Rgb, 8, 8);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let whole = revontulet_testkit::generated_clip(info);
    let error = whole.hdr_to_sdr(&HdrToSdrSettings::default());
    let error = error.expect_err("whole numbers").to_string();
    assert!(error.contains("RGB in floats"), "{error}");
}

#[test]
fn frames_that_are_not_hdr_are_refused() {
    let ordinary = stated(TransferFunction::Bt709);
    let mut narrow = stated(TransferFunction::Pq);
    narrow.colour.primaries = ColourPrimaries::Bt709;
    for (part, properties) in [("Bt709, not Pq", ordinary), ("not Bt2020", narrow)] {
        for brightness in [HdrBrightness::measured(2), HdrBrightness::fixed(1000.0)] {
            let clip = painted([8, 8], 1, properties.clone(), |_| 0.4);
            let made = clip.hdr_to_sdr(&settings(brightness));
            let made = made.expect("valid settings");
            let error = revontulet_testkit::render_frame(&made, 0);
            let error = error.expect_err("not HDR").to_string();
            assert!(error.contains(part), "{error}");
            revontulet_testkit::check_gpu_refuses(&made, 0, part);
        }
    }
}

/// Waves on squares that get brighter to the right, 96x64, as `SOURCE`.
const WAVES: &[u8] = include_bytes!("data/hdr_detail.u16");
/// One picture for each of `DETAILS`, in 8 bits.
const WAVES_MADE: &[u8] = include_bytes!("data/hdr_detail.u8");

/// The curve, the strength and the size.
const DETAILS: [(HdrToneCurve, [f32; 2]); 4] = [
    (HdrToneCurve::spline(0.5), [0.3, 4.0]),
    (HdrToneCurve::reinhard(0.5), [1.0, 4.0]),
    (HdrToneCurve::spline(0.5), [1.0, 8.0]),
    (HdrToneCurve::Bt2446a, [2.0, 2.0]),
];

fn with_detail(strength: f32, size: f32) -> HdrDetail {
    let mut detail = HdrDetail::default();
    detail.strength = strength;
    detail.size = size;
    detail
}

#[test]
fn details_are_those_of_the_original() {
    let count = WAVES_MADE.len() / DETAILS.len();
    for (number, (curve, [strength, size])) in DETAILS.into_iter().enumerate() {
        let mut settings = settings(HdrBrightness::fixed(10_000.0));
        settings.curve = curve;
        settings.gamut = HdrGamut::Bt2020;
        settings.detail = Some(with_detail(strength, size));
        let clip = painted([96, 64], 1, stated(TransferFunction::Pq), |at| {
            let place = 2 * ((at.plane * 64 + at.y) * 96 + at.x);
            f32::from(u16::from_le_bytes([WAVES[place], WAVES[place + 1]])) / 65535.0
        });
        let made = clip.hdr_to_sdr(&settings).expect("valid settings");
        revontulet_testkit::check_gpu(&made, 0.002);
        let expected = &WAVES_MADE[number * count..][..count];
        let (mut sum, mut highest) = (0.0, 0.0_f32);
        for (at, (made, expected)) in steps(&made, 0).iter().zip(expected).enumerate() {
            let difference = (made - f32::from(*expected)).abs();
            sum += difference;
            // The original mirrors the picture at its edges, and here the last sample repeats.
            if (20..76).contains(&(at % 96)) && (20..44).contains(&(at / 96 % 64)) {
                highest = highest.max(difference);
            }
        }
        let mean = sum / count as f32;
        // Rounding the original to 8 bits alone makes the mean 0.25.
        assert!(mean < 0.55, "{number}: {mean}");
        assert!(highest < 1.8, "{number}: {highest}");
    }
}

#[test]
fn details_refuse_interlaced_frames() {
    let mut settings = HdrToSdrSettings::default();
    settings.detail = Some(HdrDetail::default());
    let mut properties = stated(TransferFunction::Pq);
    properties.field_order = FieldOrder::TopFirst;
    let clip = painted([16, 16], 1, properties, |_| 0.4);
    let made = clip.hdr_to_sdr(&settings).expect("valid settings");
    let error = revontulet_testkit::render_frame(&made, 0);
    let error = error.expect_err("rows of two moments").to_string();
    assert!(error.contains("interlaced"), "{error}");
    revontulet_testkit::check_gpu_refuses(&made, 0, "interlaced");
}

#[test]
fn cutting_off_needs_no_peak() {
    // PQ 0.58 is white. The scene gets brighter, and the frames before had lower peaks.
    let clip = lamp(|_| 0.4, &[0.5, 0.5, 0.5, 0.58]);
    let measured = HdrBrightness::measured(24);
    let fixed = HdrBrightness::fixed(100.0);
    for (brightness, detail) in [
        (measured, None),
        (fixed, None),
        (measured, Some(HdrDetail::default())),
        (fixed, Some(HdrDetail::default())),
    ] {
        let mut settings = settings(brightness);
        settings.curve = HdrToneCurve::Clip;
        settings.detail = detail.clone();
        let made = clip.clone().hdr_to_sdr(&settings).expect("valid settings");
        let brightest = steps(&made, 3).into_iter().fold(0.0, f32::max);
        assert!(brightest > 252.0, "{brightness:?}, {detail:?}: {brightest}");
        revontulet_testkit::check_gpu(&made, 0.002);
    }
}

#[test]
fn even_places_have_no_details() {
    // With this peak the curve squeezes everything. Each frame has another brightness, so its
    // surroundings have to be its own.
    for transfer in [TransferFunction::Pq, TransferFunction::Hlg] {
        let clip = painted([24, 18], 3, stated(transfer), |at| {
            0.3 + 0.1 * at.frame as f32
        });
        let mut settings = settings(HdrBrightness::fixed(1000.0));
        let plain = clip.clone().hdr_to_sdr(&settings).expect("valid settings");
        settings.detail = Some(with_detail(2.0, 3.5));
        let made = clip.hdr_to_sdr(&settings).expect("valid settings");
        for n in 0..3 {
            for (made, plain) in steps(&made, n).iter().zip(steps(&plain, n)) {
                let is_same = (made - plain).abs() < 0.05;
                assert!(is_same, "{transfer:?}, {n}: {made}, {plain}");
            }
        }
        revontulet_testkit::check_gpu(&made, 0.002);
    }
}

#[test]
fn dark_spots_beside_light_stop_at_black() {
    let pq = stated(TransferFunction::Pq);
    let clip = painted([24, 18], 1, pq, |at| if at.x < 12 { 0.7 } else { 0.05 });
    let mut settings = settings(HdrBrightness::measured(0));
    settings.detail = Some(with_detail(2.0, 3.5));
    let made = clip.hdr_to_sdr(&settings).expect("valid settings");
    let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
    for row in frame.rows::<f32>(0).expect("floats") {
        assert!(row[12].abs() < 0.001, "{row:?}");
        assert!(row.iter().all(|sample| sample.is_finite()), "{row:?}");
    }
    revontulet_testkit::check_gpu(&made, 0.002);
}

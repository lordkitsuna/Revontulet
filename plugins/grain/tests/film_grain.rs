//! `film_grain`: what it draws has to be as bright and as grainy as the model says.

use std::f64::consts::PI;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourRange;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_grain::FilmGrainSettings;
use revontulet_grain::GrainExt;
use revontulet_testkit::Position;

const SIZE: (usize, usize) = (150, 110);

fn painted(
    sample: SampleFormat,
    layout: PlaneLayout,
    range: ColourRange,
    paint: impl Fn(Position) -> f32 + Send + Sync + 'static,
) -> Clip {
    let shape = FrameShape::new(sample, layout, SIZE.0, SIZE.1);
    let info = ClipInfo::try_new(shape, 2).expect("a valid clip");
    let mut properties = FrameProperties::default();
    properties.colour.range = range;
    revontulet_testkit::painted_clip(info, properties, paint)
}

fn flat(brightness: f32) -> Clip {
    let grey = PlaneLayout::Grey;
    painted(SampleFormat::F32, grey, ColourRange::Full, move |_| {
        brightness
    })
}

fn settings(radius: f32, blur: f32) -> FilmGrainSettings {
    let mut settings = FilmGrainSettings::default();
    (settings.radius, settings.blur) = (radius, blur);
    settings
}

fn drawn(clip: Clip, settings: &FilmGrainSettings) -> Clip {
    clip.film_grain(settings).expect("valid settings")
}

fn samples(clip: &Clip, frame: usize, plane: usize) -> Vec<f32> {
    let frame = revontulet_testkit::render_frame(clip, frame).expect("it renders");
    match clip.info().sample {
        SampleFormat::U8 => {
            let rows = frame.rows::<u8>(plane).expect("8 bits");
            rows.flatten().map(|&at| at.into()).collect()
        }
        SampleFormat::F32 => {
            let rows = frame.rows::<f32>(plane).expect("floats");
            rows.flatten().copied().collect()
        }
        _ => {
            let rows = frame.rows::<u16>(plane).expect("16 bits");
            rows.flatten().map(|&at| at.into()).collect()
        }
    }
}

fn mean(samples: &[f32]) -> f64 {
    samples.iter().map(|&at| f64::from(at)).sum::<f64>() / samples.len() as f64
}

/// The standard deviation.
fn strength(samples: &[f32]) -> f64 {
    let mean = mean(samples);
    let squares = samples.iter().map(|&at| (f64::from(at) - mean).powi(2));
    (squares.sum::<f64>() / samples.len() as f64).sqrt()
}

/// How strong the grain is by the model. Two points a distance apart are both uncovered if there is
/// no centre in either of two discs, whose shared area counts once. The blur is seen as adding up
/// such pairs, whose distances have a normal distribution.
fn expected_strength(brightness: f64, radius: f64, blur: f64) -> f64 {
    const STEPS: usize = 2000;
    let density = -(1.0 - brightness).ln() / (PI * radius * radius);
    let step = 2.0 * radius / STEPS as f64;
    let mut variance = 0.0;
    for at in 0..STEPS {
        let distance = (at as f64 + 0.5) * step;
        let half = distance / 2.0;
        let shared = 2.0 * radius * radius * (half / radius).acos()
            - distance * (radius * radius - half * half).sqrt();
        let alike = (1.0 - brightness).powi(2) * ((density * shared).exp() - 1.0);
        let spread = 4.0 * blur * blur;
        let chance = (-distance * distance / spread).exp() / (PI * spread);
        variance += alike * chance * 2.0 * PI * distance * step;
    }
    variance.sqrt()
}

#[test]
fn brightness_and_strength_are_those_of_the_model() {
    for (radius, blur) in [
        (0.05, 0.8),
        (0.1, 0.8),
        (0.1, 0.3),
        (0.2, 0.8),
        (0.3, 1.2),
        (0.7, 0.5),
    ] {
        for brightness in [0.1, 0.5, 0.85] {
            let made = drawn(flat(brightness), &settings(radius, blur));
            let samples = samples(&made, 0, 0);
            let expected = expected_strength(brightness.into(), radius.into(), blur.into());
            let found = strength(&samples);
            let name = format!("radius {radius}, blur {blur}, brightness {brightness}");
            // Grains and blur make neighbours alike, so there are fewer independent samples.
            let alike = 4.0 * PI * f64::from(blur * blur + radius * radius);
            let count = samples.len() as f64 / alike.max(1.0);
            let error = 4.0 * expected / count.sqrt();
            let distance = (mean(&samples) - f64::from(brightness)).abs();
            assert!(distance < error + 0.001, "{name}: off by {distance}");
            assert!(
                (found / expected - 1.0).abs() < 0.08,
                "{name}: {found}, {expected}"
            );
        }
    }
}

const FORMATS: [(SampleFormat, PlaneLayout, ColourRange); 6] = [
    (SampleFormat::U8, PlaneLayout::Yuv420, ColourRange::Limited),
    (SampleFormat::U10, PlaneLayout::Yuv422, ColourRange::Full),
    (SampleFormat::U16, PlaneLayout::Grey, ColourRange::Limited),
    (SampleFormat::F32, PlaneLayout::Yuv444, ColourRange::Limited),
    (SampleFormat::U8, PlaneLayout::Rgb, ColourRange::Full),
    (SampleFormat::U10, PlaneLayout::Rgb, ColourRange::Limited),
];

/// Bars from black to white, with a slope in the last one.
fn bars(sample: SampleFormat, layout: PlaneLayout, range: ColourRange) -> Clip {
    let (black, reach) = black_and_reach(sample, range);
    painted(sample, layout, range, move |at| {
        let brightness = match at.x / 30 {
            0 => 0.0,
            1 => 1.0,
            2 => 0.25,
            3 => 0.6,
            _ => at.y as f32 / SIZE.1 as f32,
        };
        let number = black + brightness * reach;
        if sample == SampleFormat::F32 {
            number
        } else {
            number.round()
        }
    })
}

fn black_and_reach(sample: SampleFormat, range: ColourRange) -> (f32, f32) {
    match (sample, range) {
        (SampleFormat::F32, _) => (0.0, 1.0),
        (SampleFormat::U8, ColourRange::Limited) => (16.0, 219.0),
        (SampleFormat::U8, _) => (0.0, 255.0),
        (SampleFormat::U10, ColourRange::Limited) => (64.0, 876.0),
        (SampleFormat::U10, _) => (0.0, 1023.0),
        _ => (4096.0, 56064.0),
    }
}

#[test]
fn every_format_is_the_same_on_the_gpu() {
    for (sample, layout, range) in FORMATS {
        for (radius, blur) in [(0.1, 0.8), (0.33, 0.3), (1.0, 1.0), (2.0, 3.0)] {
            let made = drawn(bars(sample, layout, range), &settings(radius, blur));
            // The blur adds up floats in another way there, so a half can be rounded otherwise.
            let tolerance = if sample == SampleFormat::F32 {
                1e-5
            } else {
                1.0
            };
            revontulet_testkit::check_gpu(&made, tolerance);
        }
    }
}

#[test]
fn bars_keep_their_brightness() {
    for (sample, layout, range) in FORMATS {
        let made = drawn(bars(sample, layout, range), &FilmGrainSettings::default());
        let (black, reach) = black_and_reach(sample, range);
        let samples = samples(&made, 1, 0);
        for (bar, expected) in [0.0, 1.0, 0.25, 0.6].into_iter().enumerate() {
            let mut inside = Vec::new();
            for row in samples.chunks(SIZE.0) {
                // The blur mixes what is within three samples.
                inside.extend_from_slice(&row[bar * 30 + 3..bar * 30 + 27]);
            }
            let found = (mean(&inside) - f64::from(black)) / f64::from(reach);
            assert!(
                (found - expected).abs() < 0.004,
                "{sample:?}, bar {bar}: {found} is not {expected}"
            );
            let has_grain = strength(&inside) / f64::from(reach) > 0.01;
            assert_eq!(has_grain, bar > 1, "{sample:?}, bar {bar}");
        }
    }
}

#[test]
fn only_brightness_or_all_of_rgb_is_drawn() {
    let range = ColourRange::Full;
    for layout in [PlaneLayout::Yuv444, PlaneLayout::Rgb] {
        let source = painted(SampleFormat::U8, layout, range, |_| 100.0);
        let made = drawn(source, &FilmGrainSettings::default());
        let planes = [0, 1, 2].map(|plane| samples(&made, 0, plane));
        assert!(planes[0].iter().any(|&at| at != 100.0), "it has grain");
        let is_rgb = layout == PlaneLayout::Rgb;
        for plane in &planes[1..] {
            let is_same = plane.iter().all(|&at| at == 100.0);
            assert_eq!(is_same, !is_rgb, "{layout:?}");
        }
        assert_ne!(planes[0], planes[1], "{layout:?}: grain of its own");
        assert_eq!(planes[1] == planes[2], !is_rgb, "{layout:?}");
    }
}

/// The share of the grain of `one` that is in `other`.
fn alike(one: &[f32], other: &[f32]) -> f64 {
    let (first, second) = (mean(one), mean(other));
    let both = one.iter().zip(other);
    let sum: f64 = both
        .map(|(&one, &other)| (f64::from(one) - first) * (f64::from(other) - second))
        .sum();
    sum / one.len() as f64 / strength(one) / strength(other)
}

#[test]
fn grain_moves_unless_it_is_static() {
    let mut settings = FilmGrainSettings::default();
    let grain =
        |settings: &FilmGrainSettings, frame| samples(&drawn(flat(0.5), settings), frame, 0);
    let first = grain(&settings, 0);
    assert_eq!(
        first,
        grain(&settings, 0),
        "the same settings give the same"
    );
    let share = alike(&first, &grain(&settings, 1));
    assert!(share.abs() < 0.1, "two frames share {share}");
    settings.seed = 1;
    let share = alike(&first, &grain(&settings, 0));
    assert!(share.abs() < 0.1, "two seeds share {share}");
    let rgb = |seed| {
        settings.seed = seed;
        let clip = painted(
            SampleFormat::F32,
            PlaneLayout::Rgb,
            ColourRange::Full,
            |_| 0.5,
        );
        let made = drawn(clip, &settings);
        [0, 1, 2].map(|plane| samples(&made, 0, plane))
    };
    let planes = [0, 1].map(rgb);
    for (one, first) in planes[0].iter().enumerate() {
        for (other, second) in planes[1].iter().enumerate() {
            let share = alike(first, second);
            assert!(
                share.abs() < 0.1,
                "planes {one}, {other}: they share {share}"
            );
        }
    }
    settings.is_static = true;
    assert_eq!(grain(&settings, 0), grain(&settings, 1), "static");
}

#[test]
fn whole_numbers_are_the_nearest() {
    let of = |sample, most: f32| {
        let grey = PlaneLayout::Grey;
        let clip = painted(sample, grey, ColourRange::Full, move |_| 0.4 * most);
        samples(&drawn(clip, &FilmGrainSettings::default()), 0, 0)
    };
    let exact = of(SampleFormat::F32, 1.0);
    for (sample, most) in [(SampleFormat::U8, 255.0), (SampleFormat::U16, 65535.0)] {
        for (found, exact) in of(sample, most).iter().zip(&exact) {
            let distance = (found - exact * most).abs();
            assert!(distance < 0.51, "{sample:?}: {found}, {}", exact * most);
        }
    }
}

#[test]
fn the_ends_have_their_brightness() {
    for (brightness, expected, allowed) in [(1.0, 0.9996, 0.0003), (0.0015, 0.001_465, 0.0002)] {
        let made = drawn(flat(brightness), &settings(0.05, 0.8));
        let found = mean(&samples(&made, 0, 0));
        assert!((found - expected).abs() < allowed, "{brightness}: {found}");
    }
}

#[test]
fn small_planes_work() {
    for size in [(1, 1), (3, 2), (2, 40)] {
        let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, size.0, size.1);
        let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
        let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), |_| 0.4);
        revontulet_testkit::check_gpu(&drawn(clip, &settings(0.2, 3.0)), 1e-5);
    }
}

#[test]
fn what_cannot_be_done_is_refused() {
    for (radius, blur, argument) in [
        (0.04, 0.8, "radius"),
        (2.1, 0.8, "radius"),
        (f32::NAN, 0.8, "radius"),
        (0.1, 0.2, "blur"),
        (0.1, 3.1, "blur"),
    ] {
        let made = flat(0.5).film_grain(&settings(radius, blur));
        let error = made.expect_err("a wrong setting").to_string();
        assert!(error.contains(argument), "{error}");
    }
    let grey = PlaneLayout::Grey;
    let unstated = painted(SampleFormat::U8, grey, ColourRange::Unspecified, |_| 100.0);
    let made = drawn(unstated, &FilmGrainSettings::default());
    let error = revontulet_testkit::render_frame(&made, 0).expect_err("no range");
    assert!(error.to_string().contains("range"), "{error}");
    let info = ClipInfo::try_new(FrameShape::new(SampleFormat::F32, grey, 8, 8), 1);
    let mut properties = FrameProperties::default();
    properties.field_order = FieldOrder::BottomFirst;
    let clip = revontulet_testkit::painted_clip(info.expect("valid"), properties, |_| 0.5);
    let made = drawn(clip, &FilmGrainSettings::default());
    let error = revontulet_testkit::render_frame(&made, 0).expect_err("interlaced");
    assert!(error.to_string().contains("interlaced"), "{error}");
    revontulet_testkit::check_gpu_refuses(&made, 0, "interlaced");
}

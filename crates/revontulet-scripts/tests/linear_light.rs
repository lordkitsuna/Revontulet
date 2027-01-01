//! `in_linear_light` against results of vs-jetpack's formulas in `data`, and `good_resize`.

use revontulet_api::ChromaLocation;
use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourDescription;
use revontulet_api::ColourRange;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::MatrixCoefficients;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_api::TransferFunction;
use revontulet_doubling::DoublingExt;
use revontulet_doubling::EnlargeSettings;
use revontulet_doubling::EnlargeSides;
use revontulet_doubling::Enlarger;
use revontulet_doubling::Nnedi3Neurons;
use revontulet_doubling::Nnedi3Prescreen;
use revontulet_doubling::Nnedi3Settings;
use revontulet_doubling::Nnedi3Window;
use revontulet_doubling::SangnomSettings;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::ResizeKernel;
use revontulet_networks::NetworkWeights;
use revontulet_networks::NetworksExt;
use revontulet_scripts::Doubler;
use revontulet_scripts::GoodResizeSettings;
use revontulet_scripts::LinearLightSettings;
use revontulet_scripts::LinearLightSigmoid;
use revontulet_scripts::ScriptsExt;
use revontulet_testkit::Position;

const HERMITE: ResizeKernel = ResizeKernel::bicubic(0.0, 0.0);

/// How far from an edge of the picture samples are compared: the originals mirror it there.
const MARGIN: usize = 6;

const SOURCE: &[u8] = include_bytes!("data/light_src.u8");
const SOURCE_WIDTH: usize = 96;

fn colour() -> ColourDescription {
    let mut colour = ColourDescription::default();
    colour.transfer = TransferFunction::Bt709;
    colour.range = ColourRange::Full;
    colour.matrix = MatrixCoefficients::Bt709;
    colour.chroma_location = ChromaLocation::Left;
    colour
}

fn painted(
    sample: SampleFormat,
    layout: PlaneLayout,
    paint: impl Fn(Position) -> f32 + Send + Sync + 'static,
) -> Clip {
    let shape = FrameShape::new(sample, layout, SOURCE_WIDTH, 64);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let mut properties = FrameProperties::default();
    properties.colour = colour();
    if layout == PlaneLayout::Rgb {
        properties.colour.matrix = MatrixCoefficients::Identity;
    }
    if !matches!(layout, PlaneLayout::Yuv420 | PlaneLayout::Yuv422) {
        properties.colour.chroma_location = ChromaLocation::Unspecified;
    }
    revontulet_testkit::painted_clip(info, properties, paint)
}

fn with_sigmoid() -> LinearLightSettings {
    let mut settings = LinearLightSettings::default();
    settings.sigmoid = Some(LinearLightSigmoid::default());
    settings
}

fn resized(clip: Clip, width: usize, height: usize) -> Clip {
    let made = clip.good_resize(
        width,
        height,
        &GoodResizeSettings::new(TransferFunction::Bt709, ColourRange::Full),
    );
    made.expect("valid")
}

fn floats(clip: &Clip) -> Vec<f32> {
    let frame = revontulet_testkit::render_frame(clip, 0).expect("it renders");
    let rows = frame.rows::<f32>(0).expect("floats");
    rows.flatten().copied().collect()
}

fn bytes(clip: &Clip, plane: usize) -> Vec<Vec<u8>> {
    let frame = revontulet_testkit::render_frame(clip, 0).expect("it renders");
    let rows = frame.rows::<u8>(plane).expect("8 bits");
    rows.map(<[u8]>::to_vec).collect()
}

/// In sRGB, as zimg has another curve for BT.709.
#[test]
fn it_matches_the_original() {
    let mut srgb = colour();
    srgb.transfer = TransferFunction::Srgb;
    srgb.chroma_location = ChromaLocation::Unspecified;
    let source = painted(SampleFormat::F32, PlaneLayout::Grey, |at| {
        f32::from(SOURCE[at.y * SOURCE_WIDTH + at.x]) / 255.0
    });
    let source = source.set_colour(srgb);
    let plain = LinearLightSettings::default();
    let results: [(_, _, &[u8]); 4] = [
        (
            [60, 40],
            plain.clone(),
            include_bytes!("data/light_down_0.f32"),
        ),
        (
            [60, 40],
            with_sigmoid(),
            include_bytes!("data/light_down_1.f32"),
        ),
        ([150, 100], plain, include_bytes!("data/light_up_0.f32")),
        (
            [150, 100],
            with_sigmoid(),
            include_bytes!("data/light_up_1.f32"),
        ),
    ];
    for ([width, height], settings, expected) in results {
        let made = source.clone().in_linear_light(srgb, &settings, |light| {
            light.resize(width, height, HERMITE)
        });
        let made = made.expect("valid");
        let (numbers, _) = expected.as_chunks::<4>();
        let mut largest = 0.0_f32;
        for (n, (found, expected)) in floats(&made).iter().zip(numbers).enumerate() {
            let (x, y) = (n % width, n / width);
            let is_inside = (MARGIN..width - MARGIN).contains(&x);
            if is_inside && (MARGIN..height - MARGIN).contains(&y) {
                largest = largest.max((found - f32::from_le_bytes(*expected)).abs());
            }
        }
        assert!(255.0 * largest < 0.05, "{width}, {settings:?}: {largest}");
        revontulet_testkit::check_gpu(&made, 0.0002);
    }
}

#[test]
fn without_a_change_the_picture_stays() {
    for (sample, scale) in [(SampleFormat::U8, 1.0), (SampleFormat::U10, 4.0)] {
        for layout in [PlaneLayout::Grey, PlaneLayout::Yuv444, PlaneLayout::Rgb] {
            // Colours that RGB can hold.
            let clip = painted(sample, layout, move |at| {
                let steps = if at.plane == 0 {
                    60 + at.x + at.y
                } else {
                    118 + at.x / 6
                };
                scale * steps as f32
            });
            for settings in [LinearLightSettings::default(), with_sigmoid()] {
                let mut to = colour();
                if layout == PlaneLayout::Rgb {
                    to.matrix = MatrixCoefficients::Identity;
                }
                let made = clip
                    .clone()
                    .in_linear_light(to, &settings, Ok)
                    .expect("valid");
                assert_eq!(made.info(), clip.info(), "{layout:?}");
                let frames = [&made, &clip]
                    .map(|clip| revontulet_testkit::render_frame(clip, 0).expect("it renders"));
                assert_eq!(frames[0].properties(), frames[1].properties(), "{layout:?}");
                let difference = revontulet_testkit::first_difference(&frames[0], &frames[1]);
                assert_eq!(difference, None, "{sample:?}, {layout:?}, {settings:?}");
            }
        }
    }
}

/// A soft picture without fine detail, which any good way to resize keeps.
fn soft(layout: PlaneLayout) -> Clip {
    painted(SampleFormat::U8, layout, move |at| {
        let is_small = at.plane > 0 && layout == PlaneLayout::Yuv420;
        let ratio = if is_small { 2.0 } else { 1.0 };
        let (x, y) = (ratio * at.x as f32, ratio * at.y as f32);
        let wave = (x / 9.0).sin() * (y / 7.0).cos();
        [128.0 + 90.0 * wave, 110.0 + 0.3 * x, 140.0 - 0.3 * y][at.plane]
    })
}

#[test]
fn good_resize_keeps_the_picture_in_its_place() {
    for layout in [PlaneLayout::Grey, PlaneLayout::Yuv420, PlaneLayout::Rgb] {
        let mut sizes = vec![[60, 40], [144, 96], [230, 150], [96, 128]];
        if layout == PlaneLayout::Grey {
            // More than 8 times as large, which is slow.
            sizes.push([900, 600]);
        }
        for [width, height] in sizes {
            let made = resized(soft(layout), width, height);
            assert_eq!(
                (made.info().width, made.info().height),
                (width, height),
                "the size"
            );
            let plain = soft(layout).resize(width, height, ResizeKernel::Spline36);
            let plain = plain.expect("valid");
            let (made_rows, plain_rows) = (bytes(&made, 0), bytes(&plain, 0));
            let pairs = made_rows.iter().flatten().zip(plain_rows.iter().flatten());
            let off = pairs.map(|(made, plain)| made.abs_diff(*plain)).max();
            assert!(off < Some(6), "{layout:?}, {width}x{height}: {off:?}");
            if layout == PlaneLayout::Yuv420 {
                assert!(
                    bytes(&made, 1) == bytes(&plain, 1),
                    "U is not from Spline36"
                );
                assert!(
                    bytes(&made, 2) == bytes(&plain, 2),
                    "V is not from Spline36"
                );
            }
        }
    }
    let made = resized(soft(PlaneLayout::Yuv420), 144, 96);
    revontulet_testkit::check_gpu(&made, 1.0);
}

/// Fine detail shows which light it was scaled in.
#[test]
fn good_resize_shrinks_along_bent_light() {
    let checks = |at: Position| if (at.x + at.y) % 3 == 0 { 230.0 } else { 20.0 };
    let clip = painted(SampleFormat::U8, PlaneLayout::Yuv444, checks);
    let made = bytes(&resized(clip.clone(), 48, 40), 0);
    let light = clip.plane(0).expect("it has one");
    let light = light.in_linear_light(colour(), &with_sigmoid(), |light| {
        light.resize(48, 40, HERMITE)
    });
    assert!(
        made == bytes(&light.expect("valid"), 0),
        "it was scaled in another way"
    );
}

/// Only the side that gets longer is made anew.
#[test]
fn good_resize_leaves_a_side_alone_that_stays() {
    let rows = |at: Position| if at.y % 2 == 0 { 200.0 } else { 50.0 };
    let made = resized(painted(SampleFormat::U8, PlaneLayout::Grey, rows), 120, 64);
    for (y, row) in bytes(&made, 0).iter().enumerate() {
        let expected = if y % 2 == 0 { 200 } else { 50 };
        assert!(
            row.iter().all(|sample| sample.abs_diff(expected) < 2),
            "{y}: {row:?}"
        );
    }
}

#[test]
fn the_range_and_what_frames_state_fit_the_samples() {
    let layouts = [PlaneLayout::Grey, PlaneLayout::Yuv420, PlaneLayout::Yuv422];
    let ranges = [
        (ColourRange::Limited, 126.0, [126, 100]),
        (ColourRange::Full, 126.0, [128, 96]),
        // Beyond white.
        (ColourRange::Limited, 245.0, [235, 100]),
    ];
    for layout in layouts {
        for (range, brightness, expected) in ranges {
            for width in [60, 144] {
                let clip = painted(SampleFormat::U8, layout, move |at| {
                    if at.plane == 0 { brightness } else { 100.0 }
                });
                let mut limited = ColourDescription::default();
                limited.range = ColourRange::Limited;
                let clip = clip.set_colour(limited);
                let made = clip.good_resize(
                    width,
                    40,
                    &GoodResizeSettings::new(TransferFunction::Bt709, range),
                );
                let made = made.expect("valid");
                let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
                let mut stated = colour();
                stated.range = range;
                if layout == PlaneLayout::Grey {
                    stated.chroma_location = ChromaLocation::Unspecified;
                }
                let found = frame.properties().colour;
                assert_eq!(found, stated, "{layout:?}, {range:?}, {width}");
                let planes = if layout == PlaneLayout::Grey { 1 } else { 3 };
                for plane in 0..planes {
                    let expected: u8 = expected[plane.min(1)];
                    let samples = bytes(&made, plane).concat();
                    let is_right = samples.iter().all(|sample| sample.abs_diff(expected) < 2);
                    assert!(is_right, "{layout:?}, {range:?}, {plane}: {}", samples[0]);
                }
            }
        }
    }
}

#[test]
fn the_curve_goes_from_black_to_white_with_all_settings() {
    let clip = painted(SampleFormat::F32, PlaneLayout::Grey, |at| {
        [-0.5, 0.0, 1.0, 1.5][at.x % 4]
    });
    for slope in [1.0, 6.5, 20.0] {
        for centre in [0.0, 0.1, 0.75, 1.0] {
            let mut sigmoid = LinearLightSigmoid::default();
            (sigmoid.slope, sigmoid.centre) = (slope, centre);
            let mut settings = LinearLightSettings::default();
            settings.sigmoid = Some(sigmoid);
            let made = clip
                .clone()
                .in_linear_light(colour_of_floats(), &settings, |light| {
                    for (n, found) in floats(&light).iter().take(4).enumerate() {
                        let expected = if n < 2 { 0.0 } else { 1.0 };
                        let off = (found - expected).abs();
                        assert!(off < 0.001, "{slope}, {centre}, {n}: {found}");
                    }
                    Ok(light)
                });
            revontulet_testkit::check_gpu(&made.expect("valid"), 0.001);
        }
    }
}

fn colour_of_floats() -> ColourDescription {
    let mut colour = colour();
    colour.range = ColourRange::Unspecified;
    colour
}

/// On a steep slanted edge, `nnedi3` makes fewer steps than a kernel, so the edge is in the same
/// place in all rows.
#[test]
fn enlarging_uses_the_network() {
    let edge = |x: f32, y: f32| if x > 30.0 + y / 3.0 { 200.0 } else { 50.0 };
    let clip = painted(SampleFormat::U8, PlaneLayout::Grey, move |at| {
        edge(at.x as f32, at.y as f32)
    });
    let error = |made: Clip| {
        let rows = bytes(&made, 0);
        let mut sum = 0.0;
        for (y, row) in rows.iter().enumerate().skip(12).take(104) {
            let bright: f32 = row.iter().map(|&s| (f32::from(s) - 50.0) / 150.0).sum();
            let place = row.len() as f32 - bright;
            sum += (place - 2.0 * (30.5 + (y as f32 / 2.0 - 0.25) / 3.0)).abs();
        }
        sum / 104.0
    };
    let made = resized(clip.clone(), 192, 128);
    let plain = clip.resize(192, 128, HERMITE).expect("valid");
    let [good, plain] = [made, plain].map(error);
    assert!(good < 0.8 * plain, "{good}, {plain}");
}

/// Sharp kernels go past white and black, which the way back must not make worse.
#[test]
fn what_a_filter_adds_beyond_white_is_cut_off() {
    let clip = painted(SampleFormat::F32, PlaneLayout::Grey, |at| {
        if at.x % 2 == 0 { 0.02 } else { 0.98 }
    });
    let made = clip.in_linear_light(colour_of_floats(), &with_sigmoid(), |light| {
        let wider = (Formula::clip(0) - 128.0) * 1.5 + 128.0;
        light.calculate([], &PlaneFormulas::all(wider))
    });
    for sample in floats(&made.expect("valid")).into_iter().take(8) {
        let is_end = sample.abs() < 0.001 || (sample - 1.0).abs() < 0.001;
        assert!(is_end, "{sample}");
    }
}

fn check_same(made: &Clip, expected: &Clip) {
    let [made, expected] = [made, expected].map(floats);
    for (n, (made, expected)) in made.iter().zip(&expected).enumerate() {
        assert!((made - expected).abs() < 0.0001, "{n}: {made}, {expected}");
    }
}

#[test]
fn good_resize_takes_another_way_to_double() -> Result<()> {
    let clip = painted(SampleFormat::F32, PlaneLayout::Grey, |at| {
        f32::from(SOURCE[at.y * SOURCE_WIDTH + at.x]) / 255.0
    });
    let mut enlarge = EnlargeSettings::default();
    enlarge.sides = EnlargeSides::Width;
    enlarge.doubler = Enlarger::Sangnom(SangnomSettings::default());
    let expected = clip.clone().enlarge(&enlarge)?;
    let expected = expected.in_linear_light(colour_of_floats(), &with_sigmoid(), Ok)?;
    let mut settings = GoodResizeSettings::new(TransferFunction::Bt709, ColourRange::Unspecified);
    settings.doubler = Doubler::AlongEdges(enlarge.doubler);
    check_same(&clip.good_resize(192, 64, &settings)?, &expected);
    Ok(())
}

/// The same settings as in the original.
#[test]
fn good_resize_enlarges_with_a_strong_network() {
    let clip = painted(SampleFormat::F32, PlaneLayout::Grey, |at| {
        f32::from(SOURCE[at.y * SOURCE_WIDTH + at.x]) / 255.0
    });
    let mut network = Nnedi3Settings::default();
    network.window = Nnedi3Window::W8H6;
    network.neurons = Nnedi3Neurons::N256;
    network.both_networks = true;
    network.prescreen = Nnedi3Prescreen::Level2;
    let mut enlarge = EnlargeSettings::default();
    enlarge.sides = EnlargeSides::Width;
    enlarge.doubler = Enlarger::Nnedi3(network);
    let expected = clip.clone().enlarge(&enlarge).expect("valid");
    let expected = expected.in_linear_light(colour_of_floats(), &with_sigmoid(), Ok);
    let made = clip.good_resize(
        192,
        64,
        &GoodResizeSettings::new(TransferFunction::Bt709, ColourRange::Unspecified),
    );
    let [made, expected] = [made, expected].map(|clip| floats(&clip.expect("valid")));
    for (n, (made, expected)) in made.iter().zip(&expected).enumerate() {
        assert!((made - expected).abs() < 0.0001, "{n}: {made}, {expected}");
    }
}

#[test]
fn good_resize_enlarges_with_a_network_of_your_own() -> Result<()> {
    let weights = NetworkWeights::open("../../plugins/networks/tests/data/artcnn_small.onnx")?;
    let clip = painted(SampleFormat::F32, PlaneLayout::Grey, |at| {
        f32::from(SOURCE[at.y * SOURCE_WIDTH + at.x]) / 255.0
    });
    let (width, height) = (clip.info().width, clip.info().height);
    let mut settings = GoodResizeSettings::new(TransferFunction::Bt709, ColourRange::Unspecified);
    settings.doubler = Doubler::ArtCnn(weights.clone());

    let doubled = clip.clone().artcnn(&weights)?;
    for (width, height) in [(2 * width, height), (width, 2 * height)] {
        let scaled = |light: Clip| light.resize(width, height, HERMITE);
        let doubled = doubled.clone();
        let expected = doubled.in_linear_light(colour_of_floats(), &with_sigmoid(), scaled)?;
        let made = clip.clone().good_resize(width, height, &settings)?;
        check_same(&made, &expected);
    }

    // Three doublings at the most, and none to shrink.
    let made = clip.clone().good_resize(9 * width, 9 * height, &settings)?;
    assert_eq!(made.info().width, 9 * width);
    settings.doubler = GoodResizeSettings::new(TransferFunction::Bt709, ColourRange::Full).doubler;
    let plain = clip.clone().good_resize(width / 2, height, &settings)?;
    settings.doubler = Doubler::ArtCnn(weights);
    let made = clip.good_resize(width / 2, height, &settings)?;
    assert_eq!(floats(&made), floats(&plain));

    settings.transfer = TransferFunction::Linear;
    let refused = soft(PlaneLayout::Grey);
    settings.range = ColourRange::Full;
    let refused = refused.good_resize(width, 2 * height, &settings);
    let error = refused
        .expect_err("it was not trained for that")
        .to_string();
    assert!(error.contains("ArtCNN was trained"), "{error}");
    settings.transfer = TransferFunction::Bt709;
    let refused = soft(PlaneLayout::Rgb).good_resize(2 * width, height, &settings);
    let error = refused.expect_err("RGB has no brightness").to_string();
    assert!(error.contains("for a single plane"), "{error}");
    Ok(())
}

#[test]
fn what_cannot_be_done_is_refused() {
    let refused = |made: Result<Clip>, part: &str| {
        let error = made.expect_err("it cannot be done").to_string();
        assert!(error.contains(part), "{error}");
    };
    let grey = || soft(PlaneLayout::Grey);
    let plain = LinearLightSettings::default();
    let without = ColourDescription::default();
    refused(
        grey().in_linear_light(without, &plain, Ok),
        "invalid colour",
    );
    let stored = |width, transfer, range| {
        grey().good_resize(width, 40, &GoodResizeSettings::new(transfer, range))
    };
    let (bt709, full) = (TransferFunction::Bt709, ColourRange::Full);
    refused(
        stored(60, TransferFunction::Unspecified, full),
        "good_resize: invalid colour: it has to state a transfer",
    );
    refused(
        stored(60, bt709, ColourRange::Unspecified),
        "good_resize: invalid colour: it has to state a range",
    );
    refused(stored(0, bt709, full), "the size is 0x40");
    let mut without = colour();
    without.matrix = MatrixCoefficients::Unspecified;
    let made = soft(PlaneLayout::Yuv444).in_linear_light(without, &plain, Ok);
    refused(
        made,
        "in_linear_light: invalid colour: it has to state a matrix",
    );
    let small = soft(PlaneLayout::Yuv420);
    refused(
        small.in_linear_light(colour(), &plain, Ok),
        "in_linear_light",
    );
    let numbers = [
        (0.9, 0.5, "slope"),
        (20.1, 0.5, "slope"),
        (f32::NAN, 0.5, "slope"),
        (6.0, -0.1, "centre"),
        (6.0, 1.1, "centre"),
    ];
    for (slope, centre, part) in numbers {
        let mut sigmoid = LinearLightSigmoid::default();
        (sigmoid.slope, sigmoid.centre) = (slope, centre);
        let mut settings = plain.clone();
        settings.sigmoid = Some(sigmoid);
        let made = grey().in_linear_light(colour(), &settings, Ok);
        refused(made, &format!("in_linear_light: invalid {part}"));
    }
    let mut hdr = colour();
    hdr.transfer = TransferFunction::Pq;
    let made = resized(grey().set_colour(hdr), 60, 40);
    revontulet_testkit::render_frame(&made, 0).expect_err("it takes tone mapping");
}

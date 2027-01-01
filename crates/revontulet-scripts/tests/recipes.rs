//! The recipes of `docs/filters.md` that are more than one filter. They stand there word for word.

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
use revontulet_colour::ColourExt;
use revontulet_colour::RetinexSettings;
use revontulet_edges::EdgeMaskSettings;
use revontulet_edges::EdgeOperator;
use revontulet_edges::EdgesExt;
use revontulet_filters::Blur;
use revontulet_filters::Conversion;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::ResizeKernel;
use revontulet_filters::SampleRead;
use revontulet_grain::DebandSettings;
use revontulet_grain::GrainExt;
use revontulet_motion::CompensateSettings;
use revontulet_motion::MotionExt;
use revontulet_motion::MotionSearchSettings;
use revontulet_networks::NetworkWeights;
use revontulet_networks::NetworksExt;
use revontulet_scripts::ScriptsExt;
use revontulet_testkit::Position;

const SIDE: usize = 64;

fn painted(paint: impl Fn(Position) -> f32 + Send + Sync + 'static) -> Clip {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, SIDE, SIDE);
    let info = ClipInfo::try_new(shape, 3).expect("a valid clip");
    let paint = move |at| paint(at) / 255.0;
    revontulet_testkit::painted_clip(info, FrameProperties::default(), paint)
}

/// Checks the samples of the middle frame that are 16 or more from the edges, in steps of 8 bits.
fn check(clip: &Clip, expected: impl Fn(Position) -> f32) {
    let frame = revontulet_testkit::render_frame(clip, 1).expect("it renders");
    for (y, row) in frame.rows::<f32>(0).expect("floats").enumerate() {
        for (x, &found) in row.iter().enumerate() {
            let is_inside = [x, y].iter().all(|place| (16..SIDE - 16).contains(place));
            let at = Position {
                frame: 1,
                plane: 0,
                x,
                y,
            };
            let (found, expected) = (found * 255.0, expected(at));
            let is_close = (found - expected).abs() < 0.1;
            assert!(!is_inside || is_close, "{x}, {y}: {found}, not {expected}");
        }
    }
    revontulet_testkit::check_gpu(clip, 0.0001);
}

fn with_detail_of(disc: Clip, stream: Clip) -> Result<Clip> {
    let soft = |clip: Clip| clip.blur(Blur::Gaussian(1.5), Blur::Gaussian(1.5));
    let detail = Formula::clip(1) - Formula::clip(2);
    let merged = PlaneFormulas::all(Formula::clip(0) + detail);
    soft(disc)?.calculate([stream.clone(), soft(stream)?], &merged)
}

#[test]
fn detail_comes_from_one_clip_and_the_rest_from_the_other() {
    let detail = |at: Position| {
        if (at.x + at.y).is_multiple_of(2) {
            10.0
        } else {
            -10.0
        }
    };
    let disc = painted(|_| 120.0);
    let stream = painted(move |at| 100.0 + detail(at));
    let made = with_detail_of(disc, stream).expect("valid settings");
    check(&made, |at| 120.0 + detail(at));
}

fn held_to_motion(source: Clip, filtered: Clip) -> Result<Clip> {
    let motion = source
        .clone()
        .find_motion(&MotionSearchSettings::default())?;
    let moved = |offset| {
        let mut settings = CompensateSettings::default();
        settings.offset = offset;
        source.clone().compensate(&motion, &settings)
    };
    let sources = [source.clone(), moved(-1)?, moved(1)?];
    let [now, before, after] = [1, 2, 3].map(Formula::clip);
    let least = now.min(before.clone()).min(after.clone());
    let most = now.max(before).max(after);
    filtered.calculate(
        sources,
        &PlaneFormulas::all(Formula::clip(0).clamp(least, most)),
    )
}

/// Where the picture only moves, all three frames show the same, so a filter cannot change it.
#[test]
fn a_filter_is_held_to_what_moves() {
    // Waves that do not repeat, as the search has to tell places apart. They move by 2 samples in
    // each frame.
    let picture = |at: Position| {
        let (x, y) = ((at.x + at.frame * 2) as f32, at.y as f32);
        let waves = [
            (x * 0.31).sin() * (y * 0.37).cos(),
            (x * 0.83 + y * 0.49).sin(),
            (x * 0.57 - y * 0.71).sin(),
            (x * x * 0.011 + y * 0.9).sin(),
        ];
        120.0 + waves.iter().sum::<f32>() * 20.0
    };
    let source = painted(picture);
    let filtered =
        painted(move |at| picture(at) + if at.x.is_multiple_of(3) { 30.0 } else { -9.0 });
    let made = held_to_motion(source, filtered).expect("valid settings");
    check(&made, picture);
}

fn without_banding(clip: Clip) -> Result<Clip> {
    let mut settings = DebandSettings::default();
    settings.threshold = 1.5;
    settings.chroma_threshold = 1.5;
    let is_edge = Formula::clip(0).is_above(31.0).choose(255.0, 0.0);
    let edges = clip.clone().dark_edge_mask(1.0)?;
    let edges = edges.calculate([], &PlaneFormulas::all(is_edge))?;
    clip.clone().deband(&settings)?.merge(clip, edges)
}

/// Bands of 8 rows, one step apart, on the left, and a bright area on the right.
#[test]
fn bands_go_and_edges_stay() {
    const BRIGHT: usize = 40;
    let picture = |at: Position| {
        let band = (at.y / 8) as f32;
        100.0 + band + if at.x >= BRIGHT { 80.0 } else { 0.0 }
    };
    let shape = FrameShape::new(SampleFormat::U16, PlaneLayout::Yuv420, SIDE, SIDE);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let mut properties = FrameProperties::default();
    properties.colour.range = ColourRange::Limited;
    let paint = move |at: Position| 256.0 * if at.plane == 0 { picture(at) } else { 128.0 };
    let clip = revontulet_testkit::painted_clip(info, properties, paint);
    let made = without_banding(clip).expect("valid settings");
    let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
    let mut smoothed = 0;
    for (y, row) in frame.rows::<u16>(0).expect("16 bits").enumerate() {
        for (x, &found) in row.iter().enumerate() {
            let at = Position {
                frame: 0,
                plane: 0,
                x,
                y,
            };
            let off = (f32::from(found) / 256.0 - picture(at)).abs();
            assert!(off < 1.0, "{x}, {y}: {off} steps off");
            if x.abs_diff(BRIGHT) <= 1 {
                assert!(off == 0.0, "{x}, {y} is at the edge: {off} steps off");
            } else if off > 0.1 {
                smoothed += 1;
            }
        }
    }
    assert!(
        smoothed > SIDE * SIDE / 8,
        "only {smoothed} samples changed"
    );
    revontulet_testkit::check_gpu(&made, 256.0);
}

fn smoothed_in_passes(clip: Clip) -> Result<Clip> {
    let mut smooth = clip;
    for pass in 1..=3_u8 {
        let mut settings = DebandSettings::default();
        settings.radius = 16 * usize::from(pass);
        settings.threshold = 0.77 / f32::from(pass);
        settings.chroma_threshold = settings.threshold;
        settings.seed = u32::from(pass);
        smooth = smooth.deband(&settings)?;
    }
    Ok(smooth)
}

#[test]
fn more_passes_leave_less_banding() {
    // A slope of one step of 8 bits in 32 samples, in steps of 10 bits.
    let slope = |at: Position| 100.0 + (at.x + at.y) as f32 / 32.0;
    let clip = painted(move |at| (slope(at) * 4.0).floor() / 4.0 + 0.125);
    let error = |clip: &Clip| {
        let frame = revontulet_testkit::render_frame(clip, 1).expect("it renders");
        let (mut sum, mut count) = (0.0, 0.0);
        for (y, row) in frame.rows::<f32>(0).expect("floats").enumerate() {
            for (x, &found) in row.iter().enumerate() {
                let at = Position {
                    frame: 1,
                    plane: 0,
                    x,
                    y,
                };
                sum += (found * 255.0 - slope(at)).powi(2);
                count += 1.0;
            }
        }
        (sum / count).sqrt()
    };
    let mut once = DebandSettings::default();
    once.radius = 16;
    once.threshold = 0.77;
    let once = clip.clone().deband(&once).expect("valid settings");
    let made = smoothed_in_passes(clip.clone()).expect("valid settings");
    let (before, once, after) = (error(&clip), error(&once), error(&made));
    assert!(
        once < 0.8 * before && after < 0.8 * once,
        "{before}, {once}, {after}"
    );
    revontulet_testkit::check_gpu(&made, 0.0001);
}

fn in_false_colours(mask: Clip) -> Result<Clip> {
    let colour = |middle: f32| {
        let apart = (Formula::clip(0) * 4.0 / 255.0 - middle).abs();
        let strength = (Formula::from(1.5) - apart).clamp(0.0, 1.0);
        mask.clone()
            .calculate([], &PlaneFormulas::all(strength * 255.0))
    };
    let mut shown = ColourDescription::default();
    shown.matrix = MatrixCoefficients::Identity;
    shown.range = ColourRange::Full;
    let picture = colour(3.0)?.join_planes([colour(2.0)?, colour(1.0)?], PlaneLayout::Rgb)?;
    Ok(picture.set_colour(shown))
}

#[test]
fn masks_get_false_colours() {
    let greys = [0.0, 0.25, 0.5, 0.75, 1.0];
    // A mask may still say what the video was that it came from.
    let mut video = ColourDescription::default();
    video.matrix = MatrixCoefficients::Bt709;
    video.range = ColourRange::Limited;
    let mask = painted(move |at| greys[at.x % 5] * 255.0).set_colour(video);
    let made = in_false_colours(mask).expect("valid settings");
    let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
    let colour = &frame.properties().colour;
    assert_eq!(colour.range, ColourRange::Full, "of what is shown");
    assert_eq!(colour.matrix, MatrixCoefficients::Identity, "RGB");
    let expected = [
        [0.0, 0.0, 0.5, 1.0, 0.5],
        [0.0, 0.5, 1.0, 0.5, 0.0],
        [0.5, 1.0, 0.5, 0.0, 0.0],
    ];
    for (plane, expected) in expected.iter().enumerate() {
        let mut rows = frame.rows::<f32>(plane).expect("floats");
        let row = rows.next().expect("a row");
        for (found, expected) in row.iter().zip(expected) {
            assert!((found - expected).abs() < 0.001, "plane {plane}: {row:?}");
        }
    }
    revontulet_testkit::check_gpu(&made, 0.0001);
}

fn all_lines(clip: Clip) -> Result<Clip> {
    let brightness = clip.plane(0)?;
    let soft = Blur::Gaussian(1.0);
    let blurred = brightness.clone().blur(soft, soft)?;
    let ends = [
        blurred.clone().plane_minimum(),
        blurred.clone().plane_maximum(),
    ];
    let [sample, least, most] = [0, 1, 2].map(Formula::clip);
    let stretched = (sample - least.clone()) * 255.0 / (most - least);
    let mut full = ColourDescription::default();
    full.range = ColourRange::Full;
    let stretched = blurred
        .calculate(ends, &PlaneFormulas::all(stretched))?
        .set_colour(full);

    let mut edges = EdgeMaskSettings::default();
    edges.blur = 1.0;
    let thin = [(-1, -1), (1, -1), (-1, 1), (1, 1)]
        .into_iter()
        .fold(Formula::clip(0), |least, (x, y)| {
            least.min(SampleRead::clip(0).shifted(x, y))
        });
    let mut masks = Vec::new();
    for cut in [0.000_125, 0.002_5, 0.005_5] {
        let mut retinex = RetinexSettings::default();
        retinex.sizes = vec![50.0, 200.0, 350.0];
        retinex.cut_bright = cut;
        let found = stretched.clone().retinex(&retinex)?.edge_mask(&edges)?;
        masks.push(found.calculate([], &PlaneFormulas::all(thin.clone()))?);
    }
    for threshold in [0.011, 0.013] {
        masks.push(brightness.clone().line_mask(255.0 * threshold)?);
    }
    edges.blur = 0.0;
    edges.operator = EdgeOperator::Kirsch;
    let sum = (1..=masks.len()).fold(Formula::clip(0), |sum, clip| sum + Formula::clip(clip));
    brightness
        .edge_mask(&edges)?
        .calculate(masks, &PlaneFormulas::all(sum.min(255.0)))
}

/// The line is one step brighter than the dark around it, with a bright area far away.
#[test]
fn lines_are_found_in_the_dark() {
    let picture = |at: Position| match at.x {
        20..=21 => 5.0,
        48.. => 200.0,
        _ => 4.0,
    };
    let made = all_lines(painted(picture)).expect("valid settings");
    let plain = {
        let mut settings = EdgeMaskSettings::default();
        settings.blur = 0.0;
        settings.operator = EdgeOperator::Kirsch;
        painted(picture).edge_mask(&settings)
    };
    let row = |clip: &Clip| {
        let frame = revontulet_testkit::render_frame(clip, 1).expect("it renders");
        let row = frame.rows::<f32>(0).expect("floats").nth(SIDE / 2);
        row.expect("a row in the middle")
            .iter()
            .map(|sample| sample * 255.0)
            .collect::<Vec<f32>>()
    };
    let (made, plain, clip) = (row(&made), row(&plain.expect("valid settings")), made);
    assert!(made[20] > plain[20] + 1.0, "{made:?}, {plain:?}");
    assert!(made[47] > 254.9 && made[47] < 255.1, "{made:?}");
    assert!(made[34].abs() < 0.1 && made[60].abs() < 0.1, "{made:?}");
    revontulet_testkit::check_gpu(&clip, 0.002);
}

fn dark_places(clip: Clip) -> Result<Clip> {
    let (white, black) = (77.0, 128.0);
    let fade = (Formula::from(black) - Formula::clip(0)) * 255.0 / (black - white);
    clip.plane(0)?
        .calculate([], &PlaneFormulas::all(fade.clamp(0.0, 255.0)))
}

#[test]
fn dark_places_are_white() {
    let made = dark_places(painted(|at| at.x as f32 * 4.0)).expect("valid settings");
    check(&made, |at| {
        ((128.0 - at.x as f32 * 4.0) * 5.0).clamp(0.0, 255.0)
    });
}

fn twice_as_large(clip: Clip, weights: &NetworkWeights) -> Result<Clip> {
    let (width, height) = (2 * clip.info().width, 2 * clip.info().height);
    let layout = clip.info().layout;
    let mut floats = Conversion::default();
    floats.sample = Some(SampleFormat::F32);
    let clip = clip.convert(&floats)?;
    let brightness = clip.clone().plane(0)?.artcnn(weights)?;
    let colours = clip.resize(width, height, ResizeKernel::bicubic(0.0, 0.5))?;
    let [u, v] = [colours.clone().plane(1)?, colours.plane(2)?];
    brightness.join_planes([u, v], layout)
}

#[test]
fn colours_follow_the_enlarged_brightness() -> Result<()> {
    let weights = NetworkWeights::open("../../plugins/networks/tests/data/artcnn_small.onnx")?;
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Yuv420, SIDE, SIDE);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let mut stated = FrameProperties::default();
    stated.colour.range = ColourRange::Limited;
    stated.colour.matrix = MatrixCoefficients::Bt709;
    stated.colour.chroma_location = ChromaLocation::Left;
    let paint = |at: Position| [60 + at.x + at.y, 90 + at.x, 150 + at.y][at.plane] as f32;
    let clip = revontulet_testkit::painted_clip(info, stated, paint);
    let made = twice_as_large(clip.clone(), &weights)?;
    let found = revontulet_testkit::render_frame(&made, 0)?;
    assert_eq!(made.info().layout, PlaneLayout::Yuv420);
    assert_eq!([made.info().width, made.info().height], [2 * SIDE; 2]);

    let mut floats = Conversion::default();
    floats.sample = Some(SampleFormat::F32);
    let alone = clip.convert(&floats)?.plane(0)?.artcnn(&weights)?;
    let alone = revontulet_testkit::render_frame(&alone, 0)?;
    for (alone, found) in alone.rows::<f32>(0)?.zip(found.rows::<f32>(0)?) {
        for (alone, found) in alone.iter().zip(found) {
            // Putting planes together can change the last digits.
            let is_same = (alone - found).abs() < 1e-6;
            assert!(is_same, "the brightness is {found}, and {alone} alone");
        }
    }
    // 112 is the most that U or V can be away from 128, which is then 0.5.
    let middle = |plane: usize| -> Result<f32> {
        let row = found.rows::<f32>(plane)?.nth(SIDE / 2);
        Ok(row.expect("a row in the middle")[SIDE / 2] * 224.0 + 128.0)
    };
    for (plane, expected) in [(1, 90.0 + 16.0), (2, 150.0 + 16.0)] {
        let found = middle(plane)?;
        assert!((found - expected).abs() < 0.5, "{plane}: {found}");
    }
    revontulet_testkit::check_gpu(&made, 0.0001);
    Ok(())
}

fn mirrored(right: f32) -> Formula {
    let place = Formula::column() + right;
    let from_left = (place + 0.5).abs() - 0.5;
    let beyond = from_left.clone() - (Formula::width() - 1.0);
    let column = from_left - (beyond * 2.0 - 1.0).max(0.0);
    SampleRead::clip(0).at(column, Formula::row())
}

#[test]
fn a_mirrored_read_turns_back_at_both_edges() -> Result<()> {
    let clip = painted(|at| (at.x * 3 + at.y) as f32);
    for right in [-5.0, 0.0, 7.0] {
        let made = clip.clone();
        let made = made.calculate([], &PlaneFormulas::all(mirrored(right)))?;
        let frame = revontulet_testkit::render_frame(&made, 1)?;
        for (y, row) in frame.rows::<f32>(0)?.enumerate() {
            for (x, found) in row.iter().enumerate() {
                let place = x as i32 + right as i32;
                let side = SIDE as i32;
                let place = match place {
                    ..0 => -1 - place,
                    _ if place >= side => 2 * side - 1 - place,
                    _ => place,
                };
                let expected = (place * 3) as f32 + y as f32;
                let is_right = (found * 255.0 - expected).abs() < 0.01;
                assert!(is_right, "{right}, {x}: {found}, {expected}");
            }
        }
        revontulet_testkit::check_gpu(&made, 0.0001);
    }
    Ok(())
}

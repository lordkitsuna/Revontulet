//! `clahe` against what CLAHE of vszip makes, and what is ours alone.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourRange;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_colour::ClaheSettings;
use revontulet_colour::ColourExt;

const WIDTH: usize = 100;
const HEIGHT: usize = 64;
const SIZE: usize = WIDTH * HEIGHT;

/// How often each sample of `SOURCE` is repeated in both directions, so that tiles are as large as in
/// real video. The original spreads up to 255 samples of a tile unevenly.
const SCALE: usize = 8;

/// A slope with waves, noise, a black box and a white one.
const SOURCE: &[u8] = include_bytes!("data/clahe_src.u8");
/// One picture for each of `CASES`, of which only the first of `SCALE` rows and columns is here.
const MADE: &[u8] = include_bytes!("data/clahe_made.u8");

/// The limit, columns and rows.
const CASES: [(f32, usize, usize); 4] = [(7.0, 3, 3), (2.0, 8, 5), (256.0, 1, 1), (40.0, 7, 2)];

fn clip(sample: SampleFormat, layout: PlaneLayout, range: ColourRange) -> Clip {
    let shape = FrameShape::new(sample, layout, WIDTH * SCALE, HEIGHT * SCALE);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let mut properties = FrameProperties::default();
    properties.colour.range = range;
    revontulet_testkit::painted_clip(info, properties, move |at| {
        let number = f32::from(SOURCE[at.y / SCALE * WIDTH + at.x / SCALE]);
        number / 255.0 * sample.max_value().map_or(1.0, f32::from)
    })
}

fn made(clip: Clip, (limit, columns, rows): (f32, usize, usize)) -> Clip {
    let mut settings = ClaheSettings::default();
    (settings.limit, settings.columns, settings.rows) = (limit, columns, rows);
    clip.clahe(&settings).expect("valid settings")
}

/// Samples from 0 for black to 255 for white.
fn samples(clip: &Clip, plane: usize) -> Vec<f32> {
    let frame = revontulet_testkit::render_frame(clip, 0).expect("it renders");
    let numbers: Vec<f32> = match clip.info().sample {
        SampleFormat::U8 => {
            let rows = frame.rows::<u8>(plane).expect("8 bits").flatten();
            rows.map(|&number| f32::from(number)).collect()
        }
        SampleFormat::F32 => {
            let rows = frame.rows::<f32>(plane).expect("floats").flatten();
            rows.map(|number| number * 255.0).collect()
        }
        _ => {
            let rows = frame.rows::<u16>(plane).expect("16 bits").flatten();
            rows.map(|&number| f32::from(number)).collect()
        }
    };
    let most = clip.info().sample.max_value().map_or(255.0, f32::from);
    numbers
        .into_iter()
        .map(|number| number / most * 255.0)
        .collect()
}

#[test]
fn it_equals_the_original_but_for_rounding() {
    assert_eq!(MADE.len(), CASES.len() * SIZE, "all cases");
    for (case, expected) in CASES.into_iter().zip(MADE.as_chunks::<SIZE>().0) {
        let (_, columns, rows) = case;
        let count = (WIDTH * SCALE / columns) * (HEIGHT * SCALE / rows);
        // The original spreads up to 255 samples of a tile from its darkest level on, which puts up
        // to 64 of them too low.
        let uneven = 64.0 / count as f32 * 255.0;
        // It rounds its curves and then the result. In 8 bits, so does ours.
        for (sample, rounded) in [
            (SampleFormat::U8, 1.5),
            (SampleFormat::U16, 1.0),
            (SampleFormat::F32, 1.0),
        ] {
            let most = uneven + rounded + 0.001;
            let clip = made(clip(sample, PlaneLayout::Grey, ColourRange::Full), case);
            let found = samples(&clip, 0);
            let rows = found
                .as_chunks::<{ WIDTH * SCALE }>()
                .0
                .iter()
                .step_by(SCALE);
            let found = rows.flat_map(|row| row.iter().step_by(SCALE));
            for (place, (found, &expected)) in found.zip(expected).enumerate() {
                let is_close = (found - f32::from(expected)).abs() <= most;
                assert!(
                    is_close,
                    "{sample:?} {case:?}: {found}, not {expected}, at {place}"
                );
            }
            let step = sample
                .max_value()
                .map_or(1.0 / 255.0, |most| f32::from(most) / 255.0);
            revontulet_testkit::check_gpu(&clip, if step < 1.0 { 1e-5 } else { 1.0 });
        }
    }
}

/// If all 220 levels of limited range occur equally often, each becomes the share of samples up to
/// it, in one frame of 8 bits as in one of 10 bits.
#[test]
fn limited_range_is_counted_in_its_own_levels() {
    for (sample, step) in [(SampleFormat::U8, 1), (SampleFormat::U10, 4)] {
        let shape = FrameShape::new(sample, PlaneLayout::Grey, 220, 40);
        let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
        let mut properties = FrameProperties::default();
        properties.colour.range = ColourRange::Limited;
        let slope = revontulet_testkit::painted_clip(info, properties, move |at| {
            ((16 + at.x) * step) as f32
        });
        let clip = made(slope, (1.0, 1, 1));
        let frame = revontulet_testkit::render_frame(&clip, 0).expect("it renders");
        assert_eq!(frame.properties().colour.range, ColourRange::Limited);
        let row: Vec<u16> = if sample == SampleFormat::U8 {
            let row = frame.rows::<u8>(0).expect("8 bits").next().expect("a row");
            row.iter().map(|&number| number.into()).collect()
        } else {
            let row = frame
                .rows::<u16>(0)
                .expect("16 bits")
                .next()
                .expect("a row");
            row.to_vec()
        };
        for (level, found) in row.into_iter().enumerate() {
            let share = (level + 1) as f32 / 220.0;
            let expected = ((16.0 + share * 219.0) * step as f32).round();
            assert_eq!(f32::from(found), expected, "{sample:?}, level {level}");
        }
        revontulet_testkit::check_gpu(&clip, 0.0);
    }
}

/// In a frame of one colour, 130 of the 4096 samples in a tile are within the limit: 7 times the mean
/// of 220 levels. The others go to all levels alike.
#[test]
fn even_frames_keep_their_order() {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 64, 64);
    let info = ClipInfo::try_new(shape, 220).expect("a valid clip");
    let mut properties = FrameProperties::default();
    properties.colour.range = ColourRange::Limited;
    let clip = revontulet_testkit::painted_clip(info, properties, |at| (16 + at.frame) as f32);
    let clip = made(clip, (7.0, 1, 1));
    for level in 0..220 {
        let made = revontulet_testkit::render_frame(&clip, level).expect("it renders");
        let found = made.rows::<u8>(0).expect("8 bits").next().expect("a row")[0];
        let count = 130.0 + (4096.0 - 130.0) * (level + 1) as f32 / 220.0;
        let expected = (16.0 + count / 4096.0 * 219.0).round();
        assert_eq!(f32::from(found), expected, "level {level}");
    }
}

/// What is no number counts as black, and infinite samples as black or white.
#[test]
fn odd_samples_become_finite() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 64, 64);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), |at| {
        match [at.x, at.y] {
            [3, 3] => f32::NAN,
            [4, 3] => f32::INFINITY,
            [5, 3] => f32::NEG_INFINITY,
            _ => at.x as f32 / 64.0,
        }
    });
    let clip = made(clip, (7.0, 1, 1));
    let found = samples(&clip, 0);
    let [none, white, black] = [3, 4, 5].map(|x| found[3 * 64 + x]);
    assert_eq!(none, black, "no number counts as black");
    assert!((white - 255.0).abs() < 0.01, "{white} is not white");
    revontulet_testkit::check_gpu(&clip, 1e-5);
}

/// Between the 256 levels that are counted, the curve goes on evenly.
#[test]
fn fine_slopes_stay_fine() {
    let shape = FrameShape::new(SampleFormat::U16, PlaneLayout::Grey, 2048, 8);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let mut properties = FrameProperties::default();
    properties.colour.range = ColourRange::Full;
    let slope =
        revontulet_testkit::painted_clip(info, properties, |at| 20000.0 + at.x as f32 * 4.0);
    let clip = made(slope, (7.0, 1, 1));
    let frame = revontulet_testkit::render_frame(&clip, 0).expect("it renders");
    let row = frame
        .rows::<u16>(0)
        .expect("16 bits")
        .next()
        .expect("a row");
    for (place, pair) in row.array_windows::<2>().enumerate() {
        let rise = i32::from(pair[1]) - i32::from(pair[0]);
        // One 8-bit step is 257.
        assert!((1..80).contains(&rise), "it rises by {rise} at {place}");
    }
}

#[test]
fn colours_stay_as_they_are() {
    for (layout, expected) in [
        (PlaneLayout::Yuv420, [false, true, true]),
        (PlaneLayout::Rgb, [false, false, false]),
    ] {
        let source = clip(SampleFormat::U8, layout, ColourRange::Full);
        let clip = made(source.clone(), CASES[0]);
        let is_same = [0, 1, 2].map(|plane| samples(&clip, plane) == samples(&source, plane));
        assert_eq!(is_same, expected, "{layout:?}");
        revontulet_testkit::check_gpu(&clip, 1.0);
    }
}

#[test]
fn what_cannot_be_done_is_refused() {
    for (case, part) in [
        ((0.5, 3, 3), "invalid limit"),
        ((f32::NAN, 3, 3), "invalid limit"),
        ((7.0, 0, 3), "invalid columns"),
        ((7.0, 3, 17), "invalid rows"),
    ] {
        let mut settings = ClaheSettings::default();
        (settings.limit, settings.columns, settings.rows) = case;
        let clip = clip(SampleFormat::U8, PlaneLayout::Grey, ColourRange::Full);
        let error = clip.clahe(&settings).expect_err("out of range").to_string();
        assert!(error.contains(part), "{error}");
    }
    let clip = made(
        clip(
            SampleFormat::U8,
            PlaneLayout::Grey,
            ColourRange::Unspecified,
        ),
        CASES[0],
    );
    let error = revontulet_testkit::render_frame(&clip, 0);
    let error = error.expect_err("the range is not known").to_string();
    assert!(error.contains("colour range"), "{error}");
}

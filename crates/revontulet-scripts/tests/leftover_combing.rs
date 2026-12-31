//! `vinverse` and `even_out_fades`, against vs-jetpack's results in `data`.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_filters::FiltersExt;
use revontulet_scripts::FadeStrength;
use revontulet_scripts::ScriptsExt;
use revontulet_scripts::VinverseSettings;
use revontulet_testkit::Position;

const WIDTH: usize = 96;
const HEIGHT: usize = 64;

/// How many rows at the top and bottom depend on what lies beyond the picture. The original mirrors
/// there, and here the last row repeats.
const BORDER: usize = 3;

/// A moving picture with rows of two moments. On the left the older ones are blended away in part.
const COMBED: &[u8] = include_bytes!("data/comb_src.u8");

/// Rows of 0.8 and 0.6 times the brightness in turn.
const FADED: &[u8] = include_bytes!("data/fade_src.f32");

const BLACK: [f32; 3] = [0.0, 128.0, 128.0];

fn numbers(bytes: &[u8]) -> Vec<f32> {
    let (numbers, _) = bytes.as_chunks::<4>();
    numbers
        .iter()
        .map(|&bytes| f32::from_le_bytes(bytes))
        .collect()
}

fn painted(shape: FrameShape, paint: impl Fn(Position) -> f32 + Send + Sync + 'static) -> Clip {
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    revontulet_testkit::painted_clip(info, FrameProperties::default(), paint)
}

fn combed(sample: SampleFormat, layout: PlaneLayout) -> Clip {
    let scale = if sample == SampleFormat::F32 {
        1.0 / 255.0
    } else {
        1.0
    };
    painted(FrameShape::new(sample, layout, WIDTH, HEIGHT), move |at| {
        f32::from(COMBED[at.y * WIDTH + at.x]) * scale
    })
}

fn faded() -> Clip {
    let faded = numbers(FADED);
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, WIDTH, HEIGHT);
    painted(shape, move |at| faded[at.y * WIDTH + at.x])
}

/// The samples of a plane in steps of 8-bit video.
fn steps(clip: &Clip, plane: usize) -> Vec<f32> {
    let frame = revontulet_testkit::render_frame(clip, 0).expect("it renders");
    if clip.info().sample == SampleFormat::F32 {
        let rows = frame.rows::<f32>(plane).expect("floats");
        rows.flatten().map(|sample| sample * 255.0).collect()
    } else {
        let rows = frame.rows::<u8>(plane).expect("8 bits");
        rows.flatten().map(|&sample| f32::from(sample)).collect()
    }
}

/// How far two pictures are apart at most, without so many rows at the top and bottom.
fn farthest(found: &[f32], expected: &[f32], border: usize) -> f32 {
    assert_eq!(found.len(), expected.len(), "both have the same size");
    let inside = border * WIDTH..found.len() - border * WIDTH;
    let pairs = found[inside.clone()].iter().zip(&expected[inside]);
    pairs.fold(0.0, |most, (one, other)| (one - other).abs().max(most))
}

#[test]
fn vinverse_matches_the_original() {
    let mut changed = VinverseSettings::default();
    changed.sharpness = 1.5;
    changed.kept_if_unlike = 0.6;
    let mut limited = VinverseSettings::default();
    limited.most_change = 6.0;
    let cases: [(VinverseSettings, &[u8]); 3] = [
        (
            VinverseSettings::default(),
            include_bytes!("data/vinv_default.f32"),
        ),
        (changed, include_bytes!("data/vinv_changed.f32")),
        (limited, include_bytes!("data/vinv_limited.f32")),
    ];
    for (settings, expected) in cases {
        let expected: Vec<f32> = numbers(expected)
            .iter()
            .map(|number| number * 255.0)
            .collect();
        let made = combed(SampleFormat::F32, PlaneLayout::Grey).vinverse(&settings);
        let made = made.expect("valid settings");
        let off = farthest(&steps(&made, 0), &expected, BORDER);
        assert!(off < 0.001, "{settings:?}: {off}");
        revontulet_testkit::check_gpu(&made, 0.0001);
        // Only the end is rounded.
        let made = combed(SampleFormat::U8, PlaneLayout::Yuv444).vinverse(&settings);
        let made = made.expect("valid settings");
        for plane in 0..3 {
            let off = farthest(&steps(&made, plane), &expected, BORDER);
            assert!(off < 0.51, "{settings:?}, plane {plane}: {off}");
        }
        revontulet_testkit::check_gpu(&made, 1.0);
    }
}

/// The combing and the lost detail are equally large here, but point to different sides. Rounding
/// must not decide which one counts.
#[test]
fn ties_go_to_the_combing() {
    let unit = |x: usize| (x + 1) as f32 * 0.73;
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 64, 13);
    let clip = painted(shape, move |at| {
        let units = match at.y {
            4 | 8 => 2.0,
            6 => 1.0,
            _ => 0.0,
        };
        (100.0 + units * unit(at.x)) / 255.0
    });
    let mut settings = VinverseSettings::default();
    settings.sharpness = 4.0;
    let made = clip.vinverse(&settings).expect("valid settings");
    revontulet_testkit::check_gpu(&made, 0.0001);
    let made = steps(&made, 0);
    for x in 0..64 {
        // Half a unit is left without the combing, which is as large, and of which a quarter is kept.
        // Taking the detail instead would give 3 eighths.
        let expected = 100.0 + unit(x) * 5.0 / 8.0;
        let found = made[6 * 64 + x];
        assert!(
            (found - expected).abs() < 0.001,
            "column {x}: {found}, not {expected}"
        );
    }
}

#[test]
fn even_out_fades_matches_the_original() {
    let white = [255.0; 3];
    let cases: [([f32; 3], FadeStrength, &[u8]); 3] = [
        (
            BLACK,
            FadeStrength::Average,
            include_bytes!("data/fade_average.f32"),
        ),
        (
            BLACK,
            FadeStrength::Nearer,
            include_bytes!("data/fade_match.f32"),
        ),
        (
            white,
            FadeStrength::Average,
            include_bytes!("data/fade_white.f32"),
        ),
    ];
    for (colour, strength, expected) in cases {
        let expected: Vec<f32> = numbers(expected)
            .iter()
            .map(|number| number * 255.0)
            .collect();
        let made = faded()
            .even_out_fades(colour, strength)
            .expect("a valid colour");
        let off = farthest(&steps(&made, 0), &expected, 0);
        assert!(off < 0.001, "{colour:?}, {strength:?}: {off}");
        revontulet_testkit::check_gpu(&made, 0.00001);
    }
}

/// With known numbers: the rows of each plane are 40 and 20 from the colour of the fade.
#[test]
fn each_plane_fades_to_its_own_colour() {
    let colour = [16.0, 128.0, 100.0];
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Yuv420, 34, 18);
    // 18 rows of brightness, but 9 of U and V, so there is one more upper row.
    let clip = painted(shape, move |at| {
        colour[at.plane] + if at.y % 2 == 0 { 40.0 } else { 20.0 }
    });
    for (strength, distance) in [(FadeStrength::Average, 30.0), (FadeStrength::Nearer, 20.0)] {
        let made = clip
            .clone()
            .even_out_fades(colour, strength)
            .expect("a valid colour");
        for (plane, colour) in colour.into_iter().enumerate() {
            let is_even = steps(&made, plane)
                .iter()
                .all(|&found| found == colour + distance);
            assert!(is_even, "{strength:?}, plane {plane}");
        }
        revontulet_testkit::check_gpu(&made, 0.0);
    }
}

/// The colour is a rounding step away from the samples here.
#[test]
fn a_field_that_reached_the_colour_is_not_lifted_off() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 16, 8);
    let dark = 33.0_f32 / 219.0;
    let clip = painted(
        shape,
        move |at| if at.y % 2 == 0 { dark } else { dark + 0.2 },
    );
    let made = clip.even_out_fades([33.0 * 255.0 / 219.0, 0.0, 0.0], FadeStrength::Average);
    let made = made.expect("a valid colour");
    revontulet_testkit::check_gpu(&made, 0.00001);
    let made = steps(&made, 0);
    for (row, expected) in [(0, dark), (1, dark + 0.1)] {
        let off = (made[row * 16] - expected * 255.0).abs();
        assert!(off < 0.001, "row {row}: {off}");
    }
}

#[test]
fn averages_are_not_rounded() {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 60, 8);
    let clip = painted(shape, |at| match (at.x % 5 < 2, at.y % 2 == 0) {
        (true, true) => 101.0,
        (true, false) => 61.0,
        (false, true) => 0.0,
        (false, false) => 1.0,
    });
    // On average the upper rows have 40.4 and the lower ones 25, so both should have 32.7.
    let expected = [101.0 * 32.7 / 40.4_f32, 61.0 * 32.7 / 25.0].map(f32::round);
    let made = clip.even_out_fades([0.0; 3], FadeStrength::Average);
    let made = steps(&made.expect("a valid colour"), 0);
    assert_eq!([made[0], made[60]], expected, "the bright samples");
}

/// A row that differs by the most that is possible.
#[test]
fn vinverse_does_not_limit_by_default() {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 16, 16);
    let clip = painted(shape, |at| if at.y % 2 == 0 { 0.0 } else { 255.0 });
    let made = clip
        .vinverse(&VinverseSettings::default())
        .expect("valid settings");
    // Both the blur and the second one give the middle here, so no detail comes back.
    let found = steps(&made, 0)[8 * 16];
    assert!((127.0..=128.0).contains(&found), "{found}");
}

#[test]
fn what_has_nothing_to_even_out_stays() {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 16, 8);
    let black_upper = painted(shape, |at| if at.y % 2 == 0 { 0.0 } else { 90.0 });
    let one_row = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 16, 1);
    for (clip, upper, lower) in [
        (black_upper, 0.0, 45.0),
        (painted(shape, |_| 0.0), 0.0, 0.0),
        (painted(one_row, |_| 60.0), 60.0, 60.0),
    ] {
        let made = clip.even_out_fades(BLACK, FadeStrength::Average);
        let made = made.expect("a valid colour");
        for (at, found) in steps(&made, 0).into_iter().enumerate() {
            let expected = if at / 16 % 2 == 0 { upper } else { lower };
            assert_eq!(found, expected, "sample {at}");
        }
        revontulet_testkit::check_gpu(&made, 0.0);
    }
}

#[test]
fn what_cannot_be_done_is_refused() {
    let clip = combed(SampleFormat::U8, PlaneLayout::Grey);
    for (name, change) in [
        (
            "sharpness",
            (|to| to.sharpness = 21.0) as fn(&mut VinverseSettings),
        ),
        ("kept_if_unlike", |to| to.kept_if_unlike = -0.1),
        ("most_change", |to| to.most_change = f32::NAN),
    ] {
        let mut settings = VinverseSettings::default();
        change(&mut settings);
        let error = clip.clone().vinverse(&settings).expect_err("out of range");
        assert!(error.to_string().contains(name), "{error}");
    }
    for wrong in [-1.0, 256.0, f32::NAN] {
        let made = clip
            .clone()
            .even_out_fades([0.0, wrong, 0.0], FadeStrength::Average);
        let error = made.expect_err("no such colour");
        assert!(error.to_string().contains("colour"), "{error}");
    }
    let woven = clip.set_field_order(FieldOrder::TopFirst);
    let made = woven
        .vinverse(&VinverseSettings::default())
        .expect("only the frames say so");
    let error = revontulet_testkit::render_frame(&made, 0).expect_err("two moments");
    assert!(error.to_string().contains("interlaced"), "{error}");
}

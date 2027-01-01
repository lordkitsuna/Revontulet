//! `contrasharpen` and `contrasharpen_dehaloed`, against vs-jetpack's results in `data`.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_filters::FiltersExt;
use revontulet_scripts::ScriptsExt;

const WIDTH: usize = 96;
const HEIGHT: usize = 64;

/// How far from an edge of the picture samples are compared: the originals mirror it there.
const MARGIN: usize = 6;

const ORIGINAL: &[u8] = include_bytes!("data/contra_src.u8");
const FILTERED: &[u8] = include_bytes!("data/contra_flt.u8");

/// The picture in all planes, in steps of 8-bit video times `scale`.
fn picture(data: &'static [u8], sample: SampleFormat, layout: PlaneLayout, scale: f32) -> Clip {
    let shape = FrameShape::new(sample, layout, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    revontulet_testkit::painted_clip(info, FrameProperties::default(), move |at| {
        f32::from(data[at.y * WIDTH + at.x]) * scale
    })
}

fn grey(data: &'static [u8]) -> Clip {
    picture(data, SampleFormat::U8, PlaneLayout::Grey, 1.0)
}

fn rows(clip: &Clip, plane: usize) -> Vec<Vec<u8>> {
    let frame = revontulet_testkit::render_frame(clip, 0).expect("it renders");
    let rows = frame.rows::<u8>(plane).expect("8 bits");
    rows.map(<[u8]>::to_vec).collect()
}

/// The samples in steps of 8-bit video.
fn steps(clip: &Clip) -> Vec<f32> {
    let frame = revontulet_testkit::render_frame(clip, 0).expect("it renders");
    let scaled = |scale: f32| move |sample: f32| sample * scale;
    match clip.info().sample {
        SampleFormat::F32 => {
            let rows = frame.rows::<f32>(0).expect("floats");
            rows.flatten().copied().map(scaled(255.0)).collect()
        }
        SampleFormat::U16 => {
            let rows = frame.rows::<u16>(0).expect("16 bits");
            rows.flatten()
                .map(|&sample| f32::from(sample))
                .map(scaled(1.0 / 256.0))
                .collect()
        }
        _ => rows(clip, 0).concat().into_iter().map(f32::from).collect(),
    }
}

/// How far samples away from the edges are from the original's, at most and on average.
fn differences(made: &Clip, expected: &[u8]) -> [f32; 2] {
    let (numbers, _) = expected.as_chunks::<4>();
    let mut all = Vec::new();
    for (n, (found, expected)) in steps(made).iter().zip(numbers).enumerate() {
        let (x, y) = (n % WIDTH, n / WIDTH);
        let is_inside = (MARGIN..WIDTH - MARGIN).contains(&x);
        if is_inside && (MARGIN..HEIGHT - MARGIN).contains(&y) {
            all.push((found - 255.0 * f32::from_le_bytes(*expected)).abs());
        }
    }
    let mean = all.iter().sum::<f32>() / all.len() as f32;
    [all.into_iter().fold(0.0, f32::max), mean]
}

/// Whole numbers round in each step. In 8 bits, the original is up to 5.6 steps from its own
/// result in floats, and 0.29 on average.
#[test]
fn it_matches_the_original() {
    let formats = [
        (SampleFormat::F32, 1.0 / 255.0, [0.001, 0.001], 0.0001),
        (SampleFormat::U16, 256.0, [0.03, 0.01], 1.0),
        (SampleFormat::U8, 1.0, [6.0, 0.3], 1.0),
    ];
    let results: [&[u8]; 3] = [
        include_bytes!("data/contra_1.f32"),
        include_bytes!("data/contra_2.f32"),
        include_bytes!("data/contra_3.f32"),
    ];
    for (sample, scale, most, on_gpu) in formats {
        let of = |data| picture(data, sample, PlaneLayout::Grey, scale);
        for (radius, expected) in (1..).zip(results) {
            let made = of(FILTERED)
                .contrasharpen(of(ORIGINAL), radius)
                .expect("valid");
            let off = differences(&made, expected);
            let is_close = off[0] < most[0] && off[1] < most[1];
            assert!(is_close, "{sample:?}, radius {radius}: {off:?} steps");
            revontulet_testkit::check_gpu(&made, on_gpu);
        }
        let made = of(FILTERED).contrasharpen_dehaloed(of(ORIGINAL), 1.4);
        let made = made.expect("valid");
        let off = differences(&made, include_bytes!("data/contra_dehalo.f32"));
        let is_close = off[0] < most[0] && off[1] < most[1];
        assert!(is_close, "{sample:?}, dehaloed: {off:?} steps");
        revontulet_testkit::check_gpu(&made, on_gpu);
    }
}

type Sharpen = fn(Clip, Clip) -> Result<Clip>;

const BOTH: [Sharpen; 2] = [
    |clip, original| clip.contrasharpen(original, 1),
    |clip, original| clip.contrasharpen_dehaloed(original, 1.4),
];

#[test]
fn nothing_changes_where_the_filter_did_nothing() {
    for sharpen in BOTH {
        let made = sharpen(grey(FILTERED), grey(FILTERED)).expect("valid");
        assert!(rows(&made, 0) == rows(&grey(FILTERED), 0), "it changed");
    }
}

/// Both the limit and the sharpening reach the outermost samples. There the original differs a
/// little, but sharpens about as much.
#[test]
fn the_edges_are_sharpened_and_limited_too() {
    let float = |data| picture(data, SampleFormat::F32, PlaneLayout::Grey, 1.0 / 255.0);
    let results: [&[u8]; 2] = [
        include_bytes!("data/contra_1.f32"),
        include_bytes!("data/contra_dehalo.f32"),
    ];
    for (n, (sharpen, expected)) in BOTH.into_iter().zip(results).enumerate() {
        let made = steps(&sharpen(float(FILTERED), float(ORIGINAL)).expect("valid"));
        let (numbers, _) = expected.as_chunks::<4>();
        let [mut found, mut wanted] = [0.0_f32; 2];
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let at = y * WIDTH + x;
                let filtered = f32::from(FILTERED[at]);
                let change = (made[at] - filtered).abs();
                let rows = y.saturating_sub(1)..=(y + 1).min(HEIGHT - 1);
                let columns = x.saturating_sub(1)..=(x + 1).min(WIDTH - 1);
                let around = rows.flat_map(|y| columns.clone().map(move |x| y * WIDTH + x));
                let removed = around.map(|at| ORIGINAL[at].abs_diff(FILTERED[at])).max();
                let removed = f32::from(removed.expect("some samples"));
                assert!(
                    change < removed + 0.01,
                    "{n}, {x}, {y}: {change} of {removed}"
                );
                if x == 0 || y == 0 || x == WIDTH - 1 || y == HEIGHT - 1 {
                    found += change;
                    let expected = 255.0 * f32::from_le_bytes(numbers[at]);
                    wanted += (expected - filtered).abs();
                }
            }
        }
        assert!(
            (0.5 * wanted..2.0 * wanted).contains(&found),
            "{n}: {found}, {wanted}"
        );
    }
}

#[test]
fn colours_stay_except_in_rgb() {
    let layouts = [
        (PlaneLayout::Yuv420, false),
        (PlaneLayout::Yuv444, false),
        (PlaneLayout::Rgb, true),
    ];
    for sharpen in BOTH {
        for (layout, changes) in layouts {
            let of = |data| picture(data, SampleFormat::U8, layout, 1.0);
            let made = sharpen(of(FILTERED), of(ORIGINAL)).expect("valid");
            let differs = |plane| rows(&made, plane) != rows(&of(FILTERED), plane);
            assert_eq!(
                [0, 1, 2].map(differs),
                [true, changes, changes],
                "{layout:?}"
            );
        }
    }
}

#[test]
fn what_cannot_be_done_is_refused() {
    let refused = |made: Result<Clip>, part: &str| {
        let error = made.expect_err("it cannot be done").to_string();
        assert!(error.contains(part), "{error}");
    };
    for radius in [0, 4] {
        let made = grey(FILTERED).contrasharpen(grey(ORIGINAL), radius);
        refused(made, "contrasharpen: invalid radius");
    }
    for sharpness in [-0.1, 10.1, f32::NAN] {
        let made = grey(FILTERED).contrasharpen_dehaloed(grey(ORIGINAL), sharpness);
        refused(made, "contrasharpen_dehaloed: invalid sharpness");
    }
    let deep = || picture(ORIGINAL, SampleFormat::U16, PlaneLayout::Grey, 256.0);
    let woven = |data| grey(data).set_field_order(FieldOrder::TopFirst);
    for sharpen in BOTH {
        let made = sharpen(woven(FILTERED), woven(ORIGINAL)).expect("valid");
        let error = revontulet_testkit::render_frame(&made, 0).expect_err("two moments");
        assert!(error.to_string().contains("interlaced"), "{error}");
        refused(sharpen(grey(FILTERED), deep()), "invalid original");
    }
}

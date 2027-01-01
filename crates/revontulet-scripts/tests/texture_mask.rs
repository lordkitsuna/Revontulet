//! `texture_mask` against results of vs-jetpack in 16 bits and limited range, which are in `data`
//! in steps of 8-bit video.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_filters::Blur;
use revontulet_scripts::ScriptsExt;
use revontulet_scripts::TextureMaskSettings;

type Change = fn(&mut TextureMaskSettings);

const WIDTH: usize = 160;
const HEIGHT: usize = 112;

/// How far from an edge of the picture samples are compared: the original mirrors it there.
const MARGIN: usize = 16;

/// Texture of different strengths, a line and a disc, in 8 bits.
const SOURCE: &[u8] = include_bytes!("data/texture_src.u8");

fn clip(sample: SampleFormat, layout: PlaneLayout, field_order: FieldOrder) -> Clip {
    let info = ClipInfo::try_new(FrameShape::new(sample, layout, WIDTH, HEIGHT), 1);
    let mut properties = FrameProperties::default();
    properties.field_order = field_order;
    let step = sample
        .max_value()
        .map_or(1.0 / 255.0, |most| (f32::from(most) + 1.0) / 256.0);
    revontulet_testkit::painted_clip(info.expect("a valid clip"), properties, move |at| {
        f32::from(SOURCE[at.y * WIDTH + at.x]) * step
    })
}

fn grey(sample: SampleFormat) -> Clip {
    clip(sample, PlaneLayout::Grey, FieldOrder::Progressive)
}

/// The only plane of a mask, from 0 to 255.
fn samples(mask: &Clip) -> Vec<f32> {
    assert_eq!(mask.info().layout, PlaneLayout::Grey, "masks are grey");
    let frame = revontulet_testkit::render_frame(mask, 0).expect("it renders");
    let numbers: Vec<f32> = match mask.info().sample {
        SampleFormat::U8 => {
            let rows = frame.rows::<u8>(0).expect("8 bits");
            rows.flatten().map(|at| f32::from(*at)).collect()
        }
        SampleFormat::F32 => {
            let rows = frame.rows::<f32>(0).expect("floats");
            rows.flatten().copied().collect()
        }
        _ => {
            let rows = frame.rows::<u16>(0).expect("16 bits");
            rows.flatten().map(|at| f32::from(*at)).collect()
        }
    };
    let white = mask.info().sample.max_value().map_or(1.0, f32::from);
    numbers.into_iter().map(|at| at / white * 255.0).collect()
}

fn settings(radius: usize, range: [f32; 4], blur: usize) -> TextureMaskSettings {
    let mut settings = TextureMaskSettings::default();
    settings.radius = radius;
    let [begins, full, fades, ends] = range;
    (settings.faintest, settings.strongest) = (begins..full, fades..ends);
    settings.blur = Blur::Mean(blur);
    // The original takes its limits for full range, which is so much more in 16 bits.
    settings.far_edge_strength *= 257.0 / 256.0;
    settings.near_edge_strength *= 257.0 / 256.0;
    settings
}

#[test]
fn it_equals_the_original() {
    let usual = [1.75, 2.5, 5.0, 10.0];
    let results: [(_, &[u8]); 3] = [
        (
            settings(2, usual, 8),
            include_bytes!("data/texture_default.f32"),
        ),
        (
            settings(1, usual, 2),
            include_bytes!("data/texture_small.f32"),
        ),
        (
            settings(4, [1.0, 4.0, 6.0, 12.0], 3),
            include_bytes!("data/texture_points.f32"),
        ),
    ];
    for (settings, expected) in results {
        // 8 bits are rounded once.
        for (sample, tolerance) in [
            (SampleFormat::F32, 0.25),
            (SampleFormat::U16, 0.25),
            (SampleFormat::U10, 0.4),
            (SampleFormat::U8, 0.75),
        ] {
            let mask = grey(sample).texture_mask(&settings).expect("valid");
            let (numbers, _) = expected.as_chunks::<4>();
            for (n, (found, expected)) in samples(&mask).iter().zip(numbers).enumerate() {
                let (x, y) = (n % WIDTH, n / WIDTH);
                let is_inside = (MARGIN..WIDTH - MARGIN).contains(&x);
                if is_inside && (MARGIN..HEIGHT - MARGIN).contains(&y) {
                    let expected = f32::from_le_bytes(*expected).min(255.0);
                    let is_close = (found - expected).abs() < tolerance;
                    assert!(is_close, "{sample:?}, {x}, {y}: {found}, {expected}");
                }
            }
            let is_float = sample == SampleFormat::F32;
            revontulet_testkit::check_gpu(&mask, if is_float { 0.0001 } else { 1.0 });
        }
    }
}

/// Texture that spans 14 steps is too strong by default.
#[test]
fn strong_texture_can_be_found() {
    let mean = |settings: &TextureMaskSettings| {
        let mask = grey(SampleFormat::F32).texture_mask(settings);
        let mask = samples(&mask.expect("valid"));
        let rows = (20..44).map(|y| &mask[y * WIDTH + 138..][..10]);
        rows.flatten().sum::<f32>() / 240.0
    };
    let usual = TextureMaskSettings::default();
    assert_eq!((usual.radius, usual.blur), (2, Blur::Mean(8)));
    assert_eq!(
        (&usual.faintest, &usual.strongest),
        (&(1.75..2.5), &(5.0..10.0))
    );
    let edges = [usual.far_edge_strength, usual.near_edge_strength];
    assert_eq!(edges, [40.0, 20.0]);
    assert!(mean(&usual) < 10.0, "{}", mean(&usual));
    let mut strong = usual;
    (strong.faintest, strong.strongest) = (5.0..8.0, 20.0..40.0);
    assert!(mean(&strong) < 60.0, "{}", mean(&strong));
    (strong.far_edge_strength, strong.near_edge_strength) = (160.0, 80.0);
    assert!(mean(&strong) > 240.0, "{}", mean(&strong));
}

#[test]
fn only_the_brightness_counts() {
    let settings = TextureMaskSettings::default();
    let [grey, colour] = [PlaneLayout::Grey, PlaneLayout::Yuv420].map(|layout| {
        let clip = clip(SampleFormat::U8, layout, FieldOrder::Progressive);
        samples(&clip.texture_mask(&settings).expect("valid"))
    });
    assert_eq!(grey, colour, "the same mask");
}

#[test]
fn what_cannot_be_done_is_refused() {
    let changes: [(Change, &str); 10] = [
        (|settings| settings.radius = 0, "invalid radius"),
        (|settings| settings.radius = 17, "invalid radius"),
        (
            |settings| settings.faintest.start = -1.0,
            "invalid faintest",
        ),
        (|settings| settings.faintest.end = 1.75, "invalid faintest"),
        (
            |settings| settings.strongest.start = f32::NAN,
            "invalid strongest",
        ),
        (
            |settings| settings.strongest.start = 2.5,
            "invalid strongest",
        ),
        (
            |settings| settings.strongest.end = 256.0,
            "invalid strongest",
        ),
        (
            |settings| settings.far_edge_strength = -1.0,
            "invalid far_edge_strength",
        ),
        (
            |settings| settings.near_edge_strength = 1531.0,
            "invalid near_edge_strength",
        ),
        (|settings| settings.blur = Blur::Gaussian(-1.0), "invalid"),
    ];
    let sample = SampleFormat::U8;
    for (change, part) in changes {
        let mut settings = TextureMaskSettings::default();
        change(&mut settings);
        let error = grey(sample).texture_mask(&settings);
        let error = error.expect_err("out of range").to_string();
        assert!(error.contains(part), "{error}");
    }
    let settings = TextureMaskSettings::default();
    let rgb = clip(sample, PlaneLayout::Rgb, FieldOrder::Progressive);
    let error = rgb.texture_mask(&settings).expect_err("no brightness");
    assert!(error.to_string().contains("texture_mask"), "{error}");
    let interlaced = clip(sample, PlaneLayout::Grey, FieldOrder::TopFirst);
    let made = interlaced.texture_mask(&settings).expect("valid settings");
    let error = revontulet_testkit::render_frame(&made, 0).expect_err("two moments");
    assert!(error.to_string().contains("interlaced"), "{error}");
}

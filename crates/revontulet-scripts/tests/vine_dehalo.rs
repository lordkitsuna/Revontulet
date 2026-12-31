//! `vine_dehalo` against that of vs-jetpack, whose results are in `data`, in steps of 8-bit video.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourRange;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_scripts::ScriptsExt;
use revontulet_scripts::VineDehaloSettings;

type Change = fn(&mut VineDehaloSettings);

const WIDTH: usize = 56;
const HEIGHT: usize = 48;

/// How far from an edge of the picture samples are compared: the original has other ones beyond it.
const MARGIN: usize = 14;

/// Slanted dark lines with bright halos and noise.
const SOURCE: &[u8] = include_bytes!("data/vine_src.u8");

fn clip(sample: SampleFormat, layout: PlaneLayout, scale: f32, field_order: FieldOrder) -> Clip {
    let shape = FrameShape::new(sample, layout, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 2).expect("a valid clip");
    let mut properties = FrameProperties::default();
    properties.colour.range = ColourRange::Full;
    properties.field_order = field_order;
    revontulet_testkit::painted_clip(info, properties, move |at| {
        // The second frame is darker, and must not show in the first.
        (f32::from(SOURCE[at.y * WIDTH + at.x]) - 5.0 * at.frame as f32) * scale
    })
}

fn grey() -> Clip {
    let order = FieldOrder::Progressive;
    clip(SampleFormat::F32, PlaneLayout::Grey, 1.0 / 255.0, order)
}

fn changed() -> VineDehaloSettings {
    let mut settings = VineDehaloSettings::default();
    // The original's `sharp` of 0.9 gives this part.
    (settings.strength, settings.enlarged_part, settings.blur) = (9.0, 0.525_48, 1.7);
    settings
}

#[test]
fn it_matches_the_original() {
    let results: [(_, &[u8]); 2] = [
        (
            VineDehaloSettings::default(),
            include_bytes!("data/vine_default.f32"),
        ),
        (changed(), include_bytes!("data/vine_changed.f32")),
    ];
    for (settings, expected) in results {
        let made = grey().vine_dehalo(&settings).expect("valid");
        let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
        let found = frame.rows::<f32>(0).expect("floats").flatten();
        let (numbers, _) = expected.as_chunks::<4>();
        let mut worst = 0.0_f32;
        for (n, (found, expected)) in found.zip(numbers).enumerate() {
            let (x, y) = (n % WIDTH, n / WIDTH);
            let is_inside = (MARGIN..WIDTH - MARGIN).contains(&x);
            if is_inside && (MARGIN..HEIGHT - MARGIN).contains(&y) {
                let difference = 255.0 * found - f32::from_le_bytes(*expected);
                worst = worst.max(difference.abs());
            }
        }
        assert!(worst < 0.05, "{settings:?}: {worst}");
        revontulet_testkit::check_gpu(&made, 0.0002);
    }
}

/// Whole numbers are rounded once, at the end.
#[test]
fn whole_numbers_match_floats() {
    let expected = grey().vine_dehalo(&changed()).expect("valid");
    let expected = revontulet_testkit::render_frame(&expected, 0).expect("it renders");
    let source = clip(
        SampleFormat::U8,
        PlaneLayout::Grey,
        1.0,
        FieldOrder::Progressive,
    );
    let made = source.vine_dehalo(&changed()).expect("valid");
    let made = revontulet_testkit::render_frame(&made, 0).expect("it renders");
    let made = made.rows::<u8>(0).expect("8 bits").flatten();
    let expected = expected.rows::<f32>(0).expect("floats").flatten();
    for (n, (made, expected)) in made.zip(expected).enumerate() {
        let (made, expected) = (f32::from(*made), 255.0 * expected);
        assert!((made - expected).abs() < 0.51, "{n}: {made}, {expected}");
    }
}

#[test]
fn only_the_brightness_changes() {
    for layout in [PlaneLayout::Yuv420, PlaneLayout::Yuv444] {
        let source = clip(SampleFormat::U8, layout, 1.0, FieldOrder::Progressive);
        let made = source.clone().vine_dehalo(&changed()).expect("valid");
        assert_eq!(made.info(), source.info(), "{layout:?}");
        let [made_frame, source] = [&made, &source]
            .map(|clip| revontulet_testkit::render_frame(clip, 0).expect("it renders"));
        assert_eq!(made_frame.properties(), source.properties(), "{layout:?}");
        for plane in 0..3 {
            let rows = made_frame.rows::<u8>(plane).expect("8 bits");
            let is_same = rows.eq(source.rows::<u8>(plane).expect("8 bits"));
            assert_eq!(is_same, plane > 0, "{layout:?}, {plane}");
        }
        revontulet_testkit::check_gpu(&made, 2.0);
    }
}

#[test]
fn what_cannot_be_done_is_refused() {
    let changes: [(Change, &str); 6] = [
        (|settings| settings.strength = 0.0, "invalid strength"),
        (|settings| settings.strength = 129.0, "invalid strength"),
        (
            |settings| settings.enlarged_part = -0.1,
            "invalid enlarged_part",
        ),
        (
            |settings| settings.enlarged_part = 1.1,
            "invalid enlarged_part",
        ),
        (|settings| settings.blur = f32::NAN, "invalid blur"),
        (|settings| settings.blur = 17.0, "invalid blur"),
    ];
    for (change, part) in changes {
        let mut settings = VineDehaloSettings::default();
        change(&mut settings);
        let error = grey().vine_dehalo(&settings).expect_err("out of range");
        assert!(error.to_string().contains(part), "{error}");
    }
    let order = FieldOrder::TopFirst;
    let rgb = clip(SampleFormat::U8, PlaneLayout::Rgb, 1.0, order);
    let error = rgb.vine_dehalo(&changed()).expect_err("no brightness");
    assert!(error.to_string().contains("vine_dehalo"), "{error}");
    let interlaced = clip(SampleFormat::U8, PlaneLayout::Grey, 1.0, order);
    let made = interlaced.vine_dehalo(&changed()).expect("valid settings");
    let error = revontulet_testkit::render_frame(&made, 0).expect_err("two moments");
    assert!(error.to_string().contains("interlaced"), "{error}");
}

//! `limit_change` against results of vszip, which are in `data`, and on the GPU.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourRange;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_smooth::LimitChangeSettings;
use revontulet_smooth::SmoothExt;
use revontulet_testkit::Position;

const WIDTH: usize = 256;
const HEIGHT: usize = 64;

/// Differs by -31 to 32 steps from [`near`].
fn filtered(at: Position) -> f32 {
    at.x as f32
}

fn original(at: Position) -> f32 {
    ((at.x * 7 + at.y * 31) % 256) as f32
}

fn near(at: Position) -> f32 {
    (at.x + at.y).saturating_sub(32).min(255) as f32
}

fn clip(sample: SampleFormat, paint: fn(Position) -> f32) -> Clip {
    stating(sample, PlaneLayout::Grey, FrameProperties::default(), paint)
}

fn stating(
    sample: SampleFormat,
    layout: PlaneLayout,
    properties: FrameProperties,
    paint: fn(Position) -> f32,
) -> Clip {
    let shape = FrameShape::new(sample, layout, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let step = sample
        .max_value()
        .map_or(1.0 / 255.0, |most| (f32::from(most) + 1.0) / 256.0);
    revontulet_testkit::painted_clip(info, properties, move |at| paint(at) * step)
}

fn changed(sample: SampleFormat) -> Clip {
    let mut settings = LimitChangeSettings::default();
    settings.darker = 5.0;
    settings.brighter = 12.5;
    settings.softness = 2.5;
    settings.measured_against = Some(clip(sample, near));
    let made = clip(sample, filtered).limit_change(clip(sample, original), &settings);
    made.expect("valid settings")
}

fn bytes(clip: &Clip) -> Vec<u8> {
    let frame = revontulet_testkit::render_frame(clip, 0).expect("it renders");
    let rows = frame.rows::<u8>(0).expect("8 bits");
    rows.flatten().copied().collect()
}

#[test]
fn it_equals_the_original_in_8_bits() {
    let expected = include_bytes!("data/limit.u8");
    assert_eq!(bytes(&changed(SampleFormat::U8)), expected);
    let source = clip(SampleFormat::U8, filtered);
    let made = source.limit_change(
        clip(SampleFormat::U8, near),
        &LimitChangeSettings::default(),
    );
    let expected = include_bytes!("data/limit_default.u8");
    assert_eq!(bytes(&made.expect("valid settings")), expected);
}

#[test]
fn it_equals_the_original_in_10_bits_and_floats() {
    let made = changed(SampleFormat::U10);
    let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
    let found = frame.rows::<u16>(0).expect("10 bits").flatten().copied();
    let (expected, _) = include_bytes!("data/limit.u10").as_chunks::<2>();
    assert_eq!(expected.len(), WIDTH * HEIGHT);
    for (place, (found, expected)) in found.zip(expected).enumerate() {
        assert_eq!(found, u16::from_le_bytes(*expected), "sample {place}");
    }
    let made = changed(SampleFormat::F32);
    let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
    let found = frame.rows::<f32>(0).expect("floats").flatten();
    for (place, (found, &expected)) in found.zip(include_bytes!("data/limit.u8")).enumerate() {
        // That is rounded.
        let difference = (found * 255.0 - f32::from(expected)).abs();
        assert!(difference <= 0.501, "sample {place}: {difference}");
    }
}

#[test]
fn thresholds_mean_the_same_in_16_bits() {
    let made = changed(SampleFormat::U16);
    let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
    let found = frame.rows::<u16>(0).expect("16 bits").flatten();
    for (place, (&found, &expected)) in found.zip(include_bytes!("data/limit.u8")).enumerate() {
        let difference = (f32::from(found) / 256.0 - f32::from(expected)).abs();
        assert!(difference <= 0.503, "sample {place}: {difference}");
    }
}

/// Each sample is made from those in its own place, so rows of two moments stay apart.
#[test]
fn all_planes_of_interlaced_frames_change() {
    let mut properties = FrameProperties::default();
    properties.field_order = FieldOrder::TopFirst;
    let make = |paint| {
        let layout = PlaneLayout::Yuv444;
        stating(SampleFormat::U8, layout, properties.clone(), paint)
    };
    let mut settings = LimitChangeSettings::default();
    settings.measured_against = Some(make(near));
    let made = make(filtered).limit_change(make(original), &settings);
    let made = made.expect("valid settings");
    let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
    let rows = |plane| {
        let rows = frame.rows::<u8>(plane).expect("8 bits");
        rows.map(<[u8]>::to_vec).collect::<Vec<_>>()
    };
    // The change is 32 - y, but for the dark end, and up to 2 is not taken back fully.
    assert_eq!(rows(0)[32][100], 100, "it stays");
    assert_eq!(rows(0)[0][100], (100 * 7 % 256) as u8, "it is taken back");
    assert_eq!([rows(1), rows(2)], [rows(0), rows(0)], "the planes differ");
    revontulet_testkit::check_gpu(&made, 0.0);
}

/// Without room for any change, and without anything between.
#[test]
fn the_ends_of_the_ranges_work() {
    let sample = SampleFormat::U8;
    let make = |darker, brighter, softness| {
        let mut settings = LimitChangeSettings::default();
        (settings.darker, settings.brighter, settings.softness) = (darker, brighter, softness);
        let made = clip(sample, filtered).limit_change(clip(sample, original), &settings);
        let made = made.expect("valid settings");
        revontulet_testkit::check_gpu(&made, 0.0);
        bytes(&made)
    };
    assert_eq!(make(0.0, 0.0, 1.0), bytes(&clip(sample, original)));
    assert_eq!(make(0.0, 0.0, 65_535.0), bytes(&clip(sample, original)));
    assert_eq!(make(255.0, 255.0, 1.0), bytes(&clip(sample, filtered)));
    // A change of exactly the threshold stays.
    let sources = bytes(&clip(sample, filtered)).into_iter();
    let sources = sources.zip(bytes(&clip(sample, original)));
    for (found, (filtered, original)) in make(5.0, 5.0, 1.0).into_iter().zip(sources) {
        let stays = filtered.abs_diff(original) <= 5;
        let expected = if stays { filtered } else { original };
        assert_eq!(found, expected, "{filtered}, {original}");
    }
}

#[test]
fn errors_name_the_clip_that_does_not_fit() {
    let make = |paint| clip(SampleFormat::U8, paint);
    let error = |original: Clip, settings: &LimitChangeSettings| {
        let made = make(filtered).limit_change(original, settings);
        let rendered = made.and_then(|made| revontulet_testkit::render_frame(&made, 0));
        rendered.expect_err("a clip does not fit").to_string()
    };
    let settings = LimitChangeSettings::default();
    let text = error(clip(SampleFormat::U10, original), &settings);
    assert!(text.contains("original"), "{text}");
    let mut properties = FrameProperties::default();
    properties.colour.range = ColourRange::Full;
    let coloured = stating(SampleFormat::U8, PlaneLayout::Grey, properties, near);
    let text = error(coloured.clone(), &settings);
    assert!(
        text.contains("original") && text.contains("colours"),
        "{text}"
    );
    for wrong in [clip(SampleFormat::U10, near), coloured] {
        let mut settings = settings.clone();
        settings.measured_against = Some(wrong);
        let text = error(make(original), &settings);
        assert!(text.contains("measured_against"), "{text}");
    }
}

#[test]
fn it_is_the_same_on_the_gpu() {
    for sample in [SampleFormat::U8, SampleFormat::U10, SampleFormat::U16] {
        revontulet_testkit::check_gpu(&changed(sample), 1.0);
    }
    revontulet_testkit::check_gpu(&changed(SampleFormat::F32), 1e-4);
}

#[test]
fn wrong_settings_and_clips_are_refused() {
    let changes: [fn(&mut LimitChangeSettings); 4] = [
        |settings| settings.darker = -1.0,
        |settings| settings.brighter = 256.0,
        |settings| settings.softness = 0.9,
        |settings| settings.softness = f32::NAN,
    ];
    let source = || clip(SampleFormat::U8, filtered);
    for (number, change) in changes.into_iter().enumerate() {
        let mut settings = LimitChangeSettings::default();
        change(&mut settings);
        assert!(
            source().limit_change(source(), &settings).is_err(),
            "number {number}"
        );
    }
}

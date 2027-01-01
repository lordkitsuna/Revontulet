//! `guided_filter` against results of vs-jetpack, which are in `data`, and on the GPU.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourRange;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_scripts::GuidedEdges;
use revontulet_scripts::GuidedFilterSettings;
use revontulet_scripts::ScriptsExt;
use revontulet_testkit::Position;

const WIDTH: usize = 120;
const HEIGHT: usize = 88;

/// Two slopes and a disc, all with noise. They are elsewhere in other planes.
fn picture(at: Position) -> f32 {
    let [x, y] = [at.x + at.plane * 9, at.y];
    if x.abs_diff(80).pow(2) + y.abs_diff(40).pow(2) < 200 {
        return (40 + (x * 31 + y * 17) % 9) as f32;
    }
    let slope = if x < 60 { 60 + x / 2 } else { 150 + y / 2 };
    (slope + (x * 7919 + y * 104_729 + x * y * 13) % 11) as f32
}

fn guide(at: Position) -> f32 {
    ((if at.y < 44 { 90 } else { 170 }) + (at.x * 5 + at.y * 3) % 17) as f32
}

fn clip(
    sample: SampleFormat,
    layout: PlaneLayout,
    paint: impl Fn(Position) -> f32 + Send + Sync + 'static,
) -> Clip {
    let info = ClipInfo::try_new(FrameShape::new(sample, layout, WIDTH, HEIGHT), 1);
    let info = info.expect("a valid clip");
    let step = sample
        .max_value()
        .map_or(1.0 / 255.0, |most| (f32::from(most) + 1.0) / 256.0);
    let mut properties = FrameProperties::default();
    properties.colour.range = if sample == SampleFormat::U16 {
        ColourRange::Limited
    } else {
        // Most clips here do not state it, as it makes no difference.
        ColourRange::Unspecified
    };
    revontulet_testkit::painted_clip(info, properties, move |at| paint(at) * step)
}

fn grey(paint: impl Fn(Position) -> f32 + Send + Sync + 'static) -> Clip {
    clip(SampleFormat::F32, PlaneLayout::Grey, paint)
}

fn settings(edges: GuidedEdges, radius: Option<usize>, strength: f32) -> GuidedFilterSettings {
    let mut settings = GuidedFilterSettings::default();
    settings.edge_method = edges;
    settings.radius = radius;
    settings.strength = strength;
    settings
}

fn guided(mut settings: GuidedFilterSettings) -> GuidedFilterSettings {
    settings.guide = Some(grey(guide));
    settings
}

/// The samples of a plane, in steps of 8-bit video.
fn samples(clip: &Clip, plane: usize) -> Vec<f32> {
    let frame = revontulet_testkit::render_frame(clip, 0).expect("it renders");
    match clip.info().sample {
        SampleFormat::F32 => {
            let rows = frame.rows::<f32>(plane).expect("floats");
            rows.flatten().map(|sample| sample * 255.0).collect()
        }
        SampleFormat::U8 => {
            let rows = frame.rows::<u8>(plane).expect("8 bits");
            rows.flatten().map(|&sample| f32::from(sample)).collect()
        }
        _ => {
            let rows = frame.rows::<u16>(plane).expect("16 bits");
            let samples = rows.flatten().map(|&sample| f32::from(sample) / 256.0);
            samples.collect()
        }
    }
}

fn check(settings: &GuidedFilterSettings, expected: &[u8]) {
    let made = grey(picture)
        .guided_filter(settings)
        .expect("valid settings");
    let (expected, _) = expected.as_chunks::<4>();
    assert_eq!(expected.len(), WIDTH * HEIGHT, "the file is whole");
    for (place, (found, expected)) in samples(&made, 0).iter().zip(expected).enumerate() {
        let expected = f32::from_le_bytes(*expected) * 255.0;
        let [x, y] = [place % WIDTH, place / WIDTH];
        assert!(
            (found - expected).abs() <= 0.02,
            "{x}, {y}: {found}, {expected}"
        );
    }
    revontulet_testkit::check_gpu(&made, 1e-3);
}

/// The original blurred with `std.BoxBlur`, which repeats samples beyond the edges as here.
#[test]
fn it_equals_the_original() {
    check(
        &settings(GuidedEdges::Gradient, None, 30.0),
        include_bytes!("data/guided_gradient.f32"),
    );
    check(
        &settings(GuidedEdges::Weighted, Some(4), 30.0),
        include_bytes!("data/guided_weighted.f32"),
    );
    check(
        &settings(GuidedEdges::Contrast, Some(4), 2.0),
        include_bytes!("data/guided_same.f32"),
    );
}

#[test]
fn it_equals_the_original_with_a_guide() {
    check(
        &guided(settings(GuidedEdges::Gradient, Some(6), 5.0)),
        include_bytes!("data/guided_guided.f32"),
    );
    check(
        &guided(settings(GuidedEdges::Weighted, Some(3), 1.0)),
        include_bytes!("data/guided_guided_weighted.f32"),
    );
}

#[test]
fn every_format_gives_the_same_picture() {
    let settings = settings(GuidedEdges::Gradient, Some(5), 1.0);
    let expected = [0, 1, 2].map(|plane| {
        let alone = grey(move |at| picture(Position { plane, ..at }));
        let made = alone.guided_filter(&settings).expect("valid settings");
        samples(&made, 0)
    });
    for (sample, layout) in [
        (SampleFormat::U8, PlaneLayout::Grey),
        (SampleFormat::U16, PlaneLayout::Yuv444),
        (SampleFormat::U8, PlaneLayout::Rgb),
        (SampleFormat::F32, PlaneLayout::Yuv444),
    ] {
        let made = clip(sample, layout, picture).guided_filter(&settings);
        let made = made.expect("valid settings");
        for (plane, expected) in expected.iter().enumerate().take(layout.plane_count()) {
            for (place, (found, expected)) in samples(&made, plane).iter().zip(expected).enumerate()
            {
                let error = (found - expected).abs();
                assert!(error <= 0.55, "{sample:?}, plane {plane}, {place}: {error}");
            }
        }
        revontulet_testkit::check_gpu(&made, 1.0);
    }
}

/// Colours of the clip and the guide are of half the size, and the guide has another format.
#[test]
fn every_plane_has_its_own_guide() {
    let settings = settings(GuidedEdges::Gradient, Some(5), 1.0);
    let other = |at: Position| guide(at) + (at.plane * 20) as f32;
    let mut with_guide = settings.clone();
    with_guide.guide = Some(clip(SampleFormat::U10, PlaneLayout::Yuv420, other));
    let made = clip(SampleFormat::U8, PlaneLayout::Yuv420, picture).guided_filter(&with_guide);
    let made = made.expect("valid settings");
    revontulet_testkit::check_gpu(&made, 1.0);
    for plane in 0..3 {
        let size = made.info().plane_size(plane).expect("it has three planes");
        let alone = |paint: fn(Position) -> f32, shift: f32| {
            let shape = FrameShape::new(
                SampleFormat::F32,
                PlaneLayout::Grey,
                size.width,
                size.height,
            );
            let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
            let paint = move |at| (paint(Position { plane, ..at }) + shift) / 255.0;
            revontulet_testkit::painted_clip(info, FrameProperties::default(), paint)
        };
        let mut own = settings.clone();
        own.guide = Some(alone(guide, (plane * 20) as f32));
        let expected = alone(picture, 0.0).guided_filter(&own);
        let expected = samples(&expected.expect("valid settings"), 0);
        for (place, (found, expected)) in samples(&made, plane).iter().zip(&expected).enumerate() {
            let error = (found - expected.clamp(0.0, 255.0)).abs();
            assert!(error <= 0.55, "plane {plane}, {place}: {error}");
        }
    }
}

/// Where a picture is flat, only rounding varies, and that differs with the brightness. It must
/// not decide how much is smoothed next to edges, or fades flicker.
#[test]
fn brightness_does_not_change_what_is_smoothed() {
    for (edges, strength) in [
        (GuidedEdges::Gradient, 1.0 / 3.0),
        (GuidedEdges::Gradient, 30.0),
        (GuidedEdges::Weighted, 30.0),
    ] {
        let settings = settings(edges, Some(8), strength);
        let made = |level: usize| {
            let source = grey(move |at| {
                let texture = 20 + (at.x * 7919 + at.y * 104_729 + at.x * at.y * 13) % 50;
                (level + if at.x < 70 { 0 } else { texture }) as f32
            });
            source.guided_filter(&settings).expect("valid settings")
        };
        // A level that rounds badly.
        revontulet_testkit::check_gpu(&made(56), 1e-3);
        let expected = samples(&made(0), 0);
        for level in 1..60 {
            for (place, (found, expected)) in
                samples(&made(level), 0).iter().zip(&expected).enumerate()
            {
                let error = (found - level as f32 - expected).abs();
                assert!(
                    error < 0.2,
                    "{edges:?}, {strength}, level {level}, {place}: {error}"
                );
            }
        }
    }
}

/// Nothing varies, so there is nothing to divide by.
#[test]
fn a_flat_picture_stays() {
    for edges in [
        GuidedEdges::Contrast,
        GuidedEdges::Weighted,
        GuidedEdges::Gradient,
    ] {
        for strength in [0.0, 1.0, 255.0] {
            let made = grey(|_| 77.0).guided_filter(&settings(edges, None, strength));
            let made = samples(&made.expect("valid settings"), 0);
            let stays = made.iter().all(|sample| (sample - 77.0).abs() < 0.01);
            assert!(stays, "{edges:?}, {strength}: {}", made[0]);
        }
    }
}

#[test]
fn what_does_not_fit_is_refused() {
    let error = |settings: &GuidedFilterSettings| {
        let made = grey(picture).guided_filter(settings);
        made.expect_err("not possible").to_string()
    };
    let edges = GuidedEdges::Gradient;
    for radius in [0, 256] {
        assert!(
            error(&settings(edges, Some(radius), 1.0)).contains("radius"),
            "{radius}"
        );
    }
    for strength in [-1.0, 256.0, f32::NAN] {
        assert!(
            error(&settings(edges, None, strength)).contains("strength"),
            "{strength}"
        );
    }
    let mut other = GuidedFilterSettings::default();
    other.guide = Some(clip(SampleFormat::F32, PlaneLayout::Rgb, guide));
    assert!(error(&other).contains("guide"), "{}", error(&other));
}

#[test]
fn interlaced_frames_are_refused() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 32, 32);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let mut properties = FrameProperties::default();
    properties.field_order = FieldOrder::TopFirst;
    let source = revontulet_testkit::painted_clip(info, properties, |_| 0.5);
    let made = source.guided_filter(&GuidedFilterSettings::default());
    let made = made.expect("valid settings");
    let error = revontulet_testkit::render_frame(&made, 0).expect_err("rows of two moments");
    assert!(error.to_string().contains("interlaced"), "{error}");
}

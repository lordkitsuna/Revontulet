//! `detail_mask` and `multi_detail_mask` against results of vs-jetpack, which are in `data`.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_scripts::DetailEdges;
use revontulet_scripts::DetailMaskSettings;
use revontulet_scripts::ScriptsExt;
use revontulet_testkit::Position;

const WIDTH: usize = 120;
const HEIGHT: usize = 88;

type Change = fn(&mut DetailMaskSettings);

/// Texture, a line and a disc on what is nearly flat.
fn picture(at: Position) -> f32 {
    let Position { x, y, .. } = at;
    let noise = x * 7919 + y * 104_729 + x * y * 13;
    let number = if x.abs_diff(90).pow(2) + y.abs_diff(66).pow(2) < 120 {
        130 + noise % 4
    } else if (x + y / 4).abs_diff(30) < 2 && y > 10 {
        150
    } else if x >= 60 && y < 44 {
        90 + noise % 23
    } else {
        60 + x / 3 + noise % 3
    };
    number as f32
}

fn clip(sample: SampleFormat, layout: PlaneLayout) -> Clip {
    let info = ClipInfo::try_new(FrameShape::new(sample, layout, WIDTH, HEIGHT), 1);
    let step = sample
        .max_value()
        .map_or(1.0 / 255.0, |most| (f32::from(most) + 1.0) / 256.0);
    revontulet_testkit::painted_clip(
        info.expect("a valid clip"),
        FrameProperties::default(),
        move |at| picture(at) * step,
    )
}

/// The only plane of a mask, from 0 to 255.
fn samples(mask: &Clip) -> Vec<f32> {
    assert_eq!(mask.info().layout, PlaneLayout::Grey, "masks are grey");
    let frame = revontulet_testkit::render_frame(mask, 0).expect("it renders");
    match mask.info().sample {
        SampleFormat::U8 => {
            let rows = frame.rows::<u8>(0).expect("8 bits");
            rows.flatten().map(|&at| f32::from(at)).collect()
        }
        SampleFormat::F32 => {
            let rows = frame.rows::<f32>(0).expect("floats");
            rows.flatten().map(|at| at * 255.0).collect()
        }
        _ => {
            let rows = frame.rows::<u16>(0).expect("16 bits");
            let white = mask.info().sample.max_value().expect("whole numbers");
            let step = f32::from(white) / 255.0;
            rows.flatten().map(|&at| f32::from(at) / step).collect()
        }
    }
}

/// The original mirrors the picture at its edges, which can reach this far.
const EDGE: usize = 4;

fn check(mask: Result<Clip>, expected: &[u8]) {
    let mask = mask.expect("valid settings");
    let found = samples(&mask);
    assert_eq!(found.len(), expected.len(), "the file is whole");
    for y in EDGE..HEIGHT - EDGE {
        for x in EDGE..WIDTH - EDGE {
            let [found, expected] = [found[y * WIDTH + x], f32::from(expected[y * WIDTH + x])];
            // Those in floats were rounded.
            assert!(
                (found - expected).abs() <= 1.0,
                "{x}, {y}: {found}, {expected}"
            );
        }
    }
    revontulet_testkit::check_gpu(&mask, 1.0 / 255.0);
}

fn grey(sample: SampleFormat) -> Clip {
    clip(sample, PlaneLayout::Grey)
}

fn changed() -> DetailMaskSettings {
    let mut changed = DetailMaskSettings::default();
    changed.range = 0.05 * 255.0;
    changed.edge_strength = 25.5;
    changed.radius = 2;
    changed.edges = DetailEdges::Prewitt;
    changed.blur = 1.5;
    changed
}

#[test]
fn detail_mask_equals_the_original() {
    let settings = DetailMaskSettings::default();
    let expected = include_bytes!("data/detail_plain.u8");
    check(grey(SampleFormat::U8).detail_mask(&settings), expected);
    let expected = include_bytes!("data/detail_plain.f32");
    check(grey(SampleFormat::F32).detail_mask(&settings), expected);
    let expected = include_bytes!("data/detail_changed.u8");
    check(grey(SampleFormat::U8).detail_mask(&changed()), expected);
}

#[test]
fn multi_detail_mask_equals_the_original() {
    let expected = include_bytes!("data/detail_multi.u8");
    check(grey(SampleFormat::U8).multi_detail_mask(3.825), expected);
    let expected = include_bytes!("data/detail_multi.f32");
    check(grey(SampleFormat::F32).multi_detail_mask(3.825), expected);
    let expected = include_bytes!("data/detail_multi_high.u8");
    check(grey(SampleFormat::U8).multi_detail_mask(10.2), expected);
    let expected = include_bytes!("data/detail_multi_high.f32");
    check(grey(SampleFormat::F32).multi_detail_mask(10.2), expected);
}

/// Deeper formats have the same mask, white being their largest number. Colours do not count.
#[test]
fn every_format_gives_the_same_mask() {
    for sample in [SampleFormat::U10, SampleFormat::U12, SampleFormat::U16] {
        let settings = DetailMaskSettings::default();
        let colour = || clip(sample, PlaneLayout::Yuv444);
        let expected = include_bytes!("data/detail_plain.f32");
        check(colour().detail_mask(&settings), expected);
        let expected = include_bytes!("data/detail_multi.f32");
        check(colour().multi_detail_mask(3.825), expected);
        let mask = colour().detail_mask(&settings).expect("valid settings");
        let frame = revontulet_testkit::render_frame(&mask, 0).expect("it renders");
        let most = frame.rows::<u16>(0).expect("16 bits").flatten().max();
        assert_eq!(most.copied(), sample.max_value(), "{sample:?}");
    }
}

/// A grey clip of one frame.
fn painted(
    sample: SampleFormat,
    order: FieldOrder,
    paint: impl Fn(Position) -> f32 + Send + Sync + 'static,
) -> Clip {
    let shape = FrameShape::new(sample, PlaneLayout::Grey, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let mut properties = FrameProperties::default();
    properties.field_order = order;
    revontulet_testkit::painted_clip(info, properties, paint)
}

/// Dots at the edge of the picture are taken away as inside it.
#[test]
fn the_mask_is_smooth_up_to_the_edges() {
    let source = painted(SampleFormat::U8, FieldOrder::Progressive, |at| {
        if at.y == 0 && at.x == 50 { 200.0 } else { 0.0 }
    });
    let mut settings = DetailMaskSettings::default();
    settings.radius = 1;
    settings.edge_strength = f32::MAX;
    let mask = source.detail_mask(&settings).expect("valid settings");
    let found = samples(&mask);
    // Those of the original, which mirrors the picture.
    let expected = [0.0, 48.0, 159.0, 223.0, 159.0, 48.0, 0.0];
    for (found, expected) in found[47..54].iter().zip(expected) {
        assert!((found - expected).abs() <= 16.0, "{found}, {expected}");
    }
}

/// The steps of 8-bit video, and what the docs say about them.
#[test]
fn banding_is_no_detail_with_the_right_settings() {
    let source = || {
        painted(SampleFormat::U8, FieldOrder::Progressive, |at| {
            (60 + at.x / 24) as f32
        })
    };
    let is_black = |mask: Result<Clip>| {
        let mask = mask.expect("valid settings");
        samples(&mask).iter().all(|&at| at == 0.0)
    };
    let mut settings = DetailMaskSettings::default();
    assert!(
        !is_black(source().detail_mask(&settings)),
        "the defaults find it"
    );
    settings.edge_strength = 15.1;
    assert!(is_black(source().detail_mask(&settings)), "above 15");
    settings = DetailMaskSettings::default();
    settings.edges = DetailEdges::Prewitt;
    assert!(is_black(source().detail_mask(&settings)), "Prewitt");
    assert!(
        is_black(source().multi_detail_mask(3.825)),
        "multi_detail_mask"
    );
}

/// A steep slope is no line, however much its samples span.
#[test]
fn only_strong_edges_are_lines() {
    let source = |step: usize| {
        painted(SampleFormat::U8, FieldOrder::Progressive, move |at| {
            (at.x.clamp(50, 54) - 50).min(255 / step) as f32 * step as f32
        })
    };
    let most = |step, threshold| {
        let mask = source(step).multi_detail_mask(threshold);
        let found = samples(&mask.expect("valid settings"));
        found.into_iter().fold(0.0, f32::max)
    };
    assert_eq!(most(55, 200.0), 0.0, "the slope");
    assert!(most(255, 200.0) > 150.0, "black beside white");
}

#[test]
fn interlaced_frames_are_refused() {
    let source = || painted(SampleFormat::U8, FieldOrder::TopFirst, picture);
    for mask in [
        source().detail_mask(&DetailMaskSettings::default()),
        source().multi_detail_mask(3.825),
    ] {
        let mask = mask.expect("valid settings");
        let error = revontulet_testkit::render_frame(&mask, 0).expect_err("two moments");
        assert!(error.to_string().contains("interlaced"), "{error}");
    }
}

/// The circle of every radius, seen where a single sample stands out.
#[test]
fn the_radius_is_that_of_the_original() {
    // Its rows from the middle downwards: how many samples are white from the middle to the
    // right, in the original's mask.
    let circles: [&[usize]; 4] = [&[2, 1], &[3, 2, 1], &[4, 4, 3, 2], &[5, 5, 5, 4, 3]];
    for (radius, rows) in (1..).zip(circles) {
        let info = ClipInfo::try_new(
            FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, WIDTH, HEIGHT),
            1,
        );
        let source = revontulet_testkit::painted_clip(
            info.expect("a valid clip"),
            FrameProperties::default(),
            |at| if (at.x, at.y) == (50, 40) { 200.0 } else { 0.0 },
        );
        let mut settings = DetailMaskSettings::default();
        settings.radius = radius;
        settings.edge_strength = f32::MAX;
        let mask = source.detail_mask(&settings).expect("valid settings");
        let found = samples(&mask);
        for (down, &expected) in rows.iter().enumerate() {
            let row = &found[(40 + down) * WIDTH + 50..];
            let white = row.iter().take(20).filter(|&&at| at >= 127.0).count();
            assert_eq!(white, expected, "radius {radius}, row {down}");
        }
    }
}

#[test]
fn what_does_not_fit_is_refused() {
    let changes: [(&str, Change); 6] = [
        ("range", |settings| settings.range = 256.0),
        ("radius", |settings| settings.radius = 0),
        ("radius", |settings| settings.radius = 65),
        ("edge_strength", |settings| {
            settings.edge_strength = f32::NAN
        }),
        ("blur", |settings| settings.blur = -1.0),
        ("blur", |settings| settings.blur = 64.5),
    ];
    let text = |made: Result<Clip>| made.expect_err("not possible").to_string();
    for (name, change) in changes {
        let mut settings = DetailMaskSettings::default();
        change(&mut settings);
        let error = text(grey(SampleFormat::U8).detail_mask(&settings));
        assert!(error.contains(name), "{name}: {error}");
    }
    let error = text(grey(SampleFormat::U8).multi_detail_mask(-1.0));
    assert!(error.contains("threshold"), "{error}");
    let rgb = || clip(SampleFormat::U8, PlaneLayout::Rgb);
    let error = text(rgb().detail_mask(&DetailMaskSettings::default()));
    assert!(
        error.contains("detail_mask") && error.contains("Rgb"),
        "{error}"
    );
    let error = text(rgb().multi_detail_mask(3.0));
    assert!(error.contains("multi_detail_mask"), "{error}");
}

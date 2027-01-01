//! The halo removers against results of vs-jetpack, which are in `data`.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_filters::FiltersExt;
use revontulet_scripts::DehaloAlphaSettings;
use revontulet_scripts::DeringSettings;
use revontulet_scripts::EdgeCleanerSettings;
use revontulet_scripts::FineDehaloSettings;
use revontulet_scripts::ScriptsExt;
use revontulet_scripts::YahrSettings;
use revontulet_smooth::SmoothExt;
use revontulet_testkit::Position;

const WIDTH: usize = 48;
const HEIGHT: usize = 40;

type AlphaChange = fn(&mut DehaloAlphaSettings);
type FineChange = fn(&mut FineDehaloSettings);
type DeringChange = fn(&mut DeringSettings);
type YahrChange = fn(&mut YahrSettings);

fn alpha_settings(change: AlphaChange) -> DehaloAlphaSettings {
    let mut settings = DehaloAlphaSettings::default();
    change(&mut settings);
    settings
}

fn fine_settings(change: FineChange) -> FineDehaloSettings {
    let mut settings = FineDehaloSettings::default();
    change(&mut settings);
    settings
}

/// Dark lines with bright halos, first slanted one way and then the other, and a corner with weak detail.
fn picture(at: Position) -> f32 {
    let Position { x, y, .. } = at;
    if y >= 24 && x < 20 {
        return 0.4 + ((x * 3 + y * 5) % 7) as f32 * 0.02;
    }
    let grain = ((x * 7 + y * 13) % 5) as f32 * 0.01;
    let shift = if y < HEIGHT / 2 { y } else { HEIGHT - 1 - y } / 4;
    match (x + shift) % 16 {
        0 | 1 => 0.1 + grain,
        2 | 15 => 0.85 + grain,
        _ => 0.55 + grain,
    }
}

fn clip(sample: SampleFormat, layout: PlaneLayout, properties: FrameProperties) -> Clip {
    let shape = FrameShape::new(sample, layout, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    revontulet_testkit::painted_clip(info, properties, move |at| {
        if sample == SampleFormat::F32 {
            picture(at)
        } else {
            (picture(at) * 255.0).round()
        }
    })
}

fn grey() -> Clip {
    clip(
        SampleFormat::F32,
        PlaneLayout::Grey,
        FrameProperties::default(),
    )
}

/// The samples of the original in floats.
fn floats(bytes: &[u8]) -> Vec<f32> {
    let (numbers, _) = bytes.as_chunks::<4>();
    let numbers = numbers.iter().map(|number| f32::from_le_bytes(*number));
    numbers.collect()
}

fn samples(clip: &Clip) -> Vec<f32> {
    let frame = revontulet_testkit::render_frame(clip, 0).expect("it renders");
    if clip.info().sample == SampleFormat::F32 {
        let rows = frame.rows::<f32>(0).expect("floats");
        rows.flatten().copied().collect()
    } else {
        let rows = frame.rows::<u8>(0).expect("8 bits");
        rows.flatten().copied().map(f32::from).collect()
    }
}

/// The original mirrors the picture at its edges, so only what is inside is compared. All in
/// numbers of the format.
fn check(made: Result<Clip>, source: &Clip, expected: &[f32], tolerance: f32) {
    let white = if source.info().sample == SampleFormat::F32 {
        1.0
    } else {
        255.0
    };
    let made = samples(&made.expect("valid settings"));
    let source = samples(source);
    let (mut changes, mut errors, mut count) = (0.0, 0.0, 0.0);
    for y in 8..HEIGHT - 8 {
        for x in 8..WIDTH - 8 {
            let place = y * WIDTH + x;
            let (found, expected) = (made[place], expected[place]);
            assert!(
                (found - expected).abs() <= tolerance,
                "{x}, {y}: {found}, {expected}"
            );
            changes += (expected - source[place]).abs() / white;
            errors += (found - expected).abs();
            count += 1.0;
        }
    }
    let error = errors / count;
    assert!(error <= tolerance / 8.0, "{error} on average");
    assert!(
        changes > 0.5,
        "the result hardly differs from the source: {changes}"
    );
}

#[test]
fn alpha_equals_the_original() {
    let made = grey().dehalo_alpha(&DehaloAlphaSettings::default());
    let expected = floats(include_bytes!("data/dehalo_alpha.f32"));
    check(made, &grey(), &expected, 0.0008);
    let changed = alpha_settings(|settings| {
        settings.blur = 2.0;
        settings.low_sensitivity = 80.0;
        settings.high_sensitivity = 20.0;
        settings.enlargement = 1.0;
        settings.dark = 0.5;
        settings.bright = 0.8;
    });
    let made = grey().dehalo_alpha(&changed);
    let expected = floats(include_bytes!("data/dehalo_alpha_changed.f32"));
    check(made, &grey(), &expected, 0.0008);
}

#[test]
fn fine_equals_the_original() {
    let made = grey().fine_dehalo(&FineDehaloSettings::default());
    let expected = floats(include_bytes!("data/dehalo_fine.f32"));
    check(made, &grey(), &expected, 0.0008);
    let made = grey().fine_dehalo(&fine_settings(|settings| {
        settings.keeps_between_edges = false;
    }));
    let expected = floats(include_bytes!("data/dehalo_fine_changed.f32"));
    check(made, &grey(), &expected, 0.0008);
}

#[test]
fn all_settings_of_fine_equal_the_original() {
    let made = grey().fine_dehalo(&fine_settings(|settings| {
        settings.radius = 1;
        settings.strong_edges = 40.0..200.0;
        settings.all_edges = 150.0..250.0;
        settings.alpha.blur = 2.0;
        settings.alpha.enlargement = 1.0;
        settings.alpha.dark = 0.5;
    }));
    let expected = floats(include_bytes!("data/dehalo_fine_all.f32"));
    check(made, &grey(), &expected, 0.0008);
    let made = grey().fine_dehalo(&fine_settings(|settings| {
        settings.radius = 4;
        settings.strong_edges = 150.0..240.0;
        settings.all_edges = 60.0..240.0;
    }));
    let expected = floats(include_bytes!("data/dehalo_fine_wide.f32"));
    check(made, &grey(), &expected, 0.0008);
}

#[test]
fn dering_equals_the_original() {
    let made = grey().dering(&DeringSettings::default());
    let expected = floats(include_bytes!("data/dering.f32"));
    check(made, &grey(), &expected, 0.0008);
    let mut settings = DeringSettings::default();
    settings.radius = 2;
    settings.edge_strength = 30.0;
    settings.includes_edges = true;
    settings.sharpness = 0.0;
    settings.darker = 20.0;
    settings.brighter = Some(10.0);
    let made = grey().dering(&settings);
    let expected = floats(include_bytes!("data/dering_changed.f32"));
    check(made, &grey(), &expected, 0.0008);
}

/// The original with the edge mask, the blur and the warp of aWarpSharp2.
#[test]
fn what_moves_samples_equals_the_original() {
    let source = clip(
        SampleFormat::U8,
        PlaneLayout::Grey,
        FrameProperties::default(),
    );
    let numbers = |bytes: &[u8]| -> Vec<f32> { bytes.iter().copied().map(f32::from).collect() };
    let made = source.clone().edge_cleaner(&EdgeCleanerSettings::default());
    check(
        made,
        &source,
        &numbers(include_bytes!("data/cleaner.u8")),
        0.0,
    );
    let mut settings = EdgeCleanerSettings::default();
    settings.depth = 10;
    settings.spares_detail = true;
    settings.limits_change = true;
    let made = source.clone().edge_cleaner(&settings);
    let expected = numbers(include_bytes!("data/cleaner_changed.u8"));
    check(made, &source, &expected, 0.0);

    let made = source.clone().yahr(&YahrSettings::default());
    check(made, &source, &numbers(include_bytes!("data/yahr.u8")), 2.0);
    let mut settings = YahrSettings::default();
    settings.depth = 16;
    settings.blur_passes = 2;
    settings.expand = None;
    let made = source.clone().yahr(&settings);
    check(
        made,
        &source,
        &numbers(include_bytes!("data/yahr_changed.u8")),
        2.0,
    );
}

/// Single dots, grain, one edge and one line, in steps of 8-bit video.
fn dots(sample: SampleFormat) -> Clip {
    let shape = FrameShape::new(sample, PlaneLayout::Grey, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let white = if sample == SampleFormat::F32 {
        255.0
    } else {
        1.0
    };
    revontulet_testkit::painted_clip(info, FrameProperties::default(), move |at| {
        let Position { x, y, .. } = at;
        let grain = (x * x * 31 + y * y * 57 + x * y * 13) % 211 % 21;
        let steps = if x == 34 && y > 10 {
            215
        } else if (x * 7 + y * 11) % 97 == 0 {
            30
        } else if x < 24 {
            120 + grain
        } else {
            200 + grain
        };
        steps as f32 / white
    })
}

#[test]
fn dots_and_grain_equal_the_original() {
    let source = dots(SampleFormat::F32);
    let made = source.clone().dering(&DeringSettings::default());
    let expected = floats(include_bytes!("data/dots_dering.f32"));
    check(made, &source, &expected, 0.0008);

    let source = dots(SampleFormat::U8);
    let numbers = |bytes: &[u8]| -> Vec<f32> { bytes.iter().copied().map(f32::from).collect() };
    let mut settings = EdgeCleanerSettings::default();
    settings.depth = 60;
    settings.limits_change = true;
    let made = source.clone().edge_cleaner(&settings);
    let expected = numbers(include_bytes!("data/dots_cleaner.u8"));
    check(made, &source, &expected, 1.0);
    let made = source.clone().yahr(&YahrSettings::default());
    let expected = numbers(include_bytes!("data/dots_yahr.u8"));
    check(made, &source, &expected, 2.0);
}

/// One dark spot in grain shows how far from edges it works.
#[test]
fn yahr_reaches_as_far_as_the_original() {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let source = revontulet_testkit::painted_clip(info, FrameProperties::default(), |at| {
        let Position { x, y, .. } = at;
        if x.abs_diff(24).pow(2) + y.abs_diff(20).pow(2) < 12 {
            return 30.0;
        }
        (120 + (x * x * 31 + y * y * 57 + x * y * 13) % 211 % 21) as f32
    });
    for (expand, expected) in [
        (1, include_bytes!("data/spot_yahr_1.u8")),
        (12, include_bytes!("data/spot_yahr_12.u8")),
    ] {
        let mut settings = YahrSettings::default();
        settings.expand = Some(expand);
        settings.depth = 48;
        settings.weakest = 30.0;
        let made = source.clone().yahr(&settings);
        let expected: Vec<f32> = expected.iter().copied().map(f32::from).collect();
        check(made, &source, &expected, 2.0);
    }
}

/// `repair` leaves the outermost samples as they are.
#[test]
fn the_outermost_samples_stay() {
    let source = dots(SampleFormat::U8);
    let before = samples(&source);
    let mut cleaner = EdgeCleanerSettings::default();
    cleaner.depth = 60;
    for made in [
        source.clone().dering(&DeringSettings::default()),
        source.clone().edge_cleaner(&cleaner),
        source.yahr(&YahrSettings::default()),
    ] {
        let after = samples(&made.expect("valid settings"));
        assert!(before != after, "nothing changed");
        for (place, (before, after)) in before.iter().zip(after).enumerate() {
            let (x, y) = (place % WIDTH, place / WIDTH);
            if x == 0 || x == WIDTH - 1 || y == 0 || y == HEIGHT - 1 {
                assert!(*before == after, "{x}, {y}: {after}, not {before}");
            }
        }
    }
}

/// Strong grain has edges with gaps, from which it must not begin.
#[test]
fn dering_finds_the_same_edges_in_grain() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let source = revontulet_testkit::painted_clip(info, FrameProperties::default(), |at| {
        let Position { x, y, .. } = at;
        let grain = (x * x * 31 + y * y * 57 + x * y * 13) % 211 % 90;
        let steps = if x < 24 { 90 } else { 170 } + grain;
        steps.min(255) as f32 / 255.0
    });
    let mut settings = DeringSettings::default();
    settings.edge_strength = 90.0;
    // With it goes how much brighter samples may get.
    settings.darker = 40.0;
    let made = source.clone().dering(&settings);
    let expected = floats(include_bytes!("data/grain_dering.f32"));
    check(made, &source, &expected, 0.0008);
}

#[test]
fn dering_uses_the_clip_it_is_given() {
    let source = grey();
    let mut settings = DeringSettings::default();
    let own = samples(&source.clone().dering(&settings).expect("valid settings"));
    settings.smoothed = Some(source.clone().median(2).expect("a valid radius"));
    let given = samples(&source.clone().dering(&settings).expect("valid settings"));
    assert!(own != given, "it is the same as without");

    let other = clip(
        SampleFormat::U8,
        PlaneLayout::Grey,
        FrameProperties::default(),
    );
    settings.smoothed = Some(other);
    source.dering(&settings).expect_err("another format");
}

#[test]
fn the_gpu_does_the_same_and_colours_stay() {
    let properties = FrameProperties::default();
    let mut detail = EdgeCleanerSettings::default();
    detail.spares_detail = true;
    for (sample, tolerance) in [(SampleFormat::U8, 1.0), (SampleFormat::F32, 1e-4)] {
        let shape = FrameShape::new(sample, PlaneLayout::Yuv420, WIDTH, HEIGHT);
        let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
        // Uneven, as rounding decides between samples that are equally close.
        let source = revontulet_testkit::painted_clip(info, properties.clone(), move |at| {
            let mixed = (at.x * at.x * 31 + at.y * at.y * 57 + at.x * at.y * 13) % 211;
            let sample_value = picture(at) + mixed as f32 / 211.0 * 0.05;
            if sample == SampleFormat::F32 {
                sample_value
            } else {
                (sample_value * 255.0).round()
            }
        });
        for made in [
            source.clone().dehalo_alpha(&DehaloAlphaSettings::default()),
            source.clone().fine_dehalo(&FineDehaloSettings::default()),
            source.clone().dering(&DeringSettings::default()),
            source.clone().edge_cleaner(&detail),
            source.clone().yahr(&YahrSettings::default()),
        ] {
            let made = made.expect("valid settings");
            revontulet_testkit::check_gpu(&made, tolerance);
            for plane in [1, 2] {
                let [before, after] = [&source, &made].map(|clip| {
                    let plane = clip.clone().plane(plane).expect("there are three");
                    revontulet_testkit::render_frame(&plane, 0).expect("it renders")
                });
                let difference = revontulet_testkit::first_difference(&after, &before);
                assert_eq!(difference, None, "plane {plane}");
            }
        }
    }
}

#[test]
fn what_cannot_be_done_is_refused() {
    let changes: [(&str, AlphaChange); 8] = [
        ("blur", |settings| settings.blur = 0.0),
        ("low_sensitivity", |settings| {
            settings.low_sensitivity = 101.0
        }),
        ("high_sensitivity", |settings| {
            settings.high_sensitivity = f32::NAN
        }),
        ("enlargement", |settings| settings.enlargement = 0.9),
        ("enlargement", |settings| settings.enlargement = 4.1),
        ("dark", |settings| settings.dark = -0.1),
        ("dark", |settings| settings.dark = 1.1),
        ("bright", |settings| settings.bright = 1.1),
    ];
    for (name, change) in changes {
        let error = grey()
            .dehalo_alpha(&alpha_settings(change))
            .expect_err(name);
        assert!(error.to_string().contains(name), "{error}");
    }
    let changes: [(&str, FineChange); 5] = [
        ("blur", |settings| settings.alpha.blur = 17.0),
        ("radius", |settings| settings.radius = 0),
        ("radius", |settings| settings.radius = 17),
        ("strong_edges", |settings| {
            settings.strong_edges = 80.0..80.0
        }),
        ("all_edges", |settings| settings.all_edges = f32::NAN..80.0),
    ];
    for (name, change) in changes {
        let error = grey().fine_dehalo(&fine_settings(change)).expect_err(name);
        assert!(error.to_string().contains(name), "{error}");
    }
    let changes: [(&str, DeringChange); 5] = [
        ("radius", |settings| settings.radius = 0),
        ("edge_strength", |settings| settings.edge_strength = 256.0),
        ("sharpness", |settings| settings.sharpness = -1.0),
        ("darker", |settings| settings.darker = f32::NAN),
        ("brighter", |settings| settings.brighter = Some(-1.0)),
    ];
    for (name, change) in changes {
        let mut settings = DeringSettings::default();
        change(&mut settings);
        let error = grey().dering(&settings).expect_err(name);
        assert!(error.to_string().contains(name), "{error}");
    }
    let changes: [(&str, YahrChange); 5] = [
        ("depth", |settings| settings.depth = 65),
        ("blur_passes", |settings| settings.blur_passes = 17),
        ("expand", |settings| settings.expand = Some(0)),
        ("expand", |settings| settings.expand = Some(33)),
        ("weakest", |settings| settings.weakest = f32::NAN),
    ];
    for (name, change) in changes {
        let mut settings = YahrSettings::default();
        change(&mut settings);
        let error = grey().yahr(&settings).expect_err(name);
        assert!(error.to_string().contains(name), "{error}");
    }
    let mut settings = EdgeCleanerSettings::default();
    settings.depth = 65;
    let error = grey().edge_cleaner(&settings).expect_err("depth");
    assert!(error.to_string().contains("depth"), "{error}");

    let rgb = clip(
        SampleFormat::U8,
        PlaneLayout::Rgb,
        FrameProperties::default(),
    );
    let error = rgb.dehalo_alpha(&DehaloAlphaSettings::default());
    let error = error.expect_err("RGB").to_string();
    assert!(error.contains("Rgb"), "{error}");

    let mut properties = FrameProperties::default();
    properties.field_order = FieldOrder::TopFirst;
    let made = clip(SampleFormat::U8, PlaneLayout::Grey, properties)
        .fine_dehalo(&FineDehaloSettings::default())
        .expect("valid settings");
    let error = revontulet_testkit::render_frame(&made, 0).expect_err("interlaced");
    assert!(error.to_string().contains("interlaced"), "{error}");
}

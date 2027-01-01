//! `fine_sharp`, `soothe` and `darken_lines`, against vs-jetpack's results in `data`.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_filters::FiltersExt;
use revontulet_scripts::DarkenLinesSettings;
use revontulet_scripts::FineSharpSettings;
use revontulet_scripts::FineSharpSurroundings;
use revontulet_scripts::ScriptsExt;
use revontulet_scripts::SootheSettings;

const WIDTH: usize = 96;
const HEIGHT: usize = 64;
const SAMPLES: usize = WIDTH * HEIGHT;
const FRAMES: usize = 5;

/// The frame that single results are of.
const MIDDLE: usize = 2;

/// How far from an edge of the picture samples are compared: the originals mirror it there.
const MARGIN: usize = 8;

/// A drawing with thin and thick lines that move, and a little noise.
const DRAWING: &[u8] = include_bytes!("data/lines_src.u8");

/// The drawing in all planes.
fn drawing(sample: SampleFormat, layout: PlaneLayout) -> Clip {
    let scale = match sample {
        SampleFormat::F32 => 1.0 / 255.0,
        SampleFormat::U16 => 256.0,
        _ => 1.0,
    };
    let shape = FrameShape::new(sample, layout, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, FRAMES).expect("a valid clip");
    revontulet_testkit::painted_clip(info, FrameProperties::default(), move |at| {
        f32::from(DRAWING[at.frame * SAMPLES + at.y * WIDTH + at.x]) * scale
    })
}

/// The samples of a plane in steps of 8-bit video.
fn steps(clip: &Clip, frame: usize, plane: usize) -> Vec<f32> {
    let frame = revontulet_testkit::render_frame(clip, frame).expect("it renders");
    match clip.info().sample {
        SampleFormat::F32 => {
            let rows = frame.rows::<f32>(plane).expect("floats");
            rows.flatten().map(|sample| sample * 255.0).collect()
        }
        SampleFormat::U16 => {
            let rows = frame.rows::<u16>(plane).expect("16 bits");
            let samples = rows.flatten();
            samples.map(|&sample| f32::from(sample) / 256.0).collect()
        }
        _ => {
            let rows = frame.rows::<u8>(plane).expect("8 bits");
            rows.flatten().map(|&sample| f32::from(sample)).collect()
        }
    }
}

/// How far samples away from the edges are from the original's, at most and on average. What lies
/// beyond black and white is only there in floats.
fn differences(made: &Clip, frame: usize, expected: &[u8]) -> [f32; 2] {
    let (numbers, _) = expected.as_chunks::<4>();
    let mut all = Vec::new();
    for (n, (found, expected)) in steps(made, frame, 0).iter().zip(numbers).enumerate() {
        let (x, y) = (n % WIDTH, n / WIDTH);
        let is_inside = (MARGIN..WIDTH - MARGIN).contains(&x);
        if is_inside && (MARGIN..HEIGHT - MARGIN).contains(&y) {
            let expected = (255.0 * f32::from_le_bytes(*expected)).clamp(0.0, 255.0);
            all.push((found.clamp(0.0, 255.0) - expected).abs());
        }
    }
    let mean = all.iter().sum::<f32>() / all.len() as f32;
    [all.into_iter().fold(0.0, f32::max), mean]
}

fn check(made: &Clip, frame: usize, expected: &[u8], what: &str) {
    let (most, on_gpu) = match made.info().sample {
        SampleFormat::F32 => ([0.15, 0.02], 0.0002),
        SampleFormat::U16 => ([0.15, 0.02], 2.0),
        _ => ([0.7, 0.3], 1.0),
    };
    let off = differences(made, frame, expected);
    let is_close = off[0] < most[0] && off[1] < most[1];
    assert!(is_close, "{what}, {:?}: {off:?} steps", made.info().sample);
    revontulet_testkit::check_gpu(made, on_gpu);
}

const FORMATS: [SampleFormat; 3] = [SampleFormat::F32, SampleFormat::U16, SampleFormat::U8];

fn changed_sharpening() -> FineSharpSettings {
    let mut settings = FineSharpSettings::default();
    settings.strength = 3.0;
    settings.softening = Some(0.5);
    settings.edge_sharpening = 0.4;
    settings.neutral_detail = 2.0;
    settings.unevenness = 1.6;
    settings.faint_damping = Some(1.0);
    settings.mild_damping = 0.5;
    settings
}

#[test]
fn fine_sharp_matches_the_original() {
    let mut median_first = FineSharpSettings::default();
    median_first.surroundings = FineSharpSurroundings::MedianThenBlur;
    let cases: [(&str, FineSharpSettings, &[u8]); 3] = [
        (
            "default",
            FineSharpSettings::default(),
            include_bytes!("data/fine_default.f32"),
        ),
        (
            "median first",
            median_first,
            include_bytes!("data/fine_median_first.f32"),
        ),
        (
            "changed",
            changed_sharpening(),
            include_bytes!("data/fine_changed.f32"),
        ),
    ];
    for sample in FORMATS {
        for (what, settings, expected) in &cases {
            let made = drawing(sample, PlaneLayout::Grey).fine_sharp(settings);
            check(&made.expect("valid settings"), MIDDLE, expected, what);
        }
    }
}

#[test]
fn soothe_matches_the_original() {
    let mut changed = SootheSettings::default();
    changed.in_space = 0.6;
    changed.radius = 2;
    changed.over_time = 0.4;
    changed.frames = 2;
    let cases: [(&str, SootheSettings, &[u8]); 2] = [
        (
            "default",
            SootheSettings::default(),
            include_bytes!("data/soothe_default.f32"),
        ),
        (
            "changed",
            changed,
            include_bytes!("data/soothe_changed.f32"),
        ),
    ];
    let clip = drawing(SampleFormat::F32, PlaneLayout::Grey);
    let sharp = clip.clone().fine_sharp(&FineSharpSettings::default());
    let sharp = sharp.expect("valid settings");
    for (what, settings, expected) in cases {
        let made = sharp.clone().soothe(clip.clone(), &settings);
        let made = made.expect("valid settings");
        for (frame, expected) in expected.chunks(4 * SAMPLES).enumerate() {
            check(&made, frame, expected, what);
        }
    }
}

#[test]
fn darken_lines_matches_the_original() {
    // The original's floats have white at 255, and it takes 191 for a number of limited range.
    let brightest = |limited: f32| (limited - 16.0) * 255.0 / 219.0;
    let mut usual = DarkenLinesSettings::default();
    usual.brightest = brightest(191.0);
    let mut changed = DarkenLinesSettings::default();
    changed.strength = 0.625;
    changed.most_contrast = 85.0;
    changed.brightest = brightest(140.0);
    changed.threshold = 2.0;
    let mut thinner = usual.clone();
    thinner.thinning = 1.5;
    let cases: [(&str, DarkenLinesSettings, &[u8]); 3] = [
        ("default", usual, include_bytes!("data/darken_default.f32")),
        (
            "changed",
            changed,
            include_bytes!("data/darken_changed.f32"),
        ),
        ("thinner", thinner, include_bytes!("data/darken_thin.f32")),
    ];
    for sample in FORMATS {
        for (what, settings, expected) in &cases {
            let made = drawing(sample, PlaneLayout::Grey).darken_lines(settings);
            check(&made.expect("valid settings"), MIDDLE, expected, what);
        }
    }
}

/// A clip whose brightness is the same everywhere, and different in each frame.
fn flat(brightness: &'static [f32]) -> Clip {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 16, 16);
    let info = ClipInfo::try_new(shape, brightness.len()).expect("a valid clip");
    revontulet_testkit::painted_clip(info, FrameProperties::default(), move |at| {
        brightness[at.frame] / 255.0
    })
}

#[test]
fn soothe_stays_within_a_scene() {
    let original = flat(&[50.0, 50.0, 50.0, 150.0, 150.0]);
    // Only the last frame before the cut and the first after it got brighter.
    let sharpened = || flat(&[50.0, 50.0, 59.0, 159.0, 150.0]);
    let made = |threshold: Option<f32>, frames: usize| {
        let mut settings = SootheSettings::default();
        settings.over_time = 1.0;
        settings.frames = frames;
        settings.scene_threshold = threshold;
        let made = sharpened().soothe(original.clone(), &settings);
        let made = made.expect("valid settings");
        revontulet_testkit::check_gpu(&made, 0.0002);
        [2, 3].map(|frame| steps(&made, frame, 0)[0])
    };
    for (threshold, frames, expected) in [
        // Changes of 0, 9 and, instead of that after the cut, 9 again.
        (Some(25.5), 1, [56.0, 156.0]),
        // The change of the frame across the cut counts too.
        (None, 1, [56.0, 156.0]),
        // 0, 0, 9, 9 and 9, and on the other side 9, 9, 9, 0 and 0.
        (Some(25.5), 2, [55.4, 155.4]),
        // 0, 0, 9, 9 and 0, and on the other side 0, 9, 9, 0 and 0.
        (None, 2, [53.6, 153.6]),
    ] {
        let found = made(threshold, frames);
        let is_close = |(found, expected): (&f32, &f32)| (found - expected).abs() < 0.01;
        assert!(
            found.iter().zip(&expected).all(is_close),
            "{threshold:?}, {frames}: {found:?}, {expected:?}"
        );
    }
}

/// Sharpening can make a change larger than the threshold, but no scene begins there.
#[test]
fn soothe_finds_scenes_in_the_original() {
    let original = flat(&[50.0, 50.0, 70.0, 70.0]);
    let sharpened = flat(&[50.0, 50.0, 82.0, 70.0]);
    let mut settings = SootheSettings::default();
    settings.over_time = 1.0;
    let made = sharpened.soothe(original, &settings);
    let made = steps(&made.expect("valid settings"), 2, 0)[0];
    // A third of the change stays, as the frames before and after have none.
    assert!((made - 74.0).abs() < 0.01, "{made}");
}

#[test]
fn faint_detail_is_damped_with_the_strength() {
    let clip = drawing(SampleFormat::F32, PlaneLayout::Grey);
    let mut settings = FineSharpSettings::default();
    settings.strength = 0.5;
    let usual = clip.clone().fine_sharp(&settings).expect("valid settings");
    settings.faint_damping = Some(0.6);
    let stated = clip.fine_sharp(&settings).expect("valid settings");
    let same = steps(&usual, MIDDLE, 0) == steps(&stated, MIDDLE, 0);
    assert!(same, "the default is 0.1 more than the strength");
}

#[test]
fn nothing_is_sharpened_without_damping_where_there_is_no_detail() {
    let mut settings = FineSharpSettings::default();
    settings.faint_damping = Some(0.0);
    settings.mild_damping = 0.0;
    // Black stays exactly 0 in a blur, so that the detail is exactly 0 too.
    let made = flat(&[0.0]).fine_sharp(&settings).expect("valid settings");
    revontulet_testkit::check_gpu(&made, 0.0);
    let sample = steps(&made, 0, 0)[0];
    assert!(sample.abs() < 1e-6, "{sample}");
}

/// The most thinning there is does not turn around what it does.
#[test]
fn strong_thinning_only_darkens_the_line_itself() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 16, 16);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), |at| {
        if at.x == 8 {
            100.0 / 255.0
        } else {
            150.0 / 255.0
        }
    });
    let mut settings = DarkenLinesSettings::default();
    settings.thinning = 10.0;
    let made = clip.darken_lines(&settings).expect("valid settings");
    revontulet_testkit::check_gpu(&made, 0.0002);
    let row = steps(&made, 0, 0);
    // 42.5 darker than its surroundings, times 1.375, below them.
    assert!((row[8] - 91.5625).abs() < 0.01, "{}", row[8]);
    for x in [6, 7, 9, 10] {
        assert!((row[x] - 150.0).abs() < 0.01, "{x}: {}", row[x]);
    }
}

/// A change below 0 has to get through steps that whole numbers could not store.
#[test]
fn soothe_also_calms_what_got_darker_in_whole_numbers() {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 16, 16);
    let info = ClipInfo::try_new(shape, 3).expect("a valid clip");
    let flat = |middle: f32| {
        revontulet_testkit::painted_clip(info.clone(), FrameProperties::default(), move |at| {
            if at.frame == 1 { middle } else { 100.0 }
        })
    };
    let mut settings = SootheSettings::default();
    settings.over_time = 1.0;
    for (sharpened, expected) in [(88.0, 96.0), (112.0, 104.0)] {
        let made = flat(sharpened).soothe(flat(100.0), &settings);
        let made = made.expect("valid settings");
        revontulet_testkit::check_gpu(&made, 0.0);
        let found = steps(&made, 1, 0)[0];
        assert!((found - expected).abs() < 0.1, "{found}, {expected}");
    }
}

#[test]
fn a_sample_that_is_no_number_does_not_spread() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 16, 16);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), |at| {
        if (at.x, at.y) == (8, 8) {
            f32::NAN
        } else {
            (at.x % 3) as f32 / 4.0
        }
    });
    let made = clip.fine_sharp(&FineSharpSettings::default());
    let made = steps(&made.expect("valid settings"), 0, 0);
    let is_broken = |&at: &usize| !made[at].is_finite();
    let broken: Vec<usize> = (0..made.len()).filter(is_broken).collect();
    assert!(broken.iter().all(|&at| at == 8 * 16 + 8), "{broken:?}");
}

#[test]
fn tiny_pictures_and_single_frames_work() {
    for [width, height] in [[2, 2], [2, 6], [6, 2], [34, 18]] {
        for (sample, white, on_gpu) in [
            (SampleFormat::U10, 1023.0, 1.0),
            (SampleFormat::F32, 1.0, 0.0002),
        ] {
            let shape = FrameShape::new(sample, PlaneLayout::Yuv420, width, height);
            let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
            let clip =
                revontulet_testkit::painted_clip(info, FrameProperties::default(), move |at| {
                    ((at.x * 7 + at.y * 3) % 4) as f32 / 4.0 * white
                });
            for made in all_made(&clip) {
                revontulet_testkit::check_gpu(&made.expect("valid settings"), on_gpu);
            }
        }
    }
}

/// All three with their defaults.
fn all_made(clip: &Clip) -> [Result<Clip>; 3] {
    let calm = SootheSettings::default();
    let mut thinner = DarkenLinesSettings::default();
    thinner.thinning = 1.5;
    let sharp = clip.clone().fine_sharp(&FineSharpSettings::default());
    let soothed = sharp
        .clone()
        .and_then(|sharp| sharp.soothe(clip.clone(), &calm));
    [sharp, soothed, clip.clone().darken_lines(&thinner)]
}

#[test]
fn colours_stay_except_in_rgb() {
    let brightness = all_made(&drawing(SampleFormat::U8, PlaneLayout::Grey));
    for layout in [PlaneLayout::Yuv420, PlaneLayout::Yuv444, PlaneLayout::Rgb] {
        let clip = drawing(SampleFormat::U8, layout);
        for (made, grey) in all_made(&clip).into_iter().zip(&brightness) {
            let grey = grey.as_ref().expect("valid settings");
            let Ok(made) = made else {
                assert_eq!(layout, PlaneLayout::Rgb, "only that can be refused");
                continue;
            };
            revontulet_testkit::check_gpu(&made, 1.0);
            let expected = steps(grey, MIDDLE, 0);
            assert!(steps(&made, MIDDLE, 0) == expected, "{layout:?}, plane 0");
            for plane in [1, 2] {
                let expected = match layout {
                    PlaneLayout::Rgb => expected.clone(),
                    _ => steps(&clip, MIDDLE, plane),
                };
                assert!(
                    steps(&made, MIDDLE, plane) == expected,
                    "{layout:?}, plane {plane}"
                );
            }
        }
    }
}

#[test]
fn a_picture_without_detail_stays() {
    for made in all_made(&flat(&[80.0, 80.0, 80.0])) {
        let made = steps(&made.expect("valid settings"), 1, 0);
        let is_same = |sample: &f32| (sample - 80.0).abs() < 1e-3;
        assert!(made.iter().all(is_same), "{:?}", &made[..4]);
    }
}

#[test]
fn what_cannot_be_done_is_refused() {
    let clip = || drawing(SampleFormat::U8, PlaneLayout::Grey);
    let refused = |made: Result<Clip>, part: &str| {
        let error = made.expect_err("it cannot be done").to_string();
        assert!(error.contains(part), "{error}");
    };
    let sharp = |change: fn(&mut FineSharpSettings)| {
        let mut settings = FineSharpSettings::default();
        change(&mut settings);
        clip().fine_sharp(&settings)
    };
    refused(sharp(|to| to.strength = -0.1), "invalid strength");
    refused(sharp(|to| to.softening = Some(1.6)), "invalid softening");
    refused(
        sharp(|to| to.edge_sharpening = 1.1),
        "invalid edge_sharpening",
    );
    refused(
        sharp(|to| to.neutral_detail = 0.0),
        "invalid neutral_detail",
    );
    refused(sharp(|to| to.unevenness = f32::NAN), "invalid unevenness");
    refused(
        sharp(|to| to.faint_damping = Some(-1.0)),
        "invalid faint_damping",
    );
    refused(sharp(|to| to.mild_damping = 256.0), "invalid mild_damping");

    let soothed = |change: fn(&mut SootheSettings)| {
        let mut settings = SootheSettings::default();
        change(&mut settings);
        clip().soothe(clip(), &settings)
    };
    refused(soothed(|to| to.over_time = 1.1), "invalid over_time");
    refused(soothed(|to| to.in_space = -0.1), "invalid in_space");
    refused(soothed(|to| to.frames = 6), "invalid frames");
    refused(soothed(|to| to.radius = 0), "invalid radius");
    refused(
        soothed(|to| to.scene_threshold = Some(256.0)),
        "invalid scene_threshold",
    );
    let deep = drawing(SampleFormat::U16, PlaneLayout::Grey);
    let made = clip().soothe(deep, &SootheSettings::default());
    refused(made, "soothe: invalid original");

    let darker = |change: fn(&mut DarkenLinesSettings)| {
        let mut settings = DarkenLinesSettings::default();
        change(&mut settings);
        clip().darken_lines(&settings)
    };
    refused(darker(|to| to.strength = 10.1), "invalid strength");
    refused(
        darker(|to| to.most_contrast = -1.0),
        "invalid most_contrast",
    );
    refused(darker(|to| to.brightest = 256.0), "invalid brightest");
    refused(darker(|to| to.threshold = f32::NAN), "invalid threshold");
    refused(darker(|to| to.thinning = 11.0), "invalid thinning");
    let colours = drawing(SampleFormat::U8, PlaneLayout::Rgb);
    let made = colours.darken_lines(&DarkenLinesSettings::default());
    refused(made, "darken_lines");

    let woven = clip().set_field_order(FieldOrder::TopFirst);
    let mut settings = SootheSettings::default();
    let soothed = |settings: &SootheSettings| {
        let made = woven.clone().soothe(woven.clone(), settings);
        revontulet_testkit::render_frame(&made.expect("only the frames say so"), 0)
    };
    // Each sample is only compared with those at its place.
    soothed(&settings).expect("no rows are mixed");
    settings.in_space = 0.5;
    let error = soothed(&settings).expect_err("two moments");
    assert!(error.to_string().contains("interlaced"), "{error}");
    for made in all_made(&woven) {
        let made = made.expect("only the frames say so");
        let error = revontulet_testkit::render_frame(&made, 0).expect_err("two moments");
        assert!(error.to_string().contains("interlaced"), "{error}");
    }
}

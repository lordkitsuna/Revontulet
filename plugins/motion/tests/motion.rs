//! The search for motion and the filters that follow it.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Rational;
use revontulet_api::SampleFormat;
use revontulet_motion::CompensateSettings;
use revontulet_motion::DegrainSettings;
use revontulet_motion::MotionExt;
use revontulet_motion::Precision;
use revontulet_motion::SearchSettings;
use revontulet_testkit::Position;

/// How far the picture moves from frame to frame.
const RIGHT: isize = 6;
const DOWN: isize = -4;

/// A number from 0 to 1 that looks random.
fn random(x: isize, y: isize, seed: isize) -> f32 {
    let mut hash = (x * 374_761_393 + y * 668_265_263 + seed * 1_274_126_177) as u32;
    hash = (hash ^ (hash >> 13)).wrapping_mul(1_274_126_177);
    ((hash ^ (hash >> 16)) & 0xffff) as f32 / 65_535.0
}

/// Soft spots without a pattern, in steps of 8-bit video.
fn spots(x: isize, y: isize) -> f32 {
    let mut sum = 0.0;
    for (size, height) in [(16, 110.0), (6, 60.0)] {
        let (left, top) = (x.div_euclid(size), y.div_euclid(size));
        let across = x.rem_euclid(size) as f32 / size as f32;
        let down = y.rem_euclid(size) as f32 / size as f32;
        let row = |y| random(left, y, size) * (1.0 - across) + random(left + 1, y, size) * across;
        sum += height * (row(top) * (1.0 - down) + row(top + 1) * down);
    }
    sum + 30.0
}

/// How many steps of the format one step of 8-bit video is.
fn step(sample: SampleFormat) -> f32 {
    sample
        .max_value()
        .map_or(1.0 / 255.0, |most| (f32::from(most) + 1.0) / 256.0)
}

/// Moving spots with some noise.
fn moving(shape: FrameShape, frames: usize, noise: f32) -> Clip {
    let info = ClipInfo::try_new(shape, frames).expect("a valid clip");
    let paint = move |at: Position| {
        let ratio = |layout, plane| match (layout, plane) {
            (PlaneLayout::Yuv420, 1..) => (2, 2),
            (PlaneLayout::Yuv422, 1..) => (2, 1),
            _ => (1, 1),
        };
        let (across, down) = ratio(shape.layout, at.plane);
        let frame = at.frame as isize;
        let (x, y) = ((at.x * across) as isize, (at.y * down) as isize);
        let clean = spots(
            x - RIGHT * frame,
            y - DOWN * frame + 1000 * at.plane as isize,
        );
        let noise = noise * (random(x, y, 50 + 3 * frame + at.plane as isize) - 0.5);
        (clean + noise) * step(shape.sample)
    };
    revontulet_testkit::painted_clip(info, FrameProperties::default(), paint)
}

fn grey(width: usize, height: usize) -> FrameShape {
    FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, width, height)
}

type Change = fn(&mut SearchSettings);
type DegrainChange = fn(&mut DegrainSettings);

fn search(change: impl FnOnce(&mut SearchSettings)) -> SearchSettings {
    let mut settings = SearchSettings::default();
    change(&mut settings);
    settings
}

fn render(clip: &Clip, n: usize) -> Frame {
    revontulet_testkit::render_frame(clip, n).expect("it renders")
}

/// The mean squared difference of two frames, `edge` samples away from the edges.
fn distance(a: &Frame, b: &Frame, plane: usize, edge: usize) -> f32 {
    let (a, b) = (a.rows::<u8>(plane), b.rows::<u8>(plane));
    let rows: Vec<_> = a.expect("8 bits").zip(b.expect("8 bits")).collect();
    let (mut sum, mut count) = (0.0, 0.0);
    for (a, b) in &rows[edge..rows.len() - edge] {
        for (&a, &b) in a.iter().zip(*b).take(a.len() - edge).skip(edge) {
            sum += (f32::from(a) - f32::from(b)).powi(2);
            count += 1.0;
        }
    }
    sum / count
}

#[test]
fn an_earlier_frame_is_moved_to_its_place() {
    let clip = moving(grey(192, 128), 4, 0.0);
    for block_size in [4, 8, 16, 32] {
        for precision in [Precision::Whole, Precision::Half, Precision::Quarter] {
            let settings = search(|settings| {
                settings.frames = 2;
                settings.block_size = block_size;
                settings.overlap = block_size / 2;
                settings.precision = precision;
            });
            let motion = clip.clone().find_motion(&settings).expect("valid");
            for offset in [-2, -1, 1] {
                let mut settings = CompensateSettings::default();
                settings.offset = offset;
                let made = clip.clone().compensate(&motion, &settings).expect("valid");
                let found = distance(&render(&made, 2), &render(&clip, 2), 0, 40);
                assert!(
                    found < 1.0,
                    "{block_size}, {precision:?}, {offset}: {found}"
                );
            }
        }
    }
}

/// Chroma has half as many samples, and one more if the first plane's are odd.
#[test]
fn colours_move_with_the_picture() {
    for layout in [
        PlaneLayout::Yuv420,
        PlaneLayout::Yuv422,
        PlaneLayout::Yuv444,
    ] {
        for (width, height) in [(192, 128), (191, 127), (192, 127), (191, 128)] {
            let clip = moving(
                FrameShape::new(SampleFormat::U8, layout, width, height),
                2,
                0.0,
            );
            let motion = clip.clone().find_motion(&SearchSettings::default());
            let motion = motion.expect("valid");
            let made = clip
                .clone()
                .compensate(&motion, &CompensateSettings::default());
            let made = made.expect("valid");
            for plane in 0..3 {
                let found = distance(&render(&made, 1), &render(&clip, 1), plane, 20);
                assert!(
                    found < 1.0,
                    "{layout:?}, {width} by {height}, {plane}: {found}"
                );
            }
            revontulet_testkit::check_gpu(&made, 1.0);
        }
    }
}

#[test]
fn settings_choose_planes_blocks_and_frames() {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Yuv420, 64, 48);
    let info = ClipInfo::try_new(shape, 13).expect("a valid clip");
    let paint = |at: Position| {
        let (x, y) = (at.x as isize, at.y as isize);
        spots(x, y) + 12.0 * random(x, y, at.frame as isize)
    };
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    let settings = search(|settings| settings.frames = 6);
    let motion = clip.clone().find_motion(&settings).expect("valid");
    let own = render(&clip, 6);
    let mut settings = DegrainSettings::default();
    settings.strength = [0.0, 400.0, 300.0];
    let made = clip.clone().degrain(&motion, &settings).expect("valid");
    revontulet_testkit::check_gpu(&made, 1.0);
    let made = render(&made, 6);
    assert_eq!(distance(&made, &own, 0, 0), 0.0);
    assert!(distance(&made, &own, 1, 0) > 0.0);

    for most_difference in [0.0, 1.0] {
        let mut settings = CompensateSettings::default();
        settings.most_difference = most_difference;
        let made = clip.clone().compensate(&motion, &settings).expect("valid");
        assert_eq!(distance(&render(&made, 6), &own, 0, 0), 0.0);
        revontulet_testkit::check_gpu(&made, 0.0);
    }

    // Each further frame changes the result, if it is wanted.
    let mut before = own;
    for frames in 1..=6 {
        let mut settings = DegrainSettings::default();
        settings.frames = frames;
        let made = clip.clone().degrain(&motion, &settings).expect("valid");
        let made = render(&made, 6);
        assert!(distance(&made, &before, 0, 0) > 0.0, "{frames}");
        let known = search(|settings| settings.frames = frames);
        let known = clip.clone().find_motion(&known).expect("valid");
        let same = clip.clone().degrain(&known, &DegrainSettings::default());
        assert_eq!(
            distance(&render(&same.expect("valid"), 6), &made, 0, 0),
            0.0
        );
        before = made;
    }
}

#[test]
fn frames_keep_what_they_state() {
    let mut stated = FrameProperties::default();
    stated.timestamp = Some(Rational::new(7, 25));
    stated.duration = Some(Rational::new(1, 25));
    stated.field_order = FieldOrder::Progressive;
    let info = ClipInfo::try_new(grey(32, 32), 2).expect("a valid clip");
    let paint = |at: Position| (at.x + at.frame) as f32;
    let clip = revontulet_testkit::painted_clip(info, stated.clone(), paint);
    let motion = clip
        .clone()
        .find_motion(&SearchSettings::default())
        .expect("valid");
    let cleaned = clip.clone().degrain(&motion, &DegrainSettings::default());
    let moved = clip.compensate(&motion, &CompensateSettings::default());
    for made in [cleaned.expect("valid"), moved.expect("valid")] {
        for n in 0..2 {
            assert_eq!(render(&made, n).properties(), &stated);
        }
        revontulet_testkit::check_gpu(&made, 1.0);
    }
}

/// One bad sample must not stop anything, nor spread.
#[test]
fn a_float_that_is_no_number_stays_alone() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 32, 32);
    let info = ClipInfo::try_new(shape, 2).expect("a valid clip");
    let paint = |at: Position| {
        if (at.frame, at.x, at.y) == (0, 9, 9) {
            f32::NAN
        } else {
            0.5
        }
    };
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    let motion = clip
        .clone()
        .find_motion(&SearchSettings::default())
        .expect("valid");
    let mut settings = DegrainSettings::default();
    settings.limit = 100.0;
    let made = clip.degrain(&motion, &settings).expect("valid");
    for n in 0..2 {
        let frame = render(&made, n);
        let bad = frame.rows::<f32>(0).expect("floats").flatten();
        assert!(
            bad.filter(|sample| !sample.is_finite()).count() <= 1,
            "frame {n}"
        );
    }
}

#[test]
fn noise_goes_and_the_picture_stays() {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Yuv420, 192, 128);
    let clean = moving(shape, 7, 0.0);
    let noisy = moving(shape, 7, 12.0);
    let settings = search(|settings| settings.frames = 3);
    let motion = noisy.clone().find_motion(&settings).expect("valid");
    let made = noisy.clone().degrain(&motion, &DegrainSettings::default());
    let made = render(&made.expect("valid"), 3);
    let (clean, noisy) = (render(&clean, 3), render(&noisy, 3));
    for plane in 0..3 {
        let (before, after) = (
            distance(&noisy, &clean, plane, 24),
            distance(&made, &clean, plane, 24),
        );
        assert!(after < before / 3.0, "plane {plane}: {before} to {after}");
    }
}

#[test]
fn the_gpu_finds_and_moves_as_the_cpu_does() {
    let cases = [
        (SampleFormat::U8, PlaneLayout::Yuv420, 8, 4),
        (SampleFormat::U10, PlaneLayout::Yuv422, 16, 6),
        (SampleFormat::U16, PlaneLayout::Yuv444, 4, 2),
        (SampleFormat::F32, PlaneLayout::Yuv420, 8, 0),
        (SampleFormat::U12, PlaneLayout::Grey, 32, 16),
    ];
    for (sample, layout, block_size, overlap) in cases {
        for precision in [Precision::Whole, Precision::Half, Precision::Quarter] {
            let clip = moving(FrameShape::new(sample, layout, 86, 58), 3, 12.0);
            let settings = search(|settings| {
                settings.block_size = block_size;
                settings.overlap = overlap;
                settings.precision = precision;
            });
            let motion = clip.clone().find_motion(&settings).expect("valid");
            let tolerance = if sample == SampleFormat::F32 {
                1e-5
            } else {
                1.0
            };
            let mut settings = DegrainSettings::default();
            settings.strength = [400.0, 300.0, 300.0];
            let made = clip.clone().degrain(&motion, &settings).expect("valid");
            revontulet_testkit::check_gpu(&made, tolerance);
            settings.limit = 2.0;
            let made = clip.clone().degrain(&motion, &settings).expect("valid");
            revontulet_testkit::check_gpu(&made, tolerance);
            let made = clip.compensate(&motion, &CompensateSettings::default());
            revontulet_testkit::check_gpu(&made.expect("valid"), tolerance);
        }
    }
}

#[test]
fn another_scene_changes_nothing() {
    let shape = grey(64, 48);
    let info = ClipInfo::try_new(shape, 2).expect("a valid clip");
    let paint = |at: Position| spots(at.x as isize, at.y as isize + 5000 * at.frame as isize);
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    let settings = search(|settings| settings.scene_difference = 200);
    let motion = clip.clone().find_motion(&settings).expect("valid");
    let mut settings = DegrainSettings::default();
    settings.strength = [16_320.0; 3];
    let made = clip.clone().degrain(&motion, &settings).expect("valid");
    assert_eq!(distance(&render(&made, 1), &render(&clip, 1), 0, 0), 0.0);
    revontulet_testkit::check_gpu(&made, 0.0);
}

#[test]
fn what_cannot_be_done_is_refused() {
    let clip = moving(grey(32, 32), 2, 0.0);
    let changes: [(&str, Change); 6] = [
        ("frames", |settings| settings.frames = 7),
        ("block_size", |settings| settings.block_size = 12),
        ("overlap", |settings| settings.overlap = 6),
        ("smoothness", |settings| settings.smoothness = 257),
        ("scene_difference", |settings| {
            settings.scene_difference = 16_385
        }),
        ("scene_share", |settings| settings.scene_share = f32::NAN),
    ];
    for (name, change) in changes {
        let error = clip.clone().find_motion(&search(change));
        let error = error.expect_err(name).to_string();
        assert!(error.contains(name), "{error}");
    }
    let motion = clip
        .clone()
        .find_motion(&SearchSettings::default())
        .expect("valid");
    let other = moving(grey(32, 30), 2, 0.0);
    let error = other.degrain(&motion, &DegrainSettings::default());
    assert!(
        error
            .expect_err("another size")
            .to_string()
            .contains("32 by 30")
    );
    for offset in [0, 2] {
        let mut settings = CompensateSettings::default();
        settings.offset = offset;
        let error = clip.clone().compensate(&motion, &settings);
        assert!(
            error
                .expect_err("no such frame")
                .to_string()
                .contains("offset")
        );
    }
    let longer = moving(grey(32, 32), 3, 0.0);
    let error = longer.degrain(&motion, &DegrainSettings::default());
    assert!(
        error
            .expect_err("another length")
            .to_string()
            .contains("3 of 32")
    );
    let changes: [(&str, DegrainChange); 5] = [
        ("strength", |settings| settings.strength[2] = -1.0),
        ("strength", |settings| settings.strength[0] = 16_385.0),
        ("limit", |settings| settings.limit = 256.0),
        ("limit", |settings| settings.limit = f32::NAN),
        ("frames", |settings| settings.frames = 0),
    ];
    for (name, change) in changes {
        let mut settings = DegrainSettings::default();
        change(&mut settings);
        let error = clip.clone().degrain(&motion, &settings).expect_err(name);
        assert!(error.to_string().contains(name), "{error}");
    }
    let mut settings = CompensateSettings::default();
    settings.most_difference = f32::NAN;
    let error = clip.compensate(&motion, &settings).expect_err("no number");
    assert!(error.to_string().contains("most_difference"), "{error}");
    let rgb = moving(
        FrameShape::new(SampleFormat::U8, PlaneLayout::Rgb, 32, 32),
        2,
        0.0,
    );
    let error = rgb.clone().find_motion(&SearchSettings::default());
    assert!(error.expect_err("RGB").to_string().contains("RGB"));
    let made = rgb
        .degrain(&motion, &DegrainSettings::default())
        .expect("valid");
    revontulet_testkit::check_gpu(&made, 1.0);

    let mut properties = FrameProperties::default();
    properties.field_order = FieldOrder::TopFirst;
    let info = ClipInfo::try_new(grey(32, 32), 2).expect("a valid clip");
    let clip = revontulet_testkit::painted_clip(info, properties, |_| 0.0);
    // The motion is that of a clip without fields.
    let made = clip
        .degrain(&motion, &DegrainSettings::default())
        .expect("valid");
    let error = revontulet_testkit::render_frame(&made, 0).expect_err("interlaced");
    assert!(error.to_string().contains("interlaced"), "{error}");
    revontulet_testkit::check_gpu_refuses(&made, 0, "interlaced");
}

/// The numbers are those of the original's formula: a block that differs by `d` counts
/// `(400^2 - d^2) / (400^2 + d^2)`, and the block itself counts 1.
#[test]
fn blocks_count_less_the_more_they_differ() {
    let shape = FrameShape::new(SampleFormat::U16, PlaneLayout::Grey, 40, 24);
    let info = ClipInfo::try_new(shape, 3).expect("a valid clip");
    // 4 steps of 8-bit video apart, so a sum of 256.
    let paint = |at: Position| if at.frame == 1 { 25_600.0 } else { 26_624.0 };
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    let motion = clip.clone().find_motion(&SearchSettings::default());
    let motion = motion.expect("valid");
    let weight = 94_464.0 / 225_536.0;
    let middle = 25_600.0 + 1024.0 * 2.0 * weight / (1.0 + 2.0 * weight);
    let first = 26_624.0 - 1024.0 * weight / (1.0 + weight);
    for (limit, first, middle) in [(255.0, first, middle), (1.0, 26_368.0, 25_856.0)] {
        let mut settings = DegrainSettings::default();
        settings.limit = limit;
        // So small that nothing counts, and not so small that it counts as nothing.
        let mut tiny = settings.clone();
        tiny.strength = [1e-30; 3];
        let same = clip.clone().degrain(&motion, &tiny).expect("valid");
        revontulet_testkit::check_gpu(&same, 0.0);
        let first_sample = render(&same, 1)
            .rows::<u16>(0)
            .expect("16 bits")
            .next()
            .map(|row| row[0]);
        assert_eq!(first_sample, Some(25_600));
        let made = clip.clone().degrain(&motion, &settings).expect("valid");
        for (n, expected) in [(0, first), (1, middle)] {
            for row in render(&made, n).rows::<u16>(0).expect("16 bits") {
                for &found in row {
                    assert!(
                        (f32::from(found) - expected).abs() <= 1.0,
                        "{found}, {expected}"
                    );
                }
            }
        }
        revontulet_testkit::check_gpu(&made, 1.0);
    }
}

#[test]
fn the_limit_is_in_steps_of_8_bits_for_floats_too() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 24, 24);
    let info = ClipInfo::try_new(shape, 2).expect("a valid clip");
    let paint = |at: Position| if at.frame == 0 { 0.5 } else { 0.51 };
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    let motion = clip
        .clone()
        .find_motion(&SearchSettings::default())
        .expect("valid");
    let mut settings = DegrainSettings::default();
    settings.limit = 0.5;
    let made = clip.degrain(&motion, &settings).expect("valid");
    let frame = render(&made, 0);
    let mut samples = frame.rows::<f32>(0).expect("floats").flatten();
    assert!(samples.all(|&found| (found - 0.5 - 0.5 / 255.0).abs() < 1e-6));
    revontulet_testkit::check_gpu(&made, 1e-6);
}

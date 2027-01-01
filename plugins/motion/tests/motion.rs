//! The search for motion and the filters that follow it.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourRange;
use revontulet_api::FieldOrder;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Rational;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;
use revontulet_motion::CompensateSettings;
use revontulet_motion::DegrainSettings;
use revontulet_motion::InterpolateRate;
use revontulet_motion::InterpolateSettings;
use revontulet_motion::MotionBlurSettings;
use revontulet_motion::MotionExt;
use revontulet_motion::MotionMaskKind;
use revontulet_motion::MotionMaskSettings;
use revontulet_motion::MotionPrecision;
use revontulet_motion::MotionSearchSettings;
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

type Change = fn(&mut MotionSearchSettings);
type DegrainChange = fn(&mut DegrainSettings);
type Statement = fn(&mut FrameProperties);

fn search(change: impl FnOnce(&mut MotionSearchSettings)) -> MotionSearchSettings {
    let mut settings = MotionSearchSettings::default();
    change(&mut settings);
    settings
}

fn render(clip: &Clip, n: usize) -> Frame {
    revontulet_testkit::render_frame(clip, n).expect("it renders")
}

/// The mean squared difference of two frames, `edge` samples away from the edges.
fn distance(a: &Frame, b: &Frame, plane: usize, edge: usize) -> f32 {
    distance_of::<u8>(a, b, plane, edge)
}

fn distance_of<T: Sample + Into<f32>>(a: &Frame, b: &Frame, plane: usize, edge: usize) -> f32 {
    let (a, b) = (a.rows::<T>(plane), b.rows::<T>(plane));
    let rows: Vec<_> = a.expect("its type").zip(b.expect("its type")).collect();
    let (mut sum, mut count) = (0.0, 0.0);
    for (a, b) in &rows[edge..rows.len() - edge] {
        for (&a, &b) in a.iter().zip(*b).take(a.len() - edge).skip(edge) {
            sum += (a.into() - b.into()).powi(2);
            count += 1.0;
        }
    }
    sum / count
}

#[test]
fn an_earlier_frame_is_moved_to_its_place() {
    let clip = moving(grey(192, 128), 4, 0.0);
    for block_size in [4, 8, 16, 32] {
        for precision in [
            MotionPrecision::Whole,
            MotionPrecision::Half,
            MotionPrecision::Quarter,
        ] {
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
            let motion = clip.clone().find_motion(&MotionSearchSettings::default());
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
    settings.most_difference = [0.0, 400.0, 300.0];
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
        .find_motion(&MotionSearchSettings::default())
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
        .find_motion(&MotionSearchSettings::default())
        .expect("valid");
    let mut settings = DegrainSettings::default();
    settings.most_change = 100.0;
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
        for precision in [
            MotionPrecision::Whole,
            MotionPrecision::Half,
            MotionPrecision::Quarter,
        ] {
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
            settings.most_difference = [400.0, 300.0, 300.0];
            let made = clip.clone().degrain(&motion, &settings).expect("valid");
            revontulet_testkit::check_gpu(&made, tolerance);
            settings.most_change = 2.0;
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
    settings.most_difference = [16_320.0; 3];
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
        .find_motion(&MotionSearchSettings::default())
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
    let changes: [(&str, DegrainChange); 7] = [
        ("shares", |settings| settings.shares[5] = 101.0),
        ("shares", |settings| settings.shares[0] = f32::NAN),
        ("most_difference", |settings| {
            settings.most_difference[2] = -1.0
        }),
        ("most_difference", |settings| {
            settings.most_difference[0] = 16_385.0
        }),
        ("most_change", |settings| settings.most_change = 256.0),
        ("most_change", |settings| settings.most_change = f32::NAN),
        ("frames", |settings| settings.frames = 0),
    ];
    for (name, change) in changes {
        let mut settings = DegrainSettings::default();
        change(&mut settings);
        let error = clip.clone().degrain(&motion, &settings).expect_err(name);
        assert!(error.to_string().contains(name), "{error}");
    }
    let deeper = FrameShape::new(SampleFormat::U16, PlaneLayout::Grey, 32, 32);
    let coloured = FrameShape::new(SampleFormat::U8, PlaneLayout::Yuv444, 32, 32);
    for (shape, frames) in [
        (grey(32, 30), 2),
        (grey(32, 32), 3),
        (deeper, 2),
        (coloured, 2),
    ] {
        let around = moving(shape, frames, 0.0);
        let settings = DegrainSettings::default();
        let error = clip.clone().degrain_from(around, &motion, &settings);
        let error = error.expect_err("another shape").to_string();
        assert!(
            error.contains("degrain_from") && error.contains("around"),
            "{error}"
        );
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
    let error = rgb.clone().find_motion(&MotionSearchSettings::default());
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
    let motion = clip.clone().find_motion(&MotionSearchSettings::default());
    let motion = motion.expect("valid");
    let weight = 94_464.0 / 225_536.0;
    let middle = 25_600.0 + 1024.0 * 2.0 * weight / (1.0 + 2.0 * weight);
    let first = 26_624.0 - 1024.0 * weight / (1.0 + weight);
    for (limit, first, middle) in [(255.0, first, middle), (1.0, 26_368.0, 25_856.0)] {
        let mut settings = DegrainSettings::default();
        settings.most_change = limit;
        // So small that nothing counts, and not so small that it counts as nothing.
        let mut tiny = settings.clone();
        tiny.most_difference = [1e-30; 3];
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
fn frames_count_by_how_far_away_they_are() {
    let shape = FrameShape::new(SampleFormat::U16, PlaneLayout::Grey, 24, 24);
    let info = ClipInfo::try_new(shape, 5).expect("a valid clip");
    // Whole steps of 8-bit video, which differences are measured in.
    let steps = [126.0_f32, 133.0, 130.0, 131.0, 128.0];
    let samples = steps.map(|step| step * 256.0);
    let paint = move |at: Position| samples[at.frame];
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    let motion = clip
        .clone()
        .find_motion(&search(|search| search.frames = 2));
    let motion = motion.expect("valid");
    let mut settings = DegrainSettings::default();
    settings.shares = [0.5, 2.0, 0.0, 0.0, 0.0, 0.0];
    let made = clip.degrain(&motion, &settings).expect("valid");
    let (mut sum, mut total) = (samples[2], 1.0);
    for (sample, share) in [
        (samples[0], 2.0),
        (samples[1], 0.5),
        (samples[3], 0.5),
        (samples[4], 2.0),
    ] {
        let part = ((sample - samples[2]) / 256.0 * 64.0 / 400.0).powi(2);
        let weight = share * (1.0 - part) / (1.0 + part);
        sum += weight * sample;
        total += weight;
    }
    let expected = sum / total;
    for row in render(&made, 2).rows::<u16>(0).expect("16 bits") {
        for &found in row {
            assert!(
                (f32::from(found) - expected).abs() <= 1.0,
                "{found}, {expected}"
            );
        }
    }
    revontulet_testkit::check_gpu(&made, 1.0);
}

/// How much a frame counts depends on the clip that was searched, and what it holds on the other.
#[test]
fn frames_around_can_come_from_another_clip() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 24, 24);
    let info = ClipInfo::try_new(shape, 3).expect("a valid clip");
    let flat = |samples: [f32; 3]| {
        let paint = move |at: Position| samples[at.frame];
        revontulet_testkit::painted_clip(info.clone(), FrameProperties::default(), paint)
    };
    let steps = [126.0, 128.0, 131.0];
    // The search tells 4096 numbers apart, which hold these exactly.
    let clip = flat(steps.map(|step| step / 256.0));
    let motion = clip.clone().find_motion(&MotionSearchSettings::default());
    // The one in the middle must not count.
    let around = flat([0.2, 100.0, 0.7]);
    let made = clip.degrain_from(around, &motion.expect("valid"), &DegrainSettings::default());
    let made = made.expect("valid");
    let (mut sum, mut total) = (128.0 / 256.0, 1.0);
    for (step, sample) in [(126.0_f32, 0.2), (131.0, 0.7)] {
        let part = ((step - 128.0) * 64.0 / 400.0).powi(2);
        let weight = (1.0 - part) / (1.0 + part);
        sum += weight * sample;
        total += weight;
    }
    let expected = sum / total;
    for &found in render(&made, 1).rows::<f32>(0).expect("floats").flatten() {
        assert!((found - expected).abs() < 1e-5, "{found}, {expected}");
    }
    revontulet_testkit::check_gpu(&made, 1e-5);
}

/// The search never sees them, so only this filter can leave them out.
#[test]
fn frames_around_that_do_not_go_together_do_not_count() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 24, 24);
    let info = ClipInfo::try_new(shape, 3).expect("a valid clip");
    let flat = |sample: f32, change: Statement| {
        let mut properties = FrameProperties::default();
        change(&mut properties);
        revontulet_testkit::painted_clip(info.clone(), properties, move |_| sample)
    };
    let clip = flat(0.5, |_| {});
    let motion = clip.clone().find_motion(&MotionSearchSettings::default());
    let motion = motion.expect("valid");
    let changes: [(f32, Statement); 3] = [
        (0.7, |_| {}),
        (0.5, |properties| {
            properties.field_order = FieldOrder::TopFirst
        }),
        (0.5, |properties| {
            properties.colour.range = ColourRange::Full
        }),
    ];
    for (expected, change) in changes {
        let around = flat(0.8, change);
        let made = clip
            .clone()
            .degrain_from(around, &motion, &DegrainSettings::default())
            .expect("valid");
        for &found in render(&made, 1).rows::<f32>(0).expect("floats").flatten() {
            assert!((found - expected).abs() < 1e-5, "{found}, not {expected}");
        }
        revontulet_testkit::check_gpu(&made, 1e-5);
    }
}

#[test]
fn another_clip_around_moves_with_the_picture() {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Yuv420, 64, 48);
    let clip = moving(shape, 3, 0.0);
    let motion = clip.clone().find_motion(&MotionSearchSettings::default());
    let motion = motion.expect("valid");
    let mut settings = DegrainSettings::default();
    settings.most_difference[2] = 0.0;
    let with = |around: Clip| {
        let made = clip.clone().degrain_from(around, &motion, &settings);
        let made = made.expect("valid");
        revontulet_testkit::check_gpu(&made, 1.0);
        render(&made, 1)
    };
    // Without noise, the frames around show the same as this one once they are moved.
    let changed = distance(&with(clip.clone()), &render(&clip, 1), 0, 12);
    let other = moving(shape, 3, 40.0);
    let noisy = with(other);
    let moved = distance(&noisy, &render(&clip, 1), 0, 12);
    assert!(changed < 1.0, "the clip itself changes by {changed}");
    // Noise of 40 steps has a variance of 133. The two frames count two thirds, as their mean.
    assert!((10.0..50.0).contains(&moved), "with noise it is {moved}");
    let untouched = distance(&noisy, &render(&clip, 1), 2, 0);
    assert_eq!(untouched, 0.0, "a plane without strength stays");
}

#[test]
fn the_limit_is_in_steps_of_8_bits_for_floats_too() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 24, 24);
    let info = ClipInfo::try_new(shape, 2).expect("a valid clip");
    let paint = |at: Position| if at.frame == 0 { 0.5 } else { 0.51 };
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    let motion = clip
        .clone()
        .find_motion(&MotionSearchSettings::default())
        .expect("valid");
    let mut settings = DegrainSettings::default();
    settings.most_change = 0.5;
    let made = clip.degrain(&motion, &settings).expect("valid");
    let frame = render(&made, 0);
    let mut samples = frame.rows::<f32>(0).expect("floats").flatten();
    assert!(samples.all(|&found| (found - 0.5 - 0.5 / 255.0).abs() < 1e-6));
    revontulet_testkit::check_gpu(&made, 1e-6);
}

fn at_rate(rate: InterpolateRate) -> InterpolateSettings {
    let mut settings = InterpolateSettings::default();
    settings.rate = rate;
    settings
}

/// The spots move by 12 and 8 samples from frame to frame, so the frame between is known.
#[test]
fn new_frames_show_what_is_between() {
    for (sample, layout, size) in [
        (SampleFormat::U8, PlaneLayout::Yuv420, (191, 127)),
        (SampleFormat::U8, PlaneLayout::Yuv422, (192, 128)),
    ] {
        let all = moving(FrameShape::new(sample, layout, size.0, size.1), 5, 0.0);
        let halves = InterpolateSettings::default();
        let fewer = at_rate(InterpolateRate::Times(Rational::new(1, 2)));
        let motion = all.clone().find_motion(&MotionSearchSettings::default());
        let clip = all
            .clone()
            .interpolate(&motion.expect("valid"), &fewer)
            .expect("valid");
        assert_eq!(clip.info().frame_count, 3);
        let motion = clip.clone().find_motion(&MotionSearchSettings::default());
        let made = clip
            .interpolate(&motion.expect("valid"), &halves)
            .expect("valid");
        assert_eq!(made.info().frame_count, 6);
        for n in 0..5 {
            for plane in 0..3 {
                let found = distance(&render(&made, n), &render(&all, n), plane, 20);
                assert!(found < 1.0, "{layout:?}, frame {n}, plane {plane}: {found}");
            }
        }
        // Nothing comes after the last one.
        assert_eq!(distance(&render(&made, 5), &render(&made, 4), 0, 0), 0.0);
        revontulet_testkit::check_gpu(&made, 1.0);
    }
}

#[test]
fn the_gpu_makes_the_same_new_frames() {
    let cases = [
        (SampleFormat::U16, PlaneLayout::Yuv444, 4, 2, (5, 2)),
        (SampleFormat::F32, PlaneLayout::Yuv420, 8, 0, (3, 1)),
        (SampleFormat::U10, PlaneLayout::Grey, 32, 16, (4, 3)),
        (SampleFormat::U12, PlaneLayout::Yuv422, 16, 6, (2, 3)),
    ];
    for (sample, layout, block_size, overlap, times) in cases {
        let clip = moving(FrameShape::new(sample, layout, 86, 58), 3, 12.0);
        let settings = search(|settings| {
            settings.block_size = block_size;
            settings.overlap = overlap;
            settings.precision = MotionPrecision::Quarter;
        });
        let motion = clip.clone().find_motion(&settings).expect("valid");
        let settings = at_rate(InterpolateRate::Times(Rational::new(times.0, times.1)));
        let made = clip.interpolate(&motion, &settings).expect("valid");
        let tolerance = if sample == SampleFormat::F32 {
            1e-5
        } else {
            1.0
        };
        revontulet_testkit::check_gpu(&made, tolerance);
    }
}

#[test]
fn between_scenes_the_nearer_frame_is_shown() {
    let info = ClipInfo::try_new(grey(64, 48), 2).expect("a valid clip");
    let paint = |at: Position| spots(at.x as isize, at.y as isize + 5000 * at.frame as isize);
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    let settings = search(|settings| settings.scene_difference = 200);
    let motion = clip.clone().find_motion(&settings).expect("valid");
    let settings = at_rate(InterpolateRate::Times(Rational::new(4, 1)));
    let made = clip.clone().interpolate(&motion, &settings).expect("valid");
    for (n, shown) in [0, 0, 0, 1, 1, 1, 1, 1].into_iter().enumerate() {
        assert_eq!(
            distance(&render(&made, n), &render(&clip, shown), 0, 0),
            0.0,
            "{n}"
        );
    }
    revontulet_testkit::check_gpu(&made, 0.0);
}

#[test]
fn new_frames_know_their_time() {
    let mut info = ClipInfo::try_new(grey(32, 32), 3).expect("a valid clip");
    info.frame_rate = Some(Rational::new(24, 1));
    let mut stated = FrameProperties::default();
    stated.timestamp = Some(Rational::new(1, 2));
    stated.duration = Some(Rational::new(1, 24));
    let clip = revontulet_testkit::painted_clip(info, stated, |at| at.frame as f32);
    let motion = clip
        .clone()
        .find_motion(&MotionSearchSettings::default())
        .expect("valid");
    let sixty = InterpolateRate::Exactly(Rational::new(60, 1));
    let made = clip
        .clone()
        .interpolate(&motion, &at_rate(sixty))
        .expect("valid");
    assert_eq!(made.info().frame_rate, Some(Rational::new(60, 1)));
    assert_eq!(made.info().frame_count, 8);
    assert_eq!(
        render(&made, 1).properties().duration,
        Some(Rational::new(1, 60))
    );
    revontulet_testkit::check_gpu(&made, 1.0);

    for wrong in [
        InterpolateRate::Times(Rational::new(0, 1)),
        InterpolateRate::Times(Rational::new(-2, 1)),
        InterpolateRate::Times(Rational::new(1, 0)),
        InterpolateRate::Times(Rational::new(101, 1)),
        InterpolateRate::Exactly(Rational::new(2401, 1)),
    ] {
        let error = clip.clone().interpolate(&motion, &at_rate(wrong));
        assert!(
            error
                .expect_err("a wrong rate")
                .to_string()
                .contains("rate"),
            "{wrong:?}"
        );
    }
    let unknown = moving(grey(32, 32), 3, 0.0);
    let error = unknown.interpolate(&motion, &at_rate(sixty));
    assert!(
        error
            .expect_err("no rate")
            .to_string()
            .contains("no constant frame rate")
    );
    let rgb = moving(
        FrameShape::new(SampleFormat::U8, PlaneLayout::Rgb, 32, 32),
        3,
        0.0,
    );
    let error = rgb.interpolate(&motion, &InterpolateSettings::default());
    assert!(error.expect_err("RGB").to_string().contains("RGB"));
}

/// Both halves are equally bright, and swap their colours.
#[test]
fn colours_do_not_mix_with_others() {
    for (layout, sample) in [
        (PlaneLayout::Yuv420, SampleFormat::U8),
        (PlaneLayout::Yuv422, SampleFormat::U10),
        (PlaneLayout::Yuv444, SampleFormat::F32),
    ] {
        let most = sample.max_value().map_or(1.0, f32::from);
        let shape = FrameShape::new(sample, layout, 64, 48);
        let info = ClipInfo::try_new(shape, 3).expect("a valid clip");
        let colour = move |right: usize, n: usize| if right >= 32 && n != 1 { 0.7 } else { 0.4 };
        let across = if layout == PlaneLayout::Yuv444 { 1 } else { 2 };
        let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), move |at| {
            let level = if at.plane == 2 {
                colour(at.x * across, at.frame)
            } else {
                0.5
            };
            // The colours of floats have 0 in the middle.
            let is_around_zero = sample == SampleFormat::F32 && at.plane > 0;
            most * if is_around_zero { level - 0.5 } else { level }
        });
        for precision in [MotionPrecision::Whole, MotionPrecision::Quarter] {
            let settings = search(|settings| settings.precision = precision);
            let motion = clip.clone().find_motion(&settings).expect("valid");
            let clean = clip
                .clone()
                .degrain(&motion, &DegrainSettings::default())
                .expect("valid");
            let (made, own) = (render(&clean, 1), render(&clip, 1));
            let distance = match sample {
                SampleFormat::U8 => distance_of::<u8>(&made, &own, 2, 0),
                SampleFormat::F32 => distance_of::<f32>(&made, &own, 2, 0),
                _ => distance_of::<u16>(&made, &own, 2, 0),
            };
            assert_eq!(distance, 0.0, "{layout:?}");
            revontulet_testkit::check_gpu(&clean, if most == 1.0 { 1e-6 } else { 0.0 });
        }
    }
}

/// The curve between samples goes beyond them at hard edges, but 10 bits end at 1023.
#[test]
fn samples_stay_within_their_bits() {
    let info = ClipInfo::try_new(
        FrameShape::new(SampleFormat::U10, PlaneLayout::Grey, 96, 64),
        2,
    );
    let paint = |at: Position| {
        // Half samples from frame to frame.
        let place = (2 * at.x + at.frame) / 2 + at.y / 7;
        if place % 13 < 6 { 1023.0 } else { 0.0 }
    };
    let info = info.expect("a valid clip");
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    let settings = search(|settings| settings.precision = MotionPrecision::Quarter);
    let motion = clip.clone().find_motion(&settings).expect("valid");
    let made = clip.interpolate(
        &motion,
        &at_rate(InterpolateRate::Times(Rational::new(4, 1))),
    );
    let made = made.expect("valid");
    for n in 0..4 {
        let frame = render(&made, n);
        let most = frame.rows::<u16>(0).expect("16 bits").flatten().max();
        assert_eq!(most, Some(&1023), "{n}");
    }
}

fn mask(kind: MotionMaskKind, change: impl FnOnce(&mut MotionMaskSettings)) -> MotionMaskSettings {
    let mut settings = MotionMaskSettings::default();
    settings.kind = kind;
    change(&mut settings);
    settings
}

/// The mean of a mask away from the edges, from 0 to 1.
fn brightness(frame: &Frame, edge: usize) -> f32 {
    let rows: Vec<_> = frame.rows::<u8>(0).expect("8 bits").collect();
    let rows = rows[edge..rows.len() - edge].iter();
    let inner = rows.flat_map(|row| &row[edge..row.len() - edge]);
    let (count, sum) = inner.fold((0.0, 0.0), |(count, sum), &sample| {
        (count + 1.0, sum + f32::from(sample))
    });
    sum / count / 255.0
}

#[test]
fn a_mask_shows_how_far_things_move() {
    let clip = moving(grey(192, 128), 3, 0.0);
    let motion = clip
        .clone()
        .find_motion(&MotionSearchSettings::default())
        .expect("valid");
    let length = (RIGHT as f32).hypot(DOWN as f32);
    for (settings, expected) in [
        (mask(MotionMaskKind::Length(2.0 * length), |_| {}), 0.5),
        (mask(MotionMaskKind::Length(0.5 * length), |_| {}), 1.0),
        (
            mask(MotionMaskKind::Length(2.0 * length), |settings| {
                settings.gamma = 2.0
            }),
            0.25,
        ),
        (mask(MotionMaskKind::Difference(1000.0), |_| {}), 0.0),
        (mask(MotionMaskKind::Covered(1.0), |_| {}), 0.0),
        (mask(MotionMaskKind::OtherScene, |_| {}), 0.0),
    ] {
        let made = clip.clone().motion_mask(&motion, &settings).expect("valid");
        let found = brightness(&render(&made, 1), 40);
        assert!((found - expected).abs() < 0.01, "{settings:?}: {found}");
        // There is no frame before the first one.
        let missing = if settings.kind == MotionMaskKind::OtherScene {
            1.0
        } else {
            0.0
        };
        assert_eq!(brightness(&render(&made, 0), 0), missing);
        revontulet_testkit::check_gpu(&made, 1.0);
    }
    let settings = mask(MotionMaskKind::Length(1.0), |settings| {
        settings.other_scene = 0.4
    });
    let made = clip.motion_mask(&motion, &settings).expect("valid");
    assert_eq!(brightness(&render(&made, 0), 0), 0.4);
}

/// The right half moves over the left one, or away from it.
#[test]
fn a_mask_shows_what_gets_covered() {
    let halves = |way: isize| {
        let info = ClipInfo::try_new(grey(192, 128), 3).expect("a valid clip");
        revontulet_testkit::painted_clip(info, FrameProperties::default(), move |at| {
            let (x, y, frame) = (at.x as isize, at.y as isize, at.frame as isize);
            let is_right = x >= 96 + way * 8 * frame;
            spots(
                if is_right {
                    x - way * 8 * frame
                } else {
                    x + 5000
                },
                y,
            )
        })
    };
    // Back in time, what moves away comes closer.
    for (way, offset, expected) in [(-1, 1, true), (1, 1, false), (-1, -1, false), (1, -1, true)] {
        let clip = halves(way);
        let motion = clip
            .clone()
            .find_motion(&MotionSearchSettings::default())
            .expect("valid");
        let settings = mask(MotionMaskKind::Covered(1.0), |settings| {
            settings.offset = offset
        });
        let made = clip.motion_mask(&motion, &settings).expect("valid");
        let frame = render(&made, 1);
        let row = frame.rows::<u8>(0).expect("8 bits").nth(64).expect("a row");
        let border = (96 + way * 8) as usize;
        let most = row[border - 16..border + 16].iter().max().expect("samples");
        assert_eq!(*most > 200, expected, "{way}, {offset}: {most}");
        assert_eq!(row[20..60].iter().max(), Some(&0));
        revontulet_testkit::check_gpu(&made, 1.0);
    }
}

#[test]
fn the_gpu_makes_the_same_masks_and_blur() {
    let cases = [
        (SampleFormat::U16, PlaneLayout::Yuv444, 4, 2),
        (SampleFormat::F32, PlaneLayout::Yuv420, 8, 0),
        (SampleFormat::U10, PlaneLayout::Grey, 32, 16),
        (SampleFormat::U12, PlaneLayout::Yuv422, 16, 6),
        (SampleFormat::U8, PlaneLayout::Yuv420, 8, 4),
    ];
    for (sample, layout, block_size, overlap) in cases {
        let clip = moving(FrameShape::new(sample, layout, 87, 59), 3, 12.0);
        let settings = search(|settings| {
            settings.block_size = block_size;
            settings.overlap = overlap;
        });
        let motion = clip.clone().find_motion(&settings).expect("valid");
        let step = sample
            .max_value()
            .map_or(1e-5, |most| (f32::from(most) + 1.0) / 256.0);
        for kind in [
            MotionMaskKind::Length(20.0),
            MotionMaskKind::Difference(900.0),
            MotionMaskKind::Covered(1.25),
        ] {
            let settings = mask(kind, |settings| settings.gamma = 0.7);
            let made = clip.clone().motion_mask(&motion, &settings).expect("valid");
            // A power is less exact on GPUs.
            revontulet_testkit::check_gpu(&made, step.max(1e-4));
        }
        for (shutter, step) in [(0.5, 1.0), (2.0, 0.25), (1.3, 3.0)] {
            let mut settings = MotionBlurSettings::default();
            settings.shutter = shutter;
            settings.step = step;
            let made = clip.clone().motion_blur(&motion, &settings).expect("valid");
            let tolerance = if sample == SampleFormat::F32 {
                1e-5
            } else {
                1.0
            };
            revontulet_testkit::check_gpu(&made, tolerance);
        }
    }
}

/// Stripes that move by 8 samples. An open shutter shows the mean along those.
#[test]
fn blur_is_the_mean_along_the_way() {
    let info = ClipInfo::try_new(
        FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 192, 96),
        3,
    );
    let info = info.expect("a valid clip");
    let paint = |x: f32, y: f32| 0.5 + 0.3 * (x * 0.11).sin() + 0.1 * (y * 0.2 + x * 0.013).cos();
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), move |at| {
        paint(at.x as f32 - 8.0 * at.frame as f32, at.y as f32)
    });
    let motion = clip
        .clone()
        .find_motion(&MotionSearchSettings::default())
        .expect("valid");
    for (shutter, ways) in [(1.0, 4), (0.5, 2), (2.0, 8)] {
        let mut settings = MotionBlurSettings::default();
        settings.shutter = shutter;
        let made = clip.clone().motion_blur(&motion, &settings).expect("valid");
        let frame = render(&made, 1);
        for (y, row) in frame
            .rows::<f32>(0)
            .expect("floats")
            .enumerate()
            .skip(30)
            .take(36)
        {
            for (x, found) in row.iter().enumerate().skip(40).take(110) {
                let reads = (-ways..=ways).map(|at| paint((x as i32 - 8 + at) as f32, y as f32));
                let expected = reads.sum::<f32>() / (2 * ways + 1) as f32;
                assert!(
                    (found - expected).abs() < 0.004,
                    "{shutter}, {x}, {y}: {found}, {expected}"
                );
            }
        }
        // Without a frame on both sides it stays as it is.
        assert_eq!(
            distance_of::<f32>(&render(&made, 0), &render(&clip, 0), 0, 0),
            0.0
        );
        assert_eq!(
            distance_of::<f32>(&render(&made, 2), &render(&clip, 2), 0, 0),
            0.0
        );
    }
    let mut settings = MotionBlurSettings::default();
    settings.shutter = 0.0;
    let made = clip.clone().motion_blur(&motion, &settings).expect("valid");
    assert_eq!(
        distance_of::<f32>(&render(&made, 1), &render(&clip, 1), 0, 0),
        0.0
    );
}

#[test]
fn masks_and_blur_refuse_what_they_cannot_do() {
    let clip = moving(grey(64, 48), 2, 0.0);
    let motion = clip
        .clone()
        .find_motion(&MotionSearchSettings::default())
        .expect("valid");
    for (settings, part) in [
        (mask(MotionMaskKind::Length(0.0), |_| {}), "kind"),
        (mask(MotionMaskKind::Covered(f32::NAN), |_| {}), "kind"),
        (
            mask(MotionMaskKind::OtherScene, |settings| settings.gamma = 0.0),
            "gamma",
        ),
        (
            mask(MotionMaskKind::OtherScene, |settings| {
                settings.other_scene = 1.1
            }),
            "other_scene",
        ),
        (
            mask(MotionMaskKind::OtherScene, |settings| settings.offset = 2),
            "offset",
        ),
    ] {
        let error = clip
            .clone()
            .motion_mask(&motion, &settings)
            .expect_err(part);
        assert!(error.to_string().contains(part), "{error}");
    }
    for (shutter, step, part) in [
        (2.1, 1.0, "shutter"),
        (-0.1, 1.0, "shutter"),
        (f32::NAN, 1.0, "shutter"),
        (0.5, 0.2, "step"),
        (0.5, 17.0, "step"),
    ] {
        let mut settings = MotionBlurSettings::default();
        settings.shutter = shutter;
        settings.step = step;
        let error = clip
            .clone()
            .motion_blur(&motion, &settings)
            .expect_err(part);
        assert!(error.to_string().contains(part), "{error}");
    }
    let other = moving(grey(66, 48), 2, 0.0);
    assert!(
        other
            .clone()
            .motion_mask(&motion, &MotionMaskSettings::default())
            .is_err()
    );
    assert!(
        other
            .motion_blur(&motion, &MotionBlurSettings::default())
            .is_err()
    );
}

/// A bright square moves to the right by 16 samples from frame to frame.
#[test]
fn things_blur_over_what_is_around_them() {
    let info = ClipInfo::try_new(grey(192, 128), 3).expect("a valid clip");
    let is_inside = |x: isize, y: isize| (64..112).contains(&x) && (40..88).contains(&y);
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), move |at| {
        let (x, y) = (at.x as isize, at.y as isize);
        let x_there = x - 16 * (at.frame as isize - 1);
        if is_inside(x_there, y) {
            170.0 + 0.3 * spots(x_there, y)
        } else {
            0.3 * spots(x + 5000, y)
        }
    });
    let motion = clip
        .clone()
        .find_motion(&MotionSearchSettings::default())
        .expect("valid");
    let mut settings = MotionBlurSettings::default();
    settings.shutter = 1.0;
    let made = clip.motion_blur(&motion, &settings).expect("valid");
    let frame = render(&made, 1);
    let mean = |left: usize| {
        let rows = frame.rows::<u8>(0).expect("8 bits").skip(56).take(16);
        let samples = rows.flat_map(|row| &row[left..left + 4]);
        samples.map(|&sample| f32::from(sample)).sum::<f32>() / 64.0
    };
    // While the shutter is open, the square goes from 8 samples before its place to 8 after.
    let (dark, bright) = (mean(20), mean(86));
    for (left, share) in [
        (48, 0.0),
        (58, 0.25),
        (66, 0.75),
        (106, 0.75),
        (114, 0.25),
        (124, 0.0),
    ] {
        let found = (mean(left) - dark) / (bright - dark);
        assert!((found - share).abs() < 0.15, "{left}: {found}, {share}");
    }
    revontulet_testkit::check_gpu(&made, 1.0);
}

/// Changes that do not make it worse show here. If one is on purpose, take the new numbers.
#[test]
fn masks_and_blur_stay_as_they_are() {
    let clip = moving(
        FrameShape::new(SampleFormat::U8, PlaneLayout::Yuv420, 87, 59),
        3,
        12.0,
    );
    let motion = clip
        .clone()
        .find_motion(&MotionSearchSettings::default())
        .expect("valid");
    let crc = |made: &Clip| {
        let frame = render(made, 1);
        let planes = 0..made.info().plane_count();
        let rows = planes.flat_map(|plane| frame.rows::<u8>(plane).expect("8 bits"));
        revontulet_testkit::crc_32(&rows.flatten().copied().collect::<Vec<u8>>())
    };
    let masks = [
        MotionMaskKind::Length(12.0),
        MotionMaskKind::Difference(700.0),
        MotionMaskKind::Covered(1.25),
    ];
    let mut found = Vec::new();
    for kind in masks {
        let settings = mask(kind, |_| {});
        found.push(crc(&clip
            .clone()
            .motion_mask(&motion, &settings)
            .expect("valid")));
    }
    let mut settings = MotionBlurSettings::default();
    settings.shutter = 1.5;
    found.push(crc(&clip.motion_blur(&motion, &settings).expect("valid")));
    assert_eq!(found, [0xa793_ec7c, 0x6760_6e3b, 0xd6a6_108f, 0x5f89_2bd1]);
}

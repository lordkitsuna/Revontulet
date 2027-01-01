//! `replace_repeated` and `undo_decimation`, on a picture that moves evenly.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Rational;
use revontulet_api::SampleFormat;
use revontulet_filters::FiltersExt;
use revontulet_filters::FramePick;
use revontulet_scripts::ReplaceRepeatedSettings;
use revontulet_scripts::ScriptsExt;
use revontulet_testkit::Position;

/// Another scene begins here.
const CUT: usize = 14;

/// A number from 0 to 1 that looks random.
fn random(x: i64, y: i64) -> f32 {
    let mut hash = (x * 374_761_393 + y * 668_265_263) as u32;
    hash = (hash ^ (hash >> 13)).wrapping_mul(1_274_126_177);
    ((hash ^ (hash >> 16)) & 0xffff) as f32 / 65_535.0
}

/// A smooth picture without a pattern, from 0 to 1. A pattern could have moved in many ways.
fn scene(x: f32, y: f32) -> f32 {
    let place = [x / 12.0, y / 12.0];
    let first = place.map(|at| at.floor() as i64);
    let soft = |at: f32| {
        let part = at - at.floor();
        part * part * (3.0 - 2.0 * part)
    };
    let [across, down] = place.map(soft);
    let row = |y| random(first[0], y) * (1.0 - across) + random(first[0] + 1, y) * across;
    row(first[1]) * (1.0 - down) + row(first[1] + 1) * down
}

/// It moves by 3 samples to the right and 2 down in each frame.
fn moving(sample: SampleFormat, frame_count: usize) -> Clip {
    let shape = FrameShape::new(sample, PlaneLayout::Yuv420, 160, 128);
    let mut info = ClipInfo::try_new(shape, frame_count).expect("a valid clip");
    info.frame_rate = Some(Rational::new(24, 1));
    let step = sample
        .max_value()
        .map_or(1.0 / 255.0, |most| (f32::from(most) + 1.0) / 256.0);
    let paint = move |at: Position| {
        let ratio = if at.plane == 0 { 1.0 } else { 2.0 };
        let x = at.x as f32 * ratio - 3.0 * at.frame as f32;
        let y = at.y as f32 * ratio - 2.0 * at.frame as f32;
        // Both scenes are as bright as each other.
        let x = if at.frame < CUT { x } else { x + 5000.0 };
        (60.0 + 120.0 * scene(x, y)) * step
    };
    revontulet_testkit::painted_clip(info, FrameProperties::default(), paint)
}

fn frames(clip: &Clip) -> Vec<Frame> {
    revontulet_testkit::render_all(clip).expect("it renders")
}

/// How much two frames differ on average away from the edges, where things come into view.
fn distance(first: &Frame, second: &Frame, plane: usize) -> f32 {
    const EDGE: usize = 10;
    let [first, second] = [first, second].map(|frame| {
        let rows = frame.rows::<u8>(plane).expect("8 bits");
        rows.map(<[u8]>::to_vec).collect::<Vec<_>>()
    });
    let mut differences = Vec::new();
    for (first, second) in first
        .iter()
        .zip(&second)
        .skip(EDGE)
        .take(first.len() - 2 * EDGE)
    {
        let pairs = first
            .iter()
            .zip(second)
            .skip(EDGE)
            .take(first.len() - 2 * EDGE);
        differences.extend(pairs.map(|(first, second)| f32::from(first.abs_diff(*second))));
    }
    differences.iter().sum::<f32>() / differences.len() as f32
}

/// The clip, but each of these frames shows the one before again.
fn repeating(truth: &Clip, repeated: &'static [usize]) -> Clip {
    let shown = |n: usize| {
        let good = (0..=n).rev().find(|n| !repeated.contains(n));
        good.expect("the first frame is good")
    };
    let made = truth
        .clone()
        .rearrange([], truth.info().frame_count, move |n| {
            FramePick::new(0, shown(n))
        });
    made.expect("valid")
}

/// Checks that these frames are as in the true clip, and all others as in the one that repeats.
fn check(repeated: &'static [usize], replaced: &[usize], settings: &ReplaceRepeatedSettings) {
    let truth = moving(SampleFormat::U8, 28);
    let stuttering = repeating(&truth, repeated);
    let made = stuttering.clone().replace_repeated(settings);
    let made = made.expect("valid");
    assert_eq!(made.info(), truth.info(), "the format and the rate");
    let [truth, source, frames] = [&truth, &stuttering, &made].map(frames);
    for (n, frame) in frames.iter().enumerate() {
        assert_eq!(
            frame.properties().timestamp,
            Rational::new(n as i64, 24).reduced(),
            "{n}"
        );
        if !replaced.contains(&n) {
            let difference = revontulet_testkit::first_difference(frame, &source[n]);
            assert_eq!(difference, None, "{n}");
            continue;
        }
        for plane in 0..3 {
            let before = distance(&source[n], &truth[n], plane);
            let after = distance(frame, &truth[n], plane);
            assert!(
                before > 5.0 && after < 1.0,
                "{n}, {plane}: {before}, {after}"
            );
        }
    }
}

#[test]
fn repeated_frames_are_made_anew() {
    let settings = ReplaceRepeatedSettings::default();
    check(&[1, 4, 5, 8, 9, 10], &[1, 4, 5, 8, 9, 10], &settings);
    // Before another scene, and at the end.
    check(&[3, 12, 13, 16, 26, 27], &[3, 16], &settings);
    check(&[15, 16, 17, 18, 19], &[15, 16, 17, 18, 19], &settings);
}

#[test]
fn a_picture_that_stands_still_stays() {
    let mut settings = ReplaceRepeatedSettings::default();
    check(&[15, 16, 17, 18, 19, 20, 23], &[23], &settings);
    settings.most_frames = 2;
    check(&[3, 6, 7, 9, 10, 11], &[3, 6, 7], &settings);
}

#[test]
fn the_threshold_is_in_steps_of_8_bit_video() {
    let shape = FrameShape::new(SampleFormat::U10, PlaneLayout::Grey, 64, 64);
    let info = ClipInfo::try_new(shape, 9).expect("a valid clip");
    // It moves in frames 1, 3, 5 and so on, and changes by a quarter of a step in the others.
    let paint = |at: Position| {
        let moved = at.x as f32 + 2.0 * at.frame.div_ceil(2) as f32;
        (200.0 + 480.0 * scene(moved, at.y as f32)).round() + (at.frame % 2) as f32
    };
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    let source = frames(&clip);
    for (threshold, is_changed) in [(0.24, false), (0.26, true)] {
        let mut settings = ReplaceRepeatedSettings::default();
        settings.threshold = threshold;
        let made = clip.clone().replace_repeated(&settings).expect("valid");
        let made = frames(&made);
        let changed =
            |n: usize| revontulet_testkit::first_difference(&made[n], &source[n]).is_some();
        assert_eq!([2, 4, 6].map(changed), [is_changed; 3], "{threshold}");
        assert_eq!([0, 1, 3, 5, 7].map(changed), [false; 5], "{threshold}");
    }
}

#[test]
fn lost_frames_come_back() {
    let truth = moving(SampleFormat::U8, 13).set_frame_rate(Rational::new(24, 1));
    let truth = truth.expect("valid");
    // One of 4 is lost, first frame `lost`.
    for (lost, offset, made_frames) in [
        (2, 2, &[2, 6, 10][..]),
        (3, 0, &[3, 7, 11]),
        (1, 1, &[1, 5, 9]),
    ] {
        let left: Vec<usize> = (0..13)
            .filter(|&n| n < lost || (n - lost) % 4 != 0)
            .collect();
        let count = left.len();
        let shorter = truth
            .clone()
            .rearrange([], count, move |n| FramePick::new(0, left[n]));
        let shorter = shorter.and_then(|clip| clip.set_frame_rate(Rational::new(18, 1)));
        let made = shorter.and_then(|clip| clip.undo_decimation(4, offset));
        let made = made.expect("valid");
        assert_eq!(made.info().frame_count, 13, "{offset}");
        assert_eq!(made.info().frame_rate, Some(Rational::new(24, 1)));
        let truth = frames(&truth);
        for (n, frame) in frames(&made).iter().enumerate() {
            let time = Rational::new(n as i64, 24).reduced();
            assert_eq!(frame.properties().timestamp, time, "{offset}, {n}");
            if made_frames.contains(&n) {
                let difference = distance(frame, &truth[n], 0);
                assert!(difference < 1.0, "{offset}, {n}: {difference}");
            } else {
                let difference = revontulet_testkit::first_difference(frame, &truth[n]);
                assert_eq!(difference, None, "{offset}, {n}");
            }
        }
    }
}

#[test]
fn the_gpu_does_the_same() {
    for sample in [SampleFormat::U8, SampleFormat::U10, SampleFormat::F32] {
        let clip = repeating(&moving(sample, 18), &[2, 5, 6, 13, 17]);
        let made = clip
            .clone()
            .replace_repeated(&ReplaceRepeatedSettings::default());
        let tolerance = if sample == SampleFormat::F32 {
            0.01
        } else {
            1.0
        };
        revontulet_testkit::check_gpu(&made.expect("valid"), tolerance);
        let made = clip.undo_decimation(5, 1).expect("valid");
        revontulet_testkit::check_gpu(&made, tolerance);
    }
}

#[test]
fn short_clips_stay_or_are_repaired() {
    let settings = ReplaceRepeatedSettings::default();
    for count in 1..5 {
        let clip = repeating(&moving(SampleFormat::U8, count), &[1]);
        let made = clip.clone().replace_repeated(&settings).expect("valid");
        let (made, source) = (frames(&made), frames(&clip));
        for n in 0..count {
            let is_same = revontulet_testkit::first_difference(&made[n], &source[n]).is_none();
            assert_eq!(is_same, n != 1 || count < 3, "{count}, {n}");
        }
        let longer = clip.undo_decimation(5, 0).expect("valid");
        assert_eq!(frames(&longer).len(), count, "there is no gap yet");
    }
}

#[test]
fn what_cannot_be_done_is_refused() {
    let clip = moving(SampleFormat::U8, 6);
    let repeated = |clip: &Clip, threshold: f32, longest: usize| {
        let mut settings = ReplaceRepeatedSettings::default();
        (settings.threshold, settings.most_frames) = (threshold, longest);
        let error = clip.clone().replace_repeated(&settings);
        error.expect_err("it cannot be done").to_string()
    };
    assert!(repeated(&clip, -1.0, 5).contains("invalid threshold"));
    assert!(repeated(&clip, f32::NAN, 5).contains("invalid threshold"));
    assert!(repeated(&clip, 1.0, 0).contains("invalid most_frames"));
    assert!(repeated(&clip, 1.0, 6).contains("invalid most_frames"));
    let decimated = |clip: &Clip, cycle: usize, offset: usize| {
        let error = clip.clone().undo_decimation(cycle, offset);
        error.expect_err("it cannot be done").to_string()
    };
    assert!(decimated(&clip, 1, 0).contains("invalid cycle"));
    assert!(decimated(&clip, 1001, 0).contains("invalid cycle"));
    assert!(decimated(&clip, 5, 4).contains("invalid offset"));
    assert!(decimated(&clip, 5, usize::MAX).contains("invalid offset"));
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Rgb, 32, 32);
    let rgb = ClipInfo::try_new(shape, 6).expect("a valid clip");
    let rgb = revontulet_testkit::generated_clip(rgb);
    assert!(repeated(&rgb, 1.0, 5).contains("replace_repeated"));
    assert!(decimated(&rgb, 5, 1).contains("undo_decimation"));
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 32, 32);
    let uneven = ClipInfo::try_new(shape, 6).expect("a valid clip");
    let uneven = revontulet_testkit::generated_clip(uneven);
    assert!(decimated(&uneven, 5, 1).contains("no constant frame rate"));
}

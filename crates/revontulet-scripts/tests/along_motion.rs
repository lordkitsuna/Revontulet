//! `filter_along_motion`, on a noisy picture that moves.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourDescription;
use revontulet_api::ColourRange;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Rational;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::SampleRead;
use revontulet_motion::Motion;
use revontulet_motion::MotionExt;
use revontulet_motion::MotionSearchSettings;
use revontulet_scripts::ScriptsExt;
use revontulet_smooth::SmoothExt;
use revontulet_testkit::Position;

const FRAMES: usize = 10;

/// Where another scene starts in some clips.
const CUT: usize = 5;

/// A number from 0 to 1 that looks random.
fn random(x: i64, y: i64) -> f32 {
    let mut hash = (x * 374_761_393 + y * 668_265_263) as u32;
    hash = (hash ^ (hash >> 13)).wrapping_mul(1_274_126_177);
    ((hash ^ (hash >> 16)) & 0xffff) as f32 / 65_535.0
}

/// A smooth picture without a pattern, from 0 to 1.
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

/// It moves by 4 samples to the right in each frame. Noise changes samples by up to `noise` steps,
/// and each frame is lighter than the one before by `ramp`.
fn moving(layout: PlaneLayout, noise: f32, ramp: f32) -> Clip {
    painted(SampleFormat::U8, layout, move |at| {
        let place = [at.x, at.y + 200 * at.plane + 1000 * at.frame].map(|at| at as i64);
        let noise = noise * (2.0 * random(place[0], place[1]) - 1.0);
        moved_scene(at, 0.0) + ramp * at.frame as f32 + noise
    })
}

/// The same movement, with another scene from [`CUT`] on.
fn with_cut(ramp: f32) -> Clip {
    painted(SampleFormat::U8, PlaneLayout::Yuv420, move |at| {
        let start = if at.frame < CUT { 0.0 } else { 5000.0 };
        moved_scene(at, start) + ramp * at.frame as f32
    })
}

/// The scene from 50 to 180, which has moved by 4 samples in each frame.
fn moved_scene(at: Position, start: f32) -> f32 {
    let ratio = if at.plane == 0 { 1.0 } else { 2.0 };
    let x = at.x as f32 * ratio - 4.0 * at.frame as f32;
    50.0 + 130.0 * scene(start + x, at.y as f32 * ratio)
}

/// Its frames state different times, which do not start at 0.
fn painted(
    sample: SampleFormat,
    layout: PlaneLayout,
    paint: impl Fn(Position) -> f32 + Send + Sync + 'static,
) -> Clip {
    let shape = FrameShape::new(sample, layout, 128, 96);
    let mut info = ClipInfo::try_new(shape, FRAMES + 1).expect("a valid clip");
    info.frame_rate = Some(Rational::new(24, 1));
    let first = move |at: Position| {
        let frame = at.frame.saturating_sub(1);
        paint(Position { frame, ..at })
    };
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), first);
    // This gives each frame its time.
    let clip = clip.select_every(1, &[0]).expect("valid");
    clip.trim(1..).expect("valid")
}

fn motion(clip: &Clip, frames: usize) -> Motion {
    let mut search = MotionSearchSettings::default();
    (search.frames, search.block_size, search.overlap) = (frames, 16, 8);
    clip.clone().find_motion(&search).expect("valid")
}

fn frames(clip: &Clip) -> Vec<Frame> {
    revontulet_testkit::render_all(clip).expect("it renders")
}

/// How much brighter the first frame is on average, and how much they differ, away from the edges.
fn difference(first: &Frame, second: &Frame, plane: usize) -> [f32; 2] {
    const EDGE: usize = 14;
    let [first, second] = [first, second].map(|frame| {
        let rows = frame.rows::<u8>(plane).expect("8 bits");
        rows.map(<[u8]>::to_vec).collect::<Vec<_>>()
    });
    let mut all = Vec::new();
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
        all.extend(pairs.map(|(first, second)| f32::from(*first) - f32::from(*second)));
    }
    let count = all.len() as f32;
    let differing = all.iter().map(|difference| difference.abs());
    [
        all.iter().sum::<f32>() / count,
        differing.sum::<f32>() / count,
    ]
}

/// The filter shows another frame of the row, which has to look like the one in the middle.
#[test]
fn the_row_has_the_frames_around_in_their_order() {
    // The search would follow the light as well.
    let motion = motion(&with_cut(0.0), 2);
    let clip = with_cut(1.0);
    let source = frames(&clip);
    for offset in -2_isize..=2 {
        let made = clip.clone().filter_along_motion(&motion, 2, |row| {
            assert_eq!(row.info().frame_count, 5 * FRAMES, "five for each");
            let other = Formula::from(SampleRead::clip(0).later(offset));
            row.calculate([], &PlaneFormulas::all(other))
        });
        let made = made.expect("valid");
        assert_eq!(made.info(), clip.info(), "the format and the rate");
        for (n, frame) in frames(&made).iter().enumerate() {
            let stated = frame.properties();
            assert_eq!(stated, source[n].properties(), "{offset}, {n}");
            let other = n.checked_add_signed(offset).filter(|&other| other < FRAMES);
            // At the ends and next to the other scene, the frame stands in itself.
            let is_there = other.is_some_and(|other| (other < CUT) == (n < CUT));
            let expected = if is_there { offset as f32 } else { 0.0 };
            for plane in 0..3 {
                let [lighter, off] = difference(frame, &source[n], plane);
                assert!(
                    (lighter - expected).abs() < 0.3,
                    "{offset}, {n}, {plane}: {lighter}"
                );
                assert!(
                    (off - expected.abs()).abs() < 0.3,
                    "{offset}, {n}, {plane}: {off}"
                );
            }
        }
    }
}

#[test]
fn a_filter_that_does_nothing_changes_nothing() {
    let clip = moving(PlaneLayout::Yuv420, 8.0, 0.0);
    let made = clip.clone().filter_along_motion(&motion(&clip, 1), 1, Ok);
    let made = frames(&made.expect("valid"));
    for (n, (made, source)) in made.iter().zip(&frames(&clip)).enumerate() {
        assert_eq!(
            revontulet_testkit::first_difference(made, source),
            None,
            "{n}"
        );
    }
}

#[test]
fn other_formats_work_and_keep_what_frames_state() {
    let grey = motion(&moving(PlaneLayout::Grey, 0.0, 0.0), 1);
    let formats = [
        (SampleFormat::U10, PlaneLayout::Yuv444, 4.0),
        (SampleFormat::F32, PlaneLayout::Rgb, 1.0 / 255.0),
    ];
    for (sample, layout, scale) in formats {
        // All planes are of one size, so they move alike.
        let clip = painted(sample, layout, move |at| {
            scale * (moved_scene(Position { plane: 0, ..at }, 0.0) + 20.0 * at.plane as f32)
        });
        let source = frames(&clip);
        let made = clip.filter_along_motion(&grey, 1, |row| {
            let mut other = ColourDescription::default();
            other.range = ColourRange::Full;
            Ok(row.temporal_median(1)?.set_colour(other))
        });
        let made = made.expect("valid");
        for (made, source) in frames(&made).iter().zip(&source) {
            assert_eq!(made.properties(), source.properties(), "{layout:?}");
        }
        revontulet_testkit::check_gpu(&made, 1.0);
    }
}

#[test]
fn noise_filters_do_more_along_the_motion() {
    let clip = moving(PlaneLayout::Grey, 8.0, 0.0);
    let truth = frames(&moving(PlaneLayout::Grey, 0.0, 0.0));
    let median = |row: Clip| row.temporal_median(1);
    let plain = median(clip.clone()).expect("valid");
    let made = clip
        .clone()
        .filter_along_motion(&motion(&clip, 1), 1, median);
    let made = made.expect("valid");
    let off = |clip: &Clip| {
        let frames = frames(clip);
        let all = (1..FRAMES - 1).map(|n| difference(&frames[n], &truth[n], 0)[1]);
        all.sum::<f32>() / (FRAMES - 2) as f32
    };
    let [noisy, plain, along] = [&clip, &plain, &made].map(off);
    assert!(
        along < 0.8 * noisy && along < 0.8 * plain,
        "{noisy}, {plain}, {along}"
    );
    revontulet_testkit::check_gpu(&made, 1.0);
}

#[test]
fn what_cannot_be_done_is_refused() {
    let clip = moving(PlaneLayout::Grey, 0.0, 0.0);
    let known = motion(&clip, 2);
    let refused = |clip: &Clip, frames: usize, filter: fn(Clip) -> Result<Clip>, part: &str| {
        let error = clip.clone().filter_along_motion(&known, frames, filter);
        let error = error.expect_err("it cannot be done").to_string();
        assert!(error.contains(part), "{error}");
    };
    refused(&clip, 0, Ok, "filter_along_motion: invalid frames");
    refused(&clip, 3, Ok, "from 1 to 2");
    refused(
        &clip,
        1,
        |row| row.trim(1..),
        "filter_along_motion: invalid filter",
    );
    refused(
        &clip,
        1,
        |row| row.crop(2.., ..),
        "filter_along_motion: invalid filter",
    );
    refused(&clip, 1, |row| row.temporal_median(99), "temporal_median");
    let shorter = clip.trim(1..).expect("valid");
    refused(&shorter, 1, Ok, "motion");
}

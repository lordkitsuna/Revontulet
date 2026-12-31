//! `pick_by`, with clips that must not be asked for more than they are shown.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::Inputs;
use revontulet_api::PlaneLayout;
use revontulet_api::Rational;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;

/// Which clip each frame is of.
const CHOSEN: [usize; 6] = [2, 0, 1, 1, 0, 2];

fn info(sample: SampleFormat, size: usize, frame_count: usize) -> ClipInfo {
    let shape = FrameShape::new(sample, PlaneLayout::Grey, size, size);
    ClipInfo::try_new(shape, frame_count).expect("a valid clip")
}

/// All its samples are `10 * seed + n`.
fn numbered(seed: usize, frame_count: usize) -> Clip {
    let paint = move |at: revontulet_testkit::Position| (10 * seed + at.frame) as f32;
    let mut stated = FrameProperties::default();
    stated.duration = Some(Rational::new(1 + seed as i64, 25));
    revontulet_testkit::painted_clip(info(SampleFormat::U8, 32, frame_count), stated, paint)
}

/// Its input, whose frames may only be asked for if they are of clip `seed`.
struct Watched {
    info: ClipInfo,
    seed: usize,
}

impl Filter for Watched {
    fn name(&self) -> &'static str {
        "watched"
    }

    fn output(&self) -> &ClipInfo {
        &self.info
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        // The first clip always makes its frame.
        assert!(
            [0, CHOSEN[n]].contains(&self.seed),
            "frame {n} is not shown"
        );
        requests.frame(0, n);
    }

    fn render(&self, n: usize, inputs: &Inputs, _: &RenderContext<'_>) -> Result<Frame> {
        Ok(inputs.get(0, n)?.clone())
    }
}

fn watched(seed: usize) -> Clip {
    let clip = numbered(seed, CHOSEN.len());
    let info = clip.info().clone();
    Clip::from_filter(vec![clip], Watched { info, seed })
}

/// Its first sample says `number(n)`, in samples of the format, and the others something else.
fn choice(sample: SampleFormat, number: fn(usize) -> f32) -> Clip {
    let paint = move |at: revontulet_testkit::Position| {
        let is_first = (at.x, at.y) == (0, 0);
        if is_first { number(at.frame) } else { 1.0 }
    };
    let info = info(sample, 32, CHOSEN.len());
    revontulet_testkit::painted_clip(info, FrameProperties::default(), paint)
}

fn first_sample(frame: &Frame) -> usize {
    let mut rows = frame.rows::<u8>(0).expect("8 bits");
    rows.next().expect("a row")[0].into()
}

#[test]
fn only_the_chosen_clip_makes_its_frame() {
    let choices = [
        choice(SampleFormat::U8, |n| CHOSEN[n] as f32),
        choice(SampleFormat::U10, |n| CHOSEN[n] as f32 * 4.0 + 1.0),
        choice(SampleFormat::U16, |n| CHOSEN[n] as f32 * 256.0 + 100.0),
        choice(SampleFormat::F32, |n| {
            (CHOSEN[n] as f32 + [0.4, -0.4][n % 2]) / 255.0
        }),
    ];
    for (at, choice) in choices.into_iter().enumerate() {
        let made = watched(0).pick_by([watched(1), watched(2)], choice);
        let frames = revontulet_testkit::render_all(&made.expect("they fit"));
        for (n, frame) in frames.expect("all are there").iter().enumerate() {
            assert_eq!(first_sample(frame), 10 * CHOSEN[n] + n, "{at}, {n}");
            let duration = Rational::new(1 + CHOSEN[n] as i64, 25);
            assert_eq!(frame.properties().duration, Some(duration), "{at}, {n}");
        }
    }
}

/// The filters around it work there. The engine renders this, and does not ask for more either.
#[test]
fn it_can_stand_between_filters_on_the_gpu() {
    let brighter = |clip: Clip| {
        let made = clip.calculate([], &PlaneFormulas::all(Formula::clip(0) + 100.0));
        made.expect("valid")
    };
    let choice = choice(SampleFormat::U8, |n| CHOSEN[n] as f32).crop(0..1, 0..1);
    let doubled = Formula::clip(0) * 2.0 - Formula::clip(0);
    let choice = choice.and_then(|choice| choice.calculate([], &PlaneFormulas::all(doubled)));
    let others = [watched(1), watched(2)].map(brighter);
    let made = brighter(watched(0)).pick_by(others, choice.expect("valid"));
    let made = brighter(made.expect("they fit"));
    let frames = revontulet_testkit::render_all(&made).expect("all are there");
    let found: Vec<_> = frames.iter().map(first_sample).collect();
    assert_eq!(found, [220, 201, 212, 213, 204, 225]);
    revontulet_testkit::check_gpu(&made, 0.0);
}

#[test]
fn what_cannot_be_chosen_is_refused() {
    for (number, part) in [
        ((|_| 2.0 / 255.0) as fn(usize) -> f32, "it is 2 in frame 3"),
        (|_| -1.0 / 255.0, "it is -1 in frame 3"),
        (|_| f32::NAN, "it is NaN in frame 3"),
        (|_| f32::INFINITY, "it is inf in frame 3"),
    ] {
        let made = numbered(0, 6).pick_by([numbered(1, 6)], choice(SampleFormat::F32, number));
        let error = revontulet_testkit::render_frame(&made.expect("they fit"), 3);
        let error = error.expect_err("there is no such clip").to_string();
        assert!(error.contains(part) && error.contains("0 to 1"), "{error}");
    }
    let refused = |others: Vec<Clip>, choice: Clip, part: &str| {
        let error = numbered(0, 6).pick_by(others, choice);
        let error = error.expect_err("it does not fit").to_string();
        assert!(error.contains(part), "{error}");
    };
    refused(
        vec![numbered(1, 6), numbered(2, 5)],
        numbered(0, 6),
        "clip 2, counted from 0",
    );
    let larger = revontulet_testkit::generated_clip(info(SampleFormat::U8, 34, 6));
    refused(vec![larger], numbered(0, 6), "clip 1, counted from 0");
    refused(vec![], numbered(0, 5), "it has 5 frames");
    refused(
        vec![numbered(1, 6); 256],
        numbered(0, 6),
        "255 are the most",
    );
}

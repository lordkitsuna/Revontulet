//! The recipes of `docs/filters.md` that are more than one filter. They stand there word for word.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_filters::Blur;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_motion::CompensateSettings;
use revontulet_motion::MotionExt;
use revontulet_motion::SearchSettings;
use revontulet_testkit::Position;

const SIDE: usize = 64;

fn painted(paint: impl Fn(Position) -> f32 + Send + Sync + 'static) -> Clip {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, SIDE, SIDE);
    let info = ClipInfo::try_new(shape, 3).expect("a valid clip");
    let paint = move |at| paint(at) / 255.0;
    revontulet_testkit::painted_clip(info, FrameProperties::default(), paint)
}

/// Checks the samples of the middle frame that are 16 or more from the edges, in steps of 8 bits.
fn check(clip: &Clip, expected: impl Fn(Position) -> f32) {
    let frame = revontulet_testkit::render_frame(clip, 1).expect("it renders");
    for (y, row) in frame.rows::<f32>(0).expect("floats").enumerate() {
        for (x, &found) in row.iter().enumerate() {
            let is_inside = [x, y].iter().all(|place| (16..SIDE - 16).contains(place));
            let at = Position {
                frame: 1,
                plane: 0,
                x,
                y,
            };
            let (found, expected) = (found * 255.0, expected(at));
            let is_close = (found - expected).abs() < 0.1;
            assert!(!is_inside || is_close, "{x}, {y}: {found}, not {expected}");
        }
    }
    revontulet_testkit::check_gpu(clip, 0.0001);
}

fn with_detail_of(disc: Clip, stream: Clip) -> Result<Clip> {
    let soft = |clip: Clip| clip.blur(Blur::Gaussian(1.5), Blur::Gaussian(1.5));
    let detail = Formula::clip(1) - Formula::clip(2);
    let merged = PlaneFormulas::all(Formula::clip(0) + detail);
    soft(disc)?.calculate([stream.clone(), soft(stream)?], &merged)
}

#[test]
fn detail_comes_from_one_clip_and_the_rest_from_the_other() {
    let detail = |at: Position| {
        if (at.x + at.y).is_multiple_of(2) {
            10.0
        } else {
            -10.0
        }
    };
    let disc = painted(|_| 120.0);
    let stream = painted(move |at| 100.0 + detail(at));
    let made = with_detail_of(disc, stream).expect("valid settings");
    check(&made, |at| 120.0 + detail(at));
}

fn held_to_motion(source: Clip, filtered: Clip) -> Result<Clip> {
    let motion = source.clone().find_motion(&SearchSettings::default())?;
    let moved = |offset| {
        let mut settings = CompensateSettings::default();
        settings.offset = offset;
        source.clone().compensate(&motion, &settings)
    };
    let sources = [source.clone(), moved(-1)?, moved(1)?];
    let [now, before, after] = [1, 2, 3].map(Formula::clip);
    let least = now.min(before.clone()).min(after.clone());
    let most = now.max(before).max(after);
    filtered.calculate(
        sources,
        &PlaneFormulas::all(Formula::clip(0).clamp(least, most)),
    )
}

/// Where the picture only moves, all three frames show the same, so a filter cannot change it.
#[test]
fn a_filter_is_held_to_what_moves() {
    // Waves that do not repeat, as the search has to tell places apart. They move by 2 samples in
    // each frame.
    let picture = |at: Position| {
        let (x, y) = ((at.x + at.frame * 2) as f32, at.y as f32);
        let waves = [
            (x * 0.31).sin() * (y * 0.37).cos(),
            (x * 0.83 + y * 0.49).sin(),
            (x * 0.57 - y * 0.71).sin(),
            (x * x * 0.011 + y * 0.9).sin(),
        ];
        120.0 + waves.iter().sum::<f32>() * 20.0
    };
    let source = painted(picture);
    let filtered =
        painted(move |at| picture(at) + if at.x.is_multiple_of(3) { 30.0 } else { -9.0 });
    let made = held_to_motion(source, filtered).expect("valid settings");
    check(&made, picture);
}

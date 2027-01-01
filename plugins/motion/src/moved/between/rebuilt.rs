//! The filter that makes single frames anew.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::GpuFilter;
use revontulet_api::GpuInputs;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::PlaneLayout;
use revontulet_api::Rational;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;

use super::mixer::BetweenScenes;
use super::mixer::Mixer;
use super::mixer::Pair;
use super::mixer::Shown;
use super::place::Place;
use super::settings::RebuildReason;
use super::settings::RebuildSettings;
use crate::Motion;
use crate::frames;
use crate::search::settings::MOST_FRAMES;
use crate::times;

pub(super) const NAME: &str = "rebuild_frames";

/// The clip is the first input. Motion between frames that are farther and farther apart
/// follows, each forward and then back.
const CLIP: usize = 0;

/// Frames to make anew that follow each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Run {
    first: usize,
    /// The frame after the last one.
    end: usize,
}

/// Where a frame comes from.
enum Source {
    /// It stays as it is.
    Itself,
    /// There are only frames on one side, and this is the nearest.
    Other(usize),
    /// `after` is the frame after it.
    Between { place: Place, after: usize },
}

struct Rebuilt {
    info: ClipInfo,
    /// In order, with other frames between them.
    runs: Vec<Run>,
    /// How far apart the frames around runs are, each number once.
    distances: Vec<usize>,
    reason: RebuildReason,
    mixer: Mixer,
}

pub(crate) fn rebuild_frames(
    clip: Clip,
    motion: &Motion,
    settings: &RebuildSettings,
) -> Result<Clip> {
    motion.check(&clip, NAME, "motion")?;
    let info = clip.info().clone();
    if info.layout == PlaneLayout::Rgb {
        return Err(Error::invalid_argument(
            NAME,
            "clip",
            "it is RGB, but the search needs a plane for brightness",
        ));
    }
    let runs = runs(&settings.numbers, info.frame_count)?;
    let between = runs
        .iter()
        .filter(|run| run.first > 0 && run.end < info.frame_count);
    let mut distances: Vec<usize> = between.map(|run| run.end - run.first + 1).collect();
    distances.sort_unstable();
    distances.dedup();
    if let Some(&farthest) = distances.last()
        && farthest > motion.frames()
    {
        return Err(Error::invalid_argument(
            NAME,
            "motion",
            if farthest > MOST_FRAMES {
                format!(
                    "there are {} frames in a row to make, and {} are the most that motion can \
                     be known for",
                    farthest - 1,
                    MOST_FRAMES - 1
                )
            } else {
                format!(
                    "it is known for up to {} frames before and after, but has to be for \
                     {farthest}: search with `frames` set to that",
                    motion.frames()
                )
            },
        ));
    }
    let mut inputs = vec![clip];
    for &distance in &distances {
        let distance = distance.cast_signed();
        for offset in [distance, -distance] {
            inputs.push(motion.field(offset, NAME)?.vectors.clone());
        }
    }
    let between_scenes = match settings.reason {
        RebuildReason::Damaged => BetweenScenes::Nearer,
        RebuildReason::Repeated => BetweenScenes::Before,
    };
    let filter = Rebuilt {
        mixer: Mixer::new(&info, &motion.blocks, between_scenes),
        reason: settings.reason,
        info,
        runs,
        distances,
    };
    Ok(Clip::from_filter(inputs, filter))
}

fn runs(listed: &[usize], frame_count: usize) -> Result<Vec<Run>> {
    let invalid = |reason| Err(Error::invalid_argument(NAME, "numbers", reason));
    let mut listed = listed.to_vec();
    listed.sort_unstable();
    listed.dedup();
    if let Some(&last) = listed.last()
        && last >= frame_count
    {
        return invalid(format!(
            "{last} is among them, but the clip has {frame_count} frames, counted from 0"
        ));
    }
    if listed.len() == frame_count {
        return invalid("they are all frames of the clip, so there is none to go by".to_owned());
    }
    let mut runs: Vec<Run> = Vec::new();
    for frame in listed {
        match runs.last_mut() {
            Some(run) if run.end == frame => run.end += 1,
            _ => runs.push(Run {
                first: frame,
                end: frame + 1,
            }),
        }
    }
    Ok(runs)
}

impl Rebuilt {
    fn source(&self, n: usize) -> Source {
        let next = self.runs.partition_point(|run| run.end <= n);
        let Some(run) = self.runs.get(next).filter(|run| run.first <= n) else {
            return Source::Itself;
        };
        let has_two_sides = run.first > 0 && run.end < self.info.frame_count;
        if self.reason == RebuildReason::Repeated && !has_two_sides {
            return Source::Itself;
        }
        let Some(before) = run.first.checked_sub(1) else {
            return Source::Other(run.end);
        };
        if !has_two_sides {
            return Source::Other(before);
        }
        let place = Place {
            before,
            part: (n - before) as u64,
            whole: (run.end - before) as u64,
        };
        Source::Between {
            place,
            after: run.end,
        }
    }

    /// The inputs with the motion between two frames, forward and back.
    fn motion_inputs(&self, before: usize, after: usize) -> [usize; 2] {
        let nearer = |distance: &usize| *distance < after - before;
        let first = 1 + 2 * self.distances.partition_point(nearer);
        [first, first + 1]
    }

    /// How long a frame is shown.
    fn length(&self, properties: &FrameProperties) -> Option<Rational> {
        let from_rate = || times::divided(Rational::new(1, 1), self.info.frame_rate?);
        properties.duration.or_else(from_rate)
    }

    /// What frame `n` states if it shows frame `other`.
    fn of_other(&self, other: &FrameProperties, other_number: usize, n: usize) -> FrameProperties {
        let mut properties = other.clone();
        properties.picture_type = None;
        properties.timestamp = other.timestamp.and_then(|start| {
            let count = i64::try_from(n.abs_diff(other_number)).ok()?;
            let count = if n < other_number { -count } else { count };
            let length = times::multiplied(self.length(other)?, Rational::new(count, 1))?;
            times::sum(start, length)
        });
        properties
    }

    /// When a frame between two others is shown. If only one of them says when it is shown,
    /// the time is counted from that one.
    fn time_between(
        &self,
        before: &FrameProperties,
        after: &FrameProperties,
        place: Place,
    ) -> Option<Rational> {
        let count = |parts: u64| Some(Rational::new(i64::try_from(parts).ok()?, 1));
        let Some(start) = before.timestamp else {
            let back = count(place.whole - place.part)?;
            let length = times::multiplied(self.length(after)?, back)?;
            return times::difference(after.timestamp?, length);
        };
        let stated = after
            .timestamp
            .and_then(|after| times::time_until(after, start));
        let length =
            stated.or_else(|| times::multiplied(self.length(before)?, count(place.whole)?));
        place.time(start, length?)
    }

    /// What a frame between two others shows and states. It is shown as long as the frame
    /// before, also if those around it are farther apart than that.
    fn shown(&self, [before, after]: [&FrameProperties; 2], place: Place) -> Shown {
        let mut properties = before.clone();
        properties.picture_type = None;
        properties.timestamp = self.time_between(before, after, place);
        Shown::new(properties, after, place)
    }
}

/// What a frame that repeats another states if it is made anew. `None` if it has to stay, as the
/// samples of those around it mean something else.
fn of_repeated(own: &FrameProperties, around: [&FrameProperties; 2]) -> Option<FrameProperties> {
    let can_be_made = around.iter().all(|other| frames::can_be_mixed(other, own));
    let mut properties = own.clone();
    properties.picture_type = None;
    can_be_made.then_some(properties)
}

impl Filter for Rebuilt {
    fn name(&self) -> &'static str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.info
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        match self.source(n) {
            Source::Itself => requests.frame(CLIP, n),
            Source::Other(other) => requests.frame(CLIP, other),
            Source::Between { place, after } => {
                let [forward, back] = self.motion_inputs(place.before, after);
                if self.reason == RebuildReason::Repeated {
                    requests.frame(CLIP, n);
                }
                requests.frame(CLIP, place.before);
                requests.frame(CLIP, after);
                requests.frame(forward, place.before);
                requests.frame(back, after);
            }
        }
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let (place, after_number) = match self.source(n) {
            Source::Itself => return Ok(inputs.get(CLIP, n)?.clone()),
            Source::Other(number) => {
                let other = inputs.get(CLIP, number)?;
                let properties = self.of_other(other.properties(), number, n);
                return Ok(other.with_properties(properties));
            }
            Source::Between { place, after } => (place, after),
        };
        let before = inputs.get(CLIP, place.before)?;
        let after = inputs.get(CLIP, after_number)?;
        for frame in [before, after] {
            frames::refuse_interlaced(NAME, frame.properties())?;
        }
        let around = [before.properties(), after.properties()];
        let properties = match self.reason {
            RebuildReason::Repeated => {
                let own = inputs.get(CLIP, n)?;
                match of_repeated(own.properties(), around) {
                    Some(properties) => properties,
                    None => return Ok(own.clone()),
                }
            }
            RebuildReason::Damaged => match self.shown(around, place) {
                Shown::Before(properties) => return Ok(before.with_properties(properties)),
                Shown::After(properties) => return Ok(after.with_properties(properties)),
                Shown::Both(properties) => properties,
            },
        };
        let [forward, back] = self.motion_inputs(place.before, after_number);
        let pair = Pair {
            before,
            after,
            forward: inputs.get(forward, place.before)?,
            back: inputs.get(back, after_number)?,
        };
        self.mixer.render(&pair, place, properties, context)
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Rebuilt {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let (place, after_number) = match self.source(n) {
            Source::Itself => {
                let frame = inputs.get(CLIP, n)?;
                let properties = frame.properties().clone();
                return Ok(GpuWork::same(&frame, properties));
            }
            Source::Other(number) => {
                let other = inputs.get(CLIP, number)?;
                let properties = self.of_other(other.properties(), number, n);
                return Ok(GpuWork::same(&other, properties));
            }
            Source::Between { place, after } => (place, after),
        };
        let before = inputs.get(CLIP, place.before)?;
        let after = inputs.get(CLIP, after_number)?;
        for frame in [&before, &after] {
            frames::refuse_interlaced(NAME, frame.properties())?;
        }
        let around = [before.properties(), after.properties()];
        let properties = match self.reason {
            RebuildReason::Repeated => {
                let own = inputs.get(CLIP, n)?;
                match of_repeated(own.properties(), around) {
                    Some(properties) => properties,
                    None => return Ok(GpuWork::same(&own, own.properties().clone())),
                }
            }
            RebuildReason::Damaged => match self.shown(around, place) {
                Shown::Before(properties) => return Ok(GpuWork::same(&before, properties)),
                Shown::After(properties) => return Ok(GpuWork::same(&after, properties)),
                Shown::Both(properties) => properties,
            },
        };
        let [forward, back] = self.motion_inputs(place.before, after_number);
        let pair = Pair {
            before,
            after,
            forward: inputs.get(forward, place.before)?,
            back: inputs.get(back, after_number)?,
        };
        self.mixer.plan(&pair, place, properties)
    }
}

#[cfg(test)]
mod tests {
    use revontulet_api::ColourRange;
    use revontulet_api::FieldOrder;
    use revontulet_api::FrameShape;
    use revontulet_api::PictureType;
    use revontulet_api::SampleFormat;

    use super::*;
    use crate::MotionExt;
    use crate::MotionSearchSettings;
    use crate::joined;

    /// Its input, but some frames cannot be read.
    struct Damaged {
        info: ClipInfo,
        frames: Vec<usize>,
    }

    impl Filter for Damaged {
        fn name(&self) -> &'static str {
            "damaged"
        }

        fn output(&self) -> &ClipInfo {
            &self.info
        }

        fn request(&self, n: usize, requests: &mut Requests) {
            requests.frame(0, n);
        }

        fn render(&self, n: usize, inputs: &Inputs, _: &RenderContext<'_>) -> Result<Frame> {
            assert!(!self.frames.contains(&n), "frame {n} was read");
            Ok(inputs.get(0, n)?.clone())
        }
    }

    fn info(layout: PlaneLayout, frame_count: usize) -> ClipInfo {
        let shape = FrameShape::new(SampleFormat::U8, layout, 128, 96);
        ClipInfo::try_new(shape, frame_count).expect("a valid clip")
    }

    /// Waves that move by 4 samples to the right and 2 up in each frame. From frame `scene` on
    /// they are much lighter.
    fn moving(
        info: ClipInfo,
        scene: usize,
        changed: usize,
        change: fn(&mut FrameProperties),
    ) -> Clip {
        joined::painted_clip(info, changed, change, move |at| {
            let scale = if at.plane == 0 { 1.0 } else { 2.0 };
            let x = at.x as f32 * scale - 4.0 * at.frame as f32;
            let y = at.y as f32 * scale + 2.0 * at.frame as f32;
            let light = if at.frame >= scene { 190.0 } else { 60.0 };
            light + 25.0 * ((x * 0.21 + y * 0.05).sin() + (y * 0.17 - x * 0.08).cos())
        })
    }

    fn rebuilt(clip: Clip, frames: &[usize], reach: usize) -> Result<Clip> {
        made(clip, frames, reach, RebuildReason::Damaged)
    }

    fn made(clip: Clip, frames: &[usize], reach: usize, reason: RebuildReason) -> Result<Clip> {
        let search = MotionSearchSettings {
            frames: reach,
            ..MotionSearchSettings::default()
        };
        let motion = clip.clone().find_motion(&search)?;
        let frames = frames.to_vec();
        clip.rebuild_frames(
            &motion,
            &RebuildSettings {
                numbers: frames,
                reason,
            },
        )
    }

    fn rendered(clip: &Clip, n: usize) -> Frame {
        revontulet_testkit::render_frame(clip, n).expect("it renders")
    }

    /// The largest difference, without the borders, where things come into view.
    fn difference(one: &Frame, other: &Frame, plane: usize) -> u8 {
        let edge = if plane == 0 { 24 } else { 12 };
        let rows = |frame: &Frame| -> Vec<Vec<u8>> {
            let rows = frame.rows::<u8>(plane).expect("8 bits");
            rows.map(<[u8]>::to_vec).collect()
        };
        let (one, other) = (rows(one), rows(other));
        let inner = one.iter().zip(&other).skip(edge).take(one.len() - 2 * edge);
        let differences = inner.flat_map(|(one, other)| {
            let samples = one.iter().zip(other).skip(edge).take(one.len() - 2 * edge);
            samples.map(|(one, other)| one.abs_diff(*other))
        });
        differences.max().expect("some samples")
    }

    #[test]
    fn listed_frames_are_made_without_being_read() {
        let info = info(PlaneLayout::Yuv420, 12);
        let truth = moving(info.clone(), 99, 99, |_| {});
        let listed = [6, 0, 2, 5, 11, 7, 2];
        let damaged = Damaged {
            info,
            frames: listed.to_vec(),
        };
        let made = rebuilt(Clip::from_filter(vec![truth.clone()], damaged), &listed, 4);
        let made = made.expect("valid");
        for n in 0..12 {
            // At the ends there is only one side.
            let shown = match n {
                0 => 1,
                11 => 10,
                _ => n,
            };
            let expected = rendered(&truth, shown);
            let most = if [2, 5, 6, 7].contains(&n) { 3 } else { 0 };
            let frame = rendered(&made, n);
            for plane in 0..3 {
                let found = difference(&frame, &expected, plane);
                assert!(found <= most, "{n}, {plane}: {found}");
            }
        }
        revontulet_testkit::check_gpu(&made, 1.0);
    }

    #[test]
    fn frames_that_follow_each_other_are_one_run() {
        let run = |first, end| Run { first, end };
        let found = runs(&[7, 3, 0, 4, 3], 9).expect("valid");
        assert_eq!(found, [run(0, 1), run(3, 5), run(7, 8)]);
        assert_eq!(runs(&[], 9).expect("valid"), []);
    }

    /// The scene changes at frame 5.
    #[test]
    fn frames_between_scenes_show_the_nearer_one() {
        let clip = moving(info(PlaneLayout::Grey, 8), 5, 99, |_| {});
        for (listed, sources) in [
            (&[3, 4, 5][..], &[2, 2, 6][..]),
            (&[4], &[3]),
            (&[4, 5], &[3, 6]),
        ] {
            let made = rebuilt(clip.clone(), listed, 4).expect("valid");
            for (&n, &source) in listed.iter().zip(sources) {
                let found = difference(&rendered(&made, n), &rendered(&clip, source), 0);
                assert_eq!(found, 0, "{n} of {listed:?}");
            }
            revontulet_testkit::check_gpu(&made, 0.0);
        }
    }

    /// Frame 6 states another range.
    #[test]
    fn a_frame_states_what_its_samples_mean() {
        let clip = moving(info(PlaneLayout::Grey, 8), 99, 6, |stated| {
            stated.colour.range = ColourRange::Full;
        });
        let made = rebuilt(clip.clone(), &[3, 4, 5], 4).expect("valid");
        for (n, source) in [(3, 2), (4, 2), (5, 6)] {
            let (found, expected) = (rendered(&made, n), rendered(&clip, source));
            assert_eq!(difference(&found, &expected, 0), 0, "{n}");
            assert_eq!(found.properties().colour, expected.properties().colour);
        }
        revontulet_testkit::check_gpu(&made, 0.0);
    }

    /// Only frame 3 says when it is shown.
    #[test]
    fn made_frames_have_their_own_time() {
        let mut info = info(PlaneLayout::Grey, 9);
        info.frame_rate = Some(Rational::new(25, 1));
        let start: fn(&mut FrameProperties) = |stated| {
            stated.timestamp = Some(Rational::new(2, 1));
            stated.picture_type = Some(PictureType::Intra);
        };
        let longer: fn(&mut FrameProperties) = |stated| {
            stated.timestamp = Some(Rational::new(2, 1));
            stated.duration = Some(Rational::new(1, 10));
        };
        for (change, listed, n, expected) in [
            // Between, at the start and at the end.
            (start, &[4, 5][..], 4, Rational::new(51, 25)),
            (start, &[4, 5], 5, Rational::new(52, 25)),
            (start, &[0, 1, 2], 1, Rational::new(48, 25)),
            (start, &[4, 5, 6, 7, 8], 6, Rational::new(53, 25)),
            // The frame knows better than the clip how long it is shown.
            (longer, &[4, 5], 5, Rational::new(11, 5)),
            (longer, &[0, 1, 2], 0, Rational::new(17, 10)),
        ] {
            let made = rebuilt(moving(info.clone(), 99, 3, change), listed, 3).expect("valid");
            let frame = rendered(&made, n);
            assert_eq!(frame.properties().timestamp, Some(expected), "{listed:?}");
            assert_eq!(frame.properties().picture_type, None);
            assert_eq!(
                rendered(&made, 3).properties().timestamp,
                Some(Rational::new(2, 1))
            );
            revontulet_testkit::check_gpu(&made, 1.0);
        }
    }

    /// Both frames around say when they are shown, and that counts.
    #[test]
    fn a_made_frame_is_shown_between_those_around_it() {
        let clip = moving(info(PlaneLayout::Grey, 6), 99, 99, |_| {});
        let motion = clip.find_motion(&MotionSearchSettings::default());
        let info = info(PlaneLayout::Grey, 6);
        let filter = Rebuilt {
            mixer: Mixer::new(&info, &motion.expect("valid").blocks, BetweenScenes::Nearer),
            reason: RebuildReason::Damaged,
            info,
            runs: Vec::new(),
            distances: Vec::new(),
        };
        let mut before = FrameProperties::default();
        before.timestamp = Some(Rational::new(1, 1));
        before.duration = Some(Rational::new(1, 25));
        let mut after = before.clone();
        after.timestamp = Some(Rational::new(5, 2));
        let place = Place {
            before: 1,
            part: 1,
            whole: 3,
        };
        let Shown::Both(stated) = filter.shown([&before, &after], place) else {
            panic!("they go together");
        };
        assert_eq!(stated.timestamp, Some(Rational::new(3, 2)));
        assert_eq!(stated.duration, before.duration);
        let time = |before: &FrameProperties, after: &FrameProperties| {
            filter.time_between(before, after, place)
        };
        // Two steps before the later one.
        let silent = FrameProperties::default();
        after.duration = None;
        assert_eq!(time(&silent, &after), None, "nobody knows for how long");
        after.duration = Some(Rational::new(1, 4));
        assert_eq!(time(&silent, &after), Some(Rational::new(2, 1)));
        // The clock starts again.
        after.timestamp = Some(Rational::new(0, 1));
        assert_eq!(time(&before, &after), Some(Rational::new(26, 25)));
    }

    /// Frame 3 is shown for longer than the others, and the scene changes at frame 7.
    #[test]
    fn repeated_frames_keep_their_times_and_stay_between_scenes() {
        let clip = moving(info(PlaneLayout::Grey, 9), 7, 3, |stated| {
            stated.timestamp = Some(Rational::new(7, 1));
            stated.duration = Some(Rational::new(1, 3));
            stated.picture_type = Some(PictureType::Predicted);
        });
        let listed = [0, 2, 3, 5, 6, 8];
        let made = made(clip.clone(), &listed, 4, RebuildReason::Repeated).expect("valid");
        for n in 0..9 {
            let (found, own) = (rendered(&made, n), rendered(&clip, n));
            let is_made = [2, 3].contains(&n);
            assert_eq!(
                found.properties().timestamp,
                own.properties().timestamp,
                "{n}"
            );
            assert_eq!(
                found.properties().duration,
                own.properties().duration,
                "{n}"
            );
            if is_made {
                assert_eq!(found.properties().picture_type, None, "{n}");
            }
            // Between scenes the last good frame is shown, which a repeated one equals.
            let expected = if [5, 6].contains(&n) {
                rendered(&clip, 4)
            } else {
                own
            };
            let most = if is_made { 3 } else { 0 };
            let difference = difference(&found, &expected, 0);
            assert!(difference <= most, "{n}: {difference}");
        }
        revontulet_testkit::check_gpu(&made, 1.0);
    }

    /// Frame 5 states another range, so its samples cannot be mixed with others.
    #[test]
    fn repeated_frames_stay_if_colours_change() {
        let clip = moving(info(PlaneLayout::Grey, 9), 99, 5, |stated| {
            stated.colour.range = ColourRange::Full;
        });
        for listed in [4, 5, 6] {
            let made = made(clip.clone(), &[listed], 2, RebuildReason::Repeated).expect("valid");
            let (found, own) = (rendered(&made, listed), rendered(&clip, listed));
            let difference = revontulet_testkit::first_difference(&found, &own);
            assert_eq!(difference, None, "{listed}");
            revontulet_testkit::check_gpu(&made, 0.0);
        }
    }

    /// The longer run comes first.
    #[test]
    fn each_run_has_the_motion_of_its_length() {
        let truth = moving(info(PlaneLayout::Grey, 12), 99, 99, |_| {});
        let listed = [2, 3, 4, 7, 9];
        let made = rebuilt(truth.clone(), &listed, 4).expect("valid");
        for n in listed {
            let found = difference(&rendered(&made, n), &rendered(&truth, n), 0);
            assert!(found <= 3, "{n}: {found}");
        }
        revontulet_testkit::check_gpu(&made, 1.0);
    }

    #[test]
    fn interlaced_frames_are_refused_where_others_are_made_from_them() {
        let clip = moving(info(PlaneLayout::Grey, 8), 99, 3, |stated| {
            stated.field_order = FieldOrder::TopFirst;
        });
        // The motion can be of another clip, so the search has not refused it yet.
        let search = MotionSearchSettings {
            frames: 2,
            ..MotionSearchSettings::default()
        };
        let plain = moving(info(PlaneLayout::Grey, 8), 99, 99, |_| {});
        let motion = plain.find_motion(&search).expect("valid");
        let settings = RebuildSettings {
            numbers: vec![2, 4],
            ..RebuildSettings::default()
        };
        let made = clip.rebuild_frames(&motion, &settings);
        let made = made.expect("valid");
        for n in [2, 4] {
            let error = revontulet_testkit::render_frame(&made, n).expect_err("interlaced");
            assert!(error.to_string().contains(NAME), "{error}");
            revontulet_testkit::check_gpu_refuses(&made, n, NAME);
        }
        assert_eq!(
            rendered(&made, 3).properties().field_order,
            FieldOrder::TopFirst
        );
    }

    #[test]
    fn what_cannot_be_made_is_refused() {
        let clip = moving(info(PlaneLayout::Grey, 4), 99, 99, |_| {});
        for (listed, reach, reason) in [
            (&[4][..], 2, "4 is among them"),
            (&[0, 1, 2, 3], 2, "all frames"),
            (&[1], 1, "set to that"),
            (&[1, 2], 2, "has to be for 3"),
        ] {
            let error = rebuilt(clip.clone(), listed, reach).expect_err("not possible");
            assert!(error.to_string().contains(reason), "{error}");
        }
        let long = moving(info(PlaneLayout::Grey, 9), 99, 99, |_| {});
        let error = rebuilt(long, &[1, 2, 3, 4, 5, 6], 2).expect_err("too many in a row");
        assert!(error.to_string().contains("5 are the most"), "{error}");
        // At the ends no motion is needed.
        assert!(rebuilt(clip.clone(), &[0, 1, 3], 1).is_ok());
        let made = rebuilt(clip.clone(), &[], 1).expect("valid");
        revontulet_testkit::check_gpu(&made, 0.0);
        let motion = clip
            .find_motion(&MotionSearchSettings::default())
            .expect("valid");
        let other = |layout, frame_count| {
            let clip = revontulet_testkit::generated_clip(info(layout, frame_count));
            let error = clip.rebuild_frames(&motion, &RebuildSettings::default());
            error.expect_err("not possible").to_string()
        };
        assert!(other(PlaneLayout::Rgb, 4).contains("RGB"));
        assert!(other(PlaneLayout::Grey, 5).contains("5 of 128 by 96"));
    }
}

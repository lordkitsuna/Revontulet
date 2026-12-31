//! The filter that changes the frame rate.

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
use super::settings::InterpolateSettings;
use super::timing::Timing;
use crate::Motion;
use crate::frames;

pub(super) const NAME: &str = "interpolate";

/// The inputs.
const CLIP: usize = 0;
/// From each frame to the next.
const FORWARD: usize = 1;
/// From each frame to the one before.
const BACK: usize = 2;

struct Interpolated {
    info: ClipInfo,
    /// Of the input.
    frame_count: usize,
    frame_rate: Option<Rational>,
    timing: Timing,
    mixer: Mixer,
}

pub(crate) fn interpolate(
    clip: Clip,
    motion: &Motion,
    settings: &InterpolateSettings,
) -> Result<Clip> {
    motion.check(&clip, NAME, "motion")?;
    let mut info = clip.info().clone();
    if info.layout == PlaneLayout::Rgb {
        return Err(Error::InvalidArgument {
            filter: NAME,
            argument: "clip",
            reason: "it is RGB, but the search needs a plane for brightness".to_owned(),
        });
    }
    let timing = Timing::new(settings.times(info.frame_rate)?);
    let (frame_count, frame_rate) = (info.frame_count, info.frame_rate);
    info.frame_count = timing.count(frame_count).ok_or(Error::InvalidArgument {
        filter: NAME,
        argument: "rate",
        reason: "it gives more frames than can be counted".to_owned(),
    })?;
    info.frame_rate = info.frame_rate.and_then(|rate| timing.rate(rate));
    let [forward, back] = [1, -1].map(|offset| motion.field(offset, NAME));
    let inputs = vec![clip, forward?.vectors.clone(), back?.vectors.clone()];
    let filter = Interpolated {
        frame_count,
        frame_rate,
        timing,
        mixer: Mixer::new(&info, &motion.blocks, BetweenScenes::Nearer),
        info,
    };
    Ok(Clip::from_filter(inputs, filter))
}

impl Interpolated {
    /// The frame after a place, if one has to be made there.
    fn after(&self, place: Place) -> Option<usize> {
        let after = place.before + 1;
        (!place.is_at_frame() && after < self.frame_count).then_some(after)
    }

    /// What a new frame between two others shows and states.
    fn shown(&self, before: &FrameProperties, after: &FrameProperties, place: Place) -> Shown {
        let mut properties = before.clone();
        let timing = self.timing;
        timing.set_time(&mut properties, Some(after), place, self.frame_rate);
        Shown::new(properties, after, place)
    }
}

impl Filter for Interpolated {
    fn name(&self) -> &'static str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.info
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        let place = self.timing.place(n);
        requests.frame(CLIP, place.before);
        if let Some(after) = self.after(place) {
            requests.frame(CLIP, after);
            requests.frame(FORWARD, place.before);
            requests.frame(BACK, after);
        }
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let place = self.timing.place(n);
        let before = inputs.get(CLIP, place.before)?;
        frames::refuse_interlaced(NAME, before.properties())?;
        let Some(after_number) = self.after(place) else {
            let mut properties = before.properties().clone();
            self.timing
                .set_time(&mut properties, None, place, self.frame_rate);
            return Ok(before.with_properties(properties));
        };
        let after = inputs.get(CLIP, after_number)?;
        frames::refuse_interlaced(NAME, after.properties())?;
        let properties = match self.shown(before.properties(), after.properties(), place) {
            Shown::Before(properties) => return Ok(before.with_properties(properties)),
            Shown::After(properties) => return Ok(after.with_properties(properties)),
            Shown::Both(properties) => properties,
        };
        let pair = Pair {
            before,
            after,
            forward: inputs.get(FORWARD, place.before)?,
            back: inputs.get(BACK, after_number)?,
        };
        self.mixer.render(&pair, place, properties, context)
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Interpolated {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let place = self.timing.place(n);
        let before = inputs.get(CLIP, place.before)?;
        frames::refuse_interlaced(NAME, before.properties())?;
        let Some(after_number) = self.after(place) else {
            let mut properties = before.properties().clone();
            self.timing
                .set_time(&mut properties, None, place, self.frame_rate);
            return Ok(GpuWork::same(&before, properties));
        };
        let after = inputs.get(CLIP, after_number)?;
        frames::refuse_interlaced(NAME, after.properties())?;
        let properties = match self.shown(before.properties(), after.properties(), place) {
            Shown::Before(properties) => return Ok(GpuWork::same(&before, properties)),
            Shown::After(properties) => return Ok(GpuWork::same(&after, properties)),
            Shown::Both(properties) => properties,
        };
        let pair = Pair {
            before,
            after,
            forward: inputs.get(FORWARD, place.before)?,
            back: inputs.get(BACK, after_number)?,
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
    use revontulet_testkit::Position;

    use super::*;
    use crate::MotionExt;
    use crate::NewRate;
    use crate::SearchSettings;
    use crate::blocks::Blocks;
    use crate::motion::Field;
    use crate::motion::NOTHING_THERE;

    type State = fn(&mut FrameProperties);

    /// Shows the first frame of each of its clips.
    struct Joined {
        info: ClipInfo,
    }

    impl Filter for Joined {
        fn name(&self) -> &'static str {
            "joined"
        }

        fn output(&self) -> &ClipInfo {
            &self.info
        }

        fn request(&self, n: usize, requests: &mut Requests) {
            requests.frame(n, 0);
        }

        fn render(&self, n: usize, inputs: &Inputs, _: &RenderContext<'_>) -> Result<Frame> {
            Ok(inputs.get(n, 0)?.clone())
        }
    }

    /// Its input with another frame rate.
    struct Rated {
        info: ClipInfo,
    }

    impl Filter for Rated {
        fn name(&self) -> &'static str {
            "rated"
        }

        fn output(&self) -> &ClipInfo {
            &self.info
        }

        fn request(&self, n: usize, requests: &mut Requests) {
            requests.frame(0, n);
        }

        fn render(&self, n: usize, inputs: &Inputs, _: &RenderContext<'_>) -> Result<Frame> {
            Ok(inputs.get(0, n)?.clone())
        }
    }

    /// Two plain frames, of 10 and 200.
    fn two(states: [State; 2]) -> Clip {
        let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 32, 32);
        let mut info = ClipInfo::try_new(shape, 1).expect("a valid clip");
        let clips = [10.0, 200.0].into_iter().zip(states);
        let clips = clips.map(|(sample, state)| {
            let mut properties = FrameProperties::default();
            state(&mut properties);
            revontulet_testkit::painted_clip(info.clone(), properties, move |_| sample)
        });
        let clips = clips.collect();
        info.frame_count = 2;
        Clip::from_filter(clips, Joined { info })
    }

    fn times(times: i64) -> InterpolateSettings {
        InterpolateSettings {
            rate: NewRate::Times(Rational::new(times, 1)),
        }
    }

    /// Of a clip like those of `two`, without movement. The numbers are the differences to the
    /// next frame, and to the one before.
    fn motion(differences: [f32; 2]) -> Motion {
        let blocks = Blocks::new(8, 4, 32, 32);
        let format = SampleFormat::F32;
        let shape = FrameShape::new(format, PlaneLayout::Rgb, blocks.across, blocks.down);
        let info = ClipInfo::try_new(shape, 2).expect("a valid clip");
        let fields = [1, -1].into_iter().zip(differences);
        let fields = fields.map(|(offset, difference)| {
            let paint = move |at: Position| if at.plane == 2 { difference } else { 0.0 };
            let properties = FrameProperties::default();
            Field {
                offset,
                vectors: revontulet_testkit::painted_clip(info.clone(), properties, paint),
            }
        });
        Motion {
            fields: fields.collect(),
            blocks,
            width: 32,
            height: 32,
            frame_count: 2,
        }
    }

    fn rendered(clip: &Clip, n: usize) -> Frame {
        revontulet_testkit::render_frame(clip, n).expect("it renders")
    }

    fn first_sample(frame: &Frame) -> u8 {
        frame.rows::<u8>(0).expect("8 bits").next().expect("a row")[0]
    }

    #[test]
    fn a_frame_states_what_its_samples_mean() {
        let clip = two([
            |stated| stated.colour.range = ColourRange::Limited,
            |stated| stated.colour.range = ColourRange::Full,
        ]);
        let made = clip
            .interpolate(&motion([0.0; 2]), &times(4))
            .expect("valid");
        for n in 0..8 {
            let frame = rendered(&made, n);
            let range = frame.properties().colour.range;
            let expected = if n < 3 {
                (10, ColourRange::Limited)
            } else {
                (200, ColourRange::Full)
            };
            assert_eq!((first_sample(&frame), range), expected, "{n}");
        }
        revontulet_testkit::check_gpu(&made, 0.0);
    }

    /// The motion can be of another clip, so the search has not refused them yet.
    #[test]
    fn interlaced_frames_are_refused() {
        let plain: State = |_| {};
        let interlaced: State = |stated| stated.field_order = FieldOrder::TopFirst;
        for (states, old) in [([interlaced, plain], 0), ([plain, interlaced], 4)] {
            let clip = two(states);
            let made = clip
                .interpolate(&motion([0.0; 2]), &times(4))
                .expect("valid");
            let error = revontulet_testkit::render_frame(&made, 3).expect_err("interlaced");
            assert!(error.to_string().contains("interlaced"), "{error}");
            revontulet_testkit::check_gpu_refuses(&made, 3, "interlaced");
            // The old one, which would be shown as it is.
            assert!(revontulet_testkit::render_frame(&made, old).is_err());
            revontulet_testkit::check_gpu_refuses(&made, old, "interlaced");
        }
    }

    #[test]
    fn one_direction_is_enough_to_see_another_scene() {
        for (differences, expected) in [
            ([5.0, 5.0], [10, 58, 105, 153]),
            ([NOTHING_THERE, 5.0], [10, 10, 10, 200]),
            ([5.0, NOTHING_THERE], [10, 10, 10, 200]),
        ] {
            let clip = two([|_| {}, |_| {}]);
            let made = clip
                .interpolate(&motion(differences), &times(4))
                .expect("valid");
            for (n, expected) in expected.into_iter().enumerate() {
                assert!(
                    first_sample(&rendered(&made, n)).abs_diff(expected) <= 1,
                    "{n}"
                );
            }
            revontulet_testkit::check_gpu(&made, 1.0);
        }
    }

    #[test]
    fn made_frames_have_their_own_time() {
        let clip = two([
            |stated| {
                stated.timestamp = Some(Rational::new(1, 1));
                stated.duration = Some(Rational::new(1, 25));
                stated.picture_type = Some(PictureType::Intra);
            },
            |stated| stated.timestamp = Some(Rational::new(2, 1)),
        ]);
        let made = clip
            .interpolate(&motion([0.0; 2]), &times(2))
            .expect("valid");
        let old = rendered(&made, 0);
        assert_eq!(old.properties().timestamp, Some(Rational::new(1, 1)));
        assert_eq!(old.properties().picture_type, Some(PictureType::Intra));
        let new = rendered(&made, 1);
        assert_eq!(new.properties().timestamp, Some(Rational::new(3, 2)));
        assert_eq!(new.properties().duration, Some(Rational::new(1, 50)));
        assert_eq!(new.properties().picture_type, None);
        revontulet_testkit::check_gpu(&made, 1.0);
    }

    /// Its colours differ, so it is shown on its own.
    #[test]
    fn a_later_frame_gets_the_time_of_the_new_one() {
        let clip = two([
            |stated| {
                stated.timestamp = Some(Rational::new(1, 1));
                stated.duration = Some(Rational::new(1, 1));
            },
            |stated| {
                stated.timestamp = Some(Rational::new(2, 1));
                stated.duration = Some(Rational::new(5, 1));
                stated.picture_type = Some(PictureType::Intra);
                stated.colour.range = ColourRange::Full;
            },
        ]);
        let made = clip
            .interpolate(&motion([0.0; 2]), &times(4))
            .expect("valid");
        let frame = rendered(&made, 3);
        assert_eq!(first_sample(&frame), 200);
        let stated = frame.properties();
        assert_eq!(stated.timestamp, Some(Rational::new(7, 4)));
        assert_eq!(stated.duration, Some(Rational::new(1, 4)));
        assert_eq!(stated.picture_type, None);
        revontulet_testkit::check_gpu(&made, 0.0);
    }

    /// The first frame does not say how long it is shown, nor does the second say when.
    #[test]
    fn the_frame_rate_fills_in_for_missing_times() {
        let mut info = two([|_| {}, |_| {}]).info().clone();
        info.frame_rate = Some(Rational::new(25, 1));
        let start: State = |stated| stated.timestamp = Some(Rational::new(1, 1));
        for (states, n) in [([start, |_| {}], 1), ([|_| {}, start], 3)] {
            let inner = two(states);
            let clip = Clip::from_filter(vec![inner], Rated { info: info.clone() });
            let made = clip
                .interpolate(&motion([0.0; 2]), &times(2))
                .expect("valid");
            let frame = rendered(&made, n);
            let expected = Some(Rational::new(51, 50));
            assert_eq!(frame.properties().timestamp, expected, "{n}");
            assert_eq!(frame.properties().duration, None);
            revontulet_testkit::check_gpu(&made, 1.0);
        }
    }

    /// Every vector leaves more than a million between black and white.
    #[test]
    fn frames_that_differ_most_still_have_a_best_vector() {
        let blocks = Blocks::new(32, 0, 64, 64);
        let format = SampleFormat::F32;
        let shape = FrameShape::new(format, PlaneLayout::Rgb, blocks.across, blocks.down);
        let info = ClipInfo::try_new(shape, 2).expect("a valid clip");
        let fields = [1, -1].map(|offset| Field {
            offset,
            vectors: revontulet_testkit::painted_clip(
                info.clone(),
                FrameProperties::default(),
                |at| if at.plane == 0 { 40.0 } else { 0.0 },
            ),
        });
        let motion = Motion {
            fields: fields.into(),
            blocks,
            width: 64,
            height: 64,
            frame_count: 2,
        };
        // A dark frame with a slope, so that it shows whether it has moved.
        let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 64, 64);
        let info = ClipInfo::try_new(shape, 2).expect("a valid clip");
        let paint = |at: Position| {
            if at.frame == 1 {
                255.0
            } else {
                at.x as f32 / 2.0
            }
        };
        let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
        let made = clip.interpolate(&motion, &times(2)).expect("valid");
        revontulet_testkit::check_gpu(&made, 0.0);
    }

    #[test]
    fn the_motion_has_to_fit_the_clip() {
        let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 34, 32);
        let info = ClipInfo::try_new(shape, 2).expect("a valid clip");
        let clip = revontulet_testkit::generated_clip(info);
        let error = clip.interpolate(&motion([0.0; 2]), &times(2));
        assert!(
            error
                .expect_err("another size")
                .to_string()
                .contains("motion")
        );
    }

    #[test]
    fn a_hundred_times_is_the_most() {
        let clip = two([|_| {}, |_| {}]);
        let motion = clip.clone().find_motion(&SearchSettings::default());
        let motion = motion.expect("valid");
        let made = clip
            .clone()
            .interpolate(&motion, &times(100))
            .expect("valid");
        assert_eq!(made.info().frame_count, 200);
        assert!(clip.interpolate(&motion, &times(101)).is_err());
    }
}

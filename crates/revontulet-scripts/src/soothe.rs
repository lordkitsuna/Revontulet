//! Making sharpening calmer. After `soothe` of vs-jetpack (MIT), whose idea is Didée's.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Result;
use revontulet_filters::Blur;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::Read;

use crate::floats;
use crate::scene_starts;
use crate::sharpened_planes;

const NAME: &str = "soothe";

const MAX_FRAMES: usize = 5;
const MAX_RADIUS: usize = 10;

/// How [`soothe`](crate::ScriptsExt::soothe) works. Its strengths go from 0, which leaves out that
/// step, to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct SootheSettings {
    /// How much of the change goes that frames before and after do not have at the same place. 0.75 by
    /// default.
    pub over_time: f32,
    /// How many frames before and after to look at, from 1 to 5. 1 by default.
    pub frames: usize,
    /// The change of brightness from one frame to the next that begins a scene, as for
    /// [`scene_starts`](crate::ScriptsExt::scene_starts). 25.5 by default. For RGB, only red
    /// is looked at. Frames of other scenes do not count. `None` takes the clip for one scene.
    pub scene_threshold: Option<f32>,
    /// How much of the change goes that samples around do not have. This comes first. 0 by default.
    pub in_space: f32,
    /// How far around to look, from 1 to 10 samples. 1 by default.
    pub radius: usize,
}

impl Default for SootheSettings {
    fn default() -> Self {
        Self {
            over_time: 0.75,
            frames: 1,
            scene_threshold: Some(25.5),
            in_space: 0.0,
            radius: 1,
        }
    }
}

impl SootheSettings {
    fn validate(&self) -> Result<()> {
        let invalid = |argument, reason| {
            Err(Error::InvalidArgument {
                filter: NAME,
                argument,
                reason,
            })
        };
        let scene_threshold = self.scene_threshold.unwrap_or(0.0);
        for (argument, value, most) in [
            ("over_time", self.over_time, 1.0),
            ("in_space", self.in_space, 1.0),
            ("scene_threshold", scene_threshold, 255.0),
        ] {
            if !(0.0..=most).contains(&value) {
                return invalid(
                    argument,
                    format!("it is {value}, but must be from 0 to {most}"),
                );
            }
        }
        for (argument, value, most) in [
            ("frames", self.frames, MAX_FRAMES),
            ("radius", self.radius, MAX_RADIUS),
        ] {
            if !(1..=most).contains(&value) {
                return invalid(
                    argument,
                    format!("it is {value}, but must be from 1 to {most}"),
                );
            }
        }
        Ok(())
    }
}

pub(crate) fn soothe(clip: Clip, original: Clip, settings: &SootheSettings) -> Result<Clip> {
    settings.validate()?;
    sharpened_planes::check_format(NAME, &clip, &original)?;
    let sharpened = floats::of(sharpened_planes::changing_planes(&clip)?)?;
    let before = floats::of(sharpened_planes::changing_planes(&original)?)?;
    let change = PlaneFormulas::all(Formula::clip(0) - Formula::clip(1));
    let mut change = sharpened.calculate([before.clone()], &change)?;
    if settings.in_space > 0.0 {
        let blur = Blur::Mean(settings.radius);
        let blurred = change.clone().blur(blur, blur)?;
        let calmer = PlaneFormulas::all(calmer(&Formula::clip(1), settings.in_space));
        change = change.calculate([blurred], &calmer)?;
    }
    if settings.over_time > 0.0 {
        let lengths = match settings.scene_threshold {
            Some(threshold) => {
                scene_starts::scene_lengths(&original, &change, settings.frames, threshold)?
                    .to_vec()
            }
            None => Vec::new(),
        };
        let mean = mean_over_time(
            settings.frames,
            clip.info().frame_count,
            !lengths.is_empty(),
        );
        let calmer = PlaneFormulas::all(calmer(&mean, settings.over_time));
        change = change.calculate(lengths, &calmer)?;
    }
    let sum = PlaneFormulas::all(Formula::clip(0) + Formula::clip(1));
    sharpened_planes::store(clip, before.calculate([change], &sum)?)
}

/// The sample of clip 0, moved towards 0 by `strength`, but at most to the mean of those around it.
fn calmer(mean: &Formula, strength: f32) -> Formula {
    let change = Formula::clip(0);
    let limit = Formula::from(0.0).clamp(change.min(mean), change.max(mean));
    &change + (limit - &change) * strength
}

/// The mean of clip 0 over frames. The last frame of the scene stands in for those after it, and the
/// first for those before. How many belong to the scene is in clips 1 and 2, `if knows_scenes`.
fn mean_over_time(frames: usize, frame_count: usize, knows_scenes: bool) -> Formula {
    let mut sum = Formula::clip(0);
    let from_end = Formula::from((frame_count - 1) as f32) - Formula::frame();
    // How many frames there are on that side.
    for (length, direction, there_are) in [(1, -1, Formula::frame()), (2, 1, from_end)] {
        let mut nearest = Formula::clip(0);
        for distance in 1..=frames {
            let there = Read::clip(0).later(direction * distance.cast_signed());
            let least = distance as f32 - 0.5;
            let mut next = there_are.is_above(least).choose(there, &nearest);
            if knows_scenes {
                let is_in_scene = Formula::from(Read::clip(length).plane(0)).is_above(least);
                next = is_in_scene.choose(next, nearest);
            }
            sum = sum + &next;
            nearest = next;
        }
    }
    sum / (2 * frames + 1) as f32
}

//! Removing noise from colours over time. After mode 0 of `Cnr4` of zsmooth (MIT, Austin
//! Dworaczyk Wiltshire), which goes back to Cnr2 by MarcFD.

use std::f32::consts::PI;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::ResizeKernel;
use revontulet_filters::SampleRead;

use crate::floats;
use crate::scene_starts;

const NAME: &str = "smooth_colours_over_time";

const MAX_FRAMES: usize = 10;

/// How [`smooth_colours_over_time`](crate::ScriptsExt::smooth_colours_over_time) works.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ColoursOverTimeSettings {
    /// How many frames before and after to mix in, from 1 to 10. 2 by default.
    pub frames: usize,
    /// How much a colour of another frame counts, by how much its brightness differs. By default up
    /// to a difference of 35 steps, with a strength of 0.75 and [`ColourFalloff::Late`].
    pub brightness: ColourLikeness,
    /// The same for U, multiplied by what the brightness gives. By default up to 47 steps, with a
    /// strength of 1 and [`ColourFalloff::Even`].
    pub u: ColourLikeness,
    /// The same for V, with the defaults of U.
    pub v: ColourLikeness,
    /// How much less frames count that are farther away. By default all count alike.
    pub distance: ColourDistanceWeight,
    /// The change of brightness from one frame to the next that begins a scene, as for
    /// [`scene_starts`](crate::ScriptsExt::scene_starts). 25.5 by default. Frames of other scenes are
    /// left out. `None` takes the clip for one scene. The guide does not count here.
    pub scene_threshold: Option<f32>,
    /// A clip of the same format, size and length in which frames are compared, such as one whose
    /// noise was removed by other means, in the colours above all. That helps a lot. `None`, the default,
    /// is the clip itself.
    pub guide: Option<Clip>,
}

/// How much a sample of another frame counts for each difference in one plane.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ColourLikeness {
    /// The difference from which on it does not count, above 0 and up to 255, in steps of 8-bit
    /// video. It has to be well above the noise, but colours that move fade and leave traces if
    /// they differ by less from what is around them. See [`ColoursOverTimeSettings`] for the
    /// defaults.
    pub most_difference: f32,
    /// How much it counts without a difference, from 0 to 1.
    pub strength: f32,
    /// What happens in between.
    pub falloff: ColourFalloff,
    /// Above 1, differences in between count for more, which removes more noise, and below 1 for less,
    /// which leaves fewer traces. From 0.1 to 10, and 1 by default.
    pub power: f32,
}

/// How samples count less with a growing difference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ColourFalloff {
    /// Half at half of `most_difference`.
    Even,
    /// Still 85 % at half of it, which removes more noise.
    Late,
}

/// How much frames count by how far away they are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ColourDistanceWeight {
    /// All alike, which removes the most noise.
    #[default]
    Equal,
    /// The next one 71 %, falling to 0 beyond the last one like a square root.
    Root,
    /// The next ones a half, a third, a quarter and so on.
    Fraction,
    /// The next one 84 % with 1 frame, 68 % with 2, and down to 52 % with 10, falling evenly to
    /// about 1 divided by the number of frames.
    Sine,
}

impl Default for ColoursOverTimeSettings {
    fn default() -> Self {
        Self {
            frames: 2,
            brightness: ColourLikeness {
                strength: 0.75,
                falloff: ColourFalloff::Late,
                ..ColourLikeness::new(35.0)
            },
            u: ColourLikeness::new(47.0),
            v: ColourLikeness::new(47.0),
            distance: ColourDistanceWeight::default(),
            scene_threshold: Some(25.5),
            guide: None,
        }
    }
}

fn invalid(argument: &'static str, reason: String) -> Error {
    Error::invalid_argument(NAME, argument, reason)
}

impl ColourLikeness {
    /// Samples count fully without a difference, and not at all from `most_difference` on.
    #[must_use]
    pub const fn new(most_difference: f32) -> Self {
        Self {
            most_difference,
            strength: 1.0,
            falloff: ColourFalloff::Even,
            power: 1.0,
        }
    }

    fn validate(&self, argument: &'static str) -> Result<()> {
        if !(self.most_difference > 0.0 && self.most_difference <= 255.0) {
            let reason = format!(
                "its `most_difference` is {}, but must be above 0 and up to 255",
                self.most_difference
            );
            return Err(invalid(argument, reason));
        }
        if !(0.0..=1.0).contains(&self.strength) {
            let reason = format!("its strength is {}, but must be from 0 to 1", self.strength);
            return Err(invalid(argument, reason));
        }
        if !(0.1..=10.0).contains(&self.power) {
            let reason = format!("its power is {}, but must be from 0.1 to 10", self.power);
            return Err(invalid(argument, reason));
        }
        Ok(())
    }

    /// How much a sample counts whose plane differs by `change`.
    fn weight(&self, change: &Formula) -> Formula {
        let share = change / self.most_difference;
        let angle = match self.falloff {
            ColourFalloff::Even => share * PI,
            ColourFalloff::Late => &share * &share * PI,
        };
        let weight = (angle.cos() + 1.0) / 2.0;
        let weight = if self.power == 1.0 {
            weight
        } else {
            weight.pow(1.0 / self.power)
        };
        change
            .is_below(self.most_difference)
            .choose(weight * self.strength, 0.0)
    }
}

impl ColourDistanceWeight {
    fn of(self, distance: usize, frames: usize) -> f32 {
        let (distance, frames) = (distance as f32, frames as f32);
        match self {
            Self::Equal => 1.0,
            Self::Root => ((frames + 1.0 - distance) / (2.0 * frames)).sqrt(),
            Self::Fraction => 1.0 / (distance + 1.0),
            Self::Sine => ((frames + 2.0 - distance) / (2.0 * frames)).sin(),
        }
    }
}

impl ColoursOverTimeSettings {
    fn validate(&self, info: &ClipInfo) -> Result<()> {
        if !(1..=MAX_FRAMES).contains(&self.frames) {
            let reason = format!("it is {}, but must be from 1 to {MAX_FRAMES}", self.frames);
            return Err(invalid("frames", reason));
        }
        self.brightness.validate("brightness")?;
        self.u.validate("u")?;
        self.v.validate("v")?;
        if let Some(threshold) = self.scene_threshold
            && !(0.0..=255.0).contains(&threshold)
        {
            let reason = format!("it is {threshold}, but must be from 0 to 255");
            return Err(invalid("scene_threshold", reason));
        }
        if let Some(guide) = &self.guide {
            let found = guide.info();
            if found.shape() != info.shape() || found.frame_count != info.frame_count {
                let reason = "it needs the format, size and length of the clip".to_owned();
                return Err(invalid("guide", reason));
            }
        }
        Ok(())
    }
}

/// Clips that each step reads.
struct Sources {
    clip: Clip,
    guide: Clip,
    /// The brightness of the guide, as large as the colours.
    brightness: Clip,
    /// How many frames before and after belong to the scene, as far as they are mixed. Empty if
    /// all do.
    scene_lengths: Vec<Clip>,
}

pub(crate) fn smooth_colours_over_time(
    clip: Clip,
    settings: &ColoursOverTimeSettings,
) -> Result<Clip> {
    let info = clip.info().clone();
    settings.validate(&info)?;
    let Some(size) = info
        .plane_size(1)
        .filter(|_| info.layout != PlaneLayout::Rgb)
    else {
        return Err(Error::unsupported_layout(NAME, info.layout));
    };
    let guide = settings.guide.clone().unwrap_or_else(|| clip.clone());
    let mut brightness = guide.clone().plane(0)?;
    if Some(size) != info.plane_size(0) {
        // In floats, as rounding would change what is alike.
        brightness = floats::of(brightness)?;
        brightness = brightness.resize(size.width, size.height, ResizeKernel::Bilinear)?;
    }
    let format = floats::format_of(clip.clone().plane(1)?)?;
    let scene_lengths = match settings.scene_threshold {
        Some(threshold) => {
            scene_starts::scene_lengths(&clip, &format, settings.frames, threshold)?.to_vec()
        }
        None => Vec::new(),
    };
    let sources = Sources {
        clip: clip.clone(),
        guide,
        brightness,
        scene_lengths,
    };
    let [u, v] = [(1, &settings.u), (2, &settings.v)]
        .map(|(plane, likeness)| changes(&sources, &format, plane, likeness, settings));
    let changed = |plane: usize| {
        let change = Formula::from(SampleRead::clip(plane).plane(0)) / (2 * settings.frames) as f32;
        Some(Formula::clip(0) + change)
    };
    clip.calculate(
        [u?, v?],
        &PlaneFormulas::new([None, changed(1), changed(2)]),
    )
}

/// What all other frames together add to a plane, before the mean.
fn changes(
    sources: &Sources,
    format: &Clip,
    plane: usize,
    likeness: &ColourLikeness,
    settings: &ColoursOverTimeSettings,
) -> Result<Clip> {
    // A formula can read 14 pictures. With a guide, those for two distances are too many.
    let at_once = if settings.guide.is_some() { 1 } else { 2 };
    let compared = if settings.guide.is_some() { 2 } else { 1 };
    let distances: Vec<usize> = (1..=settings.frames).collect();
    let mut sum = format.clone().calculate([], &PlaneFormulas::all(0.0))?;
    for distances in distances.chunks(at_once) {
        let mut total = Formula::clip(0);
        for &distance in distances {
            let later = distance.cast_signed();
            for (later, in_scene) in [(-later, 4), (later, 5)] {
                let change =
                    |read: SampleRead| Formula::from(read.later(later)) - Formula::from(read);
                let own = change(SampleRead::clip(1).plane(plane));
                let in_brightness = change(SampleRead::clip(3).plane(0)).abs();
                let in_colour = change(SampleRead::clip(compared).plane(plane)).abs();
                let weight = settings.brightness.weight(&in_brightness)
                    * likeness.weight(&in_colour)
                    * settings.distance.of(distance, settings.frames);
                let counts = weight.is_above(0.0);
                let mut share = weight * own;
                if !sources.scene_lengths.is_empty() {
                    let is_in_scene = Formula::clip(in_scene).is_above(distance as f32 - 0.5);
                    share = is_in_scene.choose(share, 0.0);
                }
                // Where samples are no number the weight is 0, but the product is no number.
                total = total + counts.choose(share, 0.0);
            }
        }
        let mut others = vec![
            sources.clip.clone(),
            sources.guide.clone(),
            sources.brightness.clone(),
        ];
        others.extend(sources.scene_lengths.iter().cloned());
        sum = sum.calculate(others, &PlaneFormulas::all(total))?;
    }
    Ok(sum)
}

//! Removing noise from colours over time. After mode 0 of `Cnr4` of zsmooth (MIT, Austin
//! Dworaczyk Wiltshire), which goes back to Cnr2 by MarcFD.

use std::f32::consts::PI;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::Read;
use revontulet_filters::ResizeKernel;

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
    /// to a difference of 35 steps, with a strength of 0.75 and [`Falloff::Late`].
    pub brightness: Likeness,
    /// The same for U, multiplied by what the brightness gives. By default up to 47 steps, with a
    /// strength of 1 and [`Falloff::Even`].
    pub u: Likeness,
    /// The same for V, with the defaults of U.
    pub v: Likeness,
    /// How much less frames count that are farther away.
    pub distance: DistanceWeight,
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
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Likeness {
    /// The difference from which on it does not count, above 0 and up to 255, in steps of 8-bit
    /// video. It has to be well above the noise, but colours that move fade and leave traces if they
    /// differ by less from what is around them.
    pub limit: f32,
    /// How much it counts without a difference, from 0 to 1.
    pub strength: f32,
    /// What happens in between.
    pub falloff: Falloff,
}

/// How samples count less with a growing difference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Falloff {
    /// Half at half the limit.
    Even,
    /// Still 85 % at half the limit, which removes more noise.
    Late,
}

/// How much frames count by how far away they are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum DistanceWeight {
    /// All alike, which removes the most noise.
    #[default]
    Equal,
    /// The next one 71 %, falling to 0 beyond the last one like a square root.
    Root,
    /// The next ones a half, a third, a quarter and so on.
    Fraction,
}

impl Default for ColoursOverTimeSettings {
    fn default() -> Self {
        let colour = Likeness {
            limit: 47.0,
            strength: 1.0,
            falloff: Falloff::Even,
        };
        Self {
            frames: 2,
            brightness: Likeness {
                limit: 35.0,
                strength: 0.75,
                falloff: Falloff::Late,
            },
            u: colour,
            v: colour,
            distance: DistanceWeight::default(),
            scene_threshold: Some(25.5),
            guide: None,
        }
    }
}

fn invalid(argument: &'static str, reason: String) -> Error {
    Error::InvalidArgument {
        filter: NAME,
        argument,
        reason,
    }
}

impl Likeness {
    fn validate(&self, argument: &'static str) -> Result<()> {
        if !(self.limit > 0.0 && self.limit <= 255.0) {
            let reason = format!(
                "its limit is {}, but must be above 0 and up to 255",
                self.limit
            );
            return Err(invalid(argument, reason));
        }
        if !(0.0..=1.0).contains(&self.strength) {
            let reason = format!("its strength is {}, but must be from 0 to 1", self.strength);
            return Err(invalid(argument, reason));
        }
        Ok(())
    }

    /// How much a sample counts whose plane differs by `change`.
    fn weight(&self, change: &Formula) -> Formula {
        let share = change / self.limit;
        let angle = match self.falloff {
            Falloff::Even => share * PI,
            Falloff::Late => &share * &share * PI,
        };
        let weight = (angle.cos() + 1.0) / 2.0 * self.strength;
        change.is_below(self.limit).choose(weight, 0.0)
    }
}

impl DistanceWeight {
    fn of(self, distance: usize, frames: usize) -> f32 {
        let (distance, frames) = (distance as f32, frames as f32);
        match self {
            Self::Equal => 1.0,
            Self::Root => ((frames + 1.0 - distance) / (2.0 * frames)).sqrt(),
            Self::Fraction => 1.0 / (distance + 1.0),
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
        return Err(Error::UnsupportedLayout {
            filter: NAME,
            found: info.layout,
        });
    };
    let guide = settings.guide.clone().unwrap_or_else(|| clip.clone());
    let mut brightness = guide.clone().plane(0)?;
    if Some(size) != info.plane_size(0) {
        // In floats, as rounding would change what is alike.
        brightness = floats::of(brightness)?;
        brightness = brightness.resize(size.width, size.height, ResizeKernel::Bilinear)?;
    }
    let format = floats::format_of(clip.clone().plane(1)?)?;
    let scene_lengths = scene_lengths(&clip, &format, settings)?;
    let sources = Sources {
        clip: clip.clone(),
        guide,
        brightness,
        scene_lengths,
    };
    let [u, v] = [(1, settings.u), (2, settings.v)]
        .map(|(plane, likeness)| changes(&sources, &format, plane, likeness, settings));
    let changed = |plane: usize| {
        let change = Formula::from(Read::clip(plane).plane(0)) / (2 * settings.frames) as f32;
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
    likeness: Likeness,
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
                let change = |read: Read| Formula::from(read.later(later)) - Formula::from(read);
                let own = change(Read::clip(1).plane(plane));
                let in_brightness = change(Read::clip(3).plane(0)).abs();
                let in_colour = change(Read::clip(compared).plane(plane)).abs();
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

/// How many frames before and after each one belong to its scene, up to `settings.frames`, as two
/// clips as large as `format`. None if the whole clip is one scene.
fn scene_lengths(
    clip: &Clip,
    format: &Clip,
    settings: &ColoursOverTimeSettings,
) -> Result<Vec<Clip>> {
    let Some(threshold) = settings.scene_threshold else {
        return Ok(Vec::new());
    };
    let size = [format.info().width, format.info().height];
    let starts = scene_starts::scene_starts(clip.clone().plane(0)?, threshold)?;
    // All samples are the same, so there are no fields to mix.
    let starts = starts.set_field_order(FieldOrder::Progressive);

    let starts = floats::of(starts.crop(0..1, 0..1)?)?;
    let length = |begins: fn(isize) -> isize| {
        let mut length = Formula::from(0.0);
        for distance in (1..=settings.frames).rev() {
            let start = Read::clip(0).later(begins(distance.cast_signed()));
            let is_start = Formula::from(start).is_above(0.5);
            length = is_start.choose(0.0, length + 1.0);
        }
        let length = starts.clone().calculate([], &PlaneFormulas::all(length))?;
        length.resize(size[0], size[1], ResizeKernel::Point)
    };
    // The scene goes on before this frame unless it begins here, and after it unless one begins in
    // the next frame.
    Ok(vec![
        length(|distance| 1 - distance)?,
        length(|distance| distance)?,
    ])
}

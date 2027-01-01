//! Taking blended frames apart. After `deblend`, `deblend_bob` and `deblend_fix_kf` of vs-jetpack
//! (MIT), which has them from jvsfunc.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Result;
use revontulet_filters::Condition;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::Read;

use crate::VinverseSettings;
use crate::vinverse;

const NAME: &str = "deblend";

/// What [`deblend`](crate::ScriptsExt::deblend) calculates the missing pictures from.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum BlendedSource {
    /// The clip from before its fields were matched.
    Frames(Clip),
    /// That clip with a frame made from each field, so twice as many frames. Better where the fields of
    /// a frame are blended in different ways.
    Bobbed(Clip),
}

/// How [`deblend`](crate::ScriptsExt::deblend) works.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct DeblendSettings {
    /// White for frames that begin a scene and 0 for others, as `scene_starts` makes them. A blended
    /// frame that begins a scene then shows a frame next to it. That helps where the pattern of blends
    /// breaks between scenes, as traces of the other scene would stay. Where the pattern goes on, it
    /// loses a picture. `None`, the default, for no such check.
    pub scene_starts: Option<Clip>,
    /// Removes combs from the pictures that were calculated. On by default. `None` for no such step.
    pub vinverse: Option<VinverseSettings>,
}

impl Default for DeblendSettings {
    fn default() -> Self {
        Self {
            scene_starts: None,
            vinverse: Some(VinverseSettings::default()),
        }
    }
}

pub(crate) fn deblend(
    matched: Clip,
    source: BlendedSource,
    combed: Clip,
    settings: &DeblendSettings,
) -> Result<Clip> {
    let frames = matched.info().frame_count;
    let (source_clip, wanted) = match &source {
        BlendedSource::Frames(clip) => (clip, Some(frames)),
        BlendedSource::Bobbed(clip) => (clip, frames.checked_mul(2)),
    };
    check_length("source", source_clip, wanted)?;
    let (found, needed) = (source_clip.info().shape(), matched.info().shape());
    if found != needed {
        return Err(Error::InvalidArgument {
            filter: NAME,
            argument: "source",
            reason: format!("it has {found:?}, but the clip has {needed:?}"),
        });
    }
    check_length("combed", &combed, Some(frames))?;
    let mut taken_apart = taken_apart(&matched, source)?;
    if let Some(settings) = &settings.vinverse {
        taken_apart = vinverse::vinverse(taken_apart, settings)?;
    }
    let combed = first_sample(combed)?;
    // The last of a row of blends has a clean frame after it, which is taken.
    let choice = is_set(0, 0).choose(is_set(0, 1).choose(1.0, 2.0), 0.0);
    let choice = combed.clone().calculate([], &PlaneFormulas::all(choice))?;
    let after = moved(&matched, 1)?;
    let made = matched.pick_by([taken_apart, after], choice)?;
    let Some(scene_starts) = &settings.scene_starts else {
        return Ok(made);
    };
    check_length("scene_starts", scene_starts, Some(frames))?;
    let scene_starts = first_sample(scene_starts.clone())?;
    let is_blended_start = is_set(0, 0) & is_set(1, 0);
    let choice = is_blended_start.choose(is_set(1, 1).choose(1.0, 2.0), 0.0);
    let choice = combed.calculate([scene_starts], &PlaneFormulas::all(choice))?;
    let (before, after) = (moved(&made, -1)?, moved(&made, 1)?);
    made.pick_by([before, after], choice)
}

fn check_length(argument: &'static str, clip: &Clip, wanted: Option<usize>) -> Result<()> {
    let found = clip.info().frame_count;
    if Some(found) == wanted {
        return Ok(());
    }
    let wanted = wanted.map_or("more than possible".to_owned(), |wanted| wanted.to_string());
    Err(Error::InvalidArgument {
        filter: NAME,
        argument,
        reason: format!("it has {found} frames, but needs {wanted}"),
    })
}

fn first_sample(clip: Clip) -> Result<Clip> {
    clip.plane(0)?.crop(0..1, 0..1)
}

/// Whether a clip is not black, so many frames later. After the last frame, that one counts.
fn is_set(clip: usize, later: isize) -> Condition {
    Formula::from(Read::clip(clip).later(later)).is_above(0.5)
}

/// The picture of another frame, with what the current one states.
fn moved(clip: &Clip, later: isize) -> Result<Clip> {
    let other = Formula::from(Read::clip(0).later(later));
    clip.clone().calculate([], &PlaneFormulas::all(other))
}

/// The picture B for each frame that is a blend of A and B, with one of B and C after it. It is what is
/// left of both blends without half of A and half of C.
fn taken_apart(matched: &Clip, source: BlendedSource) -> Result<Clip> {
    let read = |clip, later| Formula::from(Read::clip(clip).later(later));
    let last = matched.info().frame_count as f32 - 1.0;
    // Where there is no such frame, the last one counts.
    let second_after = |clip| {
        let is_there = (Formula::frame() + 2.0).is_below(last + 0.5);
        is_there.choose(read(clip, 2), read(clip, 1))
    };
    let (sources, formula) = match source {
        BlendedSource::Frames(clip) => {
            let blends = read(1, 0) + read(1, 1);
            let pure = read(1, -1) + second_after(1);
            (vec![clip], blends - pure / 2.0)
        }
        BlendedSource::Bobbed(clip) => {
            let first = clip.clone().select_every(2, &[0])?;
            let second = clip.select_every(2, &[1])?;
            let blends = read(1, 0) + read(1, 1) + read(2, 0) + read(2, 1);
            let pure = second_after(1) + read(2, -1);
            (vec![first, second], (blends - pure) / 2.0)
        }
    };
    matched
        .clone()
        .calculate(sources, &PlaneFormulas::all(formula))
}

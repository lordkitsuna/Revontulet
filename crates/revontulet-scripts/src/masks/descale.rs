//! Finding what was not enlarged together with the rest of a picture.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Result;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::MaskShape;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::ResizeKernel;

use super::steps;
use crate::levels;

/// Catmull-Rom, which VapourSynth takes for bicubic if nothing is said.
const CATMULL_ROM: ResizeKernel = ResizeKernel::bicubic(0.0, 0.5);

pub(crate) fn descale_mask(
    clip: Clip,
    enlarged: Clip,
    width: usize,
    height: usize,
    threshold: f32,
) -> Result<Clip> {
    const NAME: &str = "descale_mask";
    if !(threshold > 0.0 && threshold <= 255.0) {
        return Err(Error::invalid_argument(
            NAME,
            "threshold",
            format!("it is {threshold}, but must be above 0 and at most 255"),
        ));
    }
    for (argument, length) in [("width", width), ("height", height)] {
        if length == 0 {
            return Err(Error::invalid_argument(NAME, argument, "it is 0"));
        }
    }
    let [clip, enlarged] = steps::brightness_of(NAME, "enlarged", clip, enlarged)?;
    let white = levels::mask_white(clip.info().sample);
    let difference = PlaneFormulas::all((Formula::clip(0) - Formula::clip(1)).abs());
    let difference = clip.calculate([enlarged], &difference)?;
    let difference = difference.resize(width, height, CATMULL_ROM)?;
    let is_other = Formula::clip(0).is_at_least(threshold);
    let mask = difference.calculate([], &PlaneFormulas::all(is_other.choose(white, 0.0)))?;
    steps::inflated(steps::inflated(mask.grow(2, MaskShape::Square)?)?)
}

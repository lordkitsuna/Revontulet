//! Steps that several of these filters take.

use revontulet_api::Clip;
use revontulet_api::Result;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::SampleRead;
use revontulet_smooth::SmoothExt;

/// A mean of 3x3 samples that count 1, 2 or 4 times.
pub(super) fn soft() -> Formula {
    SampleRead::clip(0).weighted([[1.0, 2.0, 1.0], [2.0, 4.0, 2.0], [1.0, 2.0, 1.0]]) / 16.0
}

/// The one in the middle of the clip itself, a binomial mean of it and its median. That smooths
/// noise and keeps edges. `radius` is 1 or 2.
pub(super) fn least_changed(clip: Clip, radius: usize) -> Result<Clip> {
    let soft = if radius == 1 {
        soft()
    } else {
        let weights = [1.0, 4.0, 6.0, 4.0, 1.0];
        SampleRead::clip(0).weighted(weights.map(|down| weights.map(|right| down * right))) / 256.0
    };
    let soft = clip.clone().calculate([], &PlaneFormulas::all(soft))?;
    let median = clip.clone().median(radius)?;
    let [own, soft_sample, median_sample] = [0, 1, 2].map(Formula::clip);
    let (least, most) = (
        soft_sample.min(&median_sample),
        soft_sample.max(&median_sample),
    );
    clip.calculate([soft, median], &PlaneFormulas::all(own.clamp(least, most)))
}

/// How strong edges are, by the operator of Prewitt.
pub(crate) fn edges(clip: Clip) -> Result<Clip> {
    let sides = [1.0, 0.0, -1.0];
    let across = SampleRead::clip(0).weighted([sides; 3]);
    let down = SampleRead::clip(0).weighted(sides.map(|weight| [weight; 3]));
    let strength = (&across * &across + &down * &down).sqrt();
    let strength = strength.clamp(0.0, 255.0);
    clip.calculate([], &PlaneFormulas::all(strength))
}

/// Mixes the brightness of `clip` with `other`, as far as `mask` is white. The other planes stay.
pub(crate) fn mixed(clip: Clip, other: Clip, mask: Clip) -> Result<Clip> {
    let part = Formula::clip(2) / 255.0;
    let mixed = Formula::clip(0) + (Formula::clip(1) - Formula::clip(0)) * part;
    clip.calculate([other, mask], &PlaneFormulas::first(mixed))
}

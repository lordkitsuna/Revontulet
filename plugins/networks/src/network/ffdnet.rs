//! FFDNet, by Kai Zhang, Wangmeng Zuo and Lei Zhang: a row of layers on a quarter of the size.

use super::builder::Builder;
use super::builder::Reason;
use super::builder::Step;
use super::layer::Bend;
use super::layer::Kind;
use super::layer::Network;
use super::layer::Packing;
use super::sizes::Fit;
use crate::NetworkWeights;

/// The original has 12 or 15.
const MOST_LAYERS: usize = 64;

/// `planes` is how many the clip has.
pub(crate) fn network(weights: &NetworkWeights, planes: usize) -> Result<Network, Reason> {
    let packing = Packing::Quarters;
    let mut builder = Builder::new(weights, packing.strength_plane(planes) + 1);
    // Between two layers is a step that has no numbers.
    let name = |layer: usize, what: &str| format!("model.{}.{what}", 2 * layer);
    let named = (0..MOST_LAYERS).take_while(|&layer| builder.has(&name(layer, "weight")));
    let count = named.count();
    for layer in 0..count.max(1) {
        let mut step = Step::new(Kind::AROUND, layer);
        if layer + 1 < count {
            step.bend = Bend::Limited;
        }
        builder.add(step, &name(layer, "weight"), Some(&name(layer, "bias")))?;
    }
    builder.check()?;
    if builder.planes_made() != packing.strength_plane(planes) {
        return Err(format!(
            "its last layer makes {} planes",
            builder.planes_made()
        ));
    }
    Ok(Network {
        planes,
        packing,
        made_as: packing,
        is_held: false,
        fit: Fit {
            step: packing.scale(),
            least: packing.scale(),
            enlarges: 1,
            // Each layer looks one sample farther, so nothing beyond this counts at all.
            reach: Some(count * packing.scale()),
        },
        program: builder.program(),
    })
}

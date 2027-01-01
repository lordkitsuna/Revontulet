//! ArtCNN, by João Chrisóstomo: a row of layers that doubles the size of a picture.
//!
//! There are two forms. In the small one, `C`, seven layers follow each other. In the large one,
//! `R`, there are blocks of three layers, and what a block gets is added to its result.

use super::builder::Builder;
use super::builder::Reason;
use super::builder::Step;
use super::layer::Bend;
use super::layer::Kind;
use super::layer::Network;
use super::layer::Packing;
use super::sizes::Fit;
use crate::NetworkWeights;

/// The original has 7, 27 or 51.
const MOST_LAYERS: usize = 256;

/// The layers of the small form.
const SMALL: usize = 7;

/// The layers of a block of the large form.
const BLOCK: usize = 3;

/// What the steps of a file with these layers do. Without this, a network of another kind with the
/// same tables would be taken for this one. How the steps are connected, and their settings, are
/// not read.
fn steps(layers: usize) -> Vec<&'static str> {
    let mut steps = vec!["Conv"];
    if layers == SMALL {
        for _ in 0..SMALL - 3 {
            steps.extend(["Conv", "Relu"]);
        }
    } else {
        for _ in 0..(layers - 3) / BLOCK {
            steps.extend(["Conv", "Sigmoid", "Mul", "Conv", "Sigmoid", "Mul"]);
            steps.extend(["Conv", "Add"]);
        }
    }
    steps.extend(["Conv", "Add", "Conv", "DepthToSpace", "Clip"]);
    steps
}

/// `planes` is how many the clip has.
pub(crate) fn network(weights: &NetworkWeights, planes: usize) -> Result<Network, Reason> {
    if planes != 1 {
        return Err("it is for a single plane, such as the brightness".to_owned());
    }
    let mut builder = Builder::new(weights, planes);
    let table = |layer: usize| format!("kernel_oih_{layer}");
    let count = (0..MOST_LAYERS)
        .take_while(|&layer| builder.has(&table(layer)))
        .count();
    let is_known = count == SMALL || (count > BLOCK && count.is_multiple_of(BLOCK));
    if !is_known || weights.steps() != steps(count) {
        return Err("it is not of a network of ArtCNN that doubles the brightness".to_owned());
    }
    let mut add = |layer: usize, source: usize, bend: Bend, added_after: Option<usize>| {
        let mut step = Step::new(Kind::AROUND, source);
        step.bend = bend;
        step.added_after = added_after;
        let biases = format!("const_{}", 2 * layer + 1);
        builder.add(step, &table(layer), Some(&biases))
    };
    let first = add(0, 0, Bend::Straight, None)?;
    let mut picture = first;
    for layer in 1..count - 2 {
        picture = if count == SMALL {
            add(layer, picture, Bend::Limited, None)?
        } else if layer.is_multiple_of(BLOCK) {
            // Layer `n` makes picture `n + 1`, so this is what the block got.
            let before = picture + 1 - BLOCK;
            add(layer, picture, Bend::Straight, Some(before))?
        } else {
            add(layer, picture, Bend::Smooth, None)?
        };
    }
    picture = add(count - 2, picture, Bend::Straight, Some(first))?;
    add(count - 1, picture, Bend::Straight, None)?;
    builder.check()?;
    let made_as = Packing::Quarters;
    if builder.planes_made() != made_as.strength_plane(planes) {
        return Err(format!(
            "its last layer makes {} planes",
            builder.planes_made()
        ));
    }
    Ok(Network {
        planes,
        packing: Packing::Whole,
        made_as,
        is_held: true,
        fit: Fit {
            step: 1,
            least: 1,
            enlarges: 2,
            // Each layer looks one sample farther, so nothing beyond this counts at all.
            reach: Some(count),
        },
        program: builder.program(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_tables_are_refused() {
        let reason = |name: &str| {
            let weights = NetworkWeights::open(format!("tests/data/{name}.onnx"));
            let made = network(&weights.expect("a good file"), 1);
            made.expect_err("it does not fit")
        };
        assert_eq!(reason("artcnn_wide"), "its last layer makes 8 planes");
        let more = reason("artcnn_more");
        assert!(more.contains("tables"), "{more}");
    }
}

//! The network of DPIR, which is called DRUNet, by Kai Zhang and others.
//!
//! It halves the picture three times, and doubles it as often again. On the way back it adds what
//! it had at each size. At each size are some pairs of layers whose result is added to what they
//! got.

use super::builder::Builder;
use super::builder::Reason;
use super::builder::Step;
use super::layer::Bend;
use super::layer::Kind;
use super::layer::Network;
use super::layer::Packing;
use super::sizes::Fit;
use crate::NetworkWeights;

/// How often it halves the picture.
const SIZES: usize = 3;

/// The original has 4 pairs at each size.
const MOST_PAIRS: usize = 16;

/// In theory a sample depends on nearly all of a frame. On real frames, leaving out what is this
/// far away changes samples by 0.02 steps of 8-bit video on average.
const REACH: usize = 64;

/// Adds the pairs `first`, `first + 1` and so on of a part.
fn pairs(
    builder: &mut Builder<'_>,
    part: &str,
    first: usize,
    mut picture: usize,
) -> Result<usize, Reason> {
    for number in first..first + MOST_PAIRS {
        let name = |layer: usize| format!("{part}.{number}.res.{layer}.weight");
        if !builder.has(&name(0)) {
            break;
        }
        let mut step = Step::new(Kind::AROUND, picture);
        step.bend = Bend::Limited;
        let between = builder.add(step, &name(0), None)?;
        let mut step = Step::new(Kind::AROUND, between);
        step.added_after = Some(picture);
        picture = builder.add(step, &name(2), None)?;
    }
    Ok(picture)
}

/// The layer that comes after the pairs of a part.
fn after_pairs(builder: &Builder<'_>, part: &str) -> String {
    let count = (0..MOST_PAIRS)
        .take_while(|number| builder.has(&format!("{part}.{number}.res.0.weight")))
        .count();
    format!("{part}.{count}.weight")
}

/// `planes` is how many the clip has.
pub(crate) fn network(weights: &NetworkWeights, planes: usize) -> Result<Network, Reason> {
    let packing = Packing::Whole;
    let mut builder = Builder::new(weights, packing.strength_plane(planes) + 1);
    let mut picture = builder.add(Step::new(Kind::AROUND, 0), "m_head.weight", None)?;
    let mut kept = Vec::new();
    for size in 1..=SIZES {
        kept.push(picture);
        let part = format!("m_down{size}");
        picture = pairs(&mut builder, &part, 0, picture)?;
        let halve = after_pairs(&builder, &part);
        picture = builder.add(Step::new(Kind::HALVE, picture), &halve, None)?;
    }
    let smallest = picture;
    picture = pairs(&mut builder, "m_body", 0, picture)?;
    let mut added = smallest;
    for size in (1..=SIZES).rev() {
        let part = format!("m_up{size}");
        let mut step = Step::new(Kind::DOUBLE, picture);
        step.added_before = Some(added);
        picture = builder.add(step, &format!("{part}.0.weight"), None)?;
        picture = pairs(&mut builder, &part, 1, picture)?;
        added = kept[size - 1];
    }
    let mut step = Step::new(Kind::AROUND, picture);
    step.added_before = Some(added);
    builder.add(step, "m_tail.weight", None)?;
    builder.check()?;
    if builder.planes_made() != planes {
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
            step: 1 << SIZES,
            least: 1 << SIZES,
            enlarges: 1,
            reach: Some(REACH),
        },
        program: builder.program(),
    })
}

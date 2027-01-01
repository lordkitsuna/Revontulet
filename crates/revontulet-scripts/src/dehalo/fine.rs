//! Removing halos only next to strong edges.

use std::ops::Range;

use revontulet_api::Clip;
use revontulet_api::Result;
use revontulet_filters::Blur;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::MaskShape;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::SampleRead;

use super::alpha;
use super::settings;
use super::settings::FineDehaloSettings;

/// From here on a sample counts as part of a mask, so that grey parts do not grow into it.
const PART_OF_MASK: f32 = 64.0;

pub(crate) fn fine_dehalo(clip: Clip, settings: &FineDehaloSettings) -> Result<Clip> {
    const NAME: &str = "fine_dehalo";
    settings.validate(NAME)?;
    settings::check_layout(NAME, &clip)?;
    let brightness = clip.clone().plane(0)?;
    let mask = mask(brightness.clone(), settings)?;
    let made = alpha::without_halos(brightness, &settings.alpha)?;
    let part = Formula::clip(2) / 255.0;
    let mixed = Formula::clip(0) + (Formula::clip(1) - Formula::clip(0)) * part;
    clip.calculate([made, mask], &PlaneFormulas::first(mixed))
}

/// White next to strong edges, but not on them.
fn mask(brightness: Clip, settings: &FineDehaloSettings) -> Result<Clip> {
    let edges = edges(brightness)?;
    let between = |strength: &Range<f32>| {
        let part = (Formula::clip(0) - strength.start) / (strength.end - strength.start);
        PlaneFormulas::all((part * 255.0).clamp(0.0, 255.0))
    };
    let radius = settings.radius;
    let strong = edges
        .clone()
        .calculate([], &between(&settings.strong_edges))?;
    let around = strong.clone().grow(radius, MaskShape::Square)?;
    let (kept, others) = if settings.keeps_between_edges {
        // Edges that are close together become one area, which stays one when it shrinks.
        let area = edges.calculate([], &between(&settings.all_edges))?;
        let mut area = area;
        for shape in rounds(radius) {
            area = area.grow(1, shape)?;
        }
        let is_part = Formula::clip(0).is_at_least(PART_OF_MASK);
        let area = area.calculate([], &PlaneFormulas::all(is_part.choose(255.0, 0.0)))?;
        let mut area = area;
        for shape in rounds(radius) {
            area = area.shrink(1, shape)?;
        }
        let area = softened(softened(area)?)?;
        (Formula::clip(0).max(Formula::clip(2)), vec![around, area])
    } else {
        (Formula::clip(0), vec![around])
    };
    let mask = ((Formula::clip(1) - kept) * 2.0).clamp(0.0, 255.0);
    let mask = softened(strong.calculate(others, &PlaneFormulas::all(mask))?)?;
    // A bit larger, for what is right at the edges.
    let formula = (Formula::clip(0) * 2.0).clamp(0.0, 255.0);
    mask.calculate([], &PlaneFormulas::all(formula))
}

/// Growing by one sample in each of these shapes makes about a circle.
fn rounds(radius: usize) -> impl Iterator<Item = MaskShape> {
    (1..=radius).rev().map(|left| {
        if left % 3 == 1 {
            MaskShape::Square
        } else {
            MaskShape::Diamond
        }
    })
}

fn softened(mask: Clip) -> Result<Clip> {
    mask.blur(Blur::Mean(1), Blur::Mean(1))
}

/// Robinson's operator: the strongest difference between opposite sides, in four directions.
fn edges(brightness: Clip) -> Result<Clip> {
    let sample = |right, down| Formula::from(SampleRead::clip(0).shifted(right, down));
    let difference = |side: [(i32, i32); 3]| {
        let mut sum = Formula::from(0.0);
        for (right, down) in side {
            sum = sum + sample(right, down) - sample(-right, -down);
        }
        sum.abs()
    };
    let rows = difference([(-1, -1), (0, -1), (1, -1)]);
    let columns = difference([(-1, -1), (-1, 0), (-1, 1)]);
    let falling = difference([(-1, -1), (0, -1), (-1, 0)]);
    let rising = difference([(1, -1), (0, -1), (1, 0)]);
    let strongest = rows.max(columns).max(falling).max(rising);
    brightness.calculate([], &PlaneFormulas::all(strongest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_third_step_has_corners() {
        let shapes = |radius| rounds(radius).collect::<Vec<_>>();
        assert_eq!(shapes(1), [MaskShape::Square]);
        let (square, diamond) = (MaskShape::Square, MaskShape::Diamond);
        assert_eq!(shapes(5), [diamond, square, diamond, diamond, square]);
    }
}

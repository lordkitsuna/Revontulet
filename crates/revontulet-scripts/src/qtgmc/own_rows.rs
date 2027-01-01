//! The rows of a frame that are in the source.

use revontulet_api::Clip;
use revontulet_api::FieldOrder;
use revontulet_api::Result;
use revontulet_fields::FieldsExt;
use revontulet_filters::Condition;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::SampleRead;
use revontulet_smooth::SmoothExt;

/// Whether a row is one of the frame's own: the even ones in every second frame.
pub(super) fn is_own(order: FieldOrder) -> Condition {
    let first = if order == FieldOrder::BottomFirst {
        1.0
    } else {
        0.0
    };
    let number = Formula::frame() + Formula::row() + first;
    let half = &number * 0.5;
    half.is_equal_to(half.floor())
}

/// Takes the own rows from `source`, whose others are not looked at.
pub(super) fn with_own(clip: Clip, source: &Clip, order: FieldOrder) -> Result<Clip> {
    let formula = is_own(order).choose(Formula::clip(1), Formula::clip(0));
    clip.calculate([source.clone()], &PlaneFormulas::all(formula))
}

/// Makes interlaced frames of the own rows. `clip` has a frame for each field.
pub(super) fn interlaced(clip: Clip, order: FieldOrder) -> Result<Clip> {
    let fields = clip.separate_fields(order)?;
    fields.select_every(4, &[0, 3])?.weave_fields(order)
}

/// Changes the rows that are not the frame's own where they stand out from the others. `clip` has
/// the source's rows as its own.
pub(super) fn without_combs(clip: Clip, order: FieldOrder) -> Result<Clip> {
    let middle = median_of(SampleRead::clip(0));
    let change = clip
        .clone()
        .calculate([], &PlaneFormulas::all(middle - Formula::clip(0) + 128.0))?;
    let fields = change.separate_fields(order)?;
    let others = fields.select_every(4, &[1, 2])?;
    // Towards the median of the rows around, but not beyond no change.
    let (own, median) = (Formula::clip(0), median_of(SampleRead::clip(0)));
    let nearer = Formula::from(128.0).clamp(own.min(&median), own.max(&median));
    let cleaned = others.calculate([], &PlaneFormulas::all(nearer))?;
    let cleaned = cleaned.clone().repair(cleaned.remove_grain(&[2])?, &[1])?;
    // The own rows do not matter.
    let woven = cleaned.clone().interleave([cleaned])?.weave_fields(order)?;
    let woven = woven.set_field_order(FieldOrder::Progressive);
    let changed = Formula::clip(0) + Formula::clip(1) - 128.0;
    let formula = is_own(order).choose(Formula::clip(0), changed);
    clip.calculate([woven], &PlaneFormulas::all(formula))
}

/// The median of a sample and those above and below.
pub(super) fn median_of(read: SampleRead) -> Formula {
    let [above, own, below] = [-1, 0, 1].map(|down| Formula::from(read.shifted(0, down)));
    own.clamp(above.min(&below), above.max(&below))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qtgmc::painted;

    #[test]
    fn rows_change_places_with_frames() -> Result<()> {
        for (order, first) in [(FieldOrder::TopFirst, 0), (FieldOrder::BottomFirst, 1)] {
            let source = painted::rows(2, |_, _| 200.0);
            let made = with_own(painted::rows(2, |_, _| 100.0), &source, order)?;
            for n in 0..2 {
                let is_own = |y| (y + n + first) % 2 == 0;
                painted::check_column(&made, n, |y| if is_own(y) { 200.0 } else { 100.0 });
            }
        }
        Ok(())
    }

    #[test]
    fn combs_go_and_the_own_rows_stay() -> Result<()> {
        // The own rows of frame 0 are the even ones. In frame 1 all rows are alike.
        let combed = painted::rows(2, |n, y| {
            let base = 100.0 + 2.0 * y as f32;
            if n == 0 && y % 2 == 1 {
                base + 10.0
            } else {
                base
            }
        });
        let made = without_combs(combed, FieldOrder::TopFirst)?;
        for (y, found) in painted::column(&made, 0).into_iter().enumerate() {
            let base = 100.0 + 2.0 * y as f32;
            if y % 2 == 0 {
                assert!((found - base).abs() < 0.01, "row {y}: {found}, {base}");
            } else if (4..28).contains(&y) {
                assert!((found - base).abs() < 2.1, "row {y}: {found}, {base}");
            }
        }
        for (y, found) in painted::column(&made, 1).into_iter().enumerate() {
            let base = 100.0 + 2.0 * y as f32;
            assert!((found - base).abs() < 0.01, "row {y}: {found}, {base}");
        }
        Ok(())
    }
}

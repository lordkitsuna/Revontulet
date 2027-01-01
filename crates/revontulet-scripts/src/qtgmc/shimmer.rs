//! Telling shimmer from other changes.

use revontulet_api::Clip;
use revontulet_api::Result;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::SampleRead;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Extreme {
    Smallest,
    Largest,
}

impl Extreme {
    fn opposite(self) -> Self {
        match self {
            Self::Smallest => Self::Largest,
            Self::Largest => Self::Smallest,
        }
    }

    fn of(self, a: &Formula, b: Formula) -> Formula {
        match self {
            Self::Smallest => a.min(b),
            Self::Largest => a.max(b),
        }
    }

    /// Of two rows above, two below and the sample itself.
    fn of_column(self, clip: usize) -> Formula {
        let read = SampleRead::clip(clip);
        let rows = [-2, -1, 1, 2].map(|down| Formula::from(read.shifted(0, down)));
        rows.into_iter()
            .fold(read.into(), |sum, row| self.of(&sum, row))
    }
}

/// Keeps only those changes from `source` to `clip` that are a few rows high. Shimmer is thin.
/// Where a change is higher, something has moved and the mean went wrong, so `source` stays.
pub(super) fn only_thin(clip: Clip, source: &Clip) -> Result<Clip> {
    let change = Formula::clip(1) - Formula::clip(0) + 128.0;
    let change = clip
        .clone()
        .calculate([source.clone()], &PlaneFormulas::all(change))?;
    let [below, above] = [Extreme::Largest, Extreme::Smallest].map(|first| -> Result<Clip> {
        let grown = PlaneFormulas::all(first.of_column(0));
        let grown = change.clone().calculate([], &grown)?;
        let around = [[1.0, 1.0, 1.0], [1.0, 0.0, 1.0], [1.0, 1.0, 1.0]];
        let mean = SampleRead::clip(0).weighted(around) / 8.0;
        let soft = PlaneFormulas::all(first.of(&Formula::clip(0), mean));
        let soft = grown.calculate([], &soft)?;
        soft.calculate([], &PlaneFormulas::all(first.opposite().of_column(0)))
    });
    // What is left of high changes, both ways. Thin ones are gone.
    let back = Formula::clip(1).clamp(Formula::clip(2).min(128.0), Formula::clip(3).max(128.0));
    let formula = Formula::clip(0) + back - 128.0;
    clip.calculate([change, below?, above?], &PlaneFormulas::all(formula))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qtgmc::painted;

    #[test]
    fn only_thin_changes_stay() -> Result<()> {
        for change in [20.0, -20.0] {
            let source = painted::rows(1, |_, _| 100.0);
            let changed = painted::rows(1, move |_, y| {
                if y == 4 || y == 5 || (12..28).contains(&y) {
                    100.0 + change
                } else {
                    100.0
                }
            });
            let made = only_thin(changed, &source)?;
            for (y, found) in painted::column(&made, 0).into_iter().enumerate() {
                let is_thin = y == 4 || y == 5;
                let expected = if is_thin { 100.0 + change } else { 100.0 };
                // At the rims of the high one, a part of the change stays.
                let is_rim = (12..14).contains(&y) || (26..28).contains(&y);
                assert!(
                    is_rim || (found - expected).abs() < 0.02,
                    "row {y}: {found}, {expected}"
                );
            }
        }
        Ok(())
    }
}

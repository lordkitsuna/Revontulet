//! Telling the rows of the two fields apart in formulas.

use revontulet_filters::Condition;
use revontulet_filters::Formula;

/// Whether the sample is in the lower field: in the rows 1, 3, 5 and so on.
pub(crate) fn is_lower() -> Condition {
    let half = Formula::row() / 2.0;
    (&half - half.floor()).is_above(0.25)
}

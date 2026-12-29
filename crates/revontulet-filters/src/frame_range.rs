//! Ranges that scripts give, such as `10..` or `..=99`.

use std::ops::Bound;
use std::ops::Range;
use std::ops::RangeBounds;

use revontulet_api::Error;
use revontulet_api::Result;

/// The part of `0..count` that `range` stands for.
///
/// # Errors
/// If it is empty or reaches past `count`.
pub(crate) fn resolve(
    range: &impl RangeBounds<usize>,
    count: usize,
    filter: &'static str,
    argument: &'static str,
) -> Result<Range<usize>> {
    let start = match range.start_bound() {
        Bound::Included(start) => *start,
        Bound::Excluded(before) => before.saturating_add(1),
        Bound::Unbounded => 0,
    };
    let end = match range.end_bound() {
        Bound::Included(last) => last.saturating_add(1),
        Bound::Excluded(end) => *end,
        Bound::Unbounded => count,
    };
    if start >= end || end > count {
        return Err(Error::InvalidArgument {
            filter,
            argument,
            reason: format!("{start}..{end} is empty or not within 0..{count}"),
        });
    }
    Ok(start..end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_have_to_be_inside() {
        let resolve = |range: (Bound<usize>, Bound<usize>)| resolve(&range, 10, "test", "range");
        let all = (Bound::Unbounded, Bound::Unbounded);
        assert_eq!(resolve(all).expect("everything"), 0..10);
        let inclusive = (Bound::Excluded(1), Bound::Included(9));
        assert_eq!(resolve(inclusive).expect("up to the last"), 2..10);
        for wrong in [
            (Bound::Included(3), Bound::Excluded(3)),
            (Bound::Included(10), Bound::Unbounded),
            (Bound::Unbounded, Bound::Excluded(11)),
            (Bound::Unbounded, Bound::Included(usize::MAX)),
            (Bound::Excluded(usize::MAX), Bound::Unbounded),
        ] {
            assert!(resolve(wrong).is_err(), "{wrong:?} must be refused");
        }
    }
}

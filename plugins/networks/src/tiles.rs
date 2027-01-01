//! Cutting frames into parts that a GPU can take.

use crate::network::Fit;

/// The most tiles of a frame. A shader reads that many pictures at most.
const MOST_TILES: usize = 14;

/// A part of a row or column of samples.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Span {
    /// What the network gets.
    pub start: usize,
    pub end: usize,
    /// What is taken from its result.
    pub first: usize,
    pub last: usize,
    /// Whether the frame ends with it.
    pub is_last: bool,
}

/// All combinations of a span across and one down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Tiles {
    pub across: Vec<Span>,
    pub down: Vec<Span>,
}

impl Span {
    pub(crate) fn size(self) -> usize {
        self.end - self.start
    }

    /// The same span in a picture that is this many times as large.
    pub(crate) fn enlarged(self, times: usize) -> Self {
        Self {
            start: self.start * times,
            end: self.end * times,
            first: self.first * times,
            last: self.last * times,
            is_last: self.is_last,
        }
    }
}

/// Cuts `side` into `count` parts, whose ends are multiples of the step.
fn spans(side: usize, count: usize, fit: &Fit) -> Vec<Span> {
    let step = fit.step;
    // Samples beyond the frame repeat the last one.
    let whole = side.next_multiple_of(step).max(fit.least);
    // If it looks anywhere, each part gets all.
    let reach = fit
        .reach
        .map_or(whole, |reach| reach.next_multiple_of(step));
    let cut = |number: usize| (whole * number / count).next_multiple_of(step).min(whole);
    (0..count)
        .map(|number| Span {
            start: cut(number).saturating_sub(reach),
            end: (cut(number + 1) + reach).min(whole),
            first: cut(number),
            last: cut(number + 1).min(side),
            is_last: cut(number + 1) >= side,
        })
        .filter(|span| span.first < span.last)
        .collect()
}

impl Tiles {
    /// The sides of all that the network gets, with what is beyond the frame.
    pub(crate) fn whole(&self) -> [usize; 2] {
        let end = |spans: &[Span]| spans.iter().map(|span| span.end).max().unwrap_or_default();
        [end(&self.across), end(&self.down)]
    }

    /// The spans across and down of each tile, row by row.
    pub(crate) fn all(&self) -> impl Iterator<Item = [Span; 2]> {
        let row = |down: Span| self.across.iter().map(move |&across| [across, down]);
        self.down.iter().flat_map(move |&down| row(down))
    }

    /// `fit` says how the network takes frames, and `fits` whether a tile of this size can be
    /// used. `None` if the frame is too large.
    pub(crate) fn new(
        [width, height]: [usize; 2],
        fit: &Fit,
        fits: impl Fn([usize; 2]) -> bool,
    ) -> Option<Self> {
        let mut best: Option<(usize, Self)> = None;
        for columns in 1..=MOST_TILES {
            let across = spans(width, columns, fit);
            for rows in 1..=MOST_TILES / columns {
                let down = spans(height, rows, fit);
                let sizes = |across: &Span| {
                    let across = across.size();
                    down.iter().map(move |down| [across, down.size()])
                };
                if !across.iter().flat_map(sizes).all(&fits) {
                    continue;
                }
                let work = [&across, &down]
                    .map(|spans| -> usize { spans.iter().map(|span| span.size()).sum() });
                let work = work[0].saturating_mul(work[1]);
                if best.as_ref().is_none_or(|(least, _)| work < *least) {
                    best = Some((work, Self { across, down }));
                }
                // More rows would only be more work.
                break;
            }
        }
        best.map(|(_, tiles)| tiles)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIT: Fit = Fit {
        step: 8,
        least: 8,
        enlarges: 1,
        reach: Some(64),
    };

    fn up_to(most: usize) -> impl Fn([usize; 2]) -> bool {
        move |[width, height]| width * height <= most
    }

    #[test]
    fn small_frames_stay_whole() {
        let tiles = Tiles::new([101, 50], &FIT, up_to(10_000)).expect("it fits");
        let span = |end, last| Span {
            start: 0,
            end,
            first: 0,
            last,
            is_last: true,
        };
        assert_eq!(tiles.across, [span(104, 101)]);
        assert_eq!(tiles.down, [span(56, 50)]);
    }

    #[test]
    fn tiles_cover_a_frame_once() {
        for size in [[1920, 1080], [3840, 2160], [33, 1999], [1081, 7]] {
            let tiles = Tiles::new(size, &FIT, up_to(1 << 20)).expect("it fits");
            for (spans, side) in [&tiles.across, &tiles.down].into_iter().zip(size) {
                let mut next = 0;
                for span in spans {
                    assert_eq!(span.first, next, "{size:?}: {spans:?}");
                    next = span.last;
                    assert!(span.start.is_multiple_of(8) && span.end.is_multiple_of(8));
                    // All that the network looks at is there, or the frame ends.
                    assert!(span.start == 0 || span.first - span.start >= 64);
                    let end = side.next_multiple_of(8);
                    assert!(span.end == end || span.end - span.last >= 64);
                    assert!(span.end <= end && span.last <= side);
                }
                assert_eq!(next, side);
            }
            let largest = |spans: &[Span]| spans.iter().map(|span| span.size()).max();
            let most = largest(&tiles.across).zip(largest(&tiles.down));
            assert!(most.is_some_and(|(width, height)| width * height <= 1 << 20));
        }
    }

    #[test]
    fn networks_can_need_more_than_a_frame_has() {
        let fit = Fit { least: 40, ..FIT };
        let tiles = Tiles::new([17, 41], &fit, up_to(10_000)).expect("it fits");
        assert_eq!((tiles.across[0].end, tiles.down[0].end), (40, 48));
    }

    #[test]
    fn frames_stay_whole_if_all_of_them_counts() {
        let fit = Fit { reach: None, ..FIT };
        let tiles = Tiles::new([800, 80], &fit, up_to(64_000)).expect("it fits");
        assert_eq!(tiles.all().count(), 1);
        assert_eq!(Tiles::new([800, 88], &fit, up_to(64_000)), None);
    }

    #[test]
    fn frames_can_be_too_large() {
        assert_eq!(Tiles::new([100_000, 100_000], &FIT, up_to(1 << 20)), None);
        assert_eq!(Tiles::new([64, 64], &FIT, up_to(100)), None);
    }
}

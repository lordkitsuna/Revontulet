//! `Window`: which samples of a picture a layer makes each of its own from.

/// A window that moves over a picture. Numbers in pairs are those across and down.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Window {
    /// How many samples it covers.
    pub sides: [usize; 2],
    /// How far it moves from one to the next.
    pub stride: [usize; 2],
    /// How many samples it begins before the picture, and how many it may end behind it.
    pub before: [usize; 2],
    pub behind: [usize; 2],
}

impl Window {
    pub(crate) const fn square(side: usize, stride: usize, margin: usize) -> Self {
        Self {
            sides: [side; 2],
            stride: [stride; 2],
            before: [margin; 2],
            behind: [margin; 2],
        }
    }

    /// How many samples it covers in all.
    pub(crate) fn taps(self) -> usize {
        self.sides[0] * self.sides[1]
    }

    /// How many places it has in a picture of `size`. `None` if there is none.
    pub(crate) fn places(self, size: [usize; 2]) -> Option<[usize; 2]> {
        let count = |axis: usize| {
            let whole = size[axis] + self.before[axis] + self.behind[axis];
            let moves = whole.checked_sub(self.sides[axis])? / self.stride[axis];
            Some(moves + 1)
        };
        Some([count(0)?, count(1)?])
    }

    /// How large the picture is that has as many places for it as `size` has samples. What
    /// it covers beyond the margins is left out.
    pub(crate) fn covered(self, size: [usize; 2]) -> Option<[usize; 2]> {
        let count = |axis: usize| {
            let moves = size[axis].checked_sub(1)?.checked_mul(self.stride[axis])?;
            let whole = moves.checked_add(self.sides[axis])?;
            let left = whole.checked_sub(self.before[axis] + self.behind[axis])?;
            (left > 0).then_some(left)
        };
        Some([count(0)?, count(1)?])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_follow_from_the_window() {
        let same = Window::square(3, 1, 1);
        assert_eq!(same.places([7, 5]), Some([7, 5]), "a margin on each side");
        assert_eq!(Window::square(3, 1, 0).places([7, 5]), Some([5, 3]), "none");
        assert_eq!(Window::square(3, 2, 1).places([8, 7]), Some([4, 4]), "half");
        assert_eq!(Window::square(3, 1, 0).places([2, 5]), None, "too narrow");
        let double = Window::square(4, 2, 1);
        assert_eq!(double.covered([4, 3]), Some([8, 6]), "twice as large");
        assert_eq!(
            Window::square(4, 2, 3).covered([2, 9]),
            None,
            "nothing left"
        );
    }
}

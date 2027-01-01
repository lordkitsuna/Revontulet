//! `Layout`: how the sides of a table lie in the picture that holds its numbers.

/// A direction in a picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    Plane,
    Down,
    Across,
    /// For scores, where the other sample is in the window.
    FromDown,
    FromAcross,
}

/// A part of a place, as the tens are of a number: how many there are, and how far each goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Digit {
    pub side: Side,
    pub size: usize,
    pub stride: usize,
}

/// The digits of each side of a table, the largest first. A side of 1 has none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Layout {
    pub axes: Vec<Vec<Digit>>,
    /// How far the samples are moved to the left and up. Those that leave come in on the other
    /// side.
    pub roll: [usize; 2],
}

impl Digit {
    pub(super) fn new(side: Side, size: usize, stride: usize) -> Self {
        Self { side, size, stride }
    }
}

/// A side with all places in this direction.
pub(super) fn all(side: Side, size: usize) -> Vec<Digit> {
    tidy(&[Digit::new(side, size, 1)])
}

/// How many places a side has.
pub(super) fn length(axis: &[Digit]) -> usize {
    axis.iter().map(|digit| digit.size).product()
}

/// Joins digits that count on from each other, and leaves out those that are always 0.
fn tidy(digits: &[Digit]) -> Vec<Digit> {
    let mut made: Vec<Digit> = Vec::new();
    for &digit in digits.iter().filter(|digit| digit.size > 1) {
        match made.last_mut() {
            Some(last) if last.side == digit.side && last.stride == digit.size * digit.stride => {
                last.size *= digit.size;
                last.stride = digit.stride;
            }
            _ => made.push(digit),
        }
    }
    made
}

impl Layout {
    /// That of a picture as layers take it: one batch, planes, rows and columns.
    pub(super) fn of_picture([planes, height, width]: [usize; 3]) -> Self {
        let axes = vec![
            Vec::new(),
            all(Side::Plane, planes),
            all(Side::Down, height),
            all(Side::Across, width),
        ];
        Self { axes, roll: [0; 2] }
    }

    pub(super) fn shape(&self) -> Vec<usize> {
        self.axes.iter().map(|axis| length(axis)).collect()
    }

    /// The same numbers with other sides. `None` if a side would mix what is not together.
    pub(super) fn reshaped(&self, shape: &[usize]) -> Option<Self> {
        let mut digits = self.axes.iter().flatten().copied().collect::<Vec<_>>();
        // The next one is the last.
        digits.reverse();
        let mut axes = Vec::new();
        for &side in shape {
            let (mut left, mut axis) = (side, Vec::new());
            while left != 1 {
                let digit = digits.pop()?;
                if left.is_multiple_of(digit.size) {
                    left /= digit.size;
                    axis.push(digit);
                } else if left > 0 && digit.size.is_multiple_of(left) {
                    let rest = digit.size / left;
                    axis.push(Digit::new(digit.side, left, digit.stride * rest));
                    digits.push(Digit::new(digit.side, rest, digit.stride));
                    left = 1;
                } else {
                    return None;
                }
            }
            axes.push(tidy(&axis));
        }
        let roll = self.roll;
        digits.is_empty().then_some(Self { axes, roll })
    }

    /// Puts the sides in another order.
    pub(super) fn turned(&self, order: &[usize]) -> Option<Self> {
        let mut is_used = vec![false; self.axes.len()];
        for &axis in order {
            if std::mem::replace(is_used.get_mut(axis)?, true) {
                return None;
            }
        }
        if order.len() != self.axes.len() {
            return None;
        }
        let axes = order.iter().map(|&axis| self.axes[axis].clone()).collect();
        let roll = self.roll;
        Some(Self { axes, roll })
    }

    /// Whether the last side are the planes, and all of them.
    pub(super) fn ends_with_planes(&self, planes: usize) -> bool {
        self.axes.last() == Some(&all(Side::Plane, planes))
    }

    /// Where a number is in a table that is combined with this, whose sides may be 1. `place` says
    /// where it is in each direction. `shape` has as many sides as this.
    pub(super) fn place_in(&self, shape: &[usize], place: impl Fn(Side) -> usize) -> usize {
        let mut found = 0;
        for (axis, &side) in self.axes.iter().zip(shape) {
            let mut at = 0;
            if side > 1 {
                for digit in axis {
                    at = at * digit.size + place(digit.side) / digit.stride % digit.size;
                }
            }
            found = found * side + at;
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As a network cuts a picture into windows, and puts it together again.
    #[test]
    fn windows_are_digits() {
        let picture = Layout::of_picture([6, 16, 24]);
        let last = picture.turned(&[0, 2, 3, 1]).expect("four sides");
        assert!(last.ends_with_planes(6), "{last:?}");
        let blocks = last.reshaped(&[1, 2, 8, 3, 8, 6]).expect("it fits");
        let blocks = blocks.turned(&[0, 1, 3, 2, 4, 5]).expect("six sides");
        let windows = blocks.reshaped(&[6, 64, 6]).expect("it fits");
        let expected = [
            vec![Digit::new(Side::Down, 2, 8), Digit::new(Side::Across, 3, 8)],
            vec![Digit::new(Side::Down, 8, 1), Digit::new(Side::Across, 8, 1)],
            vec![Digit::new(Side::Plane, 6, 1)],
        ];
        assert_eq!(windows.axes, expected);
        let blocks = windows.reshaped(&[1, 2, 3, 8, 8, 6]).expect("it fits");
        let blocks = blocks.turned(&[0, 1, 3, 2, 4, 5]).expect("six sides");
        let whole = blocks.reshaped(&[1, 16, 24, 6]).expect("it fits");
        assert_eq!(whole, last, "all is where it was");
        assert_eq!(last.reshaped(&[1, 16, 25, 6]), None, "another size");
        assert_eq!(windows.reshaped(&[6, 48, 8]), None, "samples with planes");
        assert_eq!(windows.turned(&[0, 1, 1]), None, "one side twice");
    }

    #[test]
    fn places_in_tables_are_found() {
        let layout = Layout {
            axes: vec![
                vec![Digit::new(Side::Down, 3, 4), Digit::new(Side::Plane, 2, 5)],
                all(Side::Across, 7),
            ],
            roll: [0; 2],
        };
        let place = |side| match side {
            Side::Down => 9,
            Side::Plane => 5,
            _ => 6,
        };
        assert_eq!(layout.place_in(&[6, 7], place), (2 * 2 + 1) * 7 + 6);
        assert_eq!(layout.place_in(&[1, 7], place), 6, "one for all");
    }
}

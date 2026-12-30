//! Finding blocks that look alike on the CPU.

use super::plane::Levels;
use super::settings::Bm3dSettings;
use super::settings::SIZE;

/// How many blocks a group has.
pub(crate) const MEMBERS: usize = 8;

/// Two samples are never more levels apart than this. So the sum for a block is 2^24 at most,
/// and floats have all whole numbers up to there.
pub(crate) const MAX_DIFFERENCE: i16 = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    pub x: usize,
    pub y: usize,
    /// The number of its frame among those to look at.
    pub frame: usize,
}

/// How to look for blocks.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Search {
    pub range: usize,
    pub followed: usize,
    pub followed_range: usize,
}

impl Search {
    pub(crate) fn new(settings: &Bm3dSettings) -> Self {
        Self {
            range: settings.range,
            followed: settings.followed,
            followed_range: settings.followed_range,
        }
    }
}

/// The best blocks so far, the best one first.
#[derive(Clone, Copy)]
struct Best {
    /// The sum of the squares of all differences.
    differences: [i32; MEMBERS],
    places: [Place; MEMBERS],
}

impl Best {
    /// `place` stands for blocks that are not found.
    fn new(place: Place) -> Self {
        Self {
            differences: [i32::MAX; MEMBERS],
            places: [place; MEMBERS],
        }
    }

    /// Of blocks that are equally good, the first one stays before the others.
    fn insert(&mut self, difference: i32, place: Place) {
        let worse = |other: &i32| difference < *other;
        if let Some(at) = self.differences.iter().position(worse) {
            self.differences[at..].rotate_right(1);
            self.places[at..].rotate_right(1);
            self.differences[at] = difference;
            self.places[at] = place;
        }
    }

    /// Looks at all blocks up to `range` rows and columns from `around`.
    fn search(&mut self, block: &[[i16; SIZE]; SIZE], plane: &Levels, around: Place, range: usize) {
        let height = plane.samples.len() / plane.width;
        let places = |middle: usize, length: usize| {
            middle.saturating_sub(range)..=(middle + range).min(length - SIZE)
        };
        for y in places(around.y, height) {
            for x in places(around.x, plane.width) {
                let mut sums = [0; SIZE];
                for (row, own) in block.iter().enumerate() {
                    let other = plane.part(x, y + row);
                    for ((sum, own), other) in sums.iter_mut().zip(own).zip(other) {
                        let difference = (own - other).abs().min(MAX_DIFFERENCE);
                        *sum += i32::from(difference) * i32::from(difference);
                    }
                }
                let difference = sums.iter().sum();
                self.insert(difference, Place { x, y, ..around });
            }
        }
    }
}

/// The blocks most alike the one at `own`, which is always one of them.
pub(crate) fn alike(planes: &[Levels], own: Place, search: Search) -> [Place; MEMBERS] {
    let block: [_; SIZE] = std::array::from_fn(|row| *planes[own.frame].part(own.x, own.y + row));
    let mut best = Best::new(own);
    best.search(&block, &planes[own.frame], own, search.range);
    let first = best;
    let before = (0..own.frame).rev().collect::<Vec<_>>();
    let after = (own.frame + 1..planes.len()).collect::<Vec<_>>();
    for frames in [before, after] {
        let mut last = first;
        for frame in frames {
            let mut found = Best::new(Place { frame, ..own });
            for around in &last.places[..search.followed] {
                let around = Place { frame, ..*around };
                found.search(&block, &planes[frame], around, search.followed_range);
            }
            for at in 0..search.followed {
                best.insert(found.differences[at], found.places[at]);
            }
            last = found;
        }
    }
    let mut places = best.places;
    if !places.contains(&own) {
        places.rotate_right(1);
        places[0] = own;
    }
    places
}

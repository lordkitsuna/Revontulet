//! Where the pictures between passes go in memory.
//!
//! All passes are known before the first one runs. So the largest picture can get its place first,
//! and smaller ones go where larger ones are not there yet or not needed any more.

use std::ops::Range;

/// A picture that takes memory from its first use to its last one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Lifetime {
    /// In bytes.
    pub(crate) size: usize,
    /// The numbers of the passes.
    pub(crate) first: usize,
    pub(crate) last: usize,
}

/// Where a picture is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) block: usize,
    pub(crate) offset: usize,
}

/// Pieces of memory, and the place of each picture in them.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Placement {
    /// Their sizes. No piece is larger than the largest picture in it, since GPUs limit how much
    /// memory there can be in one.
    pub(crate) blocks: Vec<usize>,
    /// `None` for pictures that take no memory.
    pub(crate) places: Vec<Option<Place>>,
}

/// A picture that has its place in a block.
struct Placed {
    lifetime: Lifetime,
    bytes: Range<usize>,
}

/// The first gap of `size` bytes, among pictures that are there at the same time as `lifetime`.
fn gap(placed: &[Placed], lifetime: Lifetime, capacity: usize, alignment: usize) -> Option<usize> {
    let is_there = |other: &&Placed| {
        other.lifetime.first <= lifetime.last && lifetime.first <= other.lifetime.last
    };
    let mut taken: Vec<&Range<usize>> = Vec::new();
    taken.extend(placed.iter().filter(is_there).map(|other| &other.bytes));
    taken.sort_unstable_by_key(|bytes| bytes.start);
    let mut offset: usize = 0;
    for bytes in taken {
        if bytes.start.saturating_sub(offset) >= lifetime.size {
            break;
        }
        offset = offset.max(bytes.end.next_multiple_of(alignment));
    }
    let end = offset.checked_add(lifetime.size)?;
    (end <= capacity).then_some(offset)
}

/// Finds places so that no two pictures share bytes at the same time. `None` is a picture that no
/// pass uses. Places begin at multiples of `alignment`.
pub(crate) fn place(pictures: &[Option<Lifetime>], alignment: usize) -> Placement {
    let mut order: Vec<(usize, Lifetime)> = Vec::new();
    for (number, lifetime) in pictures.iter().enumerate() {
        order.extend(lifetime.map(|lifetime| (number, lifetime)));
    }
    order.sort_by_key(|(_, lifetime)| std::cmp::Reverse(lifetime.size));
    let mut placement = Placement {
        blocks: Vec::new(),
        places: vec![None; pictures.len()],
    };
    let mut blocks: Vec<Vec<Placed>> = Vec::new();
    for (number, lifetime) in order {
        let found = blocks.iter().zip(&placement.blocks).enumerate();
        let found = found
            .filter_map(|(block, (placed, &capacity))| {
                let offset = gap(placed, lifetime, capacity, alignment)?;
                Some(Place { block, offset })
            })
            .next();
        let place = found.unwrap_or_else(|| {
            blocks.push(Vec::new());
            placement.blocks.push(lifetime.size);
            Place {
                block: blocks.len() - 1,
                offset: 0,
            }
        });
        blocks[place.block].push(Placed {
            lifetime,
            bytes: place.offset..place.offset + lifetime.size,
        });
        placement.places[number] = Some(place);
    }
    placement
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lifetime(size: usize, first: usize, last: usize) -> Option<Lifetime> {
        Some(Lifetime { size, first, last })
    }

    fn at(block: usize, offset: usize) -> Option<Place> {
        Some(Place { block, offset })
    }

    #[test]
    fn small_pictures_go_where_large_ones_were() {
        let pictures = [
            lifetime(1000, 0, 1),
            lifetime(300, 2, 5),
            None,
            lifetime(300, 3, 4),
            // Used while the first one still is.
            lifetime(10, 1, 2),
        ];
        let placement = place(&pictures, 256);
        assert_eq!(placement.blocks, [1000, 10]);
        let expected = [at(0, 0), at(0, 0), None, at(0, 512), at(1, 0)];
        assert_eq!(placement.places, expected);
    }

    #[test]
    fn pictures_of_the_same_time_never_share() {
        // Numbers that look random.
        let number = |seed: usize| seed * 7919 % 1009;
        let pictures: Vec<_> = (0..200)
            .map(|seed| {
                let first = number(seed) % 50;
                let last = first + number(seed + 300) % 8;
                lifetime(1 + number(seed + 600), first, last)
            })
            .collect();
        let placement = place(&pictures, 16);
        let bytes = |number: usize| {
            let place = placement.places[number].expect("it is used");
            let size = pictures[number].expect("it is used").size;
            assert!(place.offset.is_multiple_of(16));
            assert!(place.offset + size <= placement.blocks[place.block]);
            (place.block, place.offset..place.offset + size)
        };
        for (one, a) in pictures.iter().enumerate() {
            for (other, b) in pictures.iter().enumerate().skip(one + 1) {
                let (a, b) = (a.expect("it is used"), b.expect("it is used"));
                let (block, own) = bytes(one);
                let (other_block, others) = bytes(other);
                let together = a.first <= b.last && b.first <= a.last;
                let share =
                    block == other_block && own.start < others.end && others.start < own.end;
                assert!(!(together && share), "{a:?} and {b:?} share memory");
            }
        }
    }
}

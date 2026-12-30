//! Removing noise from a group of blocks on the CPU.

use super::cosines;
use super::cosines::Lanes;
use super::cosines::Waves;
use super::matching::MEMBERS;
use super::matching::Place;
use super::plane::Plane;
use super::settings::SIZE;

/// The rows of all blocks, one block after the other.
pub(crate) type Group = [Lanes; MEMBERS * SIZE];

/// How strong a frequency is noise at most, as a multiple of `sigma`. The original has it
/// for noise of one colour.
const LIMIT: f32 = 2.7 * NOISE;
/// The same for noise on average.
const NOISE: f32 = 0.75;

/// The least strength of a frequency to keep.
pub(crate) fn limit(sigma: f32) -> f32 {
    sigma * LIMIT
}

/// The power of the noise in each frequency.
pub(crate) fn noise_power(sigma: f32) -> f32 {
    (sigma * NOISE) * (sigma * NOISE)
}

pub(crate) fn read(planes: &[Plane], places: &[Place; MEMBERS]) -> Group {
    std::array::from_fn(|at| {
        let place = places[at / SIZE];
        *planes[place.frame].part(place.x, place.y + at % SIZE)
    })
}

fn forward(waves: &Waves, group: &mut Group) {
    for block in (0..group.len()).step_by(SIZE) {
        cosines::forward(waves, group, block, 1);
        cosines::turn_over(group, block);
        cosines::forward(waves, group, block, 1);
    }
    for row in 0..SIZE {
        cosines::forward(waves, group, row, SIZE);
    }
}

fn back(waves: &Waves, group: &mut Group) {
    for row in 0..SIZE {
        cosines::back(waves, group, row, SIZE);
    }
    for block in (0..group.len()).step_by(SIZE) {
        cosines::back(waves, group, block, 1);
        cosines::turn_over(group, block);
        cosines::back(waves, group, block, 1);
    }
}

/// Removes all weak frequencies but the first, which is the mean. Returns how much the group
/// counts: the more it kept, the more noise is left in it.
pub(crate) fn remove_weak(waves: &Waves, group: &mut Group, limit: f32) -> f32 {
    forward(waves, group);
    let mean = group[0][0];
    let mut kept = [0_u16; SIZE];
    // A mean is kept even if it is no number.
    group[0][0] = f32::MAX;
    for numbers in group.iter_mut() {
        for (number, kept) in numbers.iter_mut().zip(&mut kept) {
            let is_strong = number.abs() >= limit;
            *kept += u16::from(is_strong);
            *number = if is_strong { *number } else { 0.0 };
        }
    }
    group[0][0] = mean;
    back(waves, group);
    1.0 / f32::from(kept.iter().sum::<u16>())
}

/// Weakens each frequency by how much of it is noise, going by `basic`. Returns how much the
/// group counts.
pub(crate) fn weaken(waves: &Waves, group: &mut Group, basic: &mut Group, noise: f32) -> f32 {
    forward(waves, group);
    forward(waves, basic);
    let mean = group[0][0];
    let mut squares = [0.0; SIZE];
    for (numbers, basic) in group.iter_mut().zip(basic.iter()) {
        for ((number, basic), square) in numbers.iter_mut().zip(basic).zip(&mut squares) {
            let factor = basic * basic / (basic * basic + noise);
            *square += factor * factor;
            *number *= factor;
        }
    }
    // The mean stays as it is.
    let first = basic[0][0] * basic[0][0];
    let first = first / (first + noise);
    squares[0] += 1.0 - first * first;
    group[0][0] = mean;
    back(waves, group);
    1.0 / squares.iter().sum::<f32>()
}

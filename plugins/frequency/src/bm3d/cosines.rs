//! The cosine transform of 8 numbers.

use std::f64::consts::PI;

/// How many blocks' rows or columns go through at once.
pub(crate) type Lanes = [f32; 8];

/// The waves: a row for each frequency. Its rows are at right angles and of length 1, so
/// turned over it transforms back.
pub(crate) type Waves = [[f32; 8]; 8];

pub(crate) fn waves() -> Waves {
    let wave = |frequency: usize, place: usize| {
        let strength: f64 = if frequency == 0 { 0.125 } else { 0.25 };
        strength.sqrt() * (PI * (place as f64 + 0.5) * frequency as f64 / 8.0).cos()
    };
    std::array::from_fn(|frequency| std::array::from_fn(|place| wave(frequency, place) as f32))
}

fn added(into: &mut Lanes, factor: f32, numbers: &Lanes) {
    for (sum, number) in into.iter_mut().zip(numbers) {
        *sum += factor * number;
    }
}

/// Transforms the numbers at `start` and each `stride` after it.
///
/// Even waves are the same from both ends, and odd ones the opposite. So sums and
/// differences of numbers as far from the ends need half the work.
pub(crate) fn forward(waves: &Waves, data: &mut [Lanes; 64], start: usize, stride: usize) {
    let mut halves = [[[0.0; 8]; 4]; 2];
    for near in 0..4 {
        let one = &data[start + near * stride];
        let other = &data[start + (7 - near) * stride];
        for lane in 0..8 {
            halves[0][near][lane] = one[lane] + other[lane];
            halves[1][near][lane] = one[lane] - other[lane];
        }
    }
    for (frequency, wave) in waves.iter().enumerate() {
        let mut sum = [0.0; 8];
        for (factor, numbers) in wave.iter().zip(&halves[frequency % 2]) {
            added(&mut sum, *factor, numbers);
        }
        data[start + frequency * stride] = sum;
    }
}

/// Undoes [`forward`].
pub(crate) fn back(waves: &Waves, data: &mut [Lanes; 64], start: usize, stride: usize) {
    let mut halves = [[[0.0; 8]; 4]; 2];
    for (frequency, wave) in waves.iter().enumerate() {
        let numbers = &data[start + frequency * stride];
        for (sum, factor) in halves[frequency % 2].iter_mut().zip(wave) {
            added(sum, *factor, numbers);
        }
    }
    for near in 0..4 {
        for lane in 0..8 {
            let (even, odd) = (halves[0][near][lane], halves[1][near][lane]);
            data[start + near * stride][lane] = even + odd;
            data[start + (7 - near) * stride][lane] = even - odd;
        }
    }
}

/// Swaps rows and columns of the block at `start`.
pub(crate) fn turn_over(data: &mut [Lanes; 64], start: usize) {
    for row in 0..8 {
        for column in 0..row {
            let one = data[start + row][column];
            data[start + row][column] = data[start + column][row];
            data[start + column][row] = one;
        }
    }
}

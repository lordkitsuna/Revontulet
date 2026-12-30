//! A fast Fourier transform of any size on the CPU.

use crate::complex::Complex;
use crate::complex::Factor;

/// Whether to take numbers apart into frequencies or to put them together. Doing both
/// multiplies all numbers by the size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Direction {
    Forward,
    Back,
}

/// The transform for one size.
pub(crate) struct Fourier {
    size: usize,
    /// Their product is the size.
    radices: Vec<usize>,
    /// 1 turned by each multiple of a `size`th of a circle, forward.
    turns: Vec<Factor>,
}

impl Fourier {
    pub(crate) fn new(size: usize) -> Self {
        let mut radices = Vec::new();
        let mut rest = size;
        while rest.is_multiple_of(4) {
            radices.push(4);
            rest /= 4;
        }
        let mut radix = 2;
        while rest > 1 {
            while rest.is_multiple_of(radix) {
                radices.push(radix);
                rest /= radix;
            }
            radix += 1;
        }
        Self {
            size,
            radices,
            turns: (0..size)
                .map(|step| Factor::turn(-(step as f64) / size as f64))
                .collect(),
        }
    }

    fn turn(&self, step: usize, direction: Direction) -> Factor {
        let turn = self.turns[step % self.size];
        match direction {
            Direction::Forward => turn,
            Direction::Back => turn.conjugate(),
        }
    }

    /// Transforms `width` lists of numbers at once: `data` has the first number of each,
    /// then the second, and so on. `spare` is as long as `data`.
    pub(crate) fn run(&self, data: &mut [Complex], spare: &mut [Complex], direction: Direction) {
        // Stockham's way: each step reads one buffer and writes the other in the order that
        // the next one needs.
        let mut stride = data.len() / self.size;
        let mut left = self.size;
        let (mut from, mut to) = (&mut *data, &mut *spare);
        for &radix in &self.radices {
            let part = left / radix;
            // One turn of these steps is a turn of the smaller transform.
            let scale = self.size / left;
            for at in 0..part {
                for place in 0..stride {
                    let read = |k: usize| &from[place + stride * (at + k * part)];
                    let mut write = |k: usize, value: Complex| {
                        let turned = if at == 0 || k == 0 {
                            value
                        } else {
                            value.times(self.turn(at * k * scale, direction))
                        };
                        to[place + stride * (radix * at + k)] = turned;
                    };
                    match radix {
                        2 => {
                            write(0, read(0).plus(read(1)));
                            write(1, read(0).minus(read(1)));
                        }
                        4 => {
                            let (even, odd) = (read(0).plus(read(2)), read(1).plus(read(3)));
                            let straight = read(0).minus(read(2));
                            let mut turned = read(1).minus(read(3)).turned();
                            if direction == Direction::Forward {
                                turned = Complex::ZERO.minus(&turned);
                            }
                            write(0, even.plus(&odd));
                            write(1, straight.plus(&turned));
                            write(2, even.minus(&odd));
                            write(3, straight.minus(&turned));
                        }
                        _ => {
                            let whole = self.size / radix;
                            for k in 0..radix {
                                let mut sum = *read(0);
                                for other in 1..radix {
                                    let turn = self.turn(k * other * whole, direction);
                                    sum = sum.plus(&read(other).times(turn));
                                }
                                write(k, sum);
                            }
                        }
                    }
                }
            }
            left = part;
            stride *= radix;
            std::mem::swap(&mut from, &mut to);
        }
        if !self.radices.len().is_multiple_of(2) {
            data.copy_from_slice(spare);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Direction;
    use super::Fourier;
    use crate::complex::Complex;
    use crate::complex::Factor;

    /// Against the sum that defines the transform, for three lists at once.
    #[test]
    fn all_sizes_equal_the_definition() {
        const WIDTH: usize = 3;
        for size in 1..=64 {
            let mut data = vec![Complex::ZERO; size * WIDTH];
            for (at, number) in data.iter_mut().enumerate() {
                number.real[5] = ((at * 37 + 11) % 101) as f32 / 101.0;
                number.imaginary[5] = ((at * 53 + 7) % 103) as f32 / 103.0;
            }
            let fourier = Fourier::new(size);
            let mut spare = data.clone();
            for direction in [Direction::Forward, Direction::Back] {
                let sign = if direction == Direction::Forward {
                    -1.0
                } else {
                    1.0
                };
                let mut expected = vec![Complex::ZERO; size * WIDTH];
                for (at, sum) in expected.iter_mut().enumerate() {
                    for other in 0..size {
                        let share = ((at / WIDTH * other) % size) as f64 / size as f64;
                        let turned =
                            data[other * WIDTH + at % WIDTH].times(Factor::turn(sign * share));
                        *sum = sum.plus(&turned);
                    }
                }
                fourier.run(&mut data, &mut spare, direction);
                for (found, expected) in data.iter().zip(&expected) {
                    let real = found.real[5] - expected.real[5];
                    let imaginary = found.imaginary[5] - expected.imaginary[5];
                    let most = 1e-5 * (size * size) as f32;
                    assert!(real.abs() < most && imaginary.abs() < most, "size {size}");
                }
            }
        }
    }
}

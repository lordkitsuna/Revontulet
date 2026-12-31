//! Removing noise from a group by weighted nuclear norm minimization, after VapourSynth-WNNM.
//!
//! Alike blocks are nearly the sum of a few pictures that all of them have, each more or less.
//! Noise is in all possible ones evenly. So the strong ones are kept and the weak ones removed.
//! In numbers: the blocks are the columns of a matrix, and these pictures come from its singular
//! values. The squares of those are the eigenvalues of a matrix of only 8x8, with the products of
//! all pairs of blocks. From these comes how to mix the blocks to get the cleaned ones.

use super::group::Group;
use super::grouping::LowRank;
use super::matching::MEMBERS;
use super::settings::SIZE;

type Matrix = [[f64; MEMBERS]; MEMBERS];

/// How often to go over all pairs. After about 5 times nothing changes any more.
const SWEEPS: usize = 8;

/// The square of a singular value that is still noise.
pub(crate) fn limit(sigma: f32) -> f32 {
    8.0 * (2.0 * MEMBERS as f32).sqrt() * sigma * sigma
}

/// Returns how much the group counts. `middle` is what a sample without any signal is, so 0 but
/// for U and V in whole numbers. Otherwise it would count as something that the blocks share.
pub(crate) fn remove(group: &mut Group, middle: f32, limit: f32, low_rank: LowRank) -> f32 {
    let mut numbers = [[[0.0; MEMBERS]; SIZE]; SIZE];
    let mut means = [[f64::from(middle); SIZE]; SIZE];
    let mut products = [[0.0; MEMBERS]; MEMBERS];
    for (row, (numbers, means)) in numbers.iter_mut().zip(&mut means).enumerate() {
        for (column, (blocks, mean)) in numbers.iter_mut().zip(means).enumerate() {
            *blocks = samples(group, row, column);
            if low_rank.keeps_mean {
                *mean = blocks.iter().sum::<f64>() / MEMBERS as f64;
            }
            *blocks = blocks.map(|sample| sample - *mean);
            for (products, one) in products.iter_mut().zip(*blocks) {
                for (product, other) in products.iter_mut().zip(*blocks) {
                    *product += one * other;
                }
            }
        }
    }
    let (mix, count) = mix(products, limit, low_rank);
    for (row, (numbers, means)) in numbers.iter().zip(&means).enumerate() {
        for (column, (blocks, mean)) in numbers.iter().zip(means).enumerate() {
            for (block, factors) in mix.iter().enumerate() {
                let sum: f64 = blocks.iter().zip(factors).map(|(a, b)| a * b).sum();
                group[block * SIZE + row][column] = (sum + mean) as f32;
            }
        }
    }
    if low_rank.weighs_groups && count > 0 {
        1.0 / f32::from(count)
    } else {
        1.0
    }
}

/// One sample of each block.
fn samples(group: &Group, row: usize, column: usize) -> [f64; MEMBERS] {
    std::array::from_fn(|block| f64::from(group[block * SIZE + row][column]))
}

/// How much of each block is in each cleaned one, and how many pictures were kept. `products` are
/// those of all pairs of blocks, each added up over all samples.
fn mix(mut products: Matrix, limit: f32, low_rank: LowRank) -> (Matrix, u8) {
    let vectors = eigenvectors(&mut products);
    let values: [f64; MEMBERS] = std::array::from_fn(|at| products[at][at]);
    let mut first = 0;
    for (at, value) in values.iter().enumerate() {
        if *value > values[first] {
            first = at;
        }
    }
    let mut mix = [[0.0; MEMBERS]; MEMBERS];
    let mut count = 0;
    for (at, value) in values.into_iter().enumerate() {
        // The strongest is what all blocks have in common, unless their mean was set aside.
        let factor = if at == first && !low_rank.keeps_mean {
            1.0
        } else if value > f64::from(limit) {
            0.5 + 0.5 * (1.0 - f64::from(limit) / value).sqrt()
        } else {
            continue;
        };
        count += 1;
        for (row, mix) in mix.iter_mut().enumerate() {
            for (column, mix) in mix.iter_mut().enumerate() {
                *mix += factor * vectors[row][at] * vectors[column][at];
            }
        }
    }
    (mix, count)
}

/// By the method of Jacobi: it turns pairs of rows and columns until only the diagonal is left,
/// which then has the eigenvalues. The columns of the result are their vectors.
fn eigenvectors(matrix: &mut Matrix) -> Matrix {
    let mut vectors = [[0.0; MEMBERS]; MEMBERS];
    for (at, row) in vectors.iter_mut().enumerate() {
        row[at] = 1.0;
    }
    let sum: f64 = (0..MEMBERS).map(|at| matrix[at][at]).sum();
    for _ in 0..SWEEPS {
        for one in 0..MEMBERS {
            for other in one + 1..MEMBERS {
                let product = matrix[one][other];
                if product.abs() <= 1e-15 * sum {
                    continue;
                }
                let slope = (matrix[other][other] - matrix[one][one]) / (2.0 * product);
                let tangent = slope.signum() / (slope.abs() + (slope * slope + 1.0).sqrt());
                let cosine = 1.0 / (tangent * tangent + 1.0).sqrt();
                let turn = [cosine, tangent * cosine];
                turn_columns(matrix, one, other, turn);
                turn_columns(&mut vectors, one, other, turn);
                for at in 0..MEMBERS {
                    let (first, last) = (matrix[one][at], matrix[other][at]);
                    matrix[one][at] = turn[0] * first - turn[1] * last;
                    matrix[other][at] = turn[1] * first + turn[0] * last;
                }
            }
        }
    }
    vectors
}

fn turn_columns(matrix: &mut Matrix, one: usize, other: usize, [cosine, sine]: [f64; 2]) {
    for row in matrix {
        let (first, last) = (row[one], row[other]);
        row[one] = cosine * first - sine * last;
        row[other] = sine * first + cosine * last;
    }
}

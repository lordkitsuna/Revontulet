//! Random numbers that are the same on the CPU and the GPU, in any order.

/// WGSL for `random(x, y, seed)`, the same as [`random`].
pub(crate) const TEXT: &str = "
fn mixed(number: u32) -> u32 {
    var bits = number;
    bits = (bits ^ (bits >> 16u)) * 0x7feb352du;
    bits = (bits ^ (bits >> 15u)) * 0x846ca68bu;
    return bits ^ (bits >> 16u);
}

fn random(x: i32, y: i32, seed: u32) -> u32 {
    return mixed((bitcast<u32>(x) * 0x9e3779b1u) ^ mixed(bitcast<u32>(y) + seed));
}
";

/// Spreads a number over all 32 bits, with constants from the public domain
/// project `hash-prospector`.
pub(crate) fn mixed(number: u32) -> u32 {
    let bits = (number ^ (number >> 16)).wrapping_mul(0x7feb_352d);
    let bits = (bits ^ (bits >> 15)).wrapping_mul(0x846c_a68b);
    bits ^ (bits >> 16)
}

/// 32 random bits for a place. `seed` should come from [`seed`], as neighbouring
/// ones only move the result by a row.
pub(crate) fn random(x: i32, y: i32, seed: u32) -> u32 {
    let row = mixed(y.cast_unsigned().wrapping_add(seed));
    // With a sum instead, rows would share stretches of numbers.
    mixed(x.cast_unsigned().wrapping_mul(0x9e37_79b1) ^ row)
}

/// A seed for [`random`] from numbers that may be small or equal. `purpose` keeps
/// filters with the same seed apart.
pub(crate) fn seed(purpose: u32, number: u32) -> u32 {
    mixed(purpose ^ mixed(number.wrapping_add(purpose)))
}

/// How many bits pick an entry of [`normal_table`].
pub(crate) const TABLE_BITS: u32 = 12;

/// Values of the normal distribution with a standard deviation of
/// `deviation`, equally likely and in ascending order. The outermost are 3.7
/// deviations from 0.
pub(crate) fn normal_table(deviation: f32) -> Vec<f32> {
    const LENGTH: usize = 1 << TABLE_BITS;
    const STEP: f64 = 1.0 / 1024.0;
    let density = |x: f64| (-0.5 * x * x).exp() / std::f64::consts::TAU.sqrt();
    let mut half = Vec::with_capacity(LENGTH / 2);
    // The share of values below `x`, by adding up thin slices from the middle.
    let (mut x, mut share) = (0.0, 0.5);
    for index in LENGTH / 2..LENGTH {
        let wanted = (index as f64 + 0.5) / LENGTH as f64;
        let mut slice = density(x + 0.5 * STEP) * STEP;
        while share + slice < wanted {
            x += STEP;
            share += slice;
            slice = density(x + 0.5 * STEP) * STEP;
        }
        half.push(x + STEP * (wanted - share) / slice);
    }
    let squares: f64 = half.iter().map(|value| value * value).sum();
    let scale = f64::from(deviation) / (squares / half.len() as f64).sqrt();
    let upper = half.iter().map(|value| (value * scale) as f32);
    let lower = half.iter().rev().map(|value| (-value * scale) as f32);
    lower.chain(upper).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_a_normal_distribution() {
        let table = normal_table(2.0);
        assert_eq!(table.len(), 1 << TABLE_BITS);
        assert!(table.is_sorted());
        let within = |limit: f32| {
            let count = table.iter().filter(|value| value.abs() < limit).count();
            count as f64 / table.len() as f64
        };
        // Shares within one, two and three deviations.
        for (limit, share) in [(2.0, 0.6827), (4.0, 0.9545), (6.0, 0.9973)] {
            assert!((within(limit) - share).abs() < 0.001, "{limit}");
        }
        let squares: f32 = table.iter().map(|value| value * value).sum();
        assert!((squares / table.len() as f32 - 4.0).abs() < 0.001);
    }

    #[test]
    fn neighbours_have_nothing_in_common() {
        let bit_count = |bits: u32| f64::from(bits.count_ones());
        let mut changed = 0.0;
        for x in 0..1000 {
            let here = random(x, 7, 1);
            changed += bit_count(here ^ random(x + 1, 7, 1));
            changed += bit_count(here ^ random(x, 8, 1));
            changed += bit_count(here ^ random(x, 7, 2));
        }
        // Half of the 32 bits.
        assert!((changed / 3000.0 - 16.0).abs() < 0.3);
    }
}

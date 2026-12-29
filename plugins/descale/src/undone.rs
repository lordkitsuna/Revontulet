//! Undoing an enlargement in one direction.
//!
//! An enlargement is a matrix A that makes large rows from small ones. The best
//! guess for the small row is the one whose enlargement has the least squared
//! error: it solves `transpose(A) A small = transpose(A) large`. Descale by
//! Frechdachs (MIT licence) does this for each row, one sample after the other. A
//! GPU cannot work like that. So this finds, for each small sample, what each
//! large one counts for it. Far away that is next to nothing, and left out.

use std::sync::Arc;

use revontulet_api::PlaneSize;

use crate::enlargement::Enlargement;
use crate::samples::Samples;
use crate::step_filter::Rule;

/// Weights below this are left out.
const SMALLEST_WEIGHT: f64 = 1e-6;
/// Solving stops where numbers stay below this.
const NEGLIGIBLE: f64 = 1e-9;
/// The most large samples that count for one small sample.
const MAX_REACH: usize = 1024;
/// How much the weights of a small sample may add up to, without their signs:
/// noise can grow by this much. Up to 5 is normal, and 41 happens if a picture was
/// enlarged by a thousandth only.
const MAX_GAIN: f64 = 100.0;
/// A small sample is lost if the large ones have less than this part of what they
/// have of others on average. That happens at the ends of an area, and finding
/// such samples would make noise much stronger.
const LEAST_SHARE: f64 = 0.01;

/// Why an enlargement cannot be undone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unsolvable {
    /// Too many samples count for one.
    TooFar,
    /// Next to nothing tells small samples apart.
    TooWeak,
}

/// What large samples count for each small one.
#[derive(Clone, Debug)]
pub(crate) struct Weights {
    /// How many large samples count for one small sample.
    reach: usize,
    /// For each small sample, the first large one that counts, then `reach`
    /// weights.
    table: Arc<[f32]>,
}

/// The matrix `transpose(A) A` as the product `transpose(U) D U`. It is
/// symmetric, and only a band around its diagonal is not 0.
struct Band {
    /// Entries of a row, from the diagonal to the right.
    width: usize,
    /// All rows. The diagonal has 1 / D. The others have U.
    rows: Vec<f64>,
}

impl Band {
    /// `None` if small samples cannot be told apart at all.
    fn new(count: usize, support: usize, sources: &[Vec<(usize, f64)>]) -> Option<Self> {
        let width = (2 * support).min(count);
        let mut rows = vec![0.0; count * width];
        for sources in sources {
            for &(one, weight) in sources {
                for &(other, other_weight) in sources {
                    if other >= one {
                        rows[one * width + other - one] += weight * other_weight;
                    }
                }
            }
        }
        for start in (0..rows.len()).step_by(width) {
            let (row, below) = rows[start..].split_at_mut(width);
            if row[0] < NEGLIGIBLE {
                return None;
            }
            let inverse = 1.0 / row[0];
            for (step, below) in (1..width).zip(below.chunks_exact_mut(width)) {
                let share = row[step] * inverse;
                for (entry, above) in below.iter_mut().zip(&row[step..]) {
                    *entry -= share * above;
                }
            }
            for entry in &mut row[1..] {
                *entry *= inverse;
            }
            row[0] = inverse;
        }
        Some(Self { width, rows })
    }

    fn row(&self, place: usize) -> &[f64] {
        &self.rows[place * self.width..][..self.width]
    }

    /// The part of a row of the inverse matrix that is not negligible, and where
    /// it starts.
    fn inverse_row(&self, number: usize) -> (usize, Vec<f64>) {
        let count = self.rows.len() / self.width;
        let is_negligible = |values: &[f64]| values.iter().all(|value| value.abs() < NEGLIGIBLE);
        // From `number` on.
        let mut solved = vec![1.0];
        solved.resize(self.width.min(count - number), 0.0);
        let mut step = 0;
        while step < solved.len() {
            let value = solved[step];
            for (later, factor) in solved[step + 1..]
                .iter_mut()
                .zip(&self.row(number + step)[1..])
            {
                *later -= value * factor;
            }
            solved[step] = value * self.row(number + step)[0];
            step += 1;
            if is_negligible(&solved[step..]) {
                break;
            }
            if number + solved.len() < count {
                solved.push(0.0);
            }
        }
        solved.truncate(step);
        // Backwards, from the last one to where nothing is left. `reversed` has
        // the last one first.
        let end = number + solved.len();
        let mut reversed: Vec<f64> = Vec::with_capacity(2 * solved.len());
        for place in (0..end).rev() {
            let near = reversed.len().saturating_sub(self.width - 1);
            if place < number && is_negligible(&reversed[near..]) {
                break;
            }
            let known = if place < number {
                0.0
            } else {
                solved[place - number]
            };
            let after = reversed.iter().rev().zip(&self.row(place)[1..]);
            let sum: f64 = after.map(|(later, factor)| later * factor).sum();
            reversed.push(known - sum);
        }
        let start = end - reversed.len();
        reversed.reverse();
        (start, reversed)
    }
}

/// Which small samples the large ones show. Those before and after stay unknown.
fn shown(small: usize, sources: &[Vec<(usize, f64)>]) -> std::ops::Range<usize> {
    let mut shares = vec![0.0; small];
    for &(source, weight) in sources.iter().flatten() {
        shares[source] += weight * weight;
    }
    let average = shares.iter().sum::<f64>() / small as f64;
    let is_shown = |share: &f64| *share >= LEAST_SHARE * average;
    let first = shares.iter().position(is_shown).unwrap_or(0);
    let last = shares.iter().rposition(is_shown).unwrap_or(small - 1);
    first..last + 1
}

impl Weights {
    pub(crate) fn new(enlargement: &Enlargement) -> Result<Self, Unsolvable> {
        let mut sources: Vec<Vec<(usize, f64)>> = (0..enlargement.large)
            .map(|large| enlargement.sources(large))
            .collect();
        // Lost samples are taken to be like the nearest one that is not.
        let shown = shown(enlargement.small, &sources);
        for sources in &mut sources {
            for (source, _) in sources {
                *source = (*source).clamp(shown.start, shown.end - 1) - shown.start;
            }
        }
        let band = Band::new(shown.len(), enlargement.kernel.support(), &sources)
            .ok_or(Unsolvable::TooWeak)?;
        // The large samples that each small one is part of.
        let mut parts = vec![Vec::new(); shown.len()];
        for (large, sources) in sources.iter().enumerate() {
            for &(source, weight) in sources {
                parts[source].push((large, weight));
            }
        }
        let mut rows = Vec::with_capacity(shown.len());
        for small in 0..shown.len() {
            let (start, inverse) = band.inverse_row(small);
            rows.push(row(&parts[start..start + inverse.len()], &inverse)?);
        }
        let reach = rows.iter().map(|(_, weights)| weights.len()).max();
        let reach = reach.expect("at least one sample is shown");
        let mut table = Vec::with_capacity(enlargement.small * (reach + 1));
        for small in 0..enlargement.small {
            let nearest = small.clamp(shown.start, shown.end - 1) - shown.start;
            let (first, weights) = &rows[nearest];
            table.push(*first as f32);
            table.extend(weights);
            table.extend(std::iter::repeat_n(0.0, reach - weights.len()));
        }
        Ok(Self {
            reach,
            table: table.into(),
        })
    }
}

/// What large samples count for a small one, and the first that does. `parts` has
/// the large samples of each entry of `inverse`.
fn row(parts: &[Vec<(usize, f64)>], inverse: &[f64]) -> Result<(usize, Vec<f32>), Unsolvable> {
    let all = || parts.iter().flatten().map(|(large, _)| *large);
    let (Some(first), Some(last)) = (all().min(), all().max()) else {
        return Err(Unsolvable::TooWeak);
    };
    let mut weights = vec![0.0; last - first + 1];
    for (parts, inverse) in parts.iter().zip(inverse) {
        for &(large, weight) in parts {
            weights[large - first] += inverse * weight;
        }
    }
    let gain: f64 = weights.iter().map(|weight| weight.abs()).sum();
    if gain > MAX_GAIN {
        return Err(Unsolvable::TooWeak);
    }
    let counts = |weight: &f64| weight.abs() >= SMALLEST_WEIGHT;
    let start = weights.iter().position(counts).unwrap_or(0);
    let end = weights.iter().rposition(counts).unwrap_or(0) + 1;
    if end - start > MAX_REACH {
        return Err(Unsolvable::TooFar);
    }
    let weights = weights[start..end].iter().map(|&weight| weight as f32);
    Ok((first + start, weights.collect()))
}

/// The direction of an enlargement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Along {
    Rows,
    Columns,
}

/// Makes the small picture from source 0.
pub(crate) struct Undone {
    pub along: Along,
    pub weights: Weights,
}

impl Rule for Undone {
    fn make(&self, sources: &[&Samples], size: PlaneSize) -> Samples {
        let source = sources[0];
        let row = |y: usize| {
            let row = y.min(source.size.height - 1) * source.size.width;
            &source.samples[row..][..source.size.width]
        };
        let entries = || self.weights.table.chunks_exact(self.weights.reach + 1);
        let mut samples = Vec::with_capacity(size.width * size.height);
        match self.along {
            Along::Rows => {
                for y in 0..size.height {
                    let row = row(y);
                    samples.extend(entries().map(|entry| {
                        let from = &row[entry[0] as usize..];
                        let products = from.iter().zip(&entry[1..]);
                        products
                            .map(|(sample, weight)| sample * weight)
                            .sum::<f32>()
                    }));
                }
            }
            Along::Columns => {
                // Whole rows at a time are easier on the memory.
                for entry in entries() {
                    let start = samples.len();
                    samples.resize(start + size.width, 0.0);
                    let first = entry[0] as usize;
                    for (step, weight) in entry[1..].iter().enumerate() {
                        for (sum, sample) in samples[start..].iter_mut().zip(row(first + step)) {
                            *sum += sample * weight;
                        }
                    }
                }
            }
        }
        Samples { samples, size }
    }

    fn text(&self) -> String {
        let (place, sample) = match self.along {
            Along::Rows => ("at.x", "vec2(first + step, at.y)"),
            Along::Columns => ("at.y", "vec2(at.x, first + step)"),
        };
        let reach = self.weights.reach;
        format!(
            "
fn pixel(at: vec2<i32>) -> f32 {{
    let row = {place} * {};
    let first = i32(table(row));
    var sum = 0.0;
    for (var step = 0; step < {reach}; step++) {{
        sum += source0({sample}) * table(row + 1 + step);
    }}
    return sum;
}}
",
            reach + 1,
        )
    }

    fn table(&self) -> Option<Arc<[f32]>> {
        Some(Arc::clone(&self.weights.table))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enlargement::DescaleEdges;
    use crate::kernel::DescaleKernel;

    /// With the values in `table`, enlarging and undoing it gives back the small
    /// row.
    #[test]
    fn every_kernel_and_edge_leads_back() {
        for kernel in [
            DescaleKernel::Bilinear,
            DescaleKernel::bicubic(1.0 / 3.0, 1.0 / 3.0),
            DescaleKernel::lanczos(4),
            DescaleKernel::Spline16,
            DescaleKernel::Spline36,
            DescaleKernel::Spline64,
        ] {
            for edges in [
                DescaleEdges::Mirrored,
                DescaleEdges::Repeated,
                DescaleEdges::Black,
            ] {
                let enlargement = Enlargement {
                    kernel,
                    edges,
                    small: 300,
                    large: 451,
                    start: 0.2,
                    length: 299.7,
                };
                let small: Vec<f64> = (0..300).map(|x| f64::from(x * x % 17) / 17.0).collect();
                let large: Vec<f64> = (0..451)
                    .map(|place| {
                        let sources = enlargement.sources(place).into_iter();
                        sources.map(|(source, weight)| small[source] * weight).sum()
                    })
                    .collect();
                let weights = Weights::new(&enlargement).expect("little is lost");
                let rows = weights.table.chunks_exact(weights.reach + 1);
                for (row, expected) in rows.zip(&small) {
                    let large = large[row[0] as usize..].iter();
                    let products = large.zip(&row[1..]).map(|(x, y)| x * f64::from(*y));
                    let found: f64 = products.sum();
                    assert!((found - expected).abs() < 1e-4, "{kernel:?} {edges:?}");
                }
            }
        }
    }

    #[test]
    fn what_was_lost_is_not_guessed() {
        let mut enlargement = Enlargement {
            kernel: DescaleKernel::Bilinear,
            edges: DescaleEdges::Mirrored,
            small: 640,
            large: 640,
            start: 0.5,
            length: 640.0,
        };
        // Each large sample is the average of two.
        let result = Weights::new(&enlargement).map(|weights| weights.reach);
        assert_eq!(result, Err(Unsolvable::TooWeak));
        enlargement.start = 0.0;
        enlargement.large = 8192;
        enlargement.small = 4;
        let result = Weights::new(&enlargement).map(|weights| weights.reach);
        assert_eq!(result, Err(Unsolvable::TooFar));
    }

    /// Only the last sample of the area is seen a little. Finding it out would
    /// make noise thousands of times stronger.
    #[test]
    fn samples_outside_the_area_repeat_the_nearest() {
        let enlargement = Enlargement {
            kernel: DescaleKernel::bicubic(0.0, 0.5),
            edges: DescaleEdges::Mirrored,
            small: 720,
            large: 1080,
            start: 20.0,
            length: 676.0,
        };
        let weights = Weights::new(&enlargement).expect("most is there");
        let mut rows = weights.table.chunks_exact(weights.reach + 1);
        assert_eq!(rows.next(), rows.next());
        for row in weights.table.chunks_exact(weights.reach + 1) {
            let sum: f32 = row[1..].iter().sum();
            let gain: f32 = row[1..].iter().map(|weight| weight.abs()).sum();
            assert!((sum - 1.0).abs() < 1e-3 && gain < 20.0, "{sum} {gain}");
        }
    }
}

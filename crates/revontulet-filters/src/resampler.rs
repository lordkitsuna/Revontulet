//! Moving a plane from one grid of samples to another.

use std::ops::Range;
use std::sync::Arc;

use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::FrameShape;
use revontulet_api::PlaneSize;
use revontulet_api::Result;

use crate::ResizeKernel;
use crate::chroma_grid::Grid;
use crate::chroma_grid::Spacing;
use crate::plane_rows;
use crate::plane_rows::Coding;

/// No dithering.
pub(crate) const PLAIN_ROUNDING: [f32; 8] = [0.0; 8];

/// Samples along one side of a plane.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Side {
    /// Luma samples along the same side of the picture.
    pub luma: usize,
    /// Samples of the plane itself.
    pub count: usize,
    pub spacing: Spacing,
}

/// Which input samples make each output sample, along one side.
#[derive(Debug)]
pub(crate) struct Weights {
    /// Input samples used for each output sample.
    taps: usize,
    /// The first input sample for each output sample.
    first: Vec<usize>,
    /// `taps` weights for each output sample. They add up to 1.
    weights: Vec<f32>,
    /// The output samples are the input samples.
    is_identity: bool,
    /// Number of input samples.
    input_count: usize,
}

impl Weights {
    pub(crate) fn new(kernel: ResizeKernel, from: Side, to: Side) -> Self {
        // Positions in input samples, 0 being the middle of the first one.
        let ratio = from.luma as f64 / to.luma as f64;
        let step = to.spacing.step * ratio / from.spacing.step;
        let start = (to.spacing.first * ratio - from.spacing.first) / from.spacing.step;
        if from.count == to.count && step == 1.0 && start == 0.0 {
            return Self {
                taps: 1,
                first: (0..to.count).collect(),
                weights: vec![1.0; to.count],
                is_identity: true,
                input_count: from.count,
            };
        }
        let last = from.count - 1;
        if kernel == ResizeKernel::Point {
            let nearest = |n: usize| ((start + step * n as f64 + 0.5) as usize).min(last);
            return Self {
                taps: 1,
                first: (0..to.count).map(nearest).collect(),
                weights: vec![1.0; to.count],
                is_identity: false,
                input_count: from.count,
            };
        }
        // Scaling down widens the kernel.
        let stretch = step.max(1.0);
        let reach = kernel.reach(stretch);
        let taps = ((2.0 * reach).ceil() as usize + 1).min(from.count);
        let mut first = Vec::with_capacity(to.count);
        let mut weights = Vec::with_capacity(to.count * taps);
        let mut own = vec![0.0; taps];
        for n in 0..to.count {
            let centre = start + step * n as f64;
            let lowest = (centre - reach).ceil() as i64;
            let highest = (centre + reach).floor() as i64;
            let start = inside(lowest, from.count - taps);
            own.fill(0.0);
            for sample in lowest..=highest {
                // Beyond the edge, the last sample repeats.
                let slot = inside(sample, last) - start;
                own[slot] += kernel.stretched_weight(sample as f64 - centre, stretch);
            }
            let sum: f64 = own.iter().sum();
            first.push(start);
            for weight in &own {
                weights.push((weight / sum) as f32);
            }
        }
        Self {
            taps,
            first,
            weights,
            is_identity: false,
            input_count: from.count,
        }
    }

    /// Mixes each of `count` samples with those on both sides. `outwards` are the weights from
    /// the sample itself on, which cannot add up to 0.
    pub(crate) fn around(outwards: &[f64], count: usize) -> Self {
        let reach = outwards.len() - 1;
        let last = count - 1;
        let taps = (2 * reach + 1).min(count);
        let sum = 2.0 * outwards.iter().sum::<f64>() - outwards[0];
        let mut first = Vec::with_capacity(count);
        let mut weights = Vec::with_capacity(count * taps);
        let mut own = vec![0.0; taps];
        for n in 0..count {
            let start = n.saturating_sub(reach).min(count - taps);
            own.fill(0.0);
            for (distance, weight) in outwards.iter().enumerate() {
                // Beyond the edge, the last sample repeats.
                own[(n + distance).min(last) - start] += weight;
                if distance > 0 {
                    own[n.saturating_sub(distance) - start] += weight;
                }
            }
            first.push(start);
            weights.extend(own.iter().map(|weight| (weight / sum) as f32));
        }
        Self {
            taps,
            first,
            weights,
            is_identity: reach == 0,
            input_count: count,
        }
    }

    pub(crate) fn input_count(&self) -> usize {
        self.input_count
    }

    pub(crate) fn is_identity(&self) -> bool {
        self.is_identity
    }

    pub(crate) fn output_count(&self) -> usize {
        self.first.len()
    }

    pub(crate) fn taps(&self) -> usize {
        self.taps
    }

    /// For each output sample, its first input sample and then its weights.
    pub(crate) fn table(&self) -> Arc<[f32]> {
        let mut table = Vec::with_capacity(self.first.len() * (self.taps + 1));
        for (n, &first) in self.first.iter().enumerate() {
            table.push(first as f32);
            table.extend_from_slice(self.of(n));
        }
        table.into()
    }

    fn of(&self, n: usize) -> &[f32] {
        &self.weights[n * self.taps..][..self.taps]
    }

    fn sources(&self, n: usize) -> Range<usize> {
        self.first[n]..self.first[n] + self.taps
    }

    fn apply(&self, input: &[f32], output: &mut [f32]) {
        if self.is_identity {
            output.copy_from_slice(input);
            return;
        }
        for (n, out) in output.iter_mut().enumerate() {
            let mut sum = 0.0;
            for (sample, weight) in input[self.sources(n)].iter().zip(self.of(n)) {
                sum += sample * weight;
            }
            *out = sum;
        }
    }
}

/// `position` held to `0..=last`.
fn inside(position: i64, last: usize) -> usize {
    usize::try_from(position).map_or(0, |position| position.min(last))
}

/// The weights for both directions.
#[derive(Debug)]
pub(crate) struct PlaneWeights {
    pub across: Weights,
    pub down: Weights,
}

/// A plane's place in the picture.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Plane {
    /// Size of the luma plane.
    pub luma: PlaneSize,
    pub size: PlaneSize,
    pub grid: Grid,
}

impl Plane {
    /// Plane `number` of a frame, which has to exist.
    pub(crate) fn new(shape: FrameShape, number: usize, grid: Grid) -> Self {
        let size = |number| shape.plane_size(number).expect("the plane exists");
        Self {
            luma: size(0),
            size: size(number),
            grid,
        }
    }
}

impl PlaneWeights {
    pub(crate) fn new(kernel: ResizeKernel, from: Plane, to: Plane) -> Self {
        let across = |plane: Plane| Side {
            luma: plane.luma.width,
            count: plane.size.width,
            spacing: plane.grid.across,
        };
        let down = |plane: Plane| Side {
            luma: plane.luma.height,
            count: plane.size.height,
            spacing: plane.grid.down,
        };
        Self {
            across: Weights::new(kernel, across(from), across(to)),
            down: Weights::new(kernel, down(from), down(to)),
        }
    }
}

/// Resamples a plane row by row, holding only the rows it still needs.
pub(crate) struct Resampler<'weights> {
    weights: &'weights PlaneWeights,
    /// The latest input rows. Row `n` is at `n` modulo the length.
    rows: Vec<Vec<f32>>,
    /// If rows grow wider, they are kept as they came, and this holds an output
    /// row before that. Otherwise, rows are resampled across before they are
    /// kept, and this is empty. So the rows never take more than the input.
    narrow: Vec<f32>,
    /// Input rows taken so far.
    taken: usize,
    /// Output rows made so far.
    made: usize,
}

impl<'weights> Resampler<'weights> {
    pub(crate) fn new(weights: &'weights PlaneWeights) -> Self {
        let (input, output) = (weights.across.input_count, weights.across.first.len());
        let narrow = if output > input { input } else { 0 };
        Self {
            weights,
            rows: vec![vec![0.0; input.min(output)]; weights.down.taps],
            narrow: vec![0.0; narrow],
            taken: 0,
            made: 0,
        }
    }

    /// Takes the next input row. Call it only when `make` has nothing more to
    /// give, since it replaces the oldest row.
    pub(crate) fn take(&mut self, input: &[f32]) {
        let slot = self.taken % self.rows.len();
        if self.narrow.is_empty() {
            self.weights.across.apply(input, &mut self.rows[slot]);
        } else {
            self.rows[slot].copy_from_slice(input);
        }
        self.taken += 1;
    }

    /// Makes the next output row and returns its number. `None` if that takes
    /// more input, or if all are made.
    pub(crate) fn make(&mut self, output: &mut [f32]) -> Option<usize> {
        let down = &self.weights.down;
        let n = self.made;
        if n == down.first.len() || self.taken < down.sources(n).end {
            return None;
        }
        let is_narrow = !self.narrow.is_empty();
        let sums = if is_narrow {
            &mut self.narrow[..]
        } else {
            &mut *output
        };
        sums.fill(0.0);
        for (source, weight) in down.sources(n).zip(down.of(n)) {
            let row = &self.rows[source % self.rows.len()];
            for (sum, sample) in sums.iter_mut().zip(row) {
                *sum += sample * weight;
            }
        }
        if is_narrow {
            self.weights.across.apply(&self.narrow, output);
        }
        self.made += 1;
        Some(n)
    }
}

/// One plane of a frame to read, and how.
#[derive(Clone, Copy)]
pub(crate) struct PlaneSource<'frame> {
    pub frame: &'frame Frame,
    pub plane: usize,
    pub coding: Coding,
}

/// Resamples a whole plane into the same plane of `output`. `dither` gives the
/// dither values for a row.
pub(crate) fn resample_plane(
    source: PlaneSource<'_>,
    weights: &PlaneWeights,
    output: &mut FrameMut,
    coding: Coding,
    dither: impl Fn(usize) -> [f32; 8],
) -> Result<()> {
    let shape = source.frame.shape();
    let size = shape
        .plane_size(source.plane)
        .expect("the caller names a plane that exists");
    let mut resampler = Resampler::new(weights);
    let mut input = vec![0.0; size.width];
    let mut made = vec![0.0; weights.across.first.len()];
    for y in 0..size.height {
        plane_rows::read(source.frame, source.plane, y, source.coding, &mut input)?;
        resampler.take(&input);
        while let Some(n) = resampler.make(&mut made) {
            plane_rows::write(output, source.plane, n, coding, &dither(n), &made)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use revontulet_api::PlaneLayout;
    use revontulet_api::SampleFormat;

    fn luma(count: usize) -> Side {
        Side {
            luma: count,
            count,
            spacing: Spacing::LUMA,
        }
    }

    fn apply(kernel: ResizeKernel, input: &[f32], count: usize) -> Vec<f32> {
        let weights = Weights::new(kernel, luma(input.len()), luma(count));
        let mut output = vec![0.0; count];
        weights.apply(input, &mut output);
        output
    }

    #[test]
    fn the_same_size_changes_nothing() {
        let kernel = ResizeKernel::Bicubic { b: 1.0, c: 0.0 };
        assert_eq!(apply(kernel, &[1.0, 5.0, 2.0], 3), [1.0, 5.0, 2.0]);
    }

    #[test]
    fn known_results() {
        let bilinear = ResizeKernel::Bilinear;
        assert_eq!(
            apply(bilinear, &[0.0, 4.0], 4),
            [0.0, 1.0, 3.0, 4.0],
            "doubling"
        );
        // Each output covers four inputs, weighed 1, 3, 3 and 1. At the edges,
        // the last sample repeats.
        assert_eq!(
            apply(bilinear, &[8.0, 0.0, 0.0, 8.0], 2),
            [4.0, 4.0],
            "halving"
        );
        let mean = ResizeKernel::Mean;
        assert_eq!(apply(mean, &[8.0, 0.0, 1.0, 3.0], 1), [3.0]);
        assert_eq!(apply(mean, &[8.0, 0.0, 1.0, 3.0], 2), [4.0, 2.0]);
        // The one in the middle belongs to both by half.
        assert_eq!(apply(mean, &[3.0, 6.0, 9.0], 2), [4.0, 8.0]);
        assert_eq!(apply(mean, &[0.0, 4.0], 4), [0.0, 1.0, 3.0, 4.0]);
        let point = ResizeKernel::Point;
        assert_eq!(apply(point, &[1.0, 2.0], 4), [1.0, 1.0, 2.0, 2.0]);
        assert_eq!(apply(point, &[1.0, 2.0, 3.0], 1), [2.0]);
    }

    #[test]
    fn a_ramp_stays_a_ramp() {
        let ramp: Vec<f32> = (0u8..64).map(f32::from).collect();
        for kernel in [
            ResizeKernel::Bilinear,
            ResizeKernel::Bicubic { b: 0.0, c: 0.5 },
            ResizeKernel::Spline36,
        ] {
            for count in [32, 128] {
                let scaled = apply(kernel, &ramp, count);
                let step = 64.0 / count as f32;
                // Near the edges, the repeated sample bends the ramp.
                let middle = scaled.iter().enumerate().skip(count / 4).take(count / 2);
                for (n, found) in middle {
                    let expected = (n as f32 + 0.5) * step - 0.5;
                    assert!(
                        (found - expected).abs() < 0.05,
                        "{kernel:?} to {count}, sample {n}: {found} is not {expected}"
                    );
                }
            }
        }
    }

    #[test]
    fn kept_rows_never_outgrow_the_input() {
        let plane = |width, height| {
            let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, width, height);
            Plane::new(shape, 0, Grid::LUMA)
        };
        for (from, to) in [
            ((1, 1000), (1000, 1)),
            ((1000, 100), (10, 1)),
            ((8, 8), (9, 9)),
        ] {
            let weights = PlaneWeights::new(
                ResizeKernel::Spline36,
                plane(from.0, from.1),
                plane(to.0, to.1),
            );
            let resampler = Resampler::new(&weights);
            let kept: usize = resampler.rows.iter().map(Vec::len).sum();
            assert!(kept <= from.0 * from.1, "{from:?} to {to:?} keeps {kept}");
        }
    }

    #[test]
    fn extreme_sizes_work() {
        for (from, to) in [(1, 1), (1, 50), (50, 1), (2, 3), (1000, 7)] {
            for kernel in [ResizeKernel::Lanczos { taps: 16 }, ResizeKernel::Point] {
                let scaled = apply(kernel, &vec![3.0; from], to);
                assert_eq!(scaled.len(), to);
                for value in scaled {
                    assert!((value - 3.0).abs() < 1e-4, "{from} to {to}: {value}");
                }
            }
        }
    }
}

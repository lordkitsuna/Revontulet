//! The arithmetic, on a band of rows at a time.

use std::ops::Range;

use crate::NlMeansSettings;
use crate::NlMeansWeighting;

/// One plane of one frame.
pub(crate) struct Source<'frame, T> {
    pub rows: Vec<&'frame [T]>,
    /// The same plane of the guide, if there is one. Patches are compared there.
    pub guide: Option<Vec<&'frame [T]>>,
    /// Whether this is the frame being denoised.
    pub is_current: bool,
}

/// Rows of samples as floats, one after another.
struct Rows {
    width: usize,
    samples: Vec<f32>,
}

impl Rows {
    fn new(width: usize) -> Self {
        Self {
            width,
            samples: Vec::new(),
        }
    }

    /// Makes room for `count` rows of zeros.
    fn reset(&mut self, count: usize) {
        self.samples.clear();
        self.samples.resize(self.width * count, 0.0);
    }

    fn row(&self, y: usize) -> &[f32] {
        &self.samples[y * self.width..][..self.width]
    }

    fn row_mut(&mut self, y: usize) -> &mut [f32] {
        &mut self.samples[y * self.width..][..self.width]
    }
}

/// One divided by the summed squared difference at which two patches differ by
/// the strength.
pub(crate) fn scale(settings: &NlMeansSettings, strength: f32) -> f32 {
    let side = 2.0 * settings.patch_radius as f32 + 1.0;
    1.0 / (strength * strength * side * side)
}

/// What each sample itself counts at least, in proportion to an equal patch. Bell curves never
/// quite reach 0, and without this the samples around would win where nothing is alike.
pub(crate) fn least_own_weight(weights: NlMeansWeighting) -> f32 {
    match weights {
        NlMeansWeighting::Compact => 0.0,
        NlMeansWeighting::Gaussian => f32::EPSILON,
    }
}

/// Buffers for one band, used again for the next.
pub(crate) struct Band {
    search: usize,
    patch: usize,
    /// See [`scale`].
    scale: f32,
    kind: NlMeansWeighting,
    /// The current frame's samples, with `margin` more on every side.
    current: Rows,
    /// The same for the frame being compared.
    other: Rows,
    /// The same for the guides of both, if there are any.
    current_guide: Option<Rows>,
    other_guide: Option<Rows>,
    /// Squared differences, summed across a patch, for the latest rows.
    /// Row `n` is at `n` modulo the count.
    differences: Rows,
    squares: Vec<f32>,
    sums: Vec<f32>,
    /// Per output sample: the weighted sum, the weights, the largest weight.
    total: Rows,
    weights: Rows,
    largest: Rows,
}

impl Band {
    /// `strength` is in numbers of the sample format, and `width` that of the
    /// plane.
    pub(crate) fn new(
        settings: &NlMeansSettings,
        strength: f32,
        width: usize,
        is_guided: bool,
    ) -> Self {
        let search = settings.search_radius;
        let patch = settings.patch_radius;
        let padded = width + 2 * (search + patch);
        Self {
            search,
            patch,
            scale: scale(settings, strength),
            kind: settings.weights,
            current: Rows::new(padded),
            other: Rows::new(padded),
            current_guide: is_guided.then(|| Rows::new(padded)),
            other_guide: is_guided.then(|| Rows::new(padded)),
            differences: Rows::new(width),
            squares: vec![0.0; width + 2 * patch],
            sums: vec![0.0; width],
            total: Rows::new(width),
            weights: Rows::new(width),
            largest: Rows::new(width),
        }
    }

    /// Denoises the given rows. `rows` then returns them.
    pub(crate) fn denoise<T: Copy + Into<f32>>(
        &mut self,
        sources: &[Source<'_, T>],
        rows: Range<usize>,
    ) {
        let margin = self.search + self.patch;
        for source in sources.iter().filter(|source| source.is_current) {
            load(&mut self.current, &source.rows, &rows, margin, |sample| {
                sample
            });
            if let (Some(to), Some(guide)) = (&mut self.current_guide, &source.guide) {
                load(to, guide, &rows, margin, |sample| sample);
            }
        }
        for made in [&mut self.total, &mut self.weights, &mut self.largest] {
            made.reset(rows.len());
        }
        for source in sources {
            load(&mut self.other, &source.rows, &rows, margin, finite);
            if let (Some(to), Some(guide)) = (&mut self.other_guide, &source.guide) {
                load(to, guide, &rows, margin, finite);
            }
            for down in 0..=2 * self.search {
                for across in 0..=2 * self.search {
                    let is_itself = down == self.search && across == self.search;
                    if !(source.is_current && is_itself) {
                        self.compare(rows.len(), down, across);
                    }
                }
            }
        }
        self.finish(rows.len());
    }

    /// The denoised rows.
    pub(crate) fn rows(&self) -> impl Iterator<Item = &[f32]> {
        self.total.samples.chunks_exact(self.total.width)
    }

    /// Adds the samples of `other` that are `down - search` rows below and
    /// `across - search` samples right of each sample.
    fn compare(&mut self, count: usize, down: usize, across: usize) {
        let (search, patch) = (self.search, self.patch);
        let side = 2 * patch + 1;
        self.differences.reset(side);
        for y in 0..count + 2 * patch {
            let current_rows = self.current_guide.as_ref().unwrap_or(&self.current);
            let other_rows = self.other_guide.as_ref().unwrap_or(&self.other);
            let current = &current_rows.row(y + search)[search..];
            let other = &other_rows.row(y + down)[across..];
            for ((square, a), b) in self.squares.iter_mut().zip(current).zip(other) {
                *square = (a - b) * (a - b);
            }
            let sums = self.differences.row_mut(y % side);
            sums.fill(0.0);
            for start in 0..side {
                for (sum, square) in sums.iter_mut().zip(&self.squares[start..]) {
                    *sum += square;
                }
            }
            // The patch around output row `y - 2 * patch` is complete.
            if let Some(row) = y.checked_sub(2 * patch) {
                self.add(row, down, across);
            }
        }
    }

    fn add(&mut self, row: usize, down: usize, across: usize) {
        self.sums.fill(0.0);
        for differences in self
            .differences
            .samples
            .chunks_exact(self.differences.width)
        {
            for (sum, difference) in self.sums.iter_mut().zip(differences) {
                *sum += difference;
            }
        }
        let samples = &self.other.row(row + self.patch + down)[self.patch + across..];
        let sums = Sums {
            total: self.total.row_mut(row),
            weights: self.weights.row_mut(row),
            largest: self.largest.row_mut(row),
        };
        // From 1 for equal patches down to 0. The larger of 0 and what is not a number is 0.
        let differences = self.sums.iter().map(|sum| sum * self.scale);
        match self.kind {
            NlMeansWeighting::Compact => sums.add(samples, differences, |difference| {
                let likeness = (1.0 - difference).max(0.0);
                likeness * likeness
            }),
            NlMeansWeighting::Gaussian => sums.add(samples, differences, |difference| {
                (-difference).exp().max(0.0)
            }),
        }
    }

    /// Adds each sample itself, weighed like the one most alike, and divides.
    /// Compared with itself it would always win.
    fn finish(&mut self, count: usize) {
        let margin = self.search + self.patch;
        let least = least_own_weight(self.kind);
        for y in 0..count {
            let samples = &self.current.row(y + margin)[margin..];
            let weights = self.weights.row(y).iter().zip(self.largest.row(y));
            let total = self.total.row_mut(y).iter_mut();
            for ((total, sample), (weights, largest)) in total.zip(samples).zip(weights) {
                let largest = largest.max(least);
                *total = match largest > 0.0 {
                    true => (*total + largest * sample) / (weights + largest),
                    false => *sample,
                };
            }
        }
    }
}

/// One row of what is summed up, as in [`Band`].
struct Sums<'band> {
    total: &'band mut [f32],
    weights: &'band mut [f32],
    largest: &'band mut [f32],
}

impl Sums<'_> {
    fn add(
        self,
        samples: &[f32],
        differences: impl Iterator<Item = f32>,
        weigh: impl Fn(f32) -> f32,
    ) {
        let made = self.total.iter_mut().zip(self.weights).zip(self.largest);
        for ((((total, weights), largest), difference), sample) in
            made.zip(differences).zip(samples)
        {
            // In the guide, the patch around such a sample may be like the other.
            let is_known = *sample < UNLIKE_ANY;
            let weight = if is_known { weigh(difference) } else { 0.0 };
            *total += weight * sample;
            *weights += weight;
            *largest = largest.max(weight);
        }
    }
}

/// Stands for infinity and what is not a number.
const UNLIKE_ANY: f32 = 1e15;

/// Keeps infinity and what is not a number out of the sums, where they would
/// spread even at weight 0. No patch is like one with this value.
fn finite(sample: f32) -> f32 {
    if sample.is_finite() {
        sample
    } else {
        UNLIKE_ANY
    }
}

/// Reads `rows` with `margin` more on every side. Beyond the edges, the last
/// sample repeats. Every sample goes through `prepare`.
fn load<T: Copy + Into<f32>>(
    to: &mut Rows,
    from: &[&[T]],
    rows: &Range<usize>,
    margin: usize,
    prepare: impl Fn(f32) -> f32,
) {
    let count = rows.len() + 2 * margin;
    to.reset(count);
    for n in 0..count {
        let y = (rows.start + n).saturating_sub(margin).min(from.len() - 1);
        let from = from[y];
        let to = to.row_mut(n);
        let (left, rest) = to.split_at_mut(margin);
        let (middle, right) = rest.split_at_mut(from.len());
        let (first, last): (f32, f32) = (from[0].into(), from[from.len() - 1].into());
        left.fill(prepare(first));
        for (to, from) in middle.iter_mut().zip(from) {
            let sample: f32 = (*from).into();
            *to = prepare(sample);
        }
        right.fill(prepare(last));
    }
}

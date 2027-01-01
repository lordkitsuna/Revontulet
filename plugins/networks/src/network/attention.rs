//! `Attention`: each sample becomes a mean of all those in its window. How much each of them counts
//! follows from both.

use super::layer::FOUR;
use super::planes::Planes;

/// The largest side of a window.
pub(super) const MOST_SIDE: usize = 16;

/// Some planes of a picture, beginning with a multiple of four.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Part {
    pub source: usize,
    pub first: usize,
}

/// The windows lie next to each other, and those at the edges of the picture end there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Attention {
    /// The score of a sample for another one is the sum of the products of these two: of the first
    /// for the sample itself, and of the second for the other one.
    pub queries: Part,
    pub keys: Part,
    /// What the means are of.
    pub values: Part,
    /// The planes are in so many parts of the same size, each with its own scores.
    pub heads: usize,
    /// How many planes of the queries, and how many of the values, each has.
    pub depth: usize,
    pub value_depth: usize,
    /// The sides of a window, across and down.
    pub window: [usize; 2],
    /// Where one of them begins. Less than the window.
    pub shift: [usize; 2],
    /// What the sums are multiplied by.
    pub scale: f32,
    /// A table that is added to the scores: for each head, sample and other sample of a window. It
    /// begins here, counted in fours, and so do the numbers for each sample.
    pub added: Option<usize>,
}

impl Attention {
    /// Whether it can be done, if the numbers in it come from a file.
    pub(crate) fn is_sound(&self) -> bool {
        let is_side = |axis: usize| {
            (1..=MOST_SIDE).contains(&self.window[axis]) && self.shift[axis] < self.window[axis]
        };
        let parts = [self.queries, self.keys, self.values];
        is_side(0)
            && is_side(1)
            && self.scale.is_finite()
            && [self.heads, self.depth, self.value_depth]
                .iter()
                .all(|&count| count > 0)
            && parts.iter().all(|part| part.first.is_multiple_of(FOUR))
    }

    /// How many samples a window has.
    pub(crate) fn samples(&self) -> usize {
        self.window[0] * self.window[1]
    }

    /// How many groups of four the scores of a head take.
    pub(crate) fn score_fours(&self) -> usize {
        self.samples().div_ceil(FOUR)
    }

    /// Whether it takes a picture of this size.
    pub(crate) fn takes(&self, size: [usize; 2]) -> bool {
        (0..2).all(|axis| size[axis].is_multiple_of(self.window[axis]))
    }

    /// What it makes of pictures, which are known by their numbers.
    pub(crate) fn run<'pictures>(
        &self,
        numbers: &[f32],
        picture: impl Fn(usize) -> &'pictures Planes,
    ) -> Planes {
        let parts = [self.queries, self.keys, self.values];
        let [queries, keys, values] = parts.map(|part| picture(part.source));
        let size = values.size;
        let mut made = Planes::new(size, (self.heads * self.value_depth).div_ceil(FOUR));
        // Whether sample `inside` of the window that begins at `start` is in the picture.
        let place = |start: [usize; 2], inside: usize| {
            let inside = [inside % self.window[0], inside / self.window[0]];
            let at = |axis: usize| {
                let at = start[axis] + inside[axis];
                // The first window begins before the picture.
                let at = at.checked_sub(self.window[axis])?;
                (at < size[axis]).then_some(at)
            };
            at(0).zip(at(1))
        };
        let samples = self.samples();
        let mut shares = vec![0.0; samples];
        for top in (self.shift[1]..size[1] + self.window[1]).step_by(self.window[1]) {
            for left in (self.shift[0]..size[0] + self.window[0]).step_by(self.window[0]) {
                for (head, to) in
                    (0..self.heads).flat_map(|head| (0..samples).map(move |to| (head, to)))
                {
                    let Some((x, y)) = place([left, top], to) else {
                        continue;
                    };
                    let first = (head * samples + to) * self.score_fours() * FOUR;
                    for (from, share) in shares.iter_mut().enumerate() {
                        let Some((from_x, from_y)) = place([left, top], from) else {
                            *share = f32::NEG_INFINITY;
                            continue;
                        };
                        let planes = head * self.depth..(head + 1) * self.depth;
                        let products = planes.map(|plane| {
                            queries.row(self.queries.first + plane, y)[x]
                                * keys.row(self.keys.first + plane, from_y)[from_x]
                        });
                        let added = self
                            .added
                            .map_or(0.0, |start| numbers[start * FOUR + first + from]);
                        *share = products.sum::<f32>() * self.scale + added;
                    }
                    let most = shares.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                    for share in &mut shares {
                        *share = (*share - most).exp();
                    }
                    let total: f32 = shares.iter().sum();
                    for plane in head * self.value_depth..(head + 1) * self.value_depth {
                        let mut sum = 0.0;
                        for (from, share) in shares.iter().enumerate() {
                            if let Some((x, y)) = place([left, top], from) {
                                sum += share * values.row(self.values.first + plane, y)[x];
                            }
                        }
                        made.row_mut(plane, y)[x] = sum / total;
                    }
                }
            }
        }
        made
    }
}

/// Gives the planes of each sample the same mean and spread, and then multiplies each by a number
/// of its own and adds another one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Normalize {
    pub source: usize,
    /// Where these numbers begin, counted in fours.
    pub factors: usize,
    pub biases: Option<usize>,
    /// Added to the mean of the squares, so that it is never 0.
    pub least: f32,
}

impl Normalize {
    pub(crate) fn run(&self, numbers: &[f32], source: &Planes, planes: usize) -> Planes {
        let mut made = source.clone();
        let count = planes as f32;
        for y in 0..source.size[1] {
            for x in 0..source.size[0] {
                let samples = || (0..planes).map(|plane| source.row(plane, y)[x]);
                let mean = samples().sum::<f32>() / count;
                let squares = samples().map(|sample| (sample - mean) * (sample - mean));
                let spread = (squares.sum::<f32>() / count + self.least).sqrt();
                for plane in 0..planes {
                    let bias = self
                        .biases
                        .map_or(0.0, |start| numbers[start * FOUR + plane]);
                    let factor = numbers[self.factors * FOUR + plane];
                    let sample = source.row(plane, y)[x];
                    made.row_mut(plane, y)[x] = (sample - mean) / spread * factor + bias;
                }
            }
        }
        made
    }
}

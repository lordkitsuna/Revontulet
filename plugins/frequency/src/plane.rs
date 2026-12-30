//! Filtering a plane on the CPU.
//!
//! Samples are real numbers, but the transform is for complex ones. So two blocks go
//! through it as one: as the real and the imaginary parts. Afterwards the two can be told
//! apart, because the frequencies of real numbers are the same in both directions.

use crate::blocks;
use crate::blocks::Blocks;
use crate::complex::Complex;
use crate::complex::Factor;
use crate::complex::LANES;
use crate::fourier::Direction;
use crate::fourier::Fourier;
use crate::plan::Plan;

/// How many blocks go through at once.
const TOGETHER: usize = 2 * LANES;

/// A plane with samples before and beyond its edges.
struct Padded {
    samples: Vec<f32>,
    width: usize,
}

impl Padded {
    /// `scale` turns samples into steps of 8-bit video.
    fn new<T: Copy + Into<f32>>(
        rows: &[&[T]],
        across: Blocks,
        down: Blocks,
        plan: &Plan,
        scale: f32,
    ) -> Self {
        let size = |blocks: Blocks| ((blocks.count * blocks.groups) - 1) * blocks.step + plan.size;
        let (width, height) = (size(across), size(down));
        let places = |start: isize, count: usize, length: usize| -> Vec<usize> {
            let mut places = Vec::with_capacity(count);
            places.extend((start..).take(count).map(|at| blocks::mirrored(at, length)));
            places
        };
        let columns = places(across.start, width, rows[0].len());
        let mut samples = Vec::with_capacity(width * height);
        for row in places(down.start, height, rows.len()) {
            let row = rows[row];
            samples.extend(columns.iter().map(|&x| row[x].into() * scale));
        }
        Self { samples, width }
    }
}

/// The transforms and the memory to filter a plane.
pub(crate) struct Worker<'plan> {
    plan: &'plan Plan,
    space: Fourier,
    time: Fourier,
    block: Vec<Complex>,
    spare: Vec<Complex>,
    /// The filtered frequencies of the middle frame.
    made: Vec<Complex>,
}

/// The planes of all frames to look at, as rows.
pub(crate) type Frames<'frames, T> = Vec<Vec<&'frames [T]>>;

impl<'plan> Worker<'plan> {
    pub(crate) fn new(plan: &'plan Plan) -> Self {
        let area = plan.size * plan.size;
        Self {
            plan,
            space: Fourier::new(plan.size),
            time: Fourier::new(plan.frames),
            block: vec![Complex::ZERO; area * plan.frames],
            spare: vec![Complex::ZERO; area * plan.frames],
            made: vec![Complex::ZERO; area],
        }
    }

    /// Filters the middle one of the frames. The result has as many samples as the plane, in
    /// steps of 8-bit video.
    pub(crate) fn filter<T: Copy + Into<f32>>(
        &mut self,
        frames: &Frames<'_, T>,
        scale: f32,
    ) -> Vec<f32> {
        let (height, width) = (frames[0].len(), frames[0][0].len());
        let plan = self.plan;
        let across = Blocks::new(width, plan.size, plan.overlap);
        let down = Blocks::new(height, plan.size, plan.overlap);
        let padded: Vec<Padded> = frames
            .iter()
            .map(|rows| Padded::new(rows, across, down, plan, scale))
            .collect();
        let row_length = padded[0].width;
        let mut sums = vec![0.0; padded[0].samples.len()];
        let mut starts = Vec::with_capacity(TOGETHER);
        for y in 0..down.count * down.groups {
            for x in 0..across.count * across.groups {
                starts.push(y * down.step * row_length + x * across.step);
                if starts.len() == TOGETHER {
                    self.filter_blocks(&padded, &starts, &mut sums);
                    starts.clear();
                }
            }
        }
        if !starts.is_empty() {
            self.filter_blocks(&padded, &starts, &mut sums);
        }
        let (left, top) = (across.start.unsigned_abs(), down.start.unsigned_abs());
        let rows = sums.chunks_exact(row_length).skip(top).take(height);
        rows.flat_map(|row| &row[left..left + width])
            .copied()
            .collect()
    }

    /// Filters blocks that begin at `starts`, and adds them to `sums`.
    fn filter_blocks(&mut self, padded: &[Padded], starts: &[usize], sums: &mut [f32]) {
        let plan = self.plan;
        let (size, area, row_length) = (plan.size, plan.size * plan.size, padded[0].width);
        if starts.len() < TOGETHER {
            self.block.fill(Complex::ZERO);
        }
        for ((block, plane), time_weight) in self
            .block
            .chunks_exact_mut(area)
            .zip(padded)
            .zip(&plan.time_weights)
        {
            for (at, number) in block.iter_mut().enumerate() {
                let (y, x) = (at / size, at % size);
                let weight = plan.weights[y] * plan.weights[x] * time_weight;
                let place = y * row_length + x;
                for (one, start) in starts.iter().enumerate() {
                    let sample = plane.samples[start + place] * weight;
                    if one < LANES {
                        number.real[one] = sample;
                    } else {
                        number.imaginary[one - LANES] = sample;
                    }
                }
            }
        }
        self.transform(Direction::Forward);
        self.filter_frequencies();
        self.transform(Direction::Back);
        // Of the middle frame, whose weight counts again.
        for (at, number) in self.made.iter().enumerate() {
            let (y, x) = (at / size, at % size);
            let weight = plan.weights[y] * plan.weights[x] * plan.time_weights[plan.frames / 2];
            let place = y * row_length + x;
            for (one, start) in starts.iter().enumerate() {
                let sample = if one < LANES {
                    number.real[one]
                } else {
                    number.imaginary[one - LANES]
                };
                sums[start + place] += sample * weight;
            }
        }
    }

    /// Transforms `block` in space and time, or `made` in space.
    fn transform(&mut self, direction: Direction) {
        let area = self.plan.size * self.plan.size;
        let data = match direction {
            Direction::Forward => &mut self.block,
            Direction::Back => &mut self.made,
        };
        let spare = &mut self.spare;
        for row in data.chunks_exact_mut(self.plan.size) {
            self.space.run(row, &mut spare[..self.plan.size], direction);
        }
        for frame in data.chunks_exact_mut(area) {
            self.space.run(frame, &mut spare[..area], direction);
        }
        if direction == Direction::Forward {
            self.time.run(data, spare, direction);
        }
    }

    /// Filters all frequencies of `block`, and puts the middle frame together in `made`.
    fn filter_frequencies(&mut self) {
        let plan = self.plan;
        let size = plan.size;
        let opposite = |at: usize, size: usize| if at == 0 { 0 } else { size - at };
        let mean = self.block[0];
        self.made.fill(Complex::ZERO);
        for t in 0..plan.frames {
            let share = (t * (plan.frames / 2) % plan.frames) as f64 / plan.frames as f64;
            let turn = Factor::turn(share);
            for y in 0..size {
                for x in 0..size {
                    let own = self.block[(t * size + y) * size + x];
                    let mirror = (opposite(t, plan.frames) * size + opposite(y, size)) * size;
                    let mirror = self.block[mirror + opposite(x, size)];
                    let sigma = plan.sigmas[plan.sigma_at(t, y, x)];
                    let (kept, mirror_kept) = match &plan.flat {
                        Some(flat) => {
                            let factor = flat.time[t].times(flat.space[y]).times(flat.space[x]);
                            (mean.times(factor), mean.times(factor.conjugate()))
                        }
                        None => (Complex::ZERO, Complex::ZERO),
                    };
                    let (own, mirror) = (own.minus(&kept), mirror.minus(&mirror_kept));
                    let mut made = kept;
                    for lane in 0..LANES {
                        let (real, imaginary) = (own.real[lane], own.imaginary[lane]);
                        let (other, against) = (mirror.real[lane], -mirror.imaginary[lane]);
                        // The first block of the pair, and the second one times i.
                        let first = [(real + other) * 0.5, (imaginary + against) * 0.5];
                        let second = [(real - other) * 0.5, (imaginary - against) * 0.5];
                        let factor = |[real, imaginary]: [f32; 2]| {
                            plan.rule.factor(real * real + imaginary * imaginary, sigma)
                        };
                        let factors = [factor(first), factor(second)];
                        made.real[lane] += first[0] * factors[0] + second[0] * factors[1];
                        made.imaginary[lane] += first[1] * factors[0] + second[1] * factors[1];
                    }
                    let sum = &mut self.made[y * size + x];
                    *sum = sum.plus(&made.times(turn));
                }
            }
        }
    }
}

//! Running a network on the CPU.

use super::layer::Bend;
use super::layer::FOUR;
use super::layer::Kind;
use super::layer::Layer;
use super::layer::Network;
use super::layer::Packing;

/// Holds a sample between black and white. What is no number becomes black.
pub(crate) fn held(sample: f32) -> f32 {
    if sample > 0.0 { sample.min(1.0) } else { 0.0 }
}

/// Some planes of the same size, one after the other.
#[derive(Clone, Debug)]
struct Planes {
    size: [usize; 2],
    samples: Vec<f32>,
}

impl Planes {
    fn new(size: [usize; 2], fours: usize) -> Self {
        Self {
            size,
            samples: vec![0.0; size[0] * size[1] * fours * FOUR],
        }
    }

    fn row(&self, plane: usize, y: usize) -> &[f32] {
        let [width, height] = self.size;
        &self.samples[(plane * height + y) * width..][..width]
    }

    fn row_mut(&mut self, plane: usize, y: usize) -> &mut [f32] {
        let [width, height] = self.size;
        &mut self.samples[(plane * height + y) * width..][..width]
    }

    fn add(&mut self, other: &Self) {
        for (sample, other) in self.samples.iter_mut().zip(&other.samples) {
            *sample += other;
        }
    }
}

impl Network {
    /// What the network makes of a part of a frame. `picture` has its planes one after the other,
    /// and so has the result.
    pub(crate) fn run(&self, picture: &[f32], size: [usize; 2], strength: f32) -> Vec<f32> {
        // The last layer that needs each picture.
        let mut last_uses = vec![0; self.layers.len() + 1];
        for (number, layer) in self.layers.iter().enumerate() {
            let used = [Some(layer.source), layer.added_before, layer.added_after];
            for picture in used.into_iter().flatten() {
                last_uses[picture] = number;
            }
        }
        let mut pictures = vec![Some(self.packed(picture, size, strength))];
        for (number, layer) in self.layers.iter().enumerate() {
            let made = self.layer(layer, &pictures);
            pictures.push(Some(made));
            for (picture, last_use) in pictures.iter_mut().zip(&last_uses[..=number]) {
                if *last_use == number {
                    *picture = None;
                }
            }
        }
        let made = pictures.pop().flatten();
        self.unpacked(&made.expect("no layer uses the last picture"), size)
    }

    fn packed(&self, picture: &[f32], [width, height]: [usize; 2], strength: f32) -> Planes {
        let scale = self.packing.scale();
        let size = [width / scale, height / scale];
        let mut packed = Planes::new(size, self.packing.fours(self.planes));
        for y in 0..size[1] {
            for plane in 0..self.packing.strength_plane(self.planes) {
                let from = self.packing.place(plane);
                let row = (from.plane * height + y * scale + from.y) * width;
                let samples = picture[row + from.x..][..width - from.x]
                    .iter()
                    .step_by(scale);
                for (to, from) in packed.row_mut(plane, y).iter_mut().zip(samples) {
                    *to = *from;
                }
            }
            let plane = self.packing.strength_plane(self.planes);
            packed.row_mut(plane, y).fill(strength);
        }
        packed
    }

    /// `size` is that of the part of the frame before.
    fn unpacked(&self, made: &Planes, size: [usize; 2]) -> Vec<f32> {
        let [width, height] = size.map(|side| side * self.enlarges());
        let scale = self.made_as.scale();
        let mut picture = vec![0.0; width * height * self.planes];
        for plane in 0..self.made_as.strength_plane(self.planes) {
            let to = self.made_as.place(plane);
            for y in 0..made.size[1] {
                let row = (to.plane * height + y * scale + to.y) * width;
                let samples = picture[row + to.x..].iter_mut().step_by(scale);
                for (to, from) in samples.zip(made.row(plane, y)) {
                    *to = *from;
                }
            }
        }
        if self.is_held {
            for sample in &mut picture {
                *sample = held(*sample);
            }
        }
        picture
    }

    fn layer(&self, layer: &Layer, pictures: &[Option<Planes>]) -> Planes {
        let picture = |number: usize| -> &Planes {
            let picture = pictures[number].as_ref();
            picture.expect("it is kept until its last use")
        };
        let source = picture(layer.source);
        let sum = layer.added_before.map(|other| {
            let mut sum = source.clone();
            sum.add(picture(other));
            sum
        });
        let source = sum.as_ref().unwrap_or(source);
        let mut made = Planes::new(layer.size(source.size), layer.fours_out);
        for to in 0..layer.fours_out * FOUR {
            let bias = layer
                .biases
                .map_or(0.0, |start| self.numbers[start * FOUR + to]);
            for y in 0..made.size[1] {
                let row = made.row_mut(to, y);
                row.fill(bias);
                for from in 0..layer.fours_in * FOUR {
                    self.add_plane(layer, source, [from, to], y, row);
                }
            }
        }
        if let Some(other) = layer.added_after {
            made.add(picture(other));
        }
        for sample in &mut made.samples {
            *sample = match layer.bend {
                Bend::Straight => break,
                Bend::Limited => sample.max(0.0),
                Bend::Smooth => *sample / (1.0 + (-*sample).exp()),
            };
        }
        made
    }

    /// Adds what plane `from` gives to a row of plane `to`.
    fn add_plane(
        &self,
        layer: &Layer,
        source: &Planes,
        [from, to]: [usize; 2],
        y: usize,
        row: &mut [f32],
    ) {
        let weight = |tap: usize| {
            let before = (to / FOUR * layer.kind.taps() + tap) * layer.fours_in * FOUR + from;
            self.numbers[(layer.weights + before) * FOUR + to % FOUR]
        };
        match layer.kind {
            Kind::Around => {
                for down in 0..3 {
                    // Beyond the edges are zeros.
                    let Some(y) = (y + down).checked_sub(1).filter(|&y| y < source.size[1]) else {
                        continue;
                    };
                    let samples = source.row(from, y);
                    let [left, middle, right] = [0, 1, 2].map(|tap| weight(3 * down + tap));
                    add_scaled(&mut row[1..], samples, left);
                    add_scaled(row, samples, middle);
                    add_scaled(row, &samples[1..], right);
                }
            }
            Kind::Halve => {
                for tap in 0..4 {
                    let samples = source.row(from, 2 * y + tap / 2)[tap % 2..].iter();
                    let weight = weight(tap);
                    for (sum, sample) in row.iter_mut().zip(samples.step_by(2)) {
                        *sum += weight * sample;
                    }
                }
            }
            Kind::Double => {
                let weights = [0, 1].map(|right| weight(y % 2 * 2 + right));
                for (two, sample) in row
                    .as_chunks_mut::<2>()
                    .0
                    .iter_mut()
                    .zip(source.row(from, y / 2))
                {
                    two[0] += weights[0] * sample;
                    two[1] += weights[1] * sample;
                }
            }
        }
    }
}

fn add_scaled(row: &mut [f32], samples: &[f32], weight: f32) {
    for (sum, sample) in row.iter_mut().zip(samples) {
        *sum += weight * sample;
    }
}

/// Which samples of a picture a plane has: every second one in every second row, if the network
/// takes quarters, beginning at this place.
struct First {
    plane: usize,
    x: usize,
    y: usize,
}

impl Packing {
    fn place(self, plane: usize) -> First {
        match self {
            Self::Whole => First { plane, x: 0, y: 0 },
            Self::Quarters => First {
                plane: plane / 4,
                x: plane % 2,
                y: plane % 4 / 2,
            },
        }
    }
}

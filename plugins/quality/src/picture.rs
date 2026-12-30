//! Pictures on the CPU.

use revontulet_api::Frame;
use revontulet_api::Result;

use crate::compared::LARGEST_SAMPLE;

/// A picture of three planes.
pub(crate) struct Picture {
    pub width: usize,
    pub height: usize,
    pub planes: [Vec<f32>; 3],
}

impl Picture {
    /// `frame` is RGB in floats.
    pub(crate) fn read(frame: &Frame) -> Result<Self> {
        let shape = frame.shape();
        let mut planes = [const { Vec::new() }; 3];
        for (number, plane) in planes.iter_mut().enumerate() {
            plane.reserve(shape.width * shape.height);
            for row in frame.rows::<f32>(number)? {
                plane.extend_from_slice(row);
            }
        }
        Ok(Self {
            width: shape.width,
            height: shape.height,
            planes,
        })
    }

    /// Whether it can be compared: see [`LARGEST_SAMPLE`].
    pub(crate) fn is_usable(&self) -> bool {
        let mut samples = self.planes.iter().flatten();
        samples.all(|sample| sample.abs() <= LARGEST_SAMPLE)
    }

    /// A picture of the same size.
    pub(crate) fn with(&self, planes: [Vec<f32>; 3]) -> Self {
        Self {
            width: self.width,
            height: self.height,
            planes,
        }
    }

    /// Makes each sample from the three of `self` at the same place, and those of `other`.
    pub(crate) fn mixed(&self, other: &Self, mix: impl Fn([f32; 3], [f32; 3]) -> [f32; 3]) -> Self {
        let count = self.width * self.height;
        let mut planes = [const { Vec::new() }; 3];
        for plane in &mut planes {
            plane.reserve(count);
        }
        for at in 0..count {
            let samples = |picture: &Self| picture.planes.each_ref().map(|plane| plane[at]);
            for (plane, sample) in planes.iter_mut().zip(mix(samples(self), samples(other))) {
                plane.push(sample);
            }
        }
        self.with(planes)
    }

    /// Half as large. The last sample repeats beyond the edges.
    pub(crate) fn halved(&self) -> Self {
        let (width, height) = (self.width.div_ceil(2), self.height.div_ceil(2));
        let planes = self.planes.each_ref().map(|plane| {
            let mut halved = Vec::with_capacity(width * height);
            for y in 0..height {
                let row = |y: usize| &plane[y.min(self.height - 1) * self.width..][..self.width];
                let (above, below) = (row(2 * y), row(2 * y + 1));
                for x in 0..width {
                    let (left, right) = (2 * x, (2 * x + 1).min(self.width - 1));
                    let sum = above[left] + above[right] + below[left] + below[right];
                    halved.push(sum * 0.25);
                }
            }
            halved
        });
        Self {
            width,
            height,
            planes,
        }
    }
}

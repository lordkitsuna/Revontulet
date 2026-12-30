//! A plane as floats, and where its blocks are.

use revontulet_api::Frame;
use revontulet_api::Result;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;

use super::settings::SIZE;

/// The samples of a plane in steps of 8-bit video.
pub(crate) struct Plane {
    pub width: usize,
    pub samples: Vec<f32>,
}

/// What turns samples into steps of 8-bit video.
pub(crate) fn scale(sample: SampleFormat) -> f32 {
    let steps = |most: u16| 256.0 / (f32::from(most) + 1.0);
    sample.max_value().map_or(255.0, steps)
}

impl Plane {
    pub(crate) fn read(frame: &Frame, plane: usize, sample: SampleFormat) -> Result<Self> {
        match sample {
            SampleFormat::U8 => Self::converted::<u8>(frame, plane, scale(sample)),
            SampleFormat::F32 => Self::converted::<f32>(frame, plane, scale(sample)),
            _ => Self::converted::<u16>(frame, plane, scale(sample)),
        }
    }

    fn converted<T: Sample + Into<f32>>(frame: &Frame, plane: usize, scale: f32) -> Result<Self> {
        let mut width = 0;
        let mut samples = Vec::new();
        for row in frame.rows::<T>(plane)? {
            width = row.len();
            samples.extend(row.iter().map(|&sample| sample.into() * scale));
        }
        Ok(Self { width, samples })
    }

    /// Eight samples of a row.
    #[inline]
    pub(crate) fn part(&self, x: usize, y: usize) -> &[f32; SIZE] {
        let samples = self.samples[y * self.width + x..].first_chunk();
        samples.expect("the block is inside the plane")
    }
}

/// The same, but in whole quarters of a step, to compare blocks with. Whole numbers are added
/// exactly on the CPU and on the GPU, in any order. So both find the same blocks.
pub(crate) struct Levels {
    pub width: usize,
    pub samples: Vec<i16>,
}

/// How many levels a step has.
pub(crate) const LEVELS: f32 = 4.0;
/// The largest level, and the opposite of the smallest one.
pub(crate) const MAX_LEVEL: f32 = 4000.0;

impl Levels {
    pub(crate) fn new(plane: &Plane) -> Self {
        let level = |sample: &f32| {
            let level = (sample * LEVELS + 0.5).floor();
            level.clamp(-MAX_LEVEL, MAX_LEVEL) as i16
        };
        Self {
            width: plane.width,
            samples: plane.samples.iter().map(level).collect(),
        }
    }

    /// Eight levels of a row.
    #[inline]
    pub(crate) fn part(&self, x: usize, y: usize) -> &[i16; SIZE] {
        let samples = self.samples[y * self.width + x..].first_chunk();
        samples.expect("the block is inside the plane")
    }
}

/// How many blocks there are in one direction of `length` samples, `step` apart. The last one
/// ends with the plane, so it can be closer.
pub(crate) fn block_count(length: usize, step: usize) -> usize {
    (length - SIZE).div_ceil(step) + 1
}

/// Where a block begins.
pub(crate) fn block_start(block: usize, length: usize, step: usize) -> usize {
    (block * step).min(length - SIZE)
}

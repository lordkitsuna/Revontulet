//! Reading the samples around a place, on the CPU.
//!
//! Like `step_filter`, this began as a copy of code in `plugins/smooth`: plugins
//! share nothing (docs/decisions/0018).

use revontulet_api::Frame;
use revontulet_api::PlaneSize;
use revontulet_api::Result;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;

/// One plane of a frame, or what a step made, as floats.
pub(crate) struct Samples {
    pub samples: Vec<f32>,
    pub size: PlaneSize,
}

impl Samples {
    pub(crate) fn read(frame: &Frame, plane: usize) -> Result<Self> {
        match frame.shape().sample {
            SampleFormat::U8 => Self::read_as::<u8>(frame, plane),
            SampleFormat::F32 => Self::read_as::<f32>(frame, plane),
            _ => Self::read_as::<u16>(frame, plane),
        }
    }

    fn read_as<T: Sample + Into<f32>>(frame: &Frame, plane: usize) -> Result<Self> {
        let size = frame.shape().plane_size(plane).expect("the plane exists");
        let mut samples = Vec::with_capacity(size.width * size.height);
        for row in frame.rows::<T>(plane)? {
            samples.extend(row.iter().map(|&sample| -> f32 { sample.into() }));
        }
        Ok(Self { samples, size })
    }
}

/// The surroundings of one sample.
pub(crate) struct Near<'step> {
    /// The pictures that the step reads.
    pub sources: Vec<&'step Samples>,
    /// What [`Rule::numbers`](crate::step_filter::Rule::numbers) gave.
    pub numbers: &'step [f32],
    /// What [`Rule::table`](crate::step_filter::Rule::table) gave.
    pub table: &'step [f32],
    pub x: usize,
    pub y: usize,
}

impl Near<'_> {
    /// The sample of a source at this place. Beyond the edges the last one
    /// repeats, as in shaders.
    pub(crate) fn sample(&self, source: usize, x: isize, y: isize) -> f32 {
        let Samples { samples, size } = self.sources[source];
        let x = usize::try_from(x).unwrap_or(0).min(size.width - 1);
        let y = usize::try_from(y).unwrap_or(0).min(size.height - 1);
        samples[y * size.width + x]
    }

    /// The sample that many columns right and rows down.
    pub(crate) fn at(&self, source: usize, right: isize, down: isize) -> f32 {
        let (x, y) = (self.x.cast_signed(), self.y.cast_signed());
        self.sample(source, x + right, y + down)
    }
}

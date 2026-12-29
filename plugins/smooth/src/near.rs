//! Reading the samples around a place, on the CPU.

use revontulet_api::Frame;
use revontulet_api::Result;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;

/// One plane of a frame, as floats.
pub(crate) struct Samples {
    samples: Vec<f32>,
    width: usize,
    height: usize,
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
        Ok(Self {
            samples,
            width: size.width,
            height: size.height,
        })
    }
}

/// The surroundings of one sample.
pub(crate) struct Near<'planes> {
    /// One plane for each source of the filter.
    pub planes: &'planes [Samples],
    pub x: usize,
    pub y: usize,
}

impl Near<'_> {
    /// The sample of a source that many columns right and rows down. Beyond the
    /// edges the last one repeats, as in shaders.
    pub(crate) fn at(&self, source: usize, right: isize, down: isize) -> f32 {
        let plane = &self.planes[source];
        let x = self.x.saturating_add_signed(right).min(plane.width - 1);
        let y = self.y.saturating_add_signed(down).min(plane.height - 1);
        plane.samples[y * plane.width + x]
    }

    /// The sample itself.
    pub(crate) fn current(&self) -> f32 {
        self.at(0, 0, 0)
    }
}

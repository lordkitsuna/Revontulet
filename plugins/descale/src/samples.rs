//! Pictures as floats, on the CPU.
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

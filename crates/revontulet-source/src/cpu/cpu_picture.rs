//! `CpuPicture`: a decoded picture, as any of the decoders hands it out.

use revontulet_api::FrameMut;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;

/// A decoded picture without the parts that are not shown.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CpuPicture {
    pub(crate) shape: FrameShape,
    pub(crate) planes: Vec<CpuPlane>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CpuPlane {
    pub(crate) samples: Samples,
    /// Samples from one row to the next.
    pub(crate) stride: usize,
}

/// Samples, in the low bits of whatever the decoder uses.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Samples {
    Bytes(Vec<u8>),
    Words(Vec<u16>),
    /// Two bytes each, the lower one first.
    BytePairs(Vec<u8>),
    Integers(Vec<i32>),
}

impl Samples {
    fn len(&self) -> usize {
        match self {
            Self::Bytes(samples) => samples.len(),
            Self::Words(samples) => samples.len(),
            Self::BytePairs(samples) => samples.len() / 2,
            Self::Integers(samples) => samples.len(),
        }
    }
}

/// Our format for integers of this many bits. Fails with a reason.
pub(crate) fn sample_format(bits: impl Into<u32>) -> Result<SampleFormat, String> {
    match bits.into() {
        8 => Ok(SampleFormat::U8),
        10 => Ok(SampleFormat::U10),
        12 => Ok(SampleFormat::U12),
        16 => Ok(SampleFormat::U16),
        bits => Err(format!("it has {bits} bits")),
    }
}

/// Our layout for chroma with these halvings. Fails with a reason.
pub(crate) fn layout(halves_width: bool, halves_height: bool) -> Result<PlaneLayout, &'static str> {
    match (halves_width, halves_height) {
        (true, true) => Ok(PlaneLayout::Yuv420),
        (true, false) => Ok(PlaneLayout::Yuv422),
        (false, false) => Ok(PlaneLayout::Yuv444),
        (false, true) => Err("its chroma is 4:4:0"),
    }
}

pub(crate) fn shape(
    sample: SampleFormat,
    layout: PlaneLayout,
    width: u32,
    height: u32,
) -> FrameShape {
    let size = |value: u32| usize::try_from(value).expect("at least 32 bits");
    FrameShape::new(sample, layout, size(width), size(height))
}

/// The stride of a plane without padding.
pub(crate) fn row_length(shape: FrameShape, plane: usize) -> usize {
    shape.plane_size(plane).map_or(0, |size| size.width)
}

impl CpuPicture {
    /// Fails if a plane is smaller than the shape says.
    pub(crate) fn check(&self) -> Result<(), String> {
        let count = self.shape.layout.plane_count();
        if self.planes.len() < count {
            return Err(format!("{} planes came out", self.planes.len()));
        }
        for (number, plane) in self.planes.iter().take(count).enumerate() {
            let size = self.shape.plane_size(number).ok_or("a plane is missing")?;
            let needed = plane
                .stride
                .checked_mul(size.height.saturating_sub(1))
                .and_then(|before_last| before_last.checked_add(size.width));
            let fits = needed.is_some_and(|needed| needed <= plane.samples.len());
            if plane.stride < size.width || !fits {
                return Err(format!("plane {number} came out too small"));
            }
        }
        Ok(())
    }

    /// Copies a picture that passed [`CpuPicture::check`] into a frame of the
    /// same shape.
    pub(crate) fn copy_to(&self, frame: &mut FrameMut) -> revontulet_api::Result<()> {
        for number in 0..self.shape.layout.plane_count() {
            let CpuPlane { samples, stride } = &self.planes[number];
            if self.shape.sample == SampleFormat::U8 {
                let rows = frame.rows_mut::<u8>(number)?;
                match samples {
                    Samples::Bytes(samples) => {
                        for (to, from) in rows.zip(samples.chunks(*stride)) {
                            to.copy_from_slice(&from[..to.len()]);
                        }
                    }
                    Samples::Words(samples) => copy(rows, samples, *stride, low_byte),
                    Samples::Integers(samples) => {
                        copy(rows, samples, *stride, |sample| low_byte(low_word(sample)))
                    }
                    Samples::BytePairs(samples) => {
                        let (samples, _) = samples.as_chunks::<2>();
                        copy(rows, samples, *stride, |[low, _]| low);
                    }
                }
            } else {
                let rows = frame.rows_mut::<u16>(number)?;
                match samples {
                    Samples::Bytes(samples) => copy(rows, samples, *stride, u16::from),
                    Samples::Words(samples) => {
                        for (to, from) in rows.zip(samples.chunks(*stride)) {
                            to.copy_from_slice(&from[..to.len()]);
                        }
                    }
                    Samples::Integers(samples) => copy(rows, samples, *stride, low_word),
                    Samples::BytePairs(samples) => {
                        let (samples, _) = samples.as_chunks::<2>();
                        copy(rows, samples, *stride, u16::from_le_bytes);
                    }
                }
            }
        }
        Ok(())
    }
}

fn copy<'frame, From: Copy, To: 'frame>(
    rows: impl Iterator<Item = &'frame mut [To]>,
    samples: &[From],
    stride: usize,
    convert: impl Fn(From) -> To,
) {
    for (to, from) in rows.zip(samples.chunks(stride)) {
        for (to, from) in to.iter_mut().zip(from) {
            *to = convert(*from);
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "decoders keep 8-bit samples within 8 bits"
)]
fn low_byte(sample: u16) -> u8 {
    sample as u8
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "decoders keep samples within their bit depth"
)]
fn low_word(sample: i32) -> u16 {
    sample as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(stride: usize, length: usize) -> CpuPicture {
        CpuPicture {
            shape: shape(SampleFormat::U8, PlaneLayout::Grey, 3, 2),
            planes: vec![CpuPlane {
                samples: Samples::Bytes(vec![0; length]),
                stride,
            }],
        }
    }

    #[test]
    fn planes_that_are_too_small_are_noticed() {
        assert_eq!(picture(3, 6).check(), Ok(()));
        assert_eq!(picture(5, 8).check(), Ok(()), "a short last row");
        for (stride, length) in [(3, 5), (5, 7), (2, 6), (0, 6), (3, 0)] {
            assert!(
                picture(stride, length).check().is_err(),
                "{stride}, {length}"
            );
        }
        let mut none = picture(3, 6);
        none.planes.clear();
        assert!(none.check().is_err(), "no planes");
    }
}

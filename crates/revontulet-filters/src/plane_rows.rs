//! Reading rows as floats and writing them back.

use revontulet_api::ColourRange;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::Result;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;

/// What the numbers in a plane mean: `offset` stands for 0, and `offset + span`
/// for 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Coding {
    sample: SampleFormat,
    offset: f32,
    span: f32,
}

/// What a plane holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlaneKind {
    /// Brightness, or red, green or blue: from 0 to 1.
    Light,
    /// U or V: from -0.5 to 0.5.
    Chroma,
}

impl Coding {
    /// The number that stands for 0.
    pub(crate) fn offset(&self) -> f32 {
        self.offset
    }

    /// How far the numbers for 0 and 1 are apart.
    pub(crate) fn span(&self) -> f32 {
        self.span
    }

    /// The numbers as they are.
    pub(crate) fn plain(sample: SampleFormat) -> Self {
        Self {
            sample,
            offset: 0.0,
            span: 1.0,
        }
    }

    /// The meaning of numbers in the given range (ITU-T H.273, 8.3). Anything
    /// but `Limited` counts as full. Floats have no range.
    pub(crate) fn new(sample: SampleFormat, range: ColourRange, kind: PlaneKind) -> Self {
        let Some(max) = sample.max_value() else {
            return Self::plain(sample);
        };
        let max = f32::from(max);
        // Value 1 of 8 bits, in this format: 1, 4, 16 or 256.
        let unit = (max + 1.0) / 256.0;
        let (offset, span) = match (range, kind) {
            (ColourRange::Limited, PlaneKind::Light) => (16.0 * unit, 219.0 * unit),
            (ColourRange::Limited, PlaneKind::Chroma) => (128.0 * unit, 224.0 * unit),
            (_, PlaneKind::Light) => (0.0, max),
            (_, PlaneKind::Chroma) => (128.0 * unit, max),
        };
        Self {
            sample,
            offset,
            span,
        }
    }
}

/// Reads row `y` of a plane, which has as many samples as `row`.
pub(crate) fn read(
    frame: &Frame,
    plane: usize,
    y: usize,
    coding: Coding,
    row: &mut [f32],
) -> Result<()> {
    match coding.sample {
        SampleFormat::U8 => read_as::<u8>(frame, plane, y, coding, row),
        SampleFormat::F32 => read_as::<f32>(frame, plane, y, coding, row),
        _ => read_as::<u16>(frame, plane, y, coding, row),
    }
}

fn read_as<T: Sample + Into<f32>>(
    frame: &Frame,
    plane: usize,
    y: usize,
    coding: Coding,
    row: &mut [f32],
) -> Result<()> {
    let samples = frame
        .rows::<T>(plane)?
        .nth(y)
        .expect("the caller stays within the plane");
    let factor = 1.0 / coding.span;
    for (out, sample) in row.iter_mut().zip(samples) {
        let value: f32 = (*sample).into();
        *out = (value - coding.offset) * factor;
    }
    Ok(())
}

/// Writes row `y` of a plane, which has as many samples as `row`. Integers are
/// held to their format's range and rounded, after adding `dither`, which
/// repeats along the row.
pub(crate) fn write(
    frame: &mut FrameMut,
    plane: usize,
    y: usize,
    coding: Coding,
    dither: &[f32; 8],
    row: &[f32],
) -> Result<()> {
    // `as` cuts off the fraction.
    match coding.sample {
        SampleFormat::U8 => write_as(frame, plane, y, coding, dither, row, |value| value as u8),
        SampleFormat::F32 => {
            let samples = frame
                .rows_mut::<f32>(plane)?
                .nth(y)
                .expect("the caller stays within the plane");
            samples.copy_from_slice(row);
            Ok(())
        }
        _ => write_as(frame, plane, y, coding, dither, row, |value| value as u16),
    }
}

fn write_as<T: Sample>(
    frame: &mut FrameMut,
    plane: usize,
    y: usize,
    coding: Coding,
    dither: &[f32; 8],
    row: &[f32],
    to_integer: impl Fn(f32) -> T,
) -> Result<()> {
    let samples = frame
        .rows_mut::<T>(plane)?
        .nth(y)
        .expect("the caller stays within the plane");
    let max = coding.sample.max_value().map_or(1.0, f32::from);
    let offset = coding.offset + 0.5;
    for (out, row) in samples.chunks_mut(8).zip(row.chunks(8)) {
        for ((out, value), dither) in out.iter_mut().zip(row).zip(dither) {
            let number = value * coding.span + offset + dither;
            // In this order, what is not a number becomes 0.
            *out = to_integer(number.max(0.0).min(max));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_white_and_grey_are_where_the_standard_says() {
        let coding = |sample, range, kind| {
            let coding = Coding::new(sample, range, kind);
            (coding.offset, coding.offset + coding.span)
        };
        let (limited, full) = (ColourRange::Limited, ColourRange::Full);
        let light = PlaneKind::Light;
        assert_eq!(coding(SampleFormat::U8, limited, light), (16.0, 235.0));
        assert_eq!(coding(SampleFormat::U10, limited, light), (64.0, 940.0));
        assert_eq!(coding(SampleFormat::U16, full, light), (0.0, 65_535.0));
        assert_eq!(coding(SampleFormat::F32, limited, light), (0.0, 1.0));
        let chroma = PlaneKind::Chroma;
        assert_eq!(coding(SampleFormat::U8, limited, chroma).0, 128.0);
        assert_eq!(coding(SampleFormat::U12, full, chroma).0, 2048.0);
    }
}

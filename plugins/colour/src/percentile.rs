//! Where the darkest or brightest part of all samples ends.
//!
//! Between the lowest and the highest sample lie 4096 equal bins. Counting all of
//! them at once would take a GPU too long, as a shader only makes one sample at a
//! time. So it finds the number of the bin digit by digit, with 16 bins each time.

use revontulet_api::PlaneSize;

use crate::near::Near;
use crate::near::Samples;
use crate::step_filter::Rule;

/// Bins that are counted at a time.
pub(crate) const DIGITS: usize = 16;
/// How many times that is.
pub(crate) const ROUNDS: u32 = 3;
/// The number of the last bin.
pub(crate) const LAST_BIN: f32 = 4095.0;

/// Counts the samples of each row that fall into each of 16 bins, which are the
/// columns of the result. Reads the picture, its lowest and its highest sample, and
/// after the first round what [`Found`] made.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Counted {
    pub round: u32,
}

impl Counted {
    /// How many of the 4096 bins are one now.
    fn width(self) -> f32 {
        (DIGITS as f32).powi((ROUNDS - 1 - self.round).cast_signed())
    }

    /// The counts of one row.
    fn row(self, near: &Near<'_>) -> [f32; DIGITS] {
        let (lowest, highest) = (near.sample(1, 0, 0), near.sample(2, 0, 0));
        let scale = LAST_BIN / (highest - lowest).max(f32::MIN_POSITIVE);
        let first = if self.round > 0 {
            near.sample(3, 0, 0) * DIGITS as f32
        } else {
            0.0
        };
        let width = self.width();
        let Samples { samples, size } = near.sources[0];
        let mut counts = [0.0; DIGITS];
        for sample in &samples[near.y * size.width..][..size.width] {
            let bin = ((sample - lowest) * scale).floor();
            let column = (bin / width).floor() - first;
            if (0.0..DIGITS as f32).contains(&column) {
                counts[column as usize] += 1.0;
            }
        }
        counts
    }
}

impl Rule for Counted {
    fn made(&self, near: &Near<'_>) -> f32 {
        self.row(near)[near.x]
    }

    fn make(&self, near: &mut Near<'_>, size: PlaneSize) -> Samples {
        let mut samples = Vec::with_capacity(size.width * size.height);
        for y in 0..size.height {
            near.y = y;
            samples.extend(self.row(near));
        }
        Samples { samples, size }
    }

    fn text(&self) -> String {
        let first = if self.round > 0 {
            format!("source3(vec2(0, 0)) * {DIGITS}.0")
        } else {
            "0.0".to_owned()
        };
        format!(
            "
fn pixel(at: vec2<i32>) -> f32 {{
    let lowest = source1(vec2(0, 0));
    let scale = {LAST_BIN:?} / max(source2(vec2(0, 0)) - lowest, {:?});
    let wanted = {first} + f32(at.x);
    let width = source0_size().x;
    var count = 0.0;
    for (var x = 0; x < width; x++) {{
        let bin = floor((source0(vec2(x, at.y)) - lowest) * scale);
        if floor(bin * {:?}) == wanted {{ count += 1.0; }}
    }}
    return count;
}}
",
            f32::MIN_POSITIVE,
            1.0 / self.width()
        )
    }
}

/// Adds up the rows of source 0. Floats round sums above 16.7 million, by far less
/// than one sample in a thousand.
pub(crate) struct Summed;

impl Rule for Summed {
    fn made(&self, near: &Near<'_>) -> f32 {
        let Samples { samples, size } = near.sources[0];
        let column = samples[near.x..].iter().step_by(size.width);
        column.sum()
    }

    fn text(&self) -> String {
        "
fn pixel(at: vec2<i32>) -> f32 {
    let height = source0_size().y;
    var sum = 0.0;
    for (var y = 0; y < height; y++) { sum += source0(vec2(at.x, y)); }
    return sum;
}
"
        .to_owned()
    }
}

/// Which end of the range is cut off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum End {
    Dark,
    Bright,
}

/// Finds the bin at which more than `most` samples are cut off. Reads the 16 counts,
/// and after the first round its last result: in column 0 the digits of the bin, in
/// column 1 how many samples lie beyond.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Found {
    pub round: u32,
    pub end: End,
    pub most: f32,
}

/// The size of what [`Found`] makes.
pub(crate) fn found_size(like: PlaneSize) -> PlaneSize {
    let mut size = like;
    (size.width, size.height) = (2, 1);
    size
}

impl Rule for Found {
    fn made(&self, near: &Near<'_>) -> f32 {
        let (first, mut beyond) = if self.round > 0 {
            (near.sample(1, 0, 0) * DIGITS as f32, near.sample(1, 1, 0))
        } else {
            (0.0, 0.0)
        };
        let mut digit = 0;
        for step in 0..DIGITS {
            digit = match self.end {
                End::Dark => step,
                End::Bright => DIGITS - 1 - step,
            };
            let count = near.sample(0, digit.cast_signed(), 0);
            if beyond + count > self.most {
                break;
            }
            beyond += count;
        }
        if near.x == 0 {
            first + digit as f32
        } else {
            beyond
        }
    }

    fn text(&self) -> String {
        let (first, beyond) = if self.round > 0 {
            (
                format!("source1(vec2(0, 0)) * {DIGITS}.0"),
                "source1(vec2(1, 0))",
            )
        } else {
            ("0.0".to_owned(), "0.0")
        };
        let digit = match self.end {
            End::Dark => "step".to_owned(),
            End::Bright => format!("{} - step", DIGITS - 1),
        };
        format!(
            "
fn pixel(at: vec2<i32>) -> f32 {{
    var beyond = {beyond};
    var digit = 0;
    for (var step = 0; step < {DIGITS}; step++) {{
        digit = {digit};
        let count = source0(vec2(digit, 0));
        if beyond + count > {:?} {{ break; }}
        beyond += count;
    }}
    if at.x == 0 {{ return {first} + f32(digit); }}
    return beyond;
}}
",
            self.most
        )
    }
}

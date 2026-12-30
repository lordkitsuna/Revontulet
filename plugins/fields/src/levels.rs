//! Samples as whole numbers, for filters that compare frames. Floats are taken as
//! 16-bit numbers, so sums do not depend on their order.

use revontulet_api::SampleFormat;

/// The number of white. Differences between samples are in these steps.
pub(crate) fn highest(sample: SampleFormat) -> i32 {
    sample.max_value().unwrap_or(u16::MAX).into()
}

/// How many of these numbers are one step of 8-bit video: 1, 4, 16 or 256.
pub(crate) fn step(sample: SampleFormat) -> i32 {
    (highest(sample) + 1) / 256
}

/// A float as such a number.
pub(crate) fn of_float(sample: f32) -> i32 {
    (sample.clamp(-4.0, 4.0) * 65_535.0 + 0.5).floor() as i32
}

/// WGSL with `level(sample)`, which does the same.
pub(crate) fn text(sample: SampleFormat) -> &'static str {
    if sample == SampleFormat::F32 {
        "
fn level(sample: f32) -> i32 {
    return i32(floor(clamp(sample, -4.0, 4.0) * 65535.0 + 0.5));
}
"
    } else {
        "
fn level(sample: f32) -> i32 { return i32(sample); }
"
    }
}

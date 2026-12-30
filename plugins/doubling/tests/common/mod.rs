//! The clip that the tests filter.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_testkit::Position;

/// How many steps of the format one step of 8-bit video is.
pub(crate) fn step(sample: SampleFormat) -> f32 {
    sample
        .max_value()
        .map_or(1.0 / 255.0, |most| (f32::from(most) + 1.0) / 256.0)
}

/// A slanted edge with noise, in steps of 8-bit video. It moves from frame to frame.
pub(crate) fn edge(at: Position) -> f32 {
    let x = at.x + 40 * at.plane;
    let noise = (x * 7919 + at.y * 104_729) * (x + at.y * 31 + 17) % 1009 / 60;
    let is_right = (x + 9 * at.frame) * 3 > at.y * 2 + 60;
    (if is_right { 150.0 } else { 40.0 }) + noise as f32
}

/// Two frames that state `properties`.
pub(crate) fn clip(
    sample: SampleFormat,
    layout: PlaneLayout,
    size: (usize, usize),
    properties: FrameProperties,
) -> Clip {
    let shape = FrameShape::new(sample, layout, size.0, size.1);
    let info = ClipInfo::try_new(shape, 2).expect("a valid clip");
    let paint = move |at: Position| edge(at) * step(sample);
    revontulet_testkit::painted_clip(info, properties, paint)
}

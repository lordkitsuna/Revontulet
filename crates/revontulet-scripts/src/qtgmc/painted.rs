//! Clips for the tests of single steps.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;

pub(super) const HEIGHT: usize = 32;
const WIDTH: usize = 32;

/// Grey floats, by the number of the frame and the row. In steps of 8-bit video, as everything
/// here.
pub(super) fn rows(
    frames: usize,
    paint: impl Fn(usize, usize) -> f32 + Send + Sync + 'static,
) -> Clip {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, frames).expect("a valid clip");
    revontulet_testkit::painted_clip(info, FrameProperties::default(), move |at| {
        paint(at.frame, at.y) / 255.0
    })
}

/// A sample of each row of a frame.
pub(super) fn column(clip: &Clip, n: usize) -> Vec<f32> {
    let frame = revontulet_testkit::render_frame(clip, n).expect("it renders");
    let rows = frame.rows::<f32>(0).expect("floats");
    rows.map(|row| row[WIDTH / 2] * 255.0).collect()
}

pub(super) fn check_column(clip: &Clip, n: usize, expected: impl Fn(usize) -> f32) {
    for (y, found) in column(clip, n).into_iter().enumerate() {
        let expected = expected(y);
        assert!(
            (found - expected).abs() < 0.02,
            "row {y}: {found}, {expected}"
        );
    }
}

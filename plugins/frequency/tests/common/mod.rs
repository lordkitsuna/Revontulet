//! The clip that the tests filter, and reading some of its samples.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;
use revontulet_testkit::Position;

/// A number from 0 to 1008 that looks random.
pub(crate) fn scrambled(a: usize, b: usize) -> usize {
    (a * 7919 + b * 104_729 + 12_345) * (a + b * 31 + 17) % 1009
}

/// A moving picture of 8 bits with noise.
pub(crate) fn noisy(at: Position) -> f32 {
    let (n, x, y) = (at.frame, at.x + 50 * at.plane, at.y);
    let noise = scrambled(x + y * 96 + n * 6151, 7) % 21;
    (50 + (x * 5 + y * 3 + n * 4) % 80 + noise) as f32
}

/// How many steps of the format one step of 8-bit video is.
pub(crate) fn step(sample: SampleFormat) -> f32 {
    sample
        .max_value()
        .map_or(1.0 / 255.0, |most| (f32::from(most) + 1.0) / 256.0)
}

pub(crate) fn clip(
    sample: SampleFormat,
    layout: PlaneLayout,
    size: (usize, usize),
    frames: usize,
) -> Clip {
    let shape = FrameShape::new(sample, layout, size.0, size.1);
    let info = ClipInfo::try_new(shape, frames).expect("a valid clip");
    let paint = move |at: Position| noisy(at) * step(sample);
    revontulet_testkit::painted_clip(info, FrameProperties::default(), paint)
}

/// Six samples of a plane of frame 0 and of frame 4, in steps of the format.
pub(crate) fn some_samples<T: Sample + Into<f32>>(made: &Clip, plane: usize) -> [f32; 12] {
    let (width, height) = (made.info().width, made.info().height);
    let places = [
        (0, 0),
        (13, 7),
        (20, 11),
        (5, height - 3),
        (width - 2, 3),
        (width - 1, height - 1),
    ];
    let frames = [0, 4].map(|n| revontulet_testkit::render_frame(made, n).expect("it renders"));
    std::array::from_fn(|at| {
        let (x, y) = places[at % 6];
        let mut rows = frames[at / 6].rows::<T>(plane).expect("the right type");
        rows.nth(y).expect("the row exists")[x].into()
    })
}

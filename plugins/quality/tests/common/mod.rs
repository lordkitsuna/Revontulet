//! Pictures to compare, for all tests of this plugin.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourPrimaries;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Rational;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_api::TransferFunction;
use revontulet_testkit::Position;

/// What happened to a picture.
#[derive(Clone, Copy, Debug)]
pub enum Change {
    Same,
    Noise,
    Blocks,
    Colour,
}

/// A sample of 8 bits in sRGB.
fn original(x: usize, y: usize, plane: usize) -> f32 {
    let slope = x * 3 + y * (plane + 1) * 2;
    let squares = (x / 9 + y / 7) % 3 * 40;
    let detail = (x * x + y * y * 3 + x * y) % (11 + plane);
    ((slope + squares + detail) % 236 + 10) as f32
}

fn changed(change: Change, at: Position) -> f32 {
    let Position { x, y, plane, .. } = at;
    let sample = original(x, y, plane);
    let changed = match change {
        Change::Same => sample,
        Change::Noise => sample + ((x * 7919 + y * 104_729 + x * y * 13) % 31) as f32 - 15.0,
        Change::Blocks => original(x / 4 * 4, y / 4 * 4, plane),
        Change::Colour => sample + [12.0, 0.0, -20.0][plane],
    };
    changed.clamp(0.0, 255.0)
}

fn linear(sample: f32) -> f32 {
    let value = sample / 255.0;
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

pub fn stated() -> FrameProperties {
    let mut properties = FrameProperties::default();
    properties.colour.transfer = TransferFunction::Linear;
    properties.colour.primaries = ColourPrimaries::Bt709;
    properties
}

pub fn info(size: [usize; 2]) -> ClipInfo {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Rgb, size[0], size[1]);
    ClipInfo::try_new(shape, 1).expect("a valid clip")
}

pub fn picture(change: Change, size: [usize; 2], properties: FrameProperties) -> Clip {
    let paint = move |at| linear(changed(change, at));
    revontulet_testkit::painted_clip(info(size), properties, paint)
}

/// The only sample of the first frame, the same on the CPU and the GPU but for `tolerance`.
pub fn score(clip: &Clip, tolerance: f32) -> f32 {
    revontulet_testkit::check_gpu(clip, tolerance);
    let frame = revontulet_testkit::render_frame(clip, 0).expect("it renders");
    let mut rows = frame.rows::<f32>(0).expect("floats");
    rows.next().expect("a row")[0]
}

/// What a frame states that has a time, and what its result does.
pub fn times() -> [FrameProperties; 2] {
    [stated(), FrameProperties::default()].map(|mut properties| {
        properties.timestamp = Some(Rational::new(3, 1));
        properties.duration = Some(Rational::new(1, 24));
        properties
    })
}

/// Colours that BT.709 does not have need less than no light of its primaries.
pub fn negative_light() -> [Clip; 2] {
    [Change::Noise, Change::Same].map(|change| {
        let paint = move |at: Position| {
            let least = if at.plane == 1 { 0.0 } else { 0.4 };
            linear(changed(change, at)) - least
        };
        revontulet_testkit::painted_clip(info([64, 48]), stated(), paint)
    })
}

/// Nothing is known about pictures with one or many samples that are no usable numbers.
pub fn check_unusable(compare: impl Fn(Clip, Clip) -> Result<Clip>) {
    let size = [70, 40];
    for sample in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 2e6] {
        for is_everywhere in [false, true] {
            let paint = move |at: Position| {
                let is_there = is_everywhere || (at.x, at.y, at.plane) == (66, 37, 2);
                if is_there { sample } else { 0.5 }
            };
            let damaged = revontulet_testkit::painted_clip(info(size), stated(), paint);
            let sound = picture(Change::Same, size, stated());
            for (clip, original) in [(&damaged, &sound), (&sound, &damaged), (&damaged, &damaged)] {
                let compared = compare(clip.clone(), original.clone()).expect("valid");
                assert!(score(&compared, 0.0).is_nan(), "{sample}, {is_everywhere}");
            }
        }
    }
    let bright = revontulet_testkit::painted_clip(info(size), stated(), |_| 1e6);
    let compared = compare(bright.clone(), bright).expect("valid");
    // Graphics cards round so bright pictures a little differently.
    assert!(!score(&compared, 0.01).is_nan(), "just usable");
}

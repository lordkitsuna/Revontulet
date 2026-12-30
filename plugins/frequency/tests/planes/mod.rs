//! Which planes a filter left alone.

use revontulet_api::Frame;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;

/// Whether each of three planes is the same in both frames.
pub(crate) fn same(before: &Frame, after: &Frame) -> [bool; 3] {
    [0, 1, 2].map(|plane| match before.shape().sample {
        SampleFormat::U8 => is_same::<u8>(before, after, plane),
        SampleFormat::F32 => is_same::<f32>(before, after, plane),
        _ => is_same::<u16>(before, after, plane),
    })
}

fn is_same<T: Sample + PartialEq>(before: &Frame, after: &Frame, plane: usize) -> bool {
    let before = before.rows::<T>(plane).expect("the right type");
    before.eq(after.rows::<T>(plane).expect("the right type"))
}

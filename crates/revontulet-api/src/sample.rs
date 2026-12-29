//! The Rust types samples are stored as.

use crate::SampleFormat;

/// A type samples can be read as: `u8`, `u16` or `f32`. Only this crate can
/// implement it.
pub trait Sample: sealed::Stored {}

impl Sample for u8 {}
impl Sample for u16 {}
impl Sample for f32 {}

/// The samples of one plane, row after row without gaps.
#[derive(Clone, Debug)]
pub enum PlaneData {
    U8(Vec<u8>),
    U16(Vec<u16>),
    F32(Vec<f32>),
}

impl PlaneData {
    pub(crate) fn zeroed(sample: SampleFormat, count: usize) -> Self {
        match sample {
            SampleFormat::U8 => Self::U8(vec![0; count]),
            SampleFormat::U10 | SampleFormat::U12 | SampleFormat::U16 => Self::U16(vec![0; count]),
            SampleFormat::F32 => Self::F32(vec![0.0; count]),
        }
    }
}

pub(crate) mod sealed {
    use super::PlaneData;

    /// Access to the storage without reinterpreting it. Not reachable from
    /// outside, so nobody else can implement `Sample`.
    pub trait Stored: Copy + Send + Sync + 'static {
        const NAME: &'static str;
        fn slice(data: &PlaneData) -> Option<&[Self]>;
        fn slice_mut(data: &mut PlaneData) -> Option<&mut [Self]>;
    }

    macro_rules! stored {
        ($type:ty, $variant:ident) => {
            impl Stored for $type {
                const NAME: &'static str = stringify!($type);

                fn slice(data: &PlaneData) -> Option<&[Self]> {
                    match data {
                        PlaneData::$variant(samples) => Some(samples),
                        _ => None,
                    }
                }

                fn slice_mut(data: &mut PlaneData) -> Option<&mut [Self]> {
                    match data {
                        PlaneData::$variant(samples) => Some(samples),
                        _ => None,
                    }
                }
            }
        };
    }

    stored!(u8, U8);
    stored!(u16, U16);
    stored!(f32, F32);
}

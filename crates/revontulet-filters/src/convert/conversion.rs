//! What a script asks a conversion to do.

use revontulet_api::ColourDescription;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;

use crate::Dither;
use crate::ResizeKernel;

/// What to change. The default changes nothing.
///
/// - Going from floats to integers needs `colour.range`, as floats have none.
/// - Going from RGB to anything else needs `colour.matrix`.
/// - Going to 4:2:0 needs `colour.chroma_location`, unless the input is 4:2:0 or
///   4:2:2 and its frames state one.
/// - Anything else that is needed has to be stated by the frames.
///
/// Changing the transfer function follows the curves of ITU-T H.273. PQ and HLG
/// cannot be turned into other curves, nor the other way round, because that
/// takes tone mapping, not a formula. Colours that the output cannot hold are
/// cut off at its limits. Floats hold them all, except that light above the
/// 10,000 candela per square metre of PQ is cut off there. YUV frames whose matrix
/// is `Identity`, which hold RGB in fact, are refused.
///
/// ```
/// use revontulet_api::SampleFormat;
/// use revontulet_filters::Conversion;
///
/// let mut to_ten_bits = Conversion::default();
/// to_ten_bits.sample = Some(SampleFormat::U10);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Conversion {
    /// How to store samples. `None` keeps the format.
    pub sample: Option<SampleFormat>,
    /// Which planes to make. `None` keeps the layout.
    pub layout: Option<PlaneLayout>,
    /// The colours to convert to. What is unspecified stays as it is.
    pub colour: ColourDescription,
    /// How to round to integers.
    pub dither: Dither,
    /// How to scale chroma planes, if the conversion takes that.
    pub chroma_kernel: ResizeKernel,
}

impl Default for Conversion {
    fn default() -> Self {
        Self {
            sample: None,
            layout: None,
            colour: ColourDescription::default(),
            dither: Dither::default(),
            chroma_kernel: ResizeKernel::Bicubic {
                b: 1.0 / 3.0,
                c: 1.0 / 3.0,
            },
        }
    }
}

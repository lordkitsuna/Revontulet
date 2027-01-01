//! What colours a clip has most likely if its file does not say.

use revontulet::ChromaLocation;
use revontulet::ColourDescription;
use revontulet::ColourPrimaries;
use revontulet::ColourRange;
use revontulet::MatrixCoefficients;
use revontulet::PlaneLayout;
use revontulet::TransferFunction;

/// Fills in what the colour does not say with what is usual, as players do.
pub(crate) fn assumed(
    mut colour: ColourDescription,
    layout: PlaneLayout,
    height: usize,
) -> ColourDescription {
    /// The most rows of a picture that is taken for a DVD or a broadcast of its time.
    const MOST_ROWS_OF_SD: usize = 576;
    let (matrix, range) = match layout {
        PlaneLayout::Rgb => (MatrixCoefficients::Identity, ColourRange::Full),
        _ if height <= MOST_ROWS_OF_SD => (MatrixCoefficients::Smpte170M, ColourRange::Limited),
        _ => (MatrixCoefficients::Bt709, ColourRange::Limited),
    };
    if colour.matrix == MatrixCoefficients::Unspecified {
        colour.matrix = matrix;
    }
    if colour.range == ColourRange::Unspecified {
        colour.range = range;
    }
    if colour.primaries == ColourPrimaries::Unspecified {
        colour.primaries = ColourPrimaries::Bt709;
    }
    if colour.transfer == TransferFunction::Unspecified {
        colour.transfer = TransferFunction::Bt709;
    }
    if colour.chroma_location == ChromaLocation::Unspecified {
        colour.chroma_location = ChromaLocation::Left;
    }
    colour
}

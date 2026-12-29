//! Turns the code points of ITU-T H.273 into the API's names. Codes that are
//! not listed are reserved or mean "unknown".

use revontulet_api::ChromaLocation;
use revontulet_api::ColourPrimaries;
use revontulet_api::MatrixCoefficients;
use revontulet_api::TransferFunction;

pub(crate) fn primaries(code: u8) -> ColourPrimaries {
    match code {
        1 => ColourPrimaries::Bt709,
        4 => ColourPrimaries::Bt470M,
        5 => ColourPrimaries::Bt470Bg,
        6 => ColourPrimaries::Smpte170M,
        7 => ColourPrimaries::Smpte240M,
        8 => ColourPrimaries::Film,
        9 => ColourPrimaries::Bt2020,
        10 => ColourPrimaries::SmpteSt428,
        11 => ColourPrimaries::DciP3,
        12 => ColourPrimaries::DisplayP3,
        22 => ColourPrimaries::Ebu3213,
        _ => ColourPrimaries::Unspecified,
    }
}

pub(crate) fn transfer(code: u8) -> TransferFunction {
    match code {
        1 => TransferFunction::Bt709,
        4 => TransferFunction::Gamma22,
        5 => TransferFunction::Gamma28,
        6 => TransferFunction::Smpte170M,
        7 => TransferFunction::Smpte240M,
        8 => TransferFunction::Linear,
        9 => TransferFunction::Log100,
        10 => TransferFunction::Log316,
        11 => TransferFunction::Iec61966_2_4,
        12 => TransferFunction::Bt1361,
        13 => TransferFunction::Srgb,
        14 => TransferFunction::Bt2020TenBit,
        15 => TransferFunction::Bt2020TwelveBit,
        16 => TransferFunction::Pq,
        17 => TransferFunction::SmpteSt428,
        18 => TransferFunction::Hlg,
        _ => TransferFunction::Unspecified,
    }
}

pub(crate) fn matrix(code: u8) -> MatrixCoefficients {
    match code {
        0 => MatrixCoefficients::Identity,
        1 => MatrixCoefficients::Bt709,
        4 => MatrixCoefficients::Fcc,
        5 => MatrixCoefficients::Bt470Bg,
        6 => MatrixCoefficients::Smpte170M,
        7 => MatrixCoefficients::Smpte240M,
        8 => MatrixCoefficients::YCgCo,
        9 => MatrixCoefficients::Bt2020NonConstant,
        10 => MatrixCoefficients::Bt2020Constant,
        11 => MatrixCoefficients::SmpteSt2085,
        12 => MatrixCoefficients::ChromaticityNonConstant,
        13 => MatrixCoefficients::ChromaticityConstant,
        14 => MatrixCoefficients::ICtCp,
        _ => MatrixCoefficients::Unspecified,
    }
}

/// From `chroma_sample_loc_type`.
pub(crate) fn chroma_location(code: u8) -> ChromaLocation {
    match code {
        0 => ChromaLocation::Left,
        1 => ChromaLocation::Center,
        2 => ChromaLocation::TopLeft,
        3 => ChromaLocation::Top,
        4 => ChromaLocation::BottomLeft,
        5 => ChromaLocation::Bottom,
        _ => ChromaLocation::Unspecified,
    }
}

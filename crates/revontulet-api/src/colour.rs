//! How sample values map to colours. The names follow ITU-T H.273.

/// How a frame's sample values map to colours. Everything starts out
/// unspecified. A filter that needs a missing value returns an error or takes
/// an argument; it never guesses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct ColourDescription {
    /// The colours of pure red, green and blue, and of white.
    pub primaries: ColourPrimaries,
    /// How stored values relate to light.
    pub transfer: TransferFunction,
    /// How Y, U and V are made from red, green and blue.
    pub matrix: MatrixCoefficients,
    /// Which stored values mean black and white.
    pub range: ColourRange,
    /// Where chroma samples sit between luma samples.
    pub chroma_location: ChromaLocation,
}

/// The colours of pure red, green and blue, and of white.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ColourPrimaries {
    /// Not known.
    #[default]
    Unspecified,
    /// BT.709, HD video and sRGB.
    Bt709,
    /// BT.470 System M, old NTSC.
    Bt470M,
    /// BT.470 System B/G, PAL and SECAM.
    Bt470Bg,
    /// SMPTE 170M, NTSC.
    Smpte170M,
    /// SMPTE 240M, early HD.
    Smpte240M,
    /// Generic film.
    Film,
    /// BT.2020 and BT.2100, UHD and HDR video.
    Bt2020,
    /// SMPTE ST 428-1, CIE XYZ.
    SmpteSt428,
    /// SMPTE RP 431-2, cinema P3.
    DciP3,
    /// SMPTE EG 432-1, P3 with a D65 white.
    DisplayP3,
    /// EBU Tech 3213-E.
    Ebu3213,
}

/// How stored values relate to light.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TransferFunction {
    /// Not known.
    #[default]
    Unspecified,
    /// BT.709.
    Bt709,
    /// A plain power of 2.2, BT.470 System M.
    Gamma22,
    /// A plain power of 2.8, BT.470 System B/G.
    Gamma28,
    /// SMPTE 170M, the same curve as BT.709.
    Smpte170M,
    /// SMPTE 240M.
    Smpte240M,
    /// Values proportional to light.
    Linear,
    /// Logarithmic, 100:1.
    Log100,
    /// Logarithmic, 100 times the square root of 10 to 1.
    Log316,
    /// IEC 61966-2-4, xvYCC.
    Iec61966_2_4,
    /// BT.1361 extended gamut.
    Bt1361,
    /// IEC 61966-2-1, sRGB.
    Srgb,
    /// BT.2020 for 10-bit video, the same curve as BT.709.
    Bt2020TenBit,
    /// BT.2020 for 12-bit video, the same curve as BT.709.
    Bt2020TwelveBit,
    /// SMPTE ST 2084, the PQ curve of HDR10.
    Pq,
    /// SMPTE ST 428-1.
    SmpteSt428,
    /// ARIB STD-B67, hybrid log-gamma.
    Hlg,
}

/// How Y, U and V are made from red, green and blue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MatrixCoefficients {
    /// Not known.
    #[default]
    Unspecified,
    /// No conversion: the planes are red, green and blue.
    Identity,
    /// BT.709.
    Bt709,
    /// The old FCC values.
    Fcc,
    /// BT.470 System B/G, the same values as SMPTE 170M.
    Bt470Bg,
    /// SMPTE 170M, the same values as BT.601.
    Smpte170M,
    /// SMPTE 240M.
    Smpte240M,
    /// YCgCo.
    YCgCo,
    /// BT.2020, non-constant luminance.
    Bt2020NonConstant,
    /// BT.2020, constant luminance.
    Bt2020Constant,
    /// SMPTE ST 2085.
    SmpteSt2085,
    /// Derived from the primaries, non-constant luminance.
    ChromaticityNonConstant,
    /// Derived from the primaries, constant luminance.
    ChromaticityConstant,
    /// BT.2100 ICtCp.
    ICtCp,
}

/// Which stored values mean black and white.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ColourRange {
    /// Not known.
    #[default]
    Unspecified,
    /// Black is 16 and white is 235 in 8 bits. Usual for video.
    Limited,
    /// Every value is used, from 0 to the maximum.
    Full,
}

/// Where chroma samples sit between luma samples.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ChromaLocation {
    /// Not known.
    #[default]
    Unspecified,
    /// On the left column, halfway between rows.
    Left,
    /// In the middle of the four luma samples.
    Center,
    /// On the top left luma sample.
    TopLeft,
    /// On the top row, halfway between columns.
    Top,
    /// On the bottom left luma sample.
    BottomLeft,
    /// On the bottom row, halfway between columns.
    Bottom,
}

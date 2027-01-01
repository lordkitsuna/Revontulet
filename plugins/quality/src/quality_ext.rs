//! The trait that adds the measures to clips.

use revontulet_api::Clip;
use revontulet_api::Result;

use crate::ButteraugliSettings;
use crate::butteraugli;
use crate::gmsd::Gmsd;
use crate::planes;
use crate::sealed::Sealed;
use crate::ssim::Ssim;
use crate::ssimulacra2;
use crate::xpsnr;

/// Adds measures of quality to [`Clip`].
pub trait QualityExt: Sealed + Sized {
    /// Compares each frame with that of `original` by SSIMULACRA2. The result has one float
    /// sample for each frame: 100 if both are the same, about 90 if nobody sees a difference,
    /// 70 for high, 50 for medium and 30 for low quality. It can be below 0.
    ///
    /// Both clips have to be RGB in floats and linear light, with the primaries of BT.709.
    /// `convert` of `revontulet-filters` makes that of any clip: ask it for `SampleFormat::F32`,
    /// `PlaneLayout::Rgb`, `TransferFunction::Linear` and `ColourPrimaries::Bt709`. The scores
    /// depend on what the clip states before. The original program takes pictures as sRGB.
    ///
    /// The result of a frame is NaN if a sample of it or of the original is NaN, infinite, or
    /// more than a million times as bright as white.
    ///
    /// # Errors
    /// If a clip is not RGB in floats, has less than 8 rows or columns, or both have different
    /// sizes or lengths. When rendering, if a frame does not state linear light and those
    /// primaries, or is interlaced.
    fn ssimulacra2(self, original: Clip) -> Result<Clip>;

    /// Compares each frame with that of `original` by Butteraugli. By default the result has one
    /// float sample for each frame: 0 if both are the same, below 1 if hardly anybody sees a
    /// difference, and more the worse it is. See [`ButteraugliResult`] for other results.
    ///
    /// The clips have to be the same as for [`ssimulacra2`](Self::ssimulacra2), and the result is
    /// NaN for the same frames, also all of a map.
    ///
    /// [`ButteraugliResult`]: crate::ButteraugliResult
    ///
    /// # Errors
    /// The same as for [`ssimulacra2`](Self::ssimulacra2), and if the brightness is out of range.
    fn butteraugli(self, original: Clip, settings: &ButteraugliSettings) -> Result<Clip>;

    /// Compares each frame with that of `original` by XPSNR, in dB: the more, the better, and
    /// infinite if both are the same. It is the PSNR, but errors weigh less where the original has
    /// many details or moves. Both clips have to be YUV or grey in whole numbers.
    ///
    /// Each frame of the result has one sample in each plane: the results of Y, U and V. For one
    /// number, (6 Y + U + V) / 8 is common. For the mean of a clip, do not add up dB: take the mean
    /// of `10^(-dB / 20)`, of which -20 times the logarithm to base 10 is the result.
    ///
    /// Frames before the first one count as black, so the first frame weighs errors less. With
    /// 32 frames per second or more, two earlier frames count, for which `original` has to state its
    /// frame rate.
    ///
    /// # Errors
    /// If the clips are RGB or in floats, or differ in format, size or length. When rendering, if a
    /// frame is interlaced.
    fn xpsnr(self, original: Clip) -> Result<Clip>;

    /// Compares each frame with that of `original` by SSIM: 1 if both are the same, and less the
    /// worse it is. It compares means, contrast and patterns in small windows. Each frame of the
    /// result has one sample in each plane, as with [`xpsnr`](Self::xpsnr).
    ///
    /// The clips can be of any format. Samples are compared as they are stored. With very little
    /// damage the result can be 1 too, as floats have no number so near to it.
    ///
    /// The result of a plane is NaN if a sample of it or of the original is NaN, infinite, or more
    /// than a million times as bright as white.
    ///
    /// # Errors
    /// If the clips differ in format, size or length, or if a plane has less than 11 rows or
    /// columns. When rendering, if a frame is interlaced.
    fn ssim(self, original: Clip) -> Result<Clip>;

    /// Compares each frame with that of `original` by GMSD: 0 if both are the same, and more the
    /// worse it is. It compares how steep edges and details are, and gives how unevenly the damage
    /// is spread. So a change that is the same everywhere hardly counts. The clips and the result
    /// are as with [`ssim`](Self::ssim).
    ///
    /// # Errors
    /// If the clips differ in format, size or length. When rendering, if a frame is interlaced.
    fn gmsd(self, original: Clip) -> Result<Clip>;
}

impl QualityExt for Clip {
    fn ssimulacra2(self, original: Clip) -> Result<Clip> {
        ssimulacra2::ssimulacra2(self, original)
    }

    fn butteraugli(self, original: Clip, settings: &ButteraugliSettings) -> Result<Clip> {
        butteraugli::butteraugli(self, original, settings)
    }

    fn xpsnr(self, original: Clip) -> Result<Clip> {
        xpsnr::xpsnr(self, original)
    }

    fn ssim(self, original: Clip) -> Result<Clip> {
        planes::measured::<Ssim>(self, original)
    }

    fn gmsd(self, original: Clip) -> Result<Clip> {
        planes::measured::<Gmsd>(self, original)
    }
}

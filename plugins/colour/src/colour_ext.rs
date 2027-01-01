//! The trait that adds the filters to clips.

use revontulet_api::Clip;
use revontulet_api::Result;

use crate::ClaheSettings;
use crate::HdrToSdrSettings;
use crate::RetinexSettings;
use crate::ToneCurve;
use crate::TweakSettings;
use crate::clahe;
use crate::hdr;
use crate::retinex;
use crate::sealed::Sealed;
use crate::tone_map;
use crate::tweak;

/// Adds the filters of this plugin to [`Clip`].
pub trait ColourExt: Sealed + Sized {
    /// Changes hue, saturation, brightness and contrast of YUV, or the last two of
    /// grey.
    ///
    /// # Errors
    /// If a setting is out of its range, or for RGB. When rendering, it refuses
    /// frames in integers that do not state their colour range.
    fn tweak(self, settings: &TweakSettings) -> Result<Clip>;

    /// Brings out contrast tile by tile, such as details in fog or in the dark. Each tile gets a curve
    /// after how often each level of brightness occurs in it, and in between the curves blend. Works
    /// on the brightness alone, or on red, green and blue each. Every frame gets its own curves, so
    /// brightness may flicker, and noise grows with contrast.
    ///
    /// # Errors
    /// If a setting is out of its range, or there are more tiles than samples. When rendering, it
    /// refuses integers that do not state their colour range, and RGB of limited range.
    fn clahe(self, settings: &ClaheSettings) -> Result<Clip>;

    /// Fits light that is brighter than white into the range from 0 to 1. Takes RGB
    /// in floats, with linear light or PQ, the curve of HDR10: `convert` makes that.
    /// Gives linear light, which `convert` takes to any other curve. First it
    /// multiplies all light by `exposure`, from 0.001 to 1000. Each colour is mapped
    /// by itself, so very bright ones get paler.
    ///
    /// # Errors
    /// If a setting is out of its range, or the clip has another format. When
    /// rendering, it refuses frames that state another transfer function or none.
    fn tone_map(self, curve: &ToneCurve, exposure: f32) -> Result<Clip>;

    /// Makes ordinary video of HDR: a picture for screens of BT.709, whose white is as bright as that
    /// of the HDR. The brightness of each scene is fitted into the range of the screen, and colours
    /// that it cannot show move to near ones of about the same hue. Takes RGB in floats with the
    /// primaries of BT.2020 and PQ or HLG, which is what `convert` makes of HDR video, and gives RGB
    /// in floats, which `convert` turns into YUV. `docs/filters.md` shows all three steps.
    ///
    /// # Errors
    /// If a setting is out of its range, or the clip has another format. When rendering, it refuses
    /// frames that do not state those primaries and one of those curves, and interlaced ones if
    /// `detail` is set.
    fn hdr_to_sdr(self, settings: &HdrToSdrSettings) -> Result<Clip>;

    /// Brings out what hides in the dark: each place is compared with its
    /// surroundings of several sizes. Works on the brightness alone, and moves
    /// colours along. Every frame is stretched to the full range by itself, so
    /// brightness may flicker.
    ///
    /// # Errors
    /// If a setting is out of its range, or for 4:2:0 and 4:2:2: convert those
    /// first. When rendering, it refuses frames known to be interlaced, integers
    /// that do not state their colour range, and RGB of limited range.
    fn retinex(self, settings: &RetinexSettings) -> Result<Clip>;

    /// The same for red, green and blue apart, which also removes a colour cast.
    /// `restore` brings back some of the colour that is lost that way, from 0.1
    /// to 10000. 125 is usual. `chroma_protect` does nothing here.
    ///
    /// # Errors
    /// As for [`retinex`](Self::retinex), and for all but RGB.
    fn retinex_rgb(self, settings: &RetinexSettings, restore: f32) -> Result<Clip>;
}

impl ColourExt for Clip {
    fn tweak(self, settings: &TweakSettings) -> Result<Clip> {
        tweak::tweak(self, settings)
    }

    fn clahe(self, settings: &ClaheSettings) -> Result<Clip> {
        clahe::clahe(self, settings)
    }

    fn tone_map(self, curve: &ToneCurve, exposure: f32) -> Result<Clip> {
        tone_map::tone_map(self, curve, exposure)
    }

    fn hdr_to_sdr(self, settings: &HdrToSdrSettings) -> Result<Clip> {
        hdr::hdr_to_sdr(self, settings)
    }

    fn retinex(self, settings: &RetinexSettings) -> Result<Clip> {
        retinex::retinex(self, settings)
    }

    fn retinex_rgb(self, settings: &RetinexSettings, restore: f32) -> Result<Clip> {
        retinex::retinex_rgb(self, settings, restore)
    }
}

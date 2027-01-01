//! The settings, and how the parts come together.

use revontulet_api::Clip;
use revontulet_api::ColourPrimaries;
use revontulet_api::Error;
use revontulet_api::FrameProperties;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_api::TransferFunction;

use crate::hdr::curve;
use crate::hdr::detail::HdrDetail;
use crate::hdr::gamut;
use crate::hdr::mapped;
use crate::hdr::mapping::HdrGamutMapping;
use crate::hdr::measured;
use crate::hdr::tone::HdrToneCurve;

pub(super) const NAME: &str = "hdr_to_sdr";

/// More are of no use, and each has to be measured for the first frame.
const MAX_FRAMES: usize = 120;

/// How bright the brightest places of an HDR video are taken to be.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum HdrBrightness {
    /// Measures each frame, so that dark scenes keep their brightness and bright ones their details.
    #[non_exhaustive]
    Measured {
        /// How many frames before a frame count too, up to 120, so that brightness does not flicker.
        /// None from before a change of scene does.
        frames_before: usize,
    },
    /// The same for all frames.
    #[non_exhaustive]
    Fixed {
        /// In candela per square metre, from 100 to 10000. The metadata of a video often tell it.
        peak: f32,
    },
}

impl HdrBrightness {
    /// Measures each frame, together with so many before it.
    #[must_use]
    pub const fn measured(frames_before: usize) -> Self {
        Self::Measured { frames_before }
    }

    /// The same peak for all frames, in candela per square metre.
    #[must_use]
    pub const fn fixed(peak: f32) -> Self {
        Self::Fixed { peak }
    }
}

/// Which colours an HDR video makes use of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum HdrGamut {
    /// Those of digital cinema. Nearly all films and series keep to them.
    DisplayP3,
    /// All that BT.2020 has. Other colours get a little paler with it.
    Bt2020,
}

/// How [`hdr_to_sdr`](crate::ColourExt::hdr_to_sdr) works.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct HdrToSdrSettings {
    /// How bright the video is. By default it is measured, with 24 frames before.
    pub brightness: HdrBrightness,
    /// Which colours it uses. Those of digital cinema by default.
    pub gamut: HdrGamut,
    /// Where colours go that ordinary video cannot show. `Perceptual` by default.
    pub mapping: HdrGamutMapping,
    /// How the brightness is fitted into that of ordinary video. `Spline` with a contrast of 0.5 by
    /// default.
    pub curve: HdrToneCurve,
    /// Keeps contrast in small details. `None` by default.
    pub detail: Option<HdrDetail>,
}

impl Default for HdrToSdrSettings {
    fn default() -> Self {
        Self {
            brightness: HdrBrightness::measured(24),
            gamut: HdrGamut::DisplayP3,
            mapping: HdrGamutMapping::Perceptual,
            curve: HdrToneCurve::spline(0.5),
            detail: None,
        }
    }
}

pub(super) fn invalid(argument: &'static str, reason: String) -> Error {
    Error::InvalidArgument {
        filter: NAME,
        argument,
        reason,
    }
}

/// The curve that an HDR video has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HdrCurve {
    Pq,
    Hlg,
}

impl HdrCurve {
    pub(super) fn of(properties: &FrameProperties) -> Result<Self> {
        let colour = &properties.colour;
        if colour.primaries != ColourPrimaries::Bt2020 {
            let reason = format!("its primaries are {:?}, not Bt2020", colour.primaries);
            return Err(invalid("clip", reason));
        }
        match colour.transfer {
            TransferFunction::Pq => Ok(Self::Pq),
            TransferFunction::Hlg => Ok(Self::Hlg),
            other => {
                let reason = format!("its transfer function is {other:?}, not Pq or Hlg");
                Err(invalid("clip", reason))
            }
        }
    }

    /// The row of its curves.
    pub(super) fn row(self) -> usize {
        match self {
            Self::Pq => 0,
            Self::Hlg => 1,
        }
    }

    /// The same number for the shaders.
    pub(super) fn number(self) -> f32 {
        self.row() as f32
    }

    pub(super) fn from_number(number: f32) -> Self {
        if number == Self::Pq.number() {
            Self::Pq
        } else {
            Self::Hlg
        }
    }
}

pub(crate) fn hdr_to_sdr(clip: Clip, settings: &HdrToSdrSettings) -> Result<Clip> {
    let info = clip.info();
    if info.sample != SampleFormat::F32 || info.layout != PlaneLayout::Rgb {
        let reason = "it is not RGB in floats: convert it first".to_owned();
        return Err(invalid("clip", reason));
    }
    settings.curve.check()?;
    if let Some(detail) = settings.detail {
        detail.check()?;
    }
    let curves = match settings.brightness {
        HdrBrightness::Measured { frames_before } => {
            if frames_before > MAX_FRAMES {
                let reason = format!("it is {frames_before}, but {MAX_FRAMES} is the most");
                return Err(invalid("frames_before", reason));
            }
            let brightness = measured::measured(clip.clone())?;
            curve::measured(brightness, frames_before, settings.curve)?
        }
        HdrBrightness::Fixed { peak } => {
            if !(100.0..=10_000.0).contains(&peak) {
                let reason = format!("it is {peak}, but must be from 100 to 10000");
                return Err(invalid("peak", reason));
            }
            curve::fixed(peak, settings.curve)?
        }
    };
    let table = gamut::table(settings.gamut, settings.mapping)?;
    mapped::mapped(clip, curves, table, settings.detail)
}

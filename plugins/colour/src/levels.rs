//! What the numbers of a format mean.

use revontulet_api::ClipInfo;
use revontulet_api::ColourRange;
use revontulet_api::Error;
use revontulet_api::FrameProperties;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_api::SampleFormat;

/// The numbers of black, white and grey in a clip.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Levels {
    sample: SampleFormat,
    is_rgb: bool,
}

/// What they are in one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FrameLevels {
    pub black: f32,
    pub white: f32,
    /// How far U and V go from the middle. In full range the upper end is one step
    /// too far, which is held back when samples are written.
    pub chroma_reach: f32,
    pub is_limited: bool,
}

impl Levels {
    pub(crate) fn new(info: &ClipInfo) -> Self {
        Self {
            sample: info.sample,
            is_rgb: info.layout == PlaneLayout::Rgb,
        }
    }

    /// One step of 8-bit video.
    pub(crate) fn step(self) -> f32 {
        match self.sample.max_value() {
            Some(most) => (f32::from(most) + 1.0) / 256.0,
            None => 1.0 / 255.0,
        }
    }

    /// The highest number that a sample can have.
    pub(crate) fn most(self) -> f32 {
        self.sample.max_value().map_or(1.0, f32::from)
    }

    /// U and V of grey.
    pub(crate) fn neutral(self) -> f32 {
        match self.sample {
            SampleFormat::F32 => 0.0,
            _ => 128.0 * self.step(),
        }
    }

    /// Fails if the frame does not state its range and that matters.
    pub(crate) fn of(
        self,
        filter: &'static str,
        properties: &FrameProperties,
    ) -> Result<FrameLevels> {
        let full = |most: f32| FrameLevels {
            black: 0.0,
            white: most,
            chroma_reach: if most > 1.0 { self.neutral() } else { 0.5 },
            is_limited: false,
        };
        let Some(most) = self.sample.max_value() else {
            return Ok(full(1.0));
        };
        let refuse = |reason: &str| {
            Err(Error::InvalidArgument {
                filter,
                argument: "clip",
                reason: reason.to_owned(),
            })
        };
        match properties.colour.range {
            ColourRange::Full => Ok(full(most.into())),
            ColourRange::Limited if self.is_rgb => {
                refuse("it is RGB of limited range: convert it to full range first")
            }
            ColourRange::Limited => Ok(FrameLevels {
                black: 16.0 * self.step(),
                white: 235.0 * self.step(),
                chroma_reach: 112.0 * self.step(),
                is_limited: true,
            }),
            _ => refuse("a frame does not state its colour range: `set_colour` can"),
        }
    }
}

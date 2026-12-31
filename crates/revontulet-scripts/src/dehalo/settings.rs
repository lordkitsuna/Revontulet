//! The settings of the halo removers.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;

/// How [`dehalo_alpha`](crate::ScriptsExt::dehalo_alpha) works.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct DehaloAlphaSettings {
    /// About how wide halos are: the standard deviation of a blur in samples, from 0.01 to
    /// 16. 1.4 by default.
    pub blur: f32,
    /// How much of its height an edge has to lose by the blur before some of it is kept, in
    /// 255ths, from 0 to 100. More removes more. 50 by default.
    pub low_sensitivity: f32,
    /// How fast the original comes back beyond that, from 0 to 100. More removes less. 50 by
    /// default.
    pub high_sensitivity: f32,
    /// How much larger to work, from 1 to 4. More leaves fewer jagged edges. 1.5 by default.
    pub enlargement: f32,
    /// How much of dark halos to remove, from 0 to 1. 0 by default, as that often thins lines.
    pub dark: f32,
    /// How much of bright halos to remove, from 0 to 1. 1 by default.
    pub bright: f32,
}

/// How [`fine_dehalo`](crate::ScriptsExt::fine_dehalo) works.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct FineDehaloSettings {
    /// How to remove halos.
    pub alpha: DehaloAlphaSettings,
    /// How far from an edge its halo reaches, from 1 to 16 samples. 2 by default.
    pub radius: usize,
    /// How strong edges with halos are, in steps of 8-bit video: weaker ones than the first
    /// number do not count, and those from the second on count fully. 80 and 128 by default.
    pub strong_edges: [f32; 2],
    /// The same for edges that are kept where they are close together. 50 and 100 by default.
    pub all_edges: [f32; 2],
    /// Whether to leave what is between edges that are close together. On by default: it is
    /// often detail.
    pub keeps_between_edges: bool,
}

impl Default for DehaloAlphaSettings {
    fn default() -> Self {
        Self {
            blur: 1.4,
            low_sensitivity: 50.0,
            high_sensitivity: 50.0,
            enlargement: 1.5,
            dark: 0.0,
            bright: 1.0,
        }
    }
}

impl Default for FineDehaloSettings {
    fn default() -> Self {
        Self {
            alpha: DehaloAlphaSettings::default(),
            radius: 2,
            strong_edges: [80.0, 128.0],
            all_edges: [50.0, 100.0],
            keeps_between_edges: true,
        }
    }
}

pub(crate) fn check(
    filter: &'static str,
    argument: &'static str,
    found: f32,
    [least, most]: [f32; 2],
) -> Result<()> {
    if (least..=most).contains(&found) {
        return Ok(());
    }
    Err(Error::InvalidArgument {
        filter,
        argument,
        reason: format!("it is {found}, but must be from {least} to {most}"),
    })
}

pub(super) fn check_radius(filter: &'static str, radius: usize) -> Result<()> {
    if (1..=16).contains(&radius) {
        return Ok(());
    }
    Err(Error::InvalidArgument {
        filter,
        argument: "radius",
        reason: format!("it is {radius}, but must be from 1 to 16"),
    })
}

/// For clips with one plane.
pub(super) fn check_same(
    filter: &'static str,
    argument: &'static str,
    found: &ClipInfo,
    expected: &ClipInfo,
) -> Result<()> {
    let numbers = |info: &ClipInfo| (info.sample, info.width, info.height, info.frame_count);
    if numbers(found) == numbers(expected) {
        return Ok(());
    }
    let text = |info: &ClipInfo| {
        let (sample, width, height, frames) = numbers(info);
        format!("{frames} frames of {width}x{height} in {sample:?}")
    };
    let reason = format!("it has {}, and the clip {}", text(found), text(expected));
    Err(Error::InvalidArgument {
        filter,
        argument,
        reason,
    })
}

pub(crate) fn check_layout(filter: &'static str, clip: &Clip) -> Result<()> {
    if clip.info().layout == PlaneLayout::Rgb {
        return Err(Error::UnsupportedLayout {
            filter,
            found: PlaneLayout::Rgb,
        });
    }
    Ok(())
}

impl DehaloAlphaSettings {
    pub(super) fn validate(&self, filter: &'static str) -> Result<()> {
        check(filter, "blur", self.blur, [0.01, 16.0])?;
        check(
            filter,
            "low_sensitivity",
            self.low_sensitivity,
            [0.0, 100.0],
        )?;
        check(
            filter,
            "high_sensitivity",
            self.high_sensitivity,
            [0.0, 100.0],
        )?;
        check(filter, "enlargement", self.enlargement, [1.0, 4.0])?;
        check(filter, "dark", self.dark, [0.0, 1.0])?;
        check(filter, "bright", self.bright, [0.0, 1.0])
    }
}

impl FineDehaloSettings {
    pub(super) fn validate(&self, filter: &'static str) -> Result<()> {
        self.alpha.validate(filter)?;
        check_radius(filter, self.radius)?;
        let edges = [
            ("strong_edges", self.strong_edges),
            ("all_edges", self.all_edges),
        ];
        for (argument, [least, most]) in edges {
            if !(0.0 <= least && least < most && most <= 1000.0) {
                return Err(Error::InvalidArgument {
                    filter,
                    argument,
                    reason: format!("{least} and {most} do not rise from 0 to at most 1000"),
                });
            }
        }
        Ok(())
    }
}

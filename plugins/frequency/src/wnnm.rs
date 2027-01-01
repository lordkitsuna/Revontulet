//! `wnnm`. After VapourSynth-WNNM (MIT, WolframRhodium).

use revontulet_api::Clip;
use revontulet_api::Result;

use crate::bm3d::Bm3dSettings;
use crate::bm3d::Grouping;
use crate::bm3d::LowRank;
use crate::bm3d::Removal;

/// How [`wnnm`](crate::FrequencyExt::wnnm) removes noise.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct WnnmSettings {
    /// How strongly to clean each plane, in steps of 8-bit video, up to 1000. About twice the
    /// strength of the noise is best. Planes with 0 stay as they are. 3 by default.
    pub sigma: [f32; 3],
    /// A clip with less noise. Alike blocks are then found there, but it does not tell how much
    /// is noise, as it does for `bm3d`. `None` by default.
    pub guide: Option<Clip>,
    /// How many rows and columns the blocks are apart for which others are looked for, from
    /// 1 to 8. Fewer are better and slower. 8 by default.
    pub block_step: usize,
    /// How many rows and columns away to look for blocks, from 2 to 16. 7 by default.
    pub radius: usize,
    /// How many frames before and after to look at, up to 4, or fewer above 3640 rows. 0 by
    /// default.
    pub frames: usize,
    /// How many of the best blocks of a frame to follow into the next one, from 1 to 8. 2 by
    /// default.
    pub followed: usize,
    /// How far these can move from frame to frame, from 1 to 8 rows and columns. 4 by
    /// default.
    pub followed_radius: usize,
    /// Whether blocks that look alike in the first plane are taken for alike in all planes.
    /// It is faster and keeps colours together, and needs three planes of the same size. Off
    /// by default.
    pub shares_places: bool,
    /// Whether to set the mean of alike blocks aside, and to remove noise from what each differs
    /// from it. Otherwise what they have most in common stays as it is. Off by default.
    pub keeps_mean: bool,
    /// Whether blocks count more in the result if little was left of their differences, as
    /// they have less noise. On by default.
    pub weighs_groups: bool,
}

impl Default for WnnmSettings {
    fn default() -> Self {
        Self {
            sigma: [3.0; 3],
            guide: None,
            block_step: 8,
            radius: 7,
            frames: 0,
            followed: 2,
            followed_radius: 4,
            shares_places: false,
            keeps_mean: false,
            weighs_groups: true,
        }
    }
}

pub(crate) fn wnnm(clip: Clip, settings: &WnnmSettings) -> Result<Clip> {
    let grouping = Grouping {
        name: "wnnm",
        settings: Bm3dSettings {
            sigma: settings.sigma,
            guide: settings.guide.clone(),
            block_step: settings.block_step,
            radius: settings.radius,
            frames: settings.frames,
            followed: settings.followed,
            followed_radius: settings.followed_radius,
            shares_places: settings.shares_places,
        },
        removal: Removal::LowRank(LowRank {
            keeps_mean: settings.keeps_mean,
            weighs_groups: settings.weighs_groups,
        }),
    };
    grouping.filter(clip)
}

//! The settings of `bm3d`.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;

use super::grouping::Grouping;
use super::grouping::Removal;

/// Rows and columns of a block.
pub(crate) const SIZE: usize = 8;

/// How [`bm3d`](crate::FrequencyExt::bm3d) removes noise.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Bm3dSettings {
    /// How strong the noise is in each plane, in steps of 8-bit video, up to 1000. Planes
    /// with 0 stay as they are. 3 by default.
    pub sigma: [f32; 3],
    /// A clip with less noise, most often one that `bm3d` made without it. Alike blocks are
    /// then found there, and its frequencies tell how much of the clip's is noise. `None`
    /// by default.
    pub basic: Option<Clip>,
    /// How many rows and columns the blocks are apart for which others are looked for, from
    /// 1 to 8. Fewer are better and slower. 8 by default.
    pub step: usize,
    /// How many rows and columns away to look for blocks, from 1 to 16. 9 by default.
    pub range: usize,
    /// How many frames before and after to look at, up to 4, or fewer above 3640 rows. 0 by
    /// default.
    pub frames: usize,
    /// How many of the best blocks of a frame to follow into the next one, from 1 to 8. 2 by
    /// default.
    pub followed: usize,
    /// How far these can move from frame to frame, from 1 to 8 rows and columns. 4 by
    /// default.
    pub followed_range: usize,
    /// Whether blocks that look alike in the first plane are taken for alike in all planes.
    /// It is faster and keeps colours together, and needs three planes of the same size. Off
    /// by default.
    pub shares_places: bool,
}

impl Default for Bm3dSettings {
    fn default() -> Self {
        Self {
            sigma: [3.0; 3],
            basic: None,
            step: 8,
            range: 9,
            frames: 0,
            followed: 2,
            followed_range: 4,
            shares_places: false,
        }
    }
}

impl Bm3dSettings {
    /// `name` is that of the filter to check them for, and `least_range` the least it can have.
    pub(crate) fn check(&self, name: &'static str, clip: &Clip, least_range: usize) -> Result<()> {
        let invalid = |argument, reason| {
            Err(Error::InvalidArgument {
                filter: name,
                argument,
                reason,
            })
        };
        for (argument, value, least, most) in [
            ("step", self.step, 1, SIZE),
            ("range", self.range, least_range, 16),
            ("frames", self.frames, 0, 4),
            ("followed", self.followed, 1, 8),
            ("followed_range", self.followed_range, 1, 8),
        ] {
            if !(least..=most).contains(&value) {
                let reason = format!("it is {value}, but must be from {least} to {most}");
                return invalid(argument, reason);
            }
        }
        let is_wrong = |sigma: &&f32| !(0.0..=1000.0).contains(*sigma);
        if let Some(sigma) = self.sigma.iter().find(is_wrong) {
            let reason = format!("one is {sigma}, but they must be from 0 to 1000");
            return invalid("sigma", reason);
        }
        let info = clip.info();
        for plane in 0..info.plane_count() {
            let size = info.plane_size(plane).expect("the plane exists");
            if self.filters(plane) && size.width.min(size.height) < SIZE {
                let reason = format!("plane {plane} is smaller than a block of {SIZE}x{SIZE}");
                return invalid("clip", reason);
            }
        }
        if self.shares_places && !matches!(info.layout, PlaneLayout::Yuv444 | PlaneLayout::Rgb) {
            let reason = "it needs three planes of the same size".to_owned();
            return invalid("shares_places", reason);
        }
        let height = info.height.saturating_mul(2 * (2 * self.frames + 1));
        if height > ClipInfo::MAX_DIMENSION {
            let reason = format!("it is {}, which is too many for this height", self.frames);
            return invalid("frames", reason);
        }
        if let Some(basic) = self.basic.as_ref().map(Clip::info) {
            let is_alike = (basic.shape(), basic.frame_count) == (info.shape(), info.frame_count);
            if !is_alike {
                let reason = "it has another format, size or length than the clip".to_owned();
                return invalid("basic", reason);
            }
        }
        Ok(())
    }

    /// Whether to filter this plane. The original leaves out the same tiny strengths.
    pub(crate) fn filters(&self, plane: usize) -> bool {
        self.sigma[plane] >= f32::EPSILON
    }
}

pub(crate) fn bm3d(clip: Clip, settings: &Bm3dSettings) -> Result<Clip> {
    let grouping = Grouping {
        name: "bm3d",
        settings: settings.clone(),
        removal: Removal::Frequencies,
    };
    grouping.filter(clip)
}

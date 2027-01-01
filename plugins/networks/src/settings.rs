//! What to choose for the filters.

use revontulet_api::Rational;

/// How [`ffdnet`](crate::NetworksExt::ffdnet) removes noise.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct FfdnetSettings {
    /// How far samples usually are from the true ones, in steps of 8-bit video, from 0 to 100. 5 by
    /// default.
    pub strength: f32,
}

impl Default for FfdnetSettings {
    fn default() -> Self {
        Self { strength: 5.0 }
    }
}

/// What to remove. Each needs weights that were trained for it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum DpirTask {
    /// Noise, with `drunet_color.pth` or `drunet_gray.pth`.
    #[default]
    Noise,
    /// The edges of blocks and the other damage of strong compression, with
    /// `drunet_deblocking_color.pth` or `drunet_deblocking_grayscale.pth`.
    Blocks,
}

/// How [`dpir`](crate::NetworksExt::dpir) works.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct DpirSettings {
    /// What the weights were trained to remove. Noise by default.
    pub removes: DpirTask,
    /// How strong the damage is, from 0 to 100. For noise, it is how far samples usually are from
    /// the true ones, in steps of 8-bit video. For blocks, it is about 100 less the quality of a
    /// JPEG picture that looks as bad. 5 by default.
    pub strength: f32,
}

impl Default for DpirSettings {
    fn default() -> Self {
        Self {
            removes: DpirTask::default(),
            strength: 5.0,
        }
    }
}

/// How [`run_network`](crate::NetworksExt::run_network) works.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct RunNetworkSettings {
    /// Fills one more plane, for networks that take one in addition to those of the clip. For those
    /// of DPIR it is the strength, where 1 is 255 steps of 8-bit video. From 0 to 1, and none
    /// by default.
    pub extra_plane: Option<f32>,
}

/// How [`rife`](crate::NetworksExt::rife) works.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct RifeSettings {
    /// The new frame rate. Twice that of the clip by default.
    pub rate: RifeRate,
    /// From how large a difference between two frames on they show different scenes, as the mean
    /// over the whole picture, where 1 is the difference between black and white. Between two
    /// scenes no new picture is made: the nearer one is shown, or the earlier one halfway. From 0
    /// to 1, where 1 is for never. 0.1 by default.
    pub scene_change: f32,
}

/// A new frame rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RifeRate {
    /// So many times as many frames, up to 100. With less than 1 there are fewer, some of them
    /// still between two.
    Times(Rational),
    /// So many frames per second. The clip needs to have a constant frame rate, and at most 100
    /// times as many frames are made.
    Exactly(Rational),
}

impl Default for RifeSettings {
    fn default() -> Self {
        Self {
            rate: RifeRate::Times(Rational::new(2, 1)),
            scene_change: 0.1,
        }
    }
}

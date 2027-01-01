//! What to choose for FFDNet and DPIR.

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

//! What to choose for DPIR.

/// What to remove. Each needs weights that were trained for it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Removes {
    /// Noise, with `drunet_color.pth` or `drunet_gray.pth`.
    #[default]
    Noise,
    /// The edges of blocks and the other damage of strong compression, with
    /// `drunet_deblocking_color.pth` or `drunet_deblocking_grayscale.pth`.
    Blocks,
}

/// How [`dpir`](crate::NetworksExt::dpir) works.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct DpirSettings {
    /// What the weights were trained to remove. Noise by default.
    pub removes: Removes,
    /// How strong the damage is, from 0 to 100. For noise, it is how far samples usually are from
    /// the true ones, in steps of 8-bit video. For blocks, it is about 100 less the quality of a
    /// JPEG picture that looks as bad. 5 by default.
    pub strength: f32,
}

impl Default for DpirSettings {
    fn default() -> Self {
        Self {
            removes: Removes::default(),
            strength: 5.0,
        }
    }
}

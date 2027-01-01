//! The trait that adds the filters to clips.

use revontulet_api::Clip;
use revontulet_api::Result;

use crate::DpirSettings;
use crate::DpirTask;
use crate::FfdnetSettings;
use crate::NetworkWeights;
use crate::filter;
use crate::filter::Task;
use crate::network::artcnn;
use crate::network::dpir;
use crate::network::ffdnet;
use crate::sealed::Sealed;

/// The strength of noise that is 1 for networks.
const NOISE_STEPS: f32 = 255.0;

/// The strength of blocks that is 1 for them.
const BLOCK_STEPS: f32 = 100.0;

/// Adds filters with neural networks to [`Clip`].
///
/// They take grey clips, and RGB clips in floats and in the curve that video usually has, such as
/// that of BT.709 or sRGB. `convert` of `revontulet-filters` makes such clips. Samples are held
/// between black and white before. Without a GPU these filters are very slow.
pub trait NetworksExt: Sealed + Sized {
    /// Removes noise with FFDNet, which is small and fast. The settings say
    /// how strong the noise is.
    ///
    /// The weights are in `ffdnet_color.pth` for RGB and in `ffdnet_gray.pth` for grey clips. Those
    /// with `clip` in their names are for noise that was cut off at black and white.
    ///
    /// # Errors
    /// If the weights are not those of FFDNet or are for the other kind of clip, if the clip is not
    /// RGB or grey in floats, if its frames are too large, or if the strength is out of range. When
    /// rendering, if a frame is interlaced or in linear light.
    fn ffdnet(self, weights: &NetworkWeights, settings: &FfdnetSettings) -> Result<Clip>;

    /// Removes noise or blocks with the network of DPIR, DRUNet. It is a little better than
    /// [`ffdnet`](Self::ffdnet) and takes about ten times as long.
    ///
    /// # Errors
    /// The same as for [`ffdnet`](Self::ffdnet).
    fn dpir(self, weights: &NetworkWeights, settings: &DpirSettings) -> Result<Clip>;

    /// Doubles the width and height with ArtCNN, which was trained on drawn animation. Only for grey
    /// clips: take the brightness with `plane(0)`, and enlarge U and V with `resize`.
    ///
    /// The weights are in files such as `ArtCNN_R8F64.onnx`. `C4F16` is the fastest and
    /// `R16F96` the best. `DS` in a name stands for one that also sharpens, and `DN` for one that
    /// softens; both remove noise.
    ///
    /// # Errors
    /// If the weights are not those of such a network, if the clip is not grey in floats, or if its
    /// frames are too large. When rendering, if a frame is interlaced or in linear light.
    fn artcnn(self, weights: &NetworkWeights) -> Result<Clip>;
}

impl NetworksExt for Clip {
    fn ffdnet(self, weights: &NetworkWeights, settings: &FfdnetSettings) -> Result<Clip> {
        let task = Task {
            name: "ffdnet",
            weights,
            network: ffdnet::network,
            strength: settings.strength,
            steps: NOISE_STEPS,
        };
        filter::filtered(self, &task)
    }

    fn dpir(self, weights: &NetworkWeights, settings: &DpirSettings) -> Result<Clip> {
        let task = Task {
            name: "dpir",
            weights,
            network: dpir::network,
            strength: settings.strength,
            steps: match settings.removes {
                DpirTask::Noise => NOISE_STEPS,
                DpirTask::Blocks => BLOCK_STEPS,
            },
        };
        filter::filtered(self, &task)
    }

    fn artcnn(self, weights: &NetworkWeights) -> Result<Clip> {
        let task = Task {
            name: "artcnn",
            weights,
            network: artcnn::network,
            // It has none.
            strength: 0.0,
            steps: 1.0,
        };
        filter::filtered(self, &task)
    }
}

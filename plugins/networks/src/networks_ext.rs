//! The trait that adds the filters to clips.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;

use crate::DpirSettings;
use crate::DpirTask;
use crate::FfdnetSettings;
use crate::NetworkModel;
use crate::NetworkWeights;
use crate::RifeSettings;
use crate::RunNetworkSettings;
use crate::feed::Feed;
use crate::filter;
use crate::filter::Task;
use crate::network::artcnn;
use crate::network::dpir;
use crate::network::ffdnet;
use crate::rife;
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

    /// Runs a network from a file of ONNX, such as those of waifu2x, Real-ESRGAN and Real-CUGAN,
    /// which enlarge drawn animation. Most networks of convolutions fit. An error names the part of
    /// a network that is not supported.
    ///
    /// A network for 3 planes takes RGB clips, and one for 1 plane grey ones. One that makes 2
    /// planes of 3, such as `ArtCNN_R8F64_Chroma.onnx`, takes YUV 4:4:4. It makes U and V sharper
    /// by what Y shows, and Y stays. For 4:2:0, convert to 4:4:4 before, and back after it if you
    /// like. Large frames are cut into parts that overlap by up to 64 samples. Where a network
    /// looks further than that, which hardly changes a sample, its results there differ a little
    /// from those for a whole frame.
    ///
    /// # Errors
    /// If the network is for another number of planes or another layout, if the clip is not in floats,
    /// if its frames are too large, or if `extra_plane` is out of range. When rendering, if a frame is
    /// interlaced or in linear light.
    fn run_network(self, model: &NetworkModel, settings: &RunNetworkSettings) -> Result<Clip>;

    /// Changes the frame rate with RIFE, which makes new frames between those that are there. Every
    /// frame that is at the time of an old one stays as it is.
    ///
    /// The model is a file such as `rife_v4.6.onnx` from the folder `rife` of the models for vs-mlrt.
    /// Those in its folder `rife_v2`, and ones for ensembles, do not fit.
    ///
    /// # Errors
    /// If the network is not such a one, if the clip is not RGB in floats or its frames are too large,
    /// or if a setting is out of range. If the clip has no constant frame rate, which
    /// [`RifeRate::Exactly`](crate::RifeRate::Exactly) needs. When rendering, if a frame is
    /// interlaced or in linear light.
    fn rife(self, model: &NetworkModel, settings: &RifeSettings) -> Result<Clip>;
}

const MOST_STRENGTH: f32 = 100.0;

/// `steps` is the strength that is 1 for the network.
fn strength(name: &'static str, strength: f32, steps: f32) -> Result<f32> {
    if (0.0..=MOST_STRENGTH).contains(&strength) {
        return Ok(strength / steps);
    }
    let reason = format!("it is {strength}, but must be from 0 to {MOST_STRENGTH}");
    Err(Error::invalid_argument(name, "strength", reason))
}

impl NetworksExt for Clip {
    fn ffdnet(self, weights: &NetworkWeights, settings: &FfdnetSettings) -> Result<Clip> {
        let name = "ffdnet";
        let task = Task {
            name,
            argument: "weights",
            file: weights.path(),
            network: Box::new(|planes| ffdnet::network(weights, planes)),
            shown: filter::all_made(),
        };
        let strength = strength(name, settings.strength, NOISE_STEPS)?;
        filter::filtered(Feed::of_clip(self, Some(strength)), task)
    }

    fn dpir(self, weights: &NetworkWeights, settings: &DpirSettings) -> Result<Clip> {
        let name = "dpir";
        let steps = match settings.removes {
            DpirTask::Noise => NOISE_STEPS,
            DpirTask::Blocks => BLOCK_STEPS,
        };
        let task = Task {
            name,
            argument: "weights",
            file: weights.path(),
            network: Box::new(|planes| dpir::network(weights, planes)),
            shown: filter::all_made(),
        };
        let strength = strength(name, settings.strength, steps)?;
        filter::filtered(Feed::of_clip(self, Some(strength)), task)
    }

    fn artcnn(self, weights: &NetworkWeights) -> Result<Clip> {
        let task = Task {
            name: "artcnn",
            argument: "weights",
            file: weights.path(),
            network: Box::new(|planes| artcnn::network(weights, planes)),
            shown: filter::all_made(),
        };
        filter::filtered(Feed::of_clip(self, None), task)
    }

    fn run_network(self, model: &NetworkModel, settings: &RunNetworkSettings) -> Result<Clip> {
        let name = "run_network";
        let filled = settings.extra_plane;
        if let Some(number) = filled
            && !(0.0..=1.0).contains(&number)
        {
            let reason = format!("it is {number}, but must be from 0 to 1");
            return Err(Error::invalid_argument(name, "extra_plane", reason));
        }
        let makes_colours = self.info().layout == PlaneLayout::Yuv444 && model.makes_colours();
        let task = Task {
            name,
            argument: "model",
            file: model.path(),
            network: Box::new(move |planes| {
                if makes_colours && filled.is_none() {
                    return model.for_result(model.made_planes());
                }
                model.network(planes, filled.is_some())
            }),
            shown: filter::all_made(),
        };
        let mut feed = Feed::of_clip(self, filled);
        feed.makes_colours = makes_colours;
        filter::filtered(feed, task)
    }

    fn rife(self, model: &NetworkModel, settings: &RifeSettings) -> Result<Clip> {
        rife::rife(self, model, settings)
    }
}

//! `NetworkModel`: a network that is used as its file describes it.

use std::fmt;
use std::path::Path;
use std::path::PathBuf;

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Result;

use crate::NetworkInputs;
use crate::filter;
use crate::filter::Task;
use crate::network::Fit;
use crate::network::Network;
use crate::network::Packing;
use crate::network::Program;
use crate::network::Reason;
use crate::network::model;
use crate::network::rife;
use crate::weights;

/// A trained network from a file of ONNX (`.onnx`) that you have. Such a file holds the steps of
/// the network too, so this plugin need not know it.
///
/// ```no_run
/// use revontulet_networks::NetworkModel;
///
/// let model = NetworkModel::open("noise1_scale2.0x_model.onnx")?;
/// assert_eq!(model.enlarges(), 2);
/// # Ok::<(), revontulet_api::Error>(())
/// ```
///
/// For one that takes several frames or other planes, see [`run`](Self::run).
///
/// It has to take one picture and make one, which is as large or a whole number of times larger.
/// Networks of convolutions can be used, with the steps that are usual between them, and those with
/// attention in windows (Swin), such as SCUNet and SwinIR. An error names the step that is not
/// supported.
#[derive(Clone)]
pub struct NetworkModel {
    program: Program,
    fit: Fit,
    path: PathBuf,
}

impl fmt::Debug for NetworkModel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = formatter.debug_struct("NetworkModel");
        shown.field("path", &self.path);
        shown.field("planes", &self.planes());
        shown.field("made_planes", &self.made_planes());
        shown.field("enlarges", &self.enlarges());
        shown.finish()
    }
}

impl NetworkModel {
    /// Reads a file of ONNX.
    ///
    /// # Errors
    /// If the file cannot be read, has more than 1 GiB, is damaged, or describes a network that
    /// cannot be used here.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let bytes = weights::read(path)?;
        let made = weights::onnx::graph(&bytes)
            .map_err(|unusable| unusable.to_string())
            .and_then(|graph| {
                let program = model::compile(&graph)?;
                let fit = program.fit()?;
                Ok((program, fit))
            });
        let (program, fit) = made.map_err(|reason: Reason| Error::open(path, reason))?;
        Ok(Self {
            program,
            fit,
            path: path.to_owned(),
        })
    }

    /// How many planes it takes. 3 are for RGB and 1 is for grey. If it makes 2, the 3 are for YUV.
    #[must_use]
    pub fn planes(&self) -> usize {
        self.program.forms[0].planes()
    }

    /// How many planes its result has.
    #[must_use]
    pub fn made_planes(&self) -> usize {
        self.program.forms[self.program.result].planes()
    }

    /// How many samples it makes of one, each way. 1 if the size stays.
    #[must_use]
    pub fn enlarges(&self) -> usize {
        self.fit.enlarges
    }

    /// Runs the network on what you put together, for networks that take more than one frame, or other
    /// planes. For one frame at a time, [`run_network`](crate::NetworksExt::run_network) is simpler.
    ///
    /// The result has `frame_count` frames. They have the layout and, before the network enlarges them,
    /// the size of the first clip, and state what its frames do.
    ///
    /// ```
    /// use revontulet_networks::NetworkInputs;
    /// use revontulet_networks::NetworkModel;
    ///
    /// # fn between(clip: &revontulet_api::Clip) -> revontulet_api::Result<()> {
    /// let model = NetworkModel::open("two_frames.onnx")?;
    /// let pairs = clip.info().frame_count / 2;
    /// let inputs = NetworkInputs::new()
    ///     .frames(clip, |n| 2 * n)
    ///     .frames(clip, |n| 2 * n + 1);
    /// let made = model.run(inputs, pairs)?;
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    /// If there is no clip, or clips have different sizes or are not RGB or grey in floats. If the
    /// network takes another number of planes, or makes another one than the first clip has. If more
    /// than 14 planes are of frames, or these are too large. When rendering, if a frame is interlaced
    /// or in linear light.
    pub fn run(&self, inputs: NetworkInputs, frame_count: usize) -> Result<Clip> {
        let name = "run_network";
        let mut feed = inputs.into_feed().ok_or_else(|| {
            Error::invalid_argument(name, "inputs", "there is no clip among them")
        })?;
        feed.info.set_frame_count(frame_count);
        let fed = feed.planes.len();
        let task = Task {
            name,
            argument: "model",
            file: &self.path,
            network: Box::new(move |planes| {
                let taken = self.planes();
                if taken != fed {
                    return Err(format!("it takes {taken} planes, and gets {fed}"));
                }
                self.for_result(planes)
            }),
            shown: filter::all_made(),
        };
        filter::filtered(feed, task)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// For a clip with that many planes. One more can be filled with a number.
    pub(crate) fn network(
        &self,
        planes: usize,
        is_filled: bool,
    ) -> std::result::Result<Network, Reason> {
        let network = self.for_result(planes)?;
        let taken = self.planes();
        if taken == planes + 1 && !is_filled {
            return Err(format!(
                "it takes {taken} planes, and the clip has {planes}. Set what fills the other one"
            ));
        }
        if taken != planes + usize::from(is_filled) {
            return Err(format!(
                "it takes {taken} planes, and not the {planes} of the clip{}",
                if is_filled { " and a filled one" } else { "" }
            ));
        }
        Ok(network)
    }

    /// Whether it makes U and V from all planes of YUV.
    pub(crate) fn makes_colours(&self) -> bool {
        self.planes() == 3 && self.made_planes() == 2 && self.enlarges() == 1
    }

    /// For RIFE, where two frames that differ by more than `limit` are of different scenes.
    pub(crate) fn rife(&self, limit: f32) -> std::result::Result<Network, Reason> {
        let taken = self.planes();
        if taken != rife::PLANES || self.enlarges() != 1 {
            return Err(format!(
                "it is not RIFE, which takes {} planes: this one takes {taken}",
                rife::PLANES
            ));
        }
        let mut network = self.for_result(3)?;
        if limit < 1.0 {
            network.program = rife::with_scenes(network.program, limit);
        }
        Ok(network)
    }

    /// For a result with that many planes.
    pub(crate) fn for_result(&self, planes: usize) -> std::result::Result<Network, Reason> {
        if self.made_planes() != planes {
            let hint = if self.makes_colours() {
                ". It makes U and V of clips in YUV 4:4:4"
            } else {
                ""
            };
            return Err(format!(
                "its result has {} planes, and the clip has {planes}{hint}",
                self.made_planes()
            ));
        }
        Ok(Network {
            planes,
            packing: Packing::Whole,
            made_as: Packing::Whole,
            is_held: true,
            fit: self.fit,
            program: self.program.clone(),
        })
    }
}

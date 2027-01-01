//! `NetworkModel`: a network that is used as its file describes it.

use std::fmt;
use std::path::Path;
use std::path::PathBuf;

use revontulet_api::Error;
use revontulet_api::Result;

use crate::network::Fit;
use crate::network::Network;
use crate::network::Packing;
use crate::network::Program;
use crate::network::Reason;
use crate::network::model;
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
/// It has to take one picture and make one, which is as large or a whole number of times larger.
/// Networks of convolutions can be used, with the steps that are usual between them. Those with
/// attention (transformers) cannot yet. An error names the step that is not supported.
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

    /// How many planes it takes. 3 are for RGB and 1 is for grey.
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

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// For a clip with that many planes. One more can be filled with a number.
    pub(crate) fn network(
        &self,
        planes: usize,
        is_filled: bool,
    ) -> std::result::Result<Network, Reason> {
        let taken = self.planes();
        if self.made_planes() != planes {
            return Err(format!(
                "its result has {} planes, and the clip has {planes}",
                self.made_planes()
            ));
        }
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

//! `gpus`: which GPUs there are.

use revontulet_api::Error;
use revontulet_api::Result;
use revontulet_vulkan::GpuError;
use revontulet_vulkan::VideoDevice;

/// A GPU that filters and decoders can use.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct GpuInfo {
    /// What its driver calls it.
    pub name: String,
    /// The driver and its version.
    pub driver: String,
    /// The video codecs that it decodes, by the driver's word, such as `HEVC`.
    pub codecs: Vec<&'static str>,
    /// Whether it is the one in use. That is the one that decodes the most codecs, unless the
    /// environment variable `REVONTULET_GPU` names another: by a part of its name, such as `arc`,
    /// or its place in the list, where the first is 1.
    pub is_chosen: bool,
}

/// All GPUs that filters and decoders can use. None is the chosen one if `REVONTULET_GPU` asks for
/// one that is not there: then a render with filters for the GPU fails.
///
/// # Errors
/// If the driver fails. A computer without a GPU or Vulkan has an empty list.
pub fn gpus() -> Result<Vec<GpuInfo>> {
    let list = match VideoDevice::list() {
        Ok(list) => list,
        Err(GpuError::NoLoader(_) | GpuError::VersionTooOld { .. } | GpuError::NoDevice) => {
            Vec::new()
        }
        Err(error) => return Err(Error::gpu(error.to_string())),
    };
    let list = list.into_iter().map(|info| GpuInfo {
        name: info.name,
        driver: info.driver,
        codecs: info.codecs,
        is_chosen: info.is_chosen,
    });
    Ok(list.collect())
}

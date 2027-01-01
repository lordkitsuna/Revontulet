//! `GpuInfo`: what there is to know about a GPU before using it.

/// A GPU that could be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuInfo {
    pub name: String,
    /// The driver and its version.
    pub driver: String,
    /// The names of the video codecs that the driver says it decodes.
    pub codecs: Vec<&'static str>,
    /// Whether it is the one that [`VideoDevice::shared`](crate::VideoDevice::shared) opens.
    pub is_chosen: bool,
}

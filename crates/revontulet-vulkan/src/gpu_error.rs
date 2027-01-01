//! `GpuError`: why the GPU is not available or failed.

use std::error::Error;
use std::fmt;

/// The environment variable that says which GPU to use.
pub(crate) const CHOSEN_DEVICE: &str = "REVONTULET_GPU";

/// Why the GPU cannot do its work, or the Vulkan call that failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GpuError {
    /// The Vulkan loader library could not be opened.
    NoLoader(String),
    /// The loader implements an older Vulkan than this crate needs.
    VersionTooOld { found: String, needed: String },
    /// There is no GPU with the Vulkan version this crate needs.
    NoDevice,
    /// The user asked for a GPU that is not there. `known` are the names of all
    /// that could be used, in order.
    NoSuchDevice { wanted: String, known: Vec<String> },
    /// The GPU has no queue that decodes video.
    NoVideoDevice,
    /// No device decodes video, and a device's driver keeps it switched
    /// off (`switch` says how to turn it on).
    VideoSwitchedOff {
        device: String,
        switch: &'static str,
    },
    /// A Vulkan call failed.
    Vulkan { call: &'static str, code: String },
    /// The GPU was reset or removed: the device has to be opened again.
    DeviceLost { call: &'static str },
    /// The device cannot do what the video needs (a profile, a size, a
    /// memory type).
    NotSupported(String),
    /// A shader is wrong. Says where and why.
    Shader(String),
    /// A command for the compute queue breaks its rules (a bug in the
    /// caller).
    InvalidCommand(String),
    /// A picture handed to a decoder breaks what the stream state
    /// guarantees (a bug in the caller).
    InvalidPicture(String),
}

impl fmt::Display for GpuError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoLoader(reason) => write!(formatter, "no Vulkan loader: {reason}"),
            Self::VersionTooOld { found, needed } => {
                write!(
                    formatter,
                    "Vulkan {found} is older than the {needed} needed"
                )
            }
            Self::NoDevice => formatter.write_str("no GPU has Vulkan 1.3"),
            Self::NoSuchDevice { wanted, known } => {
                write!(
                    formatter,
                    "{CHOSEN_DEVICE} asks for `{wanted}`, but there is no such GPU. \
                     These are usable:"
                )?;
                for (place, name) in known.iter().enumerate() {
                    let separator = if place == 0 { "" } else { "," };
                    write!(formatter, "{separator} {}. {name}", place + 1)?;
                }
                Ok(())
            }
            Self::NoVideoDevice => formatter.write_str("no Vulkan device decodes video"),
            Self::VideoSwitchedOff { device, switch } => write!(
                formatter,
                "no Vulkan device decodes video: {device} has it switched off ({switch})"
            ),
            Self::Vulkan { call, code } => write!(formatter, "{call} failed: {code}"),
            Self::DeviceLost { call } => write!(formatter, "{call} failed: the GPU was reset"),
            Self::NotSupported(what) => write!(formatter, "not supported by the GPU: {what}"),
            Self::Shader(why) => write!(formatter, "the shader does not compile: {why}"),
            Self::InvalidCommand(why) => write!(formatter, "invalid work for the GPU: {why}"),
            Self::InvalidPicture(why) => {
                write!(formatter, "invalid picture for the GPU decoder: {why}")
            }
        }
    }
}

impl Error for GpuError {}

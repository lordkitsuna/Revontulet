//! Opens video files.

use std::path::Path;

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Result;

use crate::Decoder;
use crate::SourceSettings;
use crate::ffmpeg::FfmpegSource;
use crate::message;
use crate::vulkan::VulkanSource;

/// Opens the first video track of a file, with default settings.
///
/// The first time, this reads through the whole file to list its frames. The
/// list is kept in the user's cache folder.
///
/// # Errors
/// If the file cannot be read, holds no video or an unsupported format, or if
/// it needs FFmpeg and that is not installed.
pub fn open(file: impl AsRef<Path>) -> Result<Clip> {
    open_with(file, &SourceSettings::default())
}

/// Opens the first video track of a file.
///
/// The decoder is chosen here and stays the same. A frame that it cannot
/// decode later is an error.
///
/// # Errors
/// The same as for [`open`], and if the decoder that `settings` asks for does
/// not support the file.
pub fn open_with(file: impl AsRef<Path>, settings: &SourceSettings) -> Result<Clip> {
    let file = file.as_ref();
    let tell = |text: &str| message::tell(settings.messages, file, text);
    match settings.decoder {
        Decoder::Ffmpeg => FfmpegSource::try_new(file, settings).map(Clip::from_source),
        Decoder::Vulkan => {
            let source = VulkanSource::try_new(file, settings).map_err(|reason| Error::Open {
                file: file.to_owned(),
                reason: format!("Vulkan cannot decode it: {reason}"),
            })?;
            tell(&format!("decoding with {}", source.device()));
            Ok(Clip::from_source(source))
        }
        Decoder::Auto => match VulkanSource::try_new(file, settings) {
            Ok(source) => {
                tell(&format!("decoding with {}", source.device()));
                Ok(Clip::from_source(source))
            }
            Err(reason) => {
                // First, so that the reason is known if FFmpeg fails too.
                tell(&format!("decoding with FFmpeg, not Vulkan: {reason}"));
                FfmpegSource::try_new(file, settings).map(Clip::from_source)
            }
        },
    }
}

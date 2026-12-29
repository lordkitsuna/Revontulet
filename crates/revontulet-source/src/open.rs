//! Opens video files.

use std::path::Path;

use revontulet_api::Clip;
use revontulet_api::Result;

use crate::Decoder;
use crate::SourceSettings;
use crate::ffmpeg::FfmpegSource;

/// Opens the first video track of a file, with default settings.
///
/// The first time, this reads the whole file to list its frames. The list is
/// kept in the user's cache folder.
///
/// # Errors
/// If the file cannot be read, holds no video or an unsupported format, or if
/// it needs FFmpeg and that is not installed.
pub fn open(file: impl AsRef<Path>) -> Result<Clip> {
    open_with(file, &SourceSettings::default())
}

/// Opens the first video track of a file.
///
/// # Errors
/// The same as for [`open`].
pub fn open_with(file: impl AsRef<Path>, settings: &SourceSettings) -> Result<Clip> {
    match settings.decoder {
        Decoder::Auto | Decoder::Ffmpeg => {
            FfmpegSource::try_new(file.as_ref(), settings).map(Clip::from_source)
        }
    }
}

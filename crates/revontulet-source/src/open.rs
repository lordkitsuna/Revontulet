//! Opens video files.

use std::fs;
use std::path::Path;

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Result;

use crate::Decoder;
use crate::SourceSettings;
use crate::cpu::CpuSource;
use crate::ffmpeg::FfmpegSource;
use crate::message;
use crate::video_packets::OwnVideo;
use crate::vulkan::VulkanSource;

/// Opens the first video track of a file, with default settings.
///
/// The first time, this reads through the whole file to list its frames. The
/// list is kept in the user's cache folder.
///
/// Pictures open too, such as PNG, JPEG and TIFF files, if FFmpeg is installed. They have one frame,
/// or more if they are animated. Transparency is left out. Many do not state their colour range,
/// and RGB has nearly always the full one: `convert` needs to be told so with `set_colour`.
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
    let tell = |text: &str| message::tell(&settings.messages, file, text);
    let refuse = |decoder: &str, reason: String| {
        Error::open(file, format!("{decoder} cannot decode it: {reason}"))
    };
    // Otherwise each decoder would say that it cannot open it.
    fs::metadata(file).map_err(|error| Error::open(file, error.to_string()))?;
    match settings.decoder {
        Decoder::Ffmpeg => FfmpegSource::try_new(file, settings).map(Clip::from_source),
        Decoder::Vulkan => {
            let source = OwnVideo::open(file, settings)
                .and_then(|mut video| VulkanSource::try_new(&mut video, settings))
                .map_err(|reason| refuse("Vulkan", reason))?;
            tell(&format!("decoding with {}", source.device()));
            Ok(Clip::from_source(source))
        }
        Decoder::Cpu => {
            let source = OwnVideo::open(file, settings)
                .and_then(|mut video| CpuSource::try_new(&mut video, settings))
                .map_err(|reason| refuse("The CPU decoder", reason))?;
            tell(&format!("decoding with {} on the CPU", source.decoder()));
            Ok(Clip::from_source(source))
        }
        Decoder::Auto => {
            // Told first, so that the reason is known if FFmpeg fails too.
            match OwnVideo::open(file, settings) {
                Ok(mut video) => match open_own(&mut video, settings) {
                    Ok(chosen) => {
                        tell(&chosen.message);
                        return Ok(chosen.clip);
                    }
                    Err(reason) => tell(&format!("decoding with FFmpeg, {reason}")),
                },
                Err(reason) => tell(&format!(
                    "decoding with FFmpeg, not Vulkan or the CPU: {reason}"
                )),
            }
            FfmpegSource::try_new(file, settings).map(Clip::from_source)
        }
    }
}

struct Chosen {
    clip: Clip,
    message: String,
}

/// Tries this project's own decoders. Fails with the reasons of all.
fn open_own(
    video: &mut OwnVideo,
    settings: &SourceSettings,
) -> std::result::Result<Chosen, String> {
    let gpu_reason = match VulkanSource::try_new(video, settings) {
        Ok(source) => {
            return Ok(Chosen {
                message: format!("decoding with {}", source.device()),
                clip: Clip::from_source(source),
            });
        }
        Err(reason) => reason,
    };
    match CpuSource::try_new(video, settings) {
        Ok(source) => Ok(Chosen {
            message: format!(
                "decoding with {} on the CPU, not Vulkan: {gpu_reason}",
                source.decoder()
            ),
            clip: Clip::from_source(source),
        }),
        Err(reason) if reason == gpu_reason => Err(format!("not Vulkan or the CPU: {reason}")),
        Err(reason) => Err(format!("not Vulkan: {gpu_reason}; not the CPU: {reason}")),
    }
}

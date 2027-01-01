//! The command lines for FFmpeg.

use std::ffi::OsString;
use std::path::Path;
use std::process::Command;

use super::description::Description;
use crate::FilmGrain;
use crate::SourceSettings;

/// Starts the lines with a frame's time, time base and size.
pub(crate) const FRAME_MARK: &str = "revontulet-frame";

/// Where the raw frames go.
#[derive(Clone, Copy, Debug)]
pub(crate) enum FrameOutput {
    /// Frames to the output, their times to the error output.
    Samples,
    /// The same, for a file without usable times. FFmpeg leaves out frames
    /// whose times do not rise, so it gets made-up ones to work with.
    RenumberedSamples,
    /// Only the times, to the output.
    TimesOnly,
}

/// Otherwise `shot%d.png` is not that file, but a series that starts with `shot1.png`.
const ONE_FILE: [&str; 2] = ["-pattern_type", "none"];

/// Decodes the first video track, from the last keyframe at or before
/// `start_microseconds` or from the beginning. Nothing is converted, repeated,
/// dropped or turned.
pub(crate) fn decode(
    file: &Path,
    settings: &SourceSettings,
    description: &Description,
    start_microseconds: Option<i64>,
    output: FrameOutput,
) -> Command {
    let mut command = Command::new(&settings.ffmpeg);
    command.args(["-nostdin", "-hide_banner", "-loglevel", "repeat+error"]);
    // Keeps the file's own times, which the frame index holds.
    command.args(["-copyts", "-noautorotate"]);
    if settings.film_grain == FilmGrain::Remove {
        // A decoder that hands out the grain data does not add the grain.
        command.args(["-export_side_data", "film_grain"]);
    }
    if let Some(start) = start_microseconds {
        // The frames before the wanted one are dropped by us, by their times.
        command.args(["-seek_timestamp", "1", "-noaccurate_seek", "-ss"]);
        command.arg(format!("{start}us"));
    }
    if description.may_be_series {
        command.args(ONE_FILE);
    }
    input(&mut command, file);
    command.args(["-map", "0:V:0", "-fps_mode", "passthrough", "-noautoscale"]);
    command.args(["-pix_fmt", &description.pixel_format, "-c:v", "rawvideo"]);
    // By default FFmpeg rounds times to the frame rate, and then leaves out
    // frames that end up with the same time.
    let base = description.time_base;
    let base = format!("{}/{}", base.numerator, base.denominator);
    command.args(["-enc_time_base", &base]);
    let mut filters = Vec::new();
    if let FrameOutput::RenumberedSamples = output {
        filters.push("setpts=N".to_owned());
    }
    if let Some(format) = description.detour {
        filters.push(format!("format={format}"));
    }
    if !filters.is_empty() {
        command.args(["-vf", &filters.join(",")]);
    }
    command.args([
        "-stats_enc_post_fmt",
        &format!("{FRAME_MARK} {{ptsi}} {{tbi}} {{size}}"),
    ]);
    match output {
        FrameOutput::Samples | FrameOutput::RenumberedSamples => {
            command.args(["-stats_enc_post", "pipe:2", "-f", "rawvideo", "pipe:1"])
        }
        FrameOutput::TimesOnly => command.args(["-stats_enc_post", "pipe:1", "-f", "null", "-"]),
    };
    command
}

/// Fails if the `ffmpeg` program is missing.
pub(crate) fn version(settings: &SourceSettings) -> Command {
    let mut command = Command::new(&settings.ffmpeg);
    command.arg("-version");
    command
}

/// Asks for entries of the first video track.
pub(crate) fn probe(file: &Path, settings: &SourceSettings, arguments: &[&str]) -> Command {
    let mut command = Command::new(&settings.ffprobe);
    command.args(["-hide_banner", "-loglevel", "repeat+error"]);
    // Without it, ffprobe moves a left crop to a multiple of 32 or so columns
    // and gives a wider frame than ffmpeg writes.
    command.args(["-flags", "unaligned"]);
    command.args(["-select_streams", "V:0"]).args(arguments);
    // It takes this for any file, unlike ffmpeg.
    command.args(ONE_FILE);
    input(&mut command, file);
    command
}

fn input(command: &mut Command, file: &Path) {
    // A playlist must not make FFmpeg open network addresses, and a file name
    // must not be taken for an option or an address.
    command.args(["-protocol_whitelist", "file,pipe", "-i"]);
    let mut name = OsString::from("file:");
    name.push(file);
    command.arg(name);
}

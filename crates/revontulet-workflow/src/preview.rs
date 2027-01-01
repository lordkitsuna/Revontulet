//! `preview`: one frame as a picture that browsers show.

use std::path::Path;
use std::process::Command;

use revontulet::Clip;
use revontulet::ColourDescription;
use revontulet::ColourPrimaries;
use revontulet::ColourRange;
use revontulet::Conversion;
use revontulet::FiltersExt;
use revontulet::MatrixCoefficients;
use revontulet::PlaneLayout;
use revontulet::RenderExt;
use revontulet::SampleFormat;
use revontulet::TransferFunction;
use revontulet_colour::ColourExt;
use revontulet_colour::HdrToSdrSettings;

use crate::child;
use crate::files::Files;
use crate::problem::Problem;
use crate::run;
use crate::workflow::Workflow;

/// A frame after one of the steps.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Preview {
    /// A JPEG picture.
    pub jpeg: Vec<u8>,
    /// The frame's number.
    pub frame: usize,
    /// How many frames the clip has after that step.
    pub frame_count: usize,
    /// How wide the clip is.
    pub width: usize,
    /// How high it is.
    pub height: usize,
}

/// Shows a frame as it is after the step on this line. Steps below it do not count, nor do those
/// that save. A number that is too high gives the last frame.
///
/// # Errors
/// If a step up to there is wrong, or the frame cannot be made.
pub fn preview(
    workflow: &Workflow,
    folder: &Path,
    files: &Files,
    line: usize,
    frame: usize,
) -> Result<Preview, Problem> {
    let clip = run::clip_after(workflow, folder, files, line)?;
    let info = clip.info().clone();
    let frame = frame.min(info.frame_count.saturating_sub(1));
    let jpeg = jpeg(clip, frame).map_err(|text| Problem::new(line, run::with_advice(text)))?;
    Ok(Preview {
        jpeg,
        frame,
        frame_count: info.frame_count,
        width: info.width,
        height: info.height,
    })
}

fn jpeg(clip: Clip, number: usize) -> Result<Vec<u8>, String> {
    let worded = |error: revontulet::Error| error.to_string();
    let clip = clip.trim(number..=number).map_err(worded)?;
    let (width, height) = (clip.info().width, clip.info().height);
    let first = clip.frame(0).map_err(worded)?;
    let colour = first.properties().colour;
    // What is not known is taken for the usual, as players do. It is only to look at.
    let colour = assumed(colour, clip.info().layout, height);
    let clip = clip.set_colour(colour);
    let mut conversion = Conversion::default();
    let is_hdr = matches!(
        colour.transfer,
        TransferFunction::Pq | TransferFunction::Hlg
    );
    let clip = if is_hdr {
        // Screens without HDR would show it pale and dark.
        conversion.sample = Some(SampleFormat::F32);
        conversion.layout = Some(PlaneLayout::Rgb);
        let floats = clip.convert(&conversion).map_err(worded)?;
        let settings = HdrToSdrSettings::default();
        floats.hdr_to_sdr(&settings).map_err(worded)?
    } else {
        clip
    };
    conversion.sample = Some(SampleFormat::U8);
    conversion.layout = Some(PlaneLayout::Rgb);
    let clip = clip.convert(&conversion).map_err(worded)?;
    let frame = clip.frame(0).map_err(worded)?;
    let mut samples = Vec::with_capacity(width * height * 3);
    // FFmpeg's planar RGB has green first.
    for plane in [1, 2, 0] {
        for row in frame.rows::<u8>(plane).map_err(worded)? {
            samples.extend_from_slice(row);
        }
    }
    encode(samples, width, height)
}

/// Fills in what the colour does not say with what is usual.
fn assumed(mut colour: ColourDescription, layout: PlaneLayout, height: usize) -> ColourDescription {
    /// The most rows of a picture that is taken for a DVD or a broadcast of its time.
    const MOST_ROWS_OF_SD: usize = 576;
    let (matrix, range) = match layout {
        PlaneLayout::Rgb => (MatrixCoefficients::Identity, ColourRange::Full),
        _ if height <= MOST_ROWS_OF_SD => (MatrixCoefficients::Smpte170M, ColourRange::Limited),
        _ => (MatrixCoefficients::Bt709, ColourRange::Limited),
    };
    if colour.matrix == MatrixCoefficients::Unspecified {
        colour.matrix = matrix;
    }
    if colour.range == ColourRange::Unspecified {
        colour.range = range;
    }
    if colour.primaries == ColourPrimaries::Unspecified {
        colour.primaries = ColourPrimaries::Bt709;
    }
    if colour.transfer == TransferFunction::Unspecified {
        colour.transfer = TransferFunction::Bt709;
    }
    colour
}

fn encode(samples: Vec<u8>, width: usize, height: usize) -> Result<Vec<u8>, String> {
    let mut command = Command::new("ffmpeg");
    command
        .args(["-hide_banner", "-loglevel", "error", "-f", "rawvideo"])
        .args([
            "-pix_fmt",
            "gbrp",
            "-video_size",
            &format!("{width}x{height}"),
        ])
        .args([
            "-i",
            "pipe:0",
            "-frames:v",
            "1",
            "-c:v",
            "mjpeg",
            "-q:v",
            "2",
        ])
        .args(["-pix_fmt", "yuvj444p", "-f", "image2pipe", "pipe:1"]);
    let output = child::output(&mut command, samples)?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(format!("FFmpeg failed: {}", output.stderr))
    }
}

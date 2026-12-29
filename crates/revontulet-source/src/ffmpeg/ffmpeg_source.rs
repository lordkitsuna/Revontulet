//! A video file decoded by the user's FFmpeg.

use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::FrameShape;
use revontulet_api::Rational;
use revontulet_api::RenderContext;
use revontulet_api::SampleFormat;
use revontulet_api::Source;
use revontulet_api::SourceReader;

use super::arguments;
use super::arguments::FrameOutput;
use super::description::Description;
use super::frame_stream::FrameStream;
use super::frame_stream::RawFrame;
use super::indexer;
use super::process;
use super::process::ProcessError;
use crate::SourceSettings;
use crate::frame_index::FrameIndex;
use crate::frame_index::Frames;
use crate::frame_index::Start;
use crate::index_cache;

const DECODER: &str = "FFmpeg";

/// A video file decoded by the user's FFmpeg.
#[derive(Clone, Debug)]
pub(crate) struct FfmpegSource {
    // Shared with the readers, which outlive a call to `open`.
    video: Arc<Video>,
}

#[derive(Debug)]
struct Video {
    file: PathBuf,
    settings: SourceSettings,
    description: Description,
    index: FrameIndex,
    output: ClipInfo,
}

impl FfmpegSource {
    pub(crate) fn try_new(file: &Path, settings: &SourceSettings) -> revontulet_api::Result<Self> {
        let open_error = |reason: String| Error::Open {
            file: file.to_owned(),
            reason,
        };
        let metadata = fs::metadata(file).map_err(|error| open_error(error.to_string()))?;
        if !metadata.is_file() {
            return Err(open_error("it is not a file".to_owned()));
        }
        let process_error = |program: &'static str, codec: &str, error: ProcessError| match error {
            ProcessError::Missing => Error::MissingFfmpeg {
                program,
                codec: codec.to_owned(),
            },
            ProcessError::Failed(reason) => open_error(reason),
        };
        let description = Description::read(file, settings)
            .map_err(|error| process_error("ffprobe", "this file", error))?;
        // Later would be too late: scripts should fail before they render.
        process::run(&mut arguments::version(settings), |_| Ok(()))
            .map_err(|error| process_error("ffmpeg", &description.codec, error))?;
        let version = || indexer::version(settings);
        let build = || indexer::build(file, settings, &description);
        let index = index_cache::load_or_build(file, &metadata, settings, version, build)
            .map_err(|failed| process_error(failed.program, &description.codec, failed.error))?;

        let shape = FrameShape::new(
            description.format.sample,
            description.format.layout,
            description.width,
            description.height,
        );
        let mut output = ClipInfo::try_new(shape, index.frame_count())
            .map_err(|error| open_error(error.to_string()))?;
        output.frame_rate = index.frame_rate(description.time_base, &description.frame_rates);
        Ok(Self {
            video: Arc::new(Video {
                file: file.to_owned(),
                settings: settings.clone(),
                description,
                index,
                output,
            }),
        })
    }
}

impl Source for FfmpegSource {
    fn name(&self) -> &'static str {
        "source.ffmpeg"
    }

    fn output(&self) -> &ClipInfo {
        &self.video.output
    }

    fn open(&self) -> revontulet_api::Result<Box<dyn SourceReader>> {
        Ok(Box::new(FfmpegReader {
            video: Arc::clone(&self.video),
            running: None,
        }))
    }
}

/// Reads frames from one FFmpeg at a time. Reading on is fast; going back or
/// far ahead starts a new one.
#[derive(Debug)]
struct FfmpegReader {
    video: Arc<Video>,
    running: Option<Running>,
}

#[derive(Debug)]
struct Running {
    stream: FrameStream,
    /// Number of the frame that comes next.
    next: usize,
}

impl SourceReader for FfmpegReader {
    fn read(&mut self, n: usize, context: &RenderContext<'_>) -> revontulet_api::Result<Frame> {
        let raw = self.read_raw(n).map_err(|error| match error {
            ProcessError::Missing => Error::MissingFfmpeg {
                program: "ffmpeg",
                codec: self.video.description.codec.clone(),
            },
            ProcessError::Failed(reason) => Error::Decode {
                file: self.video.file.clone(),
                decoder: DECODER,
                frame: n,
                reason,
            },
        })?;
        self.video.to_frame(n, &raw.samples, context)
    }
}

impl FfmpegReader {
    fn read_raw(&mut self, n: usize) -> Result<RawFrame, ProcessError> {
        let start = self.video.index.start_for(n);
        let reads_on = self.running.as_ref().is_some_and(|running| {
            running.next <= n
                && match start {
                    Start::Beginning => true,
                    Start::Keyframe(keyframe) => keyframe <= running.next,
                }
        });
        let mut running = match self.running.take() {
            Some(running) if reads_on => running,
            // Ends the old FFmpeg before starting another.
            old => {
                drop(old);
                self.video.start(start)?
            }
        };
        match running.advance_to(n, &self.video.index) {
            Ok(frame) => {
                self.running = Some(running);
                Ok(frame)
            }
            Err(reason) => Err(ProcessError::Failed(running.stream.explain(reason))),
        }
    }
}

impl Running {
    /// Reads up to and including frame `n`. Every frame on the way must be the
    /// one the index lists.
    fn advance_to(&mut self, n: usize, index: &FrameIndex) -> Result<RawFrame, String> {
        loop {
            let frame = self
                .stream
                .next_frame()?
                .ok_or_else(|| format!("the video ends before frame {}", self.next))?;
            let expected = index.time(self.next);
            if expected.is_some() && frame.time != expected {
                return Err(format!(
                    "frame {} has the time {:?}, but the frame index says {expected:?}",
                    self.next, frame.time
                ));
            }
            self.next += 1;
            if self.next <= n {
                continue;
            }
            if self.next == index.frame_count() && self.stream.next_frame()?.is_some() {
                return Err("the video has more frames than the frame index".to_owned());
            }
            return Ok(frame);
        }
    }
}

impl FrameStream {
    /// Adds FFmpeg's own messages, and what may help.
    fn explain(self, reason: String) -> String {
        let messages = self.into_messages();
        let messages = if messages.is_empty() {
            messages
        } else {
            format!(" (FFmpeg says: {messages})")
        };
        format!("{reason}{messages}; opening the file with Indexing::Decode may help")
    }
}

impl Video {
    /// Starts FFmpeg so that every frame from the start on is right.
    fn start(&self, start: Start) -> Result<Running, ProcessError> {
        if let Start::Keyframe(keyframe) = start
            && let Some(running) = self.start_at_keyframe(keyframe)?
        {
            return Ok(running);
        }
        Ok(Running {
            stream: self.start_ffmpeg(None)?,
            next: 0,
        })
    }

    /// `None` if FFmpeg did not land at or before the keyframe. The frames it
    /// would give then may be damaged, and nothing tells.
    fn start_at_keyframe(&self, keyframe: usize) -> Result<Option<Running>, ProcessError> {
        let Some(time) = self.index.time(keyframe) else {
            return Ok(None);
        };
        let Some(start) = microseconds(time, self.description.time_base) else {
            return Ok(None);
        };
        let mut stream = self.start_ffmpeg(Some(start))?;
        loop {
            // An error or early end here also means a bad landing. Starting
            // over from the beginning will show whether the file is damaged.
            let Ok(Some(frame)) = stream.next_frame() else {
                return Ok(None);
            };
            match frame.time {
                Some(found) if found < time => {}
                Some(found) if found == time => {
                    return Ok(Some(Running {
                        stream,
                        next: keyframe + 1,
                    }));
                }
                _ => return Ok(None),
            }
        }
    }

    fn start_ffmpeg(&self, start: Option<i64>) -> Result<FrameStream, ProcessError> {
        let mut command = arguments::decode(
            &self.file,
            &self.settings,
            &self.description,
            start,
            match self.index.frames {
                Frames::Timed(_) => FrameOutput::Samples,
                Frames::Counted(_) => FrameOutput::RenumberedSamples,
            },
        );
        let frame_bytes = self.output.shape().byte_count();
        let frame_bytes = frame_bytes.expect("the clip's info is valid");
        FrameStream::start(&mut command, &self.description, frame_bytes)
    }

    fn to_frame(
        &self,
        n: usize,
        samples: &[u8],
        context: &RenderContext<'_>,
    ) -> revontulet_api::Result<Frame> {
        let mut frame = context.new_frame();
        let mut rest = samples;
        for &plane in self.description.format.plane_order() {
            rest = fill_plane(&mut frame, plane, rest)?;
        }
        let properties = frame.properties_mut();
        *properties = self.description.properties.clone();
        properties.timestamp = self.index.time(n).and_then(|time| self.seconds(time));
        properties.duration = self.index.duration(n).and_then(|time| self.seconds(time));
        Ok(frame.finish())
    }

    fn seconds(&self, time: i64) -> Option<Rational> {
        let base = self.description.time_base;
        Rational::new(time.checked_mul(base.numerator)?, base.denominator).reduced()
    }
}

/// The time in microseconds, rounded up so that a seek does not land before
/// the keyframe. `None` at or before zero, where nothing is saved.
fn microseconds(time: i64, base: Rational) -> Option<i64> {
    let scaled = i128::from(time) * i128::from(base.numerator) * 1_000_000;
    let rounded_up = (scaled + i128::from(base.denominator) - 1) / i128::from(base.denominator);
    i64::try_from(rounded_up).ok().filter(|&start| start > 0)
}

/// Copies one plane and returns the bytes after it.
fn fill_plane<'bytes>(
    frame: &mut FrameMut,
    plane: usize,
    mut bytes: &'bytes [u8],
) -> revontulet_api::Result<&'bytes [u8]> {
    let mut take = |count: usize| {
        let (row, rest) = bytes.split_at(count);
        bytes = rest;
        row
    };
    match frame.shape().sample {
        SampleFormat::U8 => {
            for row in frame.rows_mut::<u8>(plane)? {
                row.copy_from_slice(take(row.len()));
            }
        }
        SampleFormat::F32 => {
            for row in frame.rows_mut::<f32>(plane)? {
                let (values, _) = take(row.len() * 4).as_chunks::<4>();
                for (sample, value) in row.iter_mut().zip(values) {
                    *sample = f32::from_le_bytes(*value);
                }
            }
        }
        _ => {
            for row in frame.rows_mut::<u16>(plane)? {
                let (values, _) = take(row.len() * 2).as_chunks::<2>();
                for (sample, value) in row.iter_mut().zip(values) {
                    *sample = u16::from_le_bytes(*value);
                }
            }
        }
    }
    Ok(bytes)
}

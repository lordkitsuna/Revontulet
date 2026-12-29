//! The error type of the whole project.

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use crate::FrameShape;
use crate::PlaneLayout;
use crate::SampleFormat;

/// A result with this crate's [`Error`].
pub type Result<T> = std::result::Result<T, Error>;

/// What went wrong. Match on it to react; print it for a readable message.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum Error {
    /// A filter does not support this sample format.
    UnsupportedSample {
        /// The filter's name.
        filter: &'static str,
        /// The format it was given.
        found: SampleFormat,
    },
    /// A filter does not support this plane layout.
    UnsupportedLayout {
        /// The filter's name.
        filter: &'static str,
        /// The layout it was given.
        found: PlaneLayout,
    },
    /// An argument of a filter makes no sense.
    InvalidArgument {
        /// The filter's name.
        filter: &'static str,
        /// The argument's name.
        argument: &'static str,
        /// What is wrong with it.
        reason: String,
    },
    /// A clip's size or length is impossible.
    InvalidClip {
        /// What is wrong with it.
        reason: String,
    },
    /// Samples were accessed as a type they are not stored as.
    WrongSampleType {
        /// The type asked for.
        requested: &'static str,
        /// The format the frame has.
        found: SampleFormat,
    },
    /// A frame has no plane with this number.
    NoSuchPlane {
        /// The number asked for.
        plane: usize,
        /// How many planes there are.
        plane_count: usize,
    },
    /// A filter has no input with this number.
    NoSuchInput {
        /// The number asked for.
        input: usize,
        /// How many inputs there are.
        input_count: usize,
    },
    /// A filter read a frame that it had not requested.
    NotRequested {
        /// The input's number.
        input: usize,
        /// The frame's number.
        frame: usize,
    },
    /// A frame past the end of an input was asked for.
    OutOfRange {
        /// The input's number.
        input: usize,
        /// The frame asked for.
        frame: usize,
        /// How many frames the input has.
        frame_count: usize,
    },
    /// A filter made a frame that does not match its own output info.
    WrongOutput {
        /// What the output info promises.
        expected: FrameShape,
        /// What the filter made.
        found: FrameShape,
    },
    /// This file needs FFmpeg, which is not installed.
    MissingFfmpeg {
        /// The missing program.
        program: &'static str,
        /// The codec that needs it.
        codec: String,
    },
    /// A video file cannot be opened.
    Open {
        /// The file.
        file: PathBuf,
        /// What is wrong with it.
        reason: String,
    },
    /// A frame of a video file cannot be decoded.
    Decode {
        /// The file.
        file: PathBuf,
        /// The decoder in use.
        decoder: &'static str,
        /// The frame's number.
        frame: usize,
        /// What went wrong.
        reason: String,
    },
    /// The operating system refused something.
    Io {
        /// What was being done, such as "writing the video".
        action: &'static str,
        /// The system's reason.
        source: Arc<std::io::Error>,
    },
    /// A filter's work for the GPU makes no sense, its shader is wrong, or the
    /// GPU cannot do it.
    Gpu {
        /// What went wrong.
        reason: String,
    },
    /// The GPU was reset, by its driver or by another program. The frames on it
    /// are gone. Rendering again may work. Sources that decode on the GPU for
    /// filters on the CPU open it again by themselves, and report
    /// [`Decode`](Self::Decode) if that fails.
    GpuReset,
    /// Samples were read in
    /// [`Filter::request_more`](crate::Filter::request_more) of a filter that
    /// works on the GPU. There it only sees the frames' properties.
    OnGpu,
    /// A plugin's own error type.
    Plugin(Arc<dyn std::error::Error + Send + Sync>),
    /// A filter panicked. Clips made with it cannot be rendered again, because
    /// its internal state may be damaged.
    Panicked {
        /// The panic's message.
        message: String,
    },
    /// Added by the engine: which filter failed, on which frame.
    InFilter {
        /// The filter's name.
        filter: &'static str,
        /// The output frame it was making.
        frame: usize,
        /// What went wrong.
        source: Arc<Error>,
    },
}

impl Error {
    /// Wraps a plugin's own error.
    pub fn from_plugin(error: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self::Plugin(Arc::new(error))
    }
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedSample { filter, found } => {
                write!(formatter, "{filter} does not support {found:?} samples")
            }
            Self::UnsupportedLayout { filter, found } => {
                write!(formatter, "{filter} does not support the {found:?} layout")
            }
            Self::InvalidArgument {
                filter,
                argument,
                reason,
            } => write!(formatter, "{filter}: invalid {argument}: {reason}"),
            Self::InvalidClip { reason } => write!(formatter, "invalid clip: {reason}"),
            Self::WrongSampleType { requested, found } => write!(
                formatter,
                "samples were accessed as {requested}, but the frame holds {found:?}"
            ),
            Self::NoSuchPlane { plane, plane_count } => write!(
                formatter,
                "there is no plane {plane}: the frame has {plane_count}, counted from 0"
            ),
            Self::NoSuchInput { input, input_count } => write!(
                formatter,
                "there is no input {input}: the filter has {input_count}, counted from 0"
            ),
            Self::NotRequested { input, frame } => write!(
                formatter,
                "frame {frame} of input {input} was read without being requested"
            ),
            Self::OutOfRange {
                input,
                frame,
                frame_count,
            } => write!(
                formatter,
                "there is no frame {frame} in input {input}: it has {frame_count}, counted from 0"
            ),
            Self::WrongOutput { expected, found } => write!(
                formatter,
                "the filter promised {expected:?} but made {found:?}"
            ),
            Self::MissingFfmpeg { program, codec } => write!(
                formatter,
                "decoding {codec} needs {program}, which was not found: install FFmpeg"
            ),
            Self::Open { file, reason } => {
                write!(formatter, "cannot open {}: {reason}", file.display())
            }
            Self::Decode {
                file,
                decoder,
                frame,
                reason,
            } => write!(
                formatter,
                "{decoder} cannot decode frame {frame} of {}: {reason}",
                file.display()
            ),
            Self::Io { action, source } => write!(formatter, "{action} failed: {source}"),
            Self::Gpu { reason } => write!(formatter, "the GPU's work failed: {reason}"),
            Self::GpuReset => formatter.write_str("the GPU was reset"),
            Self::OnGpu => formatter.write_str("the frame's samples are on the GPU"),
            Self::Plugin(error) => write!(formatter, "{error}"),
            Self::Panicked { message } => write!(formatter, "the filter panicked: {message}"),
            Self::InFilter {
                filter,
                frame,
                source,
            } => write!(formatter, "{filter}, frame {frame}: {source}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            // These print the inner message themselves, so what comes next is
            // the inner error's own source.
            Self::Plugin(error) => error.source(),
            Self::Io { source, .. } => source.source(),
            Self::InFilter { source, .. } => source.source(),
            _ => None,
        }
    }
}

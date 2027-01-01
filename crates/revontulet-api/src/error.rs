//! The error type of the whole project.

use std::borrow::Cow;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use crate::FrameShape;
use crate::PlaneLayout;
use crate::SampleFormat;

/// A result with this crate's [`Error`].
pub type Result<T> = std::result::Result<T, Error>;

/// What went wrong. Match on it to react; print it for a readable message. `{:?}` gives the
/// same message, as that is what Rust prints when `main` returns an error.
#[derive(Clone)]
#[non_exhaustive]
pub enum Error {
    /// A filter does not support this sample format.
    #[non_exhaustive]
    UnsupportedSample {
        /// The filter's name.
        filter: Cow<'static, str>,
        /// The format it was given.
        found: SampleFormat,
    },
    /// A filter does not support this plane layout.
    #[non_exhaustive]
    UnsupportedLayout {
        /// The filter's name.
        filter: Cow<'static, str>,
        /// The layout it was given.
        found: PlaneLayout,
    },
    /// An argument of a filter makes no sense.
    #[non_exhaustive]
    InvalidArgument {
        /// The filter's name.
        filter: Cow<'static, str>,
        /// The argument's name.
        argument: Cow<'static, str>,
        /// What is wrong with it.
        reason: String,
    },
    /// A clip's size or length is impossible.
    #[non_exhaustive]
    InvalidClip {
        /// What is wrong with it.
        reason: String,
    },
    /// Samples were accessed as a type they are not stored as.
    #[non_exhaustive]
    WrongSampleType {
        /// The type asked for.
        requested: &'static str,
        /// The format the frame has.
        found: SampleFormat,
    },
    /// A frame has no plane with this number.
    #[non_exhaustive]
    NoSuchPlane {
        /// The number asked for.
        plane: usize,
        /// How many planes there are.
        plane_count: usize,
    },
    /// A filter has no input with this number.
    #[non_exhaustive]
    NoSuchInput {
        /// The number asked for.
        input: usize,
        /// How many inputs there are.
        input_count: usize,
    },
    /// A filter read a frame that it had not requested.
    #[non_exhaustive]
    NotRequested {
        /// The input's number.
        input: usize,
        /// The frame's number.
        frame: usize,
    },
    /// A frame past the end of an input was asked for.
    #[non_exhaustive]
    OutOfRange {
        /// The input's number.
        input: usize,
        /// The frame asked for.
        frame: usize,
        /// How many frames the input has.
        frame_count: usize,
    },
    /// A filter made a frame that does not match its own output info.
    #[non_exhaustive]
    WrongOutput {
        /// What the output info promises.
        expected: FrameShape,
        /// What the filter made.
        found: FrameShape,
    },
    /// This file needs FFmpeg, which is not installed.
    #[non_exhaustive]
    MissingFfmpeg {
        /// The missing program.
        program: Cow<'static, str>,
        /// The codec that needs it.
        codec: String,
    },
    /// A video file cannot be opened.
    #[non_exhaustive]
    Open {
        /// The file.
        file: PathBuf,
        /// What is wrong with it.
        reason: String,
    },
    /// A frame of a video file cannot be decoded.
    #[non_exhaustive]
    Decode {
        /// The file.
        file: PathBuf,
        /// The decoder in use.
        decoder: Cow<'static, str>,
        /// The frame's number.
        frame: usize,
        /// What went wrong.
        reason: String,
    },
    /// The operating system refused something.
    #[non_exhaustive]
    Io {
        /// What was being done, such as "writing the video".
        action: Cow<'static, str>,
        /// The system's reason.
        source: Arc<std::io::Error>,
    },
    /// A filter's work for the GPU makes no sense, its shader is wrong, or the
    /// GPU cannot do it.
    #[non_exhaustive]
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
    #[non_exhaustive]
    Panicked {
        /// The panic's message.
        message: String,
    },
    /// Added by the engine: which filter failed, on which frame.
    #[non_exhaustive]
    InFilter {
        /// The filter's name.
        filter: Cow<'static, str>,
        /// The output frame it was making.
        frame: usize,
        /// What went wrong.
        source: Arc<Error>,
    },
}

/// Other crates make errors with these, because variants may get more fields.
/// Those without a function here, such as [`Error::NotRequested`], only come
/// from this crate.
impl Error {
    /// A filter does not support this sample format.
    #[must_use]
    pub fn unsupported_sample(filter: impl Into<Cow<'static, str>>, found: SampleFormat) -> Self {
        Self::UnsupportedSample {
            filter: filter.into(),
            found,
        }
    }

    /// A filter does not support this plane layout.
    #[must_use]
    pub fn unsupported_layout(filter: impl Into<Cow<'static, str>>, found: PlaneLayout) -> Self {
        Self::UnsupportedLayout {
            filter: filter.into(),
            found,
        }
    }

    /// An argument of a filter makes no sense, for this reason.
    #[must_use]
    pub fn invalid_argument(
        filter: impl Into<Cow<'static, str>>,
        argument: impl Into<Cow<'static, str>>,
        reason: impl Into<String>,
    ) -> Self {
        Self::InvalidArgument {
            filter: filter.into(),
            argument: argument.into(),
            reason: reason.into(),
        }
    }

    /// A clip's size or length is impossible, for this reason.
    #[must_use]
    pub fn invalid_clip(reason: impl Into<String>) -> Self {
        Self::InvalidClip {
            reason: reason.into(),
        }
    }

    /// A video file cannot be opened, for this reason.
    #[must_use]
    pub fn open(file: impl Into<PathBuf>, reason: impl Into<String>) -> Self {
        Self::Open {
            file: file.into(),
            reason: reason.into(),
        }
    }

    /// A decoder cannot decode a frame of a video file, for this reason.
    #[must_use]
    pub fn decode(
        file: impl Into<PathBuf>,
        decoder: impl Into<Cow<'static, str>>,
        frame: usize,
        reason: impl Into<String>,
    ) -> Self {
        Self::Decode {
            file: file.into(),
            decoder: decoder.into(),
            frame,
            reason: reason.into(),
        }
    }

    /// The operating system refused something, such as "writing the video".
    #[must_use]
    pub fn io(
        action: impl Into<Cow<'static, str>>,
        source: impl Into<Arc<std::io::Error>>,
    ) -> Self {
        Self::Io {
            action: action.into(),
            source: source.into(),
        }
    }

    /// A frame past the end of an input was asked for.
    #[must_use]
    pub fn out_of_range(input: usize, frame: usize, frame_count: usize) -> Self {
        Self::OutOfRange {
            input,
            frame,
            frame_count,
        }
    }

    /// A filter made a frame that does not match its own output info.
    #[must_use]
    pub fn wrong_output(expected: FrameShape, found: FrameShape) -> Self {
        Self::WrongOutput { expected, found }
    }

    /// This program of FFmpeg is not installed, and this codec needs it.
    #[must_use]
    pub fn missing_ffmpeg(program: impl Into<Cow<'static, str>>, codec: impl Into<String>) -> Self {
        Self::MissingFfmpeg {
            program: program.into(),
            codec: codec.into(),
        }
    }

    /// A filter panicked with this message.
    #[must_use]
    pub fn panicked(message: impl Into<String>) -> Self {
        Self::Panicked {
            message: message.into(),
        }
    }

    /// Adds to an error which filter failed, on which frame.
    #[must_use]
    pub fn in_filter(filter: impl Into<Cow<'static, str>>, frame: usize, source: Self) -> Self {
        Self::InFilter {
            filter: filter.into(),
            frame,
            source: Arc::new(source),
        }
    }

    /// The GPU cannot do some work, for this reason.
    #[must_use]
    pub fn gpu(reason: impl Into<String>) -> Self {
        Self::Gpu {
            reason: reason.into(),
        }
    }

    /// Wraps a plugin's own error.
    #[must_use]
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

impl fmt::Debug for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, formatter)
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

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;

    #[test]
    fn errors_print_what_they_were_made_of() {
        let size = |width| FrameShape {
            sample: SampleFormat::U8,
            layout: PlaneLayout::Grey,
            width,
            height: 2,
        };
        // A name that is only known when the program runs.
        let name = format!("plugin{}", 7);
        let refused = io::Error::from(io::ErrorKind::BrokenPipe);
        let inner = Error::invalid_argument("blur", "radius", "it is 0");
        for (error, parts) in [
            (
                Error::unsupported_sample(name.clone(), SampleFormat::F32),
                ["plugin7 does not", "F32 samples"],
            ),
            (
                Error::unsupported_layout(name, PlaneLayout::Rgb),
                ["plugin7 does not", "Rgb layout"],
            ),
            (inner.clone(), ["blur: invalid radius", ": it is 0"]),
            (
                Error::invalid_clip("too wide"),
                ["invalid clip", "too wide"],
            ),
            (Error::open("a.mkv", "empty"), ["open a.mkv", ": empty"]),
            (
                Error::decode("a.mkv", "FFmpeg", 5, "damaged"),
                ["FFmpeg cannot decode frame 5", "a.mkv: damaged"],
            ),
            (Error::io("writing", refused), ["writing failed", "pipe"]),
            (Error::gpu("no memory"), ["GPU", "no memory"]),
            (
                Error::out_of_range(1, 9, 8),
                ["frame 9 in input 1", "has 8"],
            ),
            (
                Error::wrong_output(size(4), size(6)),
                ["width: 4, height: 2 } but made", "width: 6"],
            ),
            (
                Error::missing_ffmpeg("ffprobe", "vc1"),
                ["decoding vc1", "needs ffprobe"],
            ),
            (Error::panicked("oh no"), ["panicked", "oh no"]),
            (
                Error::in_filter("blur", 3, inner),
                ["blur, frame 3: ", "invalid radius"],
            ),
        ] {
            let text = error.to_string();
            for part in parts {
                assert!(text.contains(part), "{text:?} should have {part:?}");
            }
            assert_eq!(format!("{error:?}"), text, "what `main` prints");
        }
    }
}

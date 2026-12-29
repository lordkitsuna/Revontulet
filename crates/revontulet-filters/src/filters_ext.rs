//! The trait that adds the built-in filters to clips.

use std::ops::RangeBounds;

use revontulet_api::Clip;
use revontulet_api::ColourDescription;
use revontulet_api::Result;

use crate::Conversion;
use crate::ResizeKernel;
use crate::convert;
use crate::crop;
use crate::resize;
use crate::set_colour;
use crate::splice;
use crate::trim;

/// Adds the built-in filters to [`Clip`].
///
/// None of them guesses a colour property that a frame does not state. If one
/// is needed, the frame is an error that names it. State it with
/// [`set_colour`](Self::set_colour) then. The one exception is 4:2:2 without a
/// chroma location: it counts as left, the only place the standards give it.
pub trait FiltersExt: Sized {
    /// Keeps only the frames in `frames`, counted from 0: `trim(100..200)`
    /// keeps a hundred. The frames keep their timestamps.
    ///
    /// # Errors
    /// If the range is empty or goes past the end.
    fn trim(self, frames: impl RangeBounds<usize>) -> Result<Clip>;

    /// Plays `others` after this clip, in order. All need the same format and
    /// size.
    ///
    /// If all have the same frame rate, the timestamps count from 0 at that
    /// rate. Otherwise the result has no frame rate and no timestamps.
    ///
    /// # Errors
    /// If a clip has another format or size than this one.
    fn splice(self, others: impl IntoIterator<Item = Clip>) -> Result<Clip>;

    /// Keeps only the given columns and rows, counted from 0 at the top left:
    /// `crop(.., 140..940)` keeps the full width and 800 rows.
    ///
    /// # Errors
    /// If a range is empty, goes past the edge, or cuts through a chroma
    /// sample. Also, when rendering, if it would mix up the fields of an
    /// interlaced frame.
    fn crop(self, columns: impl RangeBounds<usize>, rows: impl RangeBounds<usize>) -> Result<Clip>;

    /// States how the sample values map to colours, without changing a sample.
    /// What is unspecified in `colour` stays as each frame has it.
    #[must_use]
    fn set_colour(self, colour: ColourDescription) -> Clip;

    /// Scales the picture. Works on the values as they are stored, not on
    /// linear light, and does not dither: for the highest quality, convert to
    /// floats before and back afterwards.
    ///
    /// # Errors
    /// If the size or the kernel is impossible. Also, when rendering, if a
    /// 4:2:0 frame does not state its chroma location, or if the height of an
    /// interlaced frame would change.
    fn resize(self, width: usize, height: usize, kernel: ResizeKernel) -> Result<Clip>;

    /// Changes the sample format, plane layout or colours, and the colour
    /// properties with them.
    ///
    /// # Errors
    /// If the conversion is not supported or leaves something open that the
    /// input cannot tell. Also, when rendering, if a frame does not state a
    /// colour property that is needed, or if chroma rows of an interlaced frame
    /// would have to be mixed.
    fn convert(self, conversion: &Conversion) -> Result<Clip>;
}

impl FiltersExt for Clip {
    fn trim(self, frames: impl RangeBounds<usize>) -> Result<Clip> {
        trim::trim(self, &frames)
    }

    fn splice(self, others: impl IntoIterator<Item = Clip>) -> Result<Clip> {
        let mut clips = vec![self];
        clips.extend(others);
        splice::splice(clips)
    }

    fn crop(self, columns: impl RangeBounds<usize>, rows: impl RangeBounds<usize>) -> Result<Clip> {
        crop::crop(self, &columns, &rows)
    }

    fn set_colour(self, colour: ColourDescription) -> Clip {
        set_colour::set_colour(self, colour)
    }

    fn resize(self, width: usize, height: usize, kernel: ResizeKernel) -> Result<Clip> {
        resize::resize(self, width, height, kernel)
    }

    fn convert(self, conversion: &Conversion) -> Result<Clip> {
        convert::convert(self, conversion)
    }
}

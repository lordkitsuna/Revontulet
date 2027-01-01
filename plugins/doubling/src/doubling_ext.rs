//! The trait that adds the filters to clips.

use revontulet_api::Clip;
use revontulet_api::Result;

use crate::Eedi2Settings;
use crate::Eedi3Settings;
use crate::EnlargeSettings;
use crate::FilledRows;
use crate::Nnedi3Settings;
use crate::SangnomSettings;
use crate::eedi2;
use crate::eedi3;
use crate::enlarged;
use crate::nnedi3;
use crate::sangnom;
use crate::sealed::Sealed;

/// Adds the filters that fill in rows to [`Clip`].
pub trait DoublingExt: Sealed + Sized {
    /// Fills in rows along the direction in which the rows above and below differ least,
    /// out of nine. Fast, and known for smoothing jagged edges.
    ///
    /// # Errors
    /// If a threshold is out of range, the size does not fit what `rows` asks for, or
    /// `rows` gives the order `Progressive`. When rendering, if frames are interlaced that
    /// should become twice as high or wide, or do not state an order that is needed.
    fn sangnom(self, rows: FilledRows, settings: &SangnomSettings) -> Result<Clip>;

    /// Fills in rows with small neural networks. Slower, and the best at keeping fine detail
    /// and straight edges.
    ///
    /// # Errors
    /// As for [`sangnom`](Self::sangnom), but there is no threshold.
    fn nnedi3(self, rows: FilledRows, settings: &Nnedi3Settings) -> Result<Clip>;

    /// Fills in rows along edges whose directions it finds and tidies up first, and takes the
    /// mean of the rows above and below everywhere else. Good at long and flat edges.
    ///
    /// # Errors
    /// If a setting is out of range, or the clip has floats. Otherwise as for
    /// [`sangnom`](Self::sangnom).
    fn eedi2(self, rows: FilledRows, settings: &Eedi2Settings) -> Result<Clip>;

    /// Fills in rows along the cheapest path of directions through each row. The best at long and
    /// nearly flat edges, and slow. `nnedi3` makes a good [`fallback`](Eedi3Settings::fallback) for the
    /// places without edges.
    ///
    /// # Errors
    /// If a setting is out of range, or `fallback` has another format, size or length than the
    /// result. Otherwise as for [`sangnom`](Self::sangnom).
    fn eedi3(self, rows: FilledRows, settings: &Eedi3Settings) -> Result<Clip>;

    /// Makes a picture 2, 4 or 8 times as wide and as high, or one of both, with one of these
    /// filters, and keeps everything in its place, the chroma too. For other sizes use `resize`
    /// after it.
    ///
    /// # Errors
    /// If `times` is something else, the result is too large, or the filter chosen fails. When
    /// rendering, if frames are interlaced, or if frames in 4:2:0 do not state their chroma
    /// location.
    fn enlarge(self, settings: &EnlargeSettings) -> Result<Clip>;
}

impl DoublingExt for Clip {
    fn sangnom(self, rows: FilledRows, settings: &SangnomSettings) -> Result<Clip> {
        sangnom::sangnom(self, &rows, settings)
    }

    fn nnedi3(self, rows: FilledRows, settings: &Nnedi3Settings) -> Result<Clip> {
        nnedi3::nnedi3(self, &rows, settings)
    }

    fn eedi2(self, rows: FilledRows, settings: &Eedi2Settings) -> Result<Clip> {
        eedi2::eedi2(self, &rows, settings)
    }

    fn eedi3(self, rows: FilledRows, settings: &Eedi3Settings) -> Result<Clip> {
        eedi3::eedi3(self, &rows, settings)
    }

    fn enlarge(self, settings: &EnlargeSettings) -> Result<Clip> {
        enlarged::enlarge(self, settings)
    }
}

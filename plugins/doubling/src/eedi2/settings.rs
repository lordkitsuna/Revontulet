//! The settings of EEDI2.

use revontulet_api::Error;
use revontulet_api::Result;

use crate::FilledRows;

/// How [`eedi2`](crate::DoublingExt::eedi2) fills in rows. Differences between samples are in
/// steps of 8-bit video.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Eedi2Settings {
    /// Which rows to fill in.
    pub rows: FilledRows,
    /// How steep an edge has to be, up to 510. 10 by default. Lower values find weaker edges.
    pub steepness: u16,
    /// How much a line has to stand out from both sides, up to 1020. 20 by default. Lower
    /// values find weaker lines.
    pub line_contrast: u16,
    /// How much 3 by 3 samples have to vary to be on an edge, up to 20000. This is the variance.
    /// 20 by default.
    pub variance: u16,
    /// Samples with fewer edges than this around them are not edges. 2 by default.
    pub erode_below: u8,
    /// Samples with at least this many edges around them become edges. 4 by default.
    pub dilate_from: u8,
    /// How far to look for the direction of an edge, from 1 to 29 samples. 24 by default. In
    /// 4:2:0 and 4:2:2 it is half as far for the colours. More follows flatter edges, and
    /// makes more mistakes.
    pub most_reach: usize,
    /// How much samples along an edge can differ, up to 256. 50 by default. More finds more
    /// directions, and makes more mistakes.
    pub tolerance: u16,
    /// Whether to drop directions that do not fit those around them, after the rows are made.
    /// On by default.
    pub checks_directions: bool,
    /// Whether to look for corners and junctions, and drop the directions there. Off by
    /// default.
    pub checks_corners: bool,
}

impl Default for Eedi2Settings {
    fn default() -> Self {
        Self {
            rows: FilledRows::default(),
            steepness: 10,
            line_contrast: 20,
            variance: 20,
            erode_below: 2,
            dilate_from: 4,
            most_reach: 24,
            tolerance: 50,
            checks_directions: true,
            checks_corners: false,
        }
    }
}

impl Eedi2Settings {
    pub(crate) fn validate(&self) -> Result<()> {
        for (argument, value, range) in [
            ("steepness", self.steepness.into(), 0..=510),
            ("line_contrast", self.line_contrast.into(), 0..=1020),
            ("variance", self.variance.into(), 0..=20_000),
            ("most_reach", self.most_reach, 1..=29),
            ("tolerance", self.tolerance.into(), 0..=256),
        ] {
            if !range.contains(&value) {
                return Err(Error::invalid_argument(
                    "eedi2",
                    argument,
                    format!(
                        "it is {value}, but must be from {} to {}",
                        range.start(),
                        range.end()
                    ),
                ));
            }
        }
        Ok(())
    }
}

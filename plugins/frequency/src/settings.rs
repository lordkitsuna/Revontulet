//! The settings of `dfttest`.

use revontulet_api::Error;
use revontulet_api::Result;

use crate::window;
use crate::window::DfttestWindow;

pub(crate) const NAME: &str = "dfttest";

/// How [`dfttest`](crate::FrequencyExt::dfttest) removes noise.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct DfttestSettings {
    /// What to do with each frequency. `Wiener` with a power of 1 by default.
    pub rule: DfttestRule,
    /// How strong the noise is, or a factor: see [`DfttestRule`]. 8 by default.
    pub sigma: DfttestSigma,
    /// Rows and columns of a block, from 2 to 64. 16 by default.
    pub block_size: usize,
    /// How many rows and columns blocks share with the next one. 12 by default. If it is more
    /// than half a block, what is left has to divide `block_size`. More make fewer visible
    /// blocks, and are slower. At most 16 blocks can cover a place in a row.
    pub overlap: usize,
    /// How many frames before and after to look at, up to 6. 1 by default.
    pub frames: usize,
    /// How much the samples of a block count by their row and column. `Hann` by default.
    pub window: DfttestWindow,
    /// How much frames count by their distance. `Rectangular` by default.
    pub time_window: DfttestWindow,
    /// Whether the mean of each block stays as it is. On by default.
    pub keeps_mean: bool,
    /// Which planes to filter. The others stay as they are. All by default.
    pub planes: [bool; 3],
}

/// What to do with each frequency of a block.
///
/// Powers and `sigma` are in steps of 8-bit video. For the first two rules, a `sigma` of 8
/// is the power of noise that changes samples by about 3 steps.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum DfttestRule {
    /// Weakens each frequency by how much of its power is noise: `sigma` is the power of the
    /// noise.
    #[non_exhaustive]
    Wiener {
        /// From 0.01 to 10. Below 1 it removes less, and above more.
        power: f32,
    },
    /// Removes frequencies whose power is below `sigma`, and keeps the others.
    Threshold,
    /// Multiplies all frequencies by `sigma`.
    Multiply,
    /// Multiplies frequencies whose power is within a range by `sigma`.
    #[non_exhaustive]
    MultiplyRange {
        /// The least power, from 0.
        least: f32,
        /// The largest one.
        most: f32,
        /// The factor for all others.
        outside: f32,
    },
    /// Makes frequencies of middling power strong, compared with the others. A frequency of
    /// power `p` is multiplied by `sigma * sqrt(p * most / ((p + least) * (p + most)))`.
    /// That is largest at the root of `least * most`, never quite `sigma`, and falls towards
    /// 0 for weaker and stronger ones.
    #[non_exhaustive]
    Enhance {
        /// Weaker frequencies than this lose strength, from 0.
        least: f32,
        /// Stronger ones than this do.
        most: f32,
    },
}

impl DfttestRule {
    /// [`DfttestRule::Wiener`] with this power.
    #[must_use]
    pub const fn wiener(power: f32) -> Self {
        Self::Wiener { power }
    }

    /// [`DfttestRule::MultiplyRange`] for powers from `least` to `most`, with the factor `outside`
    /// for all others.
    #[must_use]
    pub const fn multiply_range(least: f32, most: f32, outside: f32) -> Self {
        Self::MultiplyRange {
            least,
            most,
            outside,
        }
    }

    /// [`DfttestRule::Enhance`], where powers below `least` and above `most` lose strength.
    #[must_use]
    pub const fn enhance(least: f32, most: f32) -> Self {
        Self::Enhance { least, most }
    }
}

/// The strength for each frequency.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum DfttestSigma {
    /// The same for all.
    Same(f32),
    /// By the distance from a flat and still picture.
    Radial(Vec<DfttestSigmaPoint>),
    /// The product of what these three give, each to the power of 1/3. Without other frames
    /// it is two, and 1/2.
    #[non_exhaustive]
    ByAxis {
        /// Details from left to right.
        horizontal: Vec<DfttestSigmaPoint>,
        /// Details from top to bottom.
        vertical: Vec<DfttestSigmaPoint>,
        /// Changes from frame to frame.
        temporal: Vec<DfttestSigmaPoint>,
    },
}

impl DfttestSigma {
    /// [`DfttestSigma::ByAxis`] with these points from left to right, from top to bottom and from
    /// frame to frame.
    #[must_use]
    pub fn by_axis(
        horizontal: Vec<DfttestSigmaPoint>,
        vertical: Vec<DfttestSigmaPoint>,
        temporal: Vec<DfttestSigmaPoint>,
    ) -> Self {
        Self::ByAxis {
            horizontal,
            vertical,
            temporal,
        }
    }
}

/// The strength at one frequency. Between two points it changes evenly.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct DfttestSigmaPoint {
    /// From 0 for what does not change to 1 for what changes with every sample. A list needs
    /// points at both.
    pub frequency: f32,
    /// The strength there.
    pub sigma: f32,
}

impl DfttestSigmaPoint {
    /// The strength `sigma` at a frequency from 0 to 1.
    #[must_use]
    pub fn new(frequency: f32, sigma: f32) -> Self {
        Self { frequency, sigma }
    }
}

impl Default for DfttestSettings {
    fn default() -> Self {
        Self {
            rule: DfttestRule::wiener(1.0),
            sigma: DfttestSigma::Same(8.0),
            block_size: 16,
            overlap: 12,
            frames: 1,
            window: DfttestWindow::Hann,
            time_window: DfttestWindow::Rectangular,
            keeps_mean: true,
            planes: [true; 3],
        }
    }
}

/// How many blocks may cover a place in a row.
const MAX_COVER: usize = 16;
/// How many points a list may have.
const MAX_POINTS: usize = 1000;

impl DfttestSettings {
    pub(crate) fn check(&self) -> Result<()> {
        let invalid = |argument, reason| Err(Error::invalid_argument(NAME, argument, reason));
        if !(2..=64).contains(&self.block_size) {
            let reason = format!("it is {}, but must be from 2 to 64", self.block_size);
            return invalid("block_size", reason);
        }
        if self.overlap >= self.block_size {
            let reason = format!(
                "it is {}, but must be less than the block size of {}",
                self.overlap, self.block_size
            );
            return invalid("overlap", reason);
        }
        let step = self.block_size - self.overlap;
        if self.overlap > self.block_size / 2 && !self.block_size.is_multiple_of(step) {
            let reason = format!(
                "blocks would start every {step} samples, which does not divide their size of {}",
                self.block_size
            );
            return invalid("overlap", reason);
        }
        if self.block_size.div_ceil(step) > MAX_COVER {
            let reason = format!("more than {MAX_COVER} blocks would cover each place in a row");
            return invalid("overlap", reason);
        }
        if self.frames > 6 {
            let reason = format!("it is {}, but must be from 0 to 6", self.frames);
            return invalid("frames", reason);
        }
        for (argument, window) in [("window", self.window), ("time_window", self.time_window)] {
            if let DfttestWindow::Kaiser { beta } = window
                && !(0.0..=20.0).contains(&beta)
            {
                let reason = format!("beta is {beta}, but must be from 0 to 20");
                return invalid(argument, reason);
            }
        }
        // Weights that add up to nothing cannot tell the mean of a block.
        let weights = window::normalised(&self.window.weights(self.block_size), step);
        if self.keeps_mean && weights.iter().sum::<f64>().abs() < 1e-3 {
            let reason = "its weights add up to 0 with these blocks, so the mean cannot be kept";
            return invalid("window", reason.to_owned());
        }
        if let Err(reason) = self.rule.check() {
            return invalid("rule", reason);
        }
        if let Err(reason) = self.sigma.check() {
            return invalid("sigma", reason);
        }
        Ok(())
    }
}

/// The largest power or strength that makes sense.
const MAX_POWER: f32 = 1e9;

impl DfttestRule {
    fn check(self) -> std::result::Result<(), String> {
        let check_range = |least: f32, most: f32| {
            if (0.0..=MAX_POWER).contains(&least) && (least..=MAX_POWER).contains(&most) {
                Ok(())
            } else {
                Err(format!("{least} to {most} is no range of powers"))
            }
        };
        match self {
            Self::Wiener { power } if !(0.01..=10.0).contains(&power) => {
                Err(format!("its power is {power}, but must be from 0.01 to 10"))
            }
            Self::MultiplyRange { outside, .. } if !(0.0..=MAX_POWER).contains(&outside) => Err(
                format!("the factor outside is {outside}, but must be from 0 to {MAX_POWER}"),
            ),
            Self::MultiplyRange { least, most, .. } | Self::Enhance { least, most } => {
                check_range(least, most)
            }
            _ => Ok(()),
        }
    }
}

impl DfttestSigma {
    fn check(&self) -> std::result::Result<(), String> {
        let check_sigma = |sigma: f32| {
            if (0.0..=MAX_POWER).contains(&sigma) {
                Ok(())
            } else {
                Err(format!("it is {sigma}, but must be from 0 to {MAX_POWER}"))
            }
        };
        let check_points = |points: &[DfttestSigmaPoint]| {
            if points.len() > MAX_POINTS {
                return Err(format!("a list has more than {MAX_POINTS} points"));
            }
            for point in points {
                if !(0.0..=1.0).contains(&point.frequency) {
                    let frequency = point.frequency;
                    return Err(format!("the frequency {frequency} is not from 0 to 1"));
                }
                check_sigma(point.sigma)?;
            }
            let has = |frequency| points.iter().any(|point| point.frequency == frequency);
            if has(0.0) && has(1.0) {
                Ok(())
            } else {
                Err("a list needs points at the frequencies 0 and 1".to_owned())
            }
        };
        match self {
            Self::Same(sigma) => check_sigma(*sigma),
            Self::Radial(points) => check_points(points),
            Self::ByAxis {
                horizontal,
                vertical,
                temporal,
            } => {
                check_points(horizontal)?;
                check_points(vertical)?;
                check_points(temporal)
            }
        }
    }
}

//! What can be set.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Result;

use crate::Rows;

/// How [`eedi3`](crate::DoublingExt::eedi3) fills in rows.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Eedi3Settings {
    /// Which rows to fill in.
    pub rows: Rows,
    /// How much it counts that the samples around fit along a direction, from 0 to 1: `alpha` of
    /// the original. More connects more lines, and makes more mistakes. 0.2 by default.
    pub connects: f32,
    /// How much flat directions cost, from 0 to 1: `beta`. More keeps to steep ones. With
    /// `connects` it is at most 1 together. What is left of 1 counts how much the made sample
    /// differs from those above and below. 0.25 by default.
    pub steepens: f32,
    /// How much it costs to change the direction by one sample, from 0 to 10000: `gamma`. 20 by
    /// default.
    pub straightens: f32,
    /// How many samples on each side count for `connects`, up to 3: `nrad`. 2 by default.
    pub radius: usize,
    /// How many samples to the side a direction may reach, from 1 to 40: `mdis`. More takes more
    /// time and memory. 20 by default.
    pub distance: usize,
    /// How to check the directions that were found. On by default.
    pub check: Option<DirectionCheck>,
    /// What to take where a direction fails the check, or goes straight down: `sclip`. This clip
    /// has the format, size and length of the result, such as that of `nnedi3`. By default the
    /// samples above and below are taken. Without a check it is not used.
    pub guide: Option<Clip>,
}

impl Default for Eedi3Settings {
    fn default() -> Self {
        Self {
            rows: Rows::default(),
            connects: 0.2,
            steepens: 0.25,
            straightens: 20.0,
            radius: 2,
            distance: 20,
            check: Some(DirectionCheck::default()),
            guide: None,
        }
    }
}

/// How a direction is checked against the rows that were made above and below. The more they
/// differ, the more of the guide is mixed in.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct DirectionCheck {
    /// Which of the two sides counts: `vcheck`.
    pub strictness: Strictness,
    /// From which difference to the samples right above and below on only the guide is taken, in
    /// steps of 8-bit video: `vthresh0`. 32 by default.
    pub difference: f32,
    /// The same for how much more the picture changes along the direction than straight down:
    /// `vthresh1`. 64 by default.
    pub change: f32,
    /// Directions that reach less far to the side than this are mixed with the guide:
    /// `vthresh2`. 4 by default.
    pub reach: f32,
}

/// Which of two sides counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Strictness {
    /// The better one, so that most directions stay: 1 in the original.
    Least,
    /// The mean of both: 2.
    Mean,
    /// The worse one: 3.
    Most,
}

impl Default for DirectionCheck {
    fn default() -> Self {
        Self {
            strictness: Strictness::Mean,
            difference: 32.0,
            change: 64.0,
            reach: 4.0,
        }
    }
}

impl Eedi3Settings {
    pub(super) fn check(&self) -> Result<()> {
        let invalid = |argument, reason| {
            Err(Error::InvalidArgument {
                filter: "eedi3",
                argument,
                reason,
            })
        };
        let ranges = [
            ("connects", self.connects, 1.0),
            ("steepens", self.steepens, 1.0),
            ("straightens", self.straightens, 10_000.0),
        ];
        for (argument, value, most) in ranges {
            if !(0.0..=most).contains(&value) {
                return invalid(
                    argument,
                    format!("it is {value}, but must be from 0 to {most}"),
                );
            }
        }
        let sum = self.connects + self.steepens;
        if sum > 1.0 {
            let reason = format!("with connects it is {sum}, but must be at most 1");
            return invalid("steepens", reason);
        }
        if self.radius > 3 {
            let reason = format!("it is {}, but must be at most 3", self.radius);
            return invalid("radius", reason);
        }
        if !(1..=40).contains(&self.distance) {
            let reason = format!("it is {}, but must be from 1 to 40", self.distance);
            return invalid("distance", reason);
        }
        if let Some(check) = &self.check {
            for (name, limit) in [
                ("difference", check.difference),
                ("change", check.change),
                ("reach", check.reach),
            ] {
                if !(limit > 0.0 && limit.is_finite()) {
                    return invalid("check", format!("{name} is {limit}, but must be above 0"));
                }
            }
        }
        Ok(())
    }
}

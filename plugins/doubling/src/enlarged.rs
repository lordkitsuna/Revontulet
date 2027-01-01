//! Enlarging in both directions, without moving the picture.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Result;

use crate::Eedi2Settings;
use crate::FilledRows;
use crate::KeptField;
use crate::Nnedi3Settings;
use crate::SangnomSettings;
use crate::centred;
use crate::eedi2;
use crate::nnedi3;
use crate::sangnom;

/// How [`enlarge`](crate::DoublingExt::enlarge) makes a picture larger.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct EnlargeSettings {
    /// How many times as wide and as high the picture gets: 2, 4 or 8. By default 2.
    pub times: usize,
    /// Which sides get longer.
    pub sides: EnlargeSides,
    /// What makes the new samples. By default `nnedi3` with its default settings.
    pub doubler: Enlarger,
}

/// The sides of a picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum EnlargeSides {
    /// The width and the height.
    #[default]
    Both,
    /// The width alone. Rows are not mixed.
    Width,
    /// The height alone. Columns are not mixed.
    Height,
}

/// What makes new samples. The `rows` in the settings are ignored.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum Enlarger {
    /// As [`nnedi3`](crate::DoublingExt::nnedi3).
    Nnedi3(Nnedi3Settings),
    /// As [`eedi2`](crate::DoublingExt::eedi2).
    Eedi2(Eedi2Settings),
    /// As [`sangnom`](crate::DoublingExt::sangnom).
    Sangnom(SangnomSettings),
}

impl Default for EnlargeSettings {
    fn default() -> Self {
        Self {
            times: 2,
            sides: EnlargeSides::Both,
            doubler: Enlarger::Nnedi3(Nnedi3Settings::default()),
        }
    }
}

impl Enlarger {
    fn doubled(&mut self, clip: Clip, to: FilledRows) -> Result<Clip> {
        match self {
            Self::Nnedi3(settings) => {
                settings.rows = to;
                nnedi3::nnedi3(clip, settings)
            }
            Self::Eedi2(settings) => {
                settings.rows = to;
                eedi2::eedi2(clip, settings)
            }
            Self::Sangnom(settings) => {
                settings.rows = to;
                sangnom::sangnom(clip, settings)
            }
        }
    }
}

pub(crate) fn enlarge(mut clip: Clip, settings: &EnlargeSettings) -> Result<Clip> {
    let times = settings.times;
    if ![2, 4, 8].contains(&times) {
        return Err(Error::invalid_argument(
            "enlarge",
            "times",
            format!("it is {times}, but must be 2, 4 or 8"),
        ));
    }
    let mut method = settings.doubler.clone();
    let ways: &[fn(KeptField) -> FilledRows] = match settings.sides {
        EnlargeSides::Both => &[FilledRows::DoubledWidth, FilledRows::Doubled],
        EnlargeSides::Width => &[FilledRows::DoubledWidth],
        EnlargeSides::Height => &[FilledRows::Doubled],
    };
    for to in ways {
        // The first moves the picture one way, and the others move it back in part. So it is
        // always half a new sample off.
        clip = method.doubled(clip, to(KeptField::Top))?;
        for _ in 1..times.ilog2() {
            clip = method.doubled(clip, to(KeptField::Bottom))?;
        }
    }
    let (across, down) = match settings.sides {
        EnlargeSides::Both => (times, times),
        EnlargeSides::Width => (times, 1),
        EnlargeSides::Height => (1, times),
    };
    Ok(centred::centred(clip, across, down))
}

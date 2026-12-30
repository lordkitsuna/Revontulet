//! Enlarging in both directions, without moving the picture.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Result;

use crate::Eedi2Settings;
use crate::Field;
use crate::Nnedi3Settings;
use crate::Rows;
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
    /// What makes the new samples. By default `nnedi3` with its default settings.
    pub method: Enlarger,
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
            method: Enlarger::Nnedi3(Nnedi3Settings::default()),
        }
    }
}

impl Enlarger {
    fn doubled(&mut self, clip: Clip, to: Rows) -> Result<Clip> {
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
        return Err(Error::InvalidArgument {
            filter: "enlarge",
            argument: "times",
            reason: format!("it is {times}, but must be 2, 4 or 8"),
        });
    }
    let mut method = settings.method.clone();
    for to in [Rows::DoubledWidth, Rows::Doubled] {
        // The first moves the picture one way, and the others move it back in part. So it is
        // always half a new sample off.
        clip = method.doubled(clip, to(Field::Top))?;
        for _ in 1..times.ilog2() {
            clip = method.doubled(clip, to(Field::Bottom))?;
        }
    }
    Ok(centred::centred(clip, times))
}

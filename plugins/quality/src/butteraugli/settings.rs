//! What to choose.

use revontulet_api::Error;
use revontulet_api::Result;

/// What Butteraugli gives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ButteraugliResult {
    /// One number for each frame: a mean of all differences, in which large ones count more.
    /// It is what libjxl calls the 3-norm.
    #[default]
    Mean,
    /// One number for each frame: the largest difference.
    Worst,
    /// The differences themselves, as a grey clip of the same size. They are not limited to 1.
    Map,
}

/// How to compare with Butteraugli.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ButteraugliSettings {
    /// How bright a sample of 1 is on the screen, in cd/m². From 1 to 10000. The default is 80.
    pub white_brightness: f32,
    /// What to show of the differences. By default their mean.
    pub result: ButteraugliResult,
}

impl Default for ButteraugliSettings {
    fn default() -> Self {
        Self {
            white_brightness: 80.0,
            result: ButteraugliResult::default(),
        }
    }
}

impl ButteraugliSettings {
    pub(super) fn check(&self, filter: &'static str) -> Result<()> {
        if (1.0..=10_000.0).contains(&self.white_brightness) {
            return Ok(());
        }
        Err(Error::invalid_argument(
            filter,
            "white_brightness",
            format!(
                "it is {}, but has to be from 1 to 10000",
                self.white_brightness
            ),
        ))
    }
}

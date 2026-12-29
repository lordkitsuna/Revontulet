//! The trait that adds the filters to clips.

use revontulet_api::Clip;
use revontulet_api::Result;

use crate::DebandSettings;
use crate::GrainSettings;
use crate::deband;
use crate::grain;
use crate::grain_mask;

/// Adds the filters of this crate to [`Clip`].
pub trait GrainExt: Sized {
    /// Adds random grain, known as AddGrain. The same settings always give the
    /// same grain.
    ///
    /// # Errors
    /// If a setting is out of its range, or `luma_scaling` is set for RGB.
    fn add_grain(self, settings: &GrainSettings) -> Result<Clip>;

    /// Smooths the steps that gradients have in few bits, known as f3kdb.
    /// Integer formats are dithered, so that no new steps appear. Before a
    /// conversion to fewer bits it does more good than after. When rendering, it
    /// refuses frames known to be interlaced, as their rows belong to two moments.
    ///
    /// # Errors
    /// If a setting is out of its range.
    fn deband(self, settings: &DebandSettings) -> Result<Clip>;

    /// A grey picture of how much grain
    /// [`GrainSettings::luma_scaling`] lets through: white for all of it. Known
    /// as adaptivegrain. `luma_scaling` goes from 0 to 1000.
    ///
    /// # Errors
    /// If `luma_scaling` is out of its range, or the clip is RGB.
    fn grain_mask(self, luma_scaling: f32) -> Result<Clip>;
}

impl GrainExt for Clip {
    fn add_grain(self, settings: &GrainSettings) -> Result<Clip> {
        grain::add_grain(self, settings)
    }

    fn deband(self, settings: &DebandSettings) -> Result<Clip> {
        deband::deband(self, settings)
    }

    fn grain_mask(self, luma_scaling: f32) -> Result<Clip> {
        grain_mask::grain_mask(self, luma_scaling)
    }
}

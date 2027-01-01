//! Keeps others from implementing the trait with the filters, which gets new
//! methods in later versions.

use revontulet_api::Clip;

/// Only what has this can have the filters.
pub trait Sealed {}

impl Sealed for Clip {}

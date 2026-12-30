//! Undoing telecine: finding the fields that belong together. After VFM of vivtc
//! (LGPL-2.1-or-later).

mod candidates;
mod combs;
mod comparison;
mod filter;
mod scene_change;
mod totals;

pub use filter::CombCheck;
pub use filter::FieldMatchSettings;
pub(crate) use filter::match_fields;

//! SSIMULACRA2, by Jon Sneyers.
//!
//! Both pictures are compared at six sizes, in a colour space like that of the eye. For each
//! sample there are three kinds of errors: another structure, edges that the original does not
//! have, and lost edges. Means of them are weighed and added up.

mod errors;
mod measure;
mod shaders;
mod weights;

pub(crate) use measure::ssimulacra2;

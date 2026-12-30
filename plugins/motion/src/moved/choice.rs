//! Finding how things move at a moment between two frames.
//!
//! The motion is known for the blocks of both frames, but not for those of a moment in between,
//! which things pass on their way. So each block of that moment tries the vectors of the blocks
//! around it, from both frames. It takes the one along which both frames are most alike. Then
//! blocks try the vectors of their neighbours, a few times over, so that they agree with each
//! other.

mod candidates;
mod chooser;
mod shaders;

pub(super) use candidates::Choice;
pub(super) use candidates::Vectors;
pub(super) use candidates::Way;
pub(super) use chooser::Chooser;

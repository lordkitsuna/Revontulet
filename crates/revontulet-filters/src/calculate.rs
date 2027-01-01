//! Making samples by a formula.
//!
//! A formula is a tree of operations. It becomes a list of steps, of which equal ones are made
//! once. The GPU runs the list as a shader. The CPU makes each step for a few samples of a row
//! at once, which the compiler can turn into instructions for many numbers.

mod calculated;
mod condition;
mod formula;
mod operation;
mod plane_program;
mod program;
mod read;
mod scale;
mod shader;

pub(crate) use calculated::Kind;
pub(crate) use calculated::Parts;
pub(crate) use calculated::apply;
pub(crate) use calculated::calculate;
pub use condition::Condition;
pub use formula::Formula;
pub use formula::PlaneFormulas;
pub use read::SampleRead;
pub(crate) use scale::Scale;

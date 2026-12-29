//! Private engine: scheduler, cache and memory budget.
//!
//! [`Output`] renders a clip on several threads. docs/decisions/0005 explains
//! how.

#![forbid(unsafe_code)]

mod cache;
pub mod filter_call;
mod graph;
mod output;
mod scheduler;
mod sync;

pub use graph::Graph;
pub use output::Output;

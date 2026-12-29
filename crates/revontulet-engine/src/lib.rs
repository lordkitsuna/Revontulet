//! Private engine: scheduler, cache and memory budget.
//!
//! [`Output`] renders a clip on several threads. docs/decisions/0005 explains
//! how. GPU filters run through `gpu` (docs/decisions/0015).

#![forbid(unsafe_code)]

mod cache;
pub mod filter_call;
mod gpu;
mod graph;
mod main_memory_output;
mod output;
mod scheduler;
mod sync;

pub use graph::Graph;
pub use output::Output;

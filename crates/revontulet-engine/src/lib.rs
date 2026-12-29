//! Private engine: scheduler, cache and memory budget.
//!
//! So far it holds only the guarded calls into filters.

#![forbid(unsafe_code)]

pub mod filter_call;
pub mod graph;

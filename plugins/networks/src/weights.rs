//! Files with the trained numbers of a network.
//!
//! PyTorch saves them as a small program that puts tables together. Its own reader runs that
//! program, which can then do anything. The one here only knows the few steps that such tables
//! need, and refuses all others. Files of ONNX hold plain tables, and say how to use them.

mod archive;
mod error;
mod file;
pub(crate) mod onnx;
mod pickle;
mod saved;
mod tensor;

pub use file::NetworkWeights;
pub(crate) use file::read;
pub(crate) use tensor::Tensor;

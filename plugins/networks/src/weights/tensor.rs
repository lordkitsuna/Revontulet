//! A table of numbers.

/// Numbers in rows of rows. The last side of `shape` changes fastest.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Tensor {
    pub shape: Vec<usize>,
    pub numbers: Vec<f32>,
}

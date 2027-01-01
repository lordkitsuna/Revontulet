//! `Program`: a list of operations.

use std::sync::Arc;

use super::attention::Attention;
use super::attention::Normalize;
use super::layer::Bend;
use super::layer::FOUR;
use super::layer::Layer;

/// How many batches of how many planes a picture has. All of them lie one after the other, so that
/// two batches of three planes are six planes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Form {
    pub batches: usize,
    pub channels: usize,
}

impl Form {
    pub(crate) fn planes(self) -> usize {
        self.batches * self.channels
    }

    pub(crate) fn fours(self) -> usize {
        self.planes().div_ceil(FOUR)
    }
}

/// One operation. Pictures are known by their numbers: 0 is what the network gets, and operation
/// `n` makes `n + 1`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Operation {
    Layer(Layer),
    Bend {
        source: usize,
        bend: Bend,
    },
    Combine(Combine),
    /// The planes of several pictures, one after the other.
    Join(Vec<usize>),
    /// Some planes of a picture, beginning with this one.
    Take {
        source: usize,
        first: usize,
    },
    /// Less than a picture, or more: so many samples are left out on the left and above, and on the
    /// right and below.
    Cut {
        source: usize,
        before: [usize; 2],
        behind: [usize; 2],
    },
    Pad {
        source: usize,
        before: [usize; 2],
        behind: [usize; 2],
        padding: Padding,
    },
    /// The mean of each plane, which makes a picture of one sample.
    Mean {
        source: usize,
    },
    Resize {
        source: usize,
        resize: Resize,
    },
    /// Blocks of samples become planes, or planes blocks.
    Rearrange {
        source: usize,
        rearrange: Rearrange,
    },
    /// Each sample is fetched from where two planes of `places` say.
    Warp {
        source: usize,
        places: usize,
        warp: Warp,
    },
    Attend(Attention),
    Normalize(Normalize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Combine {
    pub sign: Sign,
    pub left: Operand,
    pub right: Operand,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Sign {
    Plus,
    Minus,
    Times,
    Over,
    Smaller,
    Larger,
}

/// What is combined. One plane or one sample is used for all of the other side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Operand {
    Picture(usize),
    Number(f32),
    /// A number for each plane. They begin here, counted in fours.
    PerPlane(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Padding {
    /// The picture goes on as in a mirror that stands on the last sample.
    Mirror,
    /// The last sample repeats.
    Repeat,
    Constant(f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Resize {
    /// How many samples one becomes, across and down.
    pub scale: [f64; 2],
    pub between: Between,
    pub places: Places,
}

/// What is between the samples of the source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Between {
    /// The one before it.
    Before,
    /// The nearest, and of two the first.
    Nearest,
    /// A straight line.
    Line,
}

/// Where the samples of the result are in the source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Places {
    /// The corners of both pictures are in the same places.
    Corners,
    /// The middles of the first samples are.
    Starts,
    /// The middles of the first and of the last samples are.
    Ends,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Rearrange {
    /// The sides of a block.
    pub block: usize,
    pub is_into_planes: bool,
    /// Whether the planes of a block are neighbours. Otherwise all planes for its first sample
    /// come first.
    pub is_block_first: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Warp {
    /// Whether -1 and 1 are the middles of the first and the last sample, not the edges.
    pub is_to_middles: bool,
    /// Whether there are zeros beyond the edges. Otherwise the last sample repeats.
    pub has_zeros: bool,
}

impl Operation {
    /// The pictures that it reads.
    pub(crate) fn sources(&self) -> Vec<usize> {
        match self {
            Self::Layer(layer) => [Some(layer.source), layer.added_before, layer.added_after]
                .into_iter()
                .flatten()
                .collect(),
            Self::Bend { source, .. }
            | Self::Take { source, .. }
            | Self::Cut { source, .. }
            | Self::Pad { source, .. }
            | Self::Mean { source }
            | Self::Resize { source, .. }
            | Self::Rearrange { source, .. } => vec![*source],
            Self::Combine(combine) => [combine.left, combine.right]
                .into_iter()
                .filter_map(|operand| match operand {
                    Operand::Picture(source) => Some(source),
                    Operand::Number(_) | Operand::PerPlane(_) => None,
                })
                .collect(),
            Self::Join(sources) => sources.clone(),
            Self::Warp { source, places, .. } => vec![*source, *places],
            Self::Attend(Attention {
                queries,
                keys,
                values,
                ..
            }) => vec![queries.source, keys.source, values.source],
            Self::Normalize(normalize) => vec![normalize.source],
        }
    }
}

/// A whole network.
#[derive(Clone, Debug)]
pub(crate) struct Program {
    pub operations: Vec<Operation>,
    /// Of each picture.
    pub forms: Vec<Form>,
    /// The number of the picture that is the result.
    pub result: usize,
    pub numbers: Arc<[f32]>,
    /// The sides of what it gets have to be multiples of this, even if its operations take others.
    pub multiple: usize,
}

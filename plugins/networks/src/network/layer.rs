//! `Network`: what it does to pictures, and how it takes them.

use super::operation::Program;
use super::sizes::Fit;
use super::window::Window;

/// Numbers are kept in fours, as the GPU reads them fastest that way.
pub(crate) const FOUR: usize = 4;

/// How the samples of a layer's result lie to those that it reads. Beyond the edges are zeros.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    /// Each comes from those in the window.
    Gather(Window),
    /// Each sample of the source is spread over the window, whose stride is that in the result.
    Spread(Window),
}

impl Kind {
    /// Each comes from the 3x3 around it.
    pub(crate) const AROUND: Self = Self::Gather(Window::square(3, 1, 1));
    /// Each comes from 2x2 of its own, so there are half as many each way.
    pub(crate) const HALVE: Self = Self::Gather(Window::square(2, 2, 0));
    /// Each makes 2x2.
    pub(crate) const DOUBLE: Self = Self::Spread(Window::square(2, 2, 0));

    pub(crate) fn window(self) -> Window {
        match self {
            Self::Gather(window) | Self::Spread(window) => window,
        }
    }

    /// Whether each comes from 3x3 that lie together, for which there is a faster way.
    pub(crate) fn is_around(self) -> bool {
        matches!(self, Self::Gather(window) if window.sides == [3; 2] && window.stride == [1; 2])
    }
}

/// What happens to each result of a layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Bend {
    /// Nothing.
    Straight,
    /// Results below 0 become 0 (ReLU).
    Limited,
    /// Results far below 0 become nearly 0, without a corner: `x / (1 + exp(-x))` (SiLU).
    Smooth,
    /// Results below 0 are multiplied by this (leaky ReLU).
    Leaking(f32),
    /// The same with a number for each plane. They begin here, counted in fours (PReLU).
    Slopes(usize),
    /// Results become shares between 0 and 1: `1 / (1 + exp(-x))` (the sigmoid).
    Share,
    /// Results are held between these two.
    Within(f32, f32),
}

/// One step of a network. Pictures have many planes here, in groups of four, and are known by
/// their numbers: 0 is what the network gets, and layer `n` makes `n + 1`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Layer {
    pub kind: Kind,
    /// Groups of planes in the picture that it reads, and in the one that it makes.
    pub fours_in: usize,
    pub fours_out: usize,
    pub source: usize,
    /// A picture to add to the source first.
    pub added_before: Option<usize>,
    /// A picture to add to the result.
    pub added_after: Option<usize>,
    pub bend: Bend,
    /// Where its biases begin, one for each plane of the result, counted in fours.
    pub biases: Option<usize>,
    /// Where its weights begin, counted in fours. For each group of the result, each tap, each
    /// group of the source and each plane of that there are four, one for each plane of the
    /// result's group.
    pub weights: usize,
}

/// How a network takes pictures.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Packing {
    /// A plane for each of the picture, and then one for the strength.
    Whole,
    /// Four planes for each of the picture, which hold every second sample of every second row,
    /// and then one for the strength.
    Quarters,
}

#[derive(Debug)]
pub(crate) struct Network {
    /// How many planes the picture has: 1 or 3.
    pub planes: usize,
    pub packing: Packing,
    /// How the planes of the last layer make the picture. There is none for the strength.
    pub made_as: Packing,
    /// Whether the result is held between black and white.
    pub is_held: bool,
    pub fit: Fit,
    pub program: Program,
}

impl Layer {
    /// The size of its result for a source of `size`. `None` if there would be none.
    pub(crate) fn size(&self, size: [usize; 2]) -> Option<[usize; 2]> {
        match self.kind {
            Kind::Gather(window) => window.places(size),
            Kind::Spread(window) => window.covered(size),
        }
    }
}

impl Packing {
    /// How many samples of the picture, each way, go into one of a plane.
    pub(crate) fn scale(self) -> usize {
        match self {
            Self::Whole => 1,
            Self::Quarters => 2,
        }
    }

    /// How many groups of planes the network gets for `planes` of the picture.
    pub(crate) fn fours(self, planes: usize) -> usize {
        self.strength_plane(planes) / FOUR + 1
    }

    /// The plane that holds the strength.
    pub(crate) fn strength_plane(self, planes: usize) -> usize {
        planes * self.scale() * self.scale()
    }
}

impl Network {
    /// How many samples it makes of one, each way.
    pub(crate) fn enlarges(&self) -> usize {
        self.fit.enlarges
    }

    /// The size of each picture between the operations, for a part of the frame of `size`. `None`
    /// if it does not take that.
    pub(crate) fn sizes(&self, size: [usize; 2]) -> Option<Vec<[usize; 2]>> {
        let scale = self.packing.scale();
        let sizes = self.program.sizes(size.map(|side| side / scale)).ok()?;
        let made = sizes[self.program.result].map(|side| side * self.made_as.scale());
        (made == size.map(|side| side * self.enlarges())).then_some(sizes)
    }
}

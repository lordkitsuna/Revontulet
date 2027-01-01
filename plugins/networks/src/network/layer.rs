//! `Network`: a list of layers.

/// Numbers are kept in fours, as the GPU reads them fastest that way.
pub(crate) const FOUR: usize = 4;

/// How the samples of a layer's result lie to those that it reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    /// Each comes from the 3x3 around it. There are zeros beyond the edges.
    Around,
    /// Each comes from 2x2 of its own, so there are half as many each way.
    Halve,
    /// Each makes 2x2.
    Double,
}

impl Kind {
    /// How many samples of the picture before a sample is made from.
    pub(crate) fn taps(self) -> usize {
        match self {
            Self::Around => 9,
            Self::Halve | Self::Double => 4,
        }
    }
}

/// What happens to each result of a layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Bend {
    /// Nothing.
    Straight,
    /// Results below 0 become 0 (ReLU).
    Limited,
    /// Results far below 0 become nearly 0, without a corner: `x / (1 + exp(-x))` (SiLU).
    Smooth,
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
    pub layers: Vec<Layer>,
    pub numbers: Vec<f32>,
    /// Sides of pictures have to be multiples of this.
    pub step: usize,
    /// How far the network looks: what is farther from a sample hardly changes it.
    pub reach: usize,
}

impl Layer {
    /// The size of its result.
    pub(crate) fn size(&self, [width, height]: [usize; 2]) -> [usize; 2] {
        match self.kind {
            Kind::Around => [width, height],
            Kind::Halve => [width / 2, height / 2],
            Kind::Double => [width * 2, height * 2],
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
        self.made_as.scale() / self.packing.scale()
    }

    /// The size of each picture between the layers, for a part of the frame of `size`.
    pub(crate) fn sizes(&self, size: [usize; 2]) -> Vec<[usize; 2]> {
        let mut sizes = vec![size.map(|side| side / self.packing.scale())];
        for layer in &self.layers {
            sizes.push(layer.size(sizes[layer.source]));
        }
        sizes
    }

    /// The groups of planes that each of these pictures has.
    pub(crate) fn fours(&self) -> Vec<usize> {
        let first = self.packing.fours(self.planes);
        let made = self.layers.iter().map(|layer| layer.fours_out);
        [first].into_iter().chain(made).collect()
    }
}

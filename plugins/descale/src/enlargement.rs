//! How an enlargement made each sample.

use crate::kernel::DescaleKernel;

/// What the enlargement took for samples beyond the edges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum DescaleEdges {
    /// The picture in reverse, as most scalers do.
    #[default]
    Mirrored,
    /// The last sample again.
    Repeated,
    /// Black, so that the enlargement gets darker there. Integer YUV and grey do
    /// not allow it, as 0 is not black there: convert them to floats first.
    Black,
}

/// An enlargement in one direction.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Enlargement {
    pub kernel: DescaleKernel,
    pub edges: DescaleEdges,
    /// Samples before it.
    pub small: usize,
    /// Samples after it.
    pub large: usize,
    /// Which part of the small picture was enlarged, in samples.
    pub start: f64,
    pub length: f64,
}

impl Enlargement {
    /// Which small samples made a large one, and what each counted. None comes
    /// twice.
    pub(crate) fn sources(&self, large: usize) -> Vec<(usize, f64)> {
        let support = self.kernel.support();
        let place = (large as f64 + 0.5) * self.length / self.large as f64 + self.start;
        // The middle of the first sample in reach.
        let first = (place - support as f64 + 0.5).ceil() - 0.5;
        let near = (0..2 * support).map(|step| first + step as f64);
        let near: Vec<(f64, f64)> = near
            .map(|middle| (middle, self.kernel.weight(middle - place)))
            .collect();
        let total: f64 = near.iter().map(|(_, weight)| weight).sum();
        let mut sources: Vec<(usize, f64)> = Vec::with_capacity(near.len());
        for (middle, weight) in near {
            let Some(source) = self.inside(middle) else {
                continue;
            };
            match sources.iter_mut().find(|(known, _)| *known == source) {
                Some((_, sum)) => *sum += weight / total,
                None => sources.push((source, weight / total)),
            }
        }
        sources
    }

    /// The sample whose middle is there, or that stands in for it.
    fn inside(&self, middle: f64) -> Option<usize> {
        let end = self.small as f64;
        let last = end - 0.5;
        let middle = match self.edges {
            _ if (0.0..end).contains(&middle) => middle,
            DescaleEdges::Black => return None,
            DescaleEdges::Repeated => middle,
            DescaleEdges::Mirrored if middle < 0.0 => -middle,
            DescaleEdges::Mirrored => 2.0 * end - middle,
        };
        Some(middle.clamp(0.5, last) as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_come_from_their_neighbours() {
        let mut enlargement = Enlargement {
            kernel: DescaleKernel::Bilinear,
            edges: DescaleEdges::Black,
            small: 4,
            large: 8,
            start: 0.0,
            length: 4.0,
        };
        assert_eq!(enlargement.sources(3), [(1, 0.75), (2, 0.25)]);
        assert_eq!(enlargement.sources(0), [(0, 0.75)]);
        enlargement.edges = DescaleEdges::Mirrored;
        assert_eq!(enlargement.sources(0), [(0, 1.0)]);
        assert_eq!(enlargement.sources(7), [(3, 1.0)]);
    }
}

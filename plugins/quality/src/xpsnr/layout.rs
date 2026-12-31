//! How the pictures are cut into blocks, and what is measured of each.

use revontulet_api::ClipInfo;
use revontulet_api::PlaneSize;
use revontulet_api::Rational;

/// Pictures with more samples than this are looked at in half the size for details and motion. It
/// is a bit more than 1080p.
const LARGE: usize = 2048 * 1152;
const SAMPLES_IN_4K: f64 = 3840.0 * 2160.0;
/// From this many frames per second on, the change of the change counts, not the change itself.
const FAST: i64 = 32;

/// What is measured of a block of brightness.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Measured {
    /// The sum of squared errors of a plane.
    Errors(usize),
    /// How much there is of fine details in the original.
    Details,
    /// How much the original changes over time.
    Motion,
}

#[derive(Clone, Debug)]
pub(super) struct Layout {
    pub info: ClipInfo,
    /// The planes' sizes.
    pub planes: Vec<PlaneSize>,
    /// Blocks in a row, and rows of them.
    pub columns: usize,
    pub rows: usize,
    /// The sides of a block, in samples of each plane.
    pub blocks: Vec<PlaneSize>,
    /// False for pictures that are so small that blocks would have no meaning. There is one block
    /// then, and it is the plain PSNR.
    pub is_weighed: bool,
    pub is_large: bool,
    pub is_fast: bool,
}

impl Layout {
    pub(super) fn new(info: &ClipInfo, frame_rate: Option<Rational>) -> Self {
        let count = info.plane_count();
        let planes: Vec<PlaneSize> = (0..count)
            .map(|plane| info.plane_size(plane).expect("the plane exists"))
            .collect();
        let side = (32.0 * share_of_4k(info).sqrt() + 0.5) as usize * 4;
        let is_weighed = side > 0;
        let side = if is_weighed {
            side
        } else {
            info.width.max(info.height)
        };
        let blocks = planes
            .iter()
            .map(|size| {
                let mut block = *size;
                block.width = side * size.width / info.width;
                block.height = side * size.height / info.height;
                block
            })
            .collect();
        Self {
            planes,
            columns: info.width.div_ceil(side),
            rows: info.height.div_ceil(side),
            blocks,
            is_weighed,
            is_large: info.width * info.height > LARGE,
            is_fast: is_fast(frame_rate),
            info: info.clone(),
        }
    }

    /// What is measured, in the order in which it is kept.
    pub(super) fn measured(&self) -> Vec<Measured> {
        let mut measured = vec![Measured::Errors(0), Measured::Details, Measured::Motion];
        measured.extend((1..self.planes.len()).map(Measured::Errors));
        measured
    }

    /// How many samples at an edge of the picture have no neighbours to compare with.
    pub(super) fn margin(&self) -> usize {
        if self.is_large { 2 } else { 1 }
    }
}

fn is_fast(frame_rate: Option<Rational>) -> bool {
    let rate = frame_rate.and_then(Rational::reduced);
    rate.is_some_and(|rate| rate.numerator / rate.denominator >= FAST)
}

pub(super) fn share_of_4k(info: &ClipInfo) -> f64 {
    (info.width * info.height) as f64 / SAMPLES_IN_4K
}

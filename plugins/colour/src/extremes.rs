//! The darkest and the brightest sample of a picture.

use revontulet_api::PlaneSize;

use crate::near::Near;
use crate::step_filter::Rule;

/// Columns and rows that [`Extreme`] looks at for each sample.
pub(crate) const BLOCK: usize = 8;

/// The lowest or highest sample of each block. Repeated, that of the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Extreme {
    Lowest,
    Highest,
}

/// How large the picture of blocks is.
pub(crate) fn blocks(size: PlaneSize) -> PlaneSize {
    let mut blocks = size;
    blocks.width = size.width.div_ceil(BLOCK);
    blocks.height = size.height.div_ceil(BLOCK);
    blocks
}

impl Rule for Extreme {
    fn made(&self, near: &Near<'_>) -> f32 {
        let size = near.sources[0].size;
        let (left, top) = (near.x * BLOCK, near.y * BLOCK);
        let mut extreme: Option<f32> = None;
        for y in top..size.height.min(top + BLOCK) {
            let row = &near.sources[0].samples[y * size.width..][..size.width];
            for &sample in &row[left..size.width.min(left + BLOCK)] {
                extreme = Some(extreme.map_or(sample, |known| match self {
                    Self::Lowest => known.min(sample),
                    Self::Highest => known.max(sample),
                }));
            }
        }
        extreme.expect("every block has a sample")
    }

    fn text(&self) -> String {
        let choice = match self {
            Self::Lowest => "min",
            Self::Highest => "max",
        };
        // Samples beyond the edges repeat the last one, which changes nothing.
        format!(
            "
fn pixel(at: vec2<i32>) -> f32 {{
    var extreme = source0(at * {BLOCK});
    for (var y = 0; y < {BLOCK}; y++) {{
        for (var x = 0; x < {BLOCK}; x++) {{
            extreme = {choice}(extreme, source0(at * {BLOCK} + vec2(x, y)));
        }}
    }}
    return extreme;
}}
"
        )
    }
}

//! Starting from motion that is known already, for blocks of another size.

use revontulet_api::Frame;
use revontulet_api::GpuShader;
use revontulet_api::Result;

use super::finder::Grid;
use super::finder::Vector;
use crate::blocks::Blocks;
use crate::motion::NOTHING_THERE;

/// Finds a known vector for each new block to start from: that of the block whose middle is
/// nearest, in whole samples.
pub(super) struct Known {
    /// Those that the vectors are known for.
    from: Blocks,
    /// Those that are looked for.
    to: Blocks,
    pub shader: GpuShader,
}

/// What was known, as the search needs it.
pub(super) struct Start<'known> {
    pub grid: Grid<'known>,
    pub is_other_scene: bool,
}

impl Known {
    pub(super) fn new(from: &Blocks, to: &Blocks) -> Self {
        Self {
            shader: shader(from, to),
            from: from.clone(),
            to: to.clone(),
        }
    }

    /// How many vectors there are across and down.
    pub(super) fn size(&self) -> [usize; 2] {
        [self.to.across, self.to.down]
    }

    /// The nearest block with a known vector, along one side.
    fn nearest(&self, block: usize, count: usize) -> usize {
        let place = 2 * self.to.step * block + self.to.size + self.from.step;
        let nearest = place.saturating_sub(self.from.size) / (2 * self.from.step);
        nearest.min(count - 1)
    }

    pub(super) fn start(&self, vectors: &Frame) -> Result<Start<'_>> {
        let plane = |plane| -> Result<Vec<f32>> {
            Ok(vectors.rows::<f32>(plane)?.flatten().copied().collect())
        };
        let (right, down, differences) = (plane(0)?, plane(1)?, plane(2)?);
        let mut found = Vec::with_capacity(self.to.across * self.to.down);
        for row in 0..self.to.down {
            let row = self.nearest(row, self.from.down) * self.from.across;
            for column in 0..self.to.across {
                let at = row + self.nearest(column, self.from.across);
                // From quarters of a sample.
                let [x, y] = [right[at], down[at]].map(|way| (way * 0.25 + 0.5).floor() as i32);
                found.push(Vector::known(x, y));
            }
        }
        Ok(Start {
            grid: Grid {
                blocks: &self.to,
                vectors: found,
            },
            is_other_scene: differences[0] >= NOTHING_THERE,
        })
    }
}

/// As `Known::start`. The third number says whether there is another scene.
fn shader(from: &Blocks, to: &Blocks) -> GpuShader {
    let text = format!(
        "
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let place = {way} * at + {middle};
    let block = max(place, vec2(0)) / {step};
    let way = vec2(right(block), down(block));
    let is_other_scene = difference(vec2(0, 0)) >= {NOTHING_THERE:?};
    return vec4(floor(way * 0.25 + 0.5), select(0.0, 1.0, is_other_scene), 0.0);
}}
",
        way = 2 * to.step,
        middle = (to.size + from.step) as i32 - from.size as i32,
        step = 2 * from.step,
    );
    GpuShader::new(text)
        .source("right")
        .source("down")
        .source("difference")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Motion;

    #[test]
    fn the_nearest_block_is_the_one_with_the_nearest_middle() {
        for (from, to) in [
            ((16, 8), (8, 4)),
            ((8, 4), (16, 8)),
            ((8, 4), (8, 4)),
            ((32, 0), (4, 2)),
            ((16, 6), (8, 0)),
        ] {
            let blocks = |(size, overlap)| Blocks::new(size, overlap, 200, 200);
            let known = Known::new(&blocks(from), &blocks(to));
            for block in 0..known.to.across {
                let middle = 2 * known.to.step * block + known.to.size;
                let distance =
                    |other: usize| (2 * known.from.step * other + known.from.size).abs_diff(middle);
                let found = known.nearest(block, known.from.across);
                let least = (0..known.from.across).map(distance).min();
                assert_eq!(Some(distance(found)), least, "{from:?}, {to:?}, {block}");
                if from == to {
                    assert_eq!(found, block);
                }
            }
        }
    }

    #[test]
    fn each_block_starts_with_the_vector_of_its_nearest_one() {
        for size in [[64, 160], [160, 64]] {
            let blocks = |block, overlap| Blocks::new(block, overlap, size[0], size[1]);
            // The vectors tell the column and the row, in samples.
            let motion = Motion::painted(blocks(32, 0), size, 1, |_, at| match at.plane {
                0 => 4.0 * at.x as f32,
                1 => 4.0 * at.y as f32,
                _ => 0.0,
            });
            let field = motion.field(1, "test").expect("it is known");
            let vectors = revontulet_testkit::render_frame(&field.vectors, 0);
            let known = Known::new(&motion.blocks, &blocks(8, 0));
            let start = known.start(&vectors.expect("it renders")).expect("floats");
            assert!(!start.is_other_scene);
            for (at, vector) in start.grid.vectors.iter().enumerate() {
                let [column, row] = [at % known.to.across, at / known.to.across];
                assert_eq!([vector.x, vector.y], [column as i32 / 4, row as i32 / 4]);
            }
        }
    }
}

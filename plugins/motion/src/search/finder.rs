//! The search on the CPU.

use revontulet_api::ClipInfo;
use revontulet_api::PlaneLayout;

use super::known::Start;
use super::levels;
use super::levels::Colours;
use super::levels::Level;
use super::levels::Plan;
use super::levels::REACH;
use super::settings::MotionSearchSettings;
use crate::blocks;
use crate::blocks::Blocks;
use crate::motion::NOTHING_THERE;

/// The eight places around one, row by row.
const AROUND: [(i32, i32); 8] = [
    (-1, -1),
    (0, -1),
    (1, -1),
    (-1, 0),
    (1, 0),
    (-1, 1),
    (0, 1),
    (1, 1),
];

/// The squared distance from the expected vector counts up to here, in quarters of a sample:
/// almost three samples. Things that move on their own are farther off, and all the same.
pub(super) const FARTHEST: i32 = 128;

/// How far a block moves, and the sum of the differences there.
#[derive(Clone, Copy, Default)]
pub(super) struct Vector {
    pub x: i32,
    pub y: i32,
    difference: i32,
    /// Whether all vectors next to it have been tried, and none was better.
    is_settled: bool,
}

impl Vector {
    /// Without its difference.
    pub(super) fn known(x: i32, y: i32) -> Self {
        Self {
            x,
            y,
            ..Self::default()
        }
    }
}

/// The planes of the output.
pub(super) struct Found {
    pub right: Vec<f32>,
    pub down: Vec<f32>,
    pub differences: Vec<f32>,
}

impl Found {
    pub(super) fn nothing(output: &ClipInfo) -> Self {
        let count = output.width * output.height;
        Self {
            right: vec![0.0; count],
            down: vec![0.0; count],
            differences: vec![NOTHING_THERE; count],
        }
    }
}

pub(super) struct Finder<'plan> {
    settings: &'plan MotionSearchSettings,
    plan: &'plan Plan,
    /// How many samples a block has in all planes.
    samples: usize,
}

/// The vectors of one size, a unit being one sample of it.
pub(super) struct Grid<'plan> {
    pub blocks: &'plan Blocks,
    pub vectors: Vec<Vector>,
}

impl Grid<'_> {
    /// Beyond the edges the last block repeats.
    fn at(&self, column: isize, row: isize) -> Vector {
        let column = column.clamp(0, self.blocks.across as isize - 1) as usize;
        let row = row.clamp(0, self.blocks.down as isize - 1) as usize;
        self.vectors[row * self.blocks.across + column]
    }
}

/// The search for one block.
struct Block<'level> {
    current: &'level Level,
    size: usize,
    /// Its place in the picture.
    x: i32,
    y: i32,
    /// How far it should move by what is known before, or from the smaller picture.
    expected: (i32, i32),
    /// How many units one sample has: 1 or 4.
    unit: i32,
    /// The cost of a squared distance of a quarter of a sample, times 64.
    smoothness: i32,
    best: Vector,
    least: i32,
}

impl Block<'_> {
    /// What a vector costs besides the difference.
    fn price(&self, x: i32, y: i32) -> i32 {
        // In quarters of a sample.
        let scale = 4 / self.unit;
        let far = FARTHEST;
        let x = ((x - self.expected.0) * scale).clamp(-far, far);
        let y = ((y - self.expected.1) * scale).clamp(-far, far);
        ((x * x + y * y).min(far) * self.smoothness) >> 6
    }

    /// Starts with a vector whose difference is known.
    fn begin(&mut self, vector: Vector) {
        self.best = vector;
        self.least = vector.difference + self.price(vector.x, vector.y);
    }

    /// Takes a vector if it costs less. `difference` gets the place in the other picture, and
    /// may stop adding up at the number it gets last.
    fn consider(&mut self, (x, y): (i32, i32), difference: impl Fn(&Self, i32, i32, i32) -> i32) {
        // At most one block beyond the edges.
        let (size, unit) = (self.size as i32, self.unit);
        let (width, height) = (self.current.width as i32, self.current.height as i32);
        let x = x.clamp((-size - self.x) * unit, (width - self.x) * unit);
        let y = y.clamp((-size - self.y) * unit, (height - self.y) * unit);
        // The best one again cannot cost less.
        if self.least < i32::MAX && (x, y) == (self.best.x, self.best.y) {
            return;
        }
        let price = self.price(x, y);
        let most = self.least - price;
        if most <= 0 {
            return;
        }
        let difference = difference(self, self.x * unit + x, self.y * unit + y, most);
        if difference < most {
            self.best = Vector {
                x,
                y,
                difference,
                is_settled: false,
            };
            self.least = difference + price;
        }
    }

    /// The sum of the differences from a place in a picture of the same size.
    fn difference(&self, other: &Level, x: i32, y: i32, most: i32) -> i32 {
        let mut sum = 0;
        for row in 0..self.size as isize {
            let own = (self.x as isize, self.y as isize + row);
            let other_place = (x as isize, y as isize + row);
            let parts = self.current.part(own.0, own.1, self.size);
            let others = other.part(other_place.0, other_place.1, self.size);
            sum += if let (Some(parts), Some(others)) = (parts, others) {
                let pairs = parts.iter().zip(others);
                pairs.map(|(&a, &b)| i32::from(a.abs_diff(b))).sum::<i32>()
            } else {
                let pair = |right| {
                    let own = self.current.at(own.0 + right, own.1);
                    (own - other.at(other_place.0 + right, other_place.1)).abs()
                };
                (0..self.size as isize).map(pair).sum()
            };
            if sum >= most {
                break;
            }
        }
        sum
    }

    /// The same for a place in quarters of a sample, in the doubled picture.
    fn fine_difference(&self, doubled: &Level, x: i32, y: i32, most: i32) -> i32 {
        let (odd_x, odd_y) = ((x & 1) as isize, (y & 1) as isize);
        let (x, y) = ((x >> 1) as isize, (y >> 1) as isize);
        let mut sum = 0;
        for row in 0..self.size as isize {
            for column in 0..self.size as isize {
                let (right, down) = (x + 2 * column, y + 2 * row);
                let four = doubled.at(right, down)
                    + doubled.at(right + odd_x, down)
                    + doubled.at(right, down + odd_y)
                    + doubled.at(right + odd_x, down + odd_y);
                let own = self
                    .current
                    .at(self.x as isize + column, self.y as isize + row);
                sum += (own - ((four + 2) >> 2)).abs();
            }
            if sum >= most {
                break;
            }
        }
        sum
    }
}

impl<'plan> Finder<'plan> {
    pub(super) fn new(
        settings: &'plan MotionSearchSettings,
        plan: &'plan Plan,
        layout: PlaneLayout,
    ) -> Self {
        Self {
            settings,
            plan,
            samples: samples(settings, layout),
        }
    }

    /// Both have all sizes, from the largest to the smallest. `start` is what is known already.
    pub(super) fn find(
        &self,
        current: &[Level],
        other: &[Level],
        colours: &[Colours; 2],
        start: Option<Start<'plan>>,
    ) -> Found {
        let is_other_scene = start.as_ref().is_some_and(|start| start.is_other_scene);
        let mut coarse = start.map(|start| start.grid);
        let growth = self.plan.growth;
        for (number, size) in self.plan.levels.iter().enumerate().rev() {
            let (current, other) = (&current[number], &other[number]);
            let whole = |block: &Block<'_>, x, y, most| block.difference(other, x, y, most);
            let mut grid = self.blocks(current, &size.blocks, coarse.as_ref(), 1, |block, at| {
                let first = block.expected;
                block.least = i32::MAX;
                block.consider(first, whole);
                block.consider((0, 0), whole);
                if let Some(coarse) = &coarse {
                    for (right, down) in AROUND {
                        let near = coarse.at(
                            at.0 / growth as isize + right as isize,
                            at.1 / growth as isize + down as isize,
                        );
                        block.consider((growth * near.x, growth * near.y), whole);
                    }
                } else {
                    for y in -REACH..=REACH {
                        for x in -REACH..=REACH {
                            block.consider((x, y), whole);
                        }
                    }
                }
            });
            for _ in 0..levels::rounds(number) {
                grid = self.blocks(current, &size.blocks, coarse.as_ref(), 1, |block, at| {
                    block.begin(grid.at(at.0, at.1));
                    for (right, down) in AROUND {
                        let near = grid.at(at.0 + right as isize, at.1 + down as isize);
                        block.consider((near.x, near.y), whole);
                    }
                    let Vector {
                        x, y, is_settled, ..
                    } = block.best;
                    if is_settled {
                        return;
                    }
                    for (right, down) in AROUND {
                        block.consider((x + right, y + down), whole);
                    }
                    block.best.is_settled = (x, y) == (block.best.x, block.best.y);
                });
            }
            coarse = Some(if number == 0 {
                self.finer(current, other, coarse.as_ref(), grid)
            } else {
                grid
            });
        }
        let mut grid = coarse.expect("there is at least one size");
        let blocks = grid.blocks;
        for (at, vector) in grid.vectors.iter_mut().enumerate() {
            let (column, row) = (at % blocks.across, at / blocks.across);
            let corner = [column, row].map(|at| (at * blocks.step) as i32);
            let place = [4 * corner[0] + vector.x, 4 * corner[1] + vector.y];
            vector.difference += colours[0].difference(&colours[1], blocks.size, corner, place);
        }
        self.finished(&grid, is_other_scene)
    }

    /// Turns vectors into quarters of a sample.
    fn finer(
        &self,
        current: &Level,
        other: &Level,
        coarse: Option<&Grid<'_>>,
        mut grid: Grid<'plan>,
    ) -> Grid<'plan> {
        for vector in &mut grid.vectors {
            vector.x *= 4;
            vector.y *= 4;
        }
        let steps = self.settings.precision.steps();
        if steps.is_empty() {
            return grid;
        }
        let doubled = other.doubled();
        let fine = |block: &Block<'_>, x, y, most| block.fine_difference(&doubled, x, y, most);
        for step in steps {
            grid = self.blocks(current, grid.blocks, coarse, 4, |block, at| {
                let start = grid.at(at.0, at.1);
                block.begin(start);
                for (right, down) in AROUND {
                    block.consider((start.x + step * right, start.y + step * down), fine);
                }
            });
        }
        grid
    }

    /// Searches for each block. `search` gets its column and row.
    fn blocks(
        &self,
        current: &Level,
        blocks: &'plan Blocks,
        coarse: Option<&Grid<'_>>,
        unit: i32,
        search: impl Fn(&mut Block<'_>, (isize, isize)),
    ) -> Grid<'plan> {
        let mut vectors = Vec::with_capacity(blocks.across * blocks.down);
        let area = (blocks.size * blocks.size) as i32;
        let growth = self.plan.growth;
        for row in 0..blocks.down {
            for column in 0..blocks.across {
                let at = (column as isize, row as isize);
                let expected = coarse.map_or((0, 0), |coarse| {
                    let vector = coarse.at(at.0 / growth as isize, at.1 / growth as isize);
                    (unit * growth * vector.x, unit * growth * vector.y)
                });
                let mut block = Block {
                    current,
                    size: blocks.size,
                    x: (column * blocks.step) as i32,
                    y: (row * blocks.step) as i32,
                    expected,
                    unit,
                    smoothness: i32::from(self.settings.smoothness) * area,
                    best: Vector::default(),
                    least: i32::MAX,
                };
                search(&mut block, at);
                vectors.push(block.best);
            }
        }
        Grid { blocks, vectors }
    }

    /// `is_other_scene` counts all blocks as changed.
    fn finished(&self, grid: &Grid<'_>, is_other_scene: bool) -> Found {
        let limit = scene_limit(self.settings, self.samples);
        let scale = scale(self.samples);
        let is_changed = |vector: &&Vector| is_other_scene || vector.difference > limit;
        let changed = grid.vectors.iter().filter(is_changed).count();
        let count = grid.vectors.len();
        let is_other_scene = changed as f32 > self.settings.scene_share * count as f32;
        let difference = |vector: &Vector| {
            if is_other_scene {
                NOTHING_THERE
            } else {
                vector.difference as f32 * scale
            }
        };
        Found {
            right: grid.vectors.iter().map(|vector| vector.x as f32).collect(),
            down: grid.vectors.iter().map(|vector| vector.y as f32).collect(),
            differences: grid.vectors.iter().map(difference).collect(),
        }
    }
}

/// How many samples a block has in all planes together.
pub(super) fn samples(settings: &MotionSearchSettings, layout: PlaneLayout) -> usize {
    let planes = 0..layout.plane_count();
    let ratios = planes.map(|plane| blocks::ratios(layout, plane));
    let area = settings.block_size * settings.block_size;
    ratios.map(|[across, down]| area / (across * down)).sum()
}

/// Turns differences of blocks with so many samples into those of 64, in steps of 8-bit video.
/// Both the CPU and the GPU multiply by it, so that they round the same way.
pub(super) fn scale(samples: usize) -> f32 {
    4.0 / samples as f32
}

/// [`MotionSearchSettings::scene_difference`] for a whole block of so many samples, in 12 bits.
pub(super) fn scene_limit(settings: &MotionSearchSettings, samples: usize) -> i32 {
    i32::from(settings.scene_difference) * samples as i32 / 4
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 8 by 8 samples, which should move by 10 to the right and 4 up.
    fn block(current: &Level, unit: i32, smoothness: i32) -> Block<'_> {
        Block {
            current,
            size: 8,
            x: 0,
            y: 0,
            expected: (10 * unit, -4 * unit),
            unit,
            smoothness: smoothness * 64,
            best: Vector::default(),
            least: i32::MAX,
        }
    }

    #[test]
    fn being_one_sample_off_costs_the_smoothness() {
        let current = Level::grey(16, 16);
        // Differences are in 12 bits, so 16 steps of 8-bit video are 256.
        assert_eq!(block(&current, 1, 16).price(11, -4), 256);
        assert_eq!(block(&current, 4, 16).price(44, -16), 256);
        assert_eq!(block(&current, 4, 16).price(41, -17), 32);
        assert_eq!(block(&current, 1, 16).price(10, -4), 0);
        // Up to 128 / 16 times as much.
        assert_eq!(block(&current, 1, 16).price(-900, 700), 8 * 256);
        assert_eq!(block(&current, 1, 0).price(-900, 700), 0);
    }
}

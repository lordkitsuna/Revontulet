//! Bringing out contrast tile by tile: CLAHE, contrast limited adaptive histogram equalization, by
//! Karel Zuiderveld. After vszip (MIT, Julek), which follows OpenCV.
//!
//! A shader makes one sample at a time. So counting how often each level occurs takes two steps:
//! first in each row of a tile, then over its rows.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::FrameProperties;
use revontulet_api::PlaneLayout;
use revontulet_api::PlaneSize;
use revontulet_api::Result;

use crate::levels::Levels;
use crate::near::Near;
use crate::near::Samples;
use crate::step_filter;
use crate::step_filter::Parts;
use crate::step_filter::Rule;
use crate::step_filter::Source;
use crate::step_filter::Step;
use crate::step_filter::Target;

const NAME: &str = "clahe";

/// The most levels of brightness that are told apart when counting. In between, the curve is
/// straight. Limited range has only 220, as many as 8-bit video: with more, some would stay empty,
/// and an even slope would come out uneven.
const LEVELS: usize = 256;
const LAST_OF_LIMITED: f32 = 219.0;
/// Tiles in each direction. With more, the counts would not fit into one picture on every GPU.
const MAX_TILES: usize = 16;
const MAX_LIMIT: f32 = 256.0;

/// How `clahe` works.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct ClaheSettings {
    /// How far contrast may grow where many samples of a tile are nearly the same, such as in the
    /// sky, from 1 to 256. That is about how many times it grows at most. 7 by default. The higher,
    /// the more noise shows.
    ///
    /// Even areas get brighter with it: with 7, a black frame becomes 8 steps of 8-bit video, and
    /// with 256, white. At 1, contrast hardly grows, but dark pictures still get brighter.
    pub limit: f32,
    /// How many tiles there are in a row, from 1 to 16. 3 by default. More tiles bring out smaller
    /// things. A tile should have some thousand samples: with a few, the result means little.
    pub columns: usize,
    /// How many rows of tiles there are, from 1 to 16. 3 by default.
    pub rows: usize,
}

impl Default for ClaheSettings {
    fn default() -> Self {
        Self {
            limit: 7.0,
            columns: 3,
            rows: 3,
        }
    }
}

/// How a plane is cut into tiles. A rest at the right and at the bottom is not counted.
#[derive(Clone, Copy, Debug)]
struct Tiles {
    columns: usize,
    rows: usize,
    width: usize,
    height: usize,
}

/// What makes levels from samples: the number of black, how many levels there are for each number
/// above it, and the last level, which is white.
fn scale(levels: Levels, properties: &FrameProperties) -> Result<[f32; 3]> {
    let levels = levels.of(NAME, properties)?;
    let last = if levels.is_limited {
        LAST_OF_LIMITED
    } else {
        (LEVELS - 1) as f32
    };
    Ok([levels.black, last / (levels.white - levels.black), last])
}

fn level_of(sample: f32, numbers: &[f32]) -> f32 {
    let level = (sample - numbers[0]) * numbers[1];
    // What is no number becomes black.
    if level > 0.0 {
        level.min(numbers[2])
    } else {
        0.0
    }
}

const LEVEL_TEXT: &str = "
fn level_of(sample: f32) -> f32 {
    let level = (sample - number0()) * number1();
    if level > 0.0 { return min(level, number2()); }
    return 0.0;
}
";

/// Makes the nearest whole level from each sample.
struct Levelled {
    levels: Levels,
}

/// Counts the levels in one row of samples of each tile. The levels of the first tile are the first
/// 256 columns of the result, then come those of the next.
struct CountedInRows {
    tiles: Tiles,
}

/// Adds up the rows of each tile.
struct Counted {
    tiles: Tiles,
}

/// Makes the curve of each tile from its counts: what share of the samples is at most as bright, with
/// counts held to a limit. What is cut off goes to all levels alike.
struct Curves {
    /// The largest count, as a multiple of the mean one.
    limit: f32,
    levels: Levels,
    /// Samples in a tile.
    count: f32,
}

/// Sends samples through the curves of the four tiles whose middles are nearest.
struct Curved {
    tiles: Tiles,
    levels: Levels,
}

pub(crate) fn clahe(clip: Clip, settings: &ClaheSettings) -> Result<Clip> {
    let invalid = |argument, reason| {
        Err(Error::InvalidArgument {
            filter: NAME,
            argument,
            reason,
        })
    };
    if !(1.0..=MAX_LIMIT).contains(&settings.limit) {
        let reason = format!(
            "it is {}, but must be from 1 to {MAX_LIMIT}",
            settings.limit
        );
        return invalid("limit", reason);
    }
    let info = clip.info().clone();
    for (argument, count, samples) in [
        ("columns", settings.columns, info.width),
        ("rows", settings.rows, info.height),
    ] {
        let most = samples.min(MAX_TILES);
        if !(1..=most).contains(&count) {
            let reason = format!("it is {count}, but must be from 1 to {most} for this clip");
            return invalid(argument, reason);
        }
    }
    let tiles = Tiles {
        columns: settings.columns,
        rows: settings.rows,
        width: info.width / settings.columns,
        height: info.height / settings.rows,
    };
    let levels = Levels::new(&info);
    let count = (tiles.width * tiles.height) as f32;
    let mut parts = Parts {
        name: NAME,
        output: info,
        relabel: |_| {},
        // Fields may be counted together.
        refuses_interlaced: false,
        scratch: Vec::new(),
        steps: Vec::new(),
    };
    let planes = match parts.output.layout {
        PlaneLayout::Rgb => 3,
        _ => 1,
    };
    let full = parts.output.plane_size(0).expect("every clip has a plane");
    let mut in_rows = full;
    (in_rows.width, in_rows.height) = (LEVELS * tiles.columns, tiles.height * tiles.rows);
    let mut small = in_rows;
    small.height = tiles.rows;
    // All planes can use the same pictures one after the other.
    parts.scratch = vec![full, in_rows, small, small];
    for plane in 0..planes {
        let mut add = |rule: Box<dyn Rule>, sources: Vec<Source>, target: Target| {
            parts.steps.push(Step {
                rule,
                sources,
                target,
            });
        };
        let levelled = Box::new(Levelled { levels });
        add(levelled, vec![Source::Plane(plane)], Target::Scratch(0));
        let counted = Box::new(CountedInRows { tiles });
        add(counted, vec![Source::Scratch(0)], Target::Scratch(1));
        let counted = Box::new(Counted { tiles });
        add(counted, vec![Source::Scratch(1)], Target::Scratch(2));
        let limit = settings.limit;
        let curves = Box::new(Curves {
            limit,
            levels,
            count,
        });
        add(curves, vec![Source::Scratch(2)], Target::Scratch(3));
        let curved = Box::new(Curved { tiles, levels });
        let sources = vec![Source::Plane(plane), Source::Scratch(3)];
        add(curved, sources, Target::Plane(plane));
    }
    Ok(step_filter::apply(clip, parts))
}

impl Rule for Levelled {
    fn made(&self, near: &Near<'_>) -> f32 {
        (level_of(near.at(0, 0, 0), near.numbers) + 0.5).floor()
    }

    fn number_count(&self) -> usize {
        3
    }

    fn numbers(&self, properties: &FrameProperties) -> Result<Vec<f32>> {
        Ok(scale(self.levels, properties)?.to_vec())
    }

    fn text(&self) -> String {
        format!(
            "{LEVEL_TEXT}
fn pixel(at: vec2<i32>) -> f32 {{
    return floor(level_of(source0(at)) + 0.5);
}}
"
        )
    }
}

impl CountedInRows {
    /// All counts of one row.
    fn row(&self, near: &Near<'_>) -> Vec<f32> {
        let Samples { samples, size } = near.sources[0];
        let row = &samples[near.y * size.width..][..size.width];
        let mut counts = vec![0.0; LEVELS * self.tiles.columns];
        let tiles = row.chunks_exact(self.tiles.width);
        for (tile, counts) in tiles.zip(counts.as_chunks_mut::<LEVELS>().0) {
            for &level in tile {
                counts[level as usize] += 1.0;
            }
        }
        counts
    }
}

impl Rule for CountedInRows {
    fn made(&self, near: &Near<'_>) -> f32 {
        self.row(near)[near.x]
    }

    fn make(&self, near: &mut Near<'_>, size: PlaneSize) -> Samples {
        let mut samples = Vec::with_capacity(size.width * size.height);
        for y in 0..size.height {
            near.y = y;
            samples.extend(self.row(near));
        }
        Samples { samples, size }
    }

    fn text(&self) -> String {
        format!(
            "
fn pixel(at: vec2<i32>) -> f32 {{
    let wanted = f32(at.x % {LEVELS});
    let first = at.x / {LEVELS} * {width};
    var count = 0.0;
    for (var x = first; x < first + {width}; x++) {{
        if source0(vec2(x, at.y)) == wanted {{ count += 1.0; }}
    }}
    return count;
}}
",
            width = self.tiles.width,
        )
    }
}

impl Rule for Counted {
    fn made(&self, near: &Near<'_>) -> f32 {
        let Samples { samples, size } = near.sources[0];
        let first = near.y * self.tiles.height * size.width + near.x;
        let rows = samples[first..].iter().step_by(size.width);
        rows.take(self.tiles.height).sum()
    }

    fn text(&self) -> String {
        format!(
            "
fn pixel(at: vec2<i32>) -> f32 {{
    let first = at.y * {height};
    var sum = 0.0;
    for (var y = first; y < first + {height}; y++) {{ sum += source0(vec2(at.x, y)); }}
    return sum;
}}
",
            height = self.tiles.height,
        )
    }
}

impl Rule for Curves {
    fn made(&self, near: &Near<'_>) -> f32 {
        let [last, limit] = [near.numbers[0], near.numbers[1]];
        let level = near.x % LEVELS;
        let first = near.x - level;
        let (mut below, mut cut) = (0.0, 0.0);
        for other in 0..LEVELS {
            let count = near.sample(0, (first + other).cast_signed(), near.y.cast_signed());
            cut += (count - limit).max(0.0);
            if other <= level {
                below += count.min(limit);
            }
        }
        (below + cut * (level + 1) as f32 / (last + 1.0)) / self.count * last
    }

    fn number_count(&self) -> usize {
        2
    }

    /// The last level and the largest count.
    fn numbers(&self, properties: &FrameProperties) -> Result<Vec<f32>> {
        let [_, _, last] = scale(self.levels, properties)?;
        let limit = (self.limit * self.count / (last + 1.0)).floor().max(1.0);
        Ok(vec![last, limit])
    }

    fn text(&self) -> String {
        format!(
            "
fn pixel(at: vec2<i32>) -> f32 {{
    let level = at.x % {LEVELS};
    let first = at.x - level;
    var below = 0.0;
    var cut = 0.0;
    for (var other = 0; other < {LEVELS}; other++) {{
        let count = source0(vec2(first + other, at.y));
        cut += max(count - number1(), 0.0);
        if other <= level {{ below += min(count, number1()); }}
    }}
    return (below + cut * f32(level + 1) / (number0() + 1.0)) / {:?} * number0();
}}
",
            self.count,
        )
    }
}

impl Rule for Curved {
    fn made(&self, near: &Near<'_>) -> f32 {
        let level = level_of(near.at(0, 0, 0), near.numbers);
        let (lower, part) = (level.floor(), level.fract());
        let curve = |column: f32, row: f32| {
            let column = column.clamp(0.0, (self.tiles.columns - 1) as f32);
            let row = row.clamp(0.0, (self.tiles.rows - 1) as f32) as isize;
            let first = column as isize * LEVELS as isize;
            let at = |level: f32| near.sample(1, first + level.min(near.numbers[2]) as isize, row);
            at(lower) * (1.0 - part) + at(lower + 1.0) * part
        };
        let across = near.x as f32 / self.tiles.width as f32 - 0.5;
        let down = near.y as f32 / self.tiles.height as f32 - 0.5;
        let (column, row) = (across.floor(), down.floor());
        let (right, below) = (across - column, down - row);
        let upper = curve(column, row) * (1.0 - right) + curve(column + 1.0, row) * right;
        let lower_row = row + 1.0;
        let lower =
            curve(column, lower_row) * (1.0 - right) + curve(column + 1.0, lower_row) * right;
        near.numbers[0] + (upper * (1.0 - below) + lower * below) / near.numbers[1]
    }

    fn number_count(&self) -> usize {
        3
    }

    fn numbers(&self, properties: &FrameProperties) -> Result<Vec<f32>> {
        Ok(scale(self.levels, properties)?.to_vec())
    }

    fn text(&self) -> String {
        format!(
            "{LEVEL_TEXT}
fn curve(tile: vec2<i32>, level: f32) -> f32 {{
    let held = clamp(tile, vec2(0), vec2({}, {}));
    let first = held.x * {LEVELS};
    let lower = i32(floor(level));
    let upper = min(lower + 1, i32(number2()));
    let a = source1(vec2(first + lower, held.y));
    let b = source1(vec2(first + upper, held.y));
    return mix(a, b, fract(level));
}}

fn pixel(at: vec2<i32>) -> f32 {{
    let level = level_of(source0(at));
    let place = vec2<f32>(at) / vec2({:?}, {:?}) - 0.5;
    let tile = vec2<i32>(floor(place));
    let part = place - floor(place);
    let upper = mix(curve(tile, level), curve(tile + vec2(1, 0), level), part.x);
    let lower = mix(curve(tile + vec2(0, 1), level), curve(tile + 1, level), part.x);
    return number0() + mix(upper, lower, part.y) / number1();
}}
",
            self.tiles.columns - 1,
            self.tiles.rows - 1,
            self.tiles.width as f32,
            self.tiles.height as f32,
        )
    }
}

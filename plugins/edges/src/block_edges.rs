//! The deblocking filter of H.264 on the edges between blocks of 4x4 samples,
//! after Deblock by Manao, Fizick and HolyWu (GPL-2.0-or-later).
//!
//! The original goes from block to block and filters the top edge of each, then
//! the left one. So a sample may depend on those before it. But of the samples
//! that an edge changes, the second one after it does not depend on the third
//! one before it. That ends every chain after two edges, and the steps here give
//! the same result for all samples at once.

use revontulet_api::PlaneSize;

use crate::near::Near;
use crate::step_filter::Rule;

/// Columns and rows of a block.
pub(crate) const BLOCK: usize = 4;

/// How strong the filter is, in numbers of the sample format.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Strength {
    /// Edges with a difference of this or more stay.
    pub alpha: f32,
    /// Sides with a difference of this or more are not smooth.
    pub beta: f32,
    /// The most that samples change, without smooth sides.
    pub limit: f32,
    /// What each smooth side adds to that.
    pub side_limit: f32,
    /// The largest sample, for integers.
    pub most: Option<f32>,
}

/// Three samples before an edge and three after it, from one side to the other.
type Line = [f32; 6];

impl Strength {
    /// Rounds half steps up, if samples are integers.
    fn rounded_up(&self, value: f32) -> f32 {
        if self.most.is_some() {
            (value + 0.5).floor()
        } else {
            value
        }
    }

    fn rounded_down(&self, value: f32) -> f32 {
        if self.most.is_some() {
            value.floor()
        } else {
            value
        }
    }

    /// Filters across an edge.
    fn filtered(&self, line: Line) -> Line {
        let [p2, p1, p0, q0, q1, q2] = line;
        let differ = |one: f32, other: f32, limit: f32| (one - other).abs() >= limit;
        if differ(p0, q0, self.alpha) || differ(p1, p0, self.beta) || differ(q0, q1, self.beta) {
            return line;
        }
        let is_smooth_before = !differ(p2, p0, self.beta);
        let is_smooth_after = !differ(q2, q0, self.beta);
        let mut limit = self.limit;
        for is_smooth in [is_smooth_before, is_smooth_after] {
            if is_smooth {
                limit += self.side_limit;
            }
        }
        let middle = self.rounded_up(0.5 * (p0 + q0));
        let change = self.rounded_up(0.125 * ((q0 - p0) * 4.0 + p1 - q1));
        let change = change.max(-limit).min(limit);
        let outer = |outside: f32, sample: f32| {
            let change = self.rounded_down(0.5 * (outside + middle - 2.0 * sample));
            sample + change.max(-self.limit).min(self.limit)
        };
        let in_range = |value: f32| match self.most {
            Some(most) => value.max(0.0).min(most),
            None => value,
        };
        [
            p2,
            if is_smooth_before { outer(p2, p1) } else { p1 },
            in_range(p0 + change),
            in_range(q0 - change),
            if is_smooth_after { outer(q2, q1) } else { q1 },
            q2,
        ]
    }

    /// WGSL for `filtered(p2, p1, p0, q0, q1, q2)`, which gives the four middle
    /// samples.
    fn text(&self) -> String {
        let (up, down, range) = match self.most {
            Some(most) => (
                "floor(value + 0.5)",
                "floor(value)",
                format!("clamp(value, 0.0, {most:?})"),
            ),
            None => ("value", "value", "value".to_owned()),
        };
        format!(
            "
const ALPHA = {:?};
const BETA = {:?};
const LIMIT = {:?};
const SIDE_LIMIT = {:?};

fn rounded_up(value: f32) -> f32 {{ return {up}; }}
fn rounded_down(value: f32) -> f32 {{ return {down}; }}
fn in_range(value: f32) -> f32 {{ return {range}; }}

fn outer(outside: f32, sample: f32, middle: f32) -> f32 {{
    let change = rounded_down(0.5 * (outside + middle - 2.0 * sample));
    return sample + clamp(change, -LIMIT, LIMIT);
}}

fn filtered(p2: f32, p1: f32, p0: f32, q0: f32, q1: f32, q2: f32) -> vec4<f32> {{
    if abs(p0 - q0) >= ALPHA || abs(p1 - p0) >= BETA || abs(q0 - q1) >= BETA {{
        return vec4(p1, p0, q0, q1);
    }}
    let is_smooth_before = abs(p2 - p0) < BETA;
    let is_smooth_after = abs(q2 - q0) < BETA;
    var limit = LIMIT;
    if is_smooth_before {{ limit += SIDE_LIMIT; }}
    if is_smooth_after {{ limit += SIDE_LIMIT; }}
    let middle = rounded_up(0.5 * (p0 + q0));
    let change = clamp(rounded_up(0.125 * ((q0 - p0) * 4.0 + p1 - q1)), -limit, limit);
    return vec4(
        select(p1, outer(p2, p1, middle), is_smooth_before),
        in_range(p0 + change),
        in_range(q0 - change),
        select(q1, outer(q2, q1, middle), is_smooth_after),
    );
}}
",
            self.alpha, self.beta, self.limit, self.side_limit
        )
    }
}

/// Fills the last blocks of a picture whose size is no multiple of [`BLOCK`]: the
/// last samples come again, in reverse. The other steps need that.
pub(crate) struct Padded(pub PlaneSize);

impl Rule for Padded {
    fn made(&self, near: &Near<'_>) -> f32 {
        let mirrored = |place: usize, length: usize| {
            if place < length {
                place.cast_signed()
            } else {
                // Below 0 in tiny pictures, where the first sample repeats.
                (2 * length).cast_signed() - 1 - place.cast_signed()
            }
        };
        let x = mirrored(near.x, self.0.width);
        near.sample(0, x, mirrored(near.y, self.0.height))
    }

    fn text(&self) -> String {
        format!(
            "
fn pixel(at: vec2<i32>) -> f32 {{
    let size = vec2({}, {});
    return source0(select(2 * size - 1 - at, at, at < size));
}}
",
            self.0.width, self.0.height
        )
    }
}

/// Filters the edges between columns, in all rows of source 0. The result only
/// counts for rows that no edge between rows changes before that.
pub(crate) struct ColumnEdges(pub Strength);

impl Rule for ColumnEdges {
    fn made(&self, near: &Near<'_>) -> f32 {
        let size = near.sources[0].size;
        let (x, y) = (near.x.cast_signed(), near.y.cast_signed());
        let block = BLOCK.cast_signed();
        // The nearest edge, whose number in the line `x` has.
        let edge = (x + 2) / block * block;
        if edge == 0 || edge >= size.width.cast_signed() {
            return near.at(0, 0, 0);
        }
        let mut line = [0.0; 6];
        for (step, sample) in (-3..).zip(&mut line) {
            *sample = near.sample(0, edge + step, y);
        }
        if edge > block {
            // The edge before this one has changed the first sample.
            let mut before = [0.0; 6];
            for (step, sample) in (-3..).zip(&mut before) {
                *sample = near.sample(0, edge - block + step, y);
            }
            line[0] = self.0.filtered(before)[4];
        }
        self.0.filtered(line)[(x - edge + 3).cast_unsigned()]
    }

    fn text(&self) -> String {
        format!(
            "{}
fn line(y: i32, x: i32) -> f32 {{ return source0(vec2(x, y)); }}

fn pixel(at: vec2<i32>) -> f32 {{
    let edge = (at.x + 2) / {BLOCK} * {BLOCK};
    if edge == 0 || edge >= source0_size().x {{ return source0(at); }}
    let y = at.y;
    let p1 = line(y, edge - 2);
    var p2 = line(y, edge - 3);
    if edge > {BLOCK} {{
        let before = edge - {BLOCK};
        p2 = filtered(
            line(y, before - 3), line(y, before - 2), line(y, before - 1),
            line(y, before), p2, p1,
        ).w;
    }}
    let made = filtered(
        p2, p1, line(y, edge - 1),
        line(y, edge), line(y, edge + 1), line(y, edge + 2),
    );
    return made[at.x - edge + 2];
}}
",
            self.0.text()
        )
    }
}

/// Which rows [`RowEdges`] makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RowPart {
    /// The second row after each edge, which needs no third row before it.
    Second,
    /// All that change, once the third row before the edge is done.
    All,
}

/// Filters the edges between rows. Source 0 is the input, source 1 the input
/// after [`ColumnEdges`]. For [`RowPart::All`], source 2 has the rows that
/// [`RowPart::Second`] made, after [`ColumnEdges`].
pub(crate) struct RowEdges {
    pub strength: Strength,
    pub part: RowPart,
}

impl Rule for RowEdges {
    fn made(&self, near: &Near<'_>) -> f32 {
        let size = near.sources[0].size;
        let (x, y) = (near.x.cast_signed(), near.y.cast_signed());
        let block = BLOCK.cast_signed();
        let edge = (y + 2) / block * block;
        let has_edge = edge > 0 && edge < size.height.cast_signed();
        let is_before = y < edge;
        if !has_edge {
            // Before an edge the columns are done, after it they are not.
            return near.at(usize::from(is_before), 0, 0);
        }
        let after = |step: isize| near.sample(0, x, edge + step);
        let third = match self.part {
            RowPart::Second => 0.0,
            RowPart::All => near.sample(2, x, edge - 3),
        };
        let line = [
            third,
            near.sample(1, x, edge - 2),
            near.sample(1, x, edge - 1),
            after(0),
            after(1),
            after(2),
        ];
        self.strength.filtered(line)[(y - edge + 3).cast_unsigned()]
    }

    fn text(&self) -> String {
        let third = match self.part {
            RowPart::Second => "0.0".to_owned(),
            RowPart::All => "source2(vec2(at.x, edge - 3))".to_owned(),
        };
        format!(
            "{}
fn after(x: i32, y: i32) -> f32 {{ return source0(vec2(x, y)); }}

fn pixel(at: vec2<i32>) -> f32 {{
    let edge = (at.y + 2) / {BLOCK} * {BLOCK};
    if edge == 0 || edge >= source0_size().y {{
        if at.y < edge {{ return source1(at); }}
        return source0(at);
    }}
    let made = filtered(
        {third}, source1(vec2(at.x, edge - 2)), source1(vec2(at.x, edge - 1)),
        after(at.x, edge), after(at.x, edge + 1), after(at.x, edge + 2),
    );
    return made[at.y - edge + 2];
}}
",
            self.strength.text()
        )
    }
}

/// Puts the rows together: the two before an edge between rows come from source 0,
/// as they were filtered there last. The two after it come from source 1, where
/// the edges between columns came last.
pub(crate) struct Joined;

impl Rule for Joined {
    fn made(&self, near: &Near<'_>) -> f32 {
        near.at(usize::from(near.y % BLOCK < 2), 0, 0)
    }

    fn text(&self) -> String {
        format!(
            "
fn pixel(at: vec2<i32>) -> f32 {{
    if at.y % {BLOCK} < 2 {{ return source1(at); }}
    return source0(at);
}}
"
        )
    }
}

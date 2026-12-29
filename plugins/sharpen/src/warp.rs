//! Moving samples towards edges.

use crate::near::Near;
use crate::step_filter::Rule;

/// Parts of a sample that a move is counted in.
const PARTS: f32 = 128.0;

/// Reads each sample from further away from the nearest edge, which makes edges
/// thinner. Source 0 is the picture, source 1 the edge mask.
pub(crate) struct Warp {
    pub depth: f32,
    /// Turns numbers of the sample format into steps of 8-bit video.
    pub scale: f32,
    pub is_integer: bool,
}

/// Where to read in one direction.
struct Place {
    first: isize,
    /// The share of the sample after that, from 0 to 1.
    second_share: f32,
}

impl Warp {
    /// How far to move for a slope in the mask, in [`PARTS`].
    fn distance(&self, slope: f32) -> f32 {
        if self.is_integer {
            ((slope * self.scale).floor() * self.depth * 0.5).floor()
        } else {
            slope * self.scale * self.depth * 0.5
        }
    }

    fn mix(&self, one: f32, other: f32, other_share: f32) -> f32 {
        let mixed = one * (1.0 - other_share) + other * other_share;
        if self.is_integer {
            (mixed + 0.5).floor()
        } else {
            mixed
        }
    }
}

fn place(at: usize, distance: f32) -> Place {
    let whole = (distance / PARTS).floor();
    Place {
        first: at.cast_signed() + whole as isize,
        second_share: distance / PARTS - whole,
    }
}

impl Rule for Warp {
    fn made(&self, near: &Near<'_>) -> f32 {
        let size = near.sources[0].size;
        let across = self.distance(near.at(1, -1, 0) - near.at(1, 1, 0));
        let down = self.distance(near.at(1, 0, -1) - near.at(1, 0, 1));
        // Vertically the last place is just before the last row, as in the
        // original.
        let least = near.y as f32 * -PARTS;
        let most = (size.height - near.y) as f32 * PARTS - PARTS - 1.0;
        let down = place(near.y, down.max(least).min(most));
        let mut across = place(near.x, across);
        if across.first < 0 || across.first >= size.width.cast_signed() - 1 {
            across.second_share = 0.0;
        }
        let first = across.first.clamp(0, size.width.cast_signed() - 1);
        let row = |y: isize| {
            let (one, other) = (near.sample(0, first, y), near.sample(0, first + 1, y));
            self.mix(one, other, across.second_share)
        };
        self.mix(row(down.first), row(down.first + 1), down.second_share)
    }

    fn text(&self) -> String {
        let (distance, mix) = if self.is_integer {
            (
                format!(
                    "floor(floor(slope * {:?}) * {:?})",
                    self.scale,
                    self.depth * 0.5
                ),
                "floor(mixed + 0.5)",
            )
        } else {
            (
                format!("slope * {:?} * {:?}", self.scale, self.depth * 0.5),
                "mixed",
            )
        };
        format!(
            "
const PARTS = {PARTS:?};
// Multiplying by it is exact, while a division may not be.
const ONE_PART = {:?};

fn distance_for(slope: f32) -> f32 {{ return {distance}; }}

fn mix_two(one: f32, other: f32, other_share: f32) -> f32 {{
    let mixed = one * (1.0 - other_share) + other * other_share;
    return {mix};
}}

fn pixel(at: vec2<i32>) -> f32 {{
    let last = source0_size() - 1;
    let across = distance_for(source1(at - vec2(1, 0)) - source1(at + vec2(1, 0))) * ONE_PART;
    let least = f32(at.y) * -PARTS;
    let most = f32(last.y - at.y) * PARTS - 1.0;
    let slope = source1(at - vec2(0, 1)) - source1(at + vec2(0, 1));
    let down = min(max(distance_for(slope), least), most) * ONE_PART;
    let whole = floor(vec2(across, down));
    var shares = vec2(across, down) - whole;
    var first = at + vec2<i32>(whole);
    if first.x < 0 || first.x >= last.x {{ shares.x = 0.0; }}
    first.x = clamp(first.x, 0, last.x);
    let upper = mix_two(source0(first), source0(first + vec2(1, 0)), shares.x);
    let lower = mix_two(source0(first + vec2(0, 1)), source0(first + vec2(1, 1)), shares.x);
    return mix_two(upper, lower, shares.y);
}}
",
            1.0 / PARTS
        )
    }
}

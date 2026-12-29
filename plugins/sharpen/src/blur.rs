//! Blurring the edge mask, in one direction at a time.

use crate::edge_mask;
use crate::near::Near;
use crate::step_filter::Rule;

/// The direction of a blur.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Along {
    Rows,
    Columns,
}

/// Reaches six samples to each side, made of means of two. Near an edge it takes
/// all from the other side.
pub(crate) struct WideBlur {
    pub along: Along,
    pub is_integer: bool,
}

/// Reaches two samples to each side.
pub(crate) struct NarrowBlur {
    pub along: Along,
    pub is_integer: bool,
}

/// How far [`WideBlur`] reaches.
const REACH: usize = 6;

impl Along {
    fn read(self, near: &Near<'_>, step: isize) -> f32 {
        match self {
            Self::Rows => near.at(0, step, 0),
            Self::Columns => near.at(0, 0, step),
        }
    }

    /// WGSL for `along(at, step)` and, for the place and length in this
    /// direction, `place(at)` and `side_length()`.
    fn text(self) -> String {
        let (axis, step) = match self {
            Self::Rows => ("x", "vec2(step, 0)"),
            Self::Columns => ("y", "vec2(0, step)"),
        };
        format!(
            "
fn along(at: vec2<i32>, step: i32) -> f32 {{ return source0(at + {step}); }}
fn place(at: vec2<i32>) -> i32 {{ return at.{axis}; }}
fn side_length() -> i32 {{ return source0_size().{axis}; }}
"
        )
    }
}

impl Rule for WideBlur {
    fn made(&self, near: &Near<'_>) -> f32 {
        let size = near.sources[0].size;
        let (place, length) = match self.along {
            Along::Rows => (near.x, size.width),
            Along::Columns => (near.y, size.height),
        };
        let (before, after) = if place < REACH {
            (1, 1)
        } else if place + REACH >= length {
            (-1, -1)
        } else {
            (-1, 1)
        };
        let mean = |one, other| edge_mask::mean(one, other, self.is_integer);
        let pair = |step: isize| {
            let one = self.along.read(near, before * step);
            mean(one, self.along.read(near, after * step))
        };
        let pairs = |step: isize| mean(pair(step), pair(step + 1));
        let inner = mean(near.at(0, 0, 0), pairs(1));
        let outer = mean(pairs(3), pairs(5));
        mean(inner, mean(inner, outer))
    }

    fn text(&self) -> String {
        format!(
            "{}{}
fn pairs(at: vec2<i32>, step: i32, sides: vec2<i32>) -> f32 {{
    let near = mean(along(at, sides.x * step), along(at, sides.y * step));
    let far = mean(along(at, sides.x * (step + 1)), along(at, sides.y * (step + 1)));
    return mean(near, far);
}}

fn pixel(at: vec2<i32>) -> f32 {{
    var sides = vec2(-1, 1);
    if place(at) < {REACH} {{
        sides = vec2(1, 1);
    }} else if place(at) + {REACH} >= side_length() {{
        sides = vec2(-1, -1);
    }}
    let inner = mean(source0(at), pairs(at, 1, sides));
    let outer = mean(pairs(at, 3, sides), pairs(at, 5, sides));
    return mean(inner, mean(inner, outer));
}}
",
            edge_mask::mean_text(self.is_integer),
            self.along.text()
        )
    }
}

impl Rule for NarrowBlur {
    fn made(&self, near: &Near<'_>) -> f32 {
        let mean = |one, other| edge_mask::mean(one, other, self.is_integer);
        let pair = |step: isize| mean(self.along.read(near, -step), self.along.read(near, step));
        let middle = near.at(0, 0, 0);
        mean(mean(mean(pair(2), middle), middle), pair(1))
    }

    fn text(&self) -> String {
        format!(
            "{}{}
fn pixel(at: vec2<i32>) -> f32 {{
    let middle = source0(at);
    let far = mean(along(at, -2), along(at, 2));
    let near = mean(along(at, -1), along(at, 1));
    return mean(mean(mean(far, middle), middle), near);
}}
",
            edge_mask::mean_text(self.is_integer),
            self.along.text()
        )
    }
}

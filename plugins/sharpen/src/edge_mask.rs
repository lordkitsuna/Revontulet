//! Finding edges, for `warp_sharp`.

use crate::near::Near;
use crate::step_filter::Rule;

/// High where neighbours on opposite sides differ, up to a threshold.
pub(crate) struct EdgeMask {
    /// In numbers of the sample format.
    pub threshold: f32,
    pub is_integer: bool,
}

/// The mean of two, which goes up for integers, as in the original.
pub(crate) fn mean(one: f32, other: f32, is_integer: bool) -> f32 {
    let mean = 0.5 * (one + other);
    if is_integer { mean.ceil() } else { mean }
}

/// The same in WGSL.
pub(crate) fn mean_text(is_integer: bool) -> String {
    let mean = if is_integer {
        "ceil(0.5 * (one + other))"
    } else {
        "0.5 * (one + other)"
    };
    format!("fn mean(one: f32, other: f32) -> f32 {{ return {mean}; }}\n")
}

impl Rule for EdgeMask {
    fn made(&self, near: &Near<'_>) -> f32 {
        // The outermost samples get the result of the ones further in.
        let size = near.sources[0].size;
        let inner = |place: usize, length: usize| place.min(length.saturating_sub(2)).max(1);
        let x = inner(near.x, size.width).cast_signed();
        let y = inner(near.y, size.height).cast_signed();
        let at = |right: isize, down: isize| near.sample(0, x + right, y + down);
        let side = |middle: f32, one: f32, other: f32| {
            let ends = mean(one, other, self.is_integer);
            mean(middle, ends, self.is_integer)
        };
        let up = side(at(0, -1), at(-1, -1), at(1, -1));
        let down = side(at(0, 1), at(-1, 1), at(1, 1));
        let left = side(at(-1, 0), at(-1, -1), at(-1, 1));
        let right = side(at(1, 0), at(1, -1), at(1, 1));
        let (vertical, horizontal) = ((up - down).abs(), (left - right).abs());
        let edge = vertical + horizontal + vertical.max(horizontal);
        (6.0 * edge).min(self.threshold)
    }

    fn text(&self) -> String {
        format!(
            "{}
fn side(middle: f32, one: f32, other: f32) -> f32 {{
    return mean(middle, mean(one, other));
}}

fn pixel(at: vec2<i32>) -> f32 {{
    let inner = max(min(at, source0_size() - 2), vec2(1));
    let a = source0(inner + vec2(-1, -1));
    let b = source0(inner + vec2(1, -1));
    let c = source0(inner + vec2(-1, 1));
    let d = source0(inner + vec2(1, 1));
    let up = side(source0(inner + vec2(0, -1)), a, b);
    let down = side(source0(inner + vec2(0, 1)), c, d);
    let left = side(source0(inner + vec2(-1, 0)), a, c);
    let right = side(source0(inner + vec2(1, 0)), b, d);
    let vertical = abs(up - down);
    let horizontal = abs(left - right);
    let edge = vertical + horizontal + max(vertical, horizontal);
    return min(6.0 * edge, {:?});
}}
",
            mean_text(self.is_integer),
            self.threshold
        )
    }
}

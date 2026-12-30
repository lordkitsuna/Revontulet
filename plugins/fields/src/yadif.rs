//! The guess of Yadif for a missing sample: the mean along the edge that fits best.
//! After FFmpeg's vf_yadif (LGPL-2.1-or-later).

use crate::nearby;
use crate::nearby::Nearby;
use crate::number::Exact;
use crate::number::Number;

/// WGSL for [`guess`].
pub(crate) const TEXT: &str = "
fn mismatch(up: vec2<i32>, down: vec2<i32>, slope: i32) -> Number {
    var sum = Number(0);
    for (var x = -1; x <= 1; x++) {
        let above = Number(current(up + vec2(x + slope, 0)));
        sum += abs(above - Number(current(down + vec2(x - slope, 0))));
    }
    return sum;
}
fn guess(at: vec2<i32>, y: Ways, c: Number, e: Number, change: Number) -> Number {
    if HAS_GUIDE { return Number(guide(at)); }
    if at.x < 3 || at.x + 3 >= target_size().x { return half(c + e); }
    let up = at + y.up;
    let down = at + y.down;
    var least = mismatch(up, down, 0) - ONE_STEP;
    var best = 0;
    for (var way = -1; way <= 1; way += 2) {
        for (var slope = way; abs(slope) <= 2; slope += way) {
            let found = mismatch(up, down, slope);
            if found >= least { break; }
            least = found;
            best = slope;
        }
    }
    let above = Number(current(up + vec2(best, 0)));
    return half(above + Number(current(down - vec2(best, 0))));
}
";

/// The guess in column `x`. `one_step` is by how much a slope has to be better.
pub(crate) fn guess<T: Exact>(near: &Nearby<'_, T>, x: usize, one_step: T::Number) -> T::Number {
    if let Some(guide) = near.guide {
        return guide[x].number();
    }
    let [above, below] = near.current;
    if x < 3 || x + 3 >= above.len() {
        let [above, below] = nearby::at(near.current, x);
        return (above + below).half();
    }
    let mean = |slope: isize| {
        let above = above[x.wrapping_add_signed(slope)].number();
        (above + below[x.wrapping_add_signed(-slope)].number()).half()
    };
    let mismatch = |slope: isize| {
        let mut sum = T::Number::default();
        for step in -1..=1 {
            let above = above[x.wrapping_add_signed(step + slope)].number();
            sum = sum + above.distance(below[x.wrapping_add_signed(step - slope)].number());
        }
        sum
    };
    let mut least = mismatch(0) - one_step;
    let mut best = 0;
    for slopes in [[-1, -2], [1, 2]] {
        for slope in slopes {
            let found = mismatch(slope);
            if found >= least {
                break;
            }
            least = found;
            best = slope;
        }
    }
    mean(best)
}

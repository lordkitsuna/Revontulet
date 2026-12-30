//! The guess of Bwdif for a missing sample. After VapourSynth-Bwdif
//! (LGPL-3.0-or-later), which follows FFmpeg.

use crate::nearby;
use crate::nearby::Nearby;
use crate::number::Exact;
use crate::number::Number;

/// WGSL for [`inside`]. The factors are those below.
pub(crate) const TEXT: &str = "
fn guess(at: vec2<i32>, y: Ways, c: Number, e: Number, change: Number) -> Number {
    if !y.is_inside {
        if HAS_GUIDE { return Number(guide(at)); }
        return half(c + e);
    }
    let far = Number(current(at + 3 * y.up)) + Number(current(at + 3 * y.down));
    if abs(c - e) > change {
        let here = Number(earlier(at)) + Number(later(at));
        let near = same_field(at + 2 * y.up) + same_field(at + 2 * y.down);
        let farther = same_field(at + 4 * y.up) + same_field(at + 4 * y.down);
        let high = here * (5570 * SCALE) - near * (3801 * SCALE) + farther * (1016 * SCALE);
        return unscaled(half(half(high)) + (c + e) * (4309 * SCALE) - far * (213 * SCALE));
    }
    if HAS_GUIDE { return Number(guide(at)); }
    return unscaled((c + e) * (5077 * SCALE) - far * (981 * SCALE));
}
fn same_field(at: vec2<i32>) -> Number {
    return Number(earlier(at)) + Number(later(at));
}
";

/// The guess at least 4 rows from the edges. `change` is how much the missing sample
/// differs between the fields before and after.
pub(crate) fn inside<T: Exact>(near: &Nearby<'_, T>, x: usize, change: T::Number) -> T::Number {
    let [above, below] = nearby::at(near.current, x);
    let [far_above, far_below] = nearby::at(near.current_far, x);
    let far = far_above + far_below;
    if above.distance(below) > change {
        let both = |rows: [&[T]; 2]| {
            let [one, other] = nearby::at(rows, x);
            one + other
        };
        let (earlier, later) = (&near.earlier, &near.later);
        let here = earlier.here[x].number() + later.here[x].number();
        let high = here.scaled(5570) - (both(earlier.near) + both(later.near)).scaled(3801)
            + (both(earlier.far) + both(later.far)).scaled(1016);
        return (high.half().half() + (above + below).scaled(4309) - far.scaled(213)).unscaled();
    }
    match near.guide {
        Some(guide) => guide[x].number(),
        None => ((above + below).scaled(5077) - far.scaled(981)).unscaled(),
    }
}

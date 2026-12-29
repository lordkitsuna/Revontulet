//! Stretching a picture to the range from 0 to 1.

use crate::near::Near;
use crate::percentile::LAST_BIN;
use crate::step_filter::Rule;

/// Differences below this come from rounding. One step of 16-bit video is about four
/// times as much.
const LEAST_REACH: f32 = 2e-6;

/// Stretches source 0. Reads its lowest and highest sample, and if `cuts` is set, the
/// bins that become 0 and 1. The last source is used instead if nothing lies between
/// them: source 0 is all one colour, or nearly all of it is.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Balanced {
    pub cuts: bool,
}

impl Rule for Balanced {
    fn made(&self, near: &Near<'_>) -> f32 {
        let one = |source| near.sample(source, 0, 0);
        let (lowest, highest) = (one(1), one(2));
        if highest - lowest < LEAST_REACH {
            return near.at(near.sources.len() - 1, 0, 0);
        }
        let (black, white) = if self.cuts {
            let bin = (highest - lowest) / LAST_BIN;
            (lowest + one(3) * bin, lowest + one(4) * bin)
        } else {
            (lowest, highest)
        };
        if white <= black {
            return near.at(near.sources.len() - 1, 0, 0);
        }
        ((near.at(0, 0, 0) - black) / (white - black)).clamp(0.0, 1.0)
    }

    fn text(&self) -> String {
        let (low, high, instead) = if self.cuts {
            (
                "lowest + source3(vec2(0, 0)) * bin",
                "lowest + source4(vec2(0, 0)) * bin",
                "source5",
            )
        } else {
            ("lowest", "highest", "source3")
        };
        format!(
            "
fn pixel(at: vec2<i32>) -> f32 {{
    let lowest = source1(vec2(0, 0));
    let highest = source2(vec2(0, 0));
    if highest - lowest < {LEAST_REACH:?} {{ return {instead}(at); }}
    let bin = (highest - lowest) / {LAST_BIN:?};
    let black = {low};
    let white = {high};
    if white <= black {{ return {instead}(at); }}
    return clamp((source0(at) - black) / (white - black), 0.0, 1.0);
}}
"
        )
    }
}

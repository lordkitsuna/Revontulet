//! Bringing back what stands still from another clip. After TemporalRepair in the version of zsmooth
//! (MIT, Austin Dworaczyk Wiltshire).

use revontulet_api::Clip;
use revontulet_api::Result;

use crate::near::Near;
use crate::point_filter;
use crate::point_filter::Margin;
use crate::point_filter::Parts;
use crate::point_filter::Rows;
use crate::point_filter::Rule;
use crate::point_filter::SourceFrame;

/// The frames of the reference in the order of the sources, after those of the clip.
const BEFORE: usize = 3;
const MIDDLE: usize = 4;
const AFTER: usize = 5;

/// To what samples are held, by the reference in the current frame and those before and after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TemporalRepairMode {
    /// Near the sample of the reference: no farther away than any of the nine around it changes from
    /// the frame before, or to the one after. Brings back the least, and only what stands quite
    /// still, such as after deinterlacing.
    LargestChange,
    /// The same, but the frame before and the one after are looked at apart, and the smaller change
    /// counts. So it also brings back what stands still only before or only after.
    SmallerChange,
    /// The range of the sample of the reference in the three frames, wider where those around it
    /// change more.
    AreaRange,
    /// The range of the sample of the reference in the three frames.
    Range,
    /// A narrower range. Where the sample of the reference is the darkest or the brightest of the
    /// three frames, it comes back as it is, with its noise. Brings back the most.
    Near,
}

struct TemporalRepair {
    mode: TemporalRepairMode,
}

pub(crate) fn temporal_repair(
    clip: Clip,
    reference: Clip,
    mode: TemporalRepairMode,
) -> Result<Clip> {
    let mut rules: Vec<Option<Box<dyn Rule>>> = Vec::new();
    for _ in 0..clip.info().plane_count() {
        rules.push(Some(Box::new(TemporalRepair { mode })));
    }
    let of_reference = |offset| SourceFrame { input: 1, offset };
    let parts = Parts {
        name: "temporal_repair",
        others: &["reference"],
        sources: vec![
            SourceFrame::CURRENT,
            // Only to compare what the two clips state.
            SourceFrame::later(-1),
            SourceFrame::later(1),
            of_reference(-1),
            of_reference(0),
            of_reference(1),
        ],
        margin: Margin::default(),
        rows: match mode {
            TemporalRepairMode::Range | TemporalRepairMode::Near => Rows::Apart,
            _ => Rows::Mixed,
        },
        rules,
    };
    point_filter::apply_where_complete(vec![clip, reference], parts)
}

/// The largest differences in the nine samples around one.
#[derive(Default)]
struct Largest {
    /// From the darker one of the frames before and after up to the current one, and from it up to
    /// the brighter one.
    above: f32,
    below: f32,
    /// Between the current frame and the one before, and the one after.
    from_before: f32,
    from_after: f32,
}

fn largest(near: &Near<'_>) -> Largest {
    let mut largest = Largest::default();
    for down in -1..=1 {
        for right in -1..=1 {
            let [before, middle, after] =
                [BEFORE, MIDDLE, AFTER].map(|source| near.at(source, right, down));
            largest.above = largest.above.max(middle - before.min(after));
            largest.below = largest.below.max(before.max(after) - middle);
            largest.from_before = largest.from_before.max((middle - before).abs());
            largest.from_after = largest.from_after.max((middle - after).abs());
        }
    }
    largest
}

impl Rule for TemporalRepair {
    fn made(&self, near: &Near<'_>) -> f32 {
        let value = near.current();
        let [before, middle, after] = [BEFORE, MIDDLE, AFTER].map(|source| near.at(source, 0, 0));
        let (dark, bright) = (before.min(after), before.max(after));
        let (low, high) = match self.mode {
            TemporalRepairMode::Range => (dark.min(middle), bright.max(middle)),
            TemporalRepairMode::Near => {
                let high = (dark + (middle - dark).max(0.0) * 2.0).min(bright);
                let low = (bright - (bright - middle).max(0.0) * 2.0).max(dark);
                if high == dark || low == bright {
                    return middle;
                }
                (low, high)
            }
            TemporalRepairMode::AreaRange => {
                let largest = largest(near);
                (
                    dark.min(middle - largest.above),
                    bright.max(middle + largest.below),
                )
            }
            TemporalRepairMode::LargestChange => {
                let largest = largest(near);
                let reach = largest.from_before.max(largest.from_after);
                (middle - reach, middle + reach)
            }
            TemporalRepairMode::SmallerChange => {
                let largest = largest(near);
                let reach = largest.from_before.min(largest.from_after);
                (middle - reach, middle + reach)
            }
        };
        value.max(low).min(high)
    }

    fn text(&self) -> String {
        let steps = match self.mode {
            TemporalRepairMode::Range => {
                "let low = min(dark, middle);
    let high = max(bright, middle);"
            }
            TemporalRepairMode::Near => {
                "let high = min(dark + max(middle - dark, 0.0) * 2.0, bright);
    let low = max(bright - max(bright - middle, 0.0) * 2.0, dark);
    if high == dark || low == bright { return middle; }"
            }
            TemporalRepairMode::AreaRange => {
                "let largest = largest(at);
    let low = min(dark, middle - largest.above);
    let high = max(bright, middle + largest.below);"
            }
            TemporalRepairMode::LargestChange => {
                "let largest = largest(at);
    let reach = max(largest.from_before, largest.from_after);
    let low = middle - reach;
    let high = middle + reach;"
            }
            TemporalRepairMode::SmallerChange => {
                "let largest = largest(at);
    let reach = min(largest.from_before, largest.from_after);
    let low = middle - reach;
    let high = middle + reach;"
            }
        };
        format!(
            "
struct Largest {{ above: f32, below: f32, from_before: f32, from_after: f32 }}

fn largest(at: vec2<i32>) -> Largest {{
    var largest = Largest(0.0, 0.0, 0.0, 0.0);
    for (var number = 0; number < 9; number++) {{
        let place = at + vec2(number % 3, number / 3) - 1;
        let before = frame{BEFORE}(place);
        let middle = frame{MIDDLE}(place);
        let after = frame{AFTER}(place);
        largest.above = max(largest.above, middle - min(before, after));
        largest.below = max(largest.below, max(before, after) - middle);
        largest.from_before = max(largest.from_before, abs(middle - before));
        largest.from_after = max(largest.from_after, abs(middle - after));
    }}
    return largest;
}}

fn made(at: vec2<i32>) -> f32 {{
    let middle = frame{MIDDLE}(at);
    let dark = min(frame{BEFORE}(at), frame{AFTER}(at));
    let bright = max(frame{BEFORE}(at), frame{AFTER}(at));
    {steps}
    return min(max(frame0(at), low), high);
}}
"
        )
    }
}

//! Medians of a column, against thin horizontal lines and combing. After the
//! VerticalCleaner of RemoveGrain.

use revontulet_api::Clip;
use revontulet_api::Result;

use crate::near::Near;
use crate::neighbours::Range;
use crate::point_filter;
use crate::point_filter::Margin;
use crate::point_filter::Parts;
use crate::point_filter::Rows;
use crate::point_filter::Rule;
use crate::point_filter::SourceFrame;
use crate::remove_grain;

/// Holds a sample between the ones above and below.
struct Strict;

/// Lets it go as far beyond these as they continue the two after them.
struct Relaxed;

pub(crate) fn vertical_cleaner(clip: Clip, modes: &[u8]) -> Result<Clip> {
    const NAME: &str = "vertical_cleaner";
    let modes = remove_grain::plane_modes(NAME, &clip, modes, 2)?;
    let mut rules: Vec<Option<Box<dyn Rule>>> = Vec::with_capacity(modes.len());
    for mode in &modes {
        rules.push(match mode {
            0 => None,
            1 => Some(Box::new(Strict)),
            _ => Some(Box::new(Relaxed)),
        });
    }
    let parts = Parts {
        name: NAME,
        others: &[],
        sources: vec![SourceFrame::CURRENT],
        margin: Margin::default(),
        rows: Rows::Mixed,
        rules,
    };
    point_filter::apply(vec![clip], parts)
}

impl Rule for Strict {
    fn made(&self, near: &Near<'_>) -> f32 {
        Range::of(near.at(0, 0, -1), near.at(0, 0, 1)).limit(near.current())
    }

    fn text(&self) -> String {
        "
fn made(at: vec2<i32>) -> f32 {
    let above = frame0(at - vec2(0, 1));
    let below = frame0(at + vec2(0, 1));
    return min(max(frame0(at), min(above, below)), max(above, below));
}
"
        .to_owned()
    }
}

impl Rule for Relaxed {
    fn made(&self, near: &Near<'_>) -> f32 {
        let (above, below) = (near.at(0, 0, -1), near.at(0, 0, 1));
        let further_up = above - near.at(0, 0, -2);
        let further_down = below - near.at(0, 0, 2);
        let high = (above + further_up.max(0.0)).min(below + further_down.max(0.0));
        let low = (above + further_up.min(0.0)).max(below + further_down.min(0.0));
        let range = Range {
            low: low.min(above).min(below),
            high: high.max(above).max(below),
        };
        range.limit(near.current())
    }

    fn text(&self) -> String {
        "
fn made(at: vec2<i32>) -> f32 {
    let above = frame0(at - vec2(0, 1));
    let below = frame0(at + vec2(0, 1));
    let further_up = above - frame0(at - vec2(0, 2));
    let further_down = below - frame0(at + vec2(0, 2));
    let high = min(above + max(further_up, 0.0), below + max(further_down, 0.0));
    let low = max(above + min(further_up, 0.0), below + min(further_down, 0.0));
    return min(max(frame0(at), min(low, min(above, below))), max(high, max(above, below)));
}
"
        .to_owned()
    }
}

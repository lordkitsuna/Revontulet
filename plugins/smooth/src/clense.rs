//! Holding samples to a range that two other frames give. After the Clense functions
//! of RemoveGrain.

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

/// The two frames that [`clense`](crate::SmoothExt::clense) looks at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ClenseFrames {
    /// The one before and the one after: a median of three frames.
    #[default]
    Around,
    /// The next two. A sample may go from the value in the further one to as far
    /// on the other side of the nearer one.
    Later,
    /// The same with the previous two.
    Earlier,
}

struct Around;

struct OneSided;

pub(crate) fn clense(clip: Clip, frames: ClenseFrames) -> Result<Clip> {
    let offsets = match frames {
        ClenseFrames::Around => [-1, 1],
        ClenseFrames::Later => [1, 2],
        ClenseFrames::Earlier => [-1, -2],
    };
    let mut rules: Vec<Option<Box<dyn Rule>>> = Vec::new();
    for _ in 0..clip.info().plane_count() {
        rules.push(match frames {
            ClenseFrames::Around => Some(Box::new(Around)),
            ClenseFrames::Later | ClenseFrames::Earlier => Some(Box::new(OneSided)),
        });
    }
    let parts = Parts {
        name: "clense",
        others: &[],
        sources: vec![
            SourceFrame::CURRENT,
            SourceFrame::later(offsets[0]),
            SourceFrame::later(offsets[1]),
        ],
        margin: Margin::default(),
        rows: Rows::Apart,
        rules,
    };
    point_filter::apply(vec![clip], parts)
}

impl Rule for Around {
    fn made(&self, near: &Near<'_>) -> f32 {
        Range::of(near.at(1, 0, 0), near.at(2, 0, 0)).limit(near.current())
    }

    fn text(&self) -> String {
        "
fn made(at: vec2<i32>) -> f32 {
    let before = frame1(at);
    let after = frame2(at);
    return min(max(frame0(at), min(before, after)), max(before, after));
}
"
        .to_owned()
    }
}

impl Rule for OneSided {
    fn made(&self, near: &Near<'_>) -> f32 {
        let (first, second) = (near.at(1, 0, 0), near.at(2, 0, 0));
        let range = Range {
            low: 2.0 * first.min(second) - second,
            high: 2.0 * first.max(second) - second,
        };
        range.limit(near.current())
    }

    fn text(&self) -> String {
        "
fn made(at: vec2<i32>) -> f32 {
    let first = frame1(at);
    let second = frame2(at);
    let low = 2.0 * min(first, second) - second;
    let high = 2.0 * max(first, second) - second;
    return min(max(frame0(at), low), high);
}
"
        .to_owned()
    }
}

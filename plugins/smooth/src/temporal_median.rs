//! The median of a sample over several frames.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Result;

use crate::near::Near;
use crate::neighbours;
use crate::point_filter;
use crate::point_filter::Margin;
use crate::point_filter::Parts;
use crate::point_filter::Rows;
use crate::point_filter::Rule;
use crate::point_filter::SourceFrame;

/// A shader can read 14 pictures.
pub(crate) const MAX_RADIUS: usize = 6;

struct TemporalMedian {
    radius: usize,
}

/// Fails if a number of frames on each side is not from 1 to [`MAX_RADIUS`].
pub(crate) fn check_radius(filter: &'static str, radius: usize) -> Result<()> {
    if (1..=MAX_RADIUS).contains(&radius) {
        return Ok(());
    }
    Err(Error::InvalidArgument {
        filter,
        argument: "radius",
        reason: format!("it is {radius}, but must be from 1 to {MAX_RADIUS}"),
    })
}

/// The current frame, then the frames at each distance: the earlier one first.
pub(crate) fn sources(radius: usize) -> Vec<SourceFrame> {
    let mut sources = vec![SourceFrame::CURRENT];
    for distance in 1..=radius.cast_signed() {
        sources.push(SourceFrame::later(-distance));
        sources.push(SourceFrame::later(distance));
    }
    sources
}

pub(crate) fn temporal_median(clip: Clip, radius: usize) -> Result<Clip> {
    const NAME: &str = "temporal_median";
    check_radius(NAME, radius)?;
    let mut rules: Vec<Option<Box<dyn Rule>>> = Vec::new();
    for _ in 0..clip.info().plane_count() {
        rules.push(Some(Box::new(TemporalMedian { radius })));
    }
    let parts = Parts {
        name: NAME,
        others: &[],
        sources: sources(radius),
        margin: Margin::default(),
        rows: Rows::Apart,
        rules,
    };
    point_filter::apply(vec![clip], parts)
}

impl Rule for TemporalMedian {
    fn made(&self, near: &Near<'_>) -> f32 {
        let mut samples = [0.0; 2 * MAX_RADIUS + 1];
        let samples = &mut samples[..=2 * self.radius];
        for (number, sample) in samples.iter_mut().enumerate() {
            *sample = near.at(number, 0, 0);
        }
        samples.sort_unstable_by(f32::total_cmp);
        samples[self.radius]
    }

    fn text(&self) -> String {
        let count = 2 * self.radius + 1;
        let frames: Vec<String> = (0..count).map(|n| format!("frame{n}(at)")).collect();
        format!(
            "
fn made(at: vec2<i32>) -> f32 {{
    var all = array({});
{}
    return all[{}];
}}
",
            frames.join(", "),
            neighbours::sort_text(count),
            self.radius
        )
    }
}

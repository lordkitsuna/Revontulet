//! The mean of the samples in a square, without the darkest and the brightest quarter.

use revontulet_api::Clip;
use revontulet_api::Result;
use revontulet_api::SampleFormat;

use crate::near::Near;
use crate::point_filter;
use crate::point_filter::Margin;
use crate::point_filter::Parts;
use crate::point_filter::Rows;
use crate::point_filter::Rule;
use crate::point_filter::SourceFrame;
use crate::ranks;
use crate::ranks::Middle;

struct InterquartileMean {
    radius: usize,
    sample: SampleFormat,
}

pub(crate) fn interquartile_mean(clip: Clip, radius: usize) -> Result<Clip> {
    const NAME: &str = "interquartile_mean";
    ranks::check_radius(NAME, radius)?;
    let sample = clip.info().sample;
    let mut rules: Vec<Option<Box<dyn Rule>>> = Vec::new();
    for _ in 0..clip.info().plane_count() {
        rules.push(Some(Box::new(InterquartileMean { radius, sample })));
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

impl Rule for InterquartileMean {
    /// The count is one more than a multiple of four, so three quarters of the samples at both
    /// ends of the middle half belong to it.
    fn made(&self, near: &Near<'_>) -> f32 {
        ranks::sorted(near, self.radius, Middle::Counts, |samples| {
            let first = samples.len() / 4;
            let last = samples.len() - 1 - first;
            let inside: f32 = samples[first + 1..last].iter().sum();
            let sum = inside + (samples[first] + samples[last]) * 0.75;
            sum / (samples.len() as f32 / 2.0)
        })
    }

    fn text(&self) -> String {
        format!(
            "{}
fn made(at: vec2<i32>) -> f32 {{
    const FIRST = COUNT / 4;
    const LAST = COUNT - 1 - FIRST;
    read_square(at);
    var sum = 0.0;
    for (var number = 0; number < COUNT; number++) {{
        let rank = rank(number);
        if rank >= FIRST && rank <= LAST {{
            let is_end = rank == FIRST || rank == LAST;
            sum += from_key(keys[number]) * select(1.0, 0.75, is_end);
        }}
    }}
    // A GPU may divide floats inexactly, so whole numbers are rounded here. The sum has quarters.
    if IS_INTEGER {{ return f32((u32(sum * 4.0) + u32(COUNT)) / u32(2 * COUNT)); }}
    return sum / (f32(COUNT) / 2.0);
}}
",
            ranks::ranks_text(self.sample, self.radius, Middle::Counts)
        )
    }
}

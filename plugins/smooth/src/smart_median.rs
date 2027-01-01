//! A median that leaves edges alone.

use revontulet_api::Clip;
use revontulet_api::Error;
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

/// Makes the threshold go from 0 to 255 for what pictures have.
const SCALE: f32 = 13.0;

struct SmartMedian {
    radius: usize,
    sample: SampleFormat,
    /// In numbers of the format.
    threshold: f32,
}

/// How [`smart_median`](crate::SmoothExt::smart_median) works.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct SmartMedianSettings {
    /// How far the square reaches to each side, from 1 to 3 samples. 1 by default.
    pub radius: usize,
    /// 13 times how far the two samples in the middle may be from the mean together, in steps of
    /// 8-bit video from 0 to 255: 50 allows about 4 steps and 255 about 20. 50 by default, which
    /// suits a radius of 1. 128 suits larger ones.
    pub threshold: f32,
}

impl Default for SmartMedianSettings {
    fn default() -> Self {
        Self {
            radius: 1,
            threshold: 50.0,
        }
    }
}

pub(crate) fn smart_median(clip: Clip, settings: &SmartMedianSettings) -> Result<Clip> {
    const NAME: &str = "smart_median";
    let &SmartMedianSettings { radius, threshold } = settings;
    ranks::check_radius(NAME, radius)?;
    if !(0.0..=255.0).contains(&threshold) {
        return Err(Error::invalid_argument(
            NAME,
            "threshold",
            format!("it is {threshold}, but must be from 0 to 255"),
        ));
    }
    let sample = clip.info().sample;
    let threshold = threshold * point_filter::step(sample);
    let mut rules: Vec<Option<Box<dyn Rule>>> = Vec::new();
    for _ in 0..clip.info().plane_count() {
        rules.push(Some(Box::new(SmartMedian {
            radius,
            sample,
            threshold,
        })));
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

impl Rule for SmartMedian {
    /// The samples around it are an even number, so there are two in the middle. The mean far away
    /// from them tells of an edge.
    fn made(&self, near: &Near<'_>) -> f32 {
        let is_integer = !self.sample.is_float();
        let rounded = |number: f32| match is_integer {
            true => (number + 0.5).floor(),
            false => number,
        };
        ranks::sorted(near, self.radius, Middle::LeftOut, |samples| {
            let (low, high) = (samples[samples.len() / 2 - 1], samples[samples.len() / 2]);
            let mean = rounded(samples.iter().sum::<f32>() / samples.len() as f32);
            let (below, above) = (low - mean, high - mean);
            let distance = rounded((below * below + above * above).sqrt() * SCALE);
            if distance <= self.threshold {
                near.current().max(low).min(high)
            } else {
                near.current()
            }
        })
    }

    fn text(&self) -> String {
        format!(
            "{}
fn rounded(number: f32) -> f32 {{
    return select(number, floor(number + 0.5), IS_INTEGER);
}}

fn mean_of(sum: f32) -> f32 {{
    // A GPU may divide floats inexactly, and exact halves are common.
    if IS_INTEGER {{ return f32((u32(sum) + u32(COUNT / 2)) / u32(COUNT)); }}
    return sum / f32(COUNT);
}}


fn made(at: vec2<i32>) -> f32 {{
    read_square(at);
    var sum = 0.0;
    var low = 0.0;
    var high = 0.0;
    for (var number = 0; number < COUNT; number++) {{
        let sample = from_key(keys[number]);
        let rank = rank(number);
        sum += sample;
        if rank == COUNT / 2 - 1 {{ low = sample; }}
        if rank == COUNT / 2 {{ high = sample; }}
    }}
    let mean = mean_of(sum);
    let below = low - mean;
    let above = high - mean;
    let distance = rounded(sqrt(below * below + above * above) * {SCALE:?});
    let middle = frame0(at);
    if distance <= {:?} {{ return min(max(middle, low), high); }}
    return middle;
}}
",
            ranks::ranks_text(self.sample, self.radius, Middle::LeftOut),
            self.threshold,
        )
    }
}

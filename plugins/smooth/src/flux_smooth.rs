//! Smoothing of samples that flicker. After FluxSmooth by Ross Thomas.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Result;

use crate::near::Near;
use crate::point_filter;
use crate::point_filter::Margin;
use crate::point_filter::Parts;
use crate::point_filter::Rows;
use crate::point_filter::Rule;
use crate::point_filter::SourceFrame;

/// The neighbours in the same frame.
const AROUND: [(isize, isize); 8] = [
    (-1, -1),
    (0, -1),
    (1, -1),
    (-1, 0),
    (1, 0),
    (-1, 1),
    (0, 1),
    (1, 1),
];

/// Thresholds in numbers of the sample format.
struct Flux {
    temporal: f32,
    /// `None` leaves the neighbours in the same frame out.
    spatial: Option<f32>,
}

/// How [`flux_smooth`](crate::SmoothExt::flux_smooth) works.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct FluxSmoothSettings {
    /// How far samples in the frames before and after may differ and still count, in steps of 8-bit
    /// video from 0 to 255. 7 by default.
    pub temporal: f32,
    /// The same for the samples around in the same frame. 7 by default, and `None` leaves them out.
    pub spatial: Option<f32>,
}

impl Default for FluxSmoothSettings {
    fn default() -> Self {
        Self {
            temporal: 7.0,
            spatial: Some(7.0),
        }
    }
}

pub(crate) fn flux_smooth(clip: Clip, settings: &FluxSmoothSettings) -> Result<Clip> {
    const NAME: &str = "flux_smooth";
    let &FluxSmoothSettings { temporal, spatial } = settings;
    for (argument, threshold) in [("temporal", Some(temporal)), ("spatial", spatial)] {
        let threshold = threshold.unwrap_or(0.0);
        if !(0.0..=255.0).contains(&threshold) {
            return Err(Error::invalid_argument(
                NAME,
                argument,
                format!("it is {threshold}, but must be from 0 to 255"),
            ));
        }
    }
    let step = point_filter::step(clip.info().sample);
    let mut rules: Vec<Option<Box<dyn Rule>>> = Vec::new();
    for _ in 0..clip.info().plane_count() {
        rules.push(Some(Box::new(Flux {
            temporal: temporal * step,
            spatial: spatial.map(|spatial| spatial * step),
        })));
    }
    let (margin, rows) = match spatial {
        Some(_) => (1, Rows::Mixed),
        None => (0, Rows::Apart),
    };
    let parts = Parts {
        name: NAME,
        others: &[],
        sources: vec![
            SourceFrame::CURRENT,
            SourceFrame::later(-1),
            SourceFrame::later(1),
        ],
        margin: Margin {
            columns: margin,
            rows: margin,
        },
        rows,
        rules,
    };
    point_filter::apply(vec![clip], parts)
}

impl Rule for Flux {
    fn made(&self, near: &Near<'_>) -> f32 {
        let current = near.current();
        let (before, after) = (near.at(1, 0, 0), near.at(2, 0, 0));
        let is_peak = before < current && after < current;
        let is_dip = before > current && after > current;
        if !(is_peak || is_dip) {
            return current;
        }
        let mut sum = current;
        let mut count = 1.0;
        let mut add = |sample: f32, threshold: f32| {
            if (sample - current).abs() <= threshold {
                sum += sample;
                count += 1.0;
            }
        };
        add(before, self.temporal);
        add(after, self.temporal);
        if let Some(spatial) = self.spatial {
            for (right, down) in AROUND {
                add(near.at(0, right, down), spatial);
            }
        }
        sum / count
    }

    fn text(&self) -> String {
        let mut around = String::new();
        if let Some(spatial) = self.spatial {
            for (right, down) in AROUND {
                around.push_str(&format!(
                    "    add(&sums, frame0(at + vec2({right}, {down})) - current, {spatial:?});\n"
                ));
            }
        }
        format!(
            "
fn add(sums: ptr<function, vec2<f32>>, difference: f32, threshold: f32) {{
    if abs(difference) <= threshold {{ *sums += vec2(difference, 1.0); }}
}}

fn made(at: vec2<i32>) -> f32 {{
    let current = frame0(at);
    let before = frame1(at) - current;
    let after = frame2(at) - current;
    if !((before < 0.0 && after < 0.0) || (before > 0.0 && after > 0.0)) {{ return current; }}
    var sums = vec2(0.0, 1.0);
    add(&sums, before, {0:?});
    add(&sums, after, {0:?});
{around}
    return current + sums.x / sums.y;
}}
",
            self.temporal
        )
    }
}

//! A weighted mean over several frames.

use std::sync::Arc;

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
use crate::temporal_median;

struct Average {
    /// They add up to 1. The first is for the current frame.
    weights: Arc<[f32]>,
}

/// `weights` go from the earliest frame to the latest.
pub(crate) fn average_frames(clip: Clip, weights: &[f32]) -> Result<Clip> {
    const NAME: &str = "average_frames";
    let invalid = |reason: &str| Error::InvalidArgument {
        filter: NAME,
        argument: "weights",
        reason: reason.to_owned(),
    };
    let radius = weights.len() / 2;
    if weights.len().is_multiple_of(2) || radius > temporal_median::MAX_RADIUS {
        return Err(invalid("there must be an odd number of them, up to 13"));
    }
    let mut sum = 0.0;
    let mut size = 0.0;
    for &weight in weights {
        sum += f64::from(weight);
        size += f64::from(weight).abs();
    }
    // Not even close to 0: the picture would be noise. Also false for what is not
    // a number.
    if !(sum.abs() >= size * 1e-6 && size > 0.0 && size.is_finite()) {
        return Err(invalid("they add up to 0, or nearly"));
    }
    let sources = temporal_median::sources(radius);
    let mut in_order = Vec::with_capacity(sources.len());
    for SourceFrame { offset, .. } in &sources {
        in_order.push((f64::from(weights[radius.strict_add_signed(*offset)]) / sum) as f32);
    }
    let in_order: Arc<[f32]> = in_order.into();
    let mut rules: Vec<Option<Box<dyn Rule>>> = Vec::new();
    for _ in 0..clip.info().plane_count() {
        rules.push(Some(Box::new(Average {
            weights: Arc::clone(&in_order),
        })));
    }
    let parts = Parts {
        name: NAME,
        others: &[],
        sources,
        margin: Margin::default(),
        rows: Rows::Apart,
        rules,
    };
    point_filter::apply(vec![clip], parts)
}

impl Rule for Average {
    fn made(&self, near: &Near<'_>) -> f32 {
        let current = near.current();
        let mut sum = 0.0;
        // With differences, a still picture stays exactly as it is.
        for (number, weight) in self.weights.iter().enumerate().skip(1) {
            sum += (near.at(number, 0, 0) - current) * weight;
        }
        current + sum
    }

    fn text(&self) -> String {
        let mut terms = String::new();
        for number in 1..self.weights.len() {
            terms.push_str(&format!(
                "    sum += (frame{number}(at) - current) * table({number});\n"
            ));
        }
        format!(
            "
fn made(at: vec2<i32>) -> f32 {{
    let current = frame0(at);
    var sum = 0.0;
{terms}
    return current + sum;
}}
"
        )
    }

    fn table(&self) -> Option<Arc<[f32]>> {
        Some(Arc::clone(&self.weights))
    }
}

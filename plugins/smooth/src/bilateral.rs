//! A mean over the samples in a square that are both near and alike. After
//! "Bilateral filtering for gray and color images" by Tomasi and Manduchi, 1998.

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

/// The largest spatial strength. The square reaches twice as far.
const MAX_SPATIAL: f32 = 6.0;

struct Bilateral {
    radius: usize,
    /// For each place in the square, row by row.
    weights: Arc<[f32]>,
    /// What to multiply a squared difference with to get an exponent.
    scale: f32,
}

/// `range` is in steps of 8-bit video.
pub(crate) fn bilateral(clip: Clip, spatial: f32, range: f32) -> Result<Clip> {
    const NAME: &str = "bilateral";
    for (argument, value, most) in [("spatial", spatial, MAX_SPATIAL), ("range", range, 255.0)] {
        if !(0.1..=most).contains(&value) {
            return Err(Error::InvalidArgument {
                filter: NAME,
                argument,
                reason: format!("it is {value}, but must be from 0.1 to {most}"),
            });
        }
    }
    let radius = (2.0 * spatial).ceil() as usize;
    let reach = radius.cast_signed();
    let mut weights = Vec::new();
    for down in -reach..=reach {
        for right in -reach..=reach {
            let squared = (right * right + down * down) as f32;
            weights.push((-0.5 * squared / (spatial * spatial)).exp());
        }
    }
    let weights: Arc<[f32]> = weights.into();
    let range = range * point_filter::step(clip.info().sample);
    let mut rules: Vec<Option<Box<dyn Rule>>> = Vec::new();
    for _ in 0..clip.info().plane_count() {
        rules.push(Some(Box::new(Bilateral {
            radius,
            weights: Arc::clone(&weights),
            scale: -0.5 / (range * range),
        })));
    }
    let parts = Parts {
        name: NAME,
        sources: vec![SourceFrame::CURRENT],
        margin: Margin::default(),
        rows: Rows::Mixed,
        rules,
    };
    point_filter::apply(vec![clip], parts)
}

impl Rule for Bilateral {
    fn made(&self, near: &Near<'_>) -> f32 {
        let current = near.current();
        let radius = self.radius.cast_signed();
        let mut weights = self.weights.iter();
        let (mut sum, mut used) = (0.0, 0.0);
        for down in -radius..=radius {
            for right in -radius..=radius {
                let difference = near.at(0, right, down) - current;
                let nearness = weights.next().expect("there is one for each place");
                let weight = nearness * (difference * difference * self.scale).exp();
                sum += difference * weight;
                used += weight;
            }
        }
        current + sum / used
    }

    fn text(&self) -> String {
        format!(
            "
const RADIUS = {};

fn made(at: vec2<i32>) -> f32 {{
    let current = frame0(at);
    var sums = vec2(0.0);
    var number = 0;
    for (var y = -RADIUS; y <= RADIUS; y++) {{
        for (var x = -RADIUS; x <= RADIUS; x++) {{
            let difference = frame0(at + vec2(x, y)) - current;
            let weight = table(number) * exp(difference * difference * {:?});
            sums += vec2(difference * weight, weight);
            number++;
        }}
    }}
    return current + sums.x / sums.y;
}}
",
            self.radius, self.scale
        )
    }

    fn table(&self) -> Option<Arc<[f32]>> {
        Some(Arc::clone(&self.weights))
    }
}

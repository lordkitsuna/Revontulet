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
    /// The clip whose differences count.
    guide: usize,
    radius: usize,
    /// For each place in the square, row by row.
    weights: Arc<[f32]>,
    /// What to multiply a squared difference with to get an exponent.
    scale: f32,
}

/// How [`bilateral`](crate::SmoothExt::bilateral) blurs.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct BilateralSettings {
    /// How far the blur reaches: the standard deviation of a bell curve, from 0.1 to 6 samples. 1.5
    /// by default.
    pub spatial: f32,
    /// The same for the differences that still count as alike, from 0.1 to 255 in steps of 8-bit
    /// video. 8 by default.
    pub contrast: f32,
    /// Samples count as alike where they are in this clip, if there is one, so edges stay that are
    /// clear there. None by default.
    pub guide: Option<Clip>,
}

impl Default for BilateralSettings {
    fn default() -> Self {
        Self {
            spatial: 1.5,
            contrast: 8.0,
            guide: None,
        }
    }
}

pub(crate) fn bilateral(clip: Clip, settings: &BilateralSettings) -> Result<Clip> {
    const NAME: &str = "bilateral";
    let &BilateralSettings {
        spatial, contrast, ..
    } = settings;
    for (argument, value, most) in [
        ("spatial", spatial, MAX_SPATIAL),
        ("contrast", contrast, 255.0),
    ] {
        if !(0.1..=most).contains(&value) {
            return Err(Error::invalid_argument(
                NAME,
                argument,
                format!("it is {value}, but must be from 0.1 to {most}"),
            ));
        }
    }
    // The last clip is the one whose differences count.
    let mut clips = vec![clip];
    clips.extend(settings.guide.clone());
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
    let contrast = contrast * point_filter::step(clips[0].info().sample);
    let mut rules: Vec<Option<Box<dyn Rule>>> = Vec::new();
    for _ in 0..clips[0].info().plane_count() {
        rules.push(Some(Box::new(Bilateral {
            guide: clips.len() - 1,
            radius,
            weights: Arc::clone(&weights),
            scale: -0.5 / (contrast * contrast),
        })));
    }
    let parts = Parts {
        name: NAME,
        others: &["guide"],
        sources: (0..clips.len())
            .map(|input| SourceFrame { input, offset: 0 })
            .collect(),
        margin: Margin::default(),
        rows: Rows::Mixed,
        rules,
    };
    point_filter::apply(clips, parts)
}

impl Rule for Bilateral {
    fn made(&self, near: &Near<'_>) -> f32 {
        let current = near.current();
        let guide = near.at(self.guide, 0, 0);
        let radius = self.radius.cast_signed();
        let mut weights = self.weights.iter();
        let (mut sum, mut used) = (0.0, 0.0);
        for down in -radius..=radius {
            for right in -radius..=radius {
                let difference = near.at(0, right, down) - current;
                let nearness = weights.next().expect("there is one for each place");
                let unlike = near.at(self.guide, right, down) - guide;
                let weight = nearness * (unlike * unlike * self.scale).exp();
                sum += difference * weight;
                used += weight;
            }
        }
        current + sum / used
    }

    fn text(&self) -> String {
        format!(
            "
const RADIUS = {radius};

fn made(at: vec2<i32>) -> f32 {{
    let current = frame0(at);
    let guide = frame{guide}(at);
    var sums = vec2(0.0);
    var number = 0;
    for (var y = -RADIUS; y <= RADIUS; y++) {{
        for (var x = -RADIUS; x <= RADIUS; x++) {{
            let difference = frame0(at + vec2(x, y)) - current;
            let unlike = frame{guide}(at + vec2(x, y)) - guide;
            let weight = table(number) * exp(unlike * unlike * {scale:?});
            sums += vec2(difference * weight, weight);
            number++;
        }}
    }}
    return current + sums.x / sums.y;
}}
",
            guide = self.guide,
            radius = self.radius,
            scale = self.scale,
        )
    }

    fn table(&self) -> Option<Arc<[f32]>> {
        Some(Arc::clone(&self.weights))
    }
}

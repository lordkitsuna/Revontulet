//! Averaging over time as long as a sample stays alike. After TTempSmooth by
//! tritical, in the version for VapourSynth by HolyWu.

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

/// Steps of 8-bit video that the weights tell apart.
const STEPS: usize = 256;

/// A shader can read 14 pictures: with a guide, two for each frame.
const MAX_GUIDED_RADIUS: usize = 3;

/// How to smooth over time. Differences are in steps of 8-bit video, whatever
/// the sample format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TemporalSmoothSettings {
    /// Frames to look at before and after each frame, from 1 to 6. With a guide,
    /// 3 are the most.
    pub radius: usize,
    /// Samples of the first plane, or of any RGB plane, have to differ by less
    /// than this from the current one, and from the one in the next frame towards
    /// it. 0 leaves the planes alone.
    pub threshold: u8,
    /// The same for U and V.
    pub chroma_threshold: u8,
    /// Differences up to this do not lower the weight.
    pub free: u8,
    /// The same for U and V.
    pub chroma_free: u8,
    /// Frames nearer than this have the full weight, from 1 to 8. Further ones
    /// have a half, a third and so on.
    pub strength: usize,
}

impl Default for TemporalSmoothSettings {
    fn default() -> Self {
        Self {
            radius: 3,
            threshold: 4,
            chroma_threshold: 5,
            free: 2,
            chroma_free: 3,
            strength: 2,
        }
    }
}

struct TemporalSmooth {
    radius: usize,
    /// The number of the first source to compare. Those of a guide follow the
    /// frames of the clip, in the same order.
    compared: usize,
    threshold: f32,
    /// Turns a difference of samples into steps of 8-bit video.
    scale: f32,
    /// The weight of the current frame, then [`STEPS`] weights for each
    /// distance.
    weights: Arc<[f32]>,
}

pub(crate) fn temporal_smooth(clip: Clip, settings: &TemporalSmoothSettings) -> Result<Clip> {
    const NAME: &str = "temporal_smooth";
    temporal_median::check_radius(NAME, settings.radius)?;
    smooth(NAME, clip, None, settings)
}

pub(crate) fn temporal_smooth_guided(
    clip: Clip,
    guide: Clip,
    settings: &TemporalSmoothSettings,
) -> Result<Clip> {
    const NAME: &str = "temporal_smooth_guided";
    if !(1..=MAX_GUIDED_RADIUS).contains(&settings.radius) {
        return Err(Error::InvalidArgument {
            filter: NAME,
            argument: "radius",
            reason: format!(
                "it is {}, but must be from 1 to {MAX_GUIDED_RADIUS}",
                settings.radius
            ),
        });
    }
    smooth(NAME, clip, Some(guide), settings)
}

fn smooth(
    name: &'static str,
    clip: Clip,
    guide: Option<Clip>,
    settings: &TemporalSmoothSettings,
) -> Result<Clip> {
    if !(1..=8).contains(&settings.strength) {
        return Err(Error::InvalidArgument {
            filter: name,
            argument: "strength",
            reason: format!("it is {}, but must be from 1 to 8", settings.strength),
        });
    }
    let info = clip.info();
    // For integers as in the original: 255 steps in 8 bits are 1020 in 10, not
    // 1023.
    let scale = match info.sample.max_value() {
        Some(most) => 256.0 / (f32::from(most) + 1.0),
        None => 255.0,
    };
    let mut sources = temporal_median::sources(settings.radius);
    let mut compared = 0;
    if guide.is_some() {
        compared = sources.len();
        for number in 0..compared {
            let offset = sources[number].offset;
            sources.push(SourceFrame { input: 1, offset });
        }
    }
    let mut rules: Vec<Option<Box<dyn Rule>>> = Vec::new();
    for plane in 0..info.plane_count() {
        let (threshold, free) = match point_filter::is_chroma(info, plane) {
            true => (settings.chroma_threshold, settings.chroma_free),
            false => (settings.threshold, settings.free),
        };
        rules.push(match threshold {
            0 => None,
            _ => Some(Box::new(TemporalSmooth {
                radius: settings.radius,
                compared,
                threshold: f32::from(threshold),
                scale,
                weights: weights(settings, threshold, free),
            })),
        });
    }
    let parts = Parts {
        name,
        others: &["guide"],
        sources,
        margin: Margin::default(),
        rows: Rows::Apart,
        rules,
    };
    let clips = [Some(clip), guide].into_iter().flatten().collect();
    point_filter::apply(clips, parts)
}

fn weights(settings: &TemporalSmoothSettings, threshold: u8, free: u8) -> Arc<[f32]> {
    let threshold = usize::from(threshold);
    let free = usize::from(free).min(threshold - 1);
    let by_distance = |distance: usize| match distance.checked_sub(settings.strength) {
        None => 1.0,
        Some(beyond) => 1.0 / (beyond as f32 + 2.0),
    };
    let by_steps = |steps: usize| {
        let costly = steps.saturating_sub(free) as f32;
        (1.0 - costly / (threshold - free) as f32).max(0.0)
    };
    let mut weights = vec![1.0];
    let mut sum = 1.0;
    for distance in 1..=settings.radius {
        sum += 2.0 * by_distance(distance);
        for steps in 0..STEPS {
            weights.push(by_distance(distance) * by_steps(steps));
        }
    }
    for weight in &mut weights {
        *weight /= sum;
    }
    weights.into()
}

impl TemporalSmooth {
    /// The difference in whole steps, or `None` if it is too large.
    fn steps(&self, one: f32, other: f32) -> Option<usize> {
        let steps = ((one - other).abs() * self.scale).floor();
        (steps < self.threshold).then_some(steps as usize)
    }
}

impl Rule for TemporalSmooth {
    fn made(&self, near: &Near<'_>) -> f32 {
        let current = near.current();
        let compared_current = near.at(self.compared, 0, 0);
        let mut sum = current * self.weights[0];
        let mut used = self.weights[0];
        for direction in [0, 1] {
            let mut nearer = compared_current;
            for distance in 1..=self.radius {
                let number = 2 * distance - 1 + direction;
                let compared = near.at(self.compared + number, 0, 0);
                let Some(steps) = self.steps(compared_current, compared) else {
                    break;
                };
                if self.steps(compared, nearer).is_none() {
                    break;
                }
                let weight = self.weights[1 + (distance - 1) * STEPS + steps];
                sum += near.at(number, 0, 0) * weight;
                used += weight;
                nearer = compared;
            }
        }
        // The current frame makes up for the frames left out.
        sum + current * (1.0 - used)
    }

    fn text(&self) -> String {
        let mut directions = String::new();
        for direction in [0, 1] {
            directions.push_str("    nearer = compared;\n    loop {\n");
            for distance in 1..=self.radius {
                let number = 2 * distance - 1 + direction;
                directions.push_str(&format!(
                    "        near = vec2(frame{number}(at), frame{}(at));
        if !add(&sums, compared, &nearer, near, {}) {{ break; }}\n",
                    self.compared + number,
                    1 + (distance - 1) * STEPS,
                ));
            }
            directions.push_str("        break;\n    }\n");
        }
        format!(
            "
fn steps(one: f32, other: f32) -> f32 {{ return floor(abs(one - other) * {:?}); }}

/// Adds a sample and its weight, unless what is compared differs too much. `near` has both.
fn add(
    sums: ptr<function, vec2<f32>>,
    current: f32,
    nearer: ptr<function, f32>,
    near: vec2<f32>,
    first: i32,
) -> bool {{
    let apart = steps(current, near.y);
    if !(apart < {1:?}) || !(steps(near.y, *nearer) < {1:?}) {{ return false; }}
    let weight = table(first + i32(apart));
    *sums += vec2(near.x * weight, weight);
    *nearer = near.y;
    return true;
}}

fn made(at: vec2<i32>) -> f32 {{
    let current = frame0(at);
    var sums = vec2(current * table(0), table(0));
    let compared = frame{2}(at);
    var nearer = compared;
    var near: vec2<f32>;
{directions}
    return sums.x + current * (1.0 - sums.y);
}}
",
            self.scale, self.threshold, self.compared
        )
    }

    fn table(&self) -> Option<Arc<[f32]>> {
        Some(Arc::clone(&self.weights))
    }
}

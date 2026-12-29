//! Sharpening that goes easy on strong edges. After FidelityFX CAS by AMD, in
//! the version for VapourSynth by HolyWu, both under the MIT licence.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;

use crate::near::Near;
use crate::step_filter;
use crate::step_filter::Parts;
use crate::step_filter::Rule;
use crate::step_filter::Source;
use crate::step_filter::Step;
use crate::step_filter::Target;

struct ContrastAdaptive {
    /// Twice the largest sample, and one more for integers, as in the original.
    limit: f32,
    /// The weight of the four nearest neighbours at full strength, below 0.
    weight: f32,
}

pub(crate) fn contrast_adaptive_sharpen(clip: Clip, sharpness: f32) -> Result<Clip> {
    const NAME: &str = "contrast_adaptive_sharpen";
    if !(0.0..=1.0).contains(&sharpness) {
        return Err(Error::InvalidArgument {
            filter: NAME,
            argument: "sharpness",
            reason: format!("it is {sharpness}, but must be from 0 to 1"),
        });
    }
    let info = clip.info();
    let limit = match info.sample.max_value() {
        Some(most) => 2.0 * f32::from(most) + 1.0,
        None => 2.0,
    };
    let planes = match info.layout {
        PlaneLayout::Rgb => 3,
        _ => 1,
    };
    let mut steps = Vec::with_capacity(planes);
    for plane in 0..planes {
        steps.push(Step {
            rule: Box::new(ContrastAdaptive {
                limit,
                weight: -1.0 / (16.0 - 11.0 * sharpness),
            }),
            sources: vec![Source::Plane(plane)],
            target: Target::Plane(plane),
        });
    }
    let parts = Parts {
        name: NAME,
        scratch: Vec::new(),
        steps,
    };
    Ok(step_filter::apply(clip, parts))
}

/// The step to a neighbour, turned around at the edges.
fn mirrored(step: isize, place: usize, length: usize) -> isize {
    match place.checked_add_signed(step) {
        Some(neighbour) if neighbour < length => step,
        _ => -step,
    }
}

impl Rule for ContrastAdaptive {
    fn made(&self, near: &Near<'_>) -> f32 {
        let size = near.sources[0].size;
        let [left, right] = [-1, 1].map(|step| mirrored(step, near.x, size.width));
        let [up, down] = [-1, 1].map(|step| mirrored(step, near.y, size.height));
        let middle = near.at(0, 0, 0);
        let straight = [(0, up), (left, 0), (right, 0), (0, down)];
        let diagonal = [(left, up), (right, up), (left, down), (right, down)];
        let straight = straight.map(|(right, down)| near.at(0, right, down));
        let diagonal = diagonal.map(|(right, down)| near.at(0, right, down));
        let least = straight.into_iter().fold(middle, f32::min);
        let least = least + diagonal.into_iter().fold(least, f32::min);
        let most = straight.into_iter().fold(middle, f32::max);
        let most = most + diagonal.into_iter().fold(most, f32::max);
        if most <= 0.0 {
            return middle;
        }
        // How far the samples are from the ends of the range.
        let room = (least.min(self.limit - most) / most).clamp(0.0, 1.0);
        let weight = room.sqrt() * self.weight;
        let sum = straight[0] + straight[1] + straight[2] + straight[3];
        (sum * weight + middle) / (1.0 + 4.0 * weight)
    }

    fn text(&self) -> String {
        format!(
            "
fn mirrored(at: vec2<i32>) -> f32 {{
    let last = source0_size() - 1;
    return source0(last - abs(last - abs(at)));
}}

fn pixel(at: vec2<i32>) -> f32 {{
    let middle = source0(at);
    let straight = vec4(
        mirrored(at + vec2(0, -1)),
        mirrored(at + vec2(-1, 0)),
        mirrored(at + vec2(1, 0)),
        mirrored(at + vec2(0, 1)),
    );
    let diagonal = vec4(
        mirrored(at + vec2(-1, -1)),
        mirrored(at + vec2(1, -1)),
        mirrored(at + vec2(-1, 1)),
        mirrored(at + vec2(1, 1)),
    );
    var least = min(min(min(straight.x, straight.y), min(straight.z, straight.w)), middle);
    least += min(min(min(diagonal.x, diagonal.y), min(diagonal.z, diagonal.w)), least);
    var most = max(max(max(straight.x, straight.y), max(straight.z, straight.w)), middle);
    most += max(max(max(diagonal.x, diagonal.y), max(diagonal.z, diagonal.w)), most);
    if most <= 0.0 {{ return middle; }}
    let room = clamp(min(least, {:?} - most) / most, 0.0, 1.0);
    let weight = sqrt(room) * {:?};
    let sum = straight.x + straight.y + straight.z + straight.w;
    return (sum * weight + middle) / (1.0 + 4.0 * weight);
}}
",
            self.limit, self.weight
        )
    }
}

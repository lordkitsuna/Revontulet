//! How much grain a place gets for its brightness and that of the whole frame.
//! After adaptivegrain by kageru (MIT licence).

use revontulet_api::ClipInfo;
use revontulet_api::PlaneSize;

use crate::near::Near;
use crate::step_filter::Rule;
use crate::step_filter::Source;
use crate::step_filter::Step;
use crate::step_filter::Target;

/// Columns and rows that [`BlockSum`] adds up.
const BLOCK: usize = 8;

/// Adds up blocks of samples. Repeated, it gives the sum of a picture.
struct BlockSum;

impl Rule for BlockSum {
    fn made(&self, near: &Near<'_>) -> f32 {
        let size = near.sources[0].size;
        let (left, top) = (near.x * BLOCK, near.y * BLOCK);
        let mut sum = 0.0;
        for y in top..size.height.min(top + BLOCK) {
            for x in left..size.width.min(left + BLOCK) {
                sum += near.sample(0, x.cast_signed(), y.cast_signed());
            }
        }
        sum
    }

    fn text(&self) -> String {
        format!(
            "
fn pixel(at: vec2<i32>) -> f32 {{
    let first = at * {BLOCK};
    let end = min(first + {BLOCK}, source0_size());
    var sum = 0.0;
    for (var y = first.y; y < end.y; y++) {{
        for (var x = first.x; x < end.x; x++) {{
            sum += source0(vec2(x, y));
        }}
    }}
    return sum;
}}
"
        )
    }
}

/// Adds the steps that sum up the first plane, and gives the number of the
/// picture with the one sample they end in.
pub(crate) fn add_luma_sum(
    info: &ClipInfo,
    scratch: &mut Vec<PlaneSize>,
    steps: &mut Vec<Step>,
) -> usize {
    let mut size = info.plane_size(0).expect("every clip has a first plane");
    let mut source = Source::Plane(0);
    loop {
        size.width = size.width.div_ceil(BLOCK);
        size.height = size.height.div_ceil(BLOCK);
        let made = scratch.len();
        scratch.push(size);
        steps.push(Step {
            rule: Box::new(BlockSum),
            sources: vec![source],
            target: Target::Scratch(made),
        });
        if size.width == 1 && size.height == 1 {
            return made;
        }
        source = Source::Scratch(made);
    }
}

/// Less grain in bright places, above all in bright frames.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Brightness {
    scaling: f32,
    /// Turns samples into numbers from 0 to 1.
    scale: f32,
    /// Turns the sum of luma into its mean, from 0 to 1.
    sum_scale: f32,
}

impl Brightness {
    pub(crate) fn new(info: &ClipInfo, scaling: f32) -> Self {
        let scale = 1.0 / f32::from(info.sample.max_value().unwrap_or(1));
        Self {
            scaling,
            scale,
            sum_scale: scale / (info.width as f32 * info.height as f32),
        }
    }

    /// The share of the grain that stays, from 0 to 1.
    pub(crate) fn share(&self, luma: f32, luma_sum: f32) -> f32 {
        let x = (luma * self.scale).clamp(0.0, 1.0);
        let mean = (luma_sum * self.sum_scale).clamp(0.0, 1.0);
        let power = mean * mean * self.scaling;
        let curve = 36.624 + x * (-45.47 + x * 18.188);
        let base = 1.0 - x * (1.124 + x * (-9.466 + x * curve));
        if power <= 0.0 {
            1.0
        } else if base <= 0.0 {
            0.0
        } else {
            base.powf(power).min(1.0)
        }
    }

    /// The same in WGSL.
    pub(crate) fn text(&self) -> String {
        format!(
            "
fn share(luma: f32, luma_sum: f32) -> f32 {{
    let x = clamp(luma * {:?}, 0.0, 1.0);
    let mean = clamp(luma_sum * {:?}, 0.0, 1.0);
    let power = mean * mean * {:?};
    let curve = 36.624 + x * (-45.47 + x * 18.188);
    let base = 1.0 - x * (1.124 + x * (-9.466 + x * curve));
    if power <= 0.0 {{ return 1.0; }}
    if base <= 0.0 {{ return 0.0; }}
    return min(pow(base, power), 1.0);
}}
",
            self.scale, self.sum_scale, self.scaling
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Numbers from the original's own test.
    #[test]
    fn shares_are_those_of_the_original() {
        for (mean, expected) in [
            (
                0.2_f32,
                [(40, 0.975_989), (128, 0.755_386), (200, 0.363_443)],
            ),
            (0.8, [(40, 0.677_826), (128, 0.011_238), (200, 0.0)]),
        ] {
            let brightness = Brightness {
                scaling: 10.0,
                scale: 1.0 / 255.0,
                sum_scale: 1.0,
            };
            for (luma, expected) in expected {
                let share = brightness.share(luma as f32, mean);
                assert!((share - expected).abs() < 0.0001, "{mean} {luma} {share}");
            }
        }
    }
}

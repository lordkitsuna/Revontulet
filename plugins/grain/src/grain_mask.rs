//! A picture of how much grain [`crate::brightness`] lets through.

use revontulet_api::Clip;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;

use crate::brightness;
use crate::brightness::Brightness;
use crate::grain;
use crate::near::Near;
use crate::step_filter;
use crate::step_filter::Parts;
use crate::step_filter::Rule;
use crate::step_filter::Source;
use crate::step_filter::Step;
use crate::step_filter::Target;

struct GrainMask {
    brightness: Brightness,
    /// White in the output format.
    white: f32,
}

pub(crate) fn grain_mask(clip: Clip, luma_scaling: f32) -> Result<Clip> {
    const NAME: &str = "grain_mask";
    let info = clip.info();
    info.validate()?;
    grain::check_luma_scaling(NAME, info, luma_scaling)?;
    let mut output = info.clone();
    output.layout = PlaneLayout::Grey;
    let (mut scratch, mut steps) = (Vec::new(), Vec::new());
    let sum = brightness::add_luma_sum(info, &mut scratch, &mut steps);
    steps.push(Step {
        rule: Box::new(GrainMask {
            brightness: Brightness::new(info, luma_scaling),
            white: f32::from(info.sample.max_value().unwrap_or(1)),
        }),
        sources: vec![Source::Plane(0), Source::Scratch(sum)],
        target: Target::Plane(0),
    });
    let parts = Parts {
        name: NAME,
        output,
        refuses_interlaced: false,
        scratch,
        steps,
    };
    Ok(step_filter::apply(clip, parts))
}

impl Rule for GrainMask {
    fn made(&self, near: &Near<'_>) -> f32 {
        let sum = near.sample(1, 0, 0);
        self.brightness.share(near.at(0, 0, 0), sum) * self.white
    }

    fn text(&self) -> String {
        format!(
            "{}
fn pixel(at: vec2<i32>) -> f32 {{
    return share(source0(at), source1(vec2(0, 0))) * {:?};
}}
",
            self.brightness.text(),
            self.white
        )
    }
}

//! How bright the surroundings of each sample are, to keep details from fading.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_api::SampleFormat;

use crate::blur::Along;
use crate::blur::Blur;
use crate::hdr::filter;
use crate::hdr::filter::HdrCurve;
use crate::hdr::filter::NAME;
use crate::hdr::mapped;
use crate::near::Near;
use crate::step_filter;
use crate::step_filter::Parts;
use crate::step_filter::Rule;
use crate::step_filter::Source;
use crate::step_filter::Step;
use crate::step_filter::Target;

/// Keeps contrast in small details that the curve would take. With it,
/// [`hdr_to_sdr`](crate::ColourExt::hdr_to_sdr) refuses interlaced frames.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct HdrDetail {
    /// How much of the contrast to keep, from 0 to 2. 1 is all of it. Much can leave halos around
    /// edges. 0.3 by default.
    pub strength: f32,
    /// How large details are, in samples from 1 to 10. 3.5 by default.
    pub size: f32,
}

impl Default for HdrDetail {
    fn default() -> Self {
        Self {
            strength: 0.3,
            size: 3.5,
        }
    }
}

impl HdrDetail {
    pub(super) fn check(self) -> Result<()> {
        for (name, value, least, most) in [
            ("detail.strength", self.strength, 0.0, 2.0),
            ("detail.size", self.size, 1.0, 10.0),
        ] {
            if !(least..=most).contains(&value) {
                let reason = format!("it is {value}, but must be from {least} to {most}");
                return Err(filter::invalid(name, reason));
            }
        }
        Ok(())
    }
}

/// The brightness that the curve works on.
struct Intensity;

impl Rule for Intensity {
    fn made(&self, near: &Near<'_>) -> f32 {
        let samples = [0, 1, 2].map(|plane| near.at(plane, 0, 0));
        mapped::intensity(samples, HdrCurve::from_number(near.numbers[0]))
    }

    fn number_count(&self) -> usize {
        1
    }

    fn numbers(&self, properties: &FrameProperties) -> Result<Vec<f32>> {
        Ok(vec![HdrCurve::of(properties)?.number()])
    }

    fn text(&self) -> String {
        format!(
            "
{}
fn pixel(at: vec2<i32>) -> f32 {{
    return ipt(vec3(source0(at), source1(at), source2(at)), number0()).x;
}}
",
            mapped::ipt_text()
        )
    }
}

/// The mean brightness around each sample, in PQ.
pub(crate) fn surroundings(clip: Clip, detail: HdrDetail) -> Result<Clip> {
    let info = clip.info();
    let shape = FrameShape::new(
        SampleFormat::F32,
        PlaneLayout::Grey,
        info.width,
        info.height,
    );
    let mut output = ClipInfo::try_new(shape, info.frame_count)?;
    output.frame_rate = info.frame_rate;
    let size = output.plane_size(0).expect("every clip has a first plane");
    // The original makes the picture smaller by this factor and larger again, with a cubic
    // B-spline each time. The variance of that one is a third of its step squared.
    let sigma = detail.size * (2.0_f32 / 3.0).sqrt();
    let blur = |along, from, target| Step {
        rule: Box::new(Blur::new(along, sigma)),
        sources: vec![Source::Scratch(from)],
        target,
    };
    let parts = Parts {
        name: NAME,
        output,
        relabel: |_| {},
        refuses_interlaced: true,
        scratch: vec![size; 2],
        steps: vec![
            Step {
                rule: Box::new(Intensity),
                sources: vec![Source::Plane(0), Source::Plane(1), Source::Plane(2)],
                target: Target::Scratch(0),
            },
            blur(Along::Rows, 0, Target::Scratch(1)),
            blur(Along::Columns, 1, Target::Plane(0)),
        ],
    };
    Ok(step_filter::apply(clip, parts))
}

//! Pictures of where edges are. After TCanny by HolyWu (GPL-3.0-or-later).

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::Result;
use revontulet_api::SampleFormat;

use crate::blur::Along;
use crate::blur::Blur;
use crate::connect;
use crate::gradient::EdgeOperator;
use crate::gradient::Gradient;
use crate::gradient::Made;
use crate::gradient::Ridges;
use crate::step_filter;
use crate::step_filter::Parts;
use crate::step_filter::Rule;
use crate::step_filter::Source;
use crate::step_filter::Step;
use crate::step_filter::Target;

/// More would take too long on a CPU.
const MAX_BLUR: f32 = 20.0;
/// With less, neighbours weigh nothing.
const SMALLEST_BLUR: f32 = 0.1;
const MAX_SCALE: f32 = 1000.0;

/// How to look for edges.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct EdgeMaskSettings {
    /// How much to blur first, against noise: the standard deviation in luma samples, from 0 to 20.
    /// 1.5 by default.
    pub blur: f32,
    /// How to measure edges. [`EdgeOperator::Prewitt`] by default.
    pub operator: EdgeOperator,
    /// Multiplies what the operator finds, above 0 and up to 1000. 1 by default.
    pub scale: f32,
}

impl Default for EdgeMaskSettings {
    fn default() -> Self {
        Self {
            blur: 1.5,
            operator: EdgeOperator::default(),
            scale: 1.0,
        }
    }
}

/// How [`canny`](crate::EdgesExt::canny) finds edges.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct CannySettings {
    /// How strong edges are. The operator cannot be [`EdgeOperator::Kirsch`], which gives no
    /// direction.
    pub edges: EdgeMaskSettings,
    /// An edge starts where it is at least this strong, in steps of 8-bit video. 8 by default.
    pub high: f32,
    /// It goes on while it is at least this strong: above 0 and at most `high`. 1 by default.
    pub low: f32,
}

impl Default for CannySettings {
    fn default() -> Self {
        Self {
            edges: EdgeMaskSettings::default(),
            high: 8.0,
            low: 1.0,
        }
    }
}

fn invalid(filter: &'static str, argument: &'static str, reason: String) -> Error {
    Error::invalid_argument(filter, argument, reason)
}

/// `names` are those of `blur` and `scale`.
fn check(
    filter: &'static str,
    names: [&'static str; 2],
    settings: &EdgeMaskSettings,
) -> Result<()> {
    let [blur, scale] = names;
    if !(0.0..=MAX_BLUR).contains(&settings.blur) {
        let reason = format!("it is {}, but must be from 0 to {MAX_BLUR}", settings.blur);
        return Err(invalid(filter, blur, reason));
    }
    if !(settings.scale > 0.0 && settings.scale <= MAX_SCALE) {
        let reason = format!(
            "it is {}, but must be above 0 and at most {MAX_SCALE}",
            settings.scale
        );
        return Err(invalid(filter, scale, reason));
    }
    Ok(())
}

pub(crate) fn edge_mask(clip: Clip, settings: &EdgeMaskSettings) -> Result<Clip> {
    const NAME: &str = "edge_mask";
    check(NAME, ["blur", "scale"], settings)?;
    let mut builder = Builder::new(NAME, clip.info().clone(), settings);
    let most = clip.info().sample.is_float().then_some(1.0);
    for plane in 0..builder.parts.output.plane_count() {
        let blurred = builder.add_blur(plane);
        builder.add_gradient(blurred, Made::Slope, most, Target::Plane(plane));
    }
    Ok(step_filter::apply(clip, builder.parts))
}

pub(crate) fn canny(clip: Clip, settings: &CannySettings) -> Result<Clip> {
    const NAME: &str = "canny";
    let &CannySettings {
        ref edges,
        high,
        low,
    } = settings;
    check(NAME, ["edges.blur", "edges.scale"], edges)?;
    if edges.operator == EdgeOperator::Kirsch {
        let reason = "Kirsch gives no direction, which this needs".to_owned();
        return Err(invalid(NAME, "edges.operator", reason));
    }
    if !high.is_finite() {
        let reason = format!("it is {high}, but must be a finite number");
        return Err(invalid(NAME, "high", reason));
    }
    if !(low > 0.0 && low <= high) {
        let reason = format!("it is {low}, but must be above 0 and at most `high`, {high}");
        return Err(invalid(NAME, "low", reason));
    }
    let sample = clip.info().sample;
    let mut slopes = clip.info().clone();
    slopes.sample = SampleFormat::F32;
    let mut builder = Builder::new(NAME, slopes, edges);
    for plane in 0..builder.parts.output.plane_count() {
        let blurred = builder.add_blur(plane);
        let (slope, direction) = (builder.add_scratch(plane), builder.add_scratch(plane));
        builder.add_gradient(blurred, Made::Slope, None, Target::Scratch(slope));
        builder.add_gradient(blurred, Made::Direction, None, Target::Scratch(direction));
        let sources = vec![Source::Scratch(slope), Source::Scratch(direction)];
        builder.add_step(Ridges, sources, Target::Plane(plane));
    }
    let step = f32::from(sample.max_value().unwrap_or(1)) / 255.0;
    let slopes = step_filter::apply(clip, builder.parts);
    let edges = connect::connect(NAME, slopes, sample, high * step, low * step);
    Ok(edges)
}

struct Builder<'settings> {
    settings: &'settings EdgeMaskSettings,
    parts: Parts,
}

impl<'settings> Builder<'settings> {
    fn new(name: &'static str, output: ClipInfo, settings: &'settings EdgeMaskSettings) -> Self {
        let parts = Parts {
            name,
            output,
            scratch: Vec::new(),
            steps: Vec::new(),
        };
        Self { settings, parts }
    }

    /// Adds a picture of the size of a plane, and gives its number.
    fn add_scratch(&mut self, plane: usize) -> usize {
        let size = self.parts.output.plane_size(plane);
        self.parts.scratch.push(size.expect("the plane exists"));
        self.parts.scratch.len() - 1
    }

    fn add_step(&mut self, rule: impl Rule, sources: Vec<Source>, target: Target) {
        self.parts.steps.push(Step {
            rule: Box::new(rule),
            sources,
            target,
        });
    }

    /// Adds the steps that blur a plane, and gives the result.
    fn add_blur(&mut self, plane: usize) -> Source {
        let mut source = Source::Plane(plane);
        let output = &self.parts.output;
        let size = output.plane_size(plane).expect("the plane exists");
        let columns = output.width.div_ceil(size.width);
        let rows = output.height.div_ceil(size.height);
        for (along, samples) in [(Along::Rows, columns), (Along::Columns, rows)] {
            let sigma = self.settings.blur / samples as f32;
            if sigma < SMALLEST_BLUR {
                continue;
            }
            let blur = Blur::new(along, sigma);
            let blurred = self.add_scratch(plane);
            self.add_step(blur, vec![source], Target::Scratch(blurred));
            source = Source::Scratch(blurred);
        }
        source
    }

    fn add_gradient(&mut self, blurred: Source, made: Made, most: Option<f32>, target: Target) {
        let gradient = Gradient {
            operator: self.settings.operator,
            scale: self.settings.scale,
            made,
            most,
        };
        self.add_step(gradient, vec![blurred], target);
    }
}

//! Which frame of each cycle goes.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::GpuFilter;
use revontulet_api::GpuInputs;
use revontulet_api::GpuPass;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;

use super::changes::Change;
use super::settings::NAME;
use crate::wide;

/// The most frames in a cycle.
pub(crate) const LONGEST: usize = 25;

/// How many frames one pass reads: a shader can read 14 pictures.
const AT_ONCE: usize = 13;

/// Sums of differences that mean something.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Limits {
    /// A block below this is a repetition.
    pub duplicate: u64,
    /// A frame above this starts a scene.
    pub scene: u64,
}

struct Cycles {
    output: ClipInfo,
    cycle: usize,
    limits: Limits,
    /// Put the changes of a cycle in two rows of a picture.
    gather: Vec<GpuShader>,
    choice: GpuShader,
}

/// A clip with one frame for each complete cycle of `changes`. Its only sample is the
/// place in the cycle of the frame that goes.
pub(crate) fn cycles(changes: Clip, cycle: usize, limits: Limits) -> Clip {
    let mut output = changes.info().clone();
    output.width = 1;
    output.set_frame_count(output.frame_count / cycle);
    output.frame_rate = None;
    let gather = (0..cycle)
        .step_by(AT_ONCE)
        .map(|first| gather(AT_ONCE.min(cycle - first)));
    let filter = Cycles {
        gather: gather.collect(),
        choice: choice(cycle, limits),
        output,
        cycle,
        limits,
    };
    Clip::from_filter(vec![changes], filter)
}

/// Which frame of a cycle goes: the one that repeats most, or the first of a new scene if
/// none repeats.
fn dropped(changes: &[Change], limits: Limits) -> usize {
    let mut least = 0;
    let mut scene = None;
    for (n, change) in changes.iter().enumerate() {
        if change.block < changes[least].block {
            least = n;
        }
        if change.all > limits.scene {
            scene = Some(n);
        }
    }
    match scene {
        Some(scene) if changes[least].block >= limits.duplicate => scene,
        _ => least,
    }
}

/// Puts the four samples of several frames beside each other.
fn gather(count: usize) -> GpuShader {
    use std::fmt::Write;

    let mut cases = String::new();
    for n in 0..count {
        write!(
            cases,
            "
        case {n}: {{
            return vec4(change{n}(vec2(0, 0)), change{n}(vec2(1, 0)),
                change{n}(vec2(2, 0)), change{n}(vec2(3, 0)));
        }}"
        )
        .expect("a string takes all text");
    }
    let text = format!(
        "
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    switch at.x {{{cases}
        default: {{ return vec4(0.0); }}
    }}
}}
"
    );
    let mut shader = GpuShader::new(text);
    for n in 0..count {
        shader = shader.source(&format!("change{n}"));
    }
    shader
}

/// [`dropped`] as a shader. The first frame of a clip takes over the change of the second
/// and counts as a new scene, since there is none before it.
fn choice(cycle: usize, limits: Limits) -> GpuShader {
    let [duplicate, scene] = [limits.duplicate, limits.scene].map(wide::split);
    let text = format!(
        "{}
const DUPLICATE = vec2<f32>({:?}, {:?});
const SCENE = vec2<f32>({:?}, {:?});
fn change(n: i32) -> vec4<f32> {{
    if n < {AT_ONCE} {{ return first(vec2(n, 0)); }}
    return second(vec2(n - {AT_ONCE}, 0));
}}
fn pixel(at: vec2<i32>) -> f32 {{
    let is_start = cycle() == 0.0;
    var least = 0;
    var least_block = change(select(0, 1, is_start)).xy;
    var scene = -1;
    for (var n = 0; n < {cycle}; n++) {{
        let change = change(n);
        if (n > 0 || !is_start) && is_less(change.xy, least_block) {{
            least = n;
            least_block = change.xy;
        }}
        if is_less(SCENE, change.zw) || (n == 0 && is_start) {{ scene = n; }}
    }}
    if scene >= 0 && !is_less(least_block, DUPLICATE) {{ return f32(scene); }}
    return f32(least);
}}
",
        wide::TEXT,
        duplicate[0],
        duplicate[1],
        scene[0],
        scene[1],
    );
    GpuShader::new(text)
        .vector_source("first")
        .vector_source("second")
        .number("cycle")
}

impl Filter for Cycles {
    fn name(&self) -> &'static str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        for place in 0..self.cycle {
            requests.frame(0, n * self.cycle + place);
        }
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let mut frames = Vec::with_capacity(self.cycle);
        for place in 0..self.cycle {
            frames.push(inputs.get(0, n * self.cycle + place)?);
        }
        let mut changes = Vec::with_capacity(self.cycle);
        for frame in &frames {
            changes.push(Change::read(frame)?);
        }
        if n == 0 {
            changes[0] = Change {
                block: changes[1].block,
                all: self.limits.scene + 1,
            };
        }
        let mut output = context.new_frame_like(frames[0]);
        let row = output.rows_mut::<f32>(0)?.next().expect("it has a row");
        row[0] = dropped(&changes, self.limits) as f32;
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Cycles {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let mut frames = Vec::with_capacity(self.cycle);
        for place in 0..self.cycle {
            frames.push(inputs.get(0, n * self.cycle + place)?);
        }
        let mut work = GpuWork::new(frames[0].properties().clone());
        let mut gathered = Vec::with_capacity(self.gather.len());
        for (shader, frames) in self.gather.iter().zip(frames.chunks(AT_ONCE)) {
            let row = work.vector_scratch(frames.len(), 1);
            let mut pass = GpuPass::new(shader, &row);
            for frame in frames {
                pass = pass.read(&frame.plane(0));
            }
            work.run(pass);
            gathered.push(row);
        }
        let first = &gathered[0];
        let pass = GpuPass::new(&self.choice, &GpuWork::output(0)).read(first);
        // Short cycles have no second row, and the shader does not read it then.
        work.run(pass.read(gathered.get(1).unwrap_or(first)).number(n as f32));
        Ok(work)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_frame_that_repeats_goes() {
        let limits = Limits {
            duplicate: 10,
            scene: 1000,
        };
        for (changes, expected) in [
            ([(50, 90), (5, 9), (60, 90), (4, 9)], 3),
            // The first of two that are alike.
            ([(50, 90), (4, 9), (60, 90), (4, 9)], 1),
            // None repeats, and nothing happens.
            ([(50, 90), (40, 90), (30, 90), (60, 90)], 2),
            // None repeats, and a scene starts.
            ([(50, 90), (400, 1001), (30, 90), (60, 90)], 1),
            // A scene starts, but one repeats.
            ([(50, 90), (400, 1001), (9, 90), (60, 90)], 2),
            ([(10, 90), (400, 1000), (11, 90), (60, 90)], 0),
        ] {
            let changes = changes.map(|(block, all)| Change { block, all });
            assert_eq!(dropped(&changes, limits), expected, "{changes:?}");
        }
    }
}

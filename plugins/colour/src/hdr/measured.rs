//! How bright each frame is: the highest brightness and the mean of all that is not black, both in
//! PQ. As in the original, that is the mean of squares of samples, each of which counts the same if
//! any of it is not black. Black of HLG is as bright as that of the screen, so it does count.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::GpuFilter;
use revontulet_api::GpuInputs;
use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::PlaneLayout;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::SampleFormat;

use crate::hdr::filter::HdrCurve;
use crate::hdr::filter::NAME;
use crate::hdr::light;

/// Brightness fades into black below this, and what is left below the second does not count.
const DARK: f32 = 0.01;
const NOTHING: f32 = 1.0 / 16_383.0;

/// A shader adds up squares of so many samples a side, and then squares of those.
const SIDE: usize = 16;

struct Measured {
    output: ClipInfo,
    first: GpuShader,
    further: GpuShader,
    last: GpuShader,
}

pub(crate) fn measured(clip: Clip) -> Result<Clip> {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 2, 1);
    let output = ClipInfo::try_new(shape, clip.info().frame_count)?;
    let filter = Measured {
        output,
        first: first_shader(),
        further: GpuShader::new(gathering("source(vec2(x, y))", "source_size()", "all"))
            .vector_source("source"),
        last: GpuShader::new(
            "
fn pixel(at: vec2<i32>) -> f32 {
    let all = source(vec2(0, 0));
    if at.x == 0 { return all.x; }
    return all.y / max(all.z, 1.0);
}
",
        )
        .vector_source("source"),
    };
    Ok(Clip::from_filter(vec![clip], filter))
}

/// Gathers squares of what `one` makes: the highest, the sum and the count, which `result` can
/// change.
fn gathering(one: &str, size: &str, result: &str) -> String {
    format!(
        "
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let first = at * {SIDE};
    let end = min(first + {SIDE}, {size});
    var all = vec4(0.0);
    for (var y = first.y; y < end.y; y++) {{
        for (var x = first.x; x < end.x; x++) {{
            let one = {one};
            all = vec4(max(all.x, one.x), all.yz + one.yz, 0.0);
        }}
    }}
    return {result};
}}
"
    )
}

fn first_shader() -> GpuShader {
    let text = format!(
        "
{}
fn one(at: vec2<i32>) -> vec4<f32> {{
    let light = light(vec3(red(at), green(at), blue(at)), curve());
    let sample = to_pq(vec3(dot(light, WEIGHTS))).x;
    let shown = sample * smoothstep(0.0, {DARK:?}, sample);
    if shown < {NOTHING:?} {{ return vec4(0.0); }}
    return vec4(shown, shown, 1.0, 0.0);
}}
{}
",
        light::text(),
        gathering(
            "one(vec2(x, y))",
            "red_size()",
            "vec4(all.x, all.y / max(all.z, 1.0), min(all.z, 1.0), 0.0)"
        )
    );
    GpuShader::new(text)
        .source("red")
        .source("green")
        .source("blue")
        .number("curve")
}

/// The brightness of a colour in PQ, with the darkest ones faded out.
fn shown(samples: [f32; 3], curve: HdrCurve) -> f32 {
    let brightness = light::brightness(light::of_samples(samples, curve));
    let sample = light::to_pq(f64::from(brightness)) as f32;
    let near = (sample / DARK).min(1.0);
    sample * near * near * (3.0 - 2.0 * near)
}

impl Filter for Measured {
    fn name(&self) -> &'static str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let input = inputs.get(0, n)?;
        let curve = HdrCurve::of(input.properties())?;
        let (mut highest, mut sum, mut count) = (0.0_f32, 0.0, 0.0);
        // The sums and counts of a row of squares.
        let mut squares = vec![[0.0_f64; 2]; input.shape().width.div_ceil(SIDE)];
        let mut gather = |squares: &mut Vec<[f64; 2]>| {
            for [own_sum, own_count] in squares {
                if *own_count > 0.0 {
                    sum += *own_sum / *own_count;
                    count += 1.0;
                }
                (*own_sum, *own_count) = (0.0, 0.0);
            }
        };
        let greens_and_blues = input.rows::<f32>(1)?.zip(input.rows::<f32>(2)?);
        let rows = input.rows::<f32>(0)?.zip(greens_and_blues);
        for (y, (red, (green, blue))) in rows.enumerate() {
            if y.is_multiple_of(SIDE) {
                gather(&mut squares);
            }
            let samples = red.iter().zip(green.iter().zip(blue));
            for (x, (red, (green, blue))) in samples.enumerate() {
                let shown = shown([*red, *green, *blue], curve);
                if shown >= NOTHING {
                    highest = highest.max(shown);
                    squares[x / SIDE][0] += f64::from(shown);
                    squares[x / SIDE][1] += 1.0;
                }
            }
        }
        gather(&mut squares);
        let mean = (sum / f64::max(count, 1.0)) as f32;
        let mut output = context.new_frame();
        for row in output.rows_mut::<f32>(0)? {
            row.copy_from_slice(&[highest, mean]);
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Measured {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let input = inputs.get(0, n)?;
        let curve = HdrCurve::of(input.properties())?;
        let mut work = GpuWork::new(FrameProperties::default());
        let (mut width, mut height) = (input.shape().width, input.shape().height);
        let mut gathered: Option<GpuPicture> = None;
        while gathered.is_none() || width > 1 || height > 1 {
            (width, height) = (width.div_ceil(SIDE), height.div_ceil(SIDE));
            let target = work.vector_scratch(width, height);
            work.run(match &gathered {
                None => GpuPass::new(&self.first, &target)
                    .read(&input.plane(0))
                    .read(&input.plane(1))
                    .read(&input.plane(2))
                    .number(curve.number()),
                Some(before) => GpuPass::new(&self.further, &target).read(before),
            });
            gathered = Some(target);
        }
        let gathered = gathered.expect("the loop ran at least once");
        work.run(GpuPass::new(&self.last, &GpuWork::output(0)).read(&gathered));
        Ok(work)
    }
}

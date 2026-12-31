//! The filter for measures that compare each plane on its own, and give one number for it.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::Filter;
use revontulet_api::Frame;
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
use revontulet_api::Sample;
use revontulet_api::SampleFormat;

use crate::compared;
use crate::compared::LARGEST_SAMPLE;
use crate::passes::CHECKED;

/// A measure of one plane. Black is 0 and white 1. Floats can lie outside, by [`LARGEST_SAMPLE`].
pub(crate) trait PlaneMeasure: Send + Sync + 'static {
    /// Of the filter.
    const NAME: &'static str;

    /// The fewest rows and columns that a plane can have.
    const LEAST_SIDE: usize;

    /// The result from the last sums, as a formula in WGSL. `sums` are the sums and `count` is how
    /// many places they are of.
    const RESULT: &'static str;

    /// `reading` has the functions of [`Reading::text`], for the shader that reads both planes.
    fn new(reading: &str) -> Self;

    /// Measures on the CPU. All samples are usable.
    fn measure(&self, planes: &[Plane; 2]) -> f64;

    /// Adds the passes for one plane. What they make has one sample, with the sums. The last of
    /// them is above 0 if a sample was not usable.
    fn run(&self, work: &mut GpuWork, planes: [&GpuPicture; 2], size: [usize; 2]) -> Sums;
}

/// What the passes of a measure make.
pub(crate) struct Sums {
    /// Of one sample.
    pub sums: GpuPicture,
    /// How many places they are of.
    pub count: usize,
}

/// A plane on the CPU.
pub(crate) struct Plane {
    pub width: usize,
    pub height: usize,
    pub samples: Vec<f32>,
}

/// How samples of a plane become numbers from 0 for black to 1 for white.
#[derive(Clone, Copy)]
struct Reading {
    scale: f32,
    offset: f32,
}

struct PlaneShaders<M> {
    reading: Reading,
    measure: M,
}

struct Measured<M> {
    output: ClipInfo,
    planes: Vec<PlaneShaders<M>>,
    result: GpuShader,
}

pub(crate) fn measured<M: PlaneMeasure>(clip: Clip, original: Clip) -> Result<Clip> {
    compared::check_alike(M::NAME, &clip, &original)?;
    let info = clip.info();
    let mut planes = Vec::with_capacity(info.plane_count());
    for plane in 0..info.plane_count() {
        let size = info.plane_size(plane).expect("the plane exists");
        if size.width < M::LEAST_SIDE || size.height < M::LEAST_SIDE {
            return Err(Error::InvalidArgument {
                filter: M::NAME,
                argument: "clip",
                reason: format!(
                    "its plane {plane} is {} by {}, and {least} by {least} is the least",
                    size.width,
                    size.height,
                    least = M::LEAST_SIDE
                ),
            });
        }
        let reading = Reading::new(info, plane);
        planes.push(PlaneShaders {
            reading,
            measure: M::new(&reading.text()),
        });
    }
    let mut output = info.clone();
    output.sample = SampleFormat::F32;
    (output.width, output.height) = (1, 1);
    if !matches!(output.layout, PlaneLayout::Grey | PlaneLayout::Rgb) {
        output.layout = PlaneLayout::Yuv444;
    }
    let result = format!(
        "{CHECKED}
fn unusable(at: vec2<i32>) -> vec4<f32> {{ return vec4(all_sums(at).w); }}
fn pixel(at: vec2<i32>) -> f32 {{
    let sums = all_sums(at);
    let count = count();
    return checked({});
}}",
        M::RESULT
    );
    let filter = Measured {
        output,
        planes,
        result: GpuShader::new(result)
            .vector_source("all_sums")
            .number("count"),
    };
    Ok(Clip::from_filter(vec![clip, original], filter))
}

impl Reading {
    fn new(info: &ClipInfo, plane: usize) -> Self {
        let has_colours_around_0 = info.layout != PlaneLayout::Rgb && plane > 0;
        match info.sample.max_value() {
            Some(most) => Self {
                scale: 1.0 / f32::from(most),
                offset: 0.0,
            },
            None => Self {
                scale: 1.0,
                offset: if has_colours_around_0 { 0.5 } else { 0.0 },
            },
        }
    }

    /// The text for shaders with the planes `own` and `original`. `both(at)` is a sample of each,
    /// and `is_unusable(both)` whether one of them cannot be compared.
    fn text(self) -> String {
        let Self { scale, offset } = self;
        format!(
            "
const LARGEST_SAMPLE = {LARGEST_SAMPLE:?};
fn both(at: vec2<i32>) -> vec2<f32> {{
    return vec2(own(at), original(at)) * {scale:?} + {offset:?};
}}
// Looks at the bits, as shaders need not know numbers that are infinite or none.
fn is_unusable(both: vec2<f32>) -> bool {{
    let size = bitcast<vec2<u32>>(both) & vec2(0x7fffffffu);
    return any(size > vec2(bitcast<u32>(LARGEST_SAMPLE)));
}}
"
        )
    }

    fn plane(self, frame: &Frame, plane: usize) -> Result<Plane> {
        match frame.shape().sample {
            SampleFormat::U8 => self.samples::<u8>(frame, plane),
            SampleFormat::F32 => self.samples::<f32>(frame, plane),
            _ => self.samples::<u16>(frame, plane),
        }
    }

    fn samples<S: Sample + Into<f32>>(self, frame: &Frame, plane: usize) -> Result<Plane> {
        let size = frame.shape().plane_size(plane).expect("the plane exists");
        let mut samples = Vec::with_capacity(size.width * size.height);
        for row in frame.rows::<S>(plane)? {
            let row = row.iter();
            samples.extend(row.map(|&sample| sample.into() * self.scale + self.offset));
        }
        Ok(Plane {
            width: size.width,
            height: size.height,
            samples,
        })
    }
}

impl Plane {
    fn is_usable(&self) -> bool {
        let mut samples = self.samples.iter();
        samples.all(|sample| sample.abs() <= LARGEST_SAMPLE)
    }
}

impl<M: PlaneMeasure> Filter for Measured<M> {
    fn name(&self) -> &'static str {
        M::NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        compared::request(n, requests);
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let frames = [inputs.get(0, n)?, inputs.get(1, n)?];
        compared::check_fields(M::NAME, frames.map(|frame| frame.properties()))?;
        let mut output = context.new_frame();
        *output.properties_mut() = compared::stated(frames[0].properties());
        for (number, plane) in self.planes.iter().enumerate() {
            let planes = [
                plane.reading.plane(frames[0], number)?,
                plane.reading.plane(frames[1], number)?,
            ];
            let result = if planes.iter().all(Plane::is_usable) {
                plane.measure.measure(&planes) as f32
            } else {
                f32::NAN
            };
            for row in output.rows_mut::<f32>(number)? {
                row.fill(result);
            }
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl<M: PlaneMeasure> GpuFilter for Measured<M> {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let frames = [inputs.get(0, n)?, inputs.get(1, n)?];
        compared::check_fields(M::NAME, frames.each_ref().map(|frame| frame.properties()))?;
        let mut work = GpuWork::new(compared::stated(frames[0].properties()));
        for (number, plane) in self.planes.iter().enumerate() {
            let planes = frames.each_ref().map(|frame| frame.plane(number));
            let size = frames[0].shape().plane_size(number);
            let size = size.expect("the plane exists");
            let size = [size.width, size.height];
            let Sums { sums, count } = plane.measure.run(&mut work, planes.each_ref(), size);
            let pass = GpuPass::new(&self.result, &GpuWork::output(number));
            work.run(pass.read(&sums).number(count as f32));
        }
        Ok(work)
    }
}

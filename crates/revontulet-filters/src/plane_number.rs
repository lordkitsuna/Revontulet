//! Numbers about whole planes: the smallest and largest sample, and the average.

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

use crate::plane_rows;
use crate::plane_rows::Coding;

/// Columns and rows that a pass on the GPU makes one sample of.
const BLOCK: usize = 8;

/// Gives every sample the number, which is all that the last pass made.
const FILL: &str = "fn pixel(at: vec2<i32>) -> f32 { return source(vec2(0)) * factor(); }";

/// What to find out about a plane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlaneNumber {
    Smallest,
    Largest,
    Average,
}

struct Filled {
    number: PlaneNumber,
    output: ClipInfo,
    gather: GpuShader,
    fill: GpuShader,
}

/// Fills each plane with a number about it.
pub(crate) fn fill(clip: Clip, number: PlaneNumber) -> Clip {
    let filter = Filled {
        number,
        output: clip.info().clone(),
        gather: gather(number),
        fill: GpuShader::new(FILL).source("source").number("factor"),
    };
    Clip::from_filter(vec![clip], filter)
}

/// Makes one sample of each block. It leaves out what is beyond the edges, where samples repeat.
fn gather(number: PlaneNumber) -> GpuShader {
    let both = match number {
        PlaneNumber::Smallest => "min(made, next)",
        PlaneNumber::Largest => "max(made, next)",
        PlaneNumber::Average => "made + next",
    };
    GpuShader::new(format!(
        "
fn pixel(at: vec2<i32>) -> f32 {{
    let first = at * {BLOCK};
    let end = min(first + {BLOCK}, source_size());
    var made = source(first);
    for (var y = first.y; y < end.y; y++) {{
        for (var x = first.x; x < end.x; x++) {{
            if x == first.x && y == first.y {{ continue; }}
            let next = source(vec2(x, y));
            made = {both};
        }}
    }}
    return made;
}}
"
    ))
    .source("source")
}

impl PlaneNumber {
    /// Finds it in a plane, `row` being as long as its rows.
    fn of(self, frame: &Frame, plane: usize, height: usize, row: &mut [f32]) -> Result<f32> {
        let coding = Coding::plain(frame.shape().sample);
        let mut sum = 0.0;
        let mut extreme: Option<f32> = None;
        for y in 0..height {
            plane_rows::read(frame, plane, y, coding, row)?;
            for &sample in row.iter() {
                extreme = Some(extreme.map_or(sample, |known| match self {
                    Self::Smallest => known.min(sample),
                    Self::Largest | Self::Average => known.max(sample),
                }));
            }
            sum += row.iter().copied().map(f64::from).sum::<f64>();
        }
        Ok(match self {
            Self::Smallest | Self::Largest => extreme.expect("no plane is empty"),
            Self::Average => (sum / (height * row.len()) as f64) as f32,
        })
    }
}

impl Filter for Filled {
    fn name(&self) -> &'static str {
        match self.number {
            PlaneNumber::Smallest => "plane_minimum",
            PlaneNumber::Largest => "plane_maximum",
            PlaneNumber::Average => "plane_average",
        }
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let frame = inputs.get(0, n)?;
        let coding = Coding::plain(self.output.sample);
        let mut output = context.new_frame_like(frame);
        for plane in 0..self.output.plane_count() {
            let size = self.output.plane_size(plane).expect("the plane exists");
            let mut row = vec![0.0; size.width];
            let number = self.number.of(frame, plane, size.height, &mut row)?;
            row.fill(number);
            for y in 0..size.height {
                plane_rows::write(&mut output, plane, y, coding, &[0.0; 8], &row)?;
            }
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Filled {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let frame = inputs.get(0, n)?;
        let mut work = GpuWork::new(frame.properties().clone());
        for plane in 0..self.output.plane_count() {
            let mut size = self.output.plane_size(plane).expect("the plane exists");
            let factor = match self.number {
                PlaneNumber::Smallest | PlaneNumber::Largest => 1.0,
                PlaneNumber::Average => 1.0 / (size.width as f32 * size.height as f32),
            };
            let mut picture = frame.plane(plane);
            while (size.width, size.height) != (1, 1) {
                size.width = size.width.div_ceil(BLOCK);
                size.height = size.height.div_ceil(BLOCK);
                let gathered = work.scratch(size.width, size.height);
                work.run(GpuPass::new(&self.gather, &gathered).read(&picture));
                picture = gathered;
            }
            let fill = GpuPass::new(&self.fill, &GpuWork::output(plane));
            work.run(fill.read(&picture).number(factor));
        }
        Ok(work)
    }
}

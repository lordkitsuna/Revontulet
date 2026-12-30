//! How much each frame differs from the one before.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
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
use revontulet_api::SampleFormat;

use super::settings::NAME;
use crate::blocks::REDUCED_BY;
use crate::levels;
use crate::number::Exact;
use crate::wide;

/// What is known about a change: the sum of differences in the block with the largest, and
/// in the whole frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Change {
    pub block: u64,
    pub all: u64,
}

impl Change {
    /// As the four samples of a frame of the clip that [`changes`] gives.
    pub(crate) fn read(frame: &Frame) -> Result<Self> {
        let row = frame.rows::<f32>(0)?.next().expect("it has a row");
        Ok(Self {
            block: wide::join([row[0], row[1]]),
            all: wide::join([row[2], row[3]]),
        })
    }

    fn write(self) -> [f32; 4] {
        let ([one, two], [three, four]) = (wide::split(self.block), wide::split(self.all));
        [one, two, three, four]
    }
}

struct Changes {
    input: ClipInfo,
    output: ClipInfo,
    /// How many planes count.
    planes: usize,
    /// Half the size of a block. Blocks overlap by half.
    half_width: usize,
    half_height: usize,
    row_sums: Vec<GpuShader>,
    sums: GpuShader,
    blocks: GpuShader,
    most: GpuShader,
    row_totals: GpuShader,
    result: GpuShader,
}

/// A clip that has a [`Change`] for each frame, with that frame's properties.
pub(crate) fn changes(clip: Clip, planes: usize, width: usize, height: usize) -> Clip {
    let input = clip.info().clone();
    let mut output = input.clone();
    output.sample = SampleFormat::F32;
    output.layout = PlaneLayout::Grey;
    (output.width, output.height) = (4, 1);
    let (half_width, half_height) = (width / 2, height / 2);
    let size = |plane| input.plane_size(plane).expect("the plane exists");
    let filter = Changes {
        row_sums: (0..planes)
            .map(|plane| {
                let half = halved(half_width, size(plane).width < input.width);
                row_sums(input.sample, half)
            })
            .collect(),
        sums: sums((0..planes).map(|plane| halved(half_height, size(plane).height < input.height))),
        blocks: blocks(),
        most: most(),
        row_totals: row_totals(),
        result: result(),
        input,
        output,
        planes,
        half_width,
        half_height,
    };
    Clip::from_filter(vec![clip], filter)
}

/// The differences in each half block of each row of a plane.
fn row_sums(sample: SampleFormat, half: usize) -> GpuShader {
    let text = format!(
        "{}{}
const HALF = {half};
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    var sum = vec2<f32>(0.0);
    for (var x = at.x * HALF; x < min((at.x + 1) * HALF, current_size().x); x++) {{
        let place = vec2(x, at.y);
        sum = added(sum, f32(abs(level(current(place)) - level(before(place)))));
    }}
    return vec4(sum, 0.0, 0.0);
}}
",
        levels::text(sample),
        wide::TEXT
    );
    GpuShader::new(text).source("current").source("before")
}

/// The differences in each half block, of all planes. `halves` has the rows of one in
/// each plane.
fn sums(halves: impl ExactSizeIterator<Item = usize>) -> GpuShader {
    use std::fmt::Write;

    let count = halves.len();
    let mut added = String::new();
    for (plane, half) in halves.enumerate() {
        write!(
            added,
            "
    for (var y = at.y * {half}; y < min((at.y + 1) * {half}, rows{plane}_size().y); y++) {{
        sum = joined(sum, rows{plane}(vec2(at.x, y)).xy);
    }}"
        )
        .expect("a string takes all text");
    }
    let text = format!(
        "{}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    var sum = vec2<f32>(0.0);{added}
    return vec4(sum, 0.0, 0.0);
}}
",
        wide::TEXT
    );
    let mut shader = GpuShader::new(text);
    for plane in 0..count {
        shader = shader.vector_source(&format!("rows{plane}"));
    }
    shader
}

/// The differences in each block of four halves.
fn blocks() -> GpuShader {
    let text = format!(
        "{}
fn half(at: vec2<i32>) -> vec2<f32> {{
    if any(at >= sums_size()) {{ return vec2(0.0); }}
    return sums(at).xy;
}}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let above = joined(half(at), half(at + vec2(1, 0)));
    let below = joined(half(at + vec2(0, 1)), half(at + vec2(1, 1)));
    return vec4(joined(above, below), 0.0, 0.0);
}}
",
        wide::TEXT
    );
    GpuShader::new(text).vector_source("sums")
}

fn most() -> GpuShader {
    let text = format!(
        "{}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    var most = vec2<f32>(0.0);
    for (var y = 0; y < {REDUCED_BY}; y++) {{
        for (var x = 0; x < {REDUCED_BY}; x++) {{
            let found = blocks(at * {REDUCED_BY} + vec2(x, y)).xy;
            if is_less(most, found) {{ most = found; }}
        }}
    }}
    return vec4(most, 0.0, 0.0);
}}
",
        wide::TEXT
    );
    GpuShader::new(text).vector_source("blocks")
}

fn row_totals() -> GpuShader {
    let text = format!(
        "{}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    var sum = vec2<f32>(0.0);
    for (var x = 0; x < sums_size().x; x++) {{ sum = joined(sum, sums(vec2(x, at.y)).xy); }}
    return vec4(sum, 0.0, 0.0);
}}
",
        wide::TEXT
    );
    GpuShader::new(text).vector_source("sums")
}

/// The four samples of a [`Change`].
fn result() -> GpuShader {
    let text = format!(
        "{}
fn pixel(at: vec2<i32>) -> f32 {{
    if at.x < 2 {{ return most(vec2(0, 0))[at.x & 1]; }}
    var sum = vec2<f32>(0.0);
    for (var y = 0; y < totals_size().y; y++) {{ sum = joined(sum, totals(vec2(0, y)).xy); }}
    return sum[at.x & 1];
}}
",
        wide::TEXT
    );
    GpuShader::new(text)
        .vector_source("most")
        .vector_source("totals")
}

impl Changes {
    /// Half blocks in a row and a column.
    fn grid(&self) -> (usize, usize) {
        (
            self.input.width.div_ceil(self.half_width),
            self.input.height.div_ceil(self.half_height),
        )
    }

    fn measure<T: Exact>(&self, current: &Frame, before: &Frame) -> Result<Change> {
        let (across, down) = self.grid();
        let mut sums = vec![0_u64; across * down];
        for plane in 0..self.planes {
            let size = self.input.plane_size(plane).expect("the plane exists");
            let half_width = halved(self.half_width, size.width < self.input.width);
            let half_height = halved(self.half_height, size.height < self.input.height);
            let rows = current.rows::<T>(plane)?.zip(before.rows::<T>(plane)?);
            for (y, (one, other)) in rows.enumerate() {
                let row = &mut sums[y / half_height * across..][..across];
                let halves = one.chunks(half_width).zip(other.chunks(half_width));
                for (sum, (one, other)) in row.iter_mut().zip(halves) {
                    let both = one.iter().zip(other);
                    let differences = both.map(|(one, other)| one.level().abs_diff(other.level()));
                    // At most 256 differences of 20 bits.
                    *sum += u64::from(differences.sum::<u32>());
                }
            }
        }
        let sum = |x: usize, y: usize| {
            if x < across && y < down {
                sums[y * across + x]
            } else {
                0
            }
        };
        let mut change = Change::default();
        for y in 0..down {
            for x in 0..across {
                let block = sum(x, y) + sum(x + 1, y) + sum(x, y + 1) + sum(x + 1, y + 1);
                change.block = change.block.max(block);
                change.all += sum(x, y);
            }
        }
        Ok(change)
    }
}

/// Half as much if a plane has half as many samples.
fn halved(size: usize, is_halved: bool) -> usize {
    if is_halved { size / 2 } else { size }
}

impl Filter for Changes {
    fn name(&self) -> &'static str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame_clamped(0, n, -1);
        requests.frame(0, n);
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let (current, before) = (inputs.get(0, n)?, inputs.get_clamped(0, n, -1)?);
        let change = match self.input.sample {
            SampleFormat::U8 => self.measure::<u8>(current, before)?,
            SampleFormat::F32 => self.measure::<f32>(current, before)?,
            _ => self.measure::<u16>(current, before)?,
        };
        let mut output = context.new_frame_like(current);
        let row = output.rows_mut::<f32>(0)?.next().expect("it has a row");
        row.copy_from_slice(&change.write());
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Changes {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let (current, before) = (inputs.get(0, n)?, inputs.get_clamped(0, n, -1)?);
        let mut work = GpuWork::new(current.properties().clone());
        let (mut across, mut down) = self.grid();
        let sums = work.vector_scratch(across, down);
        let mut pass = GpuPass::new(&self.sums, &sums);
        for (plane, shader) in self.row_sums.iter().enumerate() {
            let size = self.input.plane_size(plane).expect("the plane exists");
            let rows = work.vector_scratch(across, size.height);
            let row_sums = GpuPass::new(shader, &rows).read(&current.plane(plane));
            work.run(row_sums.read(&before.plane(plane)));
            pass = pass.read(&rows);
        }
        work.run(pass);
        let mut run = |shader: &GpuShader, source: &GpuPicture, width: usize, height: usize| {
            let made = work.vector_scratch(width, height);
            work.run(GpuPass::new(shader, &made).read(source));
            made
        };
        let totals = run(&self.row_totals, &sums, 1, down);
        let mut most = run(&self.blocks, &sums, across, down);
        while across > 1 || down > 1 {
            (across, down) = (across.div_ceil(REDUCED_BY), down.div_ceil(REDUCED_BY));
            most = run(&self.most, &most, across, down);
        }
        let result = GpuPass::new(&self.result, &GpuWork::output(0));
        work.run(result.read(&most).read(&totals));
        Ok(work)
    }
}

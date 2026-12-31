//! Sums over the blocks. The result is a picture with one sample for each block: first all of what
//! is measured first, then below it what is measured next.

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
use revontulet_api::PlaneSize;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;

use crate::compared;

use super::NAME;
use super::layout::Layout;
use super::layout::Measured;

/// The inputs.
const CLIP: usize = 0;
const ORIGINAL: usize = 1;

struct Blocks {
    layout: Layout,
    output: ClipInfo,
    brightness: GpuShader,
    colour: GpuShader,
    /// Adds up the rows of blocks.
    rows: GpuShader,
    /// Puts the sums into one picture.
    joined: GpuShader,
}

pub(super) fn blocks(clip: Clip, original: Clip, layout: Layout) -> Clip {
    let mut output = clip.info().clone();
    output.sample = SampleFormat::F32;
    output.layout = PlaneLayout::Grey;
    output.width = layout.columns;
    output.height = layout.rows * layout.measured().len();
    let filter = Blocks {
        brightness: brightness_shader(&layout),
        colour: GpuShader::new(format!("{ERRORS}{ROW}"))
            .source("own")
            .source("original")
            .number("block"),
        rows: GpuShader::new(ROWS).vector_source("source").number("block"),
        joined: joined_shader(&layout),
        layout,
        output,
    };
    Clip::from_filter(vec![clip, original], filter)
}

const ERRORS: &str = "
fn value(at: vec2<i32>) -> vec4<f32> {
    let error = own(at) - original(at);
    return vec4(error * error, 0.0, 0.0, 0.0);
}
";

/// Adds up a row of a block.
const ROW: &str = "
fn pixel(at: vec2<i32>) -> vec4<f32> {
    let block = i32(block());
    let first = at.x * block;
    let end = min(first + block, own_size().x);
    var sum = vec4(0.0);
    for (var x = first; x < end; x++) { sum += value(vec2(x, at.y)); }
    return sum;
}
";

const ROWS: &str = "
fn pixel(at: vec2<i32>) -> vec4<f32> {
    let block = i32(block());
    let first = at.y * block;
    let end = min(first + block, source_size().y);
    var sum = vec4(0.0);
    for (var y = first; y < end; y++) { sum += source(vec2(at.x, y)); }
    return sum;
}
";

/// What large pictures and others have in common. `before(at)` is 0 in the first frame, and
/// `two_before(at)` in the first two, as in FFmpeg.
const MOVED: &str = "
fn moved(at: vec2<i32>) -> f32 {
    let before = before(at) * has_before();
    if IS_FAST { return original(at) - 2.0 * before + two_before(at) * has_two_before(); }
    return original(at) - before;
}

fn value(at: vec2<i32>) -> vec4<f32> {
    let error = own(at) - original(at);
    return vec4(error * error, details(at), motion(at), 0.0);
}
";

const DETAILS: &str = "
fn details(at: vec2<i32>) -> f32 {
    if any(at < vec2(1)) || any(at >= original_size() - 1) { return 0.0; }
    var sum = 12.0 * original(at);
    for (var side = -1; side <= 1; side += 2) {
        sum -= 2.0 * (original(at + vec2(side, 0)) + original(at + vec2(0, side)));
        sum -= original(at + vec2(side, -1)) + original(at + vec2(side, 1));
    }
    return abs(sum);
}

fn motion(at: vec2<i32>) -> f32 { return abs(moved(at)); }
";

/// The same for squares of 2x2 samples, for the first sample of each.
const LARGE_DETAILS: &str = "
fn weight(at: vec2<i32>) -> f32 {
    // How far it is from the square, 0 to 2 in both directions.
    let far = max(max(-at, at - 1), vec2(0));
    let both = far.x + far.y;
    if both == 0 { return 12.0; }
    if both == 1 { return -3.0; }
    if far.x == 1 && far.y == 1 { return -2.0; }
    return select(-1.0, 0.0, both == 4);
}

fn details(at: vec2<i32>) -> f32 {
    if any(at % 2 != vec2(0)) || any(at < vec2(2)) || any(at >= original_size() - 2) {
        return 0.0;
    }
    var sum = 0.0;
    for (var y = -2; y <= 3; y++) {
        for (var x = -2; x <= 3; x++) {
            sum += original(at + vec2(x, y)) * weight(vec2(x, y));
        }
    }
    return abs(sum);
}

fn motion(at: vec2<i32>) -> f32 {
    if any(at % 2 != vec2(0)) { return 0.0; }
    return abs(moved(at) + moved(at + vec2(1, 0)) + moved(at + vec2(0, 1)) + moved(at + 1));
}
";

fn brightness_shader(layout: &Layout) -> GpuShader {
    let details = if layout.is_large {
        LARGE_DETAILS
    } else {
        DETAILS
    };
    let is_fast = layout.is_fast;
    let text = format!("const IS_FAST = {is_fast};\n{MOVED}{details}{ROW}");
    let mut shader = GpuShader::new(text);
    for source in ["own", "original", "before", "two_before"] {
        shader = shader.source(source);
    }
    shader
        .number("block")
        .number("has_before")
        .number("has_two_before")
}

fn joined_shader(layout: &Layout) -> GpuShader {
    let mut cases = String::new();
    for (number, measured) in layout.measured().into_iter().enumerate() {
        let read = match measured {
            Measured::Errors(plane) => format!("sums{plane}(place).x"),
            Measured::Details => "sums0(place).y".to_owned(),
            Measured::Motion => "sums0(place).z".to_owned(),
        };
        cases.push_str(&format!("        case {number}: {{ return {read}; }}\n"));
    }
    let text = format!(
        "
fn pixel(at: vec2<i32>) -> f32 {{
    let place = vec2(at.x, at.y % {rows});
    switch at.y / {rows} {{
{cases}        default: {{ return 0.0; }}
    }}
}}
",
        rows = layout.rows
    );
    let mut shader = GpuShader::new(text);
    for plane in 0..layout.planes.len() {
        shader = shader.vector_source(&format!("sums{plane}"));
    }
    shader
}

/// A plane on the CPU. All sums of its samples fit into 64 bits.
struct Plane {
    samples: Vec<i64>,
    size: PlaneSize,
}

impl Plane {
    fn read(frame: &Frame, plane: usize) -> Result<Self> {
        match frame.shape().sample {
            SampleFormat::U8 => Self::read_as::<u8>(frame, plane),
            _ => Self::read_as::<u16>(frame, plane),
        }
    }

    fn read_as<T: Sample + Into<i64>>(frame: &Frame, plane: usize) -> Result<Self> {
        let size = frame.shape().plane_size(plane).expect("the plane exists");
        let mut samples = Vec::with_capacity(size.width * size.height);
        for row in frame.rows::<T>(plane)? {
            samples.extend(row.iter().map(|&sample| -> i64 { sample.into() }));
        }
        Ok(Self { samples, size })
    }

    /// Beyond the edges the last sample repeats.
    fn at(&self, x: usize, y: usize) -> i64 {
        let (x, y) = (x.min(self.size.width - 1), y.min(self.size.height - 1));
        self.samples[y * self.size.width + x]
    }
}

/// The brightness of the original, now and before.
struct Moments {
    now: Plane,
    before: Option<Plane>,
    two_before: Option<Plane>,
}

impl Moments {
    fn moved(&self, x: usize, y: usize, is_fast: bool) -> i64 {
        let at = |plane: &Option<Plane>| plane.as_ref().map_or(0, |plane| plane.at(x, y));
        let before = at(&self.before);
        if is_fast {
            self.now.at(x, y) - 2 * before + at(&self.two_before)
        } else {
            self.now.at(x, y) - before
        }
    }

    /// Details and motion at a sample.
    fn activity(&self, x: usize, y: usize, layout: &Layout) -> [i64; 2] {
        let PlaneSize { width, height, .. } = self.now.size;
        let margin = layout.margin();
        let is_inside = |place: usize, length: usize| place >= margin && place + margin < length;
        let is_inside = is_inside(x, width) && is_inside(y, height);
        let mut details = 0;
        if !layout.is_large {
            if is_inside {
                let near = |right: usize, down: usize| self.now.at(x + right - 1, y + down - 1);
                let sides = near(0, 1) + near(2, 1) + near(1, 0) + near(1, 2);
                let corners = near(0, 0) + near(2, 0) + near(0, 2) + near(2, 2);
                details = 12 * near(1, 1) - 2 * sides - corners;
            }
            return [details.abs(), self.moved(x, y, layout.is_fast).abs()];
        }
        if !x.is_multiple_of(2) || !y.is_multiple_of(2) {
            return [0, 0];
        }
        if is_inside {
            for (down, weights) in LARGE_WEIGHTS.iter().enumerate() {
                for (right, weight) in weights.iter().enumerate() {
                    details += weight * self.now.at(x + right - 2, y + down - 2);
                }
            }
        }
        let mut moved = 0;
        for (right, down) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            moved += self.moved(x + right, y + down, layout.is_fast);
        }
        [details.abs(), moved.abs()]
    }
}

/// For the samples around a square of 2x2, which is in the middle.
const LARGE_WEIGHTS: [[i64; 6]; 6] = [
    [0, -1, -1, -1, -1, 0],
    [-1, -2, -3, -3, -2, -1],
    [-1, -3, 12, 12, -3, -1],
    [-1, -3, 12, 12, -3, -1],
    [-1, -2, -3, -3, -2, -1],
    [0, -1, -1, -1, -1, 0],
];

impl Blocks {
    /// The number of an earlier frame, if there is one that counts.
    fn earlier(&self, n: usize, frames: usize) -> Option<usize> {
        n.checked_sub(frames)
            .filter(|_| frames == 1 || self.layout.is_fast)
    }
}

impl Filter for Blocks {
    fn name(&self) -> &'static str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        compared::request(n, requests);
        for frames in [1, 2] {
            if let Some(number) = self.earlier(n, frames) {
                requests.frame(ORIGINAL, number);
            }
        }
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let [clip, original] = [inputs.get(CLIP, n)?, inputs.get(ORIGINAL, n)?];
        compared::check_fields(NAME, [clip.properties(), original.properties()])?;
        let earlier = |frames| {
            let number = self.earlier(n, frames);
            let frame = number
                .map(|number| inputs.get(ORIGINAL, number))
                .transpose();
            frame?.map(|frame| Plane::read(frame, 0)).transpose()
        };
        let moments = Moments {
            now: Plane::read(original, 0)?,
            before: earlier(1)?,
            two_before: earlier(2)?,
        };
        let layout = &self.layout;
        let measured = layout.measured();
        let mut sums = vec![0_i64; layout.columns * layout.rows * measured.len()];
        for (number, measured) in measured.into_iter().enumerate() {
            let Measured::Errors(plane) = measured else {
                // Both are measured with the errors of the brightness.
                continue;
            };
            let own = Plane::read(clip, plane)?;
            let colour;
            let other = if plane == 0 {
                &moments.now
            } else {
                colour = Plane::read(original, plane)?;
                &colour
            };
            let (size, block) = (own.size, layout.blocks[plane]);
            for y in 0..size.height {
                for x in 0..size.width {
                    let row = number * layout.rows + y / block.height;
                    let place = row * layout.columns + x / block.width;
                    let error = own.at(x, y) - other.at(x, y);
                    sums[place] += error * error;
                    if plane == 0 {
                        let [details, moved] = moments.activity(x, y, layout);
                        let step = layout.rows * layout.columns;
                        sums[place + step] += details;
                        sums[place + 2 * step] += moved;
                    }
                }
            }
        }
        let mut output = context.new_frame();
        *output.properties_mut() = compared::stated(clip.properties());
        let rows = sums.chunks_exact(layout.columns);
        for (to, from) in output.rows_mut::<f32>(0)?.zip(rows) {
            for (to, from) in to.iter_mut().zip(from) {
                *to = *from as f32;
            }
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Blocks {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let [clip, original] = [inputs.get(CLIP, n)?, inputs.get(ORIGINAL, n)?];
        compared::check_fields(NAME, [clip.properties(), original.properties()])?;
        let mut work = GpuWork::new(compared::stated(clip.properties()));
        let layout = &self.layout;
        let mut sums: Vec<GpuPicture> = Vec::with_capacity(layout.planes.len());
        for (plane, (size, block)) in layout.planes.iter().zip(&layout.blocks).enumerate() {
            let in_rows = work.vector_scratch(layout.columns, size.height);
            let shader = if plane == 0 {
                &self.brightness
            } else {
                &self.colour
            };
            let mut pass = GpuPass::new(shader, &in_rows)
                .read(&clip.plane(plane))
                .read(&original.plane(plane));
            let mut has = Vec::new();
            if plane == 0 {
                for frames in [1, 2] {
                    let number = self.earlier(n, frames);
                    // A frame that does not exist is read, but counts nothing.
                    let frame = inputs.get(ORIGINAL, number.unwrap_or(n))?;
                    pass = pass.read(&frame.plane(0));
                    has.push(f32::from(number.is_some()));
                }
            }
            pass = pass.number(block.width as f32);
            work.run(has.into_iter().fold(pass, |pass, has| pass.number(has)));
            let sum = work.vector_scratch(layout.columns, layout.rows);
            let pass = GpuPass::new(&self.rows, &sum).read(&in_rows);
            work.run(pass.number(block.height as f32));
            sums.push(sum);
        }
        let pass = GpuPass::new(&self.joined, &GpuWork::output(0));
        work.run(sums.iter().fold(pass, |pass, sum| pass.read(sum)));
        Ok(work)
    }
}

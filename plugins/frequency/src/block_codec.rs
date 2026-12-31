//! `compress_blocks`: the damage that MPEG-2 and JPEG do to a picture. After `Compress` of
//! vapoursynth-zip (MIT), which follows FFmpeg (LGPL-2.1-or-later).
//!
//! Blocks of 8x8 samples become frequencies, these are rounded to steps, and the steps become
//! samples again. All of it is done in whole numbers as FFmpeg does, so that the GPU and the CPU
//! make the same picture. Each transform takes a sum with fixed factors of 8 numbers, and drops the
//! last bits of it.

use std::sync::Arc;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::GpuFilter;
use revontulet_api::GpuInputs;
use revontulet_api::GpuPass;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::PlaneLayout;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;

use crate::interlaced;

const NAME: &str = "compress_blocks";

/// Rows and columns of a block.
const SIZE: usize = 8;

/// A row for each number to make, with the factor of each number that it comes from.
type Matrix = [[i32; SIZE]; SIZE];

/// The first index is the row.
type Block = [[i32; SIZE]; SIZE];

/// From samples to frequencies, times the square root of 8 and 2 to the power of 13.
const FORWARD: Matrix = [
    [8192, 8192, 8192, 8192, 8192, 8192, 8192, 8192],
    [11363, 9633, 6437, 2260, -2260, -6437, -9633, -11363],
    [10703, 4433, -4433, -10703, -10703, -4433, 4433, 10703],
    [9633, -2259, -11362, -6436, 6436, 11362, 2259, -9633],
    [8192, -8192, -8192, 8192, 8192, -8192, -8192, 8192],
    [6437, -11362, 2261, 9633, -9633, -2261, 11362, -6437],
    [4433, -10704, 10704, -4433, -4433, 10704, -10704, 4433],
    [2260, -6436, 9633, -11363, 11363, -9633, 6436, -2260],
];

/// From frequencies to samples, times the square root of 8 and 2 to the power of 14.
const BACK: Matrix = [
    [16383, 22725, 21407, 19266, 16383, 12873, 8867, 4520],
    [16383, 19266, 8867, -4520, -16383, -22725, -21407, -12873],
    [16383, 12873, -8867, -22725, -16383, 4520, 21407, 19266],
    [16383, 4520, -21407, -12873, 16383, 19266, -8867, -22725],
    [16383, -4520, -21407, 12873, 16383, -19266, -8867, 22725],
    [16383, -12873, -8867, 22725, -16383, -4520, 21407, -19266],
    [16383, -19266, 8867, 4520, -16383, 22725, -21407, 12873],
    [16383, -22725, 21407, -19266, 16383, -12873, 8867, -4520],
];

/// The steps of MPEG-2 for each frequency, before they are made larger.
const MPEG2_STEPS: Block = [
    [8, 16, 19, 22, 26, 27, 29, 34],
    [16, 16, 22, 24, 27, 29, 34, 37],
    [19, 22, 26, 27, 29, 34, 34, 38],
    [22, 22, 26, 27, 29, 34, 37, 40],
    [22, 26, 27, 29, 32, 35, 40, 48],
    [26, 27, 29, 32, 35, 40, 48, 58],
    [26, 27, 29, 34, 38, 46, 56, 69],
    [27, 29, 35, 38, 46, 56, 69, 83],
];

/// The steps of JPEG for the brightness at quality 50.
const JPEG_STEPS: Block = [
    [16, 11, 10, 16, 24, 40, 51, 61],
    [12, 12, 14, 19, 26, 58, 60, 55],
    [14, 13, 16, 24, 40, 57, 69, 56],
    [14, 17, 22, 29, 51, 87, 80, 62],
    [18, 22, 37, 56, 68, 109, 103, 77],
    [24, 35, 55, 64, 81, 104, 113, 92],
    [49, 64, 78, 87, 103, 121, 120, 101],
    [72, 92, 95, 98, 112, 100, 103, 99],
];

/// The same for the colours.
const JPEG_COLOUR_STEPS: Block = [
    [17, 18, 24, 47, 99, 99, 99, 99],
    [18, 21, 26, 66, 99, 99, 99, 99],
    [24, 26, 56, 99, 99, 99, 99, 99],
    [47, 66, 99, 99, 99, 99, 99, 99],
    [99, 99, 99, 99, 99, 99, 99, 99],
    [99, 99, 99, 99, 99, 99, 99, 99],
    [99, 99, 99, 99, 99, 99, 99, 99],
    [99, 99, 99, 99, 99, 99, 99, 99],
];

/// Which codec to do the damage of, and how much.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum BlockCodec {
    /// A keyframe of MPEG-2, as on DVDs.
    #[non_exhaustive]
    Mpeg2 {
        /// How large the steps are, from 1 to 31. More is worse. Known as `qscale`.
        scale: u8,
        /// How many bits the mean of a block has, from 8 to 11.
        mean_bits: u8,
    },
    /// A JPEG picture.
    #[non_exhaustive]
    Jpeg {
        /// From 1 to 100. More is better.
        quality: u8,
    },
}

impl BlockCodec {
    /// MPEG-2 with 8 bits for the mean of a block.
    #[must_use]
    pub fn mpeg2(scale: u8) -> Self {
        Self::mpeg2_with_mean_bits(scale, 8)
    }

    /// MPEG-2 with 8 to 11 bits for the mean of a block.
    #[must_use]
    pub fn mpeg2_with_mean_bits(scale: u8, mean_bits: u8) -> Self {
        Self::Mpeg2 { scale, mean_bits }
    }

    /// JPEG of a quality from 1 to 100.
    #[must_use]
    pub fn jpeg(quality: u8) -> Self {
        Self::Jpeg { quality }
    }

    fn validate(self) -> Result<()> {
        let settings = match self {
            Self::Mpeg2 { scale, mean_bits } => {
                vec![("scale", scale, 1, 31), ("mean_bits", mean_bits, 8, 11)]
            }
            Self::Jpeg { quality } => vec![("quality", quality, 1, 100)],
        };
        for (argument, value, least, most) in settings {
            if !(least..=most).contains(&value) {
                return Err(Error::InvalidArgument {
                    filter: NAME,
                    argument,
                    reason: format!("it is {value}, but must be from {least} to {most}"),
                });
            }
        }
        Ok(())
    }
}

/// How [`compress_blocks`](crate::FrequencyExt::compress_blocks) damages a picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct CompressBlocksSettings {
    /// MPEG-2 with a scale of 8 by default.
    pub codec: BlockCodec,
    /// Which planes to damage. The others stay as they are. All by default.
    pub planes: [bool; 3],
}

impl Default for CompressBlocksSettings {
    fn default() -> Self {
        Self {
            codec: BlockCodec::mpeg2(8),
            planes: [true; 3],
        }
    }
}

/// How to round the frequencies of a plane. They come in times 8.
struct Rounding {
    /// 2 to the power of 21 through the size of a step, which is in times 8 as the frequencies are.
    counts: [[u32; SIZE]; SIZE],
    /// The size of a step, times 2 to the power of `shift`.
    steps: Block,
    shift: u32,
    /// Added before the last 21 bits of a count are dropped.
    bias: u32,
    /// The step of the mean, if it has one of its own.
    mean_step: Option<i32>,
    /// Taken from all samples first, and added again at the end.
    middle: i32,
}

impl Rounding {
    fn new(codec: BlockCodec, is_colour: bool) -> Self {
        match codec {
            BlockCodec::Mpeg2 { scale, mean_bits } => {
                let steps = MPEG2_STEPS.map(|row| row.map(|step| step * 2 * i32::from(scale)));
                Self {
                    counts: steps.map(|row| row.map(|step| (1 << 22) / step.unsigned_abs())),
                    steps,
                    shift: 4,
                    // Three eighths, so that small frequencies vanish.
                    bias: 3 << 18,
                    mean_step: Some(8 >> (mean_bits - 8)),
                    middle: 0,
                }
            }
            BlockCodec::Jpeg { quality } => {
                let quality = i32::from(quality);
                let percent = if quality < 50 {
                    5000 / quality
                } else {
                    200 - quality * 2
                };
                let steps = if is_colour {
                    JPEG_COLOUR_STEPS
                } else {
                    JPEG_STEPS
                };
                let steps =
                    steps.map(|row| row.map(|step| ((step * percent + 50) / 100).clamp(1, 255)));
                Self {
                    counts: steps.map(|row| row.map(|step| (1 << 18) / step.unsigned_abs())),
                    steps,
                    shift: 0,
                    bias: 1 << 20,
                    mean_step: None,
                    middle: 128,
                }
            }
        }
    }

    fn round(&self, frequencies: &mut Block) {
        let mean = frequencies[0][0];
        for (row, frequencies) in frequencies.iter_mut().enumerate() {
            for (column, frequency) in frequencies.iter_mut().enumerate() {
                let size = u64::from(frequency.unsigned_abs());
                let count = size * u64::from(self.counts[row][column]) + u64::from(self.bias);
                // Few bits are left, so it fits.
                let count = (count >> 21) as i32;
                let rounded = (count * self.steps[row][column]) >> self.shift;
                *frequency = low_bits(rounded * frequency.signum());
            }
        }
        if let Some(step) = self.mean_step {
            // The mean of samples that are not negative is not negative.
            frequencies[0][0] = (mean + step * 4) / (step * 8) * step;
        }
    }
}

/// As stored in 16 bits.
fn low_bits(number: i32) -> i32 {
    i32::from(number as i16)
}

fn transposed(block: &Block) -> Block {
    std::array::from_fn(|row| std::array::from_fn(|column| block[column][row]))
}

/// Transforms each row. `shift` bits are dropped, after adding half of the last one
/// that is kept.
fn transform(block: &Block, matrix: &Matrix, shift: u32) -> Block {
    block.map(|numbers| {
        matrix.map(|factors| {
            let mut sum = 1_i32 << (shift - 1);
            for (factor, number) in factors.iter().zip(numbers) {
                sum = sum.wrapping_add(factor.wrapping_mul(number));
            }
            low_bits(sum >> shift)
        })
    })
}

const FORWARD_ROWS_SHIFT: u32 = 9;
const FORWARD_COLUMNS_SHIFT: u32 = 17;
const BACK_ROWS_SHIFT: u32 = 11;
const BACK_COLUMNS_SHIFT: u32 = 20;
/// FFmpeg adds this in place of half of the last bit in the last transform.
const BACK_COLUMNS_BIAS: i32 = 32 * 16383;

/// What compression makes of samples of 8 bits.
fn damage(block: &Block, rounding: &Rounding) -> Block {
    let block = block.map(|row| row.map(|sample| sample - rounding.middle));
    let rows = transform(&block, &FORWARD, FORWARD_ROWS_SHIFT);
    let columns = transform(&transposed(&rows), &FORWARD, FORWARD_COLUMNS_SHIFT);
    let mut frequencies = transposed(&columns);
    rounding.round(&mut frequencies);
    let mut rows = transform(&frequencies, &BACK, BACK_ROWS_SHIFT);
    for (made, frequencies) in rows.iter_mut().zip(&frequencies) {
        // FFmpeg takes a shorter way for these, which rounds differently.
        if frequencies[1..].iter().all(|&frequency| frequency == 0) {
            *made = [low_bits(frequencies[0] * 8); SIZE];
        }
    }
    let columns = transposed(&rows);
    let made = columns.map(|numbers| {
        BACK.map(|factors| {
            let mut sum = BACK_COLUMNS_BIAS;
            for (factor, number) in factors.iter().zip(numbers) {
                sum = sum.wrapping_add(factor.wrapping_mul(number));
            }
            ((sum >> BACK_COLUMNS_SHIFT) + rounding.middle).clamp(0, 255)
        })
    });
    transposed(&made)
}

/// How samples of a plane become whole numbers from 0 to 255, and back.
#[derive(Clone, Copy)]
struct Scale {
    /// One step of 8-bit video in the format.
    step: f32,
    /// What is added in floats, where U and V go below 0.
    offset: f32,
}

impl Scale {
    fn new(sample: SampleFormat, is_colour: bool) -> Self {
        match sample.max_value() {
            Some(most) => Self {
                step: (f32::from(most) + 1.0) / 256.0,
                offset: 0.0,
            },
            None => Self {
                step: 1.0 / 255.0,
                offset: if is_colour { 128.0 } else { 0.0 },
            },
        }
    }

    fn byte_of(self, sample: f32) -> i32 {
        // What is no number becomes 0.
        (sample * (1.0 / self.step) + self.offset + 0.5).clamp(0.0, 255.0) as i32
    }

    fn sample_of(self, byte: i32) -> f32 {
        (byte as f32 - self.offset) * self.step
    }
}

struct Plane {
    rounding: Rounding,
    scale: Scale,
    counts: Arc<[f32]>,
    steps: Arc<[f32]>,
}

struct Shaders {
    /// The transforms in the order that they are used. The second one also rounds.
    transforms: [GpuShader; 4],
    copy: GpuShader,
    forward: Arc<[f32]>,
    back: Arc<[f32]>,
}

struct CompressBlocks {
    output: ClipInfo,
    /// `None` for planes that stay as they are.
    planes: Vec<Option<Plane>>,
    shaders: Shaders,
}

pub(crate) fn compress_blocks(clip: Clip, settings: &CompressBlocksSettings) -> Result<Clip> {
    settings.codec.validate()?;
    let output = clip.info().clone();
    output.validate()?;
    if output.layout == PlaneLayout::Rgb {
        return Err(Error::UnsupportedLayout {
            filter: NAME,
            found: PlaneLayout::Rgb,
        });
    }
    let mut made = Vec::with_capacity(output.plane_count());
    for (plane, &is_wanted) in settings.planes[..output.plane_count()].iter().enumerate() {
        let rounding = Rounding::new(settings.codec, plane > 0);
        let counts = rounding.counts.as_flattened().iter();
        // They are 2^18 at most, which floats hold.
        let counts = counts.map(|&count| count as f32).collect();
        let steps = numbers(&rounding.steps);
        made.push(is_wanted.then_some(Plane {
            rounding,
            scale: Scale::new(output.sample, plane > 0),
            counts,
            steps,
        }));
    }
    let filter = CompressBlocks {
        output,
        planes: made,
        shaders: Shaders::new(),
    };
    Ok(Clip::from_filter(vec![clip], filter))
}

/// The table that a shader reads.
fn numbers(matrix: &Matrix) -> Arc<[f32]> {
    let all = matrix.as_flattened().iter();
    all.map(|&number| number as f32).collect()
}

impl Shaders {
    fn new() -> Self {
        let first = format!(
            "
fn number(at: vec2<i32>) -> i32 {{
    let byte = plane(at) * scale() + offset() + 0.5;
    // Also takes 0 for what is no number, where `clamp` could give anything.
    var whole = 0;
    if byte > 0.0 {{ whole = i32(min(byte, 255.0)); }}
    return whole - i32(middle());
}}
{}
fn pixel(at: vec2<i32>) -> f32 {{
    return f32(low_bits((sum(at) + {}) >> {FORWARD_ROWS_SHIFT}u));
}}
",
            sum("x"),
            1 << (FORWARD_ROWS_SHIFT - 1)
        );
        // The product of a frequency and its count fits: it is at most 2^14 times 2^17. For the
        // smallest steps of JPEG, where samples go from -128 to 127, it is 2^13 times 2^18.
        let second = format!(
            "
fn number(at: vec2<i32>) -> i32 {{ return i32(numbers(at)); }}
{}
fn pixel(at: vec2<i32>) -> f32 {{
    let frequency = low_bits((sum(at) + {}) >> {FORWARD_COLUMNS_SHIFT}u);
    let place = (at.y % {SIZE}) * {SIZE} + at.x % {SIZE};
    let mean_step = i32(mean_step());
    if place == 0 && mean_step > 0 {{
        return f32((frequency + mean_step * 4) / (mean_step * 8) * mean_step);
    }}
    let size = u32(abs(frequency));
    let count = (size * u32(counts(place)) + u32(bias())) >> 21u;
    let rounded = (i32(count) * i32(steps(place))) >> u32(shift());
    return f32(low_bits(rounded * sign(frequency)));
}}
",
            sum("y"),
            1 << (FORWARD_COLUMNS_SHIFT - 1)
        );
        let third = format!(
            "
fn number(at: vec2<i32>) -> i32 {{ return i32(numbers(at)); }}
{}
fn pixel(at: vec2<i32>) -> f32 {{
    let start = at.x - at.x % {SIZE};
    var others = 0;
    for (var i = 1; i < {SIZE}; i++) {{ others |= number(vec2<i32>(start + i, at.y)); }}
    if others == 0 {{ return f32(low_bits(number(vec2<i32>(start, at.y)) * 8)); }}
    return f32(low_bits((sum(at) + {}) >> {BACK_ROWS_SHIFT}u));
}}
",
            sum("x"),
            1 << (BACK_ROWS_SHIFT - 1)
        );
        let fourth = format!(
            "
fn number(at: vec2<i32>) -> i32 {{ return i32(numbers(at)); }}
{}
fn pixel(at: vec2<i32>) -> f32 {{
    let made = ((sum(at) + {BACK_COLUMNS_BIAS}) >> {BACK_COLUMNS_SHIFT}u) + i32(middle());
    return (f32(clamp(made, 0, 255)) - offset()) * scale();
}}
",
            sum("y")
        );
        let transforms = [
            GpuShader::new(first)
                .source("plane")
                .number("scale")
                .number("offset")
                .number("middle"),
            GpuShader::new(second)
                .source("numbers")
                .number("mean_step")
                .number("bias")
                .number("shift")
                .table("counts")
                .table("steps"),
            GpuShader::new(third).source("numbers"),
            GpuShader::new(fourth)
                .source("numbers")
                .number("scale")
                .number("offset")
                .number("middle"),
        ];
        Self {
            transforms: transforms.map(|shader| shader.table("factors")),
            copy: GpuShader::new("fn pixel(at: vec2<i32>) -> f32 { return plane(at); }")
                .source("plane"),
            forward: numbers(&FORWARD),
            back: numbers(&BACK),
        }
    }
}

/// The sum of a transform along `direction`, `x` or `y`. `number` gives what it adds up.
fn sum(direction: &str) -> String {
    format!(
        "
fn low_bits(number: i32) -> i32 {{ return (number << 16u) >> 16u; }}

fn sum(at: vec2<i32>) -> i32 {{
    let row = at.{direction} % {SIZE};
    var place = at;
    var sum = 0;
    for (var i = 0; i < {SIZE}; i++) {{
        place.{direction} = at.{direction} - row + i;
        sum += i32(factors(row * {SIZE} + i)) * number(place);
    }}
    return sum;
}}
"
    )
}

impl CompressBlocks {
    fn filter<T: Sample + Into<f32>>(
        &self,
        current: &Frame,
        output: &mut FrameMut,
        to_sample: impl Fn(f32) -> T,
    ) -> Result<()> {
        for (number, plane) in self.planes.iter().enumerate() {
            let from: Vec<&[T]> = current.rows::<T>(number)?.collect();
            let mut to: Vec<&mut [T]> = output.rows_mut::<T>(number)?.collect();
            let Some(plane) = plane else {
                for (to, from) in to.iter_mut().zip(&from) {
                    to.copy_from_slice(from);
                }
                continue;
            };
            for (from, to) in from.chunks(SIZE).zip(to.chunks_mut(SIZE)) {
                for x in (0..from[0].len()).step_by(SIZE) {
                    // Blocks beyond the plane repeat its last row and column.
                    let block = std::array::from_fn(|y| {
                        let row = &from[y.min(from.len() - 1)][x..];
                        std::array::from_fn(|at| {
                            plane.scale.byte_of(row[at.min(row.len() - 1)].into())
                        })
                    });
                    let made = damage(&block, &plane.rounding);
                    for (to, made) in to.iter_mut().zip(&made) {
                        for (to, &made) in to[x..].iter_mut().zip(made) {
                            *to = to_sample(plane.scale.sample_of(made));
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

impl Filter for CompressBlocks {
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
        let current = inputs.get(0, n)?;
        interlaced::refuse(NAME, current.properties())?;
        let mut output = context.new_frame_like(current);
        match self.output.sample {
            SampleFormat::U8 => self.filter(current, &mut output, |number| number as u8)?,
            SampleFormat::F32 => self.filter(current, &mut output, |number| number)?,
            _ => self.filter(current, &mut output, |number| number as u16)?,
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for CompressBlocks {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let current = inputs.get(0, n)?;
        interlaced::refuse(NAME, current.properties())?;
        let mut work = GpuWork::new(current.properties().clone());
        let shaders = &self.shaders;
        for (number, plane) in self.planes.iter().enumerate() {
            let (input, output) = (current.plane(number), GpuWork::output(number));
            let Some(plane) = plane else {
                work.run(GpuPass::new(&shaders.copy, &output).read(&input));
                continue;
            };
            let size = self.output.plane_size(number).expect("the plane exists");
            let width = size.width.next_multiple_of(SIZE);
            let height = size.height.next_multiple_of(SIZE);
            let [first, second, third, fourth] = &shaders.transforms;
            let (rounding, scale) = (&plane.rounding, plane.scale);
            let middle = rounding.middle as f32;

            let rows = work.scratch(width, height);
            let pass = GpuPass::new(first, &rows).read(&input);
            let pass = pass.number(1.0 / scale.step).number(scale.offset);
            work.run(pass.number(middle).table(&shaders.forward));

            let frequencies = work.scratch(width, height);
            let pass = GpuPass::new(second, &frequencies).read(&rows);
            let pass = pass
                .number(rounding.mean_step.unwrap_or(0) as f32)
                .number(rounding.bias as f32)
                .number(rounding.shift as f32);
            let pass = pass.table(&plane.counts).table(&plane.steps);
            work.run(pass.table(&shaders.forward));

            let rows = work.scratch(width, height);
            let pass = GpuPass::new(third, &rows).read(&frequencies);
            work.run(pass.table(&shaders.back));

            let pass = GpuPass::new(fourth, &output).read(&rows);
            let pass = pass.number(scale.step).number(scale.offset);
            work.run(pass.number(middle).table(&shaders.back));
        }
        Ok(work)
    }
}

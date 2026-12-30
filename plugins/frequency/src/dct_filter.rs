//! `dct_filter`. After VapourSynth-DCTFilter (MIT, HolyWu).
//!
//! In each direction, taking 8 samples apart, multiplying the frequencies and putting them
//! together again is one multiplication by a matrix.

use std::f64::consts::PI;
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
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;

use crate::interlaced;

const NAME: &str = "dct_filter";

/// Rows and columns of a block.
const SIZE: usize = 8;

/// A row for each sample to make, with the factor of each sample that it comes from.
type Matrix = [[f32; SIZE]; SIZE];

/// How [`dct_filter`](crate::FrequencyExt::dct_filter) changes frequencies.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct DctFilterSettings {
    /// What to multiply each frequency by, from 0 to 1. The first one is the mean of a
    /// block, and the last one changes with every sample. A frequency gets the factor of
    /// its row times that of its column. All are 1 by default, which changes nothing
    /// but how floats are rounded.
    pub factors: [f64; 8],
    /// Which planes to filter. The others stay as they are. All by default.
    pub planes: [bool; 3],
}

impl Default for DctFilterSettings {
    fn default() -> Self {
        Self {
            factors: [1.0; SIZE],
            planes: [true; 3],
        }
    }
}

struct DctFilter {
    output: ClipInfo,
    planes: [bool; 3],
    matrix: Matrix,
    /// The matrix, row by row.
    table: Arc<[f32]>,
    rows: GpuShader,
    columns: GpuShader,
    copy: GpuShader,
}

pub(crate) fn dct_filter(clip: Clip, settings: &DctFilterSettings) -> Result<Clip> {
    let is_wrong = |factor: &&f64| !(0.0..=1.0).contains(*factor);
    if let Some(factor) = settings.factors.iter().find(is_wrong) {
        return Err(Error::InvalidArgument {
            filter: NAME,
            argument: "factors",
            reason: format!("one is {factor}, but they must be from 0 to 1"),
        });
    }
    clip.info().validate()?;
    let matrix = matrix(&settings.factors);
    let filter = DctFilter {
        output: clip.info().clone(),
        planes: settings.planes,
        matrix,
        table: matrix.as_flattened().iter().copied().collect(),
        rows: GpuShader::new(shader("plane", "x"))
            .source("plane")
            .table("matrix"),
        columns: GpuShader::new(shader("numbers", "y"))
            .source("numbers")
            .table("matrix"),
        copy: GpuShader::new("fn pixel(at: vec2<i32>) -> f32 { return plane(at); }")
            .source("plane"),
    };
    Ok(Clip::from_filter(vec![clip], filter))
}

fn matrix(factors: &[f64; SIZE]) -> Matrix {
    let wave = |frequency: usize, sample: usize| {
        let strength: f64 = if frequency == 0 { 1.0 } else { 2.0 };
        let turn = PI * (sample as f64 + 0.5) * frequency as f64 / SIZE as f64;
        (strength / SIZE as f64).sqrt() * turn.cos()
    };
    let factor = |to: usize, from: usize| {
        let all = factors.iter().enumerate();
        all.map(|(frequency, factor)| factor * wave(frequency, to) * wave(frequency, from))
            .sum::<f64>() as f32
    };
    std::array::from_fn(|to| std::array::from_fn(|from| factor(to, from)))
}

/// Multiplies by the matrix in one direction, `x` or `y`. Reads beyond the plane give its
/// last sample, as the CPU does.
fn shader(source: &str, direction: &str) -> String {
    format!(
        "
fn pixel(at: vec2<i32>) -> f32 {{
    let row = at.{direction} % {SIZE};
    var place = at;
    var sum = 0.0;
    for (var i = 0; i < {SIZE}; i++) {{
        place.{direction} = at.{direction} - row + i;
        sum += matrix(row * {SIZE} + i) * {source}(place);
    }}
    return sum;
}}
"
    )
}

/// `a` times `b`.
fn product(a: &Matrix, b: &Matrix) -> Matrix {
    let mut product = Matrix::default();
    for (row, factors) in product.iter_mut().zip(a) {
        for (factor, from) in factors.iter().zip(b) {
            for (sum, from) in row.iter_mut().zip(from) {
                *sum += factor * from;
            }
        }
    }
    product
}

impl DctFilter {
    /// `to_sample` turns a number of the sample format into a sample.
    fn filter<T: Sample + Into<f32>>(
        &self,
        current: &Frame,
        output: &mut FrameMut,
        to_sample: impl Fn(f32) -> T,
    ) -> Result<()> {
        for plane in 0..self.output.plane_count() {
            let from: Vec<&[T]> = current.rows::<T>(plane)?.collect();
            let mut to: Vec<&mut [T]> = output.rows_mut::<T>(plane)?.collect();
            if !self.planes[plane] {
                for (to, from) in to.iter_mut().zip(&from) {
                    to.copy_from_slice(from);
                }
                continue;
            }
            for (from, to) in from.chunks(SIZE).zip(to.chunks_mut(SIZE)) {
                for x in (0..from[0].len()).step_by(SIZE) {
                    let mut block = Matrix::default();
                    for (y, numbers) in block.iter_mut().enumerate() {
                        // Blocks beyond the plane repeat its last row and column.
                        let row = &from[y.min(from.len() - 1)][x..];
                        for (at, number) in numbers.iter_mut().enumerate() {
                            *number = row[at.min(row.len() - 1)].into();
                        }
                    }
                    // The matrix is symmetric, so the same one works from both sides.
                    let made = product(&self.matrix, &product(&block, &self.matrix));
                    for (to, made) in to.iter_mut().zip(&made) {
                        for (to, &made) in to[x..].iter_mut().zip(made) {
                            *to = to_sample(made);
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

impl Filter for DctFilter {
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
        // Casts hold numbers to the range of the type.
        match self.output.sample {
            SampleFormat::U8 => {
                self.filter(current, &mut output, |number| (number + 0.5) as u8)?;
            }
            SampleFormat::F32 => self.filter(current, &mut output, |number| number)?,
            sample => {
                let most = sample.max_value().unwrap_or(u16::MAX);
                self.filter(current, &mut output, |number| {
                    ((number + 0.5) as u16).min(most)
                })?;
            }
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for DctFilter {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let current = inputs.get(0, n)?;
        interlaced::refuse(NAME, current.properties())?;
        let mut work = GpuWork::new(current.properties().clone());
        for plane in 0..self.output.plane_count() {
            let (input, output) = (current.plane(plane), GpuWork::output(plane));
            if !self.planes[plane] {
                work.run(GpuPass::new(&self.copy, &output).read(&input));
                continue;
            }
            let size = self.output.plane_size(plane).expect("the plane exists");
            let numbers = work.scratch(size.width, size.height);
            let pass = GpuPass::new(&self.rows, &numbers).read(&input);
            work.run(pass.table(&self.table));
            let pass = GpuPass::new(&self.columns, &output).read(&numbers);
            work.run(pass.table(&self.table));
        }
        Ok(work)
    }
}

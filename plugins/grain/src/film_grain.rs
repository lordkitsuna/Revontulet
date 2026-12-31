//! `film_grain`: a picture made of grains, as film is. After the paper "A Stochastic Film Grain
//! Model for Resolution-Independent Rendering" by Newson, Delon and Galerne (2017), with an
//! algorithm of its own.
//!
//! Grains are discs at random places, and a point is white if any of them covers it. With `n` discs
//! of radius `r` for each unit of area, a share of `1 - exp(-n * pi * r * r)` is covered. So for
//! each brightness there is a number of discs that gives it on average. What is seen is the covered
//! part through a soft lens, a Gaussian blur.
//!
//! The picture is cut into squares of half a sample. In each, points on a regular grid are looked
//! at, and the blur runs over the shares of the squares. All up to there is done in whole numbers,
//! so that the CPU and the GPU find the same.

use std::ops::Range;
use std::ops::RangeInclusive;
use std::sync::Arc;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourRange;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::FrameProperties;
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

use crate::random;

const NAME: &str = "film_grain";

/// See [`random::seed`]. The planes use this and the next two.
const PURPOSE: u32 = 0x6a41_4e10;

const SMALLEST_RADIUS: f32 = 0.05;
const LARGEST_RADIUS: f32 = 2.0;
const LEAST_BLUR: f32 = 0.3;
const MOST_BLUR: f32 = 3.0;

/// Places in a cell, in each direction. A power of two.
const UNITS: i32 = 1024;
const UNIT_BITS: u32 = UNITS.trailing_zeros();

/// Brightnesses that are told apart.
const LEVELS: usize = 4096;
/// White would need endlessly many grains. This is how much of it they cover.
const MOST_COVERED: f64 = 0.9996;
/// The most grains in a cell. With 2.5 on average, there are more in one of a hundred million
/// cells.
const MOST_GRAINS: usize = 15;
/// Bits of the random number that decides how many grains a cell has. Floats hold them exactly.
const COUNT_BITS: u32 = 24;

/// The most points of a square in each direction, for the smallest radius.
const MOST_POINTS: usize = 14;

/// The most points in a row that one grain covers. By [`Model::points`] they are at least half a
/// radius apart, or there are no more than three in a square.
const MOST_COVERED_IN_A_ROW: i32 = 4;

/// The squares for each sample, in each direction.
const SQUARES: usize = 2;

/// On the GPU, two squares side by side share a number, or 4K would need too large a picture. The
/// right one counts this many times. No square has as many points.
const PACKED: f32 = 256.0;

/// How [`film_grain`](crate::GrainExt::film_grain) draws a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct FilmGrainSettings {
    /// The radius of the grains in samples, from 0.05 to 2. 0.1 by default. Larger grains are
    /// easier to see. They also reach farther from bright places into dark ones: at 1, a thin
    /// black line on white is gone.
    pub radius: f32,
    /// How soft the lens is that the grains are seen through: the standard deviation of a blur in
    /// samples, from 0.3 to 3. 0.8 by default. The picture gets softer with it too, and the grain
    /// weaker.
    pub blur: f32,
    /// Another number gives other grain.
    pub seed: u32,
    /// Whether all frames get their grains at the same places.
    pub is_static: bool,
}

impl Default for FilmGrainSettings {
    fn default() -> Self {
        Self {
            radius: 0.1,
            blur: 0.8,
            seed: 0,
            is_static: false,
        }
    }
}

impl FilmGrainSettings {
    fn validate(&self) -> Result<()> {
        for (argument, value, least, most) in [
            ("radius", self.radius, SMALLEST_RADIUS, LARGEST_RADIUS),
            ("blur", self.blur, LEAST_BLUR, MOST_BLUR),
        ] {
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

/// Where grains are looked for. Lengths are in units, of which [`UNITS`] make a cell.
struct Model {
    /// Cells for each sample, in each direction. They are no wider than a grain's radius, or than a
    /// sample.
    cells: i32,
    radius: i32,
    /// Points for each square, in each direction.
    points: i32,
    /// For each brightness, random numbers from which on a cell has one grain, two and so on.
    counts: Arc<[f32]>,
    /// The blur, for the squares from the one farthest to the left.
    weights: Arc<[f32]>,
}

impl Model {
    fn new(settings: &FilmGrainSettings) -> Self {
        let cells = (1.0 / settings.radius).ceil().max(1.0);
        let units = cells * UNITS as f32;
        Self {
            cells: cells as i32,
            radius: (settings.radius * units).round() as i32,
            // Farther apart, they would add grain of their own.
            points: (0.7 / settings.radius).ceil().max(2.0) as i32,
            counts: counts(f64::from(settings.radius * cells)).into(),
            weights: weights(settings.blur).into(),
        }
    }

    /// How far the blur reaches from the first square of a sample to the left, in squares.
    fn reach(&self) -> usize {
        self.weights.len() / 2 - 1
    }

    /// The width of a square.
    fn side(&self) -> i32 {
        self.cells * UNITS / SQUARES as i32
    }

    /// The distance between two points. Rounded down, so that all are the same.
    fn step(&self) -> i32 {
        self.side() / self.points
    }

    /// Where a point is in its square.
    fn point(&self, number: i32) -> i32 {
        number * self.step() + self.step() / 2
    }

    /// The cells whose grains can reach a square.
    fn cells(&self, square: i32) -> RangeInclusive<i32> {
        let start = square * self.side();
        let first = start + self.point(0) - self.radius;
        let last = start + self.point(self.points - 1) + self.radius;
        first >> UNIT_BITS..=last >> UNIT_BITS
    }

    /// The points that a grain can cover. `grain` is counted from the start of the square.
    fn near(&self, grain: i32) -> Range<i32> {
        let before = (grain - self.radius - self.step() / 2).div_euclid(self.step());
        let first = (before + 1).max(0);
        first..(first + MOST_COVERED_IN_A_ROW).min(self.points)
    }

    /// How many points of a square are covered. `level` gives the brightness of a sample.
    fn covered(&self, x: i32, y: i32, seed: u32, level: impl Fn(i32, i32) -> usize) -> u32 {
        // A row of points in each, and a point in each bit.
        let mut marks = [0_u16; MOST_POINTS];
        for cell_y in self.cells(y) {
            for cell_x in self.cells(x) {
                let bits = random::random(cell_x, cell_y, seed);
                let number = (bits >> (32 - COUNT_BITS)) as f32;
                let level = level(cell_x.div_euclid(self.cells), cell_y.div_euclid(self.cells));
                let limits = &self.counts[level * MOST_GRAINS..][..MOST_GRAINS];
                for (grain, limit) in (1..).zip(limits) {
                    if number < *limit {
                        break;
                    }
                    let place = random::mixed(bits.wrapping_add(grain));
                    let right = (place % UNITS as u32) as i32;
                    let down = (place >> (32 - UNIT_BITS)) as i32;
                    let right = cell_x * UNITS + right - x * self.side();
                    let down = cell_y * UNITS + down - y * self.side();
                    self.mark(right, down, &mut marks);
                }
            }
        }
        marks.iter().map(|row| row.count_ones()).sum()
    }

    /// Marks the points that a grain covers.
    fn mark(&self, right: i32, down: i32, marks: &mut [u16; MOST_POINTS]) {
        for row in self.near(down) {
            let far_down = self.point(row) - down;
            for column in self.near(right) {
                let far_right = self.point(column) - right;
                if far_right * far_right + far_down * far_down < self.radius * self.radius {
                    marks[row as usize] |= 1 << column;
                }
            }
        }
    }
}

/// See [`Model::counts`]. `radius` is in cells.
fn counts(radius: f64) -> Vec<f32> {
    let area = std::f64::consts::PI * radius * radius;
    let most = f64::from(1_u32 << COUNT_BITS);
    let mut counts = Vec::with_capacity(LEVELS * MOST_GRAINS);
    for level in 0..LEVELS {
        let share = level as f64 / (LEVELS - 1) as f64 * MOST_COVERED;
        // The mean number of grains in a cell.
        let mean = -(1.0 - share).ln() / area;
        // The chance of so many grains, and of so many or fewer.
        let mut chance = (-mean).exp();
        let mut sum = chance;
        for grain in 1..=MOST_GRAINS {
            counts.push((sum * most).round().min(most) as f32);
            chance *= mean / grain as f64;
            sum += chance;
        }
    }
    counts
}

/// The weights of the squares around a sample, whose middle is between two of them.
fn weights(blur: f32) -> Vec<f32> {
    let squares = SQUARES as f64;
    // Taking the mean over a square blurs too.
    let variance = f64::from(blur).powi(2) * squares * squares - 1.0 / 12.0;
    let half = (3.5 * variance.sqrt()).ceil() as usize;
    let mut weights = Vec::with_capacity(2 * half);
    for at in 0..2 * half {
        let distance = at as f64 + 0.5 - half as f64;
        weights.push((-0.5 * distance * distance / variance).exp());
    }
    let sum: f64 = weights.iter().sum();
    weights.iter().map(|weight| (weight / sum) as f32).collect()
}

/// Black, and how far white is from it, in numbers of the format.
#[derive(Clone, Copy)]
struct Levels {
    black: f32,
    reach: f32,
}

impl Levels {
    fn new(sample: SampleFormat, properties: &FrameProperties) -> Result<Self> {
        let Some(most) = sample.max_value() else {
            return Ok(Self {
                black: 0.0,
                reach: 1.0,
            });
        };
        let most = f32::from(most);
        let step = (most + 1.0) / 256.0;
        match properties.colour.range {
            ColourRange::Full => Ok(Self {
                black: 0.0,
                reach: most,
            }),
            ColourRange::Limited => Ok(Self {
                black: 16.0 * step,
                reach: 219.0 * step,
            }),
            _ => Err(Error::InvalidArgument {
                filter: NAME,
                argument: "clip",
                reason: "the frame does not state its range: set it with `set_colour`".to_owned(),
            }),
        }
    }

    /// The number of a brightness, for [`Model::counts`].
    fn level(self, sample: f32) -> usize {
        let share = (sample - self.black) * (1.0 / self.reach);
        (share.clamp(0.0, 1.0) * (LEVELS - 1) as f32 + 0.5) as usize
    }
}

struct Shaders {
    squares: GpuShader,
    rows: GpuShader,
    columns: GpuShader,
    copy: GpuShader,
}

struct FilmGrain {
    output: ClipInfo,
    seed: u32,
    is_static: bool,
    model: Model,
    shaders: Shaders,
}

pub(crate) fn film_grain(clip: Clip, settings: &FilmGrainSettings) -> Result<Clip> {
    settings.validate()?;
    let output = clip.info().clone();
    output.validate()?;
    let model = Model::new(settings);
    let filter = FilmGrain {
        output,
        seed: settings.seed,
        is_static: settings.is_static,
        shaders: Shaders::new(&model),
        model,
    };
    Ok(Clip::from_filter(vec![clip], filter))
}

impl Shaders {
    fn new(model: &Model) -> Self {
        let squares = GpuShader::new(squares_text(model))
            .source("plane")
            .number("black")
            .number("share")
            .number("seed_low")
            .number("seed_high")
            .table("counts");
        let blur = |text: String| {
            GpuShader::new(text)
                .source("squares")
                .number("black")
                .number("reach")
                .table("weights")
        };
        let points = (model.points * model.points) as f32;
        Self {
            squares,
            rows: blur(rows_text()),
            columns: blur(columns_text(points)),
            copy: GpuShader::new("fn pixel(at: vec2<i32>) -> f32 { return plane(at); }")
                .source("plane"),
        }
    }
}

/// How many points of two squares side by side are covered, as [`Model::covered`] counts them. The
/// marks are in two vectors, with two rows in each number.
fn squares_text(model: &Model) -> String {
    format!(
        "{random}
const CELLS = {cells};
const RADIUS = {radius};
const POINTS = {points};
const SIDE = {side};
const STEP = {step};

var<private> marks0: vec4<u32>;
var<private> marks1: vec4<u32>;

fn mark(grain: vec2<i32>) {{
    // Some steps more, as WGSL rounds what is below 0 up.
    let first = max((grain - RADIUS - STEP / 2 + 64 * STEP) / STEP - 63, vec2(0));
    if first.x >= POINTS {{ return; }}
    let far = first * STEP + STEP / 2 - grain;
    let far_right = far.x + vec4(0, 1, 2, 3) * STEP;
    let limits = RADIUS * RADIUS - far_right * far_right;
    for (var row = first.y; row < min(first.y + {near}, POINTS); row++) {{
        let far_down = far.y + (row - first.y) * STEP;
        let covered = vec4(far_down * far_down) < limits;
        let four = select(vec4(0u), vec4(1u, 2u, 4u, 8u), covered);
        var bits = four.x | four.y | four.z | four.w;
        // Points beyond the square drop out.
        bits = (bits << u32(first.x)) & {all}u;
        bits <<= u32(row & 1) * 16u;
        let number = vec4(row >> 1u);
        marks0 |= select(vec4(0u), vec4(bits), number == vec4(0, 1, 2, 3));
        marks1 |= select(vec4(0u), vec4(bits), number == vec4(4, 5, 6, 7));
    }}
}}

fn covered(at: vec2<i32>) -> f32 {{
    marks0 = vec4(0u);
    marks1 = vec4(0u);
    let seed = u32(seed_low()) | (u32(seed_high()) << 16u);
    let start = (at - {reach}) * SIDE;
    let first = (start + {first_point} - RADIUS) >> vec2({UNIT_BITS}u);
    let last = (start + {last_point} + RADIUS) >> vec2({UNIT_BITS}u);
    for (var y = first.y; y <= last.y; y++) {{
        for (var x = first.x; x <= last.x; x++) {{
            let bits = random(x, y, seed);
            let number = f32(bits >> {count_shift}u);
            let near = vec2<i32>(floor((vec2<f32>(vec2(x, y)) + 0.5) / f32(CELLS)));
            let brightness = clamp((plane(near) - black()) * share(), 0.0, 1.0);
            let limits = i32(brightness * {most_level:?} + 0.5) * {MOST_GRAINS};
            for (var grain = 0; grain < {MOST_GRAINS}; grain++) {{
                if number < counts(limits + grain) {{ break; }}
                let place = mixed(bits + u32(grain) + 1u);
                let grain = vec2<i32>(vec2(place % {UNITS}u, place >> {place_shift}u));
                mark(grain + vec2(x, y) * {UNITS} - start);
            }}
        }}
    }}
    let count = countOneBits(marks0) + countOneBits(marks1);
    return f32(count.x + count.y + count.z + count.w);
}}

fn pixel(at: vec2<i32>) -> f32 {{
    let left = vec2(2 * at.x, at.y);
    return covered(left) + {PACKED:?} * covered(left + vec2(1, 0));
}}
",
        random = random::TEXT,
        cells = model.cells,
        radius = model.radius,
        points = model.points,
        side = model.side(),
        step = model.step(),
        near = MOST_COVERED_IN_A_ROW,
        all = (1 << model.points) - 1,
        first_point = model.point(0),
        last_point = model.point(model.points - 1),
        count_shift = 32 - COUNT_BITS,
        most_level = (LEVELS - 1) as f32,
        place_shift = 32 - UNIT_BITS,
        reach = model.reach(),
    )
}

/// Blurs rows, and leaves one place for each sample.
fn rows_text() -> String {
    format!(
        "
fn pixel(at: vec2<i32>) -> f32 {{
    var sum = 0.0;
    for (var i = 0; i < weights_length() / 2; i++) {{
        let both = squares(at + vec2(i, 0));
        let right = floor(both / {PACKED:?});
        sum += (both - right * {PACKED:?}) * weights(2 * i) + right * weights(2 * i + 1);
    }}
    return sum;
}}
"
    )
}

/// Blurs columns, and turns numbers of `points` into samples.
fn columns_text(points: f32) -> String {
    format!(
        "
fn pixel(at: vec2<i32>) -> f32 {{
    var sum = 0.0;
    for (var i = 0; i < weights_length(); i++) {{
        sum += squares(vec2(at.x, at.y * {SQUARES} + i)) * weights(i);
    }}
    return black() + reach() * (sum / {points:?});
}}
"
    )
}

/// Fails if a frame is interlaced.
fn check_fields(properties: &FrameProperties) -> Result<()> {
    if !matches!(
        properties.field_order,
        FieldOrder::TopFirst | FieldOrder::BottomFirst
    ) {
        return Ok(());
    }
    Err(Error::InvalidArgument {
        filter: NAME,
        argument: "clip",
        reason: "it is interlaced, so rows of two moments would be mixed".to_owned(),
    })
}

impl FilmGrain {
    /// Whether a plane is drawn. U and V stay as they are.
    fn draws(&self, plane: usize) -> bool {
        plane == 0 || self.output.layout == PlaneLayout::Rgb
    }

    fn seed(&self, n: usize, plane: usize) -> u32 {
        // The grain of a clip repeats after 2^32 frames.
        let n = if self.is_static { 0 } else { n as u32 };
        random::seed(random::seed(PURPOSE + plane as u32, self.seed), n)
    }

    /// How many squares there are along a side, with those beyond the edges. An even number.
    fn squares(&self, length: usize) -> usize {
        length * SQUARES + self.model.weights.len() - SQUARES
    }

    /// The samples of a plane, from 0 to 1.
    fn drawn<T: Sample + Into<f32>>(&self, rows: &[&[T]], levels: Levels, seed: u32) -> Vec<f32> {
        let model = &self.model;
        let (width, height) = (rows[0].len(), rows.len());
        let level = |x: i32, y: i32| {
            let row = rows[y.clamp(0, height as i32 - 1) as usize];
            levels.level(row[x.clamp(0, width as i32 - 1) as usize].into())
        };
        let reach = model.reach() as i32;
        let lines = self.squares(height);
        let mut blurred = Vec::with_capacity(width * lines);
        let mut squares = vec![0.0; self.squares(width)];
        for y in 0..lines as i32 {
            for (x, square) in (0..).zip(&mut squares) {
                *square = model.covered(x - reach, y - reach, seed, level) as f32;
            }
            for x in 0..width {
                let near = squares[x * SQUARES..].iter().zip(&*model.weights);
                blurred.push(near.map(|(square, weight)| square * weight).sum::<f32>());
            }
        }
        let points = (model.points * model.points) as f32;
        let mut drawn = Vec::with_capacity(width * height);
        for y in 0..height {
            for x in 0..width {
                let near = blurred[y * SQUARES * width + x..].iter().step_by(width);
                let near = near.zip(&*model.weights);
                drawn.push(near.map(|(share, weight)| share * weight).sum::<f32>() / points);
            }
        }
        drawn
    }

    /// `to_sample` turns a number of the sample format into a sample.
    fn draw<T: Sample + Into<f32>>(
        &self,
        n: usize,
        current: &Frame,
        output: &mut FrameMut,
        to_sample: impl Fn(f32) -> T,
    ) -> Result<()> {
        let levels = Levels::new(self.output.sample, current.properties())?;
        for plane in 0..self.output.plane_count() {
            let from: Vec<&[T]> = current.rows::<T>(plane)?.collect();
            if !self.draws(plane) {
                for (to, from) in output.rows_mut::<T>(plane)?.zip(&from) {
                    to.copy_from_slice(from);
                }
                continue;
            }
            let drawn = self.drawn(&from, levels, self.seed(n, plane));
            let rows = drawn.chunks(from[0].len());
            for (to, from) in output.rows_mut::<T>(plane)?.zip(rows) {
                for (to, from) in to.iter_mut().zip(from) {
                    *to = to_sample(levels.black + levels.reach * from);
                }
            }
        }
        Ok(())
    }
}

impl Filter for FilmGrain {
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
        check_fields(current.properties())?;
        let mut output = context.new_frame_like(current);
        // White is the largest number at most, so nothing has to be cut off.
        match self.output.sample {
            SampleFormat::U8 => {
                self.draw(n, current, &mut output, |number| (number + 0.5) as u8)?;
            }
            SampleFormat::F32 => self.draw(n, current, &mut output, |number| number)?,
            _ => self.draw(n, current, &mut output, |number| (number + 0.5) as u16)?,
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for FilmGrain {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let current = inputs.get(0, n)?;
        check_fields(current.properties())?;
        let Levels { black, reach } = Levels::new(self.output.sample, current.properties())?;
        let mut work = GpuWork::new(current.properties().clone());
        let (model, shaders) = (&self.model, &self.shaders);
        for plane in 0..self.output.plane_count() {
            let (input, output) = (current.plane(plane), GpuWork::output(plane));
            if !self.draws(plane) {
                work.run(GpuPass::new(&shaders.copy, &output).read(&input));
                continue;
            }
            let size = self.output.plane_size(plane).expect("the plane exists");
            let lines = self.squares(size.height);
            let seed = self.seed(n, plane);

            let squares = work.scratch(self.squares(size.width) / 2, lines);
            let pass = GpuPass::new(&shaders.squares, &squares).read(&input);
            let pass = pass.number(black).number(1.0 / reach);
            // Two numbers that floats hold exactly.
            let pass = pass
                .number((seed & 0xffff) as f32)
                .number((seed >> 16) as f32);
            work.run(pass.table(&model.counts));

            let blurred = work.scratch(size.width, lines);
            let passes = [
                GpuPass::new(&shaders.rows, &blurred).read(&squares),
                GpuPass::new(&shaders.columns, &output).read(&blurred),
            ];
            for pass in passes {
                let pass = pass.number(black).number(reach);
                work.run(pass.table(&model.weights));
            }
        }
        Ok(work)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tables that are cut off too early would lose grains where hardly anybody would notice.
    #[test]
    fn cells_have_room_for_all_grains() {
        let settings = |radius| FilmGrainSettings {
            radius,
            ..FilmGrainSettings::default()
        };
        for radius in [0.05, 0.1, 0.34, 0.51, 0.99, 1.0, 2.0] {
            let model = Model::new(&settings(radius));
            let last = model.counts.last().expect("there are counts");
            let all = (1_u32 << COUNT_BITS) as f32;
            assert!(all - last <= 1.0, "radius {radius}: {last} of {all}");
            assert!((model.points * model.points) < PACKED as i32, "{radius}");
        }
    }
}

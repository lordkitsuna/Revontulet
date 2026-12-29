//! Random grain. The settings are close to those of AddGrain, the method is new.

use std::sync::Arc;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;

use crate::brightness;
use crate::brightness::Brightness;
use crate::near::Near;
use crate::random;
use crate::step_filter;
use crate::step_filter::Parts;
use crate::step_filter::Rule;
use crate::step_filter::Source;
use crate::step_filter::Step;
use crate::step_filter::Target;

const NAME: &str = "add_grain";

/// See [`random::seed`]. The planes use this and the next two.
const PURPOSE: u32 = 0x6a41_4e00;
/// In steps of 8-bit video.
const MAX_STRENGTH: f32 = 128.0;
/// With more, grain would reach too far to add up.
const MAX_CORRELATION: f32 = 0.9;
/// Shares of a neighbour's grain below this are left out.
const SMALLEST_SHARE: f32 = 0.001;
const MAX_LUMA_SCALING: f32 = 1000.0;

/// What grain to add.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct GrainSettings {
    /// How strong the grain is: its standard deviation in steps of 8-bit video,
    /// from 0 to 128. In floats a step is 1/255. AddGrain's `var` is the square of this. In RGB it is for
    /// all planes, which get the same grain.
    pub luma_strength: f32,
    /// The same for U and V, which get grain of their own.
    pub chroma_strength: f32,
    /// How much grain has in common with that to its left, from 0 to 0.9. More
    /// makes it coarser, and leaves the strength as it is.
    pub horizontal_correlation: f32,
    /// The same with the grain above.
    pub vertical_correlation: f32,
    /// Whether all frames get the same grain.
    pub is_static: bool,
    /// Another number gives other grain.
    pub seed: u32,
    /// Adds less grain in bright places, above all in bright frames, as
    /// adaptivegrain does. 10 is a good start, and more leaves less grain. From
    /// 0 to 1000. `None` treats all places the same.
    pub luma_scaling: Option<f32>,
}

impl Default for GrainSettings {
    fn default() -> Self {
        Self {
            luma_strength: 1.0,
            chroma_strength: 0.0,
            horizontal_correlation: 0.0,
            vertical_correlation: 0.0,
            is_static: false,
            seed: 0,
            luma_scaling: None,
        }
    }
}

fn check(argument: &'static str, value: f32, most: f32) -> Result<()> {
    if (0.0..=most).contains(&value) {
        return Ok(());
    }
    Err(Error::InvalidArgument {
        filter: NAME,
        argument,
        reason: format!("it is {value}, but must be from 0 to {most}"),
    })
}

pub(crate) fn check_luma_scaling(
    filter: &'static str,
    info: &ClipInfo,
    luma_scaling: f32,
) -> Result<()> {
    let reason = if info.layout == PlaneLayout::Rgb {
        "the clip is RGB, which has no luma: convert it to YUV".to_owned()
    } else if !(0.0..=MAX_LUMA_SCALING).contains(&luma_scaling) {
        format!("it is {luma_scaling}, but must be from 0 to {MAX_LUMA_SCALING}")
    } else {
        return Ok(());
    };
    Err(Error::InvalidArgument {
        filter,
        argument: "luma_scaling",
        reason,
    })
}

pub(crate) fn add_grain(clip: Clip, settings: &GrainSettings) -> Result<Clip> {
    check("luma_strength", settings.luma_strength, MAX_STRENGTH)?;
    check("chroma_strength", settings.chroma_strength, MAX_STRENGTH)?;
    let across = settings.horizontal_correlation;
    check("horizontal_correlation", across, MAX_CORRELATION)?;
    let down = settings.vertical_correlation;
    check("vertical_correlation", down, MAX_CORRELATION)?;
    let info = clip.info().clone();
    info.validate()?;
    if let Some(luma_scaling) = settings.luma_scaling {
        check_luma_scaling(NAME, &info, luma_scaling)?;
    }
    if settings.luma_strength == 0.0 && settings.chroma_strength == 0.0 {
        return Ok(clip);
    }
    let (mut scratch, mut steps) = (Vec::new(), Vec::new());
    let mut brightness = None;
    if let Some(luma_scaling) = settings.luma_scaling {
        let sum = brightness::add_luma_sum(&info, &mut scratch, &mut steps);
        brightness = Some((Brightness::new(&info, luma_scaling), sum));
    }
    let step = match info.sample.max_value() {
        Some(most) => (f32::from(most) + 1.0) / 256.0,
        None => 1.0 / 255.0,
    };
    let is_rgb = info.layout == PlaneLayout::Rgb;
    for plane in 0..info.plane_count() {
        let strength = if plane == 0 || is_rgb {
            settings.luma_strength
        } else {
            settings.chroma_strength
        };
        if strength == 0.0 {
            continue;
        }
        let size = info.plane_size(plane).expect("the plane exists");
        let noise = Noise {
            seed: settings.seed,
            plane: if is_rgb { 0 } else { plane },
            is_static: settings.is_static,
            table: random::normal_table(strength * step).into(),
        };
        let mut sources = vec![Source::Plane(plane)];
        let grain = if across == 0.0 && down == 0.0 {
            Grain::Fresh(noise)
        } else {
            let shares = shares(down);
            sources.push(Source::Scratch(scratch.len()));
            steps.push(Step {
                rule: Box::new(NoiseAlongRows {
                    noise,
                    shares: self::shares(across),
                }),
                sources: Vec::new(),
                target: Target::Scratch(scratch.len()),
            });
            // The first rows need grain above them.
            let mut noise_size = size;
            noise_size.height += shares.len() - 1;
            scratch.push(noise_size);
            Grain::AlongColumns(shares.into())
        };
        let brightness = brightness.map(|(brightness, sum)| {
            sources.extend([Source::Plane(0), Source::Scratch(sum)]);
            LumaShare {
                brightness,
                columns: info.width.div_ceil(size.width),
                rows: info.height.div_ceil(size.height),
            }
        });
        steps.push(Step {
            rule: Box::new(AddGrain { grain, brightness }),
            sources,
            target: Target::Plane(plane),
        });
    }
    let parts = Parts {
        name: NAME,
        output: info,
        refuses_interlaced: false,
        scratch,
        steps,
    };
    Ok(step_filter::apply(clip, parts))
}

/// What a sample takes from its own noise, that before it and so on. Each has
/// `correlation` of the share before. Together they keep the strength.
fn shares(correlation: f32) -> Vec<f32> {
    let mut shares = vec![1.0];
    let mut share = correlation;
    while share > SMALLEST_SHARE {
        shares.push(share);
        share *= correlation;
    }
    let squares: f32 = shares.iter().map(|share| share * share).sum();
    for share in &mut shares {
        *share /= squares.sqrt();
    }
    shares
}

/// Grain where no sample has anything in common with another.
struct Noise {
    seed: u32,
    plane: usize,
    is_static: bool,
    /// See [`random::normal_table`].
    table: Arc<[f32]>,
}

impl Noise {
    /// The seed of a frame, as two numbers that floats hold exactly.
    fn numbers(&self, n: usize) -> Vec<f32> {
        // The noise of a clip repeats after 2^32 frames.
        let n = if self.is_static { 0 } else { n as u32 };
        let seed = random::seed(PURPOSE + self.plane as u32, self.seed);
        let seed = random::seed(seed, n);
        vec![(seed & 0xffff) as f32, (seed >> 16) as f32]
    }

    fn at(&self, near: &Near<'_>, x: i32, y: i32) -> f32 {
        let seed = near.numbers[0] as u32 | (near.numbers[1] as u32) << 16;
        let bits = random::random(x, y, seed);
        near.table[(bits >> (32 - random::TABLE_BITS)) as usize]
    }

    /// WGSL for `noise(at)`.
    fn text() -> String {
        format!(
            "{}
fn noise(at: vec2<i32>) -> f32 {{
    let seed = u32(number0()) | (u32(number1()) << 16u);
    return table(i32(random(at.x, at.y, seed) >> {}u));
}}
",
            random::TEXT,
            32 - random::TABLE_BITS
        )
    }
}

/// Noise that has something in common with that to its left.
struct NoiseAlongRows {
    noise: Noise,
    shares: Vec<f32>,
}

impl Rule for NoiseAlongRows {
    fn made(&self, near: &Near<'_>) -> f32 {
        let (x, y) = (near.x as i32, near.y as i32);
        let mut sum = 0.0;
        for (step, share) in (0..).zip(&self.shares) {
            sum += self.noise.at(near, x - step, y) * share;
        }
        sum
    }

    fn text(&self) -> String {
        format!(
            "{}{}
fn pixel(at: vec2<i32>) -> f32 {{
    var sum = 0.0;
    for (var step = 0; step < {}; step++) {{
        sum += noise(at - vec2(step, 0)) * SHARES[step];
    }}
    return sum;
}}
",
            Noise::text(),
            shares_text(&self.shares),
            self.shares.len()
        )
    }

    fn number_count(&self) -> usize {
        2
    }

    fn numbers(&self, n: usize) -> Vec<f32> {
        self.noise.numbers(n)
    }

    fn table(&self) -> Option<Arc<[f32]>> {
        Some(Arc::clone(&self.noise.table))
    }
}

fn shares_text(shares: &[f32]) -> String {
    use std::fmt::Write;
    let mut text = format!("var<private> SHARES: array<f32, {}> = array(", shares.len());
    for share in shares {
        write!(text, "{share:?}, ").expect("writing to a string cannot fail");
    }
    text + ");\n"
}

/// Where grain comes from.
enum Grain {
    Fresh(Noise),
    /// From what [`NoiseAlongRows`] made, with these shares of the rows above.
    /// The shader has them as its table.
    AlongColumns(Arc<[f32]>),
}

/// The part of the grain that brightness leaves.
struct LumaShare {
    brightness: Brightness,
    /// Luma samples that one sample of this plane covers.
    columns: usize,
    rows: usize,
}

/// Adds grain to source 0. If it was made before, it is source 1. Then come luma
/// and its sum, if brightness counts.
struct AddGrain {
    grain: Grain,
    brightness: Option<LumaShare>,
}

impl AddGrain {
    /// The number of the source with luma.
    fn luma_source(&self) -> usize {
        match self.grain {
            Grain::Fresh(_) => 1,
            Grain::AlongColumns(_) => 2,
        }
    }
}

impl Rule for AddGrain {
    fn made(&self, near: &Near<'_>) -> f32 {
        let mut grain = match &self.grain {
            Grain::Fresh(noise) => noise.at(near, near.x as i32, near.y as i32),
            Grain::AlongColumns(shares) => {
                let mut sum = 0.0;
                for (step, share) in shares.iter().enumerate() {
                    let row = shares.len() - 1 - step;
                    sum += near.at(1, 0, row.cast_signed()) * share;
                }
                sum
            }
        };
        if let Some(luma) = &self.brightness {
            let source = self.luma_source();
            let mut sum = 0.0;
            for y in 0..luma.rows {
                for x in 0..luma.columns {
                    let x = near.x * luma.columns + x;
                    let y = near.y * luma.rows + y;
                    sum += near.sample(source, x.cast_signed(), y.cast_signed());
                }
            }
            let mean = sum / (luma.columns * luma.rows) as f32;
            let luma_sum = near.sample(source + 1, 0, 0);
            grain *= luma.brightness.share(mean, luma_sum);
        }
        near.at(0, 0, 0) + grain
    }

    fn text(&self) -> String {
        let grain = match &self.grain {
            Grain::Fresh(_) => {
                Noise::text() + "fn grain(at: vec2<i32>) -> f32 { return noise(at); }\n"
            }
            Grain::AlongColumns(shares) => format!(
                "
fn grain(at: vec2<i32>) -> f32 {{
    var sum = 0.0;
    for (var step = 0; step < {}; step++) {{
        sum += source1(at + vec2(0, {} - step)) * table(step);
    }}
    return sum;
}}
",
                shares.len(),
                shares.len() - 1
            ),
        };
        let Some(luma) = &self.brightness else {
            return grain + "fn pixel(at: vec2<i32>) -> f32 { return source0(at) + grain(at); }\n";
        };
        let source = self.luma_source();
        format!(
            "{grain}{}
fn pixel(at: vec2<i32>) -> f32 {{
    var sum = 0.0;
    for (var y = 0; y < {rows}; y++) {{
        for (var x = 0; x < {columns}; x++) {{
            sum += source{source}(at * vec2({columns}, {rows}) + vec2(x, y));
        }}
    }}
    let luma_sum = source{}(vec2(0, 0));
    return source0(at) + grain(at) * share(sum / {:?}, luma_sum);
}}
",
            luma.brightness.text(),
            source + 1,
            (luma.columns * luma.rows) as f32,
            rows = luma.rows,
            columns = luma.columns,
        )
    }

    fn number_count(&self) -> usize {
        match self.grain {
            Grain::Fresh(_) => 2,
            Grain::AlongColumns(_) => 0,
        }
    }

    fn numbers(&self, n: usize) -> Vec<f32> {
        match &self.grain {
            Grain::Fresh(noise) => noise.numbers(n),
            Grain::AlongColumns(_) => Vec::new(),
        }
    }

    fn table(&self) -> Option<Arc<[f32]>> {
        Some(match &self.grain {
            Grain::Fresh(noise) => Arc::clone(&noise.table),
            Grain::AlongColumns(shares) => Arc::clone(shares),
        })
    }
}

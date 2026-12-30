//! What the deinterlacers have in common. They keep the rows of one field, and fill
//! in the others with a guess that is held to what the fields around allow.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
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
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::SampleFormat;

use crate::bwdif;
use crate::nearby;
use crate::nearby::Nearby;
use crate::nearby::Planes;
use crate::number;
use crate::number::Exact;
use crate::number::Number;
use crate::times;
use crate::times::Moment;
use crate::yadif;

/// How to deinterlace.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct DeinterlaceSettings {
    /// Makes a frame of each field, so twice as many, and motion stays smooth. If
    /// not, the second field only helps to fill in the first. On by default.
    pub both_fields: bool,
    /// Which field comes first. `Unspecified`, the default, goes by what each frame
    /// states, and leaves progressive frames as they are. The others treat every
    /// frame as interlaced. `Progressive` is an error.
    pub order: FieldOrder,
    /// Whether the rows further up and down also decide what is allowed. Only for
    /// `yadif`. On by default: without it more details flicker less, but motion can
    /// leave combs.
    pub checks_rows: bool,
    /// A clip that another filter has deinterlaced, with as many frames as the
    /// result. Its samples are the guesses. `bwdif` still makes its own where the rows
    /// above and below differ more than the fields before and after.
    pub guide: Option<Clip>,
}

impl Default for DeinterlaceSettings {
    fn default() -> Self {
        Self {
            both_fields: true,
            order: FieldOrder::Unspecified,
            checks_rows: true,
            guide: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Method {
    Bwdif,
    Yadif { checks_rows: bool },
}

struct Deinterlace {
    name: &'static str,
    method: Method,
    input: ClipInfo,
    output: ClipInfo,
    both_fields: bool,
    order: FieldOrder,
    has_guide: bool,
    shader: GpuShader,
}

/// What to do with a frame.
struct Task {
    /// The frame to read.
    number: usize,
    moment: Moment,
    /// Whether even or odd rows are missing: 0 or 1. `None` leaves the frame as it is.
    missing: Option<usize>,
    properties: FrameProperties,
}

pub(crate) fn deinterlace(
    clip: Clip,
    name: &'static str,
    method: Method,
    settings: &DeinterlaceSettings,
) -> Result<Clip> {
    let invalid = |argument, reason: &str| Error::InvalidArgument {
        filter: name,
        argument,
        reason: reason.to_owned(),
    };
    if settings.order == FieldOrder::Progressive {
        return Err(invalid(
            "order",
            "progressive frames have no fields to separate",
        ));
    }
    let input = clip.info().clone();
    let mut output = input.clone();
    if settings.both_fields {
        output.frame_count = input
            .frame_count
            .checked_mul(2)
            .ok_or_else(|| invalid("clip", "it is too long for twice as many frames"))?;
        output.frame_rate = input
            .frame_rate
            .and_then(|rate| times::multiplied(rate, 2, 1));
    }
    let mut inputs = vec![clip];
    if let Some(guide) = &settings.guide {
        let info = guide.info();
        if info.shape() != output.shape() || info.frame_count != output.frame_count {
            let reason = format!(
                "it needs the clip's format and size, and {} frames like the result",
                output.frame_count
            );
            return Err(invalid("guide", &reason));
        }
        inputs.push(guide.clone());
    }
    let filter = Deinterlace {
        name,
        method,
        shader: shader(method, output.sample, settings.guide.is_some()),
        input,
        output,
        both_fields: settings.both_fields,
        order: settings.order,
        has_guide: settings.guide.is_some(),
    };
    Ok(Clip::from_filter(inputs, filter))
}

/// Whether the rows further up and down decide what is allowed in a missing row. The
/// originals leave them out near the edges.
fn checks_rows(method: Method, y: usize, height: usize) -> bool {
    match method {
        Method::Bwdif => y >= 2 && y + 3 <= height,
        Method::Yadif { checks_rows } => checks_rows && y != 1 && y + 2 != height,
    }
}

/// Whether a row has all rows around it that Bwdif's kernel reads.
fn is_inside(y: usize, height: usize) -> bool {
    y >= 4 && y + 5 <= height
}

/// By how much another slope has to be better: one step of whole numbers, and one of
/// 8-bit video in floats.
fn one_step(sample: SampleFormat) -> f32 {
    if sample == SampleFormat::F32 {
        1.0 / 255.0
    } else {
        1.0
    }
}

fn shader(method: Method, sample: SampleFormat, has_guide: bool) -> GpuShader {
    let (guess, checks_rows, is_bwdif) = match method {
        Method::Bwdif => (bwdif::TEXT, "y >= 2 && y + 3 <= height", true),
        Method::Yadif { checks_rows: true } => (yadif::TEXT, "y != 1 && y + 2 != height", false),
        Method::Yadif { checks_rows: false } => (yadif::TEXT, "false", false),
    };
    let numbers = number::text(sample != SampleFormat::F32);
    let one_step = one_step(sample);
    let mut text = format!(
        "
{numbers}
const ONE_STEP = Number({one_step:?});
const HAS_GUIDE = {has_guide};
struct Ways {{ up: vec2<i32>, down: vec2<i32>, is_inside: bool }}
{guess}
fn checks_rows(y: i32, height: i32) -> bool {{ return {checks_rows}; }}
fn pixel(at: vec2<i32>) -> f32 {{
    if (at.y & 1) != i32(missing()) {{ return current(at); }}
    let height = target_size().y;
    let up = vec2(0, select(1, -1, at.y > 0));
    let down = vec2(0, select(-1, 1, at.y + 1 < height));
    let c = Number(current(at + up));
    let e = Number(current(at + down));
    let one = Number(earlier(at));
    let other = Number(later(at));
    let middle = half(one + other);
    let change = abs(one - other);
    let past = half(abs(Number(before(at + up)) - c) + abs(Number(before(at + down)) - e));
    let future = half(abs(Number(after(at + up)) - c) + abs(Number(after(at + down)) - e));
    var reach = max(half(change), max(past, future));
    if {is_bwdif} && reach == Number(0) {{ return f32(middle); }}
    if checks_rows(at.y, height) {{
        let above = half(Number(earlier(at + 2 * up)) + Number(later(at + 2 * up))) - c;
        let below = half(Number(earlier(at + 2 * down)) + Number(later(at + 2 * down))) - e;
        let highest = max(max(middle - e, middle - c), min(above, below));
        let lowest = min(min(middle - e, middle - c), max(above, below));
        reach = max(reach, max(lowest, -highest));
    }}
    let ways = Ways(up, down, at.y >= 4 && at.y + 5 <= height);
    let guessed = guess(at, ways, c, e, change);
    return f32(min(max(guessed, middle - reach), middle + reach));
}}
"
    );
    if !has_guide {
        // It is never called, but the text has to be complete.
        text.push_str("fn guide(at: vec2<i32>) -> f32 { return 0.0; }\n");
    }
    let mut shader = GpuShader::new(text);
    for source in ["before", "current", "after", "earlier", "later"] {
        shader = shader.source(source);
    }
    if has_guide {
        shader = shader.source("guide");
    }
    shader.number("missing")
}

/// Makes the sample in column `x` of a missing row.
fn made<T: Exact>(
    method: Method,
    near: &Nearby<'_, T>,
    x: usize,
    place: Place,
    one_step: T::Number,
) -> T::Number {
    let nothing = T::Number::default();
    let [c, e] = nearby::at(near.current, x);
    let (one, other) = (near.earlier.here[x].number(), near.later.here[x].number());
    let middle = (one + other).half();
    let change = one.distance(other);
    let moved = |rows: [&[T]; 2]| {
        let [above, below] = nearby::at(rows, x);
        (above.distance(c) + below.distance(e)).half()
    };
    let mut reach = change
        .half()
        .most(moved(near.before))
        .most(moved(near.after));
    if method == Method::Bwdif && reach == nothing {
        return middle;
    }
    if place.checks_rows {
        let [one_above, one_below] = nearby::at(near.earlier.near, x);
        let [other_above, other_below] = nearby::at(near.later.near, x);
        let above = (one_above + other_above).half() - c;
        let below = (one_below + other_below).half() - e;
        let highest = (middle - e).most(middle - c).most(above.least(below));
        let lowest = (middle - e).least(middle - c).least(above.most(below));
        reach = reach.most(lowest).most(-highest);
    }
    let guess = match (method, near.guide) {
        (Method::Bwdif, _) if place.is_inside => bwdif::inside(near, x, change),
        (Method::Bwdif, Some(guide)) => guide[x].number(),
        (Method::Bwdif, None) => (c + e).half(),
        (Method::Yadif { .. }, _) => yadif::guess(near, x, one_step),
    };
    guess.held(middle - reach, middle + reach)
}

/// How much there is around a row.
#[derive(Clone, Copy)]
struct Place {
    checks_rows: bool,
    is_inside: bool,
}

impl Deinterlace {
    /// Frame `n` of the output is made from this one, at this moment.
    fn origin(&self, n: usize) -> (usize, Moment) {
        if self.both_fields {
            (n / 2, Moment::of(n))
        } else {
            (n, Moment::First)
        }
    }

    fn task(&self, n: usize, found: &FrameProperties) -> Result<Task> {
        let (number, moment) = self.origin(n);
        let order = match self.order {
            FieldOrder::Unspecified => found.field_order,
            order => order,
        };
        let missing =
            match (order, moment) {
                (FieldOrder::Progressive, _) => None,
                (FieldOrder::TopFirst, Moment::First)
                | (FieldOrder::BottomFirst, Moment::Second) => Some(1),
                (FieldOrder::BottomFirst, Moment::First)
                | (FieldOrder::TopFirst, Moment::Second) => Some(0),
                _ => {
                    return Err(Error::InvalidArgument {
                        filter: self.name,
                        argument: "order",
                        reason: format!("frame {number} does not state its field_order, so set it"),
                    });
                }
            };
        let mut properties = found.clone();
        properties.field_order = FieldOrder::Progressive;
        if self.both_fields {
            times::halve(&mut properties, moment, self.input.frame_rate);
        }
        Ok(Task {
            number,
            moment,
            missing,
            properties,
        })
    }

    fn make<T: Exact>(
        &self,
        read: &Read<'_>,
        missing: usize,
        output: &mut FrameMut,
        one_step: T::Number,
    ) -> Result<()> {
        let most = self.output.sample.max_value().unwrap_or(u16::MAX);
        for plane in 0..self.output.plane_count() {
            let planes = Planes {
                before: rows(read.before, plane)?,
                current: rows(read.current, plane)?,
                after: rows(read.after, plane)?,
                earlier: rows(read.earlier, plane)?,
                later: rows(read.later, plane)?,
                guide: read.guide.map(|frame| rows(frame, plane)).transpose()?,
            };
            let height = planes.current.len();
            for (y, row) in output.rows_mut::<T>(plane)?.enumerate() {
                if y % 2 != missing {
                    row.copy_from_slice(planes.current[y]);
                    continue;
                }
                let near = planes.around(y);
                let place = Place {
                    checks_rows: checks_rows(self.method, y, height),
                    is_inside: is_inside(y, height),
                };
                for (x, sample) in row.iter_mut().enumerate() {
                    let made = made(self.method, &near, x, place, one_step);
                    *sample = T::from_number(made, most);
                }
            }
        }
        Ok(())
    }
}

/// A plane as rows.
fn rows<T: Exact>(frame: &Frame, plane: usize) -> Result<Vec<&[T]>> {
    Ok(frame.rows::<T>(plane)?.collect())
}

/// The frames to read.
struct Read<'inputs> {
    before: &'inputs Frame,
    current: &'inputs Frame,
    after: &'inputs Frame,
    earlier: &'inputs Frame,
    later: &'inputs Frame,
    guide: Option<&'inputs Frame>,
}

impl Filter for Deinterlace {
    fn name(&self) -> &'static str {
        self.name
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        let (number, _) = self.origin(n);
        for offset in -1..=1 {
            requests.frame_clamped(0, number, offset);
        }
        if self.has_guide {
            requests.frame(1, n);
        }
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let current = inputs.get(0, self.origin(n).0)?;
        let task = self.task(n, current.properties())?;
        let Some(missing) = task.missing else {
            return Ok(current.with_properties(task.properties));
        };
        let mut output = context.new_frame_like(current);
        *output.properties_mut() = task.properties;
        // Frames of other colours cannot help, just like missing ones.
        let near = |offset| -> Result<&Frame> {
            let found = inputs.get_clamped(0, task.number, offset)?;
            let is_usable = found.properties().colour == current.properties().colour;
            Ok(if is_usable { found } else { current })
        };
        let (before, after) = (near(-1)?, near(1)?);
        let (earlier, later) = match task.moment {
            Moment::First => (before, current),
            Moment::Second => (current, after),
        };
        let read = Read {
            before,
            current,
            after,
            earlier,
            later,
            guide: if self.has_guide {
                Some(inputs.get(1, n)?)
            } else {
                None
            },
        };
        match self.output.sample {
            SampleFormat::U8 => self.make::<u8>(&read, missing, &mut output, 1)?,
            sample @ SampleFormat::F32 => {
                self.make::<f32>(&read, missing, &mut output, one_step(sample))?;
            }
            _ => self.make::<u16>(&read, missing, &mut output, 1)?,
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Deinterlace {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let current = inputs.get(0, self.origin(n).0)?;
        let task = self.task(n, current.properties())?;
        let Some(missing) = task.missing else {
            return Ok(GpuWork::same(&current, task.properties));
        };
        let near = |offset| -> Result<_> {
            let found = inputs.get_clamped(0, task.number, offset)?;
            let is_usable = found.properties().colour == current.properties().colour;
            Ok(if is_usable { found } else { current.clone() })
        };
        let (before, after) = (near(-1)?, near(1)?);
        let (earlier, later) = match task.moment {
            Moment::First => (&before, &current),
            Moment::Second => (&current, &after),
        };
        let guide = if self.has_guide {
            Some(inputs.get(1, n)?)
        } else {
            None
        };
        let mut work = GpuWork::new(task.properties);
        for plane in 0..self.output.plane_count() {
            let mut pass = GpuPass::new(&self.shader, &GpuWork::output(plane));
            for frame in [&before, &current, &after, earlier, later] {
                pass = pass.read(&frame.plane(plane));
            }
            if let Some(guide) = &guide {
                pass = pass.read(&guide.plane(plane));
            }
            work.run(pass.number(missing as f32));
        }
        Ok(work)
    }
}

//! Filters that only move whole fields.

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
use revontulet_api::PlaneLayout;
use revontulet_api::Rational;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;

use crate::times;
use crate::times::Moment;

/// Which frames the two fields of a new frame come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct FieldChoice {
    /// The frame that gives the rows 0, 2, 4 and so on.
    pub top: usize,
    /// The frame that gives the rows 1, 3, 5 and so on.
    pub bottom: usize,
    /// What the new frame states about itself.
    pub order: FieldOrder,
}

impl FieldChoice {
    /// A frame from the top rows of one frame and the bottom rows of another.
    #[must_use]
    pub fn new(top: usize, bottom: usize, order: FieldOrder) -> Self {
        Self { top, bottom, order }
    }
}

enum Move {
    /// Each field becomes a frame of half the height.
    Separate {
        order: FieldOrder,
    },
    /// Two frames become the fields of one.
    Weave {
        order: FieldOrder,
    },
    Choose {
        choices: Vec<FieldChoice>,
    },
}

struct FieldMoves {
    name: &'static str,
    /// What the input is.
    input: ClipInfo,
    output: ClipInfo,
    action: Move,
    /// Reads the rows of one field.
    separate: GpuShader,
    /// Puts together the rows of two fields.
    weave: GpuShader,
}

fn invalid(filter: &'static str, argument: &'static str, reason: String) -> Error {
    Error::invalid_argument(filter, argument, reason)
}

/// 0 if the top field comes first and 1 if not. `None` if that is not stated.
fn first_row(order: FieldOrder) -> Option<usize> {
    match order {
        FieldOrder::TopFirst => Some(0),
        FieldOrder::BottomFirst => Some(1),
        _ => None,
    }
}

pub(crate) fn separate_fields(clip: Clip, order: FieldOrder) -> Result<Clip> {
    const NAME: &str = "separate_fields";
    if order == FieldOrder::Progressive {
        let reason = "it has to be which field comes first".to_owned();
        return Err(invalid(NAME, "order", reason));
    }
    let input = clip.info().clone();
    let mut output = input.clone();
    // The fields of 4:2:0 need an even height themselves.
    let rows = if input.layout == PlaneLayout::Yuv420 {
        4
    } else {
        2
    };
    if !input.height.is_multiple_of(rows) {
        let reason = format!("its height is {}, no multiple of {rows}", input.height);
        return Err(invalid(NAME, "clip", reason));
    }
    output.height /= 2;
    let twice = input.frame_count.checked_mul(2);
    let twice = twice.ok_or_else(|| {
        let reason = "it is too long for twice as many frames".to_owned();
        invalid(NAME, "clip", reason)
    })?;
    output.set_frame_count(twice);
    let rate = input.frame_rate;
    output.frame_rate = rate.and_then(|rate| times::multiplied(rate, 2, 1));
    Ok(apply(clip, NAME, output, Move::Separate { order }))
}

pub(crate) fn weave_fields(clip: Clip, order: FieldOrder) -> Result<Clip> {
    const NAME: &str = "weave_fields";
    if first_row(order).is_none() {
        let reason = "it has to be which field comes first".to_owned();
        return Err(invalid(NAME, "order", reason));
    }
    let mut output = clip.info().clone();
    if !output.frame_count.is_multiple_of(2) {
        let reason = format!("it has {} frames, so one is left over", output.frame_count);
        return Err(invalid(NAME, "clip", reason));
    }
    output.set_frame_count(output.frame_count / 2);
    if output.layout == PlaneLayout::Yuv420 && !output.height.is_multiple_of(2) {
        let reason = format!("its height is {}, which is odd in 4:2:0", output.height);
        return Err(invalid(NAME, "clip", reason));
    }
    // No overflow: the result is checked against the largest height.
    output.height = output.height.saturating_mul(2);
    output.validate()?;
    let rate = output.frame_rate;
    output.frame_rate = rate.and_then(|rate| times::multiplied(rate, 1, 2));
    Ok(apply(clip, NAME, output, Move::Weave { order }))
}

pub(crate) fn choose_fields(
    clip: Clip,
    choices: Vec<FieldChoice>,
    frame_rate: Option<Rational>,
) -> Result<Clip> {
    const NAME: &str = "choose_fields";
    let mut output = clip.info().clone();
    for (n, choice) in choices.iter().enumerate() {
        let last = choice.top.max(choice.bottom);
        if last >= output.frame_count {
            let reason = format!(
                "number {n} asks for frame {last}, but the clip has {} frames",
                output.frame_count
            );
            return Err(invalid(NAME, "choices", reason));
        }
    }
    output.set_frame_count(choices.len());
    output.frame_rate = frame_rate;
    output.validate()?;
    Ok(apply(clip, NAME, output, Move::Choose { choices }))
}

fn apply(clip: Clip, name: &'static str, output: ClipInfo, action: Move) -> Clip {
    let separate = "
fn pixel(at: vec2<i32>) -> f32 { return source(vec2(at.x, 2 * at.y + i32(row()))); }
";
    let weave = "
fn pixel(at: vec2<i32>) -> f32 {
    let from_row = at.y / i32(shrink());
    if (at.y & 1) == 0 { return top(vec2(at.x, from_row)); }
    return bottom(vec2(at.x, from_row));
}
";
    let filter = FieldMoves {
        name,
        input: clip.info().clone(),
        output,
        action,
        separate: GpuShader::new(separate).source("source").number("row"),
        weave: GpuShader::new(weave)
            .source("top")
            .source("bottom")
            .number("shrink"),
    };
    Clip::from_filter(vec![clip], filter)
}

/// Which frames and rows make a frame.
enum Plan {
    /// Every second row of a frame, from this one on.
    Separate { frame: usize, row: usize },
    /// Rows of two frames in turn. If those are fields, all their rows, and if not
    /// every second one.
    Weave {
        top: usize,
        bottom: usize,
        are_fields: bool,
    },
}

impl FieldMoves {
    /// The first and last input frame of frame `n`.
    fn frames(&self, n: usize) -> [usize; 2] {
        match &self.action {
            Move::Separate { .. } => [n / 2; 2],
            Move::Weave { .. } => [2 * n, 2 * n + 1],
            Move::Choose { choices } => [choices[n].top, choices[n].bottom],
        }
    }

    /// How to make frame `n`. `found` has the properties of its [`frames`](Self::frames).
    fn plan(&self, n: usize, found: [&FrameProperties; 2]) -> Result<(Plan, FrameProperties)> {
        let [one, other] = self.frames(n);
        let mut properties = found[0].clone();
        if found[0].colour != found[1].colour {
            let reason = format!("frames {one} and {other} state different colours");
            return Err(invalid(self.name, "clip", reason));
        }
        let plan = match &self.action {
            Move::Separate { order } => {
                let order = match order {
                    FieldOrder::Unspecified => found[0].field_order,
                    &order => order,
                };
                let first = first_row(order).ok_or_else(|| {
                    let reason = format!("frame {one} states {order:?}, not which field is first");
                    invalid(self.name, "order", reason)
                })?;
                let moment = Moment::of(n);
                times::halve(&mut properties, moment, self.input.frame_rate);
                properties.field_order = FieldOrder::Progressive;
                let row = if moment == Moment::First {
                    first
                } else {
                    1 - first
                };
                Plan::Separate { frame: one, row }
            }
            &Move::Weave { order } => {
                let durations = found[0].duration.zip(found[1].duration);
                properties.duration = durations.and_then(|(one, other)| times::sum(one, other));
                properties.field_order = order;
                let (top, bottom) = if order == FieldOrder::TopFirst {
                    (one, other)
                } else {
                    (other, one)
                };
                Plan::Weave {
                    top,
                    bottom,
                    are_fields: true,
                }
            }
            Move::Choose { choices } => {
                properties.field_order = choices[n].order;
                if let Some(rate) = self.output.frame_rate {
                    properties.timestamp = times::time_of(n, rate);
                    properties.duration = times::length(rate);
                }
                Plan::Weave {
                    top: one,
                    bottom: other,
                    are_fields: false,
                }
            }
        };
        properties.scale_pixels(self.input.shape(), self.output.shape());
        Ok((plan, properties))
    }

    fn make<T: Sample>(&self, plan: &Plan, inputs: &Inputs, output: &mut FrameMut) -> Result<()> {
        for plane in 0..self.output.plane_count() {
            let to_rows = output.rows_mut::<T>(plane)?;
            match *plan {
                Plan::Separate { frame, row } => {
                    let from_rows = inputs.get(0, frame)?.rows::<T>(plane)?;
                    for (to, from) in to_rows.zip(from_rows.skip(row).step_by(2)) {
                        to.copy_from_slice(from);
                    }
                }
                Plan::Weave {
                    top,
                    bottom,
                    are_fields,
                } => {
                    let step = if are_fields { 1 } else { 2 };
                    let odd = step - 1;
                    let mut tops = inputs.get(0, top)?.rows::<T>(plane)?.step_by(step);
                    let bottoms = inputs.get(0, bottom)?.rows::<T>(plane)?;
                    let mut bottoms = bottoms.skip(odd).step_by(step);
                    for (y, to) in to_rows.enumerate() {
                        let from = if y % 2 == 0 {
                            tops.next()
                        } else {
                            bottoms.next()
                        };
                        to.copy_from_slice(from.expect("both have rows for all of the output"));
                    }
                }
            }
        }
        Ok(())
    }
}

impl Filter for FieldMoves {
    fn name(&self) -> &'static str {
        self.name
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        let [one, other] = self.frames(n);
        requests.frame(0, one);
        if other != one {
            requests.frame(0, other);
        }
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let [one, other] = self.frames(n);
        let (one, other) = (inputs.get(0, one)?, inputs.get(0, other)?);
        let (plan, properties) = self.plan(n, [one.properties(), other.properties()])?;
        let mut output = context.new_frame_like(one);
        *output.properties_mut() = properties;
        match self.output.sample {
            SampleFormat::U8 => self.make::<u8>(&plan, inputs, &mut output)?,
            SampleFormat::F32 => self.make::<f32>(&plan, inputs, &mut output)?,
            _ => self.make::<u16>(&plan, inputs, &mut output)?,
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for FieldMoves {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let [one, other] = self.frames(n);
        let (one, other) = (inputs.get(0, one)?, inputs.get(0, other)?);
        let (plan, properties) = self.plan(n, [one.properties(), other.properties()])?;
        let mut work = GpuWork::new(properties);
        for plane in 0..self.output.plane_count() {
            let target = GpuWork::output(plane);
            work.run(match plan {
                Plan::Separate { row, .. } => GpuPass::new(&self.separate, &target)
                    .read(&one.plane(plane))
                    .number(row as f32),
                Plan::Weave {
                    top,
                    bottom,
                    are_fields,
                } => GpuPass::new(&self.weave, &target)
                    .read(&inputs.get(0, top)?.plane(plane))
                    .read(&inputs.get(0, bottom)?.plane(plane))
                    .number(if are_fields { 2.0 } else { 1.0 }),
            });
        }
        Ok(work)
    }
}

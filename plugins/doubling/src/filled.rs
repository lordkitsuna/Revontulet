//! The filter around each way to fill in rows.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::GpuFilter;
use revontulet_api::GpuInputs;
use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;

use crate::FilledRows;
use crate::KeptField;
use crate::kept::Content;
use crate::kept::Kept;
use crate::plan::Plan;

/// A way to fill in rows.
pub(crate) trait Method: Send + Sync + 'static {
    /// The name of the filter.
    const NAME: &'static str;
    /// The samples that it can calculate with.
    type Pictures: Default;

    /// Makes all missing rows, one after the other.
    fn fill_bytes(&self, plane: usize, kept: &Kept<'_, u8>) -> Vec<u8>;
    /// The same for more than 8 bits.
    fn fill_words(&self, plane: usize, kept: &Kept<'_, u16>) -> Vec<u16>;
    /// The same for floats.
    fn fill_floats(&self, plane: usize, kept: &Kept<'_, f32>) -> Vec<f32>;

    /// Adds the passes that make one plane of the output, all of its rows. `pictures` starts
    /// empty for each frame, and is for what planes can share.
    fn run(&self, work: &mut GpuWork, plane: usize, input: &Input, pictures: &mut Self::Pictures);
}

/// A plane on the GPU, to read with [`kept::text`](crate::kept::text).
pub(crate) struct Input {
    pub picture: GpuPicture,
    pub field: KeptField,
    /// The same plane of a finished clip that shows what to make, if there is one.
    pub guide: Option<GpuPicture>,
    /// Samples in a row, and how many rows are there.
    pub size: (usize, usize),
}

struct Filled<M> {
    plan: Plan,
    method: M,
    copy: GpuShader,
    has_guide: bool,
}

/// `method` gets what the output is. `guide` has to be like the output.
pub(crate) fn filled<M: Method>(
    clip: Clip,
    guide: Option<Clip>,
    rows: &FilledRows,
    method: impl FnOnce(&ClipInfo) -> M,
) -> Result<Clip> {
    let plan = Plan::try_new(M::NAME, clip.info(), rows)?;
    if let Some(guide) = &guide {
        let (found, needed) = (guide.info(), &plan.output);
        if (found.shape(), found.frame_count) != (needed.shape(), needed.frame_count) {
            return Err(Error::invalid_argument(
                M::NAME,
                "fallback",
                format!(
                    "it has {} frames of {:?}, but the result has {} of {:?}",
                    found.frame_count,
                    found.shape(),
                    needed.frame_count,
                    needed.shape()
                ),
            ));
        }
    }
    let filter = Filled {
        has_guide: guide.is_some(),
        method: method(&plan.output),
        plan,
        copy: GpuShader::new("fn pixel(at: vec2<i32>) -> f32 { return plane(at); }")
            .source("plane"),
    };
    let clips = std::iter::once(clip).chain(guide).collect();
    Ok(Clip::from_filter(clips, filter))
}

impl<M: Method> Filled<M> {
    fn fill<T: Sample>(
        &self,
        input: &Frame,
        guide: Option<&Frame>,
        field: KeptField,
        output: &mut FrameMut,
        fill: impl Fn(&M, usize, &Kept<'_, T>) -> Vec<T>,
    ) -> Result<()> {
        let content = self.plan.content();
        for plane in 0..self.plan.output.plane_count() {
            if !self.plan.changes(plane) {
                for (to, from) in output.rows_mut::<T>(plane)?.zip(input.rows::<T>(plane)?) {
                    to.copy_from_slice(from);
                }
                continue;
            }
            if content == Content::Columns {
                fill_columns(input, guide, plane, field, output, |kept| {
                    fill(&self.method, plane, kept)
                })?;
                continue;
            }
            let kept = Kept::read(input, guide, plane, field, content)?;
            let made = fill(&self.method, plane, &kept);
            let mut made = made.chunks_exact(kept.rows[0].len());
            let mut there = kept.rows.iter();
            for (y, to) in output.rows_mut::<T>(plane)?.enumerate() {
                let from = if y % 2 == field.first_row() {
                    there.next().copied()
                } else {
                    made.next()
                };
                to.copy_from_slice(from.expect("both fields have as many rows"));
            }
        }
        Ok(())
    }
}

/// Fills in the columns of a plane, which `fill` gets as rows.
fn fill_columns<T: Sample>(
    input: &Frame,
    guide: Option<&Frame>,
    plane: usize,
    field: KeptField,
    output: &mut FrameMut,
    fill: impl Fn(&Kept<'_, T>) -> Vec<T>,
) -> Result<()> {
    let rows: Vec<&[T]> = input.rows::<T>(plane)?.collect();
    let (width, height) = (rows[0].len(), rows.len());
    let mut turned = Vec::with_capacity(width * height);
    for x in 0..width {
        turned.extend(rows.iter().map(|row| row[x]));
    }
    let mut turned_guide = Vec::new();
    if let Some(guide) = guide {
        let rows: Vec<&[T]> = guide.rows::<T>(plane)?.collect();
        for x in (1 - field.first_row()..2 * width).step_by(2) {
            turned_guide.extend(rows.iter().map(|row| row[x]));
        }
    }
    let made = fill(&Kept {
        rows: turned.chunks_exact(height).collect(),
        field,
        guide: turned_guide.chunks_exact(height).collect(),
    });
    let (even, odd) = match field {
        KeptField::Top => (&turned, &made),
        KeptField::Bottom => (&made, &turned),
    };
    for (y, to) in output.rows_mut::<T>(plane)?.enumerate() {
        for (x, pair) in to.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            *pair = [even[x * height + y], odd[x * height + y]];
        }
    }
    Ok(())
}

impl<M: Method> Filter for Filled<M> {
    fn name(&self) -> &'static str {
        M::NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.plan.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, self.plan.origin(n));
        if self.has_guide {
            requests.frame(1, n);
        }
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let input = inputs.get(0, self.plan.origin(n))?;
        let mut task = self.plan.task(n, input.properties())?;
        let properties = &mut task.properties;
        properties.scale_pixels(input.shape(), self.plan.output.shape());
        let Some(field) = task.kept else {
            return Ok(input.with_properties(task.properties));
        };
        let guide = if self.has_guide {
            let guide = inputs.get(1, n)?;
            self.plan.check_guide(guide.properties())?;
            Some(guide)
        } else {
            None
        };
        let mut output = context.new_frame();
        *output.properties_mut() = task.properties;
        match self.plan.output.sample {
            SampleFormat::U8 => self.fill(input, guide, field, &mut output, M::fill_bytes)?,
            SampleFormat::F32 => self.fill(input, guide, field, &mut output, M::fill_floats)?,
            _ => self.fill(input, guide, field, &mut output, M::fill_words)?,
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl<M: Method> GpuFilter for Filled<M> {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let frame = inputs.get(0, self.plan.origin(n))?;
        let mut task = self.plan.task(n, frame.properties())?;
        let properties = &mut task.properties;
        properties.scale_pixels(frame.shape(), self.plan.output.shape());
        let Some(field) = task.kept else {
            return Ok(GpuWork::same(&frame, task.properties));
        };
        let guide = if self.has_guide {
            let guide = inputs.get(1, n)?;
            self.plan.check_guide(guide.properties())?;
            Some(guide)
        } else {
            None
        };
        let mut work = GpuWork::new(task.properties);
        let mut pictures = M::Pictures::default();
        for plane in 0..self.plan.output.plane_count() {
            let picture = frame.plane(plane);
            if self.plan.changes(plane) {
                let size = self
                    .plan
                    .output
                    .plane_size(plane)
                    .expect("the plane exists");
                let input = Input {
                    picture,
                    field,
                    guide: guide.as_ref().map(|guide| guide.plane(plane)),
                    size: if self.plan.content() == Content::Columns {
                        (size.height, size.width / 2)
                    } else {
                        (size.width, size.height / 2)
                    },
                };
                self.method.run(&mut work, plane, &input, &mut pictures);
            } else {
                work.run(GpuPass::new(&self.copy, &GpuWork::output(plane)).read(&picture));
            }
        }
        Ok(work)
    }
}

//! Cutting off the edges.

use std::ops::Range;
use std::ops::RangeBounds;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::Inputs;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;

use crate::chroma_grid;
use crate::frame_range;

const NAME: &str = "crop";

pub(crate) fn crop(
    clip: Clip,
    columns: &impl RangeBounds<usize>,
    rows: &impl RangeBounds<usize>,
) -> Result<Clip> {
    let mut output = clip.info().clone();
    let columns = frame_range::resolve(columns, output.width, NAME, "columns")?;
    let rows = frame_range::resolve(rows, output.height, NAME, "rows")?;
    let step = chroma_grid::subsampling(output.layout);
    check_step(&columns, step.width, output.width, "columns")?;
    check_step(&rows, step.height, output.height, "rows")?;
    output.width = columns.len();
    output.height = rows.len();
    let filter = Crop {
        output,
        left: columns.start,
        top: rows.start,
    };
    Ok(Clip::from_filter(vec![clip], filter))
}

/// Fails if an edge of `kept` lies inside a chroma sample.
fn check_step(kept: &Range<usize>, step: usize, size: usize, argument: &'static str) -> Result<()> {
    // The last chroma sample may cover fewer luma samples than the others.
    let ends_well = kept.end == size || kept.end.is_multiple_of(step);
    if kept.start.is_multiple_of(step) && ends_well {
        return Ok(());
    }
    Err(Error::InvalidArgument {
        filter: NAME,
        argument,
        reason: format!(
            "{}..{} cuts through a chroma sample: both ends must be multiples of {step}",
            kept.start, kept.end
        ),
    })
}

struct Crop {
    output: ClipInfo,
    left: usize,
    top: usize,
}

impl Crop {
    /// The field order after cutting off the top.
    fn field_order(&self, order: FieldOrder) -> Result<FieldOrder> {
        let swapped = match order {
            FieldOrder::TopFirst => FieldOrder::BottomFirst,
            FieldOrder::BottomFirst => FieldOrder::TopFirst,
            other => return Ok(other),
        };
        let step = chroma_grid::subsampling(self.output.layout).height;
        let chroma_is_swapped = !(self.top / step).is_multiple_of(2);
        match (!self.top.is_multiple_of(2), chroma_is_swapped) {
            (false, false) => Ok(order),
            (true, true) => Ok(swapped),
            _ => Err(Error::InvalidArgument {
                filter: NAME,
                argument: "rows",
                reason: format!(
                    "the frame is interlaced, so the first row must be a multiple of {}",
                    step * 2
                ),
            }),
        }
    }

    fn copy<T: Sample>(&self, source: &Frame, output: &mut FrameMut) -> Result<()> {
        let step = chroma_grid::subsampling(self.output.layout);
        for plane in 0..self.output.plane_count() {
            let (left, top) = match plane {
                0 => (self.left, self.top),
                _ => (self.left / step.width, self.top / step.height),
            };
            let rows = source.rows::<T>(plane)?.skip(top);
            for (to, from) in output.rows_mut::<T>(plane)?.zip(rows) {
                to.copy_from_slice(&from[left..left + to.len()]);
            }
        }
        Ok(())
    }
}

impl Filter for Crop {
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
        let source = inputs.get(0, n)?;
        let mut output = context.new_frame_like(source);
        output.properties_mut().field_order = self.field_order(source.properties().field_order)?;
        match self.output.sample {
            SampleFormat::U8 => self.copy::<u8>(source, &mut output)?,
            SampleFormat::F32 => self.copy::<f32>(source, &mut output)?,
            _ => self.copy::<u16>(source, &mut output)?,
        }
        Ok(output.finish())
    }
}

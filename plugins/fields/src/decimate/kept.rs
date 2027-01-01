//! The frames that stay.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::GpuFilter;
use revontulet_api::GpuInputs;
use revontulet_api::GpuPass;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::HdrMetadata;
use revontulet_api::Inputs;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;

use super::settings::NAME;
use crate::times;

struct Kept {
    output: ClipInfo,
    /// Frames in a cycle.
    cycle: usize,
    /// Complete cycles in the clip.
    cycles: usize,
    choice: GpuShader,
}

/// Where a frame of the output comes from.
enum Origin {
    /// The frame at `place` of a cycle, or the next one if that or an earlier one goes.
    Cycle { cycle: usize, place: usize },
    /// The last cycle is not complete, so its frames stay.
    Rest { frame: usize },
}

/// `cycles` says which frame of each cycle of `clip` goes.
pub(crate) fn kept(clip: Clip, cycles: Clip, cycle: usize) -> Clip {
    let mut output = clip.info().clone();
    let count = cycles.info().frame_count;
    output.set_frame_count(output.frame_count - count);
    output.frame_rate = output.frame_rate.and_then(|rate| {
        times::multiplied(
            rate,
            i64::try_from(cycle - 1).ok()?,
            i64::try_from(cycle).ok()?,
        )
    });
    let filter = Kept {
        output,
        cycle,
        cycles: count,
        choice: GpuShader::new(
            "
fn pixel(at: vec2<i32>) -> f32 {
    if place() < dropped(vec2(0, 0)) { return one(at); }
    return next(at);
}
",
        )
        .source("one")
        .source("next")
        .source("dropped")
        .number("place"),
    };
    Clip::from_filter(vec![clip, cycles], filter)
}

impl Kept {
    fn origin(&self, n: usize) -> Origin {
        let kept = self.cycle - 1;
        let (cycle, place) = (n / kept, n % kept);
        if cycle < self.cycles {
            Origin::Cycle { cycle, place }
        } else {
            Origin::Rest {
                frame: n + self.cycles,
            }
        }
    }

    /// The properties of the frame that is shown at `place`: that one of its cycle or the
    /// next. It shares the time of the cycle equally with the others.
    fn properties(&self, place: usize, cycle: &[&FrameProperties]) -> Result<FrameProperties> {
        let (one, next) = (cycle[place], cycle[place + 1]);
        if one.colour != next.colour {
            return Err(Error::invalid_argument(
                NAME,
                "clip",
                "two frames of a cycle state different colours",
            ));
        }
        let mut properties = one.clone();
        // On the GPU nothing here knows which of the two it is.
        properties.picture_type = None;
        if one.field_order != next.field_order {
            properties.field_order = FieldOrder::Unspecified;
        }
        if one.hdr != next.hdr {
            // Only what is known to be true of both.
            properties.hdr = HdrMetadata::default();
            if one.hdr.mastering_display == next.hdr.mastering_display {
                properties.hdr.mastering_display = one.hdr.mastering_display;
            }
            if one.hdr.content_light == next.hdr.content_light {
                properties.hdr.content_light = one.hdr.content_light;
            }
        }
        let whole = cycle
            .iter()
            .map(|frame| frame.duration)
            .reduce(|sum, more| times::sum(sum?, more?))
            .flatten();
        properties.duration = whole
            .and_then(|whole| times::multiplied(whole, 1, i64::try_from(self.cycle - 1).ok()?));
        let length = properties
            .duration
            .or_else(|| times::length(self.output.frame_rate?));
        properties.timestamp = cycle[0].timestamp.and_then(|start| {
            if place == 0 {
                return Some(start);
            }
            let passed = times::multiplied(length?, i64::try_from(place).ok()?, 1)?;
            times::sum(start, passed)
        });
        Ok(properties)
    }
}

impl Filter for Kept {
    fn name(&self) -> &'static str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        match self.origin(n) {
            Origin::Cycle { cycle, .. } => {
                // All of them, for their times. The other frames of the cycle need them too.
                for place in 0..self.cycle {
                    requests.frame(0, cycle * self.cycle + place);
                }
                requests.frame(1, cycle);
            }
            Origin::Rest { frame } => requests.frame(0, frame),
        }
    }

    fn render(&self, n: usize, inputs: &Inputs, _context: &RenderContext<'_>) -> Result<Frame> {
        let (cycle, place) = match self.origin(n) {
            Origin::Cycle { cycle, place } => (cycle, place),
            Origin::Rest { frame } => return Ok(inputs.get(0, frame)?.clone()),
        };
        let mut frames = Vec::with_capacity(self.cycle);
        for place in 0..self.cycle {
            frames.push(inputs.get(0, cycle * self.cycle + place)?);
        }
        let stated: Vec<_> = frames.iter().map(|frame| frame.properties()).collect();
        let properties = self.properties(place, &stated)?;
        let cycle = inputs.get(1, cycle)?;
        let dropped = cycle.rows::<f32>(0)?.next().expect("it has a row")[0];
        let chosen = if (place as f32) < dropped {
            frames[place]
        } else {
            frames[place + 1]
        };
        Ok(chosen.with_properties(properties))
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Kept {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let (cycle, place) = match self.origin(n) {
            Origin::Cycle { cycle, place } => (cycle, place),
            Origin::Rest { frame } => {
                let frame = inputs.get(0, frame)?;
                return Ok(GpuWork::same(&frame, frame.properties().clone()));
            }
        };
        let mut frames = Vec::with_capacity(self.cycle);
        for place in 0..self.cycle {
            frames.push(inputs.get(0, cycle * self.cycle + place)?);
        }
        let stated: Vec<_> = frames.iter().map(|frame| frame.properties()).collect();
        let properties = self.properties(place, &stated)?;
        let cycle = inputs.get(1, cycle)?;
        let mut work = GpuWork::new(properties);
        for plane in 0..self.output.plane_count() {
            let pass = GpuPass::new(&self.choice, &GpuWork::output(plane));
            let pass = pass
                .read(&frames[place].plane(plane))
                .read(&frames[place + 1].plane(plane));
            work.run(pass.read(&cycle.plane(0)).number(place as f32));
        }
        Ok(work)
    }
}

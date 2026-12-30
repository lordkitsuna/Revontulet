//! `dfttest`. After VapourSynth-DFTTest (GPL-3.0-or-later).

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
use revontulet_api::GpuPicture;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;

use crate::plan::Plan;
use crate::plane::Worker;
use crate::settings::DfttestSettings;
use crate::settings::NAME;
use crate::shaders::Shaders;

struct Dfttest {
    output: ClipInfo,
    planes: [bool; 3],
    /// How many frames before and after to look at.
    reach: isize,
    plan: Plan,
    shaders: Shaders,
}

pub(crate) fn dfttest(clip: Clip, settings: &DfttestSettings) -> Result<Clip> {
    settings.check()?;
    clip.info().validate()?;
    let plan = Plan::new(settings);
    let filter = Dfttest {
        output: clip.info().clone(),
        planes: settings.planes,
        reach: isize::try_from(settings.frames).expect("there are few"),
        shaders: Shaders::new(&plan),
        plan,
    };
    Ok(Clip::from_filter(vec![clip], filter))
}

fn is_interlaced(properties: &FrameProperties) -> bool {
    matches!(
        properties.field_order,
        FieldOrder::TopFirst | FieldOrder::BottomFirst
    )
}

fn refuse_interlaced(current: &FrameProperties) -> Result<()> {
    if is_interlaced(current) {
        return Err(Error::InvalidArgument {
            filter: NAME,
            argument: "clip",
            reason: "it is interlaced, so rows of two moments would be mixed".to_owned(),
        });
    }
    Ok(())
}

/// Whether a frame can help the current one.
fn is_usable(nearby: &FrameProperties, current: &FrameProperties) -> bool {
    !is_interlaced(nearby) && nearby.colour == current.colour
}

impl Dfttest {
    /// What turns samples into steps of 8-bit video.
    fn scale(&self) -> f32 {
        let steps = |most: u16| 256.0 / (f32::from(most) + 1.0);
        self.output.sample.max_value().map_or(255.0, steps)
    }

    /// `to_sample` turns a number of the sample format into a sample.
    fn filter<T: Sample + Into<f32>>(
        &self,
        frames: &[&Frame],
        output: &mut FrameMut,
        to_sample: impl Fn(f32) -> T,
    ) -> Result<()> {
        let current = frames[frames.len() / 2];
        let mut worker = Worker::new(&self.plan);
        for plane in 0..self.output.plane_count() {
            if !self.planes[plane] {
                for (to, from) in output.rows_mut::<T>(plane)?.zip(current.rows::<T>(plane)?) {
                    to.copy_from_slice(from);
                }
                continue;
            }
            let mut rows = Vec::with_capacity(frames.len());
            for frame in frames {
                rows.push(frame.rows::<T>(plane)?.collect::<Vec<_>>());
            }
            let made = worker.filter(&rows, self.scale());
            let made_rows = made.chunks_exact(rows[0][0].len());
            for (to, made) in output.rows_mut::<T>(plane)?.zip(made_rows) {
                for (to, made) in to.iter_mut().zip(made) {
                    *to = to_sample(made / self.scale());
                }
            }
        }
        Ok(())
    }
}

impl Filter for Dfttest {
    fn name(&self) -> &'static str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        for offset in -self.reach..=self.reach {
            requests.frame_clamped(0, n, offset);
        }
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let current = inputs.get(0, n)?;
        refuse_interlaced(current.properties())?;
        let mut frames = Vec::with_capacity(self.plan.frames);
        for offset in -self.reach..=self.reach {
            let found = inputs.get_clamped(0, n, offset)?;
            let is_usable = is_usable(found.properties(), current.properties());
            frames.push(if is_usable { found } else { current });
        }
        let mut output = context.new_frame_like(current);
        // Casts hold numbers to the range of the type.
        match self.output.sample {
            SampleFormat::U8 => self.filter(&frames, &mut output, |number| (number + 0.5) as u8)?,
            SampleFormat::F32 => self.filter(&frames, &mut output, |number| number)?,
            sample => {
                let most = sample.max_value().unwrap_or(u16::MAX);
                self.filter(&frames, &mut output, |number| {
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

impl GpuFilter for Dfttest {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let current = inputs.get(0, n)?;
        refuse_interlaced(current.properties())?;
        let mut frames = Vec::with_capacity(self.plan.frames);
        for offset in -self.reach..=self.reach {
            let found = inputs.get_clamped(0, n, offset)?;
            let is_usable = is_usable(found.properties(), current.properties());
            frames.push(if is_usable { found } else { current.clone() });
        }
        let mut work = GpuWork::new(current.properties().clone());
        let mut scratch = None;
        for plane in 0..self.output.plane_count() {
            let output = GpuWork::output(plane);
            if !self.planes[plane] {
                self.shaders.copy(&mut work, &current.plane(plane), &output);
                continue;
            }
            let size = self.output.plane_size(plane).expect("the plane exists");
            let planes: Vec<GpuPicture> = frames.iter().map(|frame| frame.plane(plane)).collect();
            self.shaders.filter(
                &mut work,
                &planes,
                size,
                &output,
                self.scale(),
                &mut scratch,
            );
        }
        Ok(work)
    }
}

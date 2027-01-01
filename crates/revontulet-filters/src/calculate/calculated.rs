//! The filter that runs formulas.

use std::collections::BTreeSet;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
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
use revontulet_api::Sample;
use revontulet_api::SampleFormat;

use crate::resize;

use super::formula::Formula;
use super::formula::PlaneFormulas;
use super::plane_program::PlaneProgram;
use super::plane_program::PlaneSource;
use super::plane_program::Samples;
use super::program::Place;
use super::read::Source;

struct Calculated {
    name: &'static str,
    info: ClipInfo,
    /// `None` leaves a plane as it is.
    planes: Vec<Option<PlaneProgram>>,
    copy: GpuShader,
}

/// What a filter that is made of formulas gives.
pub(crate) struct Parts<'formulas> {
    pub name: &'static str,
    /// The format of the result. Its frames state what those of the first clip do.
    pub output: ClipInfo,
    /// One for each plane. `None` leaves that of the first clip as it is, which needs the same
    /// format then.
    pub formulas: &'formulas [Option<Formula>],
    pub kind: Kind,
}

/// What formulas do with samples.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// They calculate with numbers from 0 to 255. They only read planes of the size that is
    /// made, so that nobody reads another by mistake.
    Calculates,
    /// They choose one sample for each place, or a constant, and never one beyond an edge. All
    /// numbers are those that are stored, so nothing is rounded. The clips need the sample
    /// format of the result.
    Moves,
}

/// There is at least one clip.
pub(crate) fn calculate(clips: Vec<Clip>, formulas: &PlaneFormulas) -> Result<Clip> {
    let output = clips[0].info().clone();
    let parts = Parts {
        name: "calculate",
        formulas: &formulas.planes[..output.plane_count()],
        kind: Kind::Calculates,
        output,
    };
    apply(clips, parts)
}

/// There is at least one clip.
pub(crate) fn apply(clips: Vec<Clip>, parts: Parts<'_>) -> Result<Clip> {
    let Parts {
        name,
        output,
        formulas,
        kind,
    } = parts;
    let infos: Vec<&ClipInfo> = clips.iter().map(Clip::info).collect();
    for (number, info) in infos.iter().enumerate() {
        if info.frame_count != output.frame_count {
            return Err(Error::invalid_argument(
                name,
                "others",
                format!(
                    "clip {number} has {} frames, but the first has {}",
                    info.frame_count, output.frame_count
                ),
            ));
        }
    }
    let mut planes = Vec::with_capacity(formulas.len());
    for (plane, formula) in formulas.iter().enumerate() {
        let made = formula.as_ref().map(|formula| {
            PlaneProgram::new(formula, &infos, &output, plane, kind).map_err(|reason| {
                Error::invalid_argument(
                    name,
                    "formulas",
                    format!("the one for plane {plane} cannot be used: {reason}"),
                )
            })
        });
        planes.push(made.transpose()?);
    }
    let copy = GpuShader::new("fn pixel(at: vec2<i32>) -> f32 { return source(at); }");
    let filter = Calculated {
        name,
        info: output,
        planes,
        copy: copy.source("source"),
    };
    Ok(Clip::from_filter(clips, filter))
}

impl Calculated {
    /// The frame of a source for frame `n`: that one itself if there is none so much later.
    fn number(&self, n: usize, source: Source) -> usize {
        n.checked_add_signed(source.later)
            .filter(|&number| number < self.info.frame_count)
            .unwrap_or(n)
    }

    /// Fails if rows of two moments would be mixed.
    fn check(&self, source: &PlaneSource, properties: &FrameProperties) -> Result<()> {
        if source.mixes_rows && resize::is_interlaced(properties) {
            return Err(Error::invalid_argument(
                self.name,
                "clip",
                "it is interlaced, so rows of two moments would be mixed",
            ));
        }
        Ok(())
    }

    fn make<T: Sample>(
        &self,
        n: usize,
        inputs: &Inputs,
        output: &mut FrameMut,
        to_sample: impl Fn(f32) -> T + Copy,
    ) -> Result<()> {
        for (plane, program) in self.planes.iter().enumerate() {
            let Some(program) = program else {
                let from = inputs.get(0, n)?.rows::<T>(plane)?;
                for (to, from) in output.rows_mut::<T>(plane)?.zip(from) {
                    to.copy_from_slice(from);
                }
                continue;
            };
            let mut samples = Vec::with_capacity(program.sources.len());
            for from in &program.sources {
                let source = from.source;
                let frame = inputs.get(source.clip, self.number(n, source))?;
                self.check(from, frame.properties())?;
                samples.push(Samples::new(
                    frame,
                    source.plane.unwrap_or(plane),
                    from.scale,
                )?);
            }
            let size = self.info.plane_size(plane).expect("the plane exists");
            let place = Place {
                column: 0,
                row: 0,
                width: size.width,
                height: size.height,
                frame: n,
            };
            program.make(
                &samples,
                place,
                &mut output.rows_mut::<T>(plane)?,
                to_sample,
            );
        }
        Ok(())
    }
}

impl Filter for Calculated {
    fn name(&self) -> &'static str {
        self.name
    }

    fn output(&self) -> &ClipInfo {
        &self.info
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        // The first clip also says what the frame states.
        let mut wanted = BTreeSet::from([(0, n)]);
        for program in self.planes.iter().flatten() {
            for PlaneSource { source, .. } in &program.sources {
                wanted.insert((source.clip, self.number(n, *source)));
            }
        }
        for (clip, number) in wanted {
            requests.frame(clip, number);
        }
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let mut output = context.new_frame();
        let current = inputs.get(0, n)?;
        *output.properties_mut() = current.properties().clone();
        // A plane that is shown alone may be smaller.
        let properties = output.properties_mut();
        properties.scale_pixels(current.shape(), self.info.shape());
        // `as` holds numbers to the range of the type.
        match self.info.sample {
            SampleFormat::U8 => self.make::<u8>(n, inputs, &mut output, |at| (at + 0.5) as u8)?,
            SampleFormat::F32 => self.make::<f32>(n, inputs, &mut output, |at| at)?,
            sample => {
                let most = sample.max_value().unwrap_or(u16::MAX);
                let to_sample = |at: f32| ((at + 0.5) as u16).min(most);
                self.make::<u16>(n, inputs, &mut output, to_sample)?;
            }
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Calculated {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let current = inputs.get(0, n)?;
        let mut properties = current.properties().clone();
        properties.scale_pixels(current.shape(), self.info.shape());
        let mut work = GpuWork::new(properties);
        for (plane, program) in self.planes.iter().enumerate() {
            let target = GpuWork::output(plane);
            let Some(program) = program else {
                work.run(GpuPass::new(&self.copy, &target).read(&current.plane(plane)));
                continue;
            };
            let mut pass = GpuPass::new(&program.shader, &target).number(n as f32);
            for from in &program.sources {
                let source = from.source;
                let frame = inputs.get(source.clip, self.number(n, source))?;
                self.check(from, frame.properties())?;
                pass = pass.read(&frame.plane(source.plane.unwrap_or(plane)));
            }
            work.run(pass);
        }
        Ok(work)
    }
}

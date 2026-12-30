//! The filter that gives the scores.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::GpuFilter;
use revontulet_api::GpuInputs;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;

use crate::compared;
use crate::compared::LEAST_SIDE;
use crate::picture::Picture;

use super::errors;
use super::shaders::Shaders;
use super::weights;
use super::weights::SCALES;
use super::weights::ScaleWeights;

const NAME: &str = "ssimulacra2";

struct Measure {
    output: ClipInfo,
    /// Of the pictures to compare, from the largest.
    sizes: Vec<[usize; 2]>,
    shaders: Shaders,
}

pub(crate) fn ssimulacra2(clip: Clip, original: Clip) -> Result<Clip> {
    compared::check_clips(NAME, &clip, &original)?;
    let mut size = [clip.info().width, clip.info().height];
    let mut sizes = vec![size];
    while sizes.len() < SCALES && size.iter().all(|&side| side >= LEAST_SIDE) {
        size = size.map(|side| side.div_ceil(2));
        sizes.push(size);
    }
    let filter = Measure {
        output: compared::scores_of(&clip),
        shaders: Shaders::new(sizes.len()),
        sizes,
    };
    Ok(Clip::from_filter(vec![clip, original], filter))
}

impl Filter for Measure {
    fn name(&self) -> &'static str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        compared::request(n, requests);
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let frames = [inputs.get(0, n)?, inputs.get(1, n)?];
        compared::check_frames(NAME, frames.map(|frame| frame.properties()))?;
        let mut light = [Picture::read(frames[0])?, Picture::read(frames[1])?];
        let is_usable = light.iter().all(Picture::is_usable);
        let mut errors = 0.0;
        for scale in 0..self.sizes.len() {
            if scale > 0 {
                light = light.map(|picture| picture.halved());
            }
            let [picture, original] = light.each_ref().map(errors::seen);
            errors += errors::weighted_errors(
                &picture,
                &original,
                &ScaleWeights::new(scale, self.sizes.len()),
            );
        }
        let score = if is_usable {
            weights::score(errors) as f32
        } else {
            f32::NAN
        };
        let mut output = context.new_frame();
        *output.properties_mut() = compared::stated(frames[0].properties());
        for row in output.rows_mut::<f32>(0)? {
            row.fill(score);
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Measure {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let frames = [inputs.get(0, n)?, inputs.get(1, n)?];
        compared::check_frames(NAME, frames.each_ref().map(|frame| frame.properties()))?;
        let mut work = GpuWork::new(compared::stated(frames[0].properties()));
        self.shaders.run(&mut work, frames.each_ref(), &self.sizes);
        Ok(work)
    }
}

//! The filter that gives the differences.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::GpuFilter;
use revontulet_api::GpuInputs;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::PlaneLayout;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;

use crate::compared;
use crate::compared::LEAST_SIDE;
use crate::picture::Picture;

use super::differences;
use super::settings::ButteraugliResult;
use super::settings::ButteraugliSettings;
use super::shaders::Shaders;

const NAME: &str = "butteraugli";

struct Measure {
    output: ClipInfo,
    settings: ButteraugliSettings,
    size: [usize; 2],
    /// Half the size, if that is enough to compare.
    half: Option<[usize; 2]>,
    shaders: Shaders,
}

pub(crate) fn butteraugli(
    clip: Clip,
    original: Clip,
    settings: &ButteraugliSettings,
) -> Result<Clip> {
    settings.check(NAME)?;
    compared::check_clips(NAME, &clip, &original)?;
    let size = [clip.info().width, clip.info().height];
    let half = size.map(|side| side.div_ceil(2));
    let output = if settings.result == ButteraugliResult::Map {
        let mut output = clip.info().clone();
        output.layout = PlaneLayout::Grey;
        output
    } else {
        compared::scores_of(&clip)
    };
    let filter = Measure {
        output,
        size,
        half: half.iter().all(|&side| side >= LEAST_SIDE).then_some(half),
        shaders: Shaders::new(settings),
        settings: settings.clone(),
    };
    Ok(Clip::from_filter(vec![clip, original], filter))
}

/// Three means of all differences, by their third, sixth and twelfth powers, and the mean of
/// those.
fn mean(map: &[f32]) -> f32 {
    let mut sums = [0.0_f64; 3];
    for &difference in map {
        let mut power = f64::from(difference).powi(3);
        for sum in &mut sums {
            *sum += power;
            power *= power;
        }
    }
    let means = sums.iter().zip([3.0, 6.0, 12.0]);
    let roots = means.map(|(sum, power)| (sum / map.len() as f64).powf(1.0 / power));
    (roots.sum::<f64>() / 3.0) as f32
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
        let [own, original] = [inputs.get(0, n)?, inputs.get(1, n)?];
        compared::check_frames(NAME, [own.properties(), original.properties()])?;
        let pictures = [Picture::read(original)?, Picture::read(own)?];
        let halves = self
            .half
            .map(|_| pictures.each_ref().map(|picture| picture.halved()));
        let map = differences::mixed_map(
            pictures.each_ref(),
            halves.as_ref().map(|halves| halves.each_ref()),
            self.settings.white_brightness,
        );
        let is_usable = pictures.iter().all(Picture::is_usable);
        let mut output = context.new_frame();
        *output.properties_mut() = compared::stated(own.properties());
        let score = match self.settings.result {
            _ if !is_usable => Some(f32::NAN),
            ButteraugliResult::Map => None,
            ButteraugliResult::Mean => Some(mean(&map)),
            ButteraugliResult::Worst => Some(map.iter().copied().fold(0.0, f32::max)),
        };
        let rows = output.rows_mut::<f32>(0)?;
        for (to, from) in rows.zip(map.chunks_exact(self.size[0])) {
            match score {
                Some(score) => to.fill(score),
                None => to.copy_from_slice(from),
            }
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Measure {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let [own, original] = [inputs.get(0, n)?, inputs.get(1, n)?];
        compared::check_frames(NAME, [own.properties(), original.properties()])?;
        let mut work = GpuWork::new(compared::stated(own.properties()));
        self.shaders
            .run(&mut work, [&original, &own], self.size, self.half);
        Ok(work)
    }
}

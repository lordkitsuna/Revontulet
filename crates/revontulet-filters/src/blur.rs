//! Blurring.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::GpuFilter;
use revontulet_api::GpuInputs;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;

use crate::gpu_resampler;
use crate::gpu_resampler::GpuPlane;
use crate::gpu_resampler::GpuTarget;
use crate::gpu_resampler::GpuWeights;
use crate::plane_rows::Coding;
use crate::resampler;
use crate::resampler::PLAIN_ROUNDING;
use crate::resampler::PlaneSource;
use crate::resampler::PlaneWeights;
use crate::resampler::Weights;
use crate::resize;

const NAME: &str = "blur";

/// How far from a sample others still count, at most.
const MAX_REACH: usize = 256;

/// How samples around one are weighed when blurring along one side.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Blur {
    /// Not at all.
    None,
    /// By the bell curve with this standard deviation, from 0 to 64 samples. It is cut off at
    /// four times that.
    Gaussian(f32),
    /// All the same, so many samples to each side, up to 256.
    Mean(usize),
    /// By a row of Pascal's triangle, so many samples to each side, up to 256. With 1 that is 1, 2
    /// and 1, and with 2 it is 1, 4, 6, 4 and 1.
    Binomial(usize),
}

impl Blur {
    /// The weights from the sample itself outwards.
    fn weights(self, argument: &'static str) -> Result<Vec<f64>> {
        let invalid = |reason| {
            Err(Error::InvalidArgument {
                filter: NAME,
                argument,
                reason,
            })
        };
        match self {
            Self::Gaussian(deviation) if !(0.0..=64.0).contains(&deviation) => {
                invalid(format!("it is {deviation}, and has to be from 0 to 64"))
            }
            Self::Mean(reach) | Self::Binomial(reach) if reach > MAX_REACH => {
                invalid(format!("it is {reach}, and {MAX_REACH} is the most"))
            }
            // Narrower ones leave a sample as it is, but would divide by nearly 0.
            Self::Gaussian(deviation) if deviation > 0.01 => {
                let deviation = f64::from(deviation);
                let reach = (4.0 * deviation).ceil() as usize;
                let weight = |distance: usize| (-0.5 * (distance as f64 / deviation).powi(2)).exp();
                Ok((0..=reach).map(weight).collect())
            }
            Self::Mean(reach) => Ok(vec![1.0; reach + 1]),
            Self::Binomial(reach) => {
                let mut weights = vec![1.0];
                let mut weight = 1.0;
                for distance in 0..reach {
                    weight *= (reach - distance) as f64 / (reach + distance + 1) as f64;
                    weights.push(weight);
                }
                Ok(weights)
            }
            Self::None | Self::Gaussian(_) => Ok(vec![1.0]),
        }
    }
}

struct Blurred {
    info: ClipInfo,
    planes: Vec<PlaneWeights>,
    gpu_planes: Vec<GpuWeights>,
    mixes_rows: bool,
}

pub(crate) fn blur(clip: Clip, across: Blur, down: Blur) -> Result<Clip> {
    let across = across.weights("across")?;
    let down = down.weights("down")?;
    let info = clip.info().clone();
    let mut planes = Vec::with_capacity(info.plane_count());
    for plane in 0..info.plane_count() {
        let size = info.plane_size(plane).expect("the plane exists");
        planes.push(PlaneWeights {
            across: Weights::around(&across, size.width),
            down: Weights::around(&down, size.height),
        });
    }
    let filter = Blurred {
        info,
        gpu_planes: planes.iter().map(GpuWeights::new).collect(),
        planes,
        mixes_rows: down.len() > 1,
    };
    Ok(Clip::from_filter(vec![clip], filter))
}

impl Blurred {
    fn refuse_interlaced(&self, properties: &FrameProperties) -> Result<()> {
        if self.mixes_rows && resize::is_interlaced(properties) {
            return Err(Error::InvalidArgument {
                filter: NAME,
                argument: "clip",
                reason: "it is interlaced, so rows of two moments would be mixed".to_owned(),
            });
        }
        Ok(())
    }
}

impl Filter for Blurred {
    fn name(&self) -> &'static str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.info
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let frame = inputs.get(0, n)?;
        self.refuse_interlaced(frame.properties())?;
        let coding = Coding::plain(self.info.sample);
        let mut output = context.new_frame_like(frame);
        for (plane, weights) in self.planes.iter().enumerate() {
            let source = PlaneSource {
                frame,
                plane,
                coding,
            };
            resampler::resample_plane(source, weights, &mut output, coding, |_| PLAIN_ROUNDING)?;
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Blurred {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let frame = inputs.get(0, n)?;
        self.refuse_interlaced(frame.properties())?;
        let coding = Coding::plain(self.info.sample);
        let dither = gpu_resampler::plain_rounding();
        let mut work = GpuWork::new(frame.properties().clone());
        for (plane, weights) in self.gpu_planes.iter().enumerate() {
            let source = GpuPlane {
                picture: &frame.plane(plane),
                component: None,
                coding,
            };
            let target = GpuTarget {
                picture: &GpuWork::output(plane),
                coding,
                dither: &dither,
            };
            gpu_resampler::resample(&mut work, source, weights, target);
        }
        Ok(work)
    }
}

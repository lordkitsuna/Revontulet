//! The filter and the trait that adds it to clips.

use std::ops::RangeInclusive;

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
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::PlaneLayout;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;

use crate::NlMeansSettings;
use crate::band;
use crate::band::Band;
use crate::band::Source;
use crate::shaders::Plane;
use crate::shaders::Shaders;

const NAME: &str = "nl_means";

/// Rows worked on together. More take more memory, fewer repeat more work
/// where two bands meet.
const BAND_ROWS: usize = 64;

/// Adds the denoiser to [`Clip`].
pub trait NlMeansExt: Sized {
    /// Removes noise by averaging samples whose surroundings look alike. Frames
    /// around the current one are left out if they are interlaced or state other
    /// colours.
    ///
    /// # Errors
    /// If a setting makes no sense. Also, when rendering, if a frame is
    /// interlaced, as its rows belong to two moments.
    fn nl_means(self, settings: &NlMeansSettings) -> Result<Clip>;

    /// The same, but patches are compared in `guide`. That can be a cleaner version of the clip, in
    /// which it is easier to see what is alike, or the picture that belongs to a clip of
    /// differences. The strength is then about what is left of the noise in the guide.
    ///
    /// Frames around the current one are also left out if those of the guide are interlaced or
    /// state other colours than its current one.
    ///
    /// # Errors
    /// As for [`nl_means`](Self::nl_means), and if the guide has another format, size or number of
    /// frames than the clip.
    fn nl_means_guided(self, guide: Clip, settings: &NlMeansSettings) -> Result<Clip>;
}

impl NlMeansExt for Clip {
    fn nl_means(self, settings: &NlMeansSettings) -> Result<Clip> {
        denoised(NAME, vec![self], settings)
    }

    fn nl_means_guided(self, guide: Clip, settings: &NlMeansSettings) -> Result<Clip> {
        const NAME: &str = "nl_means_guided";
        let (own, other) = (self.info(), guide.info());
        let is_same = own.sample == other.sample
            && own.layout == other.layout
            && (own.width, own.height) == (other.width, other.height)
            && own.frame_count == other.frame_count;
        if !is_same {
            return Err(Error::InvalidArgument {
                filter: NAME,
                argument: "guide",
                reason: "it has another format, size or length than the clip".to_owned(),
            });
        }
        denoised(NAME, vec![self, guide], settings)
    }
}

/// `inputs` are the clip and its guide, if there is one.
fn denoised(name: &'static str, inputs: Vec<Clip>, settings: &NlMeansSettings) -> Result<Clip> {
    settings.check(name)?;
    let filter = NlMeans {
        name,
        output: inputs[0].info().clone(),
        settings: *settings,
        shaders: Shaders::new(settings),
        input_count: inputs.len(),
    };
    Ok(Clip::from_filter(inputs, filter))
}

struct NlMeans {
    name: &'static str,
    output: ClipInfo,
    settings: NlMeansSettings,
    shaders: Shaders,
    /// 2 with a guide, which is the last, and else 1.
    input_count: usize,
}

impl NlMeans {
    /// The frames to look at for frame `n`: itself and those around it. Fewer at
    /// the ends, because a frame taken twice would be compared with itself.
    fn nearby(&self, n: usize) -> RangeInclusive<usize> {
        let frames = usize::from(self.settings.frames);
        n.saturating_sub(frames)..=(n + frames).min(self.output.frame_count - 1)
    }

    /// How different patches of a plane may be, in numbers of the sample format.
    fn strength(&self, plane: usize) -> f32 {
        let is_chroma = plane > 0 && self.output.layout != PlaneLayout::Rgb;
        let strength = match is_chroma {
            true => self.settings.chroma_strength,
            false => self.settings.strength,
        };
        // Settings are in steps of 8-bit video.
        strength * f32::from(self.output.sample.max_value().unwrap_or(1)) / 255.0
    }

    /// `to_sample` turns a number of the sample format into a sample.
    fn denoise<T: Sample + Into<f32>>(
        &self,
        n: usize,
        inputs: &Inputs,
        output: &mut FrameMut,
        to_sample: impl Fn(f32) -> T,
    ) -> Result<()> {
        let guide = self.input_count - 1;
        let current = inputs.get(0, n)?;
        let current_guide = inputs.get(guide, n)?;
        for plane in 0..self.output.plane_count() {
            let strength = self.strength(plane);
            if strength == 0.0 {
                for (to, from) in output.rows_mut::<T>(plane)?.zip(current.rows::<T>(plane)?) {
                    to.copy_from_slice(from);
                }
                continue;
            }
            let mut sources = Vec::new();
            for number in self.nearby(n) {
                let frame = inputs.get(0, number)?;
                let guide_frame = inputs.get(guide, number)?;
                if !can_be_mixed(frame.properties(), current.properties())
                    || !can_be_mixed(guide_frame.properties(), current_guide.properties())
                {
                    continue;
                }
                let guide_rows = match guide {
                    0 => None,
                    _ => Some(guide_frame.rows::<T>(plane)?.collect()),
                };
                sources.push(Source {
                    rows: frame.rows::<T>(plane)?.collect(),
                    guide: guide_rows,
                    is_current: number == n,
                });
            }
            let size = self.output.plane_size(plane).expect("the plane exists");
            let mut band = Band::new(&self.settings, strength, size.width, guide > 0);
            let mut to_rows = output.rows_mut::<T>(plane)?;
            for start in (0..size.height).step_by(BAND_ROWS) {
                let rows = start..size.height.min(start + BAND_ROWS);
                band.denoise(&sources, rows.clone());
                for (made, to) in band.rows().zip(to_rows.by_ref().take(rows.len())) {
                    for (to, made) in to.iter_mut().zip(made) {
                        *to = to_sample(*made);
                    }
                }
            }
        }
        Ok(())
    }
}

/// Whether a frame is known to hold two fields.
fn is_interlaced(properties: &FrameProperties) -> bool {
    matches!(
        properties.field_order,
        FieldOrder::TopFirst | FieldOrder::BottomFirst
    )
}

/// Whether the numbers of a nearby frame mean the same as the current one's.
fn can_be_mixed(nearby: &FrameProperties, current: &FrameProperties) -> bool {
    !is_interlaced(nearby) && nearby.colour == current.colour
}

fn refuse_interlaced(
    filter: &'static str,
    argument: &'static str,
    current: &FrameProperties,
) -> Result<()> {
    if is_interlaced(current) {
        return Err(Error::InvalidArgument {
            filter,
            argument,
            reason: "it is interlaced, so rows of two moments would be mixed".to_owned(),
        });
    }
    Ok(())
}

impl Filter for NlMeans {
    fn name(&self) -> &'static str {
        self.name
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        for number in self.nearby(n) {
            for input in 0..self.input_count {
                requests.frame(input, number);
            }
        }
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let current = inputs.get(0, n)?;
        let current_guide = inputs.get(self.input_count - 1, n)?;
        refuse_interlaced(self.name, "clip", current.properties())?;
        refuse_interlaced(self.name, "guide", current_guide.properties())?;
        let mut output = context.new_frame_like(current);
        // An average never leaves the range of its samples, so rounding is all
        // that integers need.
        match self.output.sample {
            SampleFormat::U8 => {
                self.denoise::<u8>(n, inputs, &mut output, |value| (value + 0.5) as u8)?;
            }
            SampleFormat::F32 => self.denoise::<f32>(n, inputs, &mut output, |value| value)?,
            _ => self.denoise::<u16>(n, inputs, &mut output, |value| (value + 0.5) as u16)?,
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for NlMeans {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let current = inputs.get(0, n)?;
        let guide = self.input_count - 1;
        let current_guide = inputs.get(guide, n)?;
        refuse_interlaced(self.name, "clip", current.properties())?;
        refuse_interlaced(self.name, "guide", current_guide.properties())?;
        let mut others = Vec::new();
        for number in self.nearby(n) {
            let (frame, guide_frame) = (inputs.get(0, number)?, inputs.get(guide, number)?);
            if number != n
                && can_be_mixed(frame.properties(), current.properties())
                && can_be_mixed(guide_frame.properties(), current_guide.properties())
            {
                others.push((frame, guide_frame));
            }
        }
        let mut work = GpuWork::new(current.properties().clone());
        for plane in 0..self.output.plane_count() {
            let strength = self.strength(plane);
            let (from, to) = (current.plane(plane), GpuWork::output(plane));
            if strength == 0.0 {
                self.shaders.copy(&mut work, &from, &to);
                continue;
            }
            let others = others.iter().map(|(frame, guide_frame)| Plane {
                samples: frame.plane(plane),
                patches: guide_frame.plane(plane),
            });
            let others: Vec<_> = others.collect();
            let from = Plane {
                samples: from,
                patches: current_guide.plane(plane),
            };
            self.shaders.denoise(
                &mut work,
                &from,
                &others,
                &to,
                self.output.plane_size(plane).expect("the plane exists"),
                band::scale(&self.settings, strength),
            );
        }
        Ok(work)
    }
}

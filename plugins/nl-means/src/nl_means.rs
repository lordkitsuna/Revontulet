//! The filter and the trait that adds it to clips.

use std::ops::RangeInclusive;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::Inputs;
use revontulet_api::PlaneLayout;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;

use crate::NlMeansSettings;
use crate::band::Band;
use crate::band::Source;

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
}

impl NlMeansExt for Clip {
    fn nl_means(self, settings: &NlMeansSettings) -> Result<Clip> {
        settings.check(NAME)?;
        let filter = NlMeans {
            output: self.info().clone(),
            settings: *settings,
        };
        Ok(Clip::from_filter(vec![self], filter))
    }
}

struct NlMeans {
    output: ClipInfo,
    settings: NlMeansSettings,
}

impl NlMeans {
    /// The frames to look at for frame `n`: itself and those around it. Fewer at
    /// the ends, because a frame taken twice would be compared with itself.
    fn nearby(&self, n: usize) -> RangeInclusive<usize> {
        let frames = usize::from(self.settings.frames);
        n.saturating_sub(frames)..=(n + frames).min(self.output.frame_count - 1)
    }

    /// `to_sample` turns a number of the sample format into a sample.
    fn denoise<T: Sample + Into<f32>>(
        &self,
        n: usize,
        inputs: &Inputs,
        output: &mut FrameMut,
        to_sample: impl Fn(f32) -> T,
    ) -> Result<()> {
        // Compares in steps of 8-bit video.
        let unit = f32::from(self.output.sample.max_value().unwrap_or(1)) / 255.0;
        let current = inputs.get(0, n)?;
        for plane in 0..self.output.plane_count() {
            let is_chroma = plane > 0 && self.output.layout != PlaneLayout::Rgb;
            let strength = match is_chroma {
                true => self.settings.chroma_strength,
                false => self.settings.strength,
            };
            if strength == 0.0 {
                for (to, from) in output.rows_mut::<T>(plane)?.zip(current.rows::<T>(plane)?) {
                    to.copy_from_slice(from);
                }
                continue;
            }
            let mut sources = Vec::new();
            for number in self.nearby(n) {
                let frame = inputs.get(0, number)?;
                // The numbers of such a frame do not mean the same.
                if is_interlaced(frame) || frame.properties().colour != current.properties().colour
                {
                    continue;
                }
                sources.push(Source {
                    rows: frame.rows::<T>(plane)?.collect(),
                    is_current: number == n,
                });
            }
            let size = self.output.plane_size(plane).expect("the plane exists");
            let mut band = Band::new(&self.settings, strength * unit, size.width);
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
fn is_interlaced(frame: &Frame) -> bool {
    matches!(
        frame.properties().field_order,
        FieldOrder::TopFirst | FieldOrder::BottomFirst
    )
}

impl Filter for NlMeans {
    fn name(&self) -> &'static str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        for number in self.nearby(n) {
            requests.frame(0, number);
        }
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let current = inputs.get(0, n)?;
        if is_interlaced(current) {
            return Err(Error::InvalidArgument {
                filter: NAME,
                argument: "clip",
                reason: "it is interlaced, so rows of two moments would be mixed".to_owned(),
            });
        }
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
}

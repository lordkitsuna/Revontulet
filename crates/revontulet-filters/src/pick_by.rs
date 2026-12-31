//! Showing one of several clips, as the samples of another say.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::Inputs;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::SampleFormat;

use crate::calculate::Scale;

const NAME: &str = "pick_by";

/// White is 255, so no format can say more.
const MOST_CLIPS: usize = 256;

/// It works on the CPU, as a GPU filter has to name all frames before it sees a sample. This one
/// asks for the frame of another clip only when that is chosen, so nobody makes the others.
///
/// The frame of the first clip is always asked for, together with the choice. That keeps sources
/// in order, and the frame at hand. A choice that looks at later frames would otherwise be ready
/// when the cache has dropped this one.
struct PickBy {
    output: ClipInfo,
    /// The input that chooses. Those before it are the clips to show.
    choice: usize,
    sample: SampleFormat,
    scale: Scale,
}

pub(crate) fn pick_by(mut clips: Vec<Clip>, choice: Clip) -> Result<Clip> {
    let invalid = |argument, reason| {
        Err(Error::InvalidArgument {
            filter: NAME,
            argument,
            reason,
        })
    };
    let output = clips[0].info().clone();
    for (number, clip) in clips.iter().enumerate() {
        let info = clip.info();
        if (info.shape(), info.frame_count) != (output.shape(), output.frame_count) {
            let reason = format!(
                "clip {number}, counted from 0, has {} frames of {:?}, but the first has {} of {:?}",
                info.frame_count,
                info.shape(),
                output.frame_count,
                output.shape()
            );
            return invalid("others", reason);
        }
    }
    if clips.len() > MOST_CLIPS {
        let reason = format!(
            "there are {}, but {} are the most",
            clips.len() - 1,
            MOST_CLIPS - 1
        );
        return invalid("others", reason);
    }
    let info = choice.info();
    if info.frame_count != output.frame_count {
        let reason = format!(
            "it has {} frames, but the clip has {}",
            info.frame_count, output.frame_count
        );
        return invalid("choice", reason);
    }
    let filter = PickBy {
        output,
        choice: clips.len(),
        sample: info.sample,
        scale: Scale::new(info, 0),
    };
    clips.push(choice);
    Ok(Clip::from_filter(clips, filter))
}

impl PickBy {
    fn chosen(&self, n: usize, inputs: &Inputs) -> Result<usize> {
        let frame = inputs.get(self.choice, n)?;
        let sample = match self.sample {
            SampleFormat::U8 => frame.rows::<u8>(0)?.next().map(|row| f32::from(row[0])),
            SampleFormat::F32 => frame.rows::<f32>(0)?.next().map(|row| row[0]),
            _ => frame.rows::<u16>(0)?.next().map(|row| f32::from(row[0])),
        };
        let number = self.scale.to_number(sample.expect("a picture has a row"));
        let rounded = number.round();
        // Not so for what is not a number.
        if rounded >= 0.0 && rounded < self.choice as f32 {
            return Ok(rounded as usize);
        }
        Err(Error::InvalidArgument {
            filter: NAME,
            argument: "choice",
            reason: format!(
                "it is {number} in frame {n}, but the clips have the numbers 0 to {}",
                self.choice - 1
            ),
        })
    }
}

impl Filter for PickBy {
    fn name(&self) -> &'static str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
        requests.frame(self.choice, n);
    }

    fn request_more(&self, n: usize, ready: &Inputs, requests: &mut Requests) -> Result<()> {
        requests.frame(self.chosen(n, ready)?, n);
        Ok(())
    }

    fn render(&self, n: usize, inputs: &Inputs, _context: &RenderContext<'_>) -> Result<Frame> {
        Ok(inputs.get(self.chosen(n, inputs)?, n)?.clone())
    }
}
